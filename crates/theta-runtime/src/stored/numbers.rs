//! How a `.theta` file lays out a solve's numbers, for every kind of file (two players, three and more, before the flop):
//!
//! * a **record** is the numbers of one decision, as 32-bit little-endian words ([`put`] and its kin write them, [`Record`] reads them). What is in
//!   one is each kind's own.
//! * a **chunk** is a run of records, about 1 MB, as byte planes (every first byte of the words, then every second, third and fourth: the exponents
//!   of neighbours are alike and pack well) in a zstd frame.
//! * the **tables** say where each chunk is in the file and each record in its chunk.
//!
//! To write a file: [`groups`], [`Tables::write`], [`Tables::directory`]. To read one: [`read_chunk_table`] and a table of records, then
//! [`records_from`] (one batch after another), [`read_chunks`] (all) or [`OneChunk`] (the one a decision is in). The bytes are fixed
//! (docs/reference/theta-format.md): a test here holds them.

use super::{pack, part, read_at, take, together, unpack, FileError, CHUNK_MAX};
use crate::err;
use crate::error::Error;
use rayon::prelude::*;
use std::io::{Read, Seek, Write};
use std::ops::Range;

/// Where a chunk is in the file: offset, length there, length unpacked.
pub type ChunkPlace = (u64, u32, u32);
/// Where a record is: its chunk, offset and length in it.
pub type RecordPlace = (u32, u32, u32);
/// The chunk of a record without numbers: none.
pub const NO_CHUNK: u32 = u32::MAX;

// ---------------------------------------------------------------- a record

pub fn put(out: &mut Vec<u8>, word: u32) {
    out.extend(word.to_le_bytes());
}

pub fn put_f32s(out: &mut Vec<u8>, values: &[f32]) {
    values.iter().for_each(|x| out.extend(x.to_le_bytes()));
}

/// Two to a word, the first in its lower half; an odd one out has a 0 beside it.
pub fn put_u16s(out: &mut Vec<u8>, values: impl IntoIterator<Item = u16>) {
    let mut values = values.into_iter();
    while let Some(low) = values.next() {
        put(out, u32::from(low) | u32::from(values.next().unwrap_or(0)) << 16);
    }
}

/// One bit each, 32 to a word, the first in its lowest bit.
pub fn put_bits(out: &mut Vec<u8>, bits: &[bool]) {
    bits.chunks(32).for_each(|word| put(out, word.iter().enumerate().fold(0, |w, (i, &bit)| w | u32::from(bit) << i)));
}

/// The numbers of a record not read yet: each call takes the next ones, in the order they were put.
pub struct Record<'a>(pub &'a [u8]);

impl Record<'_> {
    fn words(&mut self, n: usize) -> Result<impl Iterator<Item = [u8; 4]> + '_, Error> {
        let bytes = n.checked_mul(4).and_then(|n| take(&mut self.0, n)).ok_or("a record of the file's numbers ends early")?;
        Ok(bytes.as_chunks().0.iter().copied())
    }

    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(self.words(1)?.map(u32::from_le_bytes).sum())
    }

    pub fn f32s(&mut self, n: usize) -> Result<Vec<f32>, Error> {
        Ok(self.words(n)?.map(f32::from_le_bytes).collect())
    }

    pub fn u16s(&mut self, n: usize) -> Result<Vec<u16>, Error> {
        Ok(self.words(n.div_ceil(2))?.flat_map(|b| [u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]])]).take(n).collect())
    }

    /// Frequencies kept as 16-bit fractions of 65535.
    pub fn frequencies(&mut self, n: usize) -> Result<Vec<f32>, Error> {
        Ok(self.u16s(n)?.into_iter().map(|q| f32::from(q) / 65535.0).collect())
    }

    pub fn bits(&mut self, n: usize) -> Result<Vec<bool>, Error> {
        Ok(self.words(n.div_ceil(32))?.flat_map(|b| (0..32).map(move |i| u32::from_le_bytes(b) >> i & 1 == 1)).take(n).collect())
    }

    /// Refuses what this program would leave out without a word.
    pub fn end(self) -> Result<(), Error> {
        if self.0.is_empty() {
            return Ok(());
        }
        Err(err!("a record of the file's numbers goes on for {} bytes after its end", self.0.len()))
    }
}

// ---------------------------------------------------------------- a chunk

