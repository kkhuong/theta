//! What a 3-way file holds of a call and says of its solve (docs/reference/saves.md).

use super::{route, Parsed};
use serde_json::{json, Value};
use theta_postflop::multiway::save::Index;
use theta_postflop::multiway::solver::Game;

/// The arguments a save keeps (what rebuilds the game): `save_settings` when the caller gives
/// them (theta-api keeps its own keys, e.g. bunching), else `args` without the file keys and the
/// `device` (another machine may open the file).
///
/// Arguments that are about one call on one machine, not about the game: not in a file, which may be opened on another person's computer
/// (docs/reference/saves.md), and not read from an older one.
pub(crate) const OF_THE_CALL: [&str; 15] = [
    // (A file's list has its rules.)
    "rules",
    "save", "save_precision", "save_settings", "load", "estimate_only", "device", "threads", "memory_limit_mb", "max_memory_mb", "progress", "cache", "cache_pin", "refresh", "handle",
];

/// `settings` without [`OF_THE_CALL`].
pub(crate) fn without_the_call(settings: &mut Value) {
    if let Some(m) = settings.as_object_mut() {
        OF_THE_CALL.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
}

/// How long a solve runs and how it is looked at on the way, everything filled in (`settings.target` of a file, with a two-player file's names).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Target {
    /// % of the pot; under a tournament model a solve runs its iterations out.
    pub accuracy_pct: f64,
    /// "largest gain": a solve stops when every player's gain is within it.
    pub accuracy_of: String,
    pub max_iterations: u32,
    pub check_every: u32,
    /// Deals per iteration and player, for the algorithm "mccfr" alone.
    pub mccfr_samples: usize,
    pub spike_guard: bool,
    pub spike_grace: f64,
    /// "fast", "general" or "brute": how a showdown is counted, with one answer.
    pub evaluator: String,
}

impl Target {
    /// By the call, else as `file`'s solve ran, else by the program.
    pub(super) fn of(args: &Value, file: Option<&Target>, low_memory: bool) -> Result<Target, String> {
        let num = |k: &str| super::num(args, k);
        let (on, grace) = theta_study::spike_guard::args_of(args);
        let guard = theta_study::spike_guard::config(low_memory, on.or(file.map(|t| t.spike_guard)), grace.or(file.map(|t| t.spike_grace)))?;
        Ok(Target {
            accuracy_pct: num("target_exploitability")?.unwrap_or(file.map_or(0.3, |t| t.accuracy_pct)),
            accuracy_of: "largest gain".into(),
            max_iterations: num("iterations")?.unwrap_or(file.map_or(1000.0, |t| t.max_iterations.into())) as u32,
            check_every: (num("check_every")?.unwrap_or(file.map_or(25.0, |t| t.check_every.into())) as u32).max(1),
            mccfr_samples: num("mccfr_samples")?.unwrap_or(file.map_or(10000.0, |t| t.mccfr_samples as f64)) as usize,
            spike_guard: guard.on,
            spike_grace: guard.grace,
            evaluator: args.get("evaluator").and_then(Value::as_str).map(String::from).or(file.map(|t| t.evaluator.clone())).unwrap_or("fast".into()),
        })
    }

    /// Into what was typed, where it names one of these: the last solve's numbers, not the first's.
    fn typed(&self, spot: &mut Value) {
        let now = [("target_exploitability", json!(self.accuracy_pct)), ("check_every", json!(self.check_every)), ("mccfr_samples", json!(self.mccfr_samples)), ("spike_guard", json!(self.spike_guard)),
            ("spike_grace", json!(self.spike_grace)), ("evaluator", json!(self.evaluator))];
        for (k, v) in now {
            if let Some(x) = spot.get_mut(k) {
                *x = v;
            }
        }
    }
}

