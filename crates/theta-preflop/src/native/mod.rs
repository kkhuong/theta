//! theta's own data files (`.tdat`): the preflop all-in tables and the card abstractions in a
//! form that is smaller and faster to load than the files HRC ships, while reproducing HRC's
//! numbers bit for bit (docs/reference/solver.md, "theta data files").
//!
//! A file is a small header and a list of sections:
//!
//! ```text
//! magic "THETADAT" | version u16 | kind u16 | meta length u32 | meta (JSON, UTF-8) | section count u32
//! per section: tag [u8; 4] | codec u8 | filter u8 | width u8 | 0 u8 | count u64 | raw length u64
//!              | stored length u64 | stored bytes
//! ```
//!
//! Everything is little-endian. `count` elements of `width` bytes (or bits, for the bit-packed
//! filter) make `raw length` bytes once the filter is undone; `codec` says how those bytes are
//! stored (0 as they are, 1 one zstd frame). Filters: 0 none, 1 byte planes (all first bytes of
//! the elements, then all second bytes, ...: numbers that differ little compress better), 2 bit
//! packing (`width` bits per element, least significant first). The meta JSON describes the
//! file for people and carries what a reader needs (see [`equity`] and [`buckets`]).

use theta_runtime::error::{Context, Error};

pub mod buckets;
pub mod equity;
mod error;
pub mod mapped;
pub use error::DataFileError;

pub const MAGIC: &[u8; 8] = b"THETADAT";
pub const VERSION: u16 = 1;
/// The kinds of file.
pub const KIND_EQUITY: u16 = 1;
pub const KIND_BUCKETS: u16 = 2;

pub const CODEC_RAW: u8 = 0;
pub const CODEC_ZSTD: u8 = 1;
pub const FILTER_NONE: u8 = 0;
pub const FILTER_PLANES: u8 = 1;
pub const FILTER_BITS: u8 = 2;

/// Whether `bytes` start like a theta data file.
pub fn is_native(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && &bytes[..8] == MAGIC
}

/// One section, as stored.
#[derive(Debug, Clone)]
pub struct Section<'a> {
    pub tag: [u8; 4],
    pub codec: u8,
    pub filter: u8,
    pub width: u8,
    pub count: u64,
    pub raw_len: u64,
    pub stored: std::borrow::Cow<'a, [u8]>,
}

/// A parsed file; sections borrow from the bytes.
#[derive(Debug, Clone)]
pub struct Container<'a> {
    pub kind: u16,
    pub meta: serde_json::Value,
    pub sections: Vec<Section<'a>>,
}

impl<'a> Container<'a> {
    pub fn new(kind: u16, meta: serde_json::Value) -> Self {
        Container { kind, meta, sections: Vec::new() }
    }

    pub fn section(&self, tag: &[u8; 4]) -> Result<&Section<'a>, DataFileError> {
        self.sections
            .iter()
            .find(|section| &section.tag == tag)
            .ok_or_else(|| DataFileError::NoSection(String::from_utf8_lossy(tag).into()))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let meta = serde_json::to_vec(&self.meta).unwrap();
        let mut out = Vec::with_capacity(64 + self.sections.iter().map(|section| 40 + section.stored.len()).sum::<usize>());
        out.extend_from_slice(MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend(self.kind.to_le_bytes());
        out.extend((meta.len() as u32).to_le_bytes());
        out.extend(&meta);
        out.extend((self.sections.len() as u32).to_le_bytes());
        for section in &self.sections {
            out.extend(section.tag);
            out.extend([section.codec, section.filter, section.width, 0]);
            out.extend(section.count.to_le_bytes());
            out.extend(section.raw_len.to_le_bytes());
            out.extend((section.stored.len() as u64).to_le_bytes());
            out.extend(section.stored.iter());
        }
        out
    }

    pub fn parse(bytes: &'a [u8]) -> Result<Container<'a>, Error> {
        let mut at = 0usize;
        let mut take = |count: usize| -> Result<&'a [u8], Error> {
            let end = at.checked_add(count).filter(|&end| end <= bytes.len()).ok_or(DataFileError::EndsEarly)?;
            let taken = &bytes[at..end];
            at = end;
            Ok(taken)
        };
        if take(8)? != MAGIC {
            return Err(DataFileError::NotTheta.into());
        }
        let u16_of = |raw: &[u8]| u16::from_le_bytes(raw.try_into().unwrap());
        let u32_of = |raw: &[u8]| u32::from_le_bytes(raw.try_into().unwrap());
        let u64_of = |raw: &[u8]| u64::from_le_bytes(raw.try_into().unwrap());
        let version = u16_of(take(2)?);
        if version != VERSION {
            return Err(DataFileError::OtherVersion(version).into());
        }
        let kind = u16_of(take(2)?);
        let meta_len = u32_of(take(4)?) as usize;
        let meta = serde_json::from_slice(take(meta_len)?).context("the file's description")?;
        let listed = u32_of(take(4)?);
        let mut sections = Vec::new();
        for _ in 0..listed {
            let tag: [u8; 4] = take(4)?.try_into().unwrap();
            let head = take(4)?;
            let count = u64_of(take(8)?);
            let raw_len = u64_of(take(8)?);
            let stored_len = usize::try_from(u64_of(take(8)?)).map_err(|_| DataFileError::LargeSectionStored)?;
            let stored = std::borrow::Cow::Borrowed(take(stored_len)?);
            sections.push(Section { tag, codec: head[0], filter: head[1], width: head[2], count, raw_len, stored });
        }
        Ok(Container { kind, meta, sections })
    }
}

