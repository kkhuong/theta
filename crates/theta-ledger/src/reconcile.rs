//! Reconcile: read output JSONL files (one JSON object per line, spot number under a key, default `n`), mark their spots
//! done in the ledger, find duplicates (the same number twice, in one file or across files) and keep one line each, and
//! list what is still missing.
//!
//! Label versions: the same spot number gives different labels under different settings (rounding mode, target, iteration
//! cap, engine commit). Each line's version is read from `ver_key` (default `label_version`; an opaque string; no field =
//! "unknown"). Lines with the same number AND version are duplicates; the same number under different versions is a
//! version conflict, reported separately (not a duplicate, and `--merge` keeps one line per version). A dataset created with
//! a version marks done only lines of that version or without one; lines of another version are reported stale.
//!
//! Which duplicate is kept: the line with the lowest `exploitability_pct` (the better solve); on a tie or when the field
//! is missing, the first one in the order the files were given; a real line beats a `"skipped":` line (leafnet3_data writes
//! those for spots over its memory cap: they are marked skipped in the ledger, not done). A half-written last line is ignored.

use crate::intervals::IntervalSet;
use crate::ledger::{err, Ledger, Result};
use crate::state::{Event, Span};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Report {
    pub files: usize,
    pub lines: u64,
    /// Complete lines without a readable spot number.
    pub bad_lines: u64,
    pub torn_tails: u64,
    /// Distinct spot numbers.
    pub unique: u64,
    /// (number, copies) for numbers seen more than once WITH THE SAME label version (plain duplicates).
    pub duplicates: Vec<(u64, u32)>,
    /// Numbers seen under different label versions: (number, the versions; "unknown" = the line has none). Not plain
    /// duplicates: the labels differ on purpose.
    pub version_conflicts: Vec<(u64, Vec<String>)>,
    /// Distinct (number, version) lines per label version ("unknown" for lines without one).
    pub by_version: BTreeMap<String, u64>,
    /// Lines per engine commit named inside object-form versions (reported only: a different commit alone is no conflict).
    pub commits: BTreeMap<String, u64>,
    /// Numbers whose lines all carry a version other than the dataset's: not marked done (stale data).
    pub stale: Vec<u64>,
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

type Key = (u64, Option<String>);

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
        let digits: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if !digits.is_empty() {
            return digits.parse().ok();
        }
    }
    serde_json::from_str::<serde_json::Value>(line)
        .ok()?
        .get(key)?
        .as_u64()
}

fn exploitability(line: &str) -> f64 {
    let k = "\"exploitability_pct\":";
    line.find(k)
        .and_then(|i| {
            let rest = line[i + k.len()..].trim_start();
            let end = rest
                .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
                .unwrap_or(rest.len());
            rest[..end].parse().ok()
        })
        .unwrap_or(f64::INFINITY)
}

