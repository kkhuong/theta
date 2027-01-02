//! Play as model on an open spot (`postflop_play_as_model`) and the reports' `villain_model`: the model's
//! fitting and locking are theta-study's (`crate::models::postflop`, refactor phase 4); here the spot's
//! session, the solve after it and the model's entry in `postflop_locks`.

use super::{get, results_json, run_solver, spot_results, Spot};
use super::aim::{Again, Goal};
use super::Run;
use crate::models::resolve;
use crate::Output;
use super::action::said;
use crate::settle::Unsettled;
use crate::worst_gain::Sides;
use serde::{Deserialize, Serialize};
use theta_runtime::device::Wanted;
use theta_runtime::gains::Rule;
use serde_json::{json, Value};
use std::sync::OnceLock;
use theta_runtime::registry::{Limits, Registry};
use crate::models::postflop::{lock_model, Fit, player_index, unlock_model, NEVER_FOLDS};

/// What is on a spot: whose decisions the model holds (0 OOP, 1 IP), and what `postflop_locks` says of it.
#[derive(Clone)]
struct On {
    player: usize,
    chip: Value,
    /// The fit scaled sizes up from solver noise (`models::postflop::size_warning`).
    size_warning: Option<String>,
}

type Models = Registry<String, On>;

/// What is on each open spot: handle -> the model lock (the resource manager's registry `postflop.models`;
/// an entry goes with its spot, `postflop_close`).
fn models() -> &'static Models {
    static R: OnceLock<&'static Models> = OnceLock::new();
    R.get_or_init(|| Registry::new("postflop.models", Limits::default()).global())
}

/// The model chip of a spot for `postflop_locks` (null when none).
pub fn chip(handle: &str) -> Value {
    models().peek(handle).map_or(Value::Null, |on| on.chip)
}

/// The player (0 OOP, 1 IP) a model is locked onto, if any.
pub fn player(handle: &str) -> Option<usize> {
    models().peek(handle).map(|on| on.player)
}

/// A file opened as `handle` with a player model on it (whose, by which fit).
pub(super) fn opened(handle: &str, of_file: Option<&super::contents::PlayedAs>) {
    let Some(m) = of_file else { return };
    let chip = json!({"player": m.player, "player_index": m.player as usize, "model": Some(&m.name).filter(|n| *n != crate::models::IN_A_FILE), "fit": m.fit, "from_file": true});
    models().insert(handle.to_string(), On { player: m.player as usize, chip, size_warning: None }, 0);
}

