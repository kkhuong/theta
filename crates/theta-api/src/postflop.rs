//! 2-way postflop through the API: the sessions themselves (open spots, solve, nodes, locks, save / load, UPI, the
//! exploit tools, play as model) are theta-study's `spots` (refactor phase 6); theta-api lists the operations,
//! dispatches them and keeps the 3-player mode's JSON (`multiway`).

/// `postflop_solve_multiway`'s JSON over theta-postflop's 3-player mode (was theta-multiway's `json.rs`).
pub mod multiway;
mod exploit;
pub(crate) use exploit::operations as exploit_operations;
pub(crate) mod from_here;
pub(crate) use theta_study::spots::as_model;

use theta_runtime::error::Context;
use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};
pub use theta_study::spots::{set_path_guard, PathGuard};
pub(crate) use theta_study::spots::{
    close_schema, gpu_ready, gpu_unready_reason, incentives_schema, load_schema, lock_schema, locks_schema, node_schema, save_schema, solve_schema, upi_schema,
    with_cash,
};
use theta_study::spots as hu;
use theta_study::spots::bunching::Seats;

// The 2-way operations: theta-study's, wrapped in theta-api's `Output`.
pub(crate) fn solve(args: &Value) -> Result<Output, String> {
    hu::solve(args).map(Output::from)
}
pub(crate) fn node(args: &Value) -> Result<Output, String> {
    hu::node(args).map(Output::from)
}
pub(crate) fn lock(args: &Value) -> Result<Output, String> {
    hu::lock(args).map(Output::from)
}
pub(crate) fn locks(args: &Value) -> Result<Output, String> {
    hu::locks(args).map(Output::from)
}
pub(crate) fn incentives(args: &Value) -> Result<Output, String> {
    hu::incentives(args).map(Output::from)
}
pub(crate) fn save(args: &Value) -> Result<Output, String> {
    hu::save(args).map(Output::from)
}
pub(crate) fn load(args: &Value) -> Result<Output, String> {
    hu::load(args).map(Output::from)
}
pub(crate) fn close(args: &Value) -> Result<Output, String> {
    hu::close(args).map(Output::from)
}
pub(crate) fn upi(args: &Value) -> Result<Output, String> {
    hu::upi(args).map(Output::from)
}

// ---------------------------------------------------------------- multiway

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MultiwayLoadArgs {
    file: String,
    #[serde(default)]
    iterations: Option<u32>,
    #[serde(default)]
    target_exploitability: Option<f64>,
    #[serde(default)]
    check_every: Option<u32>,
    #[serde(default)]
    lines: Option<Vec<String>>,
    #[serde(default)]
    hand_evs: Option<bool>,
    #[serde(default)]
    detail_depth: Option<usize>,
    #[serde(default)]
    threads: Option<usize>,
    #[serde(default)]
    memory_limit_mb: Option<f64>,
    #[serde(default)]
    device: Option<theta_postflop::gpu_multiway_route::Device>,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    save_precision: Option<theta_runtime::stored::Precision>,
}

pub(crate) fn multiway_load_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["file"], "properties": {
        "file": {"type": "string", "description": "A multiway .theta file (postflop_solve_multiway with save)."},
        "iterations": {"type": "integer", "default": 0, "description": "More iterations after the saved ones (0: read the saved solution as it is)."},
        "target_exploitability": {"type": "number", "description": "With iterations: stop when every player's gain is at most this % of the pot (default: the saved setting)."},
        "check_every": {"type": "integer"},
        "lines": {"type": "array", "items": {"type": "string"}, "description": "Full reports of these decisions (as postflop_solve_multiway)."},
        "hand_evs": {"type": "boolean"}, "detail_depth": {"type": "integer"}, "threads": {"type": "integer"},
        "memory_limit_mb": {"type": "number"},
        "device": {"type": "string", "enum": ["cpu", "gpu", "gpu_only", "auto"], "default": "auto", "description": "Where the new iterations run, as postflop_solve_multiway's. The file does not choose: it may come from another computer."},
        "save": {"type": "string", "description": "Write the game again (after the new iterations) to this .theta file."},
        "save_precision": {"enum": ["f32", "strategy16"]},
    }})
}