fn planes(words: &[u8]) -> Vec<u8> {
    let n = words.len() / 4;
    let mut out = vec![0u8; words.len()];
    for (i, w) in words.as_chunks::<4>().0.iter().enumerate() {
        for b in 0..4 {
            out[b * n + i] = w[b];
        }
    }
    out
}

fn unplanes(planes: &[u8]) -> Vec<u8> {
    let n = planes.len() / 4;
    let mut out = vec![0u8; planes.len()];
    for i in 0..n {
        for b in 0..4 {
            out[4 * i + b] = planes[b * n + i];
        }
    }
    out
}

/// 64-bit words as byte planes: every first byte of the words (the low one), then every second, and so on.
pub fn planes_of_words(words: &[u64]) -> Vec<u8> {
    let mut out = vec![0u8; words.len() * 8];
    if !words.is_empty() {
        for (b, plane) in out.chunks_exact_mut(words.len()).enumerate() {
            plane.iter_mut().zip(words).for_each(|(o, w)| *o = (w >> (8 * b)) as u8);
        }
    }
    out
}

/// The words of [`planes_of_words`]; None where the bytes are no whole words.
pub fn words_of_planes(planes: &[u8]) -> Option<Vec<u64>> {
    let mut out = vec![0u64; planes.len() / 8];
    if !out.is_empty() {
        for (b, plane) in planes.chunks_exact(out.len()).take(8).enumerate() {
            out.iter_mut().zip(plane).for_each(|(w, &p)| *w |= u64::from(p) << (8 * b));
        }
    }
    planes.len().is_multiple_of(8).then_some(out)
}

/// The records of each chunk: one is closed by the record with which it reaches `chunk_bytes`. `bytes`: of each record's numbers, about.
pub fn groups(bytes: impl Iterator<Item = usize>, chunk_bytes: usize) -> Vec<Range<usize>> {
    let (mut groups, mut start, mut end, mut size) = (Vec::new(), 0, 0, 0);
    for bytes in bytes {
        end += 1;
        size += bytes + 32;
        if size >= chunk_bytes {
            groups.push(start..end);
            (start, size) = (end, 0);
        }
    }
    if start < end {
        groups.push(start..end);
    }
    groups
}

/// A chunk ready to be written.
struct PackedChunk {
    bytes: Vec<u8>,
    /// Offset and length of each of its records.
    records: Vec<(u32, u32)>,
    unpacked: u32,
}

fn pack_chunk(group: &Range<usize>, level: i32, record: impl Fn(usize, &mut Vec<u8>)) -> Result<PackedChunk, Error> {
    let (mut raw, mut records) = (Vec::new(), Vec::with_capacity(group.len()));
    for i in group.clone() {
        let at = raw.len();
        record(i, &mut raw);
        records.push((at as u32, (raw.len() - at) as u32));
    }
    Ok(PackedChunk { bytes: pack(&planes(&raw), level)?, records, unpacked: raw.len() as u32 })
}

fn unpack_chunk(stored: &[u8], unpacked: u32) -> Result<Vec<u8>, FileError> {
    Ok(unplanes(&unpack(stored, unpacked.into(), CHUNK_MAX)?))
}

/// The chunks at `places`, read in order and unpacked side by side. `stopped`: asked before each is read.
pub fn read_chunks<R: Read + Seek>(r: &mut R, places: &[ChunkPlace], stopped: impl Fn() -> Result<(), Error>) -> Result<Vec<Vec<u8>>, Error> {
    let mut stored = Vec::with_capacity(places.len());
    for &(offset, len, _) in places {
        stopped()?;
        stored.push(read_at(r, offset, len.into())?);
    }
    Ok(stored.into_par_iter().zip(places).map(|(bytes, place)| unpack_chunk(&bytes, place.2)).collect::<Result<_, FileError>>()?)
}

/// The record at `place` of `chunks`, whose first is the file's chunk `first`.
pub fn record_in(chunks: &[Vec<u8>], first: usize, (chunk, at, len): RecordPlace) -> Result<&[u8], Error> {
    let raw = (chunk as usize).checked_sub(first).and_then(|c| chunks.get(c)).ok_or(FileError::NoChunk)?;
    Ok(part(raw, at, len).ok_or("a decision points outside its chunk")?)
}