/// A model put on, for the same call again, which must change nothing.
pub(super) struct Put {
    /// What was asked, with the user's own nodelocks and incentives.
    asked: Value,
    /// The solve after it (None: none was asked), and the results it left: others mean that something ran since.
    run: Option<Run>,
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

#[derive(Deserialize)]
struct Args {
    handle: Option<String>,
    model: Option<Value>,
    player: Option<String>,
    aggressor: Option<String>,
    streets: Option<Vec<String>>,
    #[serde(default)]
    off: Option<bool>,
    accuracy: Option<f64>,
    accuracy_of: Option<Rule>,
    max_iterations: Option<u64>,
    check_every: Option<u64>,
    dir: Option<String>,
    /// [`Fit::parse`].
    #[serde(default)]
    fit: Value,
}

/// The answer in parts, for the reports (`for_report`).
struct Done {
    handle: String,
    on: On,
    /// None: no solve was asked for.
    run: Option<Run>,
    results: Value,
    sides: Sides,
    exploitability_pct: Option<f64>,
    /// The run without the model that was on before; None: there was none.
    without: Option<Run>,
    text: String,
}

pub fn run(args: &Value) -> Result<Output, String> {
    crate::models::only(args, &["handle", "model", "player", "aggressor", "streets", "off", "accuracy", "accuracy_of", "max_iterations", "check_every", "dir", "fit"])?;
    Rule::named(args)?; // (Refused in its own words, before serde's.)
    let a: Args = crate::parse(args)?;
    if a.off == Some(true) {
        return take_off(a);
    }
    let Done { handle, on, run, results, without, text, .. } = put_on(a)?;
    let mut json = json!({"handle": handle, "model": on.chip, "run": run, "results": results});
    if without.is_some() {
        json["solved_without"] = json!(without);
    }
    Ok(Output { json, text })
}

/// What both ways do first.
struct Ready {
    accuracy: f64,
    max_iterations: u64,
    again: Again,
}

fn ready(spot: &Spot, a: &Args) -> Result<Ready, String> {
    if !spot.fast {
        return Err("play as model needs a spot solved with theta's kernel (algorithm \"theta\", the default)".into());
    }
    let Goal { accuracy, max: max_iterations, .. } = spot.goal(a.accuracy, a.max_iterations);
    // Before anything changes: a refusal half-way would leave the model's nodelocks on.
    spot.engine.may_edit_locks()?;
    super::may_solve_on(spot, max_iterations)?;
    Ok(Ready { accuracy, max_iterations, again: Again { accuracy: a.accuracy, accuracy_of: a.accuracy_of, max: a.max_iterations } })
}

const NO_HANDLE: &str = "missing field `handle`";

fn take_off(a: Args) -> Result<Output, String> {
    let handle = a.handle.as_deref().ok_or(NO_HANDLE)?;
    let spot = get(handle)?;
    let mut spot = spot.lock().unwrap();
    let Ready { again, .. } = ready(&spot, &a)?;
    let p = match &a.player {
        Some(s) => player_index(s)?,
        None => player(handle).ok_or("no model is on this spot")?,
    };
    let user_locks = spot.kept.nodelocks.locked();
    let removed = spot.engine.with_game(|g| unlock_model(g, p, &|path: &str| user_locks.iter().any(|l| l == path)))?;
    forget(handle);
    (spot.kept.model, spot.nodelocks.put) = (None, None);
    super::lock::forget_the_model(&mut spot);
    let run = spot.solve_again(again, |s, to| run_solver(s, to.accuracy, to.max, a.check_every, Some(handle)))?;
    let mut text = format!("model off: {removed} decisions unlocked");
    crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
    Ok(Output { text, json: json!({"handle": handle, "removed": removed, "run": run, "results": results_json(&spot)}) })
}

fn put_on(a: Args) -> Result<Done, String> {
    let handle = a.handle.clone().ok_or(NO_HANDLE)?;
    let spot = get(&handle)?;
    let mut spot = spot.lock().unwrap();
    let Ready { accuracy, max_iterations, again } = ready(&spot, &a)?;
    let (check_every, user_locks) = (a.check_every, spot.kept.nodelocks.locked());
    let profile = resolve(a.model.as_ref().ok_or("model: a name or a profile")?, a.dir.as_deref())?;
    crate::models::must_play(&profile, crate::models::Part::Postflop)?;
    let p = player_index(a.player.as_deref().ok_or("player: oop or ip")?)?;
    let how = Fit::parse(&a.fit)?;
    let aggressor = match a.aggressor.as_deref().unwrap_or("none") {
        "none" => None,
        s => Some(player_index(s)?),
    };
    let asked = json!({"model": profile, "player": p, "fit": how.name(), "aggressor": aggressor, "streets": a.streets, "locks": user_locks, "incentives": spot.nodelocks.incentives});
    let before = player(&handle);
    let who = if p == 0 { "OOP" } else { "IP" };
    if let (Some(on), Some(put), None) = (models().peek(&handle), &spot.nodelocks.put, &spot.kept.stale) {
        if put.asked == asked && put.results == results_json(&spot) {
            let there = |r: &Run| r.exact_best_response == Some(true) || r.converged && r.target_exploitability_pct <= accuracy && a.accuracy_of.is_none();
            let done = max_iterations == 0 || put.run.as_ref().is_some_and(there);
            let mut run = put.run.clone();
            if done {
                run.iter_mut().for_each(|r| r.iterations = 0);
            } else {
                run = Some(spot.solve_again(again, |s, to| solve_against(s, p, to.accuracy, to.max, check_every, &handle))?);
                let results = results_json(&spot);
                spot.nodelocks.put = Some(Put { asked, run: run.clone(), results });
            }
            let mut text = format!("{who} plays as {} already: its decisions stay as they are{}", profile.name, if done { "" } else { "; solved again" });
            if !done {
                run.iter().flat_map(crate::accuracy::went_to).for_each(|l| text.push_str(&format!("\n{l}")));
            }
            return Ok(Done { on, handle, run, results: results_json(&spot), sides: spot.sides(), exploitability_pct: pct_of(&spot), without: None, text });
        }
    }
    // A model on the spot goes off and the spot is solved without it first: the strategies here answer that model, and its player's are
    // its own numbers. (What "off" does, so that a new number gives what "off" and then it would.)
    let mut without = None;
    if let Some(old) = before {
        spot.engine.with_game(|g| unlock_model(g, old, &|path: &str| user_locks.iter().any(|l| l == path)))?;
        forget(&handle);
        (spot.kept.model, spot.nodelocks.put) = (None, None);
        super::lock::forget_the_model(&mut spot);
        // (Also where the new model is only to be nodelocked.)
        let first = Again { max: a.max_iterations.filter(|n| *n > 0), ..again };
        let run = spot.solve_again(first, |s, to| run_solver(s, to.accuracy, to.max, check_every, Some(&handle)))?;
        let cancelled = run.cancelled;
        without = Some(run);
        if cancelled {
            return Err("cancelled: the model that was on is off, the new one is not on".into());
        }
    }
    let first_street = spot.board.len() / 2;
    let keep = |path: &str| user_locks.iter().any(|l| l == path);
    let info = spot.engine.with_game_on(spot.threads, |g| lock_model(g, p, &profile, aggressor, a.streets.as_deref(), first_street, &keep, how));
    // No solve follows that would let the threads go: an open spot keeps none between calls.
    if max_iterations == 0 || !matches!(info, Ok(Ok(_))) {
        spot.engine.release_pool();
    }
    let mut info = info??;
    if info.decisions == 0 {
        info.warning = Some("the model has no number for any decision of its player here: nothing is nodelocked".into());
    }
    let (locked, free) = (info.decisions, info.free);
    let on = On { player: p, chip: json!(info), size_warning: info.size_warning.clone() };
    models().insert(handle.clone(), on.clone(), 0);
    spot.kept.model = (locked > 0).then(|| super::contents::PlayedAs { player: super::ladder_record::Side::of(p), fit: how, name: crate::models::name_in_a_file(&json!(profile.name)) });
    let run = if max_iterations > 0 { Some(spot.solve_again(again, |s, to| solve_against(s, p, to.accuracy, to.max, check_every, &handle))?) } else { None };
    let results = results_json(&spot);
    spot.nodelocks.put = Some(Put { asked, run: run.clone(), results });
    let mut text = format!("{who} plays as {}: {} decisions locked, {} left free (no number){}", profile.name, locked, free,
                       if max_iterations > 0 { "; solved again" } else { "; not solved yet (postflop_resolve)" });
    for w in [&info.warning, &info.size_warning, &info.over_100].into_iter().flatten() {
        text.push_str(&format!("\nwarning: {w}"));
    }
    run.iter().flat_map(crate::accuracy::went_to).for_each(|l| text.push_str(&format!("\n{l}")));
    if let Some(n) = &info.never_folds {
        text.push_str(&format!("\nwarning: {} decision(s) fold less than the model's number, at worst {:.1} % of {:.1} % ({}): {NEVER_FOLDS}", n.decisions, n.reached * 100.0, n.asked * 100.0, n.at));
    }
    if let Some(run) = &without {
        text.push_str("\nthe model that was on went off first, and the spot was solved without it");
        if !run.converged {
            text.push_str(" (stopped before its accuracy: the new model is fitted on that)");
        }
    }
    Ok(Done { handle, on, run, results: results_json(&spot), sides: spot.sides(), exploitability_pct: pct_of(&spot), without, text })
}

/// None: not a number.
fn pct_of(spot: &Spot) -> Option<f64> {
    Some(spot.exploitability_pct()).filter(|x| x.is_finite())
}

/// The other player's answer to the model on `p`. Where the model (with the user's nodelocks) fixes every decision of
/// `p`, it is the exact best response, written in one walk (theta-postflop `Game::install_best_response`): no
/// iterations, and the hero's EV is the best-response value. Before (results/model_lock_br_2026-12-22), the spot was
/// solved again from the equilibrium's regrets and stopped at `accuracy`, the hero up to twice that below his best
/// response. Elsewhere (a decision the model leaves free, a trusted read) it is solved again, the other player's
/// regrets from nothing (GTOpen's cold-hero restart, `Game::restart_cold_hero`): from the equilibrium's regrets he
/// needed 1.5-3x the iterations and stopped with his EV further from his answer (results/cold_hero_2026-12-22).
fn solve_against(spot: &mut Spot, p: usize, accuracy: f64, max_iterations: u64, check_every: Option<u64>, handle: &str) -> Result<Run, String> {
    let started = std::time::Instant::now();
    match spot.engine.with_game_on(spot.threads, |g| g.install_best_response(1 - p))? {
        Ok(()) => {
            spot.results = spot_results(spot)?;
            spot.last_iterate_note = None; // (the solve before it; this answer is exact)
            spot.kept.stale = None;
            spot.engine.release_pool();
            Ok(Run {
                total_iterations: spot.kept.iterations, elapsed_ms: started.elapsed().as_millis() as u64, target_exploitability_pct: accuracy, accuracy_of: spot.stops_by(),
                converged: spot.results.held(spot.stops_by()) <= accuracy.max(0.0) / 100.0 * spot.scale, exploitability_pct: Some(spot.exploitability_pct()),
                device: Wanted::Cpu.name().into(), exact_best_response: Some(true), ..Run::default()
            })
        }
        Err(why) => {
            super::may_solve_on(spot, max_iterations)?;
            spot.engine.with_game(|g| g.restart_cold_hero(1 - p))??;
            let mut run = run_solver(spot, accuracy, max_iterations, check_every, Some(handle))?;
            run.cold_restart = Some(true);
            run.cold_restart_warning = cold_restart_warning(&run, 1 - p);
            run.exact_best_response = Some(false);
            run.exact_best_response_refused = Some(why.into());
            Ok(run)
        }
    }
}

/// A re-solve after the cold restart that stopped before its accuracy (cancelled, or out of iterations): the hero's
/// strategy is then that short re-solve from nothing, not the equilibrium he had nor his answer to the model yet; said
/// so in the run (`cold_restart_warning`) rather than shown as an answer.
pub(super) fn cold_restart_warning(run: &Run, hero: usize) -> Option<String> {
    let finished = run.converged && !run.cancelled;
    let who = if hero == 0 { "OOP" } else { "IP" };
    (!finished).then(|| {
        format!(
            "stopped after {} iterations of a re-solve that restarted {who}'s regrets from nothing ({}): {who}'s strategy is that partial re-solve, not his answer to the model yet; postflop_resolve goes on from here",
            run.iterations,
            if run.cancelled { "cancelled" } else { "before the accuracy" }
        )
    })
}

/// What a flop of a report is against a player model.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Against {
    /// What its nodelock is (`postflop_locks`' `model`).
    pub model: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_warning: Option<String>,
    /// The answer to the model: where it ran, how far it got, and why it is a CPU walk or a solve.
    pub solved_again: SolvedAgain,
    /// The settled-root check of the solve again, when the spot has it on (crate::settle; the reports do).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled: Option<bool>,
    #[serde(default, deserialize_with = "said", skip_serializing_if = "Option::is_none")]
    pub settle_warning: Option<Option<Unsettled>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust: Option<Value>,
    /// "last strategy": the storage keeps no average.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fitted_to: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SolvedAgain {
    pub device: String,
    pub iterations: u64,
    pub exploitability_pct: Option<f64>,
    #[serde(flatten)]
    pub sides: Sides,
    pub exact_best_response: Option<bool>,
    pub note: Option<String>,
}

