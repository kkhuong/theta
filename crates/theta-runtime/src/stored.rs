//! Reading the parts of a `.theta` file, which may come from anyone: a size written in a file decides nothing by itself. What is read takes the
//! room of what is there, and what is unpacked grows with what comes out.

use serde_json::{json, Value};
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

/// Refuses a file whose numbers need `need` bytes where the memory limit here is less; `instead`: what can be done with it all the same.
pub fn fits(need: u64, instead: &str) -> Result<(), String> {
    match crate::resources::file_memory_limit() {
        Some(limit) if need > limit => {
            let (need, limit) = (need as f64 / 1e6, limit as f64 / 1e6);
            Err(crate::fault::said::memory_file(need, limit).text(format!("the file needs about {need:.0} MB of memory, more than the {limit:.0} MB allowed here ({}, or the memory available){instead}", crate::resources::MEMORY_ENV)))
        }
        _ => Ok(()),
    }
}

/// Where the chunks (offset, stored length, raw length) and the records in them (chunk, offset, length; `none`: no record) lie: one behind the other, as
/// every writer puts them. A file whose records share bytes is made, not damaged: each would be unpacked into a copy of its own, from a few KB to
/// more than the memory.
pub fn in_order(chunks: &[(u64, u32, u32)], places: &[(u32, u32, u32)], none: Option<u32>) -> Result<(), String> {
    let apart = chunks.windows(2).all(|w| w[0].0.checked_add(w[0].1.into()).is_some_and(|end| end <= w[1].0));
    let mut last = (0u32, 0u64);
    let records = places.iter().filter(|p| Some(p.0) != none).all(|&(c, at, len)| {
        let fine = c > last.0 || (c == last.0 && u64::from(at) >= last.1);
        last = (c, u64::from(at) + u64::from(len));
        fine
    });
    match apart && records {
        true => Ok(()),
        false => Err(crate::fault::said::file_unreadable("This file").text("the file's parts do not lie one behind the other: it is damaged")),
    }
}

/// The chunks from `from` on that are unpacked side by side: the one after the last of them. As many as keep the threads busy, fewer where the memory
/// limit is low (they take at most a quarter of it, for the tree is there too): how much a file takes to be read is not a matter of the reader's
/// threads. Refused only where a single chunk does not fit, by its size in the file, before it is unpacked.
pub fn together(chunks: &[(u64, u32, u32)], from: usize, threads: usize) -> Result<usize, String> {
    together_in(chunks, from, 4 * threads.max(1), crate::resources::file_memory_limit().map_or(u64::MAX, |l| l / 4))
}

fn together_in(chunks: &[(u64, u32, u32)], from: usize, most: usize, room: u64) -> Result<usize, String> {
    // (Unpacked, and as numbers beside that.)
    let need = |c: &(u64, u32, u32)| 2 * u64::from(c.2);
    let rest = chunks.get(from..).filter(|r| !r.is_empty()).ok_or("a decision points to a missing chunk")?;
    fits(need(&rest[0]), "")?;
    let mut sum = 0;
    let n = rest.iter().take(most).take_while(|c| { sum += need(c); sum <= room }).count();
    Ok(from + n.max(1))
}

/// The most a summary takes.
const SUMMARY_MAX: u64 = 1 << 20;

/// What a list of many files sorts and filters by, one JSON text in plain letters right behind the header (its length: the header's bytes 12-15, which
/// were 0): read with two small reads, no number unpacked. `meta`: the file's own words; `more`: what only the caller knows (`positions`, `stacks`,
/// `table_stacks`, `big_blind`, `line_before_the_flop`, `pot_type`, `accuracy`). Every name is there, null where it is not known. Nothing opens or
/// solves a file by it. A program from before it passes over it: chunks and directory are found by their places.
pub fn summary(meta: &Value, more: &Value) -> Value {
    let (game, table) = (&meta["game"], &meta["game"]["table"]);
    let first = |of: &[&Value]| of.iter().find(|v| !v.is_null()).map_or(Value::Null, |v| (*v).clone());
    let pay = first(&[&game["payoffs"], &game["payoff"]]);
    let bounties = !(pay["bounty"].is_null() || pay["bounty"] == "none") || pay["bounties"].is_object();
    let deals = &meta["solved_with"].as_array().and_then(|l| l.last()).map_or(Value::Null, |l| l["iterations_to"].clone());
    let report = meta["kind"] == "report";
    let stacks = first(&[&more["stacks"], &game["stacks"], &table["stacks"]]);
    // Of any number of players: what the second largest stack can win or lose.
    let second = stacks.as_array().and_then(|l| {
        let mut l: Vec<f64> = l.iter().filter_map(Value::as_f64).collect();
        l.sort_by(|a, b| b.total_cmp(a));
        l.get(1).copied()
    });
    let mut s = json!({
        "kind": meta["kind"], "players": first(&[&game["players"], &table["players"]]),
        "stacks": stacks, "effective_stack": first(&[&game["effective_stack"], &json!(second)]),
        "big_blind": first(&[&more["big_blind"], &table["big_blind"]]), "positions": first(&[&more["positions"], &table["positions"]]),
        "board": first(&[&game["board"], &json!("none")]), "pot": game["pot"],
        "payoffs": {"model": first(&[&pay["model"], &json!("chip_ev")]), "fgs_depth": pay["depth"], "bounties": bounties},
        "contents": meta["contents"], "storage": first(&[&meta["storage"], &meta["precision"]]), "iterations": if report { Value::Null } else { first(&[&meta["iteration"], deals]) },
        "saved_on": today(), "writer": meta["writer"],
    });
    for k in ["table_stacks", "line_before_the_flop", "pot_type", "accuracy"] {
        s[k] = more[k].clone();
    }
    s
}