/// Byte planes of `width`-byte elements.
pub fn to_planes(bytes: &[u8], width: usize) -> Vec<u8> {
    let count = bytes.len() / width;
    let mut out = vec![0u8; bytes.len()];
    for (i, element) in bytes.chunks_exact(width).enumerate() {
        for (b, &byte) in element.iter().enumerate() {
            out[b * count + i] = byte;
        }
    }
    out
}

pub fn from_planes(planes: &[u8], width: usize) -> Vec<u8> {
    let count = planes.len() / width;
    let mut out = vec![0u8; planes.len()];
    for b in 0..width {
        let plane = &planes[b * count..(b + 1) * count];
        for (i, &byte) in plane.iter().enumerate() {
            out[i * width + b] = byte;
        }
    }
    out
}

/// `values` with `bits` bits each, least significant first.
pub fn pack_bits(values: impl IntoIterator<Item = u32>, bits: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut have) = (0u64, 0u32);
    for value in values {
        acc |= u64::from(value) << have;
        have += bits;
        while have >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            have -= 8;
        }
    }
    if have > 0 {
        out.push(acc as u8);
    }
    out
}

/// The first `count` values of [`pack_bits`] output.
pub fn unpack_bits(bytes: &[u8], bits: u32, count: usize) -> Result<Vec<u32>, Error> {
    if (count as u64 * u64::from(bits)).div_ceil(8) > bytes.len() as u64 {
        return Err(DataFileError::ShortBits.into());
    }
    let mask = if bits == 32 { u32::MAX as u64 } else { (1u64 << bits) - 1 };
    let mut out = Vec::with_capacity(count);
    let (mut acc, mut have, mut at) = (0u64, 0u32, 0usize);
    for _ in 0..count {
        while have < bits {
            acc |= u64::from(bytes[at]) << have;
            at += 1;
            have += 8;
        }
        out.push((acc & mask) as u32);
        acc >>= bits;
        have -= bits;
    }
    Ok(out)
}

impl Section<'static> {
    /// A section of `count` elements whose raw (filtered) bytes are `raw`, compressed with zstd at `level`
    /// (0: stored as it is).
    pub fn build(tag: &[u8; 4], filter: u8, width: u8, count: u64, raw: &[u8], level: i32) -> Section<'static> {
        let (codec, stored) = if level == 0 {
            (CODEC_RAW, raw.to_vec())
        } else {
            (CODEC_ZSTD, compress(raw, level))
        };
        Section { tag: *tag, codec, filter, width, count, raw_len: raw.len() as u64, stored: stored.into() }
    }
}

/// zstd at `level`, with a window as long as the data (up to 128 MB) so repeats far apart are found.
pub fn compress(raw: &[u8], level: i32) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = zstd::stream::Encoder::new(Vec::new(), level).expect("zstd encoder");
    let window = (raw.len().max(1 << 20) as f64).log2().ceil().min(27.0) as u32;
    encoder.window_log(window).expect("zstd window");
    encoder.long_distance_matching(level >= 10).expect("zstd ldm");
    encoder.include_checksum(true).expect("zstd checksum");
    encoder.set_pledged_src_size(Some(raw.len() as u64)).expect("zstd size");
    encoder.write_all(raw).expect("zstd write");
    encoder.finish().expect("zstd finish")
}

