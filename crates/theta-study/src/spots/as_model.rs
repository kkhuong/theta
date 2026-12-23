//! Play as model on an open spot (`postflop_play_as_model`) and the reports' `villain_model`: the model's
//! fitting and locking are theta-study's (`crate::models::postflop`, refactor phase 4); here the spot's
//! session, the solve after it and the model's entry in `postflop_locks`.

use super::{get, results_json, run_solver, spot_results, Spot};
use crate::models::resolve;
use crate::Output;
use serde_json::{json, Value};
use std::sync::OnceLock;
use theta_runtime::registry::{Limits, Registry};
use crate::models::postflop::{lock_model, player_index, unlock_model};

type Models = Registry<String, Value>;

/// What is on each open spot: handle -> the model lock (the resource manager's registry `postflop.models`;
/// an entry goes with its spot, `postflop_close`).
fn models() -> &'static Models {
    static R: OnceLock<&'static Models> = OnceLock::new();
    R.get_or_init(|| Registry::new("postflop.models", Limits::default()).global())
}

/// The model chip of a spot for `postflop_locks` (null when none).
pub fn chip(handle: &str) -> Value {
    models().peek(handle).unwrap_or(Value::Null)
}

/// The player (0 OOP, 1 IP) a model is locked onto, if any.
pub fn player(handle: &str) -> Option<usize> {
    models().peek(handle).and_then(|v| v["player_index"].as_u64()).map(|p| p as usize)
}

pub fn forget(handle: &str) {
    models().remove(handle);
}

/// Every spot closed (`postflop_close` all).
pub fn forget_all() {
    models().clear();
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["handle"],
        "properties": {
            "handle": {"type": "string", "description": "A spot from postflop_solve or postflop_load (theta's kernel)."},
            "model": {"type": ["string", "object"], "description": "A model name (model_list) or a profile."},
            "player": {"type": "string", "enum": ["oop", "ip"], "description": "Who plays as the model."},
            "aggressor": {"type": "string", "enum": ["oop", "ip", "none"], "default": "none",
                          "description": "Who made the last raise before the spot's first street (the preflop raiser): his first bet there is a c-bet, the other's a lead. none: every first bet is a stab."},
            "streets": {"type": "array", "items": {"type": "string", "enum": ["flop", "turn", "river"]}, "description": "Only these streets (default: all)."},
            "off": {"type": "boolean", "default": false, "description": "Remove the model's locks (the player's own node locks stay)."},
            "accuracy": {"type": "number", "default": 0.5, "description": "Solve again until exploitability is at most this % of the pot."},
            "max_iterations": {"type": "integer", "description": "0: lock only, solve later (postflop_resolve). Default: 2000 on a flop, 1200 on a turn or a river."},
            "check_every": {"type": "integer"},
            "dir": {"type": "string", "description": "The models folder."},
        }
    })
}

pub fn run(args: &Value) -> Result<Output, String> {
    crate::models::only(args, &["handle", "model", "player", "aggressor", "streets", "off", "accuracy", "max_iterations", "check_every", "dir"])?;
    let handle = args["handle"].as_str().ok_or("missing field `handle`")?.to_string();
    let spot = get(&handle)?;
    let mut spot = spot.lock().unwrap();
    if !spot.fast {
        return Err("play as model needs a spot solved with theta's kernel (algorithm \"theta\", the default)".into());
    }
    let max_iterations = args.get("max_iterations").and_then(Value::as_u64).unwrap_or_else(|| spot.default_max_iterations());
    let accuracy = args.get("accuracy").and_then(Value::as_f64).unwrap_or(0.5);
    let check_every = args.get("check_every").and_then(Value::as_u64);
    let user_locks = spot.locked.clone();
    if args.get("off").and_then(Value::as_bool).unwrap_or(false) {
        let p = match args.get("player").and_then(Value::as_str) {
            Some(s) => player_index(s)?,
            None => player(&handle).ok_or("no model is on this spot")?,
        };
        let removed = spot.engine.with_game(|g| unlock_model(g, p, &|path: &str| user_locks.iter().any(|l| l == path)))?;
        forget(&handle);
        let run = run_solver(&mut spot, accuracy, max_iterations, check_every, Some(&handle))?;
        return Ok(Output { text: format!("model off: {removed} decisions unlocked"), json: json!({"handle": handle, "removed": removed, "run": run, "results": results_json(&spot)}) });
    }
    let profile = resolve(args.get("model").ok_or("model: a name or a profile")?, args.get("dir").and_then(Value::as_str))?;
    let p = player_index(args.get("player").and_then(Value::as_str).ok_or("player: oop or ip")?)?;
    let aggressor = match args.get("aggressor").and_then(Value::as_str).unwrap_or("none") {
        "none" => None,
        s => Some(player_index(s)?),
    };
    let streets: Option<Vec<String>> = args.get("streets").and_then(|v| serde_json::from_value(v.clone()).ok());
    if let Some(old) = player(&handle) {
        spot.engine.with_game(|g| unlock_model(g, old, &|path: &str| user_locks.iter().any(|l| l == path)))?;
    }
    let first_street = spot.board.len() / 2;
    let keep = |path: &str| user_locks.iter().any(|l| l == path);
    let info = spot.engine.with_game(|g| lock_model(g, p, &profile, aggressor, streets.as_deref(), first_street, &keep))??;
    let who = if p == 0 { "OOP" } else { "IP" };
    let locked = info["decisions"].as_u64().unwrap_or(0);
    let free = info["free"].as_u64().unwrap_or(0);
    models().insert(handle.clone(), info.clone(), 0);
    let run = if max_iterations > 0 { solve_against(&mut spot, p, accuracy, max_iterations, check_every, &handle)? } else { Value::Null };
    let text = format!("{who} plays as {}: {} decisions locked, {} left free (no number){}", profile["name"].as_str().unwrap_or("model"), locked, free,
                       if max_iterations > 0 { "; solved again" } else { "; not solved yet (postflop_resolve)" });
    Ok(Output { json: json!({"handle": handle, "model": info, "run": run, "results": results_json(&spot)}), text })
}


