//! The `theta datagen` commands: `mixes`, `draw`, `validate`, `worker`, `check-secret`, `resolve-check`, `ci`,
//! `combo-order`, `pilot-targets`.

use super::blocks::Blocks;
use super::hub::{DryRunStore, HubStore, Store};
use super::mixes;
use super::record::{self, Expect};
use super::shard::{self, ShardName};
use super::worker::{self, Options};
use crate::Output;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

/// `theta datagen mixes`: the built-in mixes and blocks.
pub fn mixes_cmd() -> Result<Output, String> {
    let ms = mixes::builtin();
    let b = Blocks::builtin();
    let list: Vec<Value> = ms.iter().map(|m| json!({"id": m.id(), "name": m.entry.name, "status": m.entry.status, "target_records": m.entry.target_records, "sha256": m.entry.sha256})).collect();
    let text = ms.iter().map(|m| format!("mix {} {} ({}), sha256 {}\n", m.id(), m.entry.name, m.entry.status, &m.entry.sha256[..12.min(m.entry.sha256.len())])).collect::<String>()
        + &b.blocks.iter().map(|x| format!("block {} {}: {}..{}\n", x.block, x.kind, b.range(x.block).0, b.range(x.block).1 - 1)).collect::<String>()
        + &b.reserved.iter().map(|r| format!("reserved {}-{}: {}\n", r.from, r.to, r.why)).collect::<String>();
    Ok(Output { json: json!({"mixes": list, "blocks": serde_json::to_value(b).unwrap()}), text })
}

/// `theta datagen draw --mix M N [--count C]`: the spots, one canonical JSON line each.
pub fn draw_cmd(mix: u32, n: u64, count: u64) -> Result<Output, String> {
    let m = mixes::find(mixes::builtin(), mix).ok_or(format!("mix {mix} is not in mixes.json"))?;
    let d = m.draw.as_ref().ok_or("the legacy mix has no draw here")?;
    let spots: Vec<Value> = (n..n + count.max(1))
        .map(|k| match d {
            mixes::Draw::V1(d) => Ok(json!({"n": k, "spot": d.draw(k)})),
            mixes::Draw::V2(d) => Ok(json!({"n": k, "spot": d.draw(k)})),
            mixes::Draw::V3(d) => Ok(json!({"n": k, "spot": d.draw(k)})),
            _ => super::inputs::Inputs::new(m, k).map(|i| json!({"n": k, "spot": i})),
        })
        .collect::<Result<_, String>>()?;
    let text = spots.iter().map(|s| format!("{s}\n")).collect();
    Ok(Output { json: Value::Array(spots), text })
}