impl Section<'_> {
    /// The raw bytes (codec undone, filter not).
    pub fn raw(&self) -> Result<Vec<u8>, Error> {
        let raw_len = usize::try_from(self.raw_len).map_err(|_| DataFileError::LargeSection)?;
        let raw = match self.codec {
            CODEC_RAW => self.stored.to_vec(),
            CODEC_ZSTD => zstd::bulk::decompress(&self.stored, raw_len).context("zstd")?,
            codec => return Err(DataFileError::UnknownCodec(codec).into()),
        };
        if raw.len() != raw_len {
            return Err(DataFileError::SectionLength { bytes: raw.len(), header: raw_len }.into());
        }
        Ok(raw)
    }

    /// The elements as unsigned integers, whatever the filter.
    pub fn values(&self) -> Result<Vec<u32>, Error> {
        let raw = self.raw()?;
        let count = usize::try_from(self.count).map_err(|_| DataFileError::LargeSection)?;
        let width = usize::from(self.width);
        let bytes = match self.filter {
            FILTER_BITS => return unpack_bits(&raw, u32::from(self.width), count),
            FILTER_NONE => raw,
            FILTER_PLANES => from_planes(&raw, width),
            filter => return Err(DataFileError::UnknownFilter(filter).into()),
        };
        if bytes.len() != count * width {
            return Err(DataFileError::OtherCount.into());
        }
        Ok(match width {
            1 => bytes.into_iter().map(u32::from).collect(),
            2 => bytes.chunks_exact(2).map(|pair| u32::from(u16::from_le_bytes([pair[0], pair[1]]))).collect(),
            4 => bytes.chunks_exact(4).map(|word| u32::from_le_bytes(word.try_into().unwrap())).collect(),
            width => return Err(DataFileError::ElementWidth(width).into()),
        })
    }
}

impl Section<'_> {
    /// [`Self::values`] one at a time, in order, without collecting them; returns how many.
    pub fn visit_values(&self, mut visit: impl FnMut(u32) -> Result<(), Error>) -> Result<usize, Error> {
        let count = usize::try_from(self.count).map_err(|_| DataFileError::LargeSection)?;
        if self.filter != FILTER_BITS {
            let values = self.values()?;
            for &value in &values {
                visit(value)?;
            }
            return Ok(values.len());
        }
        let raw = self.raw()?;
        let bits = u32::from(self.width);
        if (count as u64 * u64::from(bits)).div_ceil(8) > raw.len() as u64 {
            return Err(DataFileError::ShortBits.into());
        }
        let mask = if bits == 32 { u32::MAX as u64 } else { (1u64 << bits) - 1 };
        let (mut acc, mut have, mut at) = (0u64, 0u32, 0usize);
        for _ in 0..count {
            while have < bits {
                acc |= u64::from(raw[at]) << have;
                at += 1;
                have += 8;
            }
            visit((acc & mask) as u32)?;
            acc >>= bits;
            have -= bits;
        }
        Ok(count)
    }
}

/// Encodes `values` (each below 2^`bits`) every way the format allows and keeps the smallest:
/// bit-packed, or byte-aligned with and without byte planes.
pub fn best_section(tag: &[u8; 4], values: &[u32], level: i32) -> Section<'static> {
    let bits = 32 - values.iter().copied().max().unwrap_or(0).leading_zeros().min(31);
    let count = values.len() as u64;
    let width = match bits {
        0..=8 => 1usize,
        9..=16 => 2,
        _ => 4,
    };
    let le: Vec<u8> = values.iter().flat_map(|&value| value.to_le_bytes()[..width].to_vec()).collect();
    let mut candidates = vec![Section::build(tag, FILTER_NONE, width as u8, count, &le, level)];
    if width > 1 {
        candidates.push(Section::build(tag, FILTER_PLANES, width as u8, count, &to_planes(&le, width), level));
    }
    if bits as usize != 8 * width {
        candidates.push(Section::build(tag, FILTER_BITS, bits as u8, count, &pack_bits(values.iter().copied(), bits), level));
    }
    candidates.into_iter().min_by_key(|section| section.stored.len()).unwrap()
}

/// The directories data files are looked for in: `$THETA_DATA_DIR` if set, then this crate's `data/`.
pub fn data_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    dirs.extend(theta_runtime::environment::DATA_DIR.get());
    dirs.push(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data")));
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_and_planes_round_trip() {
        let values: Vec<u32> = (0..10_001u32).map(|i| (i * 7919) % 1021).collect();
        assert_eq!(unpack_bits(&pack_bits(values.iter().copied(), 10), 10, values.len()).unwrap(), values);
        let bytes: Vec<u8> = (0..4000u32).map(|i| (i * 31) as u8).collect();
        assert_eq!(from_planes(&to_planes(&bytes, 4), 4), bytes);
        for level in [0, 3] {
            let s = best_section(b"TEST", &values, level);
            let mut c = Container::new(KIND_BUCKETS, serde_json::json!({"x": 1}));
            c.sections.push(s);
            let bytes = c.to_bytes();
            let back = Container::parse(&bytes).unwrap();
            assert_eq!(back.meta["x"], 1);
            assert_eq!(back.section(b"TEST").unwrap().values().unwrap(), values);
        }
    }
}