/// The records of the chunks from `from` on that are unpacked side by side ([`together`]), each through `parse`, in file order; the number of the
/// first, and the chunk after them. Read in turn they take the memory of one batch, not of the file (a tree of 14.5 million nodes did not fit).
pub fn records_from<R: Read + Seek, T>(
    r: &mut R,
    chunks: &[ChunkPlace],
    records: &[RecordPlace],
    from: usize,
    parse: impl Fn(&[u8]) -> Result<T, Error>,
) -> Result<(usize, Vec<T>, usize), Error> {
    let end = together(chunks, from, rayon::current_num_threads())?;
    let raws = read_chunks(r, &chunks[from..end], || Ok(()))?;
    // Records are written chunk by chunk (`in_order` refuses others): those of this batch are contiguous.
    let first = records.partition_point(|p| (p.0 as usize) < from);
    let here = records[first..].iter().take_while(|p| (p.0 as usize) < end);
    let parsed = here.map(|&place| parse(record_in(&raws, from, place)?)).collect::<Result<_, _>>()?;
    Ok((first, parsed, end))
}

/// The chunk last read, for a reader that looks at one decision after another.
#[derive(Default)]
pub struct OneChunk {
    number: usize,
    /// It alone, or nothing yet.
    raw: Vec<Vec<u8>>,
}

impl OneChunk {
    /// The record at `place`.
    pub fn record<R: Read + Seek>(&mut self, r: &mut R, chunks: &[ChunkPlace], place: RecordPlace) -> Result<&[u8], Error> {
        let number = place.0 as usize;
        if self.raw.is_empty() || self.number != number {
            let chunk = chunks.get(number).ok_or(FileError::NoChunk)?;
            (self.raw, self.number) = (read_chunks(r, std::slice::from_ref(chunk), || Ok(()))?, number);
        }
        record_in(&self.raw, number, place)
    }
}

// ---------------------------------------------------------------- the tables

/// The tables of a file that is being written.
pub struct Tables {
    /// Where in the file the next part goes.
    pub offset: u64,
    chunks: Vec<u8>,
    records: Vec<u8>,
    count: u32,
}

impl Tables {
    pub fn new(offset: u64) -> Tables {
        Tables { offset, chunks: Vec::new(), records: Vec::new(), count: 0 }
    }

    /// Writes the records of `groups`, a chunk for each, and notes where they are. `record(i, out)` puts the numbers of record `i`; `line(i)` is its line
    /// of play, in a file whose table says it. Packed side by side, one batch after another: the memory holds a batch, not the file.
    pub fn write<'a>(
        &mut self,
        w: &mut impl Write,
        groups: &[Range<usize>],
        level: i32,
        record: impl Fn(usize, &mut Vec<u8>) + Sync,
        line: impl Fn(usize) -> Option<&'a str>,
    ) -> Result<(), Error> {
        for batch in groups.chunks(4 * rayon::current_num_threads().max(1)) {
            let packed: Vec<PackedChunk> = batch.par_iter().map(|group| pack_chunk(group, level, &record)).collect::<Result<_, _>>()?;
            for (group, chunk) in batch.iter().zip(packed) {
                w.write_all(&chunk.bytes)?;
                self.note(&chunk, group.clone().map(&line));
            }
        }
        Ok(())
    }

    fn note<'a>(&mut self, chunk: &PackedChunk, lines: impl Iterator<Item = Option<&'a str>>) {
        self.chunks.extend(self.offset.to_le_bytes());
        put(&mut self.chunks, chunk.bytes.len() as u32);
        put(&mut self.chunks, chunk.unpacked);
        self.offset += chunk.bytes.len() as u64;
        for (&(at, len), line) in chunk.records.iter().zip(lines) {
            put(&mut self.records, if len == 0 { NO_CHUNK } else { self.count });
            put(&mut self.records, at);
            put(&mut self.records, len);
            if let Some(line) = line {
                self.records.extend((line.len() as u16).to_le_bytes());
                self.records.extend(line.as_bytes());
            }
        }
        self.count += 1;
    }

    /// The directory, packed: the file's words (their length first), `between` them and the tables, the tables.
    pub fn directory(&self, words: &serde_json::Value, between: &[u8]) -> Result<Vec<u8>, Error> {
        let words = serde_json::to_vec(words)?;
        pack(&[&(words.len() as u32).to_le_bytes()[..], &words, between, &self.chunks, &self.records].concat(), 9)
    }
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn place(entry: &[u8]) -> RecordPlace {
    (word(entry, 0), word(entry, 4), word(entry, 8))
}

