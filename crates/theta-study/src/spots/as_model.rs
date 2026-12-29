//! Play as model on an open spot (`postflop_play_as_model`) and the reports' `villain_model`: the model's
//! fitting and locking are theta-study's (`crate::models::postflop`, refactor phase 4); here the spot's
//! session, the solve after it and the model's entry in `postflop_locks`.

use super::{get, results_json, run_solver, spot_results, Spot};
use super::aim::{Again, Goal};
use crate::models::resolve;
use crate::Output;
use theta_runtime::gains::Rule;
use serde_json::{json, Value};
use std::sync::OnceLock;
use theta_runtime::registry::{Limits, Registry};
use crate::models::postflop::{lock_model, Fit, player_index, unlock_model, NEVER_FOLDS};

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

/// A file opened as `handle` with a player model on it (`saving::MODEL`: whose, by which fit).
pub(super) fn opened(handle: &str, of_file: Option<&Value>) {
    let Some(m) = of_file else { return };
    let Some(Ok(p)) = m["player"].as_str().map(player_index) else { return };
    models().insert(handle.to_string(), json!({"player": m["player"], "player_index": p, "model": Some(&m["name"]).filter(|n| **n != crate::models::IN_A_FILE), "fit": m["fit"], "from_file": true}), 0);
}

/// A model put on, for the same call again, which must change nothing.
pub(super) struct Put {
    /// What was asked, with the user's own nodelocks and incentives.
    asked: Value,
    /// The solve after it (null: none was asked), and the results it left: others mean that something ran since.
    run: Value,
    results: Value,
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
            "accuracy_of": crate::accuracy::schema_again(),
            "accuracy": crate::accuracy::schema_of_the_target_again(),
            "max_iterations": {"type": "integer", "description": "0: lock only, solve later (postflop_resolve). Default: the spot's own limit, at least 2000 on a flop and 1200 on a turn or a river."},
            "check_every": {"type": "integer"},
            "dir": {"type": "string", "description": "The models folder."},
            "fit": {"type": "string", "enum": ["folds", "ev", "scale"], "default": "folds", "description": "How the model's numbers are put on the solved strategy. folds: the folds go to the hands that lose least by folding, each combo by its own EVs against the other range (blockers count; where two EVs are closer than the solve's own accuracy, the hands it folds more often itself first), then raises are scaled within what goes on, and bets by one factor for every hand. ev: bets and raises by smallest EV loss too; not the default, as an action the solve never takes has no settled EV. scale: every hand by one factor, folds too (the only way until 2026-12-28). With all, a hand nothing in the other range beats never folds on the river."},
        }
    })
}