fn lines_of(path: &Path) -> Result<impl Iterator<Item = (u64, String, bool)>> {
    let f = std::fs::File::open(path)
        .map_err(|e| std::io::Error::other(format!("{}: {e}", path.display())))?;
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
/// to `merge_out` (file order, one line per (number, label version)), and reports. `key`: the JSON field holding the number; `ver_key`: the field holding
/// the label version (an opaque string; lines without it are "unknown").
pub fn reconcile(
    ledger: &mut Ledger,
    ds: &str,
    files: &[PathBuf],
    key: &str,
    ver_key: &str,
    merge_out: Option<&Path>,
) -> Result<Report> {
    let mut rep = Report {
        files: files.len(),
        ..Default::default()
    };
    let mut best: HashMap<Key, Pick> = HashMap::new();
    let mut copies: HashMap<Key, u32> = HashMap::new();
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
            let vc = line_version_commit(&line, ver_key);
            if let Some((_, Some(c))) = &vc {
                *rep.commits.entry(c.clone()).or_insert(0) += 1;
            }
            let k: Key = (n, vc.map(|v| v.0));
            *copies.entry(k.clone()).or_insert(0) += 1;
            // A line that says `"skipped":` (leafnet3_data) is no solve: any real line for the number beats it.
            let skipped = line.contains("\"skipped\":");
            let score = if skipped {
                f64::INFINITY
            } else {
                exploitability(&line)
            };
            match best.get(&k) {
                Some(p) if (p.skipped, p.score) <= (skipped, score) => {}
                _ => {
                    best.insert(
                        k,
                        Pick {
                            file: fi,
                            line: li,
                            score,
                            skipped,
                        },
                    );
                }
            }
        }
    }
    // Per number: the lines it has, by label version.
    let mut per: BTreeMap<u64, Vec<(Option<String>, bool)>> = BTreeMap::new();
    for ((n, v), p) in &best {
        per.entry(*n).or_default().push((v.clone(), p.skipped));
        *rep.by_version
            .entry(v.clone().unwrap_or_else(|| "unknown".into()))
            .or_insert(0) += 1;
    }
    rep.unique = per.len() as u64;
    let mut dups: Vec<(u64, u32)> = copies
        .iter()
        .filter(|(_, &c)| c > 1)
        .map(|((n, _), &c)| (*n, c))
        .collect();
    dups.sort_unstable();
    rep.duplicates = dups;
    for (n, vs) in &per {
        if vs.len() > 1 {
            let mut names: Vec<String> = vs
                .iter()
                .map(|(v, _)| v.clone().unwrap_or_else(|| "unknown".into()))
                .collect();
            names.sort();
            rep.version_conflicts.push((*n, names));
        }
    }

    let label = files
        .iter()
        .map(|p| {
            p.file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(",");
    ledger.transact(true, |s| {
        let Some(d) = s.datasets.get(ds) else {
            return err(format!("unknown dataset {ds} (define it first: init)"));
        };
        let end = d.limit.unwrap_or(u64::MAX);
        let (mut events, mut new_set, mut skip_set) =
            (Vec::new(), IntervalSet::default(), IntervalSet::default());
        for (&n, vs) in &per {
            // A line counts for the dataset when its version is the dataset's, or unknown (readable, counted as unknown),
            // or when the dataset declares no version. Lines of another version are stale: not marked.
            let ok = |v: &Option<String>| d.ver.is_none() || v.is_none() || *v == d.ver;
            let real = vs.iter().any(|(v, sk)| !sk && ok(v));
            let skipped = vs.iter().any(|(v, sk)| *sk && ok(v));
            if n < d.base || n >= end {
                rep.outside.push(n);
            } else if real {
                if d.done.contains(n) {
                    rep.already_done += 1;
                } else {
                    rep.newly_done += 1;
                    new_set.insert(n, n + 1);
                }
            } else if skipped {
                if !d.skipped.contains(n) && !d.done.contains(n) {
                    rep.skipped += 1;
                    skip_set.insert(n, n + 1);
                }
            } else {
                rep.stale.push(n);
            }
        }
        for (a, b) in new_set.iter() {
            events.push(Event::Done {
                ds: ds.into(),
                a,
                b,
                id: None,
                until: None,
                src: Some(label.clone()),
            });
        }
        for (a, b) in skip_set.iter() {
            events.push(Event::Skip {
                ds: ds.into(),
                a,
                b,
                why: format!("skipped line in {label}"),
            });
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
                let Some(n) = spot_number(&line, key) else {
                    continue;
                };
                if best
                    .get(&(n, line_version(&line, ver_key)))
                    .is_some_and(|p| p.file == fi && p.line == li)
                {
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

/// The tree a heads-up line was made with when its version names none (`theta-label-version` 5ff2f35).
pub const HEADS_UP_TREE: &str = "f33_t75_r-_jam_cap2";

/// A label version as a canonical string. An object `{"rounding", "target_pct", "max_iterations", "engine_commit"}` becomes
/// `rounding=nearest target_pct=2 max_iterations=60 tree=f33_t75_r-_jam_cap2` (fixed key order, ` accuracy_of=largest gain` behind it where the version says so, `tree` compared as text; a missing key is `?`, except a missing tree on a HEADS-UP line (it has `"oop"` and `"ip"`), which is `f33_t75_r-_jam_cap2`; numbers as numbers, so 2 and
/// 2.0 agree) and its `engine_commit` (string or null) is returned beside it: the commit is reported but is not part of the
/// comparison. Any other JSON value (a plain string, a number) is its own text.
pub fn canonical_version(v: &serde_json::Value, heads_up: bool) -> (String, Option<String>) {
    use serde_json::Value;
    match v {
        Value::Object(o) => {
            let field = |k: &str| match o.get(k) {
                None | Some(Value::Null) => "?".to_string(),
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => {
                    n.as_f64().map_or_else(|| n.to_string(), |f| f.to_string())
                }
                Some(other) => other.to_string(),
            };
            // A missing tree is the heads-up default for heads-up lines only; for 3-way lines (and dataset versions) it stays "?".
            let tree = match o.get("tree") {
                None | Some(Value::Null) if heads_up => HEADS_UP_TREE.to_string(),
                _ => field("tree"),
            };
            // (Left out: a solve stopped by the mean of the two gains, as all for chips were until 2026-12-28.)
            let rule = match field("accuracy_of").as_str() {
                "?" | "mean gain" => String::new(),
                rule => format!(" accuracy_of={rule}"),
            };
            let key = format!(
                "rounding={} target_pct={} max_iterations={} tree={tree}{rule}",
                field("rounding"),
                field("target_pct"),
                field("max_iterations")
            );
            (
                key,
                o.get("engine_commit")
                    .and_then(|c| c.as_str())
                    .map(String::from),
            )
        }
        Value::String(s) => (s.clone(), None),
        other => (other.to_string(), None),
    }
}

/// Canonical form of a version given as text: JSON object text is canonicalised, anything else is kept as it is.
pub fn canonical_version_text(s: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(s) {
        Ok(v @ serde_json::Value::Object(_)) => canonical_version(&v, false).0,
        _ => s.to_string(),
    }
}

/// The label version of a line under `ver_key` (canonical string, engine commit); None when absent or null.
pub fn line_version_commit(line: &str, ver_key: &str) -> Option<(String, Option<String>)> {
    let k = format!("\"{ver_key}\":");
    let i = line.find(&k)?;
    let rest = line[i + k.len()..].trim_start();
    if let Some(s) = rest.strip_prefix('"') {
        let end = s.find('"')?;
        if !s[..end].contains('\\') {
            return Some((s[..end].to_string(), None));
        }
    }
    let v = serde_json::from_str::<serde_json::Value>(line).ok()?;
    match v.get(ver_key)? {
        serde_json::Value::Null => None,
        other => Some(canonical_version(
            other,
            line.contains("\"oop\":") && line.contains("\"ip\":"),
        )),
    }
}

/// `line_version_commit` without the commit.
pub fn line_version(line: &str, ver_key: &str) -> Option<String> {
    line_version_commit(line, ver_key).map(|v| v.0)
}
