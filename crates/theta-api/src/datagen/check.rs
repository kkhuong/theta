//! The re-solve check (`theta datagen resolve-check`, run by .github/workflows/fleet-resolve.yml): for every shard
//! not checked before, validate every record and re-solve about 1 % of them with today's code from the record's own
//! complete spot (`inputs`, `run`), on the other device when asked, flagging outputs that disagree beyond the two
//! solves' error bars ([`compare`]). The result (counts only, no values) is what the fleet page shows.

use super::blocks::Blocks;
use super::form::Spot;
use super::hub::Store;
use super::mixes::{self, Mix};
use super::record::{self, Expect};
use super::shard::{self, ShardName};
use super::arrays;
use super::solve::{Outputs, Solved};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A record is re-solved when its (mix, number) hash falls in the first `per_10000` of 10,000 (the same choice
/// on every run and machine).
pub fn chosen(mix: u32, n: u64, per_10000: u64) -> bool {
    let h = mixes::sha256_hex(format!("{mix}:{n}").as_bytes());
    u64::from_str_radix(&h[..8], 16).unwrap_or(0) % 10_000 < per_10000
}

/// A re-solve compared with the record: per player the range-weighted mean |ev - ev'| over the combos, and the
/// error bar the two solves allow (the weighted mean of both solves' br - ev, plus `tolerance`), all as % of the
/// pot; the worse player. They agree when the difference is within the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub diff_pct: f64,
    pub bar_pct: f64,
    pub agree: bool,
}

pub fn compare(spot: &Spot, old: &Outputs, new: &Outputs, tolerance_pct: f64) -> Result<Comparison, String> {
    if old.level != "combo" || new.level != "combo" || old.n != new.n || old.players.len() != new.players.len() {
        return Err("outputs of different shapes".into());
    }
    if old.fingerprint != new.fingerprint {
        return Err(format!("another game was built from the record's list: fingerprint {} there, {} here", old.fingerprint, new.fingerprint));
    }
    let v = spot.view()?;
    let order = arrays::unblocked_combos(&arrays::board_cards(&v.board)?);
    let (w, pot) = (&v.weights, v.pot);
    let (mut diff, mut bar) = (0.0f64, 0.0f64);
    let mut agree = true;
    for (p, weights) in w.iter().enumerate().take(old.players.len()) {
        let get = |o: &Outputs, br: bool| -> Result<Vec<f32>, String> {
            let pl = &o.players[p];
            arrays::to_f32s(if br { pl.br.as_deref().ok_or("br missing")? } else { &pl.ev })
        };
        let (e0, e1, b0, b1) = (get(old, false)?, get(new, false)?, get(old, true)?, get(new, true)?);
        let (mut num, mut gap, mut den) = (0.0, 0.0, 0.0);
        for (k, &c) in order.iter().enumerate().filter(|(_, &c)| weights[c] > 0.0) {
            let wk = weights[c] as f64;
            num += wk * (e0[k] as f64 - e1[k] as f64).abs();
            gap += wk * ((b0[k] - e0[k]).max(0.0) as f64 + (b1[k] - e1[k]).max(0.0) as f64);
            den += wk;
        }
        let (d, b) = if den > 0.0 { (100.0 * num / den / pot, 100.0 * gap / den / pot + tolerance_pct) } else { (0.0, tolerance_pct) };
        // NaN never agrees.
        if d.partial_cmp(&b).is_none_or(|o| o.is_gt()) {
            agree = false;
        }
        diff = diff.max(d);
        bar = bar.max(b);
    }
    Ok(Comparison { diff_pct: diff, bar_pct: bar, agree })
}

/// The re-solver: a record's spot and the device that made it (to solve on the other one).
pub type ResolveFn<'a> = &'a dyn Fn(&Spot, &str) -> Result<Solved, String>;

/// A record solved again and compared ([`resolve_one`]).
#[derive(Serialize)]
pub struct Again {
    shard: String,
    pub mix: u32,
    pub n: u64,
    pub device: String,
    resolved_on: String,
    pub diff_pct: f64,
    pub bar_pct: f64,
    pub agree: bool,
}