pub fn run(args: &Value) -> Result<Output, String> {
    crate::models::only(args, &["handle", "model", "player", "aggressor", "streets", "off", "accuracy", "accuracy_of", "max_iterations", "check_every", "dir", "fit"])?;
    let handle = args["handle"].as_str().ok_or("missing field `handle`")?.to_string();
    let spot = get(&handle)?;
    let mut spot = spot.lock().unwrap();
    if !spot.fast {
        return Err("play as model needs a spot solved with theta's kernel (algorithm \"theta\", the default)".into());
    }
    let (named, named_max) = (args.get("accuracy").and_then(Value::as_f64), args.get("max_iterations").and_then(Value::as_u64));
    let Goal { accuracy, max: max_iterations, .. } = spot.goal(named, named_max);
    // Before anything changes: a refusal half-way would leave the model's nodelocks on.
    spot.engine.may_edit_locks()?;
    super::may_solve_on(&spot, max_iterations)?;
    let again = Again { accuracy: named, accuracy_of: Rule::named(args)?, max: named_max };
    let check_every = args.get("check_every").and_then(Value::as_u64);
    let user_locks = spot.locked.clone();
    if args.get("off").and_then(Value::as_bool).unwrap_or(false) {
        let p = match args.get("player").and_then(Value::as_str) {
            Some(s) => player_index(s)?,
            None => player(&handle).ok_or("no model is on this spot")?,
        };
        let removed = spot.engine.with_game(|g| unlock_model(g, p, &|path: &str| user_locks.iter().any(|l| l == path)))?;
        forget(&handle);
        (spot.nodelocks.model, spot.nodelocks.put) = (None, None);
        let run = spot.solve_again(again, |s, to| run_solver(s, to.accuracy, to.max, check_every, Some(&handle)))?;
        let mut text = format!("model off: {removed} decisions unlocked");
        crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
        return Ok(Output { text, json: json!({"handle": handle, "removed": removed, "run": run, "results": results_json(&spot)}) });
    }
    let profile = resolve(args.get("model").ok_or("model: a name or a profile")?, args.get("dir").and_then(Value::as_str))?;
    crate::models::must_play(&profile, "postflop")?;
    let p = player_index(args.get("player").and_then(Value::as_str).ok_or("player: oop or ip")?)?;
    let how = Fit::parse(&args["fit"])?;
    let aggressor = match args.get("aggressor").and_then(Value::as_str).unwrap_or("none") {
        "none" => None,
        s => Some(player_index(s)?),
    };
    let streets: Option<Vec<String>> = args.get("streets").and_then(|v| serde_json::from_value(v.clone()).ok());
    let asked = json!({"model": profile, "player": p, "fit": how.name(), "aggressor": aggressor, "streets": streets, "locks": user_locks, "incentives": spot.nodelocks.incentives});
    let before = player(&handle);
    let who = if p == 0 { "OOP" } else { "IP" };
    if let (Some(_), Some(put), None) = (before, &spot.nodelocks.put, &spot.nodelocks.stale) {
        if put.asked == asked && put.results == results_json(&spot) {
            let done = max_iterations == 0 || put.run["exact_best_response"] == true
                || (put.run["converged"] == true && put.run["target_exploitability_pct"].as_f64().is_some_and(|x| x <= accuracy) && args.get("accuracy_of").is_none());
            let mut run = put.run.clone();
            if done {
                if run.is_object() {
                    run["iterations"] = json!(0);
                }
            } else {
                run = spot.solve_again(again, |s, to| solve_against(s, p, to.accuracy, to.max, check_every, &handle))?;
                let results = results_json(&spot);
                spot.nodelocks.put = Some(Put { asked, run: run.clone(), results });
            }
            let mut text = format!("{who} plays as {} already: its decisions stay as they are{}", profile["name"].as_str().unwrap_or("model"), if done { "" } else { "; solved again" });
            if !done {
                crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
            }
            return Ok(Output { json: json!({"handle": handle, "model": chip(&handle), "run": run, "results": results_json(&spot)}), text });
        }
    }
    // A model on the spot goes off and the spot is solved without it first: the strategies here answer that model, and its player's are
    // its own numbers. (What "off" does, so that a new number gives what "off" and then it would.)
    let mut without = Value::Null;
    if let Some(old) = before {
        spot.engine.with_game(|g| unlock_model(g, old, &|path: &str| user_locks.iter().any(|l| l == path)))?;
        forget(&handle);
        (spot.nodelocks.model, spot.nodelocks.put) = (None, None);
        // (Also where the new model is only to be nodelocked.)
        let first = Again { max: named_max.filter(|n| *n > 0), ..again };
        without = spot.solve_again(first, |s, to| run_solver(s, to.accuracy, to.max, check_every, Some(&handle)))?;
        if without["cancelled"] == true {
            return Err("cancelled: the model that was on is off, the new one is not on".into());
        }
    }
    let first_street = spot.board.len() / 2;
    let keep = |path: &str| user_locks.iter().any(|l| l == path);
    let info = spot.engine.with_game_on(spot.threads, |g| lock_model(g, p, &profile, aggressor, streets.as_deref(), first_street, &keep, how));
    // No solve follows that would let the threads go: an open spot keeps none between calls.
    if max_iterations == 0 || !matches!(info, Ok(Ok(_))) {
        spot.engine.release_pool();
    }
    let mut info = info??;
    if info["decisions"] == 0 {
        info["warning"] = json!("the model has no number for any decision of its player here: nothing is nodelocked");
    }
    let info = info;
    let locked = info["decisions"].as_u64().unwrap_or(0);
    let free = info["free"].as_u64().unwrap_or(0);
    models().insert(handle.clone(), info.clone(), 0);
    spot.nodelocks.model = (locked > 0).then(|| json!({"player": who, "fit": how.name(), "name": crate::models::name_in_a_file(&profile["name"])}));
    let run = if max_iterations > 0 { spot.solve_again(again, |s, to| solve_against(s, p, to.accuracy, to.max, check_every, &handle))? } else { Value::Null };
    let results = results_json(&spot);
    spot.nodelocks.put = Some(Put { asked, run: run.clone(), results });
    let mut text = format!("{who} plays as {}: {} decisions locked, {} left free (no number){}", profile["name"].as_str().unwrap_or("model"), locked, free,
                       if max_iterations > 0 { "; solved again" } else { "; not solved yet (postflop_resolve)" });
    for w in ["warning", "size_warning", "over_100"].iter().filter_map(|k| info[*k].as_str()) {
        text.push_str(&format!("\nwarning: {w}"));
    }
    crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
    if let Some(n) = info.get("never_folds") {
        let pct = |k: &str| n[k].as_f64().unwrap_or(0.0) * 100.0;
        text.push_str(&format!("\nwarning: {} decision(s) fold less than the model's number, at worst {:.1} % of {:.1} % ({}): {NEVER_FOLDS}", n["decisions"], pct("reached"), pct("asked"), n["at"].as_str().unwrap_or("")));
    }
    let mut json = json!({"handle": handle, "model": info, "run": run, "results": results_json(&spot)});
    if without.is_object() {
        text.push_str("\nthe model that was on went off first, and the spot was solved without it");
        if without["converged"] == false {
            text.push_str(" (stopped before its accuracy: the new model is fitted on that)");
        }
        json["solved_without"] = without;
    }
    Ok(Output { json, text })
}


