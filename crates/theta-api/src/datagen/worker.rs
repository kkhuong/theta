//! The fleet worker: slot k of S of a block makes its numbers in order, skips what is already uploaded, resumes a
//! partial shard, uploads shards as they fill, writes a status file every few minutes and stops cleanly (a final
//! upload) on a STOP file.
//!
//! Local layout (`--work DIR`): `mix-<m>/block-<b>/slot-<k>-of-<S>/partial.jsonl` (the shard being written, one
//! whole record per line), `.../ready/*.jsonl.zst` (closed shards not yet uploaded), `status/<m>-<b>-<k>.json`,
//! and `control/STOP` or `control/STOP-<b>-<k>` (local stop files). In the dataset: `data/...` shards
//! ([`super::shard`]), `status/<m>-<b>-<k>.json` (uploaded with every shard and at least every
//! `status_upload_seconds`), and `control/STOP` / `control/STOP-<b>-<k>` (the owner's remote stop).

use super::blocks::{Blocks, Slot};
use super::inputs::Inputs;
use super::hub::Store;
use super::mixes::{Kind, Mix};
use super::record::{self, Expect, Record};
use super::shard::{self, ShardName};
use super::solve::Solved;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub struct Options {
    pub mix: u32,
    pub block: u64,
    pub slot: u64,
    pub of: u64,
    pub work: PathBuf,
    /// A machine class (runpod-rtx4090, mac-m3pro, ...); never a host name.
    pub machine: String,
    /// What this program is built from (`labels::built`).
    pub built: super::labels::Built,
    /// Run a proposed mix (tests, trial runs).
    pub allow_proposed: bool,
    /// Stop after this many spots in this run.
    pub max_spots: Option<u64>,
    /// Stop at this time (unix seconds).
    pub stop_at: Option<f64>,
    /// Close a shard at this many bytes of JSON lines, or after this many seconds.
    pub shard_bytes: u64,
    pub shard_seconds: f64,
    /// Write the local status file this often; upload it at least this often.
    pub status_seconds: f64,
    pub status_upload_seconds: f64,
    /// Look for a remote STOP this often.
    pub control_seconds: f64,
}

impl Options {
    pub fn new(mix: u32, block: u64, slot: u64, of: u64, work: PathBuf, built: super::labels::Built) -> Options {
        Options {
            mix,
            block,
            slot,
            of,
            work,
            machine: "unknown".into(),
            built,
            allow_proposed: false,
            max_spots: None,
            stop_at: None,
            shard_bytes: 400 << 20,
            shard_seconds: 3600.0,
            status_seconds: 120.0,
            status_upload_seconds: 1800.0,
            control_seconds: 300.0,
        }
    }
}

/// The status file (`status/<mix>-<block>-<slot>.json`): what the fleet page reads.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Status {
    pub schema: u32,
    pub mix: u32,
    /// What kind of data (the mix's tags; the fleet page filters and groups by them).
    pub tags: super::mixes::Tags,
    pub block: u64,
    pub slot: u64,
    pub of: u64,
    pub machine: String,
    pub device: String,
    pub git: String,
    /// running, stopped (STOP file), finished (block done), limit (max spots / stop time), error.
    pub state: String,
    pub started: f64,
    pub heartbeat: f64,
    /// Numbers of this slot covered by uploaded shards before this run, and records made in this run.
    pub done_before: u64,
    pub done_run: u64,
    pub skipped_run: u64,
    /// Records of this run without converged outputs, by reason: "solve failed" (kept with `error`), the rule its values break ("invariant", "nan_label")
    /// (outputs refused by the validator, kept with `error`), "unconverged" (kept with converged false).
    #[serde(default)]
    pub skipped_by_reason: std::collections::BTreeMap<String, u64>,
    /// Records of this run per region (`spr<lo>-<hi>/<pot_players>p/w<range size %>/<payoff>`) and device (cpu,
    /// gpu): where GPU and CPU labels sit (the fleet page shows it; a mix that mixes devices must agree per region).
    #[serde(default)]
    pub device_by_region: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u64>>,
    pub errors_run: u64,
    /// Records per hour in this run.
    pub rate_per_hour: f64,
    pub next_number: Option<u64>,
    pub uploaded_shards_run: u64,
    pub pending_shards: u64,
    #[serde(default)]
    pub last_error: Option<String>,
    /// What this machine costs per hour (US dollars; from THETA_DATAGEN_USD_PER_HOUR, set by runpod.sh from the pod's
    /// price) and what this run has cost so far (rate x run time): the fleet page shows spend and cost per 1,000
    /// records. None when the rate is not known (a Mac, a dry run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd_per_hour: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd_run: Option<f64>,
}

