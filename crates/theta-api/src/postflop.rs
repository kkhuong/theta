//! Heads-up postflop through the API: the sessions themselves (open spots, solve, nodes, locks, save / load, UPI, the
//! exploit tools, play as model) are theta-study's `spots` (refactor phase 6); theta-api lists the operations,
//! dispatches them and keeps the 3-player mode's JSON (`multiway`).

/// `postflop_solve_multiway`'s JSON over theta-postflop's 3-player mode (was theta-multiway's `json.rs`).
pub mod multiway;
mod exploit;
pub(crate) use exploit::{call as exploit_call, operations as exploit_operations};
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

// The heads-up operations: theta-study's, wrapped in theta-api's `Output`.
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
            "players": {"type": "array", "items": {"type": "object"}, "description": "In postflop action order: {name, stack, range, bets?, invested?, seat?}. range: text, or {\"gtow\": {file, line, actor}} as postflop_solve's."},
            "bets": {"type": "object", "description": "{bet: [33, 75], raise: [100], allin: true} for every street, or per flop/turn/river."},
            "cap": {"type": "integer"}, "allin_threshold": {"type": "number"},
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
    iterations: Option<u64>,
    #[serde(default)]
    target_exploitability: Option<f64>,
    #[serde(default)]
    check_every: Option<u64>,
    #[serde(default)]
    lines: Option<Vec<String>>,
    #[serde(default)]
    hand_evs: Option<bool>,
    #[serde(default)]
    detail_depth: Option<u64>,
    #[serde(default)]
    threads: Option<u64>,
    #[serde(default)]
    memory_limit_mb: Option<f64>,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    save_precision: Option<String>,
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
    let (inputs, method) = (index.meta["settings"]["inputs"].clone(), index.meta["method"].clone());
    let read = multiway::inputs::Inputs::parse(&inputs).map_err(|e| format!("{}: {e}", a.file))?;
    let mut spot = index.settings().clone();
    if !spot.is_object() {
        return Err(format!("{}: the file has no settings", a.file));
    }
    // The reader's threads and memory, whatever an older file says of its writer's.
    multiway::without_the_call(&mut spot);
    theta_study::inputs::without_paths(&mut spot);
    theta_study::equity::saved_fgs_depth(&mut spot);
    crate::postflop_bunching::keep_solved(&mut spot);
    let mut passed_over = vec![];
    for name in multiway::unknown(&spot) {
        passed_over.push(theta_runtime::file_notes::unknown_setting(&index.meta, &name)?);
        spot.as_object_mut().map(|m| m.shift_remove(&name));
    }
    let target = multiway::Target::of_file(&index, &mut spot)?;
    read.blinds()?.put_back(&mut spot);
    // Solved without the players who folded: so it is again, whatever its seats would say to a new solve.
    if read.bunching.is_none() && spot["bunching"].is_null() {
        spot["bunching"] = json!("none");
    }
    let settings = spot.clone();
    let m = spot.as_object_mut().unwrap();
    // The storage is the file's (its `compressed`), where that fits; its settings' wish was for the solve that wrote it.
    m.shift_remove("compress");
    m.insert("load".into(), json!(a.file));
    // The game, the tree's shape and the method are the file's, whatever was typed and whatever is the default by now.
    m.insert("board".into(), inputs["tree"]["board"].clone());
    m.insert("pot".into(), inputs["tree"]["pot"].clone());
    // (As it was typed where that is still the list's folds, for the words of who folded and where the ranges came from.)
    let folds = match &read.bunching {
        None => json!("none"),
        Some(f) => {
            let said = m.get("bunching").cloned().unwrap_or_default();
            let same = said.is_object() && theta_study::spots::resolved::Folds::of(&said, true).is_ok_and(|s| s == *f);
            if same { said } else { f.argument()? }
        }
    };
    m.insert("bunching".into(), folds);
    m.shift_remove("seats");
    m.insert("algorithm".into(), method["algorithm"].clone());
    m.insert("low_memory".into(), json!(method["answer"] == "last iterate"));
    if index.meta["isomorphic"] == false {
        m.insert("isomorphism".into(), json!(false));
    }
    m.insert("iterations".into(), json!(index.iteration() as u64 + a.iterations.unwrap_or(0)));
    let mut put = |k: &str, v: Value| {
        if !v.is_null() {
            m.insert(k.into(), v);
        } else if k == "save" || k == "save_precision" {
            m.remove(k);
        }
    };
    put("target_exploitability", json!(a.target_exploitability));
    put("check_every", json!(a.check_every));
    put("lines", json!(a.lines));
    put("hand_evs", json!(a.hand_evs));
    put("detail_depth", json!(a.detail_depth));
    put("threads", json!(a.threads));
    put("memory_limit_mb", json!(a.memory_limit_mb));
    put("save", json!(a.save));
    put("save_precision", json!(a.save_precision));
    put("device", json!(a.device));
    let mut out = multiway_of(&spot, Some((read, target)))?;
    out.json["file"] = json!(a.file);
    if !passed_over.is_empty() {
        passed_over.extend(out.json["file_info"]["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>());
        out.json["file_info"]["notes"] = json!(passed_over);
    }
    out.json["spot"] = settings;
    out.text = serde_json::to_string_pretty(&out.json).unwrap_or_default();
    Ok(out)
}

/// Solving on from a saved game (`load`): FGS without a `depth` of its own keeps the file's, which its numbers belong to
/// (the automatic depth was 1 before 2026-12-24).
fn keep_loaded_fgs_depth(args: &mut Value) -> Result<(), String> {
    let equity = &args["equity"];
    let Some(path) = args.get("load").and_then(Value::as_str) else { return Ok(()) };
    if equity["model"] != "fgs" || (!equity["depth"].is_null() && equity["depth_rules"].is_null()) {
        return Ok(());
    }
    let mut saved = theta_postflop::multiway::save::Index::read_file(path)?.settings().clone();
    theta_study::equity::saved_fgs_depth(&mut saved);
    if saved["equity"]["model"] == "fgs" {
        args["equity"]["depth"] = saved["equity"]["depth"].clone();
        args["equity"].as_object_mut().unwrap().remove("depth_rules");
    }
    Ok(())
}

pub(crate) fn multiway(args: &Value) -> Result<Output, String> {
    multiway_of(args, None)
}

/// A call of `postflop_solve_multiway` as its solve reads it.
struct Call {
    /// With the files the arguments name read, nothing else changed (a save keeps these).
    given: Value,
    /// For `multiway`: without what is read here.
    args: Value,
    /// `bunching` as asked, and where it counts.
    asked: Option<Value>,
    bunching: Option<Value>,
}

fn read_call(args: &Value, of_a_file: bool) -> Result<Call, String> {
    if !args.is_object() {
        return Err("invalid arguments: an object".into());
    }
    for k in ["board", "pot", "players"] {
        if args.get(k).is_none() {
            return Err(format!("invalid arguments: missing field `{k}`"));
        }
    }
    // Files the arguments name, read once: the solve and the save's settings see the same content.
    let mut given = theta_study::inputs::resolve("postflop_solve_multiway", args)?;
    keep_loaded_fgs_depth(&mut given)?;
    // (A file's rake and caps are in its list: today's preset by that name is no matter of it.)
    let mut a = if of_a_file { given.clone() } else { with_cash(&given)? };
    a.as_object_mut().unwrap().remove("cash");
    let asked = a.as_object_mut().unwrap().remove("bunching");
    a.as_object_mut().unwrap().remove("seats");
    let bunching = match &asked {
        Some(b) if crate::postflop_bunching::method(b)?.is_some() => Some(b.clone()),
        _ => None,
    };
    Ok(Call { given, args: a, asked, bunching })
}

/// `file`: the game of a file and how it was solved, which win over what `args` name.
fn multiway_of(args: &Value, file: Option<(multiway::inputs::Inputs, multiway::Target)>) -> Result<Output, String> {
    let Call { given, args: mut a, asked, bunching } = read_call(args, file.is_some())?;
    if a.get("save").is_some_and(|s| !s.is_null()) {
        // The save keeps the arguments as given (cash preset, bunching): postflop_load_multiway
        // rebuilds the game from them.
        let mut settings = given;
        multiway::without_the_call(&mut settings);
        a["save_settings"] = settings;
    }
    let (inputs, target) = file.unzip();
    let beside = multiway::Beside { inputs, folds: bunching.clone(), target };
    let out = match bunching {
        None => {
            let mut out = multiway::solve_with(a, None, &beside)?;
            out["bunching"] = crate::postflop_bunching::used(&Value::Null, false, crate::postflop_bunching::why_none(asked.as_ref(), true));
            out
        }
        Some(b) => {
            let board = a["board"].as_str().ok_or("board: a string")?.to_string();
            let (tables, mut info) = crate::postflop_bunching::build(&b, &board, true)?;
            if let Some(n) = crate::postflop_bunching::narrow(&b, &board, &multiway::ranges(&a, &beside)?)? {
                n.report(&mut info);
            }
            // (The owner, 2026-12-24: keep the cheap method for three players and say so.)
            if let Some(m) = b["method"].as_str().filter(|m| *m != "marginal") {
                info["note"] = json!(format!("asked for {m}: three and more players are always solved with the marginal method"));
            }
            let mut out = multiway::solve_with(a, Some(&tables), &beside)?;
            out["bunching"] = info;
            out
        }
    };
    let text = serde_json::to_string_pretty(&out).unwrap_or_default();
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