/// The other player's answer to the model on `p`. Where the model (with the user's nodelocks) fixes every decision of
/// `p`, it is the exact best response, written in one walk (theta-postflop `Game::install_best_response`): no
/// iterations, and the hero's EV is the best-response value. Before (results/model_lock_br_2026-12-22), the spot was
/// solved again from the equilibrium's regrets and stopped at `accuracy`, the hero up to twice that below his best
/// response. Elsewhere (a decision the model leaves free, a trusted read) it is solved again, the other player's
/// regrets from nothing (GTOpen's cold-hero restart, `Game::restart_cold_hero`): from the equilibrium's regrets he
/// needed 1.5-3x the iterations and stopped with his EV further from his answer (results/cold_hero_2026-12-22).
fn solve_against(spot: &mut Spot, p: usize, accuracy: f64, max_iterations: u64, check_every: Option<u64>, handle: &str) -> Result<Value, String> {
    let started = std::time::Instant::now();
    match spot.engine.with_game_on(spot.threads, |g| g.install_best_response(1 - p))? {
        Ok(()) => {
            spot.results = spot_results(spot)?;
            spot.last_iterate_note = None; // (the solve before it; this answer is exact)
            spot.nodelocks.stale = None;
            spot.engine.release_pool();
            let pct = spot.results.exploitability / spot.scale * 100.0;
            Ok(json!({"iterations": 0, "total_iterations": spot.iterations, "elapsed_ms": started.elapsed().as_millis() as u64,
                      "target_exploitability_pct": accuracy, "accuracy_of": spot.stops_by(), "converged": spot.results.held(spot.stops_by()) <= accuracy.max(0.0) / 100.0 * spot.scale,
                      "exploitability_pct": pct, "cancelled": false, "device": "cpu", "exact_best_response": true}))
        }
        Err(why) => {
            super::may_solve_on(spot, max_iterations)?;
            spot.engine.with_game(|g| g.restart_cold_hero(1 - p))??;
            let mut run = run_solver(spot, accuracy, max_iterations, check_every, Some(handle))?;
            run["cold_restart"] = json!(true);
            if let Some(w) = cold_restart_warning(&run, 1 - p) {
                run["cold_restart_warning"] = json!(w);
            }
            run["exact_best_response"] = json!(false);
            run["exact_best_response_refused"] = json!(why);
            Ok(run)
        }
    }
}

/// A re-solve after the cold restart that stopped before its accuracy (cancelled, or out of iterations): the hero's
/// strategy is then that short re-solve from nothing, not the equilibrium he had nor his answer to the model yet; said
/// so in the run (`cold_restart_warning`) rather than shown as an answer.
pub(super) fn cold_restart_warning(run: &Value, hero: usize) -> Option<String> {
    let finished = run["converged"].as_bool().unwrap_or(false) && !run["cancelled"].as_bool().unwrap_or(false);
    let who = if hero == 0 { "OOP" } else { "IP" };
    (!finished).then(|| {
        format!(
            "stopped after {} iterations of a re-solve that restarted {who}'s regrets from nothing ({}): {who}'s strategy is that partial re-solve, not his answer to the model yet; postflop_resolve goes on from here",
            run["iterations"].as_u64().unwrap_or(0),
            if run["cancelled"].as_bool().unwrap_or(false) { "cancelled" } else { "before the accuracy" }
        )
    })
}