/// The hourly price from an environment value: a finite number from 0 to 100, else None (never a guess).
pub fn parse_usd_per_hour(v: Option<&str>) -> Option<f64> {
    let x: f64 = v?.trim().parse().ok()?;
    (x.is_finite() && (0.0..=100.0).contains(&x)).then_some(x)
}

/// A run's cost so far: rate x seconds / 3,600, in dollars rounded to a cent tenth.
pub fn run_cost_usd(rate: f64, started: f64, heartbeat: f64) -> f64 {
    (rate * (heartbeat - started).max(0.0) / 3600.0 * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod spend_tests {
    use super::*;
    #[test]
    fn the_hourly_price_is_read_strictly_and_the_cost_follows_the_run_time() {
        assert_eq!(parse_usd_per_hour(Some("0.39")), Some(0.39));
        assert_eq!(parse_usd_per_hour(Some(" 2 ")), Some(2.0));
        for bad in ["", "abc", "-1", "NaN", "inf", "1000"] {
            assert_eq!(parse_usd_per_hour(Some(bad)), None, "{bad}");
        }
        assert_eq!(parse_usd_per_hour(None), None);
        assert_eq!(run_cost_usd(1.2, 100.0, 100.0 + 1800.0), 0.6);
        assert_eq!(run_cost_usd(1.2, 100.0, 50.0), 0.0);
    }
}

/// What one run did.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub state: String,
    pub made: u64,
    pub skipped: u64,
    pub errors: u64,
    pub uploaded: Vec<String>,
    pub resumed_from: Option<u64>,
    pub pending: u64,
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The solver the worker calls (the real one: [`super::solve::solve_inputs`] on a device; tests pass their own).
/// It reads the record's inputs only.
pub type SolveFn<'a> = &'a dyn Fn(&Inputs) -> Result<Solved, String>;

struct Run<'a> {
    o: &'a Options,
    mix: &'a Mix,
    mixes: &'a [Mix],
    blocks: &'a Blocks,
    store: &'a dyn Store,
    dir: PathBuf,
    status: Status,
    uploaded: Vec<String>,
    device: String,
}

impl Run<'_> {
    fn partial(&self) -> PathBuf {
        self.dir.join("partial.jsonl")
    }
    fn ready(&self) -> PathBuf {
        self.dir.join("ready")
    }
    fn status_name(&self) -> String {
        format!("{}-{}-{}.json", self.o.mix, self.o.block, self.o.slot)
    }
    fn status_local(&self) -> PathBuf {
        self.o.work.join("status").join(self.status_name())
    }
    fn expect(&self) -> Expect {
        Expect { mix: Some(self.o.mix), block: Some(self.o.block), slot: Some((self.o.slot, self.o.of)), ..Default::default() }
    }

    fn write_status(&mut self) -> Result<(), String> {
        self.status.heartbeat = now();
        let elapsed = (self.status.heartbeat - self.status.started).max(1.0);
        self.status.rate_per_hour = (self.status.done_run as f64) * 3600.0 / elapsed;
        self.status.cost_usd_run = self.status.usd_per_hour.map(|r| run_cost_usd(r, self.status.started, self.status.heartbeat));
        self.status.pending_shards = ready_shards(&self.ready(), self.o, &self.mix.tags.path()).len() as u64;
        let p = self.status_local();
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&self.status).unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }

    /// Closes the partial shard (if it has records) into ready/.
    fn close_partial(&mut self) -> Result<(), String> {
        let p = self.partial();
        let lines = if p.exists() { shard::read_lines(&p)? } else { vec![] };
        if lines.is_empty() {
            std::fs::remove_file(&p).ok();
            return Ok(());
        }
        let ns: Vec<u64> = lines.iter().map(|l| serde_json::from_str::<serde_json::Value>(l).ok().and_then(|v| v["n"].as_u64()).ok_or("partial.jsonl: a line without n")).collect::<Result<_, _>>()?;
        let name = ShardName { kind: self.mix.tags.path(), mix: self.o.mix, block: self.o.block, slot: self.o.slot, of: self.o.of, first: ns[0], last: *ns.last().unwrap(), count: ns.len() as u64 };
        std::fs::create_dir_all(self.ready()).map_err(|e| e.to_string())?;
        let (sum, _) = super::hub::file_sha256(&p)?;
        shard::compress(&p, &self.ready().join(name.file()), &record::shard_header(self.mix, &name, &sum))?;
        std::fs::remove_file(&p).map_err(|e| e.to_string())
    }

    /// Uploads every ready shard (each with the status file), oldest first; a failure leaves them for later.
    fn upload_ready(&mut self) -> Result<(), String> {
        for name in ready_shards(&self.ready(), self.o, &self.mix.tags.path()) {
            let local = self.ready().join(name.file());
            // Validate the header and every record once more before it leaves the machine.
            let expect = self.expect();
            let (header, lines) = (shard::read_header(&local)?, shard::read_lines(&local)?);
            record::check_shard(header.as_ref(), Some(&name), self.mixes, &expect).and_then(|_| record::check_lines(header.as_ref(), &lines)).map_err(|r| format!("{}: refused before upload: {r}", name.file()))?;
            for line in lines {
                record::validate_line(&line, self.mixes, self.blocks, &expect).map_err(|r| format!("{}: refused before upload: {r}", name.file()))?;
            }
            self.write_status()?;
            let files = vec![(name.path(), local.clone()), (format!("status/{}", self.status_name()), self.status_local())];
            self.store.commit(&files, &format!("datagen: {}, mix {} block {} slot {} of {}: {} records ({}-{})", self.mix.tags.label(), name.mix, name.block, name.slot, name.of, name.count, name.first, name.last))?;
            std::fs::remove_file(&local).map_err(|e| e.to_string())?;
            self.status.uploaded_shards_run += 1;
            self.uploaded.push(name.path());
        }
        Ok(())
    }

    fn upload_status(&mut self) -> Result<(), String> {
        self.write_status()?;
        let files = vec![(format!("status/{}", self.status_name()), self.status_local())];
        self.store.commit(&files, &format!("datagen: status {}", self.status_name()))
    }

    /// A STOP for every worker or for this block and slot, locally or (with `remote`) in the dataset.
    fn stop_requested(&self, remote: bool) -> Result<bool, String> {
        let mine = format!("STOP-{}-{}", self.o.block, self.o.slot);
        let local = self.o.work.join("control");
        if local.join("STOP").exists() || local.join(&mine).exists() {
            return Ok(true);
        }
        if remote {
            let files = self.store.list("control")?;
            return Ok(files.iter().any(|f| f.path == "control/STOP" || f.path == format!("control/{mine}")));
        }
        Ok(false)
    }
}