/// `theta datagen validate FILE...`: every record (.jsonl or .jsonl.zst; legacy lines as mix 0); counts per
/// refusal. Err (exit 1) when any line is refused.
pub fn validate_cmd(files: &[PathBuf], expect: &Expect) -> Result<Output, String> {
    let (ms, b) = (mixes::builtin(), Blocks::builtin());
    let mut seen: HashSet<(u32, u64)> = HashSet::new();
    let (mut ok, mut failed, mut unconverged, mut legacy) = (0u64, 0u64, 0u64, 0u64);
    let mut refused: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut examples: Vec<String> = Vec::new();
    // Records of kinds this build does not know, by reason; records with fields it does not know; spots it could not draw again.
    // Solves that did not reach their target, or failed, by the kind of data.
    let mut short: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let (mut passed_over, mut extra_fields, mut not_redrawn) = (BTreeMap::<String, u64>::new(), BTreeMap::<String, u64>::new(), 0u64);
    for f in files {
        let lines = shard::read_lines(f)?;
        // A shard's header: its kind, mix and numbers against its folder (when the path has the dataset layout).
        if f.extension().is_some_and(|e| e == "zst") {
            let comps: Vec<String> = f.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            let name = (comps.len() >= 8).then(|| ShardName::parse(&comps[comps.len() - 8..].join("/"))).flatten();
            let header = shard::read_header(f)?;
            if let Err(e) = record::check_shard(header.as_ref(), name.as_ref(), ms, expect).and_then(|_| record::check_lines(header.as_ref(), &lines)) {
                if e.passed_over() {
                    *passed_over.entry(e.to_string()).or_default() += lines.len() as u64;
                    continue;
                }
                *refused.entry(e.code()).or_default() += 1;
                examples.push(format!("{}: shard header: {e}", f.display()));
                continue;
            }
        }
        for (i, line) in lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let r = record::validate_line(line, ms, b, expect).and_then(|v| if seen.insert((v.mix, v.n)) { Ok(v) } else { Err(record::Refusal::Duplicate(format!("mix {} number {} again", v.mix, v.n))) });
            match r {
                Ok(v) => {
                    ok += 1;
                    failed += u64::from(v.failed);
                    unconverged += u64::from(v.unconverged && !v.failed);
                    legacy += u64::from(v.legacy);
                    let kind = mixes::find(ms, v.mix).map_or_else(String::new, |m| format!("mix {} ({})", v.mix, m.tags.path()));
                    let k = short.entry(kind).or_default();
                    *k = (k.0 + u64::from(v.failed || v.unconverged), k.1 + 1);
                    not_redrawn += u64::from(!v.legacy && !v.redrawn);
                    v.unknown_fields.into_iter().for_each(|k| *extra_fields.entry(k).or_default() += 1);
                }
                Err(e) if e.passed_over() => *passed_over.entry(e.to_string()).or_default() += 1,
                Err(e) => {
                    *refused.entry(e.code()).or_default() += 1;
                    if examples.len() < 20 {
                        examples.push(format!("{}:{}: {e}", f.display(), i + 1));
                    }
                }
            }
        }
    }
    let total_refused: u64 = refused.values().sum();
    let json = json!({"accepted": ok, "failed_solves": failed, "unconverged": unconverged, "legacy": legacy, "refused": refused, "examples": examples,
                      "passed_over": passed_over, "unknown_fields": extra_fields, "above_target_by_kind": short.iter().map(|(k, v)| (k.clone(), json!({"above_target_or_failed": v.0, "of": v.1}))).collect::<serde_json::Map<_, _>>(), "not_redrawn": not_redrawn});
    let mut text = format!("{ok} accepted ({failed} failed solves, {unconverged} unconverged, {legacy} legacy lines as mix 0); {total_refused} refused\n");
    for (k, v) in &refused {
        text += &format!("  {k}: {v}\n");
    }
    for (k, v) in short.iter().filter(|x| x.1 .0 > 0) {
        text += &format!("  {k}: {} of {} above their target or failed (kept, never trained on)\n", v.0, v.1);
    }
    for (k, v) in &passed_over {
        text += &format!("  passed over {v}: {k}\n");
    }
    for (k, v) in &extra_fields {
        text += &format!("  {v} with a field this build does not know (left alone): {k}\n");
    }
    if not_redrawn > 0 {
        text += &format!("  {not_redrawn} not drawn again here (imported, or from a list this machine has not)\n");
    }
    for e in &examples {
        text += &format!("  {e}\n");
    }
    if total_refused > 0 {
        return Err(text);
    }
    Ok(Output { json, text })
}

/// Where `theta datagen worker` sends its shards.
pub enum Target {
    /// The Hugging Face dataset HF_DATASET (HF_TOKEN, HF_ENDPOINT from the environment).
    Hub,
    /// A local folder: the files and `.plan/commits.jsonl`.
    DryRun(PathBuf),
}

/// What this program is built from ([`super::labels::built`]); `given` (--git-sha), when there is one, must be its commit.
pub fn built_from(given: Option<&str>) -> Result<super::labels::Built, String> {
    let b = super::labels::built()?;
    match given {
        Some(x) if x != "auto" && x != b.git => Err(format!("--git-sha {x}: this program's checkout is at {}", b.git)),
        _ => Ok(b),
    }
}

