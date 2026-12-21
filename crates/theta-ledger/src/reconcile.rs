//! Reconcile: read output JSONL files (one JSON object per line, spot number under a key, default `n`), mark their spots
//! done in the ledger, find duplicates (the same number twice, in one file or across files) and keep one line each, and
//! list what is still missing.
//!
//! Which duplicate is kept: the line with the lowest `exploitability_pct` (the better solve); on a tie or when the field
//! is missing, the first one in the order the files were given; a real line beats a `"skipped":` line (leafnet3_data writes
//! those for spots over its memory cap: they are marked skipped in the ledger, not done). A half-written last line is ignored.

use crate::intervals::IntervalSet;
use crate::ledger::{err, Ledger, Result};
use crate::state::{Event, Span};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Report {
    pub files: usize,
    pub lines: u64,
    /// Complete lines without a readable spot number.
    pub bad_lines: u64,
    pub torn_tails: u64,
    pub unique: u64,
    /// (number, copies) for numbers seen more than once.
    pub duplicates: Vec<(u64, u32)>,
    /// Numbers newly marked done / that the ledger already had done.
    pub newly_done: u64,
    /// Numbers whose only line is a "skipped" line: marked skipped in the ledger, not done.
    pub skipped: u64,
    pub already_done: u64,
    /// Numbers outside the dataset's space (below base or at/above limit): reported, not marked.
    pub outside: Vec<u64>,
    /// Unfinished numbers below the frontier after this reconcile.
    pub gaps: Vec<Span>,
    /// Lines written to the merged file.
    pub merged: Option<u64>,
}

impl Report {
    pub fn gap_count(&self) -> u64 {
        self.gaps.iter().map(|g| g.1 - g.0).sum()
    }
}

struct Pick {
    file: usize,
    line: u64,
    score: f64,
    skipped: bool,
}

/// The spot number of a line: the fast path reads `{"<key>":123,`; otherwise the line is parsed.
pub fn spot_number(line: &str, key: &str) -> Option<u64> {
    let pre = format!("{{\"{key}\":");
    if let Some(rest) = line.strip_prefix(&pre) {
        let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return digits.parse().ok();
        }
    }
    serde_json::from_str::<serde_json::Value>(line).ok()?.get(key)?.as_u64()
}

fn exploitability(line: &str) -> f64 {
    let k = "\"exploitability_pct\":";
    line.find(k)
        .and_then(|i| {
            let rest = line[i + k.len()..].trim_start();
            let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))).unwrap_or(rest.len());
            rest[..end].parse().ok()
        })
        .unwrap_or(f64::INFINITY)
}

fn lines_of(path: &Path) -> Result<impl Iterator<Item = (u64, String, bool)>> {
    let f = std::fs::File::open(path).map_err(|e| std::io::Error::other(format!("{}: {e}", path.display())))?;
    let mut r = BufReader::new(f);
    let mut i = 0u64;
    Ok(std::iter::from_fn(move || {
        let mut s = String::new();
        match r.read_line(&mut s) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                let complete = s.ends_with('\n');
                i += 1;
                Some((i - 1, s.trim_end().to_string(), complete))
            }
        }
    }))
}

/// Reads `files`, marks their spots done in `ledger` for dataset `ds`, optionally writes the merged, de-duplicated lines
/// to `merge_out` (file order, one line per number), and reports. `key`: the JSON field holding the number.
pub fn reconcile(ledger: &mut Ledger, ds: &str, files: &[PathBuf], key: &str, merge_out: Option<&Path>) -> Result<Report> {
    let mut rep = Report { files: files.len(), ..Default::default() };
    let mut best: HashMap<u64, Pick> = HashMap::new();
    let mut copies: HashMap<u64, u32> = HashMap::new();
    for (fi, path) in files.iter().enumerate() {
        for (li, line, complete) in lines_of(path)? {
            if !complete {
                rep.torn_tails += 1;
                continue;
            }
            if line.is_empty() {
                continue;
            }
            rep.lines += 1;
            let Some(n) = spot_number(&line, key) else {
                rep.bad_lines += 1;
                continue;
            };
            *copies.entry(n).or_insert(0) += 1;
            // A line that says `"skipped":` (leafnet3_data) is no solve: any real line for the number beats it.
            let skipped = line.contains("\"skipped\":");
            let score = if skipped { f64::INFINITY } else { exploitability(&line) };
            match best.get(&n) {
                Some(p) if (p.skipped, p.score) <= (skipped, score) => {}
                _ => {
                    best.insert(n, Pick { file: fi, line: li, score, skipped });
                }
            }
        }
    }
    rep.unique = best.len() as u64;
    let mut dups: Vec<(u64, u32)> = copies.iter().filter(|(_, &c)| c > 1).map(|(&n, &c)| (n, c)).collect();
    dups.sort_unstable();
    rep.duplicates = dups;

    let mut nums: Vec<u64> = best.keys().copied().collect();
    nums.sort_unstable();
    let label = files.iter().map(|p| p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).collect::<Vec<_>>().join(",");
    ledger.transact(true, |s| {
        let Some(d) = s.datasets.get(ds) else { return err(format!("unknown dataset {ds} (define it first: init)")) };
        let end = d.limit.unwrap_or(u64::MAX);
        let (mut events, mut new_set, mut skip_set) = (Vec::new(), IntervalSet::default(), IntervalSet::default());
        for &n in &nums {
            if n < d.base || n >= end {
                rep.outside.push(n);
            } else if best[&n].skipped {
                if !d.skipped.contains(n) && !d.done.contains(n) {
                    rep.skipped += 1;
                    skip_set.insert(n, n + 1);
                }
            } else if d.done.contains(n) {
                rep.already_done += 1;
            } else {
                rep.newly_done += 1;
                new_set.insert(n, n + 1);
            }
        }
        for (a, b) in new_set.iter() {
            events.push(Event::Done { ds: ds.into(), a, b, id: None, until: None, src: Some(label.clone()) });
        }
        for (a, b) in skip_set.iter() {
            events.push(Event::Skip { ds: ds.into(), a, b, why: format!("skipped line in {label}") });
        }
        Ok(((), events))
    })?;
    rep.gaps = ledger.gaps(ds, None)?;

    if let Some(out) = merge_out {
        let tmp = out.with_extension("merge-tmp");
        let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        let mut written = 0u64;
        for (fi, path) in files.iter().enumerate() {
            for (li, line, complete) in lines_of(path)? {
                if !complete || line.is_empty() {
                    continue;
                }
                let Some(n) = spot_number(&line, key) else { continue };
                if best.get(&n).is_some_and(|p| p.file == fi && p.line == li) {
                    writeln!(w, "{line}")?;
                    written += 1;
                }
            }
        }
        w.flush()?;
        drop(w);
        std::fs::rename(&tmp, out)?;
        rep.merged = Some(written);
    }
    Ok(rep)
}
