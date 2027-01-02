//! Preflop all-in tables (`2wh.tdat`, `3wh.tdat`) as exact counts.
//!
//! HRC's `2wh.dat` and `3wh.dat` are arrays of doubles, but every entry is a count of
//! (hole cards, board) combinations divided by the number of all of them (`total`); see
//! docs/reference/solver.md, "Rebuilding the equity tables". A theta file stores the counts
//! (section `CNTS`, 32-bit, outcome by outcome: every record's first outcome, then every second, ...) and how far HRC's double is from the correctly rounded quotient
//! `count / total`, in units in the last place: HRC's doubles are not always that quotient.
//! The correction is stored densely (`ULPS`: per entry the difference plus one, so 0, 1 or 2)
//! or sparsely (`ULPG`: gaps between the entries that differ, `ULPV`: their difference plus
//! one), whichever is smaller. So one file gives both sets of numbers bit for bit:
//! [`Counts::doubles`] with `hrc` false is theta's own (`count / total`), with `hrc` true HRC's.
//!
//! Meta: `{"table": "2wh"|"3wh", "outcomes": 3|13, "records": n, "total": "<u64>", ...}`.

use theta_runtime::err;
use super::DataFileError;
use theta_runtime::error::Error;
use super::{best_section, Container, Section, KIND_EQUITY};

/// All (deal, board) combinations: ordered hole cards for two players times the boards of 5 of
/// the other 48 cards, and the same for three players.
pub const TOTAL_2: u64 = 1326 * 1225 * 1_712_304;
pub const TOTAL_3: u64 = 1326 * 1225 * 1128 * 1_370_754;

/// A table as counts, with HRC's corrections.
#[derive(Debug, Clone, PartialEq)]
pub struct Counts {
    pub outcomes: usize,
    pub total: u64,
    pub counts: Vec<u32>,
    /// HRC's double minus `count / total`, in units in the last place (all are -1, 0 or 1).
    pub ulps: Vec<i8>,
}

/// How many players' hands a table with so many outcomes (won, lost, split between whom) compares.
fn ways(outcomes: usize) -> usize {
    if outcomes == 3 {
        2
    } else {
        3
    }
}

impl Counts {
    /// From HRC's file (little-endian doubles). Fails unless every entry is within a few units in
    /// the last place of a count over the total.
    pub fn from_hrc(bytes: &[u8]) -> Result<Counts, Error> {
        let (outcomes, total) = match bytes.len() {
            344_760 => (3, TOTAL_2),
            85_155_720 => (13, TOTAL_3),
            length => return Err(err!("{length} bytes is neither 2wh.dat nor 3wh.dat")),
        };
        let out_of = total as f64;
        let mut counts = Vec::with_capacity(bytes.len() / 8);
        let mut ulps = Vec::with_capacity(bytes.len() / 8);
        for (entry, eight) in bytes.chunks_exact(8).enumerate() {
            let equity = f64::from_le_bytes(eight.try_into().unwrap());
            let count = (equity * out_of).round();
            if !(0.0..=u32::MAX as f64).contains(&count) {
                return Err(err!("entry {entry} ({equity}) is not a 32-bit count"));
            }
            let quotient = count / out_of;
            let delta = equity.to_bits() as i64 - quotient.to_bits() as i64;
            let delta = i8::try_from(delta).ok().filter(|equity| equity.abs() <= 1).ok_or_else(|| err!("entry {entry}: {equity} is not within one unit of {count} / {total}"))?;
            counts.push(count as u32);
            ulps.push(delta);
        }
        Ok(Counts { outcomes, total, counts, ulps })
    }

    /// From counts alone (a table theta enumerated, `theta-data gen2`): theta's numbers only, and
    /// HRC's where `hrc_ulps` is given.
    pub fn from_counts(outcomes: usize, counts: Vec<u32>, hrc_ulps: Option<Vec<i8>>) -> Result<Counts, Error> {
        let total = match outcomes {
            3 => TOTAL_2,
            13 => TOTAL_3,
            other => return Err(DataFileError::OtherOutcomes(other).into()),
        };
        let ulps = hrc_ulps.unwrap_or_else(|| vec![0; counts.len()]);
        if ulps.len() != counts.len() {
            return Err(err!("counts and corrections differ in length"));
        }
        Ok(Counts { outcomes, total, counts, ulps })
    }

    /// The table's doubles: `count / total`, or with `hrc` HRC's own numbers.
    pub fn doubles(&self, hrc: bool) -> Vec<f64> {
        let out_of = self.total as f64;
        if hrc {
            self.counts
                .iter()
                .zip(&self.ulps)
                .map(|(&count, &units)| f64::from_bits(((count as f64 / out_of).to_bits() as i64 + i64::from(units)) as u64))
                .collect()
        } else {
            self.counts.iter().map(|&count| count as f64 / out_of).collect()
        }
    }