/// `theta datagen built`: what a record would say of this program, and the label versions its solver is listed under.
pub fn built_cmd() -> Result<Output, String> {
    let b = super::labels::built()?;
    let listed: Vec<u32> = super::labels::Labels::builtin().versions.iter().filter(|v| v.solvers.iter().any(|s| s.solver == b.solver)).map(|v| v.version).collect();
    let text = format!(
        "solver {}\ncommit {}{}\nlabel version {}\ntarget {} ({})\nfeatures {}\n{}\n",
        b.solver,
        b.git,
        if b.clean { "" } else { " with changes since (trials only)" },
        listed.first().map_or("none: this program makes no records (datagen/label_versions.json)".into(), |v| v.to_string()),
        b.target,
        b.cpu,
        if b.features.is_empty() { "none" } else { &b.features },
        b.compiler
    );
    Ok(Output { json: json!({"built": b, "label_versions": listed}), text })
}

/// `theta datagen export`: the records of all `files` that pass, as the trainers' lines ([`super::export`]) in the order of
/// their numbers: how the shards of several workers become one training file. A number met twice is refused; kinds this build
/// does not know are passed over and counted.
pub fn export_cmd(files: &[PathBuf], expect: &Expect, out: &std::path::Path) -> Result<Output, String> {
    let (ms, b) = (mixes::builtin(), Blocks::builtin());
    let mut lines: BTreeMap<(u32, u64), String> = BTreeMap::new();
    let (mut passed_over, mut left_out) = (0u64, 0u64);
    for f in files {
        for (i, line) in shard::read_lines(f)?.iter().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            let at = format!("{}:{}", f.display(), i + 1);
            let r = match record::read_line(line).and_then(|r| record::validate_line(line, ms, b, expect).map(|_| r)) {
                Ok(record::Read::Record(r, _)) => r,
                Ok(record::Read::Legacy(_)) => return Err(format!("{at}: a line from before the fleet is a trainer's line already")),
                Err(e) if e.passed_over() => {
                    passed_over += 1;
                    continue;
                }
                // Failed and unconverged solves are kept in the data and left out of training.
                Err(record::Refusal::AboveTarget(_)) if expect.converged => {
                    left_out += 1;
                    continue;
                }
                Err(e) => return Err(format!("{at}: {e}")),
            };
            if r.outputs.is_none() {
                left_out += 1;
                continue;
            }
            let text = super::export::trainer_line(&r).map_err(|e| format!("{at}: {e}"))?.to_string();
            if lines.insert((r.mix, r.n), text).is_some() {
                return Err(format!("{at}: mix {} number {} again", r.mix, r.n));
            }
        }
    }
    std::fs::write(out, lines.values().map(|l| format!("{l}\n")).collect::<String>()).map_err(|e| format!("{}: {e}", out.display()))?;
    let text = format!("{} lines written to {}; {left_out} solves without labels left out, {passed_over} records of unknown kinds passed over\n", lines.len(), out.display());
    Ok(Output { json: json!({"lines": lines.len(), "left_out": left_out, "passed_over": passed_over, "out": out}), text })
}

/// `theta datagen worker`.
pub fn worker_cmd(o: &Options, target: Target, device: &str) -> Result<Output, String> {
    if device != "cpu" {
        return Err(format!("--device {device}: {}", super::preflight::GPU_REFUSED));
    }
    let dev = flop_device(device)?;
    let store: Box<dyn Store> = match target {
        Target::Hub => Box::new(HubStore::from_env(o.work.join(".hub-scratch"))?),
        Target::DryRun(root) => Box::new(DryRunStore { root }),
    };
    eprintln!("datagen: mix {} block {} slot {} of {} on {} ({device})", o.mix, o.block, o.slot, o.of, store.describe());
    let solve = |i: &super::inputs::Inputs| super::solve::solve_inputs(i, dev);
    let s = worker::run(o, mixes::builtin(), Blocks::builtin(), store.as_ref(), &solve, device)?;
    let text = format!(
        "{}: {} records made ({} skipped), {} upload errors; {} shards uploaded, {} waiting{}\n",
        s.state,
        s.made,
        s.skipped,
        s.errors,
        s.uploaded.len(),
        s.pending,
        s.resumed_from.map(|n| format!("; resumed after {n}")).unwrap_or_default()
    );
    Ok(Output { json: json!({"state": s.state, "made": s.made, "skipped": s.skipped, "errors": s.errors, "uploaded": s.uploaded, "pending": s.pending, "resumed_after": s.resumed_from}), text })
}