/// The next `n` entries of `N` bytes each; `rest` goes on behind them.
fn read_table<const N: usize, T>(rest: &mut &[u8], n: usize, entry: impl Fn(&[u8; N]) -> T) -> Result<Vec<T>, FileError> {
    let table = n.checked_mul(N).and_then(|bytes| take(rest, bytes)).ok_or(FileError::DirectoryEndsEarly)?;
    Ok(table.as_chunks().0.iter().map(entry).collect())
}

/// The places of the next `n` chunks.
pub fn read_chunk_table(rest: &mut &[u8], n: usize) -> Result<Vec<ChunkPlace>, FileError> {
    read_table(rest, n, |e: &[u8; 16]| (u64::from(word(e, 0)) | u64::from(word(e, 4)) << 32, word(e, 8), word(e, 12)))
}

/// The places of the next `n` records, in a file without lines.
pub fn read_record_table(rest: &mut &[u8], n: usize) -> Result<Vec<RecordPlace>, FileError> {
    read_table(rest, n, |e: &[u8; 12]| place(e))
}

/// The places of the next `n` records, and the line of each.
pub fn read_line_table(rest: &mut &[u8], n: usize) -> Result<(Vec<RecordPlace>, Vec<String>), Error> {
    // (A made file can say any number: room only for as many as there can be.)
    let room = n.min(rest.len() / 14);
    let (mut places, mut lines) = (Vec::with_capacity(room), Vec::with_capacity(room));
    for _ in 0..n {
        let entry = take(rest, 14).ok_or(FileError::DirectoryEndsEarly)?;
        let line = take(rest, usize::from(u16::from_le_bytes([entry[12], entry[13]]))).ok_or(FileError::DirectoryEndsEarly)?;
        places.push(place(entry));
        lines.push(std::str::from_utf8(line).map_err(|_| "a line is not UTF-8")?.to_string());
    }
    Ok((places, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a `.theta`: the low byte of every word first.
    #[test]
    fn words_as_byte_planes() {
        let words = [0x0807_0605_0403_0201u64, 0x1817_1615_1413_1211];
        assert_eq!(planes_of_words(&words), [1, 0x11, 2, 0x12, 3, 0x13, 4, 0x14, 5, 0x15, 6, 0x16, 7, 0x17, 8, 0x18]);
        for n in [0, 1, 2, 7, 1000] {
            let words: Vec<u64> = (0..n).map(|i: u64| i.wrapping_mul(0x9E37_79B9_7F4A_7C15)).collect();
            let by_hand: Vec<u8> = (0..8).flat_map(|b| words.iter().map(move |w| w.to_le_bytes()[b])).collect();
            assert_eq!(planes_of_words(&words), by_hand);
            assert_eq!(words_of_planes(&by_hand), Some(words));
        }
        for n in [1, 7, 9, 17] {
            assert_eq!(words_of_planes(&vec![0; n]), None, "{n} bytes");
        }
    }

    /// The bytes of a file's numbers, written out by hand: what is here is in files people keep.
    #[test]
    fn the_bytes_of_the_format() {
        let mut out = Vec::new();
        put(&mut out, 0x0403_0201);
        put_f32s(&mut out, &[1.0]); // 0x3f80_0000
        put_u16s(&mut out, [0x0605, 0x0807, 0x0a09]);
        put_bits(&mut out, &[true, false, false, true]);
        assert_eq!(out, [1, 2, 3, 4, 0, 0, 0x80, 0x3f, 5, 6, 7, 8, 9, 10, 0, 0, 9, 0, 0, 0]);
        let by_byte = planes(&out);
        assert_eq!(by_byte, [1, 0, 5, 9, 9, 2, 0, 6, 10, 0, 3, 0x80, 7, 0, 0, 4, 0x3f, 8, 0, 0]);
        assert_eq!(unplanes(&by_byte), out);

        let mut tables = Tables::new(0x0102_0304_0506);
        let chunk = |records| PackedChunk { bytes: vec![0; 3], records, unpacked: 20 };
        tables.note(&chunk(vec![(0, 20)]), [Some("x-b3")].into_iter());
        tables.note(&chunk(vec![(0, 8), (8, 0)]), [None, None].into_iter());
        assert_eq!(tables.chunks, [[6, 5, 4, 3, 2, 1, 0, 0, 3, 0, 0, 0, 20, 0, 0, 0], [9, 5, 4, 3, 2, 1, 0, 0, 3, 0, 0, 0, 20, 0, 0, 0]].concat());
        let (with_line, without) = tables.records.split_at(18);
        assert_eq!(with_line, [0, 0, 0, 0, 0, 0, 0, 0, 20, 0, 0, 0, 4, 0, b'x', b'-', b'b', b'3']);
        assert_eq!(without, [1, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 255, 255, 255, 255, 8, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_chunk_closes_with_the_record_that_fills_it() {
        assert_eq!(groups([68, 68, 68].into_iter(), 200), [0..2, 2..3]);
        assert_eq!(groups([500, 1].into_iter(), 200), [0..1, 1..2]);
        assert!(groups(std::iter::empty(), 200).is_empty());
    }

    #[test]
    fn a_record_is_read_as_it_was_put() {
        let (bits, mut out) = ((0..35).map(|i| i % 3 == 0).collect::<Vec<_>>(), Vec::new());
        put(&mut out, 7);
        put_f32s(&mut out, &[0.5, -2.0]);
        put_u16s(&mut out, [1, 2, 65535]);
        put_u16s(&mut out, [65535]);
        put_bits(&mut out, &bits);
        let mut r = Record(&out);
        assert_eq!((r.u32().unwrap(), r.f32s(2).unwrap(), r.u16s(3).unwrap()), (7, vec![0.5, -2.0], vec![1, 2, 65535]));
        assert_eq!((r.frequencies(1).unwrap(), r.bits(35).unwrap()), (vec![1.0], bits));
        assert!(r.u32().is_err() && r.f32s(usize::MAX).is_err() && r.end().is_ok());
        assert!(Record(&out).end().is_err());
    }

    /// Written and read again: in turn, side by side and one by one, with lines and without.
    #[test]
    fn what_is_written_is_read() {
        let records: Vec<Vec<u32>> = (0..40u32).map(|i| (0..i % 7).map(|k| i * 1000 + k).collect()).collect();
        let lines: Vec<String> = (0..40).map(|i| format!("x-b{i}")).collect();
        let words = |bytes: &[u8]| bytes.as_chunks().0.iter().map(|&b| u32::from_le_bytes(b)).collect::<Vec<_>>();
        for with_lines in [false, true] {
            let mut file = std::io::Cursor::new(vec![9u8; 5]);
            file.set_position(5);
            let mut tables = Tables::new(5);
            let groups = groups(records.iter().map(|r| 4 * r.len()), 150);
            let line = |i: usize| with_lines.then(|| lines[i].as_str());
            tables.write(&mut file, &groups, 1, |i, out| records[i].iter().for_each(|&w| put(out, w)), line).unwrap();
            assert_eq!(tables.offset, file.get_ref().len() as u64);

            let directory = zstd::stream::decode_all(&tables.directory(&serde_json::json!({"a": 1}), b"tree").unwrap()[..]).unwrap();
            let (said, mut rest) = crate::stored::words(&directory).unwrap();
            assert_eq!((said["a"].as_u64(), take(&mut rest, 4)), (Some(1), Some(&b"tree"[..])));
            let chunks = read_chunk_table(&mut rest, groups.len()).unwrap();
            let (places, read) = if with_lines { read_line_table(&mut rest, 40).unwrap() } else { (read_record_table(&mut rest, 40).unwrap(), lines.clone()) };
            assert_eq!(read, lines);
            assert!(rest.is_empty() && read_record_table(&mut rest, 1).is_err() && read_chunk_table(&mut rest, usize::MAX).is_err());

            let mut one = OneChunk::default();
            for (&place, record) in places.iter().zip(&records) {
                assert_eq!(place.0 == NO_CHUNK, record.is_empty());
                if place.0 != NO_CHUNK {
                    assert_eq!(&words(one.record(&mut file, &chunks, place).unwrap()), record);
                }
            }
            let places: Vec<_> = places.into_iter().filter(|p| p.0 != NO_CHUNK).collect();
            let (mut next, mut read) = (0, Vec::new());
            while next < chunks.len() {
                let (first, some, after) = records_from(&mut file, &chunks, &places, next, |b| Ok(words(b))).unwrap();
                assert_eq!(first, read.len());
                read.extend(some);
                next = after;
            }
            assert!(read.iter().eq(records.iter().filter(|r| !r.is_empty())));
            assert!(one.record(&mut file, &chunks, (chunks.len() as u32, 0, 4)).is_err() && one.record(&mut file, &chunks, (0, u32::MAX, 4)).is_err());
        }
    }
}