/// All a file of three and more players says in its `settings`, as a two-player file's (theta-study `spots/contents.rs`): written and read by this alone.
/// The nodelocks are in `spot` as they were typed and in the records.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Contents {
    /// What the spot is built from.
    #[serde(deserialize_with = "listed")]
    pub inputs: super::inputs::Inputs,
    /// What was typed: the players' names, the nodelocks, how it runs; and to fill the form.
    pub spot: serde_json::Map<String, Value>,
    #[serde(deserialize_with = "target")]
    pub target: Target,
    #[serde(deserialize_with = "results")]
    pub results: Results,
    /// Null: chip EV.
    pub pot_worth: Value,
}

/// By player, in what the payoffs pay.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Results {
    ev: Vec<f64>,
    mes: Vec<f64>,
    largest_gain: f64,
}

impl Results {
    pub(super) fn of(ev: &[f64], gain: &[f64]) -> Results {
        Results { ev: ev.to_vec(), mes: ev.iter().zip(gain).map(|(e, g)| e + g).collect(), largest_gain: gain.iter().copied().fold(f64::NEG_INFINITY, f64::max) }
    }
}

fn listed<'de, D: serde::Deserializer<'de>>(d: D) -> Result<super::inputs::Inputs, D::Error> {
    super::inputs::Inputs::parse(&serde::Deserialize::deserialize(d)?).map_err(serde::de::Error::custom)
}

fn target<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Target, D::Error> {
    serde_json::from_value(serde::Deserialize::deserialize(d)?).map_err(|e| serde::de::Error::custom(format!("settings.target: {e}")))
}

fn results<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Results, D::Error> {
    serde_json::from_value(serde::Deserialize::deserialize(d)?).map_err(|e| serde::de::Error::custom(format!("settings.results: {e}")))
}

impl Contents {
    pub fn read(index: &Index, path: &str) -> Result<Contents, String> {
        serde::Deserialize::deserialize(&index.meta["settings"]).map_err(|e: serde_json::Error| theta_study::spots::unread(path, &e.to_string()))
    }

    /// The settings as typed, by the last solve's numbers and for the reader's machine.
    pub fn typed(&self) -> Value {
        let mut spot = Value::Object(self.spot.clone());
        self.target.typed(&mut spot);
        without_the_call(&mut spot);
        theta_study::inputs::without_paths(&mut spot);
        theta_study::equity::saved_fgs_depth(&mut spot);
        crate::postflop_bunching::keep_solved(&mut spot);
        spot
    }

    /// With the words the writer takes out again (`theta_postflop::multiway::save`: `game`, the summary): the payoff model as used, HRC's mode, its part of
    /// the summary. `gain`: every player's, and the pot (None: nothing solved).
    pub(super) fn for_the_writer(&self, parsed: &Parsed, gain: Option<(&[f64], f64)>) -> Result<Value, String> {
        let mut v = json!(self);
        let mut summary = theta_study::spots::summary::of_settings(&v["spot"]);
        // Every file says what a chip is worth, named by the call or not.
        let blinds = parsed.inputs.blinds()?;
        (summary["big_blind"], summary["ante"]) = (json!(blinds.big_if_named()), json!(blinds.ante));
        if let Some((gain, pot)) = gain {
            let largest = self.results.largest_gain;
            summary["accuracy"] = json!({"gains": gain, "largest_gain": largest, "largest_gain_pct_of_the_pot": parsed.chip_ev.then(|| 100.0 * largest / pot)});
        }
        (v["payoffs"], v["mode"], v["summary"]) = (parsed.payoffs.clone(), json!(parsed.inputs.rules()), summary);
        Ok(v)
    }
}

/// As the two-player file's: what the file says it is worth against what is measured from it here. A thousandth of the pot is no rounding.
pub(super) fn measured_otherwise(said: &Contents, ev: &[f64], gain: &[f64], parsed: &Parsed) -> Result<Option<String>, String> {
    let (there, here) = (&said.results, Results::of(ev, gain));
    let pairs = there.ev.iter().chain(&there.mes).zip(here.ev.iter().chain(&here.mes));
    let off = pairs.map(|(a, b)| (a - b).abs()).fold(if there.ev.len() == ev.len() && there.mes.len() == ev.len() { 0.0 } else { f64::INFINITY }, f64::max);
    let pct = 100.0 * off / super::inputs::swing(parsed)?;
    Ok((pct > 0.1).then(|| format!(
        "this Theta reads other values from the file than the one that solved it (up to {pct:.2} % of the pot): its payoffs or its count of the folded hands are others now. The strategies are the ones that fitted the old values: solve on, or solve the spot again"
    )))
}

