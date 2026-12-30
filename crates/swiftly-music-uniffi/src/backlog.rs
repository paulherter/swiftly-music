//! What a host has delivered of a streamed body and the player has not taken yet.
//!
//! A server that converts faster than real time sends a recording of an hour within minutes, and the host cannot be told
//! to wait. Up to [`IN_MEMORY`] bytes stay in memory; the rest waits in a file without a name, which is gone with the
//! stream (and with the app, however it ends). Where no such file can be made, everything stays in memory.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

/// About three minutes at 192 kbit/s.
const IN_MEMORY: usize = 4 * 1024 * 1024;

enum Piece {
    Memory(Vec<u8>),
    Disk { at: u64, len: usize },
}

/// A queue of byte pieces, in the order they came.
pub(crate) struct Backlog {
    pieces: VecDeque<Piece>,
    in_memory: usize,
    on_disk: usize,
    file: Option<File>,
    write_at: u64,
    /// Where the file is made; `None` once that failed.
    dir: Option<PathBuf>,
}

impl Backlog {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self {
            pieces: VecDeque::new(),
            in_memory: 0,
            on_disk: 0,
            file: None,
            write_at: 0,
            dir: Some(dir),
        }
    }

    pub(crate) fn push(&mut self, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        if self.in_memory + data.len() > IN_MEMORY && self.dir.is_some() {
            match self.store(&data) {
                Ok(at) => {
                    self.on_disk += 1;
                    self.pieces.push_back(Piece::Disk {
                        at,
                        len: data.len(),
                    });
                    return;
                }
                // No room or no right to write: what is there stays readable, the rest stays in memory.
                Err(_) => self.dir = None,
            }
        }
        self.in_memory += data.len();
        self.pieces.push_back(Piece::Memory(data));
    }

    /// The oldest piece; `None` when nothing waits.
    pub(crate) fn pop(&mut self) -> Option<io::Result<Vec<u8>>> {
        Some(match self.pieces.pop_front()? {
            Piece::Memory(data) => {
                self.in_memory -= data.len();
                Ok(data)
            }
            Piece::Disk { at, len } => {
                self.on_disk -= 1;
                let read = self.load(at, len);
                if self.on_disk == 0 {
                    // Nothing in the file is needed any more: it starts over instead of growing.
                    self.write_at = 0;
                    if let Some(file) = &self.file {
                        let _ = file.set_len(0);
                    }
                }
                read
            }
        })
    }

    fn store(&mut self, data: &[u8]) -> io::Result<u64> {
        let file = match &mut self.file {
            Some(file) => file,
            none => {
                let dir = self.dir.as_ref().ok_or(io::ErrorKind::NotFound)?;
                none.insert(nameless(dir)?)
            }
        };
        let at = self.write_at;
        file.seek(SeekFrom::Start(at))?;
        file.write_all(data)?;
        self.write_at += data.len() as u64;
        Ok(at)
    }

    fn load(&mut self, at: u64, len: usize) -> io::Result<Vec<u8>> {
        let file = self.file.as_mut().ok_or(io::ErrorKind::NotFound)?;
        file.seek(SeekFrom::Start(at))?;
        let mut data = vec![0; len];
        file.read_exact(&mut data)?;
        Ok(data)
    }
}

/// A file nobody else sees: opened, and its name taken away at once.
#[cfg(unix)]
fn nameless(dir: &std::path::Path) -> io::Result<File> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        "swiftly-stream-{}-{}",
        std::process::id(),
        NUMBER.fetch_add(1, Ordering::Relaxed)
    );
    let path = dir.join(name);
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}

/// Only phones and the Mac stream through the host.
#[cfg(not(unix))]
fn nameless(_dir: &std::path::Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(n: usize) -> Vec<u8> {
        let mut data = vec![(n % 251) as u8; 100_000];
        data[..8].copy_from_slice(&(n as u64).to_le_bytes());
        data
    }

    #[test]
    fn a_long_body_waits_on_the_disk_and_comes_out_in_order() {
        let mut backlog = Backlog::new(std::env::temp_dir());
        let mut out = 0;
        for n in 0..300 {
            backlog.push(piece(n));
            assert!(backlog.in_memory <= IN_MEMORY, "{}", backlog.in_memory);
            // The player takes one for every three that come.
            if n % 3 == 0 {
                assert_eq!(backlog.pop().unwrap().unwrap(), piece(out));
                out += 1;
            }
        }
        assert!(backlog.on_disk > 100);
        while let Some(data) = backlog.pop() {
            assert_eq!(data.unwrap(), piece(out));
            out += 1;
        }
        assert_eq!(out, 300);
        assert_eq!(backlog.write_at, 0, "the file starts over");
        for n in 0..60 {
            backlog.push(piece(n));
        }
        for n in 0..60 {
            assert_eq!(backlog.pop().unwrap().unwrap(), piece(n));
        }
    }

    #[test]
    fn without_a_place_for_the_file_nothing_is_lost() {
        let mut backlog = Backlog::new(PathBuf::from("/nowhere/at/all"));
        for n in 0..100 {
            backlog.push(piece(n));
        }
        for n in 0..100 {
            assert_eq!(backlog.pop().unwrap().unwrap(), piece(n));
        }
        assert!(backlog.pop().is_none());
    }
}