/// `postflop_load_multiway`: rebuild the game from the arguments in the file, install its
/// numbers, optionally solve on, and report as `postflop_solve_multiway`.
pub(crate) fn multiway_load(args: &Value) -> Result<Output, String> {
    let a: MultiwayLoadArgs = crate::parse(args)?;
    let index = theta_postflop::save::Index::read_file(&a.file).and_then(|index| index.of_many().context(&a.file))?;
    let (said, passed_over) = multiway::Contents::read(&index, &a.file)?;
    let mut call = said.typed();
    let read = &said.inputs;
    read.blinds()?.say(&mut call.small_blind, &mut call.big_blind, &mut call.ante, &mut call.ante_type, call.equity.as_ref());
    // Solved without the players who folded: so it is again, whatever its seats would say to a new solve.
    if read.bunching.is_none() && call.bunching.is_none() {
        call.bunching = Some(json!("none"));
    }
    let mut settings = call.said();
    theta_study::equity::put_parts_back(&mut settings, multiway::inputs::grain(read), multiway::grain_of_call);
    // (As it was typed where that is still the list's folds, for the words of who folded and where the ranges came from.)
    let folds = match &read.bunching {
        // (Nobody folded: that says how many were dealt in, and a file made of this one says it on.)
        None => call.bunching.take().filter(crate::postflop_bunching::nobody_folded).unwrap_or(json!("none")),
        Some(f) => {
            let same = |said: &Value| said.is_object() && theta_study::spots::resolved::Folds::of(said, true).is_ok_and(|s| s == *f);
            call.bunching.take().filter(same).map_or_else(|| f.argument(), Ok)?
        }
    };
    let (algorithm, last_iterate) = (index.words.variant()?, index.words.last_iterate());
    let call = multiway::Call {
        // The storage is the file's (its `compressed`), where that fits; its settings' wish was for the solve that wrote it.
        compress: None,
        // The game, the tree's shape and the method are the file's, whatever was typed and whatever is the default by now.
        board: read.tree.board.clone(), pot: read.tree.pot, bunching: Some(folds), cash: None, algorithm: Some(algorithm), low_memory: Some(last_iterate),
        isomorphism: if index.isomorphic() { call.isomorphism } else { Some(false) },
        iterations: Some(index.iteration() + a.iterations.unwrap_or(0)),
        target_exploitability: a.target_exploitability.or(call.target_exploitability), check_every: a.check_every.or(call.check_every),
        lines: a.lines.or(call.lines), hand_evs: a.hand_evs.or(call.hand_evs), detail_depth: a.detail_depth.or(call.detail_depth),
        threads: a.threads, memory_limit_mb: a.memory_limit_mb, save: a.save, save_precision: a.save_precision, device: a.device,
        ..call
    };
    let kept = call.kept().said();
    let mut out = multiway_of(call, kept, Some((a.file.clone(), said)), passed_over)?;
    out.json["file"] = json!(a.file);
    out.json["spot"] = settings;
    out.text = text_of(&out.json);
    Ok(out)
}

/// The answer itself, how good it is first.
fn text_of(answer: &Value) -> String {
    let quality = theta_runtime::quality::Quality::said_by(answer);
    let mut rest = answer.clone();
    rest.as_object_mut().map(|fields| fields.shift_remove("quality"));
    let mut text = serde_json::to_string_pretty(&rest).unwrap_or_default();
    if let Some(quality) = quality {
        quality.say(&mut text);
    }
    text
}

pub(crate) fn multiway(args: &Value) -> Result<Output, String> {
    let (call, given) = read_call(args)?;
    multiway_of(call, given, None, vec![])
}

/// A call of `postflop_solve_multiway` as its solve reads it, the players as they act. Second: with the files the arguments name read, nothing else changed (a save keeps these).
fn read_call(args: &Value) -> Result<(multiway::Call, Value), String> {
    if !args.is_object() {
        return Err("invalid arguments: an object".into());
    }
    for k in ["board", "pot", "players"] {
        if args.get(k).is_none() {
            return Err(format!("invalid arguments: missing field `{k}`"));
        }
    }
    if args.get("blinds").is_some() {
        return Err(theta_runtime::fault::said::blinds("blinds").text("blinds: small_blind, big_blind, ante and ante_type are given by themselves, beside pot"));
    }
    // Files the arguments name, read once: the solve and the save's settings see the same content.
    let given = theta_study::inputs::resolve("postflop_solve_multiway", &multiway::as_they_act(args))?;
    Ok((multiway::read(&with_cash(&given)?)?, given))
}