/// The names in `settings` that are no argument of a 3-way solve.
pub(crate) fn unknown(settings: &Value) -> Vec<String> {
    let schemas = [super::schema(), crate::postflop::multiway_schema()];
    let known = |k: &str| k == "mode" || schemas.iter().any(|s| s["properties"].get(k).is_some());
    settings.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| !known(k)).cloned().collect()
}

/// The FGS depth is kept as the number it was solved with. Second: what the save has to say: arguments that are no setting.
pub fn settings_of(args: &Value) -> (Value, Vec<String>) {
    let mut s = match args.get("save_settings").filter(|s| s.is_object()) {
        Some(s) => s.clone(),
        None => {
            let mut s = args.clone();
            without_the_call(&mut s);
            s
        }
    };
    // What is no setting is nothing for a file, whose reader could only wonder. (Of `save_settings` alone: a call with such a name is refused. Every
    // argument the solve reads is a setting: a test below.)
    let mut notes = vec![];
    for k in unknown(&s) {
        s.as_object_mut().map(|m| m.shift_remove(&k));
        notes.push(format!("{k}: no setting of this solve, which did not read it; not in the file"));
    }
    theta_study::equity::name_fgs_depth(&mut s);
    theta_study::inputs::without_paths(&mut s);
    (s, notes)
}

/// The answer's `saved`. `notes`: of [`settings_of`].
pub(super) fn saved(path: &str, precision: &str, bytes: u64, started: std::time::Instant, notes: &[String]) -> Value {
    let mut saved = json!({"file": path, "format": "theta", "kind": "multiway", "precision": precision, "bytes": bytes, "ms": started.elapsed().as_millis() as u64});
    if !notes.is_empty() {
        saved["warnings"] = json!(notes);
    }
    saved
}

/// `e`, where it says that the tree of the file `path` does not fit, in the words of somebody who opens a file: its bets are what they are.
pub(super) fn too_large(path: Option<&str>, parsed: &Parsed, max_mem: usize, e: String) -> String {
    use theta_runtime::fault;
    let sizes = theta_postflop::multiway::solver::estimate(&parsed.cfg, &parsed.ranges, &parsed.payoff);
    match (path, sizes) {
        (Some(path), Ok(s)) if fault::of(&e).is_some_and(|f| f.code == fault::Code::Memory) => {
            let mb = |b: usize| b as f64 / 1e6;
            fault::said::memory_file(mb(s.bytes.min(s.bytes_packed)), mb(max_mem)).text(format!(
                "{path}: its tree needs {:.0} MB in f32 or {:.0} MB in 16 bits, more than the memory limit {:.0} MB (memory_limit_mb, or the memory available). Close other spots, or open it on a computer with more memory",
                mb(s.bytes), mb(s.bytes_packed), mb(max_mem)
            ))
        }
        _ => e,
    }
}

/// What opening the file has to say: ends paid otherwise, words of it that its settings contradict, a newer writer. Second: this Theta pays as the file says,
/// so that its results can be compared.
pub(super) fn read_with(loaded: Option<(&Index, &Contents)>, g: &Game, parsed: &Parsed) -> Result<(Vec<String>, bool), String> {
    let Some((i, said)) = loaded else { return Ok((vec![], true)) };
    let paid_otherwise = super::inputs::paid_otherwise(&said.pot_worth, parsed)?;
    let as_paid = paid_otherwise.is_none();
    let notes = [
        paid_otherwise,
        theta_preflop::named::differs(&i.meta["tournament"], &g.notes.tournament),
        theta_runtime::file_notes::newer_writer(&i.meta),
    ];
    Ok((notes.into_iter().flatten().collect(), as_paid))
}