/// For the reports' `villain_model` ({model, player, aggressor, trust, dir}): the model on the
/// flop's solved spot, solved again, and at trust below 1 trust the read for the other player.
pub fn for_report(handle: &str, v: &Value, accuracy: f64, max_iterations: u64) -> Result<Value, String> {
    let mut a = json!({"handle": handle, "model": v.get("model").cloned().ok_or("villain_model.model")?,
                       "player": v.get("player").cloned().unwrap_or(json!("ip")), "aggressor": v.get("aggressor").cloned().unwrap_or(json!("none")),
                       "accuracy": accuracy, "max_iterations": max_iterations});
    for k in ["dir", "fit"] {
        if let Some(x) = v.get(k) {
            a[k] = x.clone();
        }
    }
    let r = run(&a)?.json;
    let mut out = json!({"model": r["model"]});
    if r["model"]["size_warning"].is_string() {
        out["size_warning"] = r["model"]["size_warning"].clone();
    }
    // The answer to the model: where it ran, how far it got, and why it is a CPU walk or a solve.
    let run = &r["run"];
    // Rounded: an exact answer leaves float noise there.
    let pct = r["results"]["exploitability_pct"].as_f64().map(|x| (x * 1e4).round() / 1e4);
    out["solved_again"] = json!({"device": run["device"], "iterations": run["iterations"], "exploitability_pct": pct,
                                 "worst_gain": r["results"]["worst_gain"], "weaker_side": r["results"]["weaker_side"], "exact_best_response": run["exact_best_response"]});
    out["solved_again"]["note"] = if run["exact_best_response"] == true {
        json!("the model fixes every decision of its player: the answer is one walk on the CPU, no iterations")
    } else {
        run["device_note"].clone()
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A model put on a spot, solved against (a second solve, or one walk) or not at all: the spot keeps no threads after.
    #[test]
    fn a_model_leaves_no_threads_on_the_spot() {
        let h = "t-model-threads";
        crate::spots::solve(&json!({"handle": h, "board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40, "oop_range": "AA-22,AK,KQ,QJ,JT", "ip_range": "AA-22,AK,KQ,QJ,T9",
            "bets": {"river": {"bet": "50", "raise": "100"}}, "cap": 2, "accuracy": 1, "max_iterations": 50, "threads": 2}))
        .unwrap();
        let free = json!({"postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}});
        let fixed = json!({"postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6, "fold_to_bet": 0.4, "raise_vs_bet": 0.1, "fold_to_raise": 0.5, "reraise": 0.1}}});
        for (model, max) in [(&free, 0), (&fixed, 0), (&free, 20), (&fixed, 20)] {
            run(&json!({"handle": h, "model": model, "player": "ip", "max_iterations": max})).unwrap();
            assert!(!get(h).unwrap().lock().unwrap().engine.holds_threads(), "max_iterations {max}, {model}");
        }
        crate::spots::close(&json!({"handle": h})).unwrap();
    }

    /// The play as model of a river spot by a model without raise numbers (decisions facing a raise stay free): the
    /// re-solve restarts the hero cold; stopped short (2 iterations, as a cancel leaves it) the run says the hero's
    /// strategy is a partial re-solve; solved to the accuracy it says nothing.
    #[test]
    fn a_short_cold_restart_is_reported() {
        let solve = |handle: &str| {
            crate::spots::solve(&json!({"handle": handle, "board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40,
                "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9,98", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s",
                "bets": {"river": {"bet": "50,100", "raise": "100"}}, "cap": 2, "accuracy": 0.2, "max_iterations": 400}))
            .unwrap();
        };
        let model = json!({"postflop": {"any": {"stab": 0.9, "cbet": 0.9, "lead": 0.9, "fold_to_bet": 0.2, "raise_vs_bet": 0.0, "bet_size_pct": 100}}});
        for (handle, max, short) in [("t-cold-short", 2, true), ("t-cold-full", 2000, false)] {
            solve(handle);
            let out = run(&json!({"handle": handle, "model": model, "player": "ip", "max_iterations": max, "accuracy": 0.2})).unwrap().json;
            let r = &out["run"];
            assert_eq!(r["exact_best_response"], json!(false), "{handle}: the model leaves decisions free");
            assert_eq!(r["cold_restart"], json!(true), "{handle}");
            assert_eq!(r.get("cold_restart_warning").is_some(), short, "{handle}: {r}");
            crate::spots::close(&json!({"handle": handle})).unwrap();
        }
        let cancelled = json!({"converged": false, "cancelled": true, "iterations": 7});
        assert!(cold_restart_warning(&cancelled, 0).unwrap().contains("cancelled"));
        assert!(cold_restart_warning(&json!({"converged": true, "cancelled": false}), 0).is_none());
    }
}
