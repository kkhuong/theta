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
pub(crate) const OF_THE_CALL: [&str; 14] = [
    "save", "save_precision", "save_settings", "load", "estimate_only", "device", "threads", "memory_limit_mb", "max_memory_mb", "progress", "cache", "cache_pin", "refresh", "handle",
];

/// `settings` without [`OF_THE_CALL`].
pub(crate) fn without_the_call(settings: &mut Value) {
    if let Some(m) = settings.as_object_mut() {
        OF_THE_CALL.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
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
    // What is no setting is nothing for a file, whose reader could only wonder. (Every argument the solve reads is one: a test below.)
    let mut notes = vec![];
    for k in unknown(&s) {
        s.as_object_mut().map(|m| m.shift_remove(&k));
        notes.push(format!("{k}: no setting of this solve, which did not read it; not in the file"));
    }
    theta_study::equity::name_fgs_depth(&mut s);
    theta_study::inputs::without_paths(&mut s);
    (s, notes)
}

/// The settings with what only the caller can spell out, for the file's words: the payoff model as used, HRC's mode, its part of the summary.
/// `gain`: every player's, and the pot (None: nothing solved).
pub(super) fn in_words(settings: Value, parsed: &Parsed, gain: Option<(&[f64], f64)>) -> Result<Value, String> {
    let mut summary = theta_study::spots::summary::of_settings(&settings);
    if let Some((gain, pot)) = gain {
        let largest = gain.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        summary["accuracy"] = json!({"gains": gain, "largest_gain": largest, "largest_gain_pct_of_the_pot": parsed.chip_ev.then(|| 100.0 * largest / pot)});
    }
    Ok(json!({
        // What the spot is built from; and what was typed, to fill the form.
        "inputs": parsed.inputs, "spot": settings, "pot_worth": super::inputs::pot_worth(parsed)?,
        "payoffs": parsed.payoffs, "mode": parsed.inputs.rules(), "summary": summary,
    }))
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

/// What opening the file has to say: ends paid otherwise, words of it that its settings contradict, a newer writer.
pub(super) fn read_with(loaded: Option<&Index>, g: &Game, parsed: &Parsed) -> Result<Vec<String>, String> {
    let Some(i) = loaded else { return Ok(vec![]) };
    let notes = [
        super::inputs::paid_otherwise(&i.meta["settings"]["pot_worth"], parsed)?,
        theta_preflop::named::differs(&i.meta["tournament"], &g.notes.tournament),
        theta_runtime::file_notes::newer_writer(&i.meta),
    ];
    Ok(notes.into_iter().flatten().collect())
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
        for (text, how) in sources.iter().flat_map(|t| ["args[\"", "args.get(\"", "num(&args, \"", "num(args, \"", "nums(args, \""].map(|h| (t, h))) {
            read.extend(text.split(how).skip(1).filter_map(|rest| rest.split('"').next()).filter(|k| k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
        }
        assert!(read.len() > 25 && read.contains("evaluator") && read.contains("check_every"), "{read:?}");
        let given = serde_json::Value::Object(read.iter().filter(|k| !super::OF_THE_CALL.contains(k)).map(|k| (k.to_string(), 1.into())).collect());
        assert_eq!(super::unknown(&given), [""; 0]);
    }
}