/// `theta datagen check-secret`: PASS / FAIL lines only (the account, the token's scope, a read, optionally a
/// write probe that commits nothing); the token is never shown.
pub fn check_secret_lines(store: &HubStore, write: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut say = |r: Result<String, String>, what: &str| out.push(match r {
        Ok(s) => format!("PASS {what}: {s}"),
        Err(e) => format!("FAIL {what}: {e}"),
    });
    say(store.token_shape().map(|_| "set, expanded, starts with hf_".into()), "HF_TOKEN");
    say(store.whoami().map(|(name, repos)| format!("account {name}; scoped to {}", if repos.is_empty() { "(not a fine-grained token)".into() } else { repos.join("; ") })), "whoami");
    say(store.read_probe().map(|n| format!("{} lists {n} top-level entries", store.repo)), "read");
    if write {
        say(store.write_probe().map(|_| "preupload accepted; nothing committed".into()), "write probe");
    }
    out
}

/// The command: token and dataset from the environment (HF_TOKEN, HF_DATASET, HF_ENDPOINT). Err when any line
/// fails.
pub fn check_secret_cmd(scratch: PathBuf, write: bool) -> Result<Output, String> {
    let store = match HubStore::from_env(scratch) {
        Ok(s) => s,
        Err(e) => return Err(format!("FAIL HF_TOKEN / HF_DATASET: {e}\n")),
    };
    let lines = check_secret_lines(&store, write);
    let text = lines.join("\n") + "\n";
    if lines.iter().any(|l| l.starts_with("FAIL")) {
        return Err(text);
    }
    Ok(Output { json: json!({"lines": lines}), text })
}

/// `theta datagen resolve-check`: validates the shards not checked before and re-solves `percent` % of their
/// records on the CPU; writes the cumulative result (counts only) to `out`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_check_cmd(target: Target, previous: Option<PathBuf>, out: PathBuf, percent: f64, max_shards: usize, tolerance: f64, git: String, device: &str) -> Result<Output, String> {
    let pick = resolve_device(device)?;
    if !(0.0..=100.0).contains(&percent) {
        return Err("--percent: 0-100".into());
    }
    let scratch = std::env::temp_dir().join(format!("theta-resolve-check-{}", std::process::id()));
    let store: Box<dyn Store> = match target {
        Target::Hub => Box::new(HubStore::from_env(scratch.join("hub"))?),
        Target::DryRun(root) => Box::new(DryRunStore { root }),
    };
    let prev: Option<Value> = match previous {
        Some(p) if p.exists() => Some(serde_json::from_slice(&std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?),
        _ => None,
    };
    let o = super::check::CheckOptions { per_10000: (percent * 100.0).round() as u64, max_shards, tolerance, git };
    let solve = |i: &super::inputs::Inputs, made_on: &str| super::solve::solve_inputs(i, pick(made_on));
    let result = super::check::run(store.as_ref(), mixes::builtin(), Blocks::builtin(), prev.as_ref(), &o, &solve, &scratch.join("shards"));
    std::fs::remove_dir_all(&scratch).ok();
    let result = result?;
    std::fs::write(&out, serde_json::to_string_pretty(&result).unwrap()).map_err(|e| format!("{}: {e}", out.display()))?;
    let disagree: u64 = result["mixes"].as_object().map(|m| m.values().map(|x| x["disagreements"].as_u64().unwrap_or(0)).sum()).unwrap_or(0);
    let text = format!("{} new shards checked; {} disagreements in all; written to {}\n", result["new_shards"], disagree, out.display());
    Ok(Output { json: result, text })
}