/// Whether an operation would take who sits where in its call, or in the call's spot: words that the solve cache's question leaves out, and a call refused for
/// them is no question.
pub(crate) fn seats_fit(name: &str, args: &Value) -> bool {
    let spot = args.get("spot").filter(|spot| spot.is_object()).unwrap_or(args);
    !name.starts_with("postflop_") || if multiway::order::lists_players(spot) { multiway::order::check(spot) } else { hu::who_sits::check(spot) }.is_ok()
}

/// What a call says of the play before the flop.
struct Before {
    /// `bunching` as asked.
    asked: Option<Value>,
    /// The same, where it counts.
    folds: Option<Value>,
    /// `seats`, and where nobody folded how many that makes of those in the pot.
    seats: Option<Seats>,
}

/// Taken out of `call`.
fn who_folded(call: &mut multiway::Call) -> Result<Before, String> {
    call.cash = None;
    let asked = call.bunching.take();
    let seats = multiway::order::with_nobody_folded(call.seats.take(), asked.as_ref(), call.players.len());
    let counts = asked.as_ref().map(crate::postflop_bunching::method).transpose()?.flatten().is_some();
    Ok(Before { folds: asked.clone().filter(|_| counts), asked, seats })
}

/// `given`: the settings for a save, as given (cash preset, bunching). `file`: the game of a file and how it was solved, which win over what `call` names;
/// `passed_over`: what is to be said of it.
fn multiway_of(mut call: multiway::Call, given: Value, file: Option<(String, multiway::Contents)>, passed_over: Vec<String>) -> Result<Output, String> {
    let Before { asked, folds: bunching, seats } = who_folded(&mut call)?;
    if call.save.is_some() {
        call.save_settings = given;
    }
    let folds = bunching.clone();
    let beside = multiway::Beside { file, passed_over, folds, seats };
    let out = match bunching {
        None => {
            let mut out = multiway::solve_with(call, None, &beside)?;
            out["bunching"] = crate::postflop_bunching::used(None, &crate::postflop_bunching::why_none(asked.as_ref(), true));
            out
        }
        Some(b) => {
            let board = call.board.clone();
            let (tables, info) = crate::postflop_bunching::build(&b, &board, true)?;
            let mut info = json!(info);
            if let Some(n) = crate::postflop_bunching::narrow(&b, &board, &multiway::ranges(&call, &beside)?)? {
                n.report(&mut info);
            }
            // (The owner, 2026-12-24: keep the cheap method for three players and say so.)
            if let Some(m) = crate::postflop_bunching::method(&b)?.filter(|m| *m != Default::default()) {
                info["note"] = json!(format!("asked for {}: three and more players are always solved with the marginal method", crate::postflop_bunching::method_name(m)));
            }
            let mut out = multiway::solve_with(call, Some(&tables), &beside)?;
            out["bunching"] = info;
            out
        }
    };
    let text = text_of(&out);
    Ok(Output { json: out, text })
}

/// `run` of a 3-way solve asked for on `device` (`named`: by the call or `THETA_DEVICE`, not by default).
fn multiway_run(backend: &str, note: Option<String>, gpu_failure: Option<String>, device: theta_postflop::gpu_multiway_route::Device, named: bool) -> Value {
    // A build without a GPU kernel has nothing to tell who named no device.
    let note = note.filter(|_| named || device != theta_postflop::gpu_multiway_route::Device::Auto || cfg!(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")));
    let cpu = backend == "cpu";
    let mut run = json!({"device": if cpu { "cpu" } else { "gpu" }, "device_note": note});
    if !cpu {
        run["gpu_kernel"] = json!(backend);
    }
    if let Some(why) = gpu_failure {
        run["gpu_failure"] = json!({"device": device.name(), "error": why});
    }
    run
}