/// The day (UTC). No file says the time.
fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    // Days to the civil calendar (Howard Hinnant's algorithm), March first.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{month:02}-{day:02}", yoe + era * 400 + i64::from(month < 3))
}

/// The summary of a `.theta` file of any kind; None: one from before 2026-12-26, whose words are in its directory.
pub fn read_summary<R: Read + Seek>(r: &mut R) -> Result<Option<Value>, String> {
    let early = |e: std::io::Error| crate::fault::said::file_unreadable("This file").text(format!("the file ends early: {e}"));
    let header = read_at(r, 0, 32).map_err(early)?;
    if &header[..8] != b"THETASAV" {
        return Err(crate::fault::said::file_unreadable("This file").text("not a .theta file"));
    }
    let word = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());
    let len = u64::from(u32::from_le_bytes(header[12..16].try_into().unwrap()));
    if len == 0 {
        return Ok(None);
    }
    // (A report's body starts behind the header, for the programs that ask for it there: the summary is behind the body.)
    let at = if header[10..12] == [3, 0] { word(16).saturating_add(word(24)) } else { 32 };
    if len > SUMMARY_MAX {
        return Err(crate::fault::said::file_unreadable("This file").text("the file's summary is damaged"));
    }
    serde_json::from_slice(&read_at(r, at, len).map_err(early)?).map(Some).map_err(|e| format!("the file's summary: {e}"))
}

/// The directory of a `.theta` file, unpacked: its place and length are in the header.
pub fn directory<R: Read + Seek>(r: &mut R, header: &[u8]) -> Result<Vec<u8>, String> {
    let word = |at: usize| header.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or("no header");
    let stored = read_at(r, word(16)?, word(24)?).map_err(|e| crate::fault::said::file_unreadable("This file").text(format!("the file ends early: {e}")))?;
    let size = zstd::zstd_safe::get_frame_content_size(&stored).ok().flatten().ok_or("the directory has no size")?;
    if size <= DIRECTORY_MAX {
        // (Its lists take about as much again.)
        fits(size.saturating_mul(2), "")?;
    }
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

    /// One to three numbers of a JSON text are others now: too large, below zero, no number.
    pub fn numbers(text: &mut Vec<u8>, dice: &mut Dice) {
        const OTHER: [&str; 12] = ["0", "-1", "1", "7", "4294967296", "18446744073709551615", "1e300", "-0.5", "null", "\"x\"", "[]", "{}"];
        for _ in 0..1 + dice.below(3) {
            let digit = |i: usize| text.get(i).is_some_and(u8::is_ascii_digit);
            let starts: Vec<usize> = (1..text.len()).filter(|&i| digit(i) && matches!(text[i - 1], b':' | b',' | b'[')).collect();
            let Some(&at) = starts.get(dice.below(starts.len())) else { return };
            let end = (at..text.len()).find(|&i| !digit(i) && !b".eE+-".contains(&text[i])).unwrap_or(text.len());
            text.splice(at..end, OTHER[dice.below(OTHER.len())].bytes());
        }
    }

    /// The first chunk (behind the summary) with other bytes in it, packed again into the same place.
    fn chunk(file: &mut [u8], dice: &mut Dice) {
        let at = 32 + u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
        let Ok(len) = zstd::zstd_safe::find_frame_compressed_size(&file[at..]) else { return };
        let mut raw = zstd::stream::decode_all(&file[at..at + len]).unwrap();
        let size = raw.len();
        bytes(&mut raw, dice);
        raw.resize(size, 0);
        let fits = |p: &Vec<u8>| p.len() == len || p.len() + 8 <= len;
        let Some(mut packed) = (3..20).filter_map(|level| zstd::bulk::compress(&raw, level).ok()).find(fits) else { return };
        if packed.len() < len {
            // (A frame every reader skips.)
            let rest = len - packed.len() - 8;
            packed.extend([0x50, 0x2a, 0x4d, 0x18]);
            packed.extend((rest as u32).to_le_bytes());
            packed.resize(len, 0);
        }
        file[at..at + len].copy_from_slice(&packed);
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
            3 | 4 => chunk(&mut out, dice),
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
                    if dice.below(4) == 0 { bytes(&mut text, dice) } else { numbers(&mut text, dice) }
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
    fn fewer_chunks_are_read_side_by_side_where_the_memory_is_low() {
        let chunks = [(0, 1, 100); 10];
        let end = |from, most, room| together_in(&chunks, from, most, room);
        assert_eq!((end(0, 256, u64::MAX), end(0, 4, u64::MAX), end(8, 4, u64::MAX)), (Ok(10), Ok(4), Ok(10)));
        // One at least, whatever the threads.
        assert_eq!((end(0, 256, 650), end(3, 256, 650), end(3, 256, 1)), (Ok(3), Ok(6), Ok(4)));
        assert!(end(10, 4, u64::MAX).is_err());
    }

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
        assert!(today().len() == 10 && today().as_str() > "2026-12-24", "{}", today());
        assert!(part(&[0; 8], u32::MAX, u32::MAX).is_none());
    }
}