/// Closed shards of this worker waiting in `dir`, in number order (a name carries S and the numbers; the mix,
/// block and slot are the folder's).
fn ready_shards(dir: &Path, o: &Options, kind: &str) -> Vec<ShardName> {
    let prefix = ShardName::dir(kind, o.mix, o.block, o.slot);
    let mut v: Vec<ShardName> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str().and_then(|f| ShardName::parse(&format!("{prefix}/{f}")))).filter(|s| s.of == o.of).collect())
        .unwrap_or_default();
    v.sort_by_key(|s| s.first);
    v
}

/// Runs the worker until the block is done, a STOP, the limit, or an error.
pub fn run(o: &Options, mixes: &[Mix], blocks: &Blocks, store: &dyn Store, solve: SolveFn, device: &str) -> Result<Summary, String> {
    let mix = super::mixes::find(mixes, o.mix).ok_or_else(|| format!("mix {} is not in mixes.json", o.mix))?;
    match (mix.kind, mix.entry.status.as_str()) {
        (Kind::Legacy, _) => return Err("mix 0 (legacy) is never generated again".into()),
        (Kind::Import, _) => return Err(format!("mix {} is imported data (scripts/datagen/import_gtopen.sn), not solved by workers", o.mix)),
        (_, "closed") => return Err(format!("mix {} is closed", o.mix)),
        (_, "proposed") if !o.allow_proposed => return Err(format!("mix {} is only proposed (--allow-proposed for a trial)", o.mix)),
        _ => {}
    }
    if mix.entry.status == "open" {
        if let Err((_, text)) = super::preflight::run() {
            return Err(format!("the pre-flight gate does not pass (theta datagen preflight):\n{text}"));
        }
    }
    if device != "cpu" {
        return Err(format!("--device {device}: {}", super::preflight::GPU_REFUSED));
    }
    let policy = mix.tags.device_policy.split_whitespace().next().unwrap_or("");
    if !(policy == device || policy == "mixed") {
        return Err(format!("--device {device}: mix {} fixes its device policy to {policy:?}", o.mix));
    }
    if !super::labels::whole_commit(&o.built.git) {
        return Err(format!("built from {:?}: records name the whole commit of their program's checkout (40 hex digits)", o.built.git));
    }
    if o.built.clean {
        super::labels::Labels::builtin().allows(mix.label_version, &o.built.solver)?;
    } else if !o.allow_proposed || mix.entry.status != "proposed" || !store.keeps_private() {
        return Err("this program is not its checkout's commit (uncommitted changes, or built before the last one): commit and build again; a trial of a proposed mix may run into a folder (--allow-proposed --dry-run DIR)".into());
    }
    if mix.tags.visibility == "private" && !store.keeps_private() {
        return Err(format!("mix {} is private: its records stay on this machine (--dry-run DIR), never in {}", o.mix, store.describe()));
    }
    if o.machine.is_empty() || o.machine.len() > 64 || !o.machine.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("--machine: a class like runpod-rtx4090 (letters, digits, - and _)".into());
    }
    let slot = Slot::new(blocks, o.block, o.slot, o.of)?;
    let dir = o.work.join(format!("mix-{}/block-{}/slot-{}-of-{}", o.mix, o.block, o.slot, o.of));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // One process per slot folder (it has one partial file).
    let _lock = Lock::take(&dir.join("worker.lock"))?;

    // What the dataset already has for this block.
    let remote: Vec<ShardName> = store.list(&format!("data/{}/mix-{}/block-{}", mix.tags.path(), o.mix, o.block))?.iter().filter_map(|f| ShardName::parse(&f.path)).collect();
    if let Some(s) = remote.iter().find(|s| s.of != o.of) {
        return Err(format!("block {} already has shards made {} slots wide ({}); run with --of {} (a different stride would make the same numbers twice)", o.block, s.of, s.path(), s.of));
    }
    let mine: Vec<&ShardName> = remote.iter().filter(|s| s.slot == o.slot && slot.owns(s.first) && slot.owns(s.last)).collect();
    let done_before: u64 = mine.iter().map(|s| slot.index_of(s.last) - slot.index_of(s.first) + 1).sum();
    let mut covered: Option<u64> = mine.iter().map(|s| s.last).max();

    let mut run = Run {
        o,
        mix,
        mixes,
        blocks,
        store,
        dir,
        status: Status {
            schema: 1,
            mix: o.mix,
            tags: mix.tags.clone(),
            block: o.block,
            slot: o.slot,
            of: o.of,
            machine: o.machine.clone(),
            device: device.into(),
            git: o.built.git.clone(),
            state: "running".into(),
            started: now(),
            heartbeat: now(),
            done_before,
            done_run: 0,
            skipped_run: 0,
            skipped_by_reason: Default::default(),
            device_by_region: Default::default(),
            errors_run: 0,
            rate_per_hour: 0.0,
            next_number: None,
            uploaded_shards_run: 0,
            pending_shards: 0,
            last_error: None,
            usd_per_hour: parse_usd_per_hour(std::env::var("THETA_DATAGEN_USD_PER_HOUR").ok().as_deref()),
            cost_usd_run: None,
        },
        uploaded: vec![],
        device: device.into(),
    };

    // Ready shards the dataset already has (uploaded, then stopped before the local delete) are dropped; the
    // others are uploaded first.
    let remote_paths: std::collections::HashSet<String> = remote.iter().map(|s| s.path()).collect();
    for s in ready_shards(&run.ready(), o, &mix.tags.path()) {
        if remote_paths.contains(&s.path()) {
            std::fs::remove_file(run.ready().join(s.file())).ok();
        } else if slot.owns(s.first) && slot.owns(s.last) {
            covered = covered.max(Some(s.last));
        } else {
            return Err(format!("{}: a waiting shard that is not this slot's", s.file()));
        }
    }
    // The partial shard: drop a half-written line and any records already covered, then continue after it.
    let partial = run.partial();
    shard::drop_partial_line(&partial).map_err(|e| e.to_string())?;
    if partial.exists() {
        let lines = shard::read_lines(&partial)?;
        let mut keep = Vec::new();
        for l in lines {
            let v = record::validate_line(&l, mixes, blocks, &run.expect()).map_err(|r| format!("{}: {r} (move it away to start clean)", partial.display()))?;
            if covered.is_none_or(|c| v.n > c) {
                covered = Some(v.n);
                keep.push(l);
            }
        }
        let text: String = keep.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&partial, text).map_err(|e| e.to_string())?;
    }
    let resumed_from = covered;
    let mut i = covered.map(|c| slot.index_of(c) + 1).unwrap_or(0);
    if let Err(e) = run.upload_ready() {
        eprintln!("datagen: upload of waiting shards failed (kept, tried again later): {e}");
        run.status.errors_run += 1;
        run.status.last_error = Some(e);
    }

    let mut shard_started = now();
    let (mut last_status, mut last_upload, mut last_control) = (0.0, now(), f64::NEG_INFINITY);
    let mut made = 0u64;
    let state = loop {
        let t = now();
        let remote_check = t - last_control >= o.control_seconds;
        if remote_check {
            last_control = t;
        }
        match run.stop_requested(remote_check) {
            Ok(true) => break "stopped",
            Ok(false) => {}
            Err(e) => run.status.last_error = Some(format!("control: {e}")),
        }
        if o.stop_at.is_some_and(|s| t >= s) || o.max_spots.is_some_and(|m| made >= m) {
            break "limit";
        }
        let Some(n) = slot.nth(i).filter(|&n| mix.draw.as_ref().is_some_and(|d| d.has(n))) else { break "finished" };
        run.status.next_number = Some(n);
        i += 1;
        if blocks.reserved(o.mix, n).is_some() {
            continue;
        }
        let rec = make_record(&run, n, solve)?;
        // The worker's own check: a refusal here is a bug in the worker (never written).
        if let Err(r) = record::validate(&rec, mixes, blocks, &run.expect()) {
            return Err(format!("spot {n}: the worker made a record its validator refuses: {r}"));
        }
        let reason = match (&rec.error, &rec.outputs) {
            (Some(why), _) => Some(why.split(':').next().unwrap_or("other").to_string()),
            (None, Some(o)) if !o.converged => Some("unconverged".to_string()),
            _ => None,
        };
        if let Some(reason) = reason {
            run.status.skipped_run += 1;
            *run.status.skipped_by_reason.entry(reason).or_default() += 1;
        }
        *run.status.device_by_region.entry(region(&rec)).or_default().entry(rec.device.clone()).or_default() += 1;
        let line = record::to_line(&rec)?;
        shard::append_line(&partial, &line).map_err(|e| format!("{}: {e}", partial.display()))?;
        made += 1;
        run.status.done_run += 1;
        let size = std::fs::metadata(&partial).map(|m| m.len()).unwrap_or(0);
        if size >= o.shard_bytes || now() - shard_started >= o.shard_seconds {
            run.close_partial()?;
            shard_started = now();
            match run.upload_ready() {
                Ok(()) => last_upload = now(),
                Err(e) => {
                    eprintln!("datagen: upload failed (kept locally, tried again later): {e}");
                    run.status.errors_run += 1;
                    run.status.last_error = Some(e);
                }
            }
        }
        if now() - last_status >= o.status_seconds {
            last_status = now();
            run.write_status()?;
        }
        if now() - last_upload >= o.status_upload_seconds {
            last_upload = now();
            if let Err(e) = run.upload_status() {
                run.status.last_error = Some(e);
            }
        }
    };
    // Final upload: the partial shard and the status.
    run.close_partial()?;
    run.status.state = state.into();
    run.status.next_number = slot.nth(i);
    let upload = run.upload_ready().and_then(|_| run.upload_status());
    if let Err(e) = &upload {
        run.status.state = "error".into();
        run.status.last_error = Some(e.clone());
        run.write_status()?;
    }
    let pending = ready_shards(&run.ready(), o, &run.mix.tags.path()).len() as u64;
    let summary = Summary { state: run.status.state.clone(), made, skipped: run.status.skipped_run, errors: run.status.errors_run, uploaded: run.uploaded.clone(), resumed_from, pending };
    upload.map(|_| summary)
}

