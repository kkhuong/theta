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

impl Counts {
    /// From HRC's file (little-endian doubles). Fails unless every entry is within a few units in
    /// the last place of a count over the total.
    pub fn from_hrc(bytes: &[u8]) -> Result<Counts, String> {
        let (outcomes, total) = match bytes.len() {
            344_760 => (3, TOTAL_2),
            85_155_720 => (13, TOTAL_3),
            n => return Err(format!("{n} bytes is neither 2wh.dat nor 3wh.dat")),
        };
        let t = total as f64;
        let mut counts = Vec::with_capacity(bytes.len() / 8);
        let mut ulps = Vec::with_capacity(bytes.len() / 8);
        for (i, b) in bytes.chunks_exact(8).enumerate() {
            let d = f64::from_le_bytes(b.try_into().unwrap());
            let c = (d * t).round();
            if !(0.0..=u32::MAX as f64).contains(&c) {
                return Err(format!("entry {i} ({d}) is not a 32-bit count"));
            }
            let q = c / t;
            let delta = d.to_bits() as i64 - q.to_bits() as i64;
            let delta = i8::try_from(delta).ok().filter(|d| d.abs() <= 1).ok_or(format!("entry {i}: {d} is not within one unit of {c} / {total}"))?;
            counts.push(c as u32);
            ulps.push(delta);
        }
        Ok(Counts { outcomes, total, counts, ulps })
    }

    /// From counts alone (a table theta enumerated, `theta-data gen2`): theta's numbers only, and
    /// HRC's where `hrc_ulps` is given.
    pub fn from_counts(outcomes: usize, counts: Vec<u32>, hrc_ulps: Option<Vec<i8>>) -> Result<Counts, String> {
        let total = match outcomes {
            3 => TOTAL_2,
            13 => TOTAL_3,
            n => return Err(format!("{n} outcomes is neither the two-way nor the three-way table")),
        };
        let ulps = hrc_ulps.unwrap_or_else(|| vec![0; counts.len()]);
        if ulps.len() != counts.len() {
            return Err("counts and corrections differ in length".into());
        }
        Ok(Counts { outcomes, total, counts, ulps })
    }

    /// The table's doubles: `count / total`, or with `hrc` HRC's own numbers.
    pub fn doubles(&self, hrc: bool) -> Vec<f64> {
        let t = self.total as f64;
        if hrc {
            self.counts
                .iter()
                .zip(&self.ulps)
                .map(|(&c, &u)| f64::from_bits(((c as f64 / t).to_bits() as i64 + i64::from(u)) as u64))
                .collect()
        } else {
            self.counts.iter().map(|&c| c as f64 / t).collect()
        }
    }

    /// The file. `level` is zstd's (19 for the files theta ships, 0 for no compression).
    pub fn to_bytes(&self, level: i32) -> Vec<u8> {
        let name = if self.outcomes == 3 { "2wh" } else { "3wh" };
        let differing = self.ulps.iter().filter(|&&u| u != 0).count();
        let meta = serde_json::json!({
            "table": name,
            "outcomes": self.outcomes,
            "records": self.counts.len() / self.outcomes,
            "total": self.total.to_string(),
            "hrc_entries_off_by_one_ulp": differing,
            "about": "preflop all-in outcome counts; value = count / total; HRC's doubles = that +- ulps",
        });
        let mut file = Container::new(KIND_EQUITY, meta);
        file.sections.push(best_section(b"CNTS", &columns(&self.counts, self.outcomes), level));
        if differing > 0 {
            let dense = best_section(b"ULPS", &self.ulps.iter().map(|&u| (u + 1) as u32).collect::<Vec<_>>(), level);
            let mut gaps = Vec::with_capacity(differing);
            let mut signs = Vec::with_capacity(differing);
            let mut last = 0usize;
            for (i, &u) in self.ulps.iter().enumerate().filter(|(_, &u)| u != 0) {
                gaps.push((i - last) as u32);
                signs.push((u + 1) as u32);
                last = i;
            }
            let sparse = [best_section(b"ULPG", &gaps, level), best_section(b"ULPV", &signs, level)];
            if sparse.iter().map(|s| s.stored.len()).sum::<usize>() < dense.stored.len() {
                file.sections.extend(sparse);
            } else {
                file.sections.push(dense);
            }
        }
        file.to_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Counts, String> {
        let file = Container::parse(bytes)?;
        if file.kind != KIND_EQUITY {
            return Err(format!("a theta data file of kind {}, not an equity table", file.kind));
        }
        let outcomes = file.meta["outcomes"].as_u64().ok_or("the file does not say its number of outcomes")? as usize;
        let columns = file.section(b"CNTS")?.values()?;
        if columns.len() % outcomes.max(1) != 0 {
            return Err("the counts do not fill whole records".into());
        }
        let records = columns.len() / outcomes;
        let mut counts = vec![0u32; columns.len()];
        for (k, column) in columns.chunks_exact(records).enumerate() {
            for (r, &c) in column.iter().enumerate() {
                counts[r * outcomes + k] = c;
            }
        }
        let mut ulps = vec![0i8; counts.len()];
        let to_ulp = |v: u32| -> Result<i8, String> { (v <= 2).then(|| v as i8 - 1).ok_or_else(|| "a correction is out of range".to_string()) };
        if let Ok(dense) = file.section(b"ULPS") {
            let values = dense.values()?;
            if values.len() != counts.len() {
                return Err("the corrections do not match the counts".into());
            }
            for (u, v) in ulps.iter_mut().zip(values) {
                *u = to_ulp(v)?;
            }
        } else if let (Ok(gaps), Ok(signs)) = (file.section(b"ULPG"), file.section(b"ULPV")) {
            let mut at = 0usize;
            for (g, s) in gaps.values()?.into_iter().zip(signs.values()?) {
                at += g as usize;
                *ulps.get_mut(at).ok_or("a correction is past the end of the table")? = to_ulp(s)?;
            }
        }
        let table = Counts::from_counts(outcomes, counts, Some(ulps))?;
        let total: u64 = file.meta["total"].as_str().and_then(|t| t.parse().ok()).unwrap_or(0);
        if total != table.total {
            return Err(format!("the file's total {total} is not the {}-way total {}", if outcomes == 3 { 2 } else { 3 }, table.total));
        }
        Ok(table)
    }
}

/// The counts outcome by outcome (all records' first outcome, then all second ones, ...): numbers
/// of one outcome are alike, and zstd finds more to share.
fn columns(counts: &[u32], outcomes: usize) -> Vec<u32> {
    let records = counts.len() / outcomes;
    (0..outcomes).flat_map(|k| (0..records).map(move |r| counts[r * outcomes + k])).collect()
}

/// Sizes of the sections of a file, for reports: (tag, stored bytes, raw bytes, filter).
pub fn section_sizes(bytes: &[u8]) -> Result<Vec<(String, usize, u64, u8)>, String> {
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
}