impl Against {
    /// The model has no number for any decision of its player here.
    pub fn locks_nothing(&self) -> bool {
        #[derive(Deserialize)]
        struct Locked {
            decisions: usize,
        }
        Locked::deserialize(&self.model).is_ok_and(|m| m.decisions == 0)
    }
}

/// For the reports' `villain_model`: the model on the flop's solved spot, solved again, and at trust below 1 trust the read for the other player.
pub(crate) fn for_report(handle: &str, said: VillainModel, accuracy: f64, max_iterations: u64) -> Result<Against, String> {
    let trusted = said.partly_trusted();
    let (accuracy, max_iterations, handle) = (Some(accuracy), Some(max_iterations), Some(handle.to_string()));
    let done = put_on(Args {
        handle: handle.clone(), model: Some(said.model.ok_or("villain_model.model")?), player: Some(said.player.unwrap_or("ip".into())), aggressor: said.aggressor,
        streets: None, off: None, accuracy, accuracy_of: None, max_iterations, check_every: None, dir: said.dir, fit: said.fit,
    })?;
    let ran = done.run.ok_or("the solve against the model ran no iteration")?;
    // Rounded: an exact answer leaves float noise there.
    let pct = done.exploitability_pct.map(|x| (x * 1e4).round() / 1e4);
    let note = match ran.exact_best_response {
        Some(true) => Some("the model fixes every decision of its player: the answer is one walk on the CPU, no iterations".into()),
        _ => ran.device_note.flatten(),
    };
    let mut out = Against {
        model: done.on.chip, size_warning: done.on.size_warning,
        solved_again: SolvedAgain { device: ran.device, iterations: ran.iterations, exploitability_pct: pct, sides: done.sides, exact_best_response: ran.exact_best_response, note },
        settled: ran.settle.as_ref().map(|s| s.settled), settle_warning: ran.settle.is_some().then_some(ran.settle_warning), ..Against::default()
    };
    if let Some(trust) = trusted {
        let hero = if done.on.player == 0 { "ip" } else { "oop" };
        let ask = super::exploit::TrustArgs { handle: handle.unwrap_or_default(), hero: Some(hero.into()), trust: Some(trust), accuracy, max_iterations, ..Default::default() };
        out.trust = Some(super::exploit::trust_levels(ask)?.0.into_iter().next().unwrap_or(Value::Null));
    }
    Ok(out)
}

