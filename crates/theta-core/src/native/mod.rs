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

pub mod buckets;
pub mod equity;
pub mod mapped;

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

    pub fn section(&self, tag: &[u8; 4]) -> Result<&Section<'a>, String> {
        self.sections
            .iter()
            .find(|s| &s.tag == tag)
            .ok_or_else(|| format!("the file has no {} section", String::from_utf8_lossy(tag)))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let meta = serde_json::to_vec(&self.meta).unwrap();
        let mut out = Vec::with_capacity(64 + self.sections.iter().map(|s| 40 + s.stored.len()).sum::<usize>());
        out.extend_from_slice(MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend(self.kind.to_le_bytes());
        out.extend((meta.len() as u32).to_le_bytes());
        out.extend(&meta);
        out.extend((self.sections.len() as u32).to_le_bytes());
        for s in &self.sections {
            out.extend(s.tag);
            out.extend([s.codec, s.filter, s.width, 0]);
            out.extend(s.count.to_le_bytes());
            out.extend(s.raw_len.to_le_bytes());
            out.extend((s.stored.len() as u64).to_le_bytes());
            out.extend(s.stored.iter());
        }
        out
    }

    pub fn parse(bytes: &'a [u8]) -> Result<Container<'a>, String> {
        let mut at = 0usize;
        let mut take = |n: usize| -> Result<&'a [u8], String> {
            let end = at.checked_add(n).filter(|&e| e <= bytes.len()).ok_or("the theta data file ends early")?;
            let s = &bytes[at..end];
            at = end;
            Ok(s)
        };
        if take(8)? != MAGIC {
            return Err("not a theta data file".into());
        }
        let u16_of = |b: &[u8]| u16::from_le_bytes(b.try_into().unwrap());
        let u32_of = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let u64_of = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
        let version = u16_of(take(2)?);
        if version != VERSION {
            return Err(format!("theta data file version {version}; this program reads version {VERSION}"));
        }
        let kind = u16_of(take(2)?);
        let meta_len = u32_of(take(4)?) as usize;
        let meta = serde_json::from_slice(take(meta_len)?).map_err(|e| format!("the file's description: {e}"))?;
        let n = u32_of(take(4)?);
        let mut sections = Vec::new();
        for _ in 0..n {
            let tag: [u8; 4] = take(4)?.try_into().unwrap();
            let h = take(4)?;
            let count = u64_of(take(8)?);
            let raw_len = u64_of(take(8)?);
            let stored_len = usize::try_from(u64_of(take(8)?)).map_err(|_| "a section is too large")?;
            let stored = std::borrow::Cow::Borrowed(take(stored_len)?);
            sections.push(Section { tag, codec: h[0], filter: h[1], width: h[2], count, raw_len, stored });
        }
        Ok(Container { kind, meta, sections })
    }
}

/// Byte planes of `width`-byte elements.
pub fn to_planes(bytes: &[u8], width: usize) -> Vec<u8> {
    let n = bytes.len() / width;
    let mut out = vec![0u8; bytes.len()];
    for (i, element) in bytes.chunks_exact(width).enumerate() {
        for (b, &v) in element.iter().enumerate() {
            out[b * n + i] = v;
        }
    }
    out
}

pub fn from_planes(planes: &[u8], width: usize) -> Vec<u8> {
    let n = planes.len() / width;
    let mut out = vec![0u8; planes.len()];
    for b in 0..width {
        let plane = &planes[b * n..(b + 1) * n];
        for (i, &v) in plane.iter().enumerate() {
            out[i * width + b] = v;
        }
    }
    out
}

/// `values` with `bits` bits each, least significant first.
pub fn pack_bits(values: impl IntoIterator<Item = u32>, bits: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut have) = (0u64, 0u32);
    for v in values {
        acc |= u64::from(v) << have;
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
pub fn unpack_bits(bytes: &[u8], bits: u32, count: usize) -> Result<Vec<u32>, String> {
    if (count as u64 * u64::from(bits)).div_ceil(8) > bytes.len() as u64 {
        return Err("bit-packed section too short".into());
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
    pub fn raw(&self) -> Result<Vec<u8>, String> {
        let raw_len = usize::try_from(self.raw_len).map_err(|_| "section too large")?;
        let raw = match self.codec {
            CODEC_RAW => self.stored.to_vec(),
            CODEC_ZSTD => zstd::bulk::decompress(&self.stored, raw_len).map_err(|e| format!("zstd: {e}"))?,
            c => return Err(format!("unknown codec {c}")),
        };
        if raw.len() != raw_len {
            return Err(format!("a section has {} bytes, its header says {raw_len}", raw.len()));
        }
        Ok(raw)
    }

    /// The elements as unsigned integers, whatever the filter.
    pub fn values(&self) -> Result<Vec<u32>, String> {
        let raw = self.raw()?;
        let count = usize::try_from(self.count).map_err(|_| "section too large")?;
        let width = usize::from(self.width);
        let bytes = match self.filter {
            FILTER_BITS => return unpack_bits(&raw, u32::from(self.width), count),
            FILTER_NONE => raw,
            FILTER_PLANES => from_planes(&raw, width),
            f => return Err(format!("unknown filter {f}")),
        };
        if bytes.len() != count * width {
            return Err("a section's length does not match its count".into());
        }
        Ok(match width {
            1 => bytes.into_iter().map(u32::from).collect(),
            2 => bytes.chunks_exact(2).map(|b| u32::from(u16::from_le_bytes([b[0], b[1]]))).collect(),
            4 => bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect(),
            w => return Err(format!("unsupported element width {w}")),
        })
    }
}

impl Section<'_> {
    /// [`Self::values`] one at a time, in order, without collecting them; returns how many.
    pub fn visit_values(&self, mut f: impl FnMut(u32) -> Result<(), String>) -> Result<usize, String> {
        let count = usize::try_from(self.count).map_err(|_| "section too large")?;
        if self.filter != FILTER_BITS {
            let values = self.values()?;
            for &v in &values {
                f(v)?;
            }
            return Ok(values.len());
        }
        let raw = self.raw()?;
        let bits = u32::from(self.width);
        if (count as u64 * u64::from(bits)).div_ceil(8) > raw.len() as u64 {
            return Err("bit-packed section too short".into());
        }
        let mask = if bits == 32 { u32::MAX as u64 } else { (1u64 << bits) - 1 };
        let (mut acc, mut have, mut at) = (0u64, 0u32, 0usize);
        for _ in 0..count {
            while have < bits {
                acc |= u64::from(raw[at]) << have;
                at += 1;
                have += 8;
            }
            f((acc & mask) as u32)?;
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
    let le: Vec<u8> = values.iter().flat_map(|&v| v.to_le_bytes()[..width].to_vec()).collect();
    let mut candidates = vec![Section::build(tag, FILTER_NONE, width as u8, count, &le, level)];
    if width > 1 {
        candidates.push(Section::build(tag, FILTER_PLANES, width as u8, count, &to_planes(&le, width), level));
    }
    if bits as usize != 8 * width {
        candidates.push(Section::build(tag, FILTER_BITS, bits as u8, count, &pack_bits(values.iter().copied(), bits), level));
    }
    candidates.into_iter().min_by_key(|s| s.stored.len()).unwrap()
}

/// The directories data files are looked for in: `$THETA_DATA_DIR` if set, then this crate's `data/`.
pub fn data_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = std::env::var("THETA_DATA_DIR") {
        dirs.push(std::path::PathBuf::from(dir));
    }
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
