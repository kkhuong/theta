//! Precomputed card abstractions as theta data files (`<name>.<buckets>.<street>.<sha256>.tdat`).
//!
//! The same numbers as HRC's `.dat.br` ([`crate::abstraction::precomputed`]): for every canonical
//! board of the street in ascending order, the bucket of each combo that shares no card with the
//! board, in combo order. Section `BKTS` holds them as 16-bit numbers in one zstd frame (zstd
//! does better on them than on bit-packed or byte-plane layouts; a reader also takes bit-packed
//! data, filter 2). The meta has
//! `name`, `street`, `buckets` and `id`, the SHA-256 of HRC's uncompressed layout, so settings
//! that name an abstraction by HRC's id find the theta file too. zstd's checksum guards the data
//! instead of recomputing that digest on every load.

use super::{Container, Section, CODEC_RAW, CODEC_ZSTD, FILTER_BITS, FILTER_NONE, KIND_BUCKETS};
use crate::abstraction::iso;
use crate::hands::{combos, NUM_COMBOS};
use std::io::Read;

/// What the meta says.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BucketsInfo {
    pub name: String,
    pub street: usize,
    pub buckets: i32,
    pub id: String,
}

/// Combos that share no card with each canonical board of `street`, as HRC lists them.
fn per_board(street: usize) -> usize {
    [0, 1176, 1128, 1081][street]
}

/// The file for a table of `street` (`[canonical board * 1326 + combo]`, -1 where blocked).
pub fn to_bytes(info: &BucketsInfo, table: &[i16], level: i32) -> Result<Vec<u8>, String> {
    let boards = iso::canonical_boards(info.street);
    if table.len() != boards.len() * NUM_COMBOS {
        return Err("the table does not have 1326 entries per canonical board".into());
    }
    let cards = &combos().cards;
    let mut raw = Vec::with_capacity(2 * boards.len() * per_board(info.street));
    let mut count = 0u64;
    for (&board, row) in boards.iter().zip(table.chunks_exact(NUM_COMBOS)) {
        for (combo, &b) in row.iter().enumerate() {
            if cards[combo] & board == 0 {
                if b < 0 {
                    return Err("an unblocked combo has no bucket".into());
                }
                raw.extend(b.to_le_bytes());
                count += 1;
            }
        }
    }
    let words = Words {
        info: info.clone(),
        boards: boards.len(),
        per_board: per_board(info.street),
        about: "bucket per unblocked combo of every canonical board; id = SHA-256 of HRC's 16-bit layout".into(),
    };
    let mut file = Container::new(KIND_BUCKETS, serde_json::json!(words));
    // 16-bit, as HRC lays them out: zstd compresses it better than bit-packing or byte planes
    // (`theta-data abs-bench`); the reader also takes bit-packed data.
    let section = Section::build(b"BKTS", FILTER_NONE, 2, count, &raw, level);
    file.sections.push(section);
    Ok(file.to_bytes())
}

/// The meta of a file without decoding its data.
pub fn info(bytes: &[u8]) -> Result<BucketsInfo, String> {
    info_of(&Container::parse(bytes)?)
}

fn info_of(file: &Container) -> Result<BucketsInfo, String> {
    if file.kind != super::KIND_BUCKETS {
        return Err(format!("a theta data file of kind {}, not an abstraction", file.kind));
    }
    let Words { info, .. } = theta_runtime::words::part(&file.meta)?;
    if (1..=3).contains(&info.street) { Ok(info) } else { Err("the file has no street 1 to 3".into()) }
}

/// What the file of an abstraction says of it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Words {
    #[serde(flatten)]
    info: BucketsInfo,
    boards: usize,
    per_board: usize,
    about: String,
}

/// Little-endian values of `width` bits (bit-packed) or `width` bytes (byte-aligned) from a stream.
struct Values<R> {
    reader: R,
    buffer: Vec<u8>,
    at: usize,
    end: usize,
    acc: u64,
    have: u32,
}