    /// The file. `level` is zstd's (19 for the files theta ships, 0 for no compression).
    pub fn to_bytes(&self, level: i32) -> Vec<u8> {
        let name = if self.outcomes == 3 { "2wh" } else { "3wh" };
        let differing = self.ulps.iter().filter(|&&units| units != 0).count();
        let words = Words {
            table: name.into(),
            outcomes: self.outcomes,
            records: self.counts.len() / self.outcomes,
            total: self.total.to_string(),
            hrc_entries_off_by_one_ulp: differing,
            about: "preflop all-in outcome counts; value = count / total; HRC's doubles = that +- ulps".into(),
        };
        let mut file = Container::new(KIND_EQUITY, serde_json::json!(words));
        file.sections.push(best_section(b"CNTS", &columns(&self.counts, self.outcomes), level));
        if differing > 0 {
            let dense = best_section(b"ULPS", &self.ulps.iter().map(|&units| (units + 1) as u32).collect::<Vec<_>>(), level);
            let mut gaps = Vec::with_capacity(differing);
            let mut signs = Vec::with_capacity(differing);
            let mut last = 0usize;
            for (entry, &u) in self.ulps.iter().enumerate().filter(|(_, &units)| units != 0) {
                gaps.push((entry - last) as u32);
                signs.push((u + 1) as u32);
                last = entry;
            }
            let sparse = [best_section(b"ULPG", &gaps, level), best_section(b"ULPV", &signs, level)];
            if sparse.iter().map(|section| section.stored.len()).sum::<usize>() < dense.stored.len() {
                file.sections.extend(sparse);
            } else {
                file.sections.push(dense);
            }
        }
        file.to_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Counts, Error> {
        let (file, Words { outcomes, total, .. }) = Words::open(bytes)?;
        let columns = file.section(b"CNTS")?.values()?;
        if columns.len() % outcomes.max(1) != 0 {
            return Err(DataFileError::PartRecords.into());
        }
        let records = columns.len() / outcomes;
        let mut counts = vec![0u32; columns.len()];
        for (k, column) in columns.chunks_exact(records).enumerate() {
            for (r, &count) in column.iter().enumerate() {
                counts[r * outcomes + k] = count;
            }
        }
        let mut ulps = vec![0i8; counts.len()];
        let to_ulp = |stored: u32| -> Result<i8, Error> { (stored <= 2).then(|| stored as i8 - 1).ok_or_else(|| err!("a correction is out of range")) };
        if let Ok(dense) = file.section(b"ULPS") {
            let values = dense.values()?;
            if values.len() != counts.len() {
                return Err(err!("the corrections do not match the counts"));
            }
            for (units, stored) in ulps.iter_mut().zip(values) {
                *units = to_ulp(stored)?;
            }
        } else if let (Ok(gaps), Ok(signs)) = (file.section(b"ULPG"), file.section(b"ULPV")) {
            let mut at = 0usize;
            for (gap, sign) in gaps.values()?.into_iter().zip(signs.values()?) {
                at += gap as usize;
                *ulps.get_mut(at).ok_or_else(|| err!("a correction is past the end of the table"))? = to_ulp(sign)?;
            }
        }
        let table = Counts::from_counts(outcomes, counts, Some(ulps))?;
        if total != table.total.to_string() {
            return Err(DataFileError::OtherTotal { stated: total, ways: ways(outcomes), total: table.total }.into());
        }
        Ok(table)
    }
}

/// What the file of a table says of it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Words {
    table: String,
    outcomes: usize,
    records: usize,
    total: String,
    hrc_entries_off_by_one_ulp: usize,
    about: String,
}

impl Words {
    fn open(bytes: &[u8]) -> Result<(Container<'_>, Words), Error> {
        let file = Container::parse(bytes)?;
        if file.kind != KIND_EQUITY {
            return Err(DataFileError::OtherKind { kind: file.kind, wanted: "an equity table" }.into());
        }
        let words = theta_runtime::words::part(&file.meta)?;
        Ok((file, words))
    }
}