/// Re-solves one record of the dataset outside block `not_block` (datagen-ci): the `pick`-th shard (mod their
/// count) of an open or proposed mix, its first record with combo outputs. None when there is none yet.
#[allow(clippy::too_many_arguments)]
pub fn resolve_one(store: &dyn Store, mixes: &[Mix], blocks: &Blocks, not_block: u64, pick: u64, tolerance_pct: f64, solve: ResolveFn, scratch: &std::path::Path) -> Result<Option<Again>, String> {
    let mut shards: Vec<ShardName> = store.list("data")?.iter().filter_map(|f| ShardName::parse(&f.path)).filter(|s| s.block != not_block).collect();
    if shards.is_empty() {
        return Ok(None);
    }
    shards.sort_by_key(|s| s.path());
    let s = &shards[(pick % shards.len() as u64) as usize];
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let local = scratch.join(s.file());
    store.fetch(&s.path(), &local)?;
    let lines = shard::read_lines(&local);
    std::fs::remove_file(&local).ok();
    for line in lines? {
        if record::validate_line(&line, mixes, blocks, &Expect::default()).is_err() {
            continue;
        }
        let rec: record::Record = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        let Some(old) = rec.outputs.as_ref().filter(|x| x.level == "combo") else { continue };
        let out = solve(&rec.spot, &rec.device)?;
        let c = compare(&rec.spot, old, &out.outputs, tolerance_for(tolerance_pct, &rec, out.device))?;
        return Ok(Some(Again { shard: s.path(), mix: rec.mix, n: rec.n, device: rec.device.clone(), resolved_on: out.device.to_string(), diff_pct: c.diff_pct, bar_pct: c.bar_pct, agree: c.agree }));
    }
    Ok(None)
}

/// The re-solve's slack for a record (device rule 5): the base for CPU vs CPU; twice it when either side is a
/// GPU f32-sums solve (f32 cancellation at inner nodes); 1.5x for split-sums GPU solves.
pub fn tolerance_for(base: f64, rec: &record::Record, resolved_on: &str) -> f64 {
    let made = match (rec.device.as_str(), rec.gpu_sums.as_deref()) {
        ("gpu", Some("split")) => 1.5,
        ("gpu", _) => 2.0,
        _ => 1.0,
    };
    let again = if resolved_on == "gpu" { 2.0 } else { 1.0 };
    base * f64::max(made, again)
}

pub struct CheckOptions {
    /// Re-solve this many records in 10,000 (100: 1 %).
    pub per_10000: u64,
    /// At most this many new shards per run (the rest next time).
    pub max_shards: usize,
    /// Slack on top of the solves' own error bars, % of the pot.
    pub tolerance: f64,
    pub git: String,
}

/// The result of a check, as its file has it: of every run so far.
#[derive(Serialize, Deserialize, Default)]
pub struct Checked {
    generated: u64,
    git: String,
    per_10000: u64,
    tolerance: f64,
    pub new_shards: usize,
    /// The shards seen, by their paths.
    checked: Vec<String>,
    mixes: BTreeMap<String, OfAMix>,
}

/// What came of a mix's records.
#[derive(Serialize, Deserialize, Default)]
struct OfAMix {
    validated: u64,
    /// By the refusal's code, in the order they were met.
    refused: serde_json::Map<String, Value>,
    resolved: u64,
    disagreements: u64,
    failed: u64,
    /// The largest differences, the largest first.
    worst: Vec<Resolved>,
    /// Of a kind this build does not know.
    #[serde(default, skip_serializing_if = "none")]
    passed_over: u64,
}

fn none(n: &u64) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize)]
struct Resolved {
    n: u64,
    diff: f64,
    bar: f64,
    device: String,
    resolved_on: String,
}

/// How many of the largest differences are kept.
const WORST: usize = 5;

impl OfAMix {
    fn refuse(&mut self, code: &str) {
        let n = self.refused.get(code).and_then(Value::as_u64).unwrap_or(0);
        self.refused.insert(code.into(), json!(n + 1));
    }
}