impl<R: Read> Values<R> {
    fn byte(&mut self) -> Result<u8, String> {
        if self.at == self.end {
            self.end = self.reader.read(&mut self.buffer).map_err(|e| format!("reading the abstraction: {e}"))?;
            self.at = 0;
            if self.end == 0 {
                return Err("the abstraction data ends early".into());
            }
        }
        self.at += 1;
        Ok(self.buffer[self.at - 1])
    }

    fn bits(&mut self, bits: u32) -> Result<u32, String> {
        while self.have < bits {
            self.acc |= u64::from(self.byte()?) << self.have;
            self.have += 8;
        }
        let v = (self.acc & ((1u64 << bits) - 1)) as u32;
        self.acc >>= bits;
        self.have -= bits;
        Ok(v)
    }
}

/// Decodes a file into the table [`crate::abstraction::precomputed::Precomputed`] keeps, streaming:
/// no copy of the whole decompressed data is made.
pub fn table(bytes: &[u8]) -> Result<(BucketsInfo, Vec<i16>), String> {
    let file = Container::parse(bytes)?;
    let info = info_of(&file)?;
    let s = file.section(b"BKTS")?;
    let boards = iso::canonical_boards(info.street);
    let k = per_board(info.street);
    if s.count != (boards.len() * k) as u64 {
        return Err(format!("the file has {} buckets, expected {}", s.count, boards.len() * k));
    }
    let bits = match s.filter {
        FILTER_BITS => u32::from(s.width),
        FILTER_NONE if s.width <= 2 => 8 * u32::from(s.width),
        f => return Err(format!("abstraction data with filter {f} and width {}", s.width)),
    };
    if !(1..=16).contains(&bits) {
        return Err(format!("{bits}-bit buckets"));
    }
    let reader: Box<dyn Read + '_> = match s.codec {
        CODEC_RAW => Box::new(&s.stored[..]),
        CODEC_ZSTD => Box::new(zstd::stream::read::Decoder::with_buffer(&s.stored[..]).map_err(|e| format!("zstd: {e}"))?),
        c => return Err(format!("unknown codec {c}")),
    };
    let cards = &combos().cards;
    let mut table = vec![-1i16; boards.len() * NUM_COMBOS];
    if s.filter == FILTER_NONE && bits == 16 {
        // 16-bit as HRC lays them out: a board's numbers in one read.
        let mut reader = reader;
        let mut chunk = vec![0u8; 2 * k];
        for (index, (&board, row)) in boards.iter().zip(table.chunks_exact_mut(NUM_COMBOS)).enumerate() {
            if index % 4096 == 0 {
                crate::interrupt::check()?;
            }
            reader.read_exact(&mut chunk).map_err(|e| format!("the abstraction data ends early: {e}"))?;
            let mut values = chunk.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]));
            for (combo, entry) in row.iter_mut().enumerate() {
                if cards[combo] & board == 0 {
                    *entry = values.next().unwrap_or(-1);
                }
            }
        }
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).map_err(|e| format!("the abstraction data is damaged: {e}"))?;
        if !rest.is_empty() {
            return Err("the abstraction data is longer than expected".into());
        }
        return Ok((info, table));
    }
    let mut values = Values { reader, buffer: vec![0; 1 << 16], at: 0, end: 0, acc: 0, have: 0 };
    for (index, (&board, row)) in boards.iter().zip(table.chunks_exact_mut(NUM_COMBOS)).enumerate() {
        if index % 4096 == 0 {
            crate::interrupt::check()?;
        }
        for (combo, entry) in row.iter_mut().enumerate() {
            if cards[combo] & board == 0 {
                *entry = values.bits(bits)? as i16;
            }
        }
    }
    // The rest of the zstd frame: its checksum is verified when the stream reaches the end.
    let mut rest = Vec::new();
    values.reader.read_to_end(&mut rest).map_err(|e| format!("the abstraction data is damaged: {e}"))?;
    if (values.end - values.at) + rest.len() > 1 {
        return Err("the abstraction data is longer than expected".into());
    }
    Ok((info, table))
}