/// A record's region for device accounting: SPR bucket, players in the pot, the wider range's size bucket
/// (% of the 1,326 combos, by tens), payoff.
pub fn region(rec: &Record) -> String {
    let i = &rec.inputs;
    let spr = i.eff_stack_bb() / i.pot_bb;
    let b = [0.0, 1.0, 2.0, 4.0, 8.0, f64::INFINITY];
    let k = b.windows(2).position(|w| spr >= w[0] && spr < w[1]).unwrap_or(4);
    let width = i.solver_weights().ok().map(|w| w.iter().map(|r| r.iter().map(|&x| x as f64).sum::<f64>()).fold(0.0, f64::max) / 1326.0 * 100.0).unwrap_or(f64::NAN);
    format!("spr{}-{}/{}p/w{}/{}", b[k], if b[k + 1].is_finite() { b[k + 1].to_string() } else { "inf".into() }, i.players.len(), ((width / 10.0).floor() as i64 * 10).clamp(0, 90), i.payoff.kind)
}

/// Solves spot `n` and makes its record. A failed solve, or outputs that break an invariant, is kept as a record
/// with `error` (its number counts as done; never biased towards easy spots).
fn make_record(run: &Run, n: u64, solve: SolveFn) -> Result<Record, String> {
    let mix = run.mix;
    let inputs = Inputs::new(mix, n).map_err(|e| format!("spot {n}: {e}"))?;
    let started = now();
    let outcome = solve(&inputs);
    let mut rec = Record {
        schema: record::SCHEMA,
        requires: inputs.requires(),
        mix: mix.id(),
        mix_sha256: mix.entry.sha256.clone(),
        n,
        block: run.o.block,
        slot: run.o.slot,
        of: run.o.of,
        tags: run.mix.tags.clone(),
        inputs,
        outputs: None,
        error: None,
        code: run.o.built.clone(),
        label_version: mix.label_version,
        device: run.device.clone(),
        gpu_refused: None,
        gpu_sums: None,
        gpu_kernel: None,
        machine: run.o.machine.clone(),
        started,
        finished: 0.0,
        imported: None,
        sha256: String::new(),
    };
    match outcome {
        Err(e) => rec.error = Some(format!("solve failed: {e}")),
        Ok(out) => {
            rec.device = out.device.into();
            rec.gpu_refused = out.gpu_refused.clone();
            if out.device == "gpu" {
                rec.gpu_sums = out.gpu_sums.map(String::from);
                rec.gpu_kernel = Some(theta_postflop::gpu_multiway_route::backend().into());
            }
            if out.device == "gpu" && rec.inputs.players.len() > 2 {
                // The 3-player kernels do not report their sums mode yet (THETA_GPU3_DF): no 3-player GPU labels.
                rec.error = Some("gpu sums: 3-player GPU kernels do not report their sums mode yet".into());
            } else if out.device == "gpu" && out.gpu_sums != Some("split") {
                // GPU labels need split sums (f32 sums cancel at inner nodes; CubeCL on 32 KB shared memory falls
                // back to f32 for wide ranges): kept as a failed record, never as labels.
                rec.error = Some(format!("gpu sums: the solver used {:?}, GPU labels need split", out.gpu_sums));
            } else {
                match super::facts::check_outputs(&rec.inputs, &out.outputs, false) {
                    Ok(()) => rec.outputs = Some(out.outputs),
                    Err(r) => rec.error = Some(r.to_string()),
                }
            }
        }
    }
    rec.finished = now();
    Ok(rec)
}

