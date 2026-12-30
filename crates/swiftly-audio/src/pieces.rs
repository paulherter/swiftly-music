//! Bytes in the pieces they arrived in, read by offset and given back from the front.
//!
//! One growing ring of bytes would copy a whole song each time it doubles and keep its largest size to
//! the end of the song; here every piece is freed as soon as the song is past it.

use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct Pieces {
    parts: VecDeque<Vec<u8>>,
    /// Bytes at the start of the first part that are given back already.
    gone: usize,
    len: usize,
}

impl Pieces {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, mut part: Vec<u8>) {
        if part.is_empty() {
            return;
        }
        // A body that was read without a known length can have room for twice its bytes.
        if part.capacity() > part.len() + part.len() / 4 {
            part.shrink_to_fit();
        }
        self.len += part.len();
        self.parts.push_back(part);
    }

    pub fn append(&mut self, mut other: Pieces) {
        if other.gone > 0
            && let Some(first) = other.parts.front_mut()
        {
            first.drain(..other.gone);
        }
        self.len += other.len;
        self.parts.append(&mut other.parts);
    }

    pub fn drop_front(&mut self, n: usize) {
        let n = n.min(self.len);
        self.len -= n;
        self.gone += n;
        while let Some(first) = self.parts.front()
            && self.gone >= first.len()
        {
            self.gone -= first.len();
            self.parts.pop_front();
        }
    }

    /// Keeps the first `n` bytes.
    pub fn truncate(&mut self, n: usize) {
        while self.len > n {
            let gone = if self.parts.len() == 1 { self.gone } else { 0 };
            let over = self.len - n;
            let Some(last) = self.parts.back_mut() else {
                return;
            };
            let here = last.len() - gone;
            if over < here {
                last.truncate(last.len() - over);
                last.shrink_to_fit();
                self.len = n;
                return;
            }
            self.len -= here;
            self.parts.pop_back();
        }
        if self.parts.is_empty() {
            self.gone = 0;
        }
    }

    /// Copies from offset `from` as much as is there and fits; returns how much.
    pub fn copy_to(&self, from: usize, out: &mut [u8]) -> usize {
        let mut at = self.gone + from;
        let mut done = 0;
        for part in &self.parts {
            if done == out.len() {
                break;
            }
            if at >= part.len() {
                at -= part.len();
                continue;
            }
            let n = (part.len() - at).min(out.len() - done);
            out[done..done + n].copy_from_slice(&part[at..at + n]);
            done += n;
            at = 0;
        }
        done
    }

    /// Bytes of memory it really holds.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.parts.iter().map(Vec::capacity).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(p: &Pieces) -> Vec<u8> {
        let mut out = vec![0; p.len() + 5];
        let n = p.copy_to(0, &mut out);
        out.truncate(n);
        out
    }

    #[test]
    fn it_reads_like_one_run_of_bytes_whatever_is_cut_off() {
        let whole: Vec<u8> = (0..100).collect();
        for (front, keep) in [
            (0, 100),
            (10, 90),
            (35, 20),
            (35, 2),
            (99, 1),
            (100, 0),
            (7, 0),
        ] {
            let mut p = Pieces::default();
            for part in whole.chunks(30) {
                p.push(part.to_vec());
            }
            p.drop_front(front);
            p.truncate(keep);
            assert_eq!(all(&p), whole[front..front + keep], "{front} {keep}");
            // It goes on behind the cut, also with a run whose front is gone.
            let mut more = Pieces::default();
            more.push(vec![200, 201, 202]);
            more.drop_front(1);
            p.append(more);
            let want = [&whole[front..front + keep], &[201, 202]].concat();
            assert_eq!(all(&p), want, "{front} {keep}");
            let mut two = [0; 2];
            assert_eq!(p.copy_to(keep, &mut two), 2);
            assert_eq!(two, [201, 202]);
        }
    }

    #[test]
    fn what_the_song_is_past_is_given_back() {
        let mut p = Pieces::default();
        for _ in 0..64 {
            // Read without a known length: more room than bytes.
            let mut part = Vec::with_capacity(2000);
            part.resize(1000, 1);
            p.push(part);
        }
        assert!(p.held() < 80_000, "{}", p.held());
        p.drop_front(62_500);
        assert_eq!(p.len(), 1500);
        assert!(p.held() < 3000, "{}", p.held());
    }
}