impl Checked {
    pub fn disagreements(&self) -> u64 {
        self.mixes.values().map(|m| m.disagreements).sum()
    }
}

/// Runs the check over the shards `previous` (the last result) has not seen; returns the new cumulative result.
pub fn run(store: &dyn Store, mixes: &[Mix], blocks: &Blocks, previous: Option<Checked>, o: &CheckOptions, solve: ResolveFn, scratch: &std::path::Path) -> Result<Checked, String> {
    let Checked { mut checked, mixes: mut per_mix, .. } = previous.unwrap_or_default();
    let seen: std::collections::HashSet<String> = checked.iter().cloned().collect();
    let mut todo: Vec<ShardName> = store.list("data")?.iter().filter_map(|f| ShardName::parse(&f.path)).filter(|s| !seen.contains(&s.path())).collect();
    todo.sort_by_key(|s| (s.mix, s.block, s.slot, s.first));
    todo.truncate(o.max_shards);
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    for s in &todo {
        let local = scratch.join(s.file());
        store.fetch(&s.path(), &local)?;
        let header = shard::read_header(&local);
        let lines = shard::read_lines(&local);
        std::fs::remove_file(&local).ok();
        let entry = per_mix.entry(s.mix.to_string()).or_default();
        let expect = Expect { mix: Some(s.mix), block: Some(s.block), slot: Some((s.slot, s.of)), ..Default::default() };
        // A shard whose header (kind, tags, numbers) does not match its folder and mix: none of its records count.
        if let Err(r) = header.map_err(record::Refusal::Schema).and_then(|h| record::check_shard(h.as_ref(), Some(s), mixes, &expect).and_then(|_| lines.as_ref().map_or(Ok(()), |l| record::check_lines(h.as_ref(), l)))) {
            entry.refuse(&format!("shard_{}", r.code()));
            eprintln!("{}: {r}", s.path());
            checked.push(s.path());
            continue;
        }
        let lines = match lines {
            Ok(l) => l,
            Err(e) => {
                entry.refuse("unreadable_shard");
                eprintln!("{}: {e}", s.path());
                checked.push(s.path());
                continue;
            }
        };
        for line in lines {
            let v = match record::validate_line(&line, mixes, blocks, &expect) {
                // A kind this build does not know: passed over, no fault of the record.
                Err(r) if r.passed_over() => {
                    entry.passed_over += 1;
                    continue;
                }
                Err(r) => {
                    entry.refuse(r.code());
                    continue;
                }
                Ok(v) => v,
            };
            entry.validated += 1;
            if v.failed || !chosen(v.mix, v.n, o.per_10000) {
                continue;
            }
            // Re-solved from the record's own complete spot alone.
            let rec: record::Record = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            let Some(old) = rec.outputs.as_ref().filter(|x| x.level == "combo") else { continue };
            match solve(&rec.spot, &rec.device) {
                Ok(out) => {
                    entry.resolved += 1;
                    let c = compare(&rec.spot, old, &out.outputs, tolerance_for(o.tolerance, &rec, out.device)).unwrap_or(Comparison { diff_pct: f64::INFINITY, bar_pct: 0.0, agree: false });
                    if !c.agree {
                        entry.disagreements += 1;
                    }
                    let d = c.diff_pct;
                    entry.worst.push(Resolved { n: v.n, diff: if d.is_finite() { d } else { 1e9 }, bar: c.bar_pct, device: rec.device.clone(), resolved_on: out.device.to_string() });
                    entry.worst.sort_by(|a, b| b.diff.total_cmp(&a.diff));
                    entry.worst.truncate(WORST);
                }
                Err(e) => {
                    entry.failed += 1;
                    eprintln!("re-solve {} of mix {}: {e}", v.n, v.mix);
                }
            }
        }
        checked.push(s.path());
    }
    Ok(Checked { generated: super::worker::now() as u64, git: o.git.clone(), per_10000: o.per_10000, tolerance: o.tolerance, new_shards: todo.len(), checked, mixes: per_mix })
}