/// [`Counts::from_bytes`] followed by [`Counts::doubles`] (theta's own), the same numbers to the last bit, without
/// the intermediate tables: the counts are read straight out of the decompressed section into the
/// doubles (record by record). Loading the three-way
/// table this way holds the decompressed section (43 MB) and the doubles (85 MB) at most, instead
/// of the section, its byte planes, two copies of the counts, the corrections and the doubles.
pub fn table_doubles(bytes: &[u8]) -> Result<Vec<f64>, Error> {
    use super::{CODEC_RAW, FILTER_NONE, FILTER_PLANES};
    let (file, Words { outcomes, total: stated, .. }) = Words::open(bytes)?;
    let total = match outcomes {
        3 => TOTAL_2,
        13 => TOTAL_3,
        other => return Err(DataFileError::OtherOutcomes(other).into()),
    };
    if stated != total.to_string() {
        return Err(DataFileError::OtherTotal { stated, ways: ways(outcomes), total }.into());
    }
    let section = file.section(b"CNTS")?;
    let count = usize::try_from(section.count).map_err(|_| DataFileError::LargeSection)?;
    if count % outcomes != 0 {
        return Err(DataFileError::PartRecords.into());
    }
    let records = count / outcomes;
    let out_of = total as f64;
    let width = usize::from(section.width);
    let fast = matches!(section.filter, FILTER_NONE | FILTER_PLANES) && matches!(width, 1 | 2 | 4);
    let mut out = vec![0.0f64; count];
    if fast {
        let raw = if section.codec == CODEC_RAW { std::borrow::Cow::Borrowed(&section.stored[..]) } else { section.raw()?.into() };
        if raw.len() != count * width {
            return Err(DataFileError::OtherCount.into());
        }
        // Element `i` of the section is outcome `i / records` of record `i % records`.
        let value = |index: usize| -> u32 {
            let mut v = 0u32;
            for b in 0..width {
                let byte = if section.filter == FILTER_PLANES { raw[b * count + index] } else { raw[index * width + b] };
                v |= u32::from(byte) << (8 * b);
            }
            v
        };
        for k in 0..outcomes {
            for r in 0..records {
                out[r * outcomes + k] = value(k * records + r) as f64 / out_of;
            }
        }
    } else {
        let values = section.values()?;
        if values.len() != count {
            return Err(DataFileError::OtherCount.into());
        }
        for (i, &value) in values.iter().enumerate() {
            out[(i % records) * outcomes + i / records] = value as f64 / out_of;
        }
    }
    Ok(out)
}

/// The counts outcome by outcome (all records' first outcome, then all second ones, ...): numbers
/// of one outcome are alike, and zstd finds more to share.
fn columns(counts: &[u32], outcomes: usize) -> Vec<u32> {
    let records = counts.len() / outcomes;
    (0..outcomes).flat_map(|k| (0..records).map(move |record| counts[record * outcomes + k])).collect()
}

/// Sizes of the sections of a file, for reports: (tag, stored bytes, raw bytes, filter).
pub fn section_sizes(bytes: &[u8]) -> Result<Vec<(String, usize, u64, u8)>, Error> {
    let file = Container::parse(bytes)?;
    Ok(file.sections.iter().map(|s: &Section| (String::from_utf8_lossy(&s.tag).into_owned(), s.stored.len(), s.raw_len, s.filter)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_way_table_round_trips_bit_for_bit() {
        let Ok(hrc) = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/2wh.dat")) else { return };
        let hrc = &hrc[..];
        let counts = Counts::from_hrc(hrc).unwrap();
        let file = counts.to_bytes(3);
        let back = Counts::from_bytes(&file).unwrap();
        assert_eq!(back, counts);
        let doubles = back.doubles(true);
        for (i, b) in hrc.chunks_exact(8).enumerate() {
            assert_eq!(doubles[i].to_bits(), u64::from_le_bytes(b.try_into().unwrap()), "entry {i}");
        }
        // theta's own numbers are the quotients.
        let own = back.doubles(false);
        assert!(own.iter().zip(&back.counts).all(|(&d, &c)| d == c as f64 / TOTAL_2 as f64));
    }

    /// [`table_doubles`] gives [`Counts::doubles`] bit for bit, for the
    /// files theta ships (dense corrections in 3wh, sparse in 2wh) and the other filters.
    #[test]
    fn direct_doubles_match_counts() {
        let two = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/2wh.tdat")).unwrap();
        let three = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/3wh.tdat")).unwrap();
        let small = Counts::from_bytes(&two).unwrap();
        // Re-encoded without compression and with the other layouts best_section may pick.
        let raw_file = small.to_bytes(0);
        for bytes in [&two[..], &three[..], &raw_file[..]] {
            let counts = Counts::from_bytes(bytes).unwrap();
            let want = counts.doubles(false);
            let got = table_doubles(bytes).unwrap();
            assert_eq!(want.len(), got.len());
            assert!(want.iter().zip(&got).all(|(a, b)| a.to_bits() == b.to_bits()));
        }
        let bits = Counts::from_counts(3, small.counts.iter().map(|&c| c & 0x7f).collect(), Some(small.ulps.clone())).unwrap();
        let meta = Container::parse(&raw_file).unwrap().meta;
        let file = Container { kind: KIND_EQUITY, meta, sections: vec![
            Section::build(b"CNTS", super::super::FILTER_BITS, 7, bits.counts.len() as u64, &super::super::pack_bits(columns(&bits.counts, 3), 7), 3),
        ] };
        let bytes = file.to_bytes();
        let got = table_doubles(&bytes).unwrap();
        assert!(bits.doubles(false).iter().zip(&got).all(|(a, b)| a.to_bits() == b.to_bits()));
        for k in ["outcomes", "total"] {
            let mut meta = file.meta.clone();
            meta.as_object_mut().unwrap().remove(k);
            assert!(table_doubles(&Container { kind: KIND_EQUITY, meta, sections: vec![] }.to_bytes()).unwrap_err().to_string().contains(k));
        }
    }
}