/// A report's `villain_model`.
#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct VillainModel {
    pub model: Option<Value>,
    pub player: Option<String>,
    pub aggressor: Option<String>,
    pub trust: Option<serde_json::Number>,
    pub dir: Option<String>,
    #[serde(default)]
    pub fit: Value,
}

impl VillainModel {
    /// Of a call; None: the report is against no model.
    pub fn of(v: Option<&Value>) -> Result<Option<VillainModel>, String> {
        v.filter(|v| !v.is_null()).map(|v| theta_runtime::objects::one(v).map_err(|e: serde_json::Error| format!("villain_model: {e}"))).transpose()
    }

    /// The model's name (None: a profile without one, or a model named by a call from inside).
    pub fn name(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct Called {
            name: Option<String>,
        }
        Called::deserialize(self.model.as_ref().filter(|m| m.is_object())?).ok()?.name
    }

    /// Who plays as the model (0 OOP, 1 IP; IP by default).
    pub fn player_index(&self) -> Result<usize, String> {
        player_index(self.player.as_deref().unwrap_or("ip"))
    }

    /// How much the other player trusts the read, below all of it.
    pub fn partly_trusted(&self) -> Option<f64> {
        self.trust.as_ref().and_then(|t| t.as_f64()).filter(|t| *t < 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name nobody knows, or a value that would have been passed over (an accuracy in quotes solved to the default one until 2026-12-30), is refused.
    #[test]
    fn a_misspelled_name_or_another_kind_is_refused() {
        let refused = |more: Value| {
            let mut a = json!({"handle": "t-none", "model": "nit", "player": "ip"});
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            run(&a).unwrap_err()
        };
        assert!(refused(json!({"acuracy": 1})).contains("unknown field `acuracy`"));
        for wrong in [json!({"accuracy": "1"}), json!({"streets": "river"}), json!({"off": "yes"}), json!({"max_iterations": -1}), json!({"dir": 5})] {
            assert!(refused(wrong.clone()).starts_with("invalid arguments: "), "{wrong}");
        }
        assert!(refused(json!({"accuracy_of": "x"})).starts_with("accuracy_of is"));
        assert!(VillainModel::of(Some(&json!({"model": "nit", "trst": 0.5}))).err().unwrap().contains("unknown field `trst`"));
        assert_eq!(for_report("t-none", VillainModel::default(), 1.0, 10).err().unwrap(), "villain_model.model");
        let run = json!({"iterations": 1, "total_iterations": 1, "elapsed_ms": 1, "target_exploitability_pct": 1, "accuracy_off": "largest gain"});
        assert!(Run::deserialize(&run).is_err_and(|e| e.to_string().contains("missing field `accuracy_of`")));
    }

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
        let ran = |converged: bool, cancelled: bool| Run { iterations: 7, converged, cancelled, ..Run::default() };
        assert!(cold_restart_warning(&ran(false, true), 0).unwrap().contains("cancelled"));
        assert!(cold_restart_warning(&ran(true, false), 0).is_none());
    }
}