use theta_postflop::realize::FlopDevice;

fn flop_device(device: &str) -> Result<FlopDevice, String> {
    match device {
        "cpu" => Ok(FlopDevice::Cpu),
        "gpu" => {
            theta_postflop::realize::flop_gpu_ready().map_err(|e| format!("--device gpu: {e}"))?;
            Ok(FlopDevice::Gpu)
        }
        d => Err(format!("--device {d}: cpu or gpu")),
    }
}

/// The re-solve device: cpu, gpu, or other (the device that did not make the record; the CPU when no GPU).
fn resolve_device(device: &str) -> Result<impl Fn(&str) -> FlopDevice, String> {
    let gpu = theta_postflop::realize::flop_gpu_ready().is_ok();
    let mode = match device {
        "cpu" => 0,
        "gpu" if gpu => 1,
        "gpu" => return Err("--device gpu: no GPU here".into()),
        "other" => 2,
        d => return Err(format!("--device {d}: cpu, gpu or other")),
    };
    Ok(move |made_on: &str| match mode {
        0 => FlopDevice::Cpu,
        1 => FlopDevice::Gpu,
        _ if made_on == "cpu" && gpu => FlopDevice::Gpu,
        _ => FlopDevice::Cpu,
    })
}

/// `theta datagen gpu-check`: exit 1 unless the flop solver can use a GPU here (pods run it at start).
pub fn gpu_check_cmd() -> Result<Output, String> {
    theta_postflop::realize::flop_gpu_ready().map_err(|e| format!("FAIL gpu: {e}\n"))?;
    Ok(Output { json: json!({"gpu": "ready"}), text: "PASS gpu: the flop solver can use the GPU\n".into() })
}

/// `theta datagen shard-header --mix M ...`: the header a shard of these numbers carries (importers use it).
pub fn shard_header_cmd(mix: u32, block: u64, slot: u64, of: u64, first: u64, last: u64, count: u64, records_sha256: &str) -> Result<Output, String> {
    let m = mixes::find(mixes::builtin(), mix).ok_or(format!("mix {mix} is not in mixes.json"))?;
    let name = ShardName { kind: m.tags.path(), mix, block, slot, of, first, last, count };
    let h = record::shard_header(m, &name, records_sha256);
    Ok(Output { text: serde_json::to_string(&h).unwrap() + "\n", json: h })
}

/// `theta datagen preflight`: the gate; Err (exit 1) when any item fails.
pub fn preflight_cmd() -> Result<Output, String> {
    match super::preflight::run() {
        Ok((json, text)) => Ok(Output { json, text }),
        Err((_, text)) => Err(text),
    }
}

/// `theta datagen combo-order`: the published combo order (datagen/combo_order.txt).
pub fn combo_order_cmd() -> Result<Output, String> {
    let text = super::arrays::combo_order_text();
    Ok(Output { json: json!({"combo_order": "theta-cards-v1", "count": 1326}), text })
}

/// The mix datagen-ci solves: `mix` when given (tests and trials, proposed allowed), else the open drawn mix with
/// the lowest id. None when no mix is open.
pub fn ci_mix(mix: Option<u32>) -> Option<u32> {
    mix.or_else(|| mixes::builtin().iter().filter(|m| m.entry.status == "open" && m.draw.is_some()).map(|m| m.id()).min())
}

