//! The gapless information of an MP4 audio file that Symphonia does not read: the edit list (`elst`).
//!
//! Encoders such as ffmpeg and Apple's write the encoder delay and the real length of the song as an edit
//! list (first entry: `media_time` = frames to skip, `segment_duration` = frames to play) and no `iTunSMPB`
//! tag. Symphonia ignores edits, so the padding of the last AAC frame would play as silence.

use std::io::{Read, Seek, SeekFrom};

/// Biggest `moov` box that is read into memory.
const MAX_MOOV: u64 = 64 * 1024 * 1024;

/// Encoder delay and number of valid frames of the first audio edit, both in frames of the media timescale.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Edit {
    pub delay: u64,
    pub frames: u64,
}

/// Reads the edit list of the first track. The source is left at an unspecified position.
pub fn read_edit<S: Read + Seek + ?Sized>(src: &mut S) -> Option<Edit> {
    let end = src.seek(SeekFrom::End(0)).ok()?;
    let mut pos = 0u64;
    let mut first = true;
    while pos + 8 <= end {
        src.seek(SeekFrom::Start(pos)).ok()?;
        let mut head = [0u8; 16];
        src.read_exact(&mut head[..8]).ok()?;
        let kind = [head[4], head[5], head[6], head[7]];
        if first && &kind != b"ftyp" {
            return None;
        }
        first = false;
        let mut size = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let mut header = 8;
        if size == 1 {
            src.read_exact(&mut head[8..16]).ok()?;
            size = u64::from_be_bytes(head[8..16].try_into().ok()?);
            header = 16;
        } else if size == 0 {
            size = end - pos;
        }
        if size < header {
            return None;
        }
        if &kind == b"moov" {
            let len = size - header;
            if len > MAX_MOOV || pos + size > end {
                return None;
            }
            let mut moov = vec![0u8; usize::try_from(len).ok()?];
            src.read_exact(&mut moov).ok()?;
            return parse_moov(&moov);
        }
        pos += size;
    }
    None
}

/// The payload of the first box called `kind` among the boxes in `data`.
fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    let mut at = 0usize;
    while at + 8 <= data.len() {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().ok()?) as usize;
        if size < 8 || at + size > data.len() {
            return None;
        }
        if &data[at + 4..at + 8] == kind {
            return Some(&data[at + 8..at + size]);
        }
        at += size;
    }
    None
}

fn be32(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from(u32::from_be_bytes(
        b.get(at..at + 4)?.try_into().ok()?,
    )))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// Timescale of an `mvhd` or `mdhd` box (the field sits after version/flags and two times).
fn timescale(full_box: &[u8]) -> Option<u64> {
    match full_box.first()? {
        0 => be32(full_box, 12),
        1 => be32(full_box, 20),
        _ => None,
    }
}

fn parse_moov(moov: &[u8]) -> Option<Edit> {
    let movie_scale = timescale(child(moov, b"mvhd")?)?;
    let trak = child(moov, b"trak")?;
    let media_scale = timescale(child(child(trak, b"mdia")?, b"mdhd")?)?;
    let elst = child(child(trak, b"edts")?, b"elst")?;
    let version = *elst.first()?;
    let count = be32(elst, 4)?;
    let (entry, wide) = if version == 1 {
        (20, true)
    } else {
        (12, false)
    };
    for n in 0..usize::try_from(count).ok()? {
        let at = 8 + n * entry;
        let (duration, media_time) = if wide {
            (be64(elst, at)?, be64(elst, at + 8)? as i64)
        } else {
            (
                be32(elst, at)?,
                i64::from(be32(elst, at + 4)? as u32 as i32),
            )
        };
        // An empty edit (media time -1) is silence before the track: not part of the song.
        if media_time < 0 {
            continue;
        }
        if movie_scale == 0 || media_scale == 0 || duration == 0 {
            return None;
        }
        let frames = (u128::from(duration) * u128::from(media_scale) + u128::from(movie_scale) / 2)
            / u128::from(movie_scale);
        return Some(Edit {
            delay: media_time as u64,
            frames: u64::try_from(frames).ok()?,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn boxed(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut v = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(payload);
        v
    }

    fn file(movie: u32, media: u32, entries: &[(u32, i32)]) -> Vec<u8> {
        let mut mvhd = vec![0u8; 12];
        mvhd.extend(movie.to_be_bytes());
        let mut mdhd = vec![0u8; 12];
        mdhd.extend(media.to_be_bytes());
        let mut elst = vec![0, 0, 0, 0];
        elst.extend((entries.len() as u32).to_be_bytes());
        for (d, t) in entries {
            elst.extend(d.to_be_bytes());
            elst.extend(t.to_be_bytes());
            elst.extend([0, 1, 0, 0]);
        }
        let trak = [
            boxed(b"edts", &boxed(b"elst", &elst)),
            boxed(b"mdia", &boxed(b"mdhd", &mdhd)),
        ]
        .concat();
        let moov = [boxed(b"mvhd", &mvhd), boxed(b"trak", &trak)].concat();
        [
            boxed(b"ftyp", b"M4A "),
            boxed(b"mdat", &[0; 100]),
            boxed(b"moov", &moov),
        ]
        .concat()
    }

    #[test]
    fn reads_delay_and_length_with_moov_after_mdat() {
        let f = file(44_100, 44_100, &[(88_200, 1024)]);
        assert_eq!(
            read_edit(&mut Cursor::new(f)),
            Some(Edit {
                delay: 1024,
                frames: 88_200
            })
        );
    }

    #[test]
    fn converts_the_movie_timescale_and_skips_empty_edits() {
        let f = file(1000, 48_000, &[(500, -1), (2000, 2112)]);
        assert_eq!(
            read_edit(&mut Cursor::new(f)),
            Some(Edit {
                delay: 2112,
                frames: 96_000
            })
        );
    }

    #[test]
    fn other_files_give_nothing() {
        assert_eq!(
            read_edit(&mut Cursor::new(b"RIFFxxxxWAVEfmt ".to_vec())),
            None
        );
        assert_eq!(read_edit(&mut Cursor::new(file(44_100, 44_100, &[]))), None);
    }
}