/// The other player's answer to the model on `p`. Where the model (with the user's nodelocks) fixes every decision of
/// `p`, it is the exact best response, written in one walk (theta-postflop `Game::install_best_response`): no
/// iterations, and the hero's EV is the best-response value. Before (results/model_lock_br_2026-12-22), the spot was
/// solved again from the equilibrium's regrets and stopped at `accuracy`, the hero up to twice that below his best
/// response. Elsewhere (a decision the model leaves free, a trusted read) it is solved again, the other player's
/// regrets from nothing (GTOpen's cold-hero restart, `Game::restart_cold_hero`): from the equilibrium's regrets he
/// needed 2-3x the iterations and stopped with his EV further from his answer (results/cold_hero_2026-12-22).
fn solve_against(spot: &mut Spot, p: usize, accuracy: f64, max_iterations: u64, check_every: Option<u64>, handle: &str) -> Result<Value, String> {
    let started = std::time::Instant::now();
    match spot.engine.with_game(|g| g.install_best_response(1 - p))? {
        Ok(()) => {
            spot.results = spot_results(spot)?;
            let pct = spot.results.exploitability / spot.scale * 100.0;
            Ok(json!({"iterations": 0, "total_iterations": spot.iterations, "elapsed_ms": started.elapsed().as_millis() as u64,
                      "target_exploitability_pct": accuracy, "converged": spot.results.exploitability <= accuracy.max(0.0) / 100.0 * spot.scale,
                      "exploitability_pct": pct, "cancelled": false, "device": "cpu", "exact_best_response": true}))
        }
        Err(why) => {
            spot.engine.with_game(|g| g.restart_cold_hero(1 - p))??;
            let mut run = run_solver(spot, accuracy, max_iterations, check_every, Some(handle))?;
            run["exact_best_response"] = json!(false);
            run["exact_best_response_refused"] = json!(why);
            Ok(run)
        }
    }
}

/// For the reports' `villain_model` ({model, player, aggressor, trust, dir}): the model on the
/// flop's solved spot, solved again, and at trust below 1 trust the read for the other player.
pub fn for_report(handle: &str, v: &Value, accuracy: f64, max_iterations: u64) -> Result<Value, String> {
    let mut a = json!({"handle": handle, "model": v.get("model").cloned().ok_or("villain_model.model")?,
                       "player": v.get("player").cloned().unwrap_or(json!("ip")), "aggressor": v.get("aggressor").cloned().unwrap_or(json!("none")),
                       "accuracy": accuracy, "max_iterations": max_iterations});
    if let Some(d) = v.get("dir") {
        a["dir"] = d.clone();
    }
    let r = run(&a)?.json;
    let mut out = json!({"model": r["model"]});
    // The settled-root check of the solve again, when the spot has it on (crate::settle; the reports do).
    if let Some(st) = r["run"].get("settle").filter(|x| x.is_object()) {
        out["settled"] = st["settled"].clone();
        out["settle_warning"] = r["run"].get("settle_warning").cloned().unwrap_or(Value::Null);
    }
    if let Some(t) = v.get("trust").and_then(Value::as_f64).filter(|t| *t < 1.0) {
        let hero = if r["model"]["player_index"] == 0 { "ip" } else { "oop" };
        let tr = super::exploit::call("postflop_trust", &json!({"handle": handle, "trust": t, "hero": hero, "accuracy": accuracy, "max_iterations": max_iterations}))
            .expect("an exploit operation")?
            .json;
        out["trust"] = tr["points"].get(0).cloned().unwrap_or(Value::Null);
    }
    Ok(out)
}