/// `theta datagen ci --run N`: one spot of the open mix in block `ci` (slot N mod 4,096 of 4,096: a slot a later run
/// meets again goes on after the numbers it already uploaded), uploaded through the worker (validator, shard, status); then one
/// record of another block re-solved on this machine and compared within the error bars. Err only when the
/// re-solve disagrees or something fails.
pub fn ci_cmd(run_number: u64, mix: Option<u32>, target: Target, work: PathBuf, built: super::labels::Built, tolerance_pct: f64) -> Result<Output, String> {
    let blocks = Blocks::builtin();
    let block = blocks.blocks.iter().find(|b| b.kind == "ci").map(|b| b.block).ok_or("blocks.json has no ci block")?;
    let store: Box<dyn Store> = match target {
        Target::Hub => Box::new(HubStore::from_env(work.join(".hub-scratch"))?),
        Target::DryRun(root) => Box::new(DryRunStore { root }),
    };
    let mut report = json!({"block": block, "run": run_number});
    let mut text = String::new();
    match ci_mix(mix) {
        None => {
            report["solve"] = json!("no open mix: nothing solved");
            text += "solve: no open mix, nothing solved\n";
        }
        Some(m) => {
            const OF: u64 = 4096;
            let mut o = Options::new(m, block, run_number % OF, OF, work.clone(), built);
            o.machine = "github-actions".into();
            o.allow_proposed = mix.is_some();
            o.max_spots = Some(1);
            o.status_upload_seconds = 0.0;
            let solve = |i: &super::inputs::Inputs| super::solve::solve_inputs(i, FlopDevice::Cpu);
            let s = worker::run(&o, mixes::builtin(), blocks, store.as_ref(), &solve, "cpu")?;
            text += &format!("solve: mix {m} slot {} of {OF}: {} made, {} without converged outputs, {} shards uploaded ({})\n", o.slot, s.made, s.skipped, s.uploaded.len(), s.state);
            report["solve"] = json!({"mix": m, "slot": o.slot, "made": s.made, "unconverged_or_failed": s.skipped, "uploaded": s.uploaded, "state": s.state});
        }
    }
    let solve = |i: &super::inputs::Inputs, _made_on: &str| super::solve::solve_inputs(i, FlopDevice::Cpu);
    let r = super::check::resolve_one(store.as_ref(), mixes::builtin(), blocks, block, run_number, tolerance_pct, &solve, &work.join("resolve"))?;
    let agree = r.as_ref().is_none_or(|v| v["agree"].as_bool() == Some(true));
    match &r {
        None => text += "re-solve: no record of another block yet\n",
        Some(v) => text += &format!("re-solve: mix {} number {} (made on {}) differs by {:.4} % of the pot, error bar {:.4} %: {}\n", v["mix"], v["n"], v["device"], v["diff_pct"].as_f64().unwrap_or(f64::NAN), v["bar_pct"].as_f64().unwrap_or(f64::NAN), if agree { "agrees" } else { "DISAGREES" }),
    }
    report["resolve"] = r.unwrap_or(Value::Null);
    if !agree {
        return Err(text);
    }
    Ok(Output { json: report, text })
}

/// `theta datagen pilot-targets`: the target sweep (pilot step 1), written to `out` as JSON.
pub fn pilot_targets_cmd(mix: u32, count: u64, targets: Vec<f64>, reference: f64, max_iterations: u32, device: &str, out: PathBuf) -> Result<Output, String> {
    if targets.is_empty() || targets.iter().chain([&reference]).any(|t| !(t.is_finite() && *t > 0.0)) {
        return Err("--targets and --reference: positive % of the pot".into());
    }
    let o = super::pilot::PilotOptions { mix, count, targets, reference, max_iterations, device: flop_device(device)? };
    let result = super::pilot::run(&o, &mut |l| eprintln!("pilot: {l}"))?;
    std::fs::write(&out, serde_json::to_string_pretty(&result).unwrap()).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut text = format!("{} spots of mix {mix} vs a {reference} % reference; written to {}\n", count, out.display());
    for t in result["targets"].as_array().into_iter().flatten() {
        text += &format!("  target {} %: {:.2} s, {:.0} iterations, drift mean {:.4} % p95 {:.4} % max {:.4} % of the pot\n", t["target_pct"], t["mean_seconds"].as_f64().unwrap_or(0.0), t["mean_iterations"].as_f64().unwrap_or(0.0), t["drift_pct_mean"].as_f64().unwrap_or(0.0), t["drift_pct_p95"].as_f64().unwrap_or(0.0), t["drift_pct_max"].as_f64().unwrap_or(0.0));
    }
    Ok(Output { json: result, text })
}
