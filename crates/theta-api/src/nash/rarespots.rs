//! `rare_spots` of `nash` and `load`: deals aimed at the decisions marked "not solved yet", one that was opened or all of them (the
//! pass), after everything else a call does (`theta_preflop::mc::rarespots`), and what the answer says of it.

use super::*;
use std::time::Instant;
use theta_preflop::mc::rarespots::Aim;
use theta_preflop::mc::McSolver;
use theta_preflop::rare::{RarePass, AIMED_DEALS, SOLVED_VISITS};
use theta_runtime::error::Error;

#[derive(Deserialize, Clone)]
#[serde(untagged, expecting = "rare_spots takes \"all\" or {\"node\": a decision}")]
pub enum RareSpotsArg {
    Every(Every),
    Opened(Opened),
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Every {
    All,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Opened {
    /// This decision, after the unsolved ones on the way to it. (Not `to`: the server takes that for a file's name.)
    node: Selector,
}

/// The refused decisions the text names; the JSON has all of them.
const REFUSED_SHOWN: usize = 5;

pub(crate) fn schema() -> Value {
    json!({
        "description": format!("Monte Carlo, last: solve rare spots. {{\"node\": …}}: the decision that is looked at, after those on the way to it; \
            \"all\": every one of the hand (default: none). Each decision marked not_solved_yet (reached under 0.1 % of the time, with under \
            {SOLVED_VISITS} visits) gets {AIMED_DEALS} deals of its own. The rare decisions of a line learn together, each against what the others \
            play by then, and those that were solved before learn on with them. Every decision that is not rare \
            stays as it is, to the last bit; the players' EVs too, which the answer then calls stale. `node` gets them too when it is no rare one \
            but has hands without a strategy (unsolved). One whose ranges never fit \
            together (three players on AA) is refused and said. The answer's rare_spots has what was done; after \"all\" the hand and its file \
            keep it too (rare_pass). Not in HRC mode."),
        "anyOf": [
            {"const": "all"},
            {"type": "object", "additionalProperties": false, "required": ["node"], "properties": {
                "node": {"type": ["integer", "string"], "description": "The decision: its position among the decisions or its path."}
            }}
        ]
    })
}

/// What became of the decisions: the answer's `rare_spots`.
#[derive(serde::Serialize)]
pub(crate) struct Done {
    deals_each: u64,
    /// How many decisions got deals: those to solve, and the rare ones that learnt on with them.
    learned: usize,
    finished: usize,
    refused: Vec<Refused>,
    /// Not come to: it was stopped.
    left: usize,
}

#[derive(serde::Serialize)]
struct Refused {
    path: String,
    seat: String,
    why: String,
}

/// Refused before the first deal of the call: what `rare_spots` cannot do. After that it cannot fail: a live session keeps no copy of the hand for it.
pub(super) fn check(a: &McOptions, solver: &McSolver) -> Result<(), Error> {
    let Some(arg) = &a.rare_spots else { return Ok(()) };
    if solver.setup.compat.is_hrc() {
        return Err("rare_spots: not in HRC mode, whose answers are HRC's".into());
    }
    // (A part before it may make the decision: a branch, a step. Those keep the copy.)
    match arg {
        RareSpotsArg::Opened(o) if !a.has_later_parts() => solver.rare_spots_at(branch::find_decision(solver, &o.node)?).map(drop),
        _ => solver.rare_spots_at(0).map(drop),
    }
}

/// The run; its part of the answer, and whether it was stopped. None: the call asks for none.
pub(super) fn run(a: &McOptions, solver: &mut McSolver) -> Result<Option<(Done, bool)>, Error> {
    let Some(arg) = &a.rare_spots else { return Ok(None) };
    let opened = match arg {
        RareSpotsArg::Every(Every::All) => None,
        RareSpotsArg::Opened(o) => Some(solver.rare_spots_at(branch::find_decision(solver, &o.node)?)?),
    };
    if opened.as_ref().is_none_or(|spots| !spots.is_empty()) {
        solver.leave_gpu(branch::BRANCH_ON_CPU.into())?;
    }
    let (control, started) = (crate::control::current(), Instant::now());
    let mut between = |solver: &McSolver, done: f64, next: usize| {
        if let Some(progress) = control.as_ref().and_then(|c| c.progress.as_ref()) {
            let player = solver.nodes[next].decision().map(|d| d.actor);
            progress(&json!({
                "phase": "rare_spots", "fraction": done, "path": solver.nodes[next].path_string(), "player": player,
                "elapsed_ms": started.elapsed().as_millis() as u64, "status": format!("Solving rare spots, {:.0} %", 100.0 * done), "done": false, "cancelled": false,
            }));
        }
        crate::control::chunk_done(solver);
    };
    let mut aim = Aim { seed: a.seed, threads: mc_threads(a).unwrap_or(1), control: control.clone().unwrap_or_default(), between: &mut between };
    let aimed = match opened {
        None => solver.finish_rare_spots(&mut aim)?,
        Some(spots) => solver.aim_at(spots, &mut aim),
    };
    let seats = seat_names(solver.setup.players(), solver.setup.skip_sb);
    let refused = aimed.refused.into_iter().filter_map(|(at, why)| {
        let node = &solver.nodes[at];
        node.decision().map(|d| Refused { path: node.path_string(), seat: seats[d.actor].clone(), why })
    });
    let done = Done { deals_each: AIMED_DEALS, learned: aimed.learned, finished: aimed.finished.len(), refused: refused.collect(), left: aimed.left.len() };
    Ok(Some((done, !aimed.left.is_empty())))
}

/// What the answer says: `rare_pass`, the last pass over the hand (whenever it ran), and of this call `rare_spots`, with its lines in the text.
pub(super) fn say(done: Option<Done>, pass: Option<RarePass>, value: &mut Value, text: &mut String) {
    if let Some(pass) = pass {
        value["rare_pass"] = json!(pass);
        if done.is_none() {
            let RarePass { seed, deals_each, finished, refused, left, .. } = pass;
            text.push_str(&format!("\nits rare spots were solved with {deals_each} deals each (seed {seed}): {finished} solved, {refused} refused, {left} left\n"));
        }
    }
    let Some(done) = done else { return };
    let Done { deals_each, learned, finished, refused, left } = &done;
    text.push_str(&format!("\nrare spots: {finished} solved, {} refused, {left} left ({learned} decisions learnt together, {deals_each} deals each)\n", refused.len()));
    for Refused { path, seat, why } in refused.iter().take(REFUSED_SHOWN) {
        text.push_str(&format!("  {path} {seat}: {why}\n"));
    }
    if refused.len() > REFUSED_SHOWN {
        text.push_str(&format!("  and {} more\n", refused.len() - REFUSED_SHOWN));
    }
    value["rare_spots"] = json!(done);
}
