//! `rare_spots` of `nash` and `load`: deals aimed at the decisions marked "not solved yet", after everything else a call does
//! (`theta_preflop::mc::rarespots`), and what the answer says of it.

use super::*;
use std::time::Instant;
use theta_preflop::mc::rarespots::Aim;
use theta_preflop::mc::McSolver;
use theta_preflop::rare::{AIMED_DEALS, SOLVED_VISITS};

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct RareSpotsArg {
    /// This decision, after the unsolved ones on the way to it. (Not `to`: the server takes that for a file's name.)
    node: Selector,
}

pub(crate) fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["node"],
        "description": format!("Monte Carlo, last: solve a rare spot. Of the decisions on the way to `node` and `node` itself, each one marked \
            not_solved_yet (reached under 0.1 % of the time, with under {SOLVED_VISITS} visits) gets {AIMED_DEALS} deals of its own, from the \
            ranges that lead to it, from the top down. Every other decision stays as it is, to the last bit; the players' EVs too, which the \
            answer then calls stale. One whose ranges never fit together (three players on AA) is refused and said. The answer's rare_spots has \
            what was done. Not in HRC mode."),
        "properties": {"node": {"type": ["integer", "string"], "description": "The decision: its position among the decisions or its path."}},
    })
}

/// What became of the decisions: the answer's `rare_spots`.
#[derive(serde::Serialize)]
pub(crate) struct Done {
    deals_each: u64,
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

/// Refused before the first deal of the call: what `rare_spots` cannot do.
pub(super) fn check(arg: Option<&RareSpotsArg>, compat: theta_preflop::betting::Compat) -> Result<(), String> {
    match arg.is_some() && compat.is_hrc() {
        true => Err("rare_spots: not in HRC mode, whose answers are HRC's".into()),
        false => Ok(()),
    }
}

/// The run; its part of the answer, and whether it was stopped. None: the call asks for none.
pub(super) fn run(a: &McOptions, solver: &mut McSolver) -> Result<Option<(Done, bool)>, String> {
    let Some(arg) = &a.rare_spots else { return Ok(None) };
    let to = branch::find_decision(solver, &arg.node)?;
    let spots = solver.unsolved_spots(to)?;
    if !spots.is_empty() {
        solver.leave_gpu(branch::BRANCH_ON_CPU.into())?;
    }
    let (control, started) = (crate::control::current(), Instant::now());
    let mut between = |solver: &McSolver, done: usize, of: usize, next: usize| {
        if let Some(progress) = control.as_ref().and_then(|c| c.progress.as_ref()) {
            let player = solver.nodes[next].decision().map(|d| d.actor);
            progress(&json!({
                "phase": "rare_spots", "spots": done, "of": of, "fraction": done as f64 / of as f64, "path": solver.nodes[next].path_string(), "player": player,
                "elapsed_ms": started.elapsed().as_millis() as u64, "status": format!("Rare spot {} of {of}", done + 1), "done": false, "cancelled": false,
            }));
        }
        crate::control::chunk_done(solver);
    };
    let stop = control.clone().map(|c| c.stopped());
    let mut aim = Aim { seed: a.seed, threads: mc_threads(a).unwrap_or(1), stop, between: &mut between };
    let aimed = solver.aim_at(&spots, &mut aim);
    let seats = seat_names(solver.setup.players(), solver.setup.skip_sb);
    let refused = aimed.refused.into_iter().filter_map(|(at, why)| {
        let node = &solver.nodes[at];
        node.decision().map(|d| Refused { path: node.path_string(), seat: seats[d.actor].clone(), why })
    });
    let done = Done { deals_each: AIMED_DEALS, finished: aimed.finished.len(), refused: refused.collect(), left: aimed.left.len() };
    Ok(Some((done, !aimed.left.is_empty())))
}

/// The answer's `rare_spots` and its lines in the text.
pub(super) fn say(done: Option<Done>, value: &mut Value, text: &mut String) {
    let Some(done) = done else { return };
    let Done { deals_each, finished, refused, left } = &done;
    text.push_str(&format!("\nrare spots: {finished} solved with {deals_each} deals each, {} refused, {left} left\n", refused.len()));
    for Refused { path, seat, why } in refused {
        text.push_str(&format!("  {path} {seat}: {why}\n"));
    }
    value["rare_spots"] = json!(done);
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_preflop::betting::Compat;

    #[test]
    fn hrc_mode_refuses_it() {
        let arg = RareSpotsArg { node: Selector::Index(1) };
        assert!(check(Some(&arg), Compat::Hrc).unwrap_err().contains("not in HRC mode"));
        assert_eq!((check(Some(&arg), Compat::Fixed), check(None, Compat::Hrc)), (Ok(()), Ok(())));
    }
}