/// A lock file held while the worker runs (created exclusively; removed on drop). One left by a worker that is
/// gone is taken over; one whose owner cannot be checked is left for a person.
struct Lock(PathBuf);

impl Lock {
    fn take(p: &Path) -> Result<Lock, String> {
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(p) {
                Ok(mut f) => {
                    use std::io::Write;
                    writeln!(f, "{}", std::process::id()).ok();
                    return Ok(Lock(p.to_path_buf()));
                }
                Err(_) => {
                    let pid = std::fs::read_to_string(p).unwrap_or_default();
                    if pid_alive(pid.trim()) {
                        return Err(format!("{} exists (worker pid {}): another worker runs this slot (or delete the file if it does not)", p.display(), pid.trim()));
                    }
                    eprintln!("datagen: {} was left by a worker that is gone (pid {}): taking it over", p.display(), pid.trim());
                    std::fs::remove_file(p).map_err(|e| e.to_string())?;
                }
            }
        }
        Err(format!("{}: could not take the lock", p.display()))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

/// Is a process with this pid running? (Unknown counts as running.)
fn pid_alive(pid: &str) -> bool {
    let Ok(pid) = pid.parse::<u32>() else { return true };
    if pid == std::process::id() {
        return true;
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(true)
    }
    #[cfg(not(unix))]
    {
        true
    }
}
