//! Reading the parts of a `.theta` file, which may come from anyone: a size written in a file decides nothing by itself. What is read takes the
//! room of what is there, and what is unpacked grows with what comes out.

use std::io::{Read, Seek, SeekFrom};

/// The most a chunk of numbers unpacks to. The writers close one at about 1 MB; a node of the largest preflop abstraction takes some more.
pub const CHUNK_MAX: u64 = 1 << 30;
/// The most a directory unpacks to: a tree of 14.5 million decisions (each its path and 14 bytes) needs about 0.8 GB.
pub const DIRECTORY_MAX: u64 = 8 << 30;
/// Up to here the size a file gives is set aside at once.
const AT_ONCE: u64 = 64 << 20;

/// `len` bytes at `at`: an error where the file does not have them.
pub fn read_at<R: Read + Seek>(r: &mut R, at: u64, len: u64) -> std::io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(at))?;
    let mut out = Vec::with_capacity(len.min(AT_ONCE) as usize);
    r.take(len).read_to_end(&mut out)?;
    if out.len() as u64 == len {
        Ok(out)
    } else {
        Err(std::io::ErrorKind::UnexpectedEof.into())
    }
}

/// A zstd frame that says it unpacks to `size` bytes, `most` at the most.
pub fn unpack(stored: &[u8], size: u64, most: u64) -> Result<Vec<u8>, String> {
    if size > most {
        return Err(format!("a part of the file says it is {:.0} GB unpacked: the file is damaged", size as f64 / 1e9));
    }
    let out = if size <= AT_ONCE {
        zstd::bulk::decompress(stored, size as usize).map_err(|e| format!("zstd: {e}"))?
    } else {
        let mut out = Vec::new();
        zstd::stream::read::Decoder::new(stored).and_then(|d| d.take(size + 1).read_to_end(&mut out)).map_err(|e| format!("zstd: {e}"))?;
        out
    };
    if out.len() as u64 == size {
        Ok(out)
    } else {
        Err("a part of the file has the wrong length".into())
    }
}

/// The directory of a `.theta` file, unpacked: its place and length are in the header.
pub fn directory<R: Read + Seek>(r: &mut R, header: &[u8]) -> Result<Vec<u8>, String> {
    let word = |at: usize| header.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or("no header");
    let stored = read_at(r, word(16)?, word(24)?).map_err(|e| crate::fault::said::file_unreadable("This file").text(format!("the file ends early: {e}")))?;
    let size = zstd::zstd_safe::get_frame_content_size(&stored).ok().flatten().ok_or("the directory has no size")?;
    unpack(&stored, size, DIRECTORY_MAX).map_err(|e| format!("the directory: {e}"))
}

/// The `len` bytes at `at` of a chunk.
pub fn part(raw: &[u8], at: u32, len: u32) -> Option<&[u8]> {
    raw.get(at as usize..(at as usize).checked_add(len as usize)?)
}

/// Files that went wrong on the way, or were made to: for the tests of every reader.
pub mod mangled {
    /// Numbers of its own (xorshift), the same on every machine.
    pub struct Dice(pub u64);

    impl Dice {
        pub fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// A few bytes of `bytes` changed: single ones, whole words with sizes that are too large, a piece cut out.
    pub fn bytes(bytes: &mut Vec<u8>, dice: &mut Dice) {
        for _ in 0..1 + dice.below(4) {
            if bytes.len() < 8 {
                return;
            }
            let at = dice.below(bytes.len() - 4);
            match dice.below(5) {
                0 => bytes[at] ^= 1 << dice.below(8),
                1 => bytes[at] = dice.below(256) as u8,
                2 => bytes[at..at + 4].copy_from_slice(&[0xff; 4]),
                3 => bytes[at..at + 4].copy_from_slice(&(dice.below(1 << 31) as u32).to_le_bytes()),
                _ => drop(bytes.drain(at..at + dice.below(4) + 1)),
            }
        }
    }

    /// A `.theta` file (header, chunks, directory) with something wrong in the file as it lies, its header, its directory or a chunk; those two
    /// are packed again, so that the reader gets past the unpacking.
    pub fn theta(file: &[u8], dice: &mut Dice) -> Vec<u8> {
        let mut out = file.to_vec();
        let word = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let (at, len) = (word(file, 16) as usize, word(file, 24) as usize);
        match dice.below(8) {
            0 => bytes(&mut out, dice),
            1 => out.truncate(dice.below(file.len())),
            2 => {
                let i = 8 + dice.below(24);
                out[i] = dice.below(256) as u8;
            }
            _ => {
                let mut raw = zstd::stream::decode_all(&file[at..at + len]).unwrap();
                let meta = u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize;
                // Half of them in the tables behind the meta.
                if dice.below(2) == 0 && raw.len() > 4 + meta + 8 {
                    let mut tables = raw.split_off(4 + meta);
                    bytes(&mut tables, dice);
                    raw.extend(tables);
                } else {
                    let mut text = raw[4..4 + meta].to_vec();
                    bytes(&mut text, dice);
                    let tables = raw.split_off(4 + meta);
                    raw = [&(text.len() as u32).to_le_bytes()[..], &text, &tables].concat();
                }
                let stored = zstd::bulk::compress(&raw, 3).unwrap();
                out.truncate(at);
                out[24..32].copy_from_slice(&(stored.len() as u64).to_le_bytes());
                out.extend(stored);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_in_a_file_sets_nothing_aside() {
        let mut file = std::io::Cursor::new(vec![7u8; 100]);
        assert_eq!(read_at(&mut file, 90, 10).unwrap(), [7; 10]);
        assert!(read_at(&mut file, 90, u64::MAX).is_err());
        assert!(read_at(&mut file, u64::MAX, 1).is_err());
        let stored = zstd::bulk::compress(&[1; 1000], 3).unwrap();
        assert_eq!(unpack(&stored, 1000, CHUNK_MAX).unwrap(), [1; 1000]);
        assert!(unpack(&stored, 999, CHUNK_MAX).is_err() && unpack(&stored, 1001, CHUNK_MAX).is_err());
        assert!(unpack(&stored, CHUNK_MAX, CHUNK_MAX).is_err() && unpack(&stored, u64::MAX, DIRECTORY_MAX).unwrap_err().contains("damaged"));
        assert!(part(&[0; 8], u32::MAX, u32::MAX).is_none());
    }
}