/// How a call ran: the device asked for, its threads and memory limit, the iteration it began at.
pub(super) struct Ran {
    pub device: route::Device,
    pub threads: usize,
    pub max_mem: usize,
    pub before: u64,
    pub seconds: f64,
}

/// Notes the call for the game's files (`theta_runtime::file_notes`): another storage than the file's, a GPU that refused or failed, the machine.
/// What of it the answer says besides.
pub(super) fn note(g: &mut Game, args: &Value, loaded: Option<&Index>, routed: &route::Routed, ran: Ran) -> Vec<String> {
    let mut said = vec![];
    let packed = g.packed;
    if let Some(was) = loaded.and_then(|i| i.meta["compressed"].as_bool()).filter(|c| *c != packed) {
        let name = |sixteen: bool| if sixteen { "16bit" } else { "f32" };
        let asked = !args["compress"].is_null() && args["compress"] != "auto";
        let why = if asked { "asked for (compress)" } else { "it does not fit the memory limit here" };
        g.notes.changed(ran.before, "storage", name(was), name(packed), why);
        said.push(format!("solved in storage {}, opened in {}: {why}; the gains are measured again", name(was), name(packed)));
    }
    let now = u64::from(g.iterations);
    if now <= ran.before && routed.gpu_failure.is_none() {
        return said;
    }
    let on_gpu = routed.backend != "cpu";
    let asked = matches!(ran.device, route::Device::Gpu | route::Device::GpuOnly);
    if let Some(why) = &routed.gpu_failure {
        g.notes.changed(ran.before, "device", "gpu", "cpu", &format!("the GPU failed, solved again: {why}"));
    } else if let Some(why) = routed.note.as_ref().filter(|_| asked && !on_gpu) {
        g.notes.changed(ran.before, "device", "gpu", "cpu", why);
    }
    g.notes.solved(theta_runtime::file_notes::Stretch {
        device: if on_gpu { "gpu".into() } else { "cpu".into() },
        gpu_kernel: on_gpu.then(|| routed.backend.to_string()),
        not_on_the_gpu: routed.note.clone().filter(|_| !on_gpu),
        gpu: on_gpu.then(theta_study::spots::gpu_identity).flatten().map(|g| g.text),
        threads: ran.threads,
        memory_limit: Some(ran.max_mem as u64),
        unit: "iterations",
        algorithm: None,
        iterations: (ran.before, now),
        seconds: ran.seconds,
    });
    said
}

#[cfg(test)]
mod tests {
    /// Every argument the 3-way solve reads is in a schema: one that is not would change an answer and be left out of the file.
    #[test]
    fn every_argument_the_solve_reads_is_a_setting() {
        let sources = [include_str!("../multiway.rs"), include_str!("filled_in.rs"), include_str!("saving.rs"), include_str!("../../postflop.rs")];
        let mut read = std::collections::BTreeSet::new();
        for (text, how) in sources.iter().flat_map(|t| ["args[\"", "args.get(\"", "num(&args, \"", "num(args, \"", "nums(args, \"", "num(\""].map(|h| (t, h))) {
            read.extend(text.split(how).skip(1).filter_map(|rest| rest.split('"').next()).filter(|k| k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
        }
        // And every name a call may have.
        let call = include_str!("typed.rs").split("struct Call {").nth(1).unwrap().split("\n}").next().unwrap();
        read.extend(call.lines().filter_map(|l| l.trim().trim_start_matches("pub ").split_once(": ")).map(|(name, _)| name).filter(|k| k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
        assert!(read.len() > 40 && read.contains("evaluator") && read.contains("check_every"), "{read:?}");
        let given = serde_json::Value::Object(read.iter().filter(|k| !super::OF_THE_CALL.contains(k)).map(|k| (k.to_string(), 1.into())).collect());
        assert_eq!(super::unknown(&given), [""; 0]);
    }
}
