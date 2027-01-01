//! 2-way postflop through the API: the sessions themselves (open spots, solve, nodes, locks, save / load, UPI, the
//! exploit tools, play as model) are theta-study's `spots` (refactor phase 6); theta-api lists the operations,
//! dispatches them and keeps the 3-player mode's JSON (`multiway`).

/// `postflop_solve_multiway`'s JSON over theta-postflop's 3-player mode (was theta-multiway's `json.rs`).
pub mod multiway;
mod exploit;
pub(crate) use exploit::{call as exploit_call, operations as exploit_operations};
pub(crate) mod from_here;
pub(crate) use theta_study::spots::as_model;

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};
pub use theta_study::spots::{set_path_guard, PathGuard};
pub(crate) use theta_study::spots::{
    close_schema, gpu_ready, gpu_unready_reason, incentives_schema, load_schema, lock_schema, locks_schema, node_schema, save_schema, solve_schema, upi_schema,
    with_cash,
};
use theta_study::spots as hu;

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

pub(crate) fn multiway_schema() -> Value {
    let mut s = json!({
        "type": "object", "required": ["board", "pot", "players"],
        // Pinned text (golden_cli ops_json, docs/operations.md); updated in refactor phase 4 with the owner's OK.
        "description": "The 3-player mode's JSON (docs/reference/multiway.md, \"Input\"); the keys below are the main ones.",
        "properties": {
            "board": {"type": "string", "description": "3 to 5 cards."},
            "pot": {"type": "number", "description": "Chips in the pot at the start."},
            "players": {"type": "array", "items": {"type": "object"}, "description": "In postflop action order: {name, stack, range, bets?, invested?, seat?}. invested: chips put into the pot before the board; with a player all-in already (stack 0) it says who can win which pot. range: text, or {\"gtow\": {file, line, actor}} as postflop_solve's."},
            "folded_invested": {"type": "array", "items": {"type": "number"}, "description": "What players who folded put into the pot before the board, chips, a number each: the whole of it, an ante everybody posts too. Not the blinds, where small_blind, big_blind and who sits where (seats.in_pot, or table_stacks with seat) are said: those are known. It counts with a player all-in already (stack 0), who can win of each at most what they put in themselves; chips of the pot nobody is named for are main pot, and the answer warns (pot_not_explained)."},
            "bets": {"type": "object", "description": "{bet: [33, 75], raise: [100], allin: true} for every street, or per flop/turn/river."},
            "cap": {"type": "integer"}, "allin_threshold": {"type": "number"},
            "round_to": {"type": "number", "default": 1, "description": "Bet totals rounded to this many chips."},
            "caps": {"type": "object", "description": "max_bet, max_bet_total, max_raises_per_street, bet_increment, min_bet."},
            "rake": {"type": "object", "description": "{fraction, cap}"},
            "cash": {"type": "string", "description": "A cash preset (wa-1-3, wa-3-5-10): fills the blinds, rake and caps."},
            "bunching": {"type": ["object", "string"], "description": "The bunching effect, as postflop_solve's bunching (folded | default with in_pot and depth_bb | from_gtow; counting; \"none\": off). Left out: on when every range comes from one saved GTO Wizard tree at the line that closes the betting, or when seats says who sat where; else none, and the answer's bunching says why. Always the marginal model (each hand's weight; no cross terms between the live hands), on the CPU and the GPU."},
            "seats": theta_study::spots::bunching::seats_schema(),
            "equity": {"type": "object", "description": "As nash's equity: chip_ev, icm, mtt_icm, fgs, with bounty."},
            "others": {"type": "array", "items": {"type": "number"}, "description": "Stacks of the other seats (ICM)."},
            "table_stacks": {"type": "array", "items": {"type": "number"}, "description": "Instead of others: every seat's chips behind in preflop order, the big blind last, with seat (from 0) on each player. fgs needs it."},
            "moving_button": {"type": "boolean", "description": "How the blinds move after a bust-out (fgs), as in nash; left out: the dead button rule."},
            "iterations": {"type": "integer", "default": 1000}, "target_exploitability": {"type": "number", "default": 0.3},
            "locks": {"type": "array", "items": {"type": "object"}, "description": "[{line, player, strategy: {action: range}, combos?, until_iteration?}]"},
            "lines": multiway::lines_schema(),
            "estimate_only": {"type": "boolean", "default": false, "description": "Size and time first, nothing allocated."},
            "memory_limit_mb": {"type": "number", "description": "Refuse a tree above this (default: THETA_MEMORY_MB, else the memory available)."},
            "threads": {"type": "integer", "description": "0 or absent: THETA_THREADS, else every core."},
            "device": {"type": "string", "enum": ["cpu", "gpu", "gpu_only", "auto"], "default": "auto", "description": "Where the solve iterates (default auto; THETA_DEVICE sets another default). cpu: always the CPU, the same bits on every run. gpu: a 3-player solve, chip EV or any tournament payoff, on the Apple GPU (a theta built with --features gpu, macOS) or on an NVIDIA one (--features gpu-cubecl-cuda), bunching, nodelocks and timed unlocks included; what it does not run (mccfr, 2 or 4 players) solves on the CPU with the reason in run.device_note. gpu_only: an error instead. auto: what `theta tune` measured faster on this machine for the street, size (decisions), payoff, bunching and nodelocks; not measured, by the same tree without nodelocks or bunching, else the GPU from 3,000 decisions on NVIDIA (CUDA) and from 600 after the first 3-way solve of a run, else the CPU, and run.device_note says so."},
            "save": {"type": "string", "description": "After solving, write theta's native save (.theta, kind multiway): these arguments, every regret and strategy sum, locks (exact); postflop_load_multiway opens it."},
            "save_precision": {"enum": ["f32", "strategy16"], "default": "f32", "description": "f32: exact, can be solved further; strategy16: average strategies in 16 bits, smaller, for viewing."},
        }
    });
    theta_study::spots::blinds::schema(&mut s["properties"]);
    s
}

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
    let index = theta_postflop::multiway::save::Index::read_file(&a.file)?;
    let (said, passed_over) = multiway::Contents::read(&index, &a.file)?;
    let mut call = said.typed();
    let read = &said.inputs;
    read.blinds()?.say(&mut call.small_blind, &mut call.big_blind, &mut call.ante, &mut call.ante_type, call.equity.as_ref());
    // Solved without the players who folded: so it is again, whatever its seats would say to a new solve.
    if read.bunching.is_none() && call.bunching.is_none() {
        call.bunching = Some(json!("none"));
    }
    let mut settings = call.said();
    theta_study::rules::put_back(&mut settings, read.rules_of_payoffs(), read.grain(), multiway::grain_of_call);
    let (board, pot) = read.board_and_pot();
    // (As it was typed where that is still the list's folds, for the words of who folded and where the ranges came from.)
    let folds = match &read.bunching {
        None => json!("none"),
        Some(f) => {
            let same = |said: &Value| said.is_object() && theta_study::spots::resolved::Folds::of(said, true).is_ok_and(|s| s == *f);
            call.bunching.take().filter(same).map_or_else(|| f.argument(), Ok)?
        }
    };
    let (algorithm, last_iterate) = index.method();
    let call = multiway::Call {
        // The storage is the file's (its `compressed`), where that fits; its settings' wish was for the solve that wrote it.
        compress: None,
        // The game, the tree's shape and the method are the file's, whatever was typed and whatever is the default by now.
        board: board.into(), pot, bunching: Some(folds), seats: None, cash: None, algorithm: Some(algorithm), low_memory: Some(last_iterate),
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
    rest.as_object_mut().map(|m| m.shift_remove("quality"));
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

/// A call of `postflop_solve_multiway` as its solve reads it. Second: with the files the arguments name read, nothing else changed (a save keeps these).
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
    let given = theta_study::inputs::resolve("postflop_solve_multiway", args)?;
    Ok((multiway::Call::read(&with_cash(&given)?)?, given))
}

/// Taken out of `call`: `bunching` as asked, and where it counts.
fn who_folded(call: &mut multiway::Call) -> Result<(Option<Value>, Option<Value>), String> {
    (call.cash, call.seats) = (None, None);
    let asked = call.bunching.take();
    let counts = asked.as_ref().map(crate::postflop_bunching::method).transpose()?.flatten().is_some();
    Ok((asked.clone(), asked.filter(|_| counts)))
}

/// `given`: the settings for a save, as given (cash preset, bunching). `file`: the game of a file and how it was solved, which win over what `call` names;
/// `passed_over`: what is to be said of it.
fn multiway_of(mut call: multiway::Call, given: Value, file: Option<(String, multiway::Contents)>, passed_over: Vec<String>) -> Result<Output, String> {
    let seats = call.seats.clone();
    let (asked, bunching) = who_folded(&mut call)?;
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
