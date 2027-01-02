//! `rare_spots` of `nash` and `load`: deals aimed at the decisions marked "not solved yet", one that was opened or all of them (the
//! pass), after everything else a call does (`theta_study::rarespots`, `theta_preflop::mc::aimed`), and what the answer says of it.

use super::*;
use std::time::{Duration, Instant};
use theta_preflop::mc::aimed::{Aim, Aimed, Progress};
use theta_preflop::mc::McSolver;
use theta_preflop::mc::aimed::{AimedPass, AIMED_DEALS, SOLVED_VISITS};
use theta_runtime::control::Control;
use theta_runtime::error::Error;

#[derive(Deserialize, Clone)]
#[serde(
    untagged,
    expecting = "rare_spots takes \"all\", \"time\" or {\"node\": a decision}"
)]
pub enum RareSpotsArg {
    Every(Every),
    Opened(Opened),
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Every {
    All,
    /// How long `All` would take; nothing is changed.
    Time,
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
            \"all\": every one of the hand (default: none), which can take many times as long as the solve; \"time\": about how long that would be (the answer's rare_spots: spots to solve, \
            decisions that learn for it, seconds): no strategy is changed, but a hand on a GPU goes on on the CPU, and a live session counts it as a run. Each decision marked not_solved_yet (reached under 0.1 % of the time, with under \
            {SOLVED_VISITS} visits) gets {AIMED_DEALS} deals of its own. The rare decisions of a line learn together, each against what the others \
            play by then, and those that were solved before learn on with them (under chip EV some of these come out a little worse, about 0.04 big blinds a hand: mostly a player's answer to a re-raise). Every decision that is not rare \
            stays as it is, to the last bit; the players' EVs too, which the answer then calls stale. `node` gets them too when it is no rare one \
            but has hands without a strategy (unsolved). One whose ranges never fit \
            together (three players on AA) is refused and said. The answer's rare_spots has what was done; after \"all\" the hand and its file \
            keep it too (rare_pass)."),
        "anyOf": [
            {"enum": ["all", "time"]},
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
    /// As they were: it was stopped.
    left: usize,
}

/// The answer's `rare_spots` to `"time"`.
#[derive(serde::Serialize)]
pub(crate) struct Needs {
    spots: usize,
    learn: usize,
    seconds: f64,
}

/// What a call did with rare spots.
pub(crate) enum Answer {
    Done(Done),
    Needs(Needs),
}

/// Why the players' EVs are not those of the strategies afterwards (`McSolver::stale`).
const SOLVED_SINCE: &str = "rare spots were solved after the last deals of the whole hand: the players' EVs are from before them; deal over the whole tree";

#[derive(serde::Serialize)]
struct Refused {
    path: String,
    seat: String,
    why: String,
}

/// Refused before the first deal of the call: what `rare_spots` cannot do. After that it cannot fail: a live session keeps no copy of the hand for it.
pub(super) fn check(a: &McOptions, solver: &McSolver) -> Result<(), Error> {
    let Some(arg) = &a.rare_spots else {
        return Ok(());
    };
    // (A part before it may make the decision: a branch, a step. Those keep the copy.)
    match arg {
        RareSpotsArg::Opened(o) if !a.has_later_parts() => {
            theta_study::rarespots::at(solver, selection::decision(solver, &o.node)?).map(drop)
        }
        _ => theta_study::rarespots::at(solver, 0).map(drop),
    }
}

/// The run; its part of the answer, and whether it was stopped. None: the call asks for none.
pub(super) fn run(a: &McOptions, solver: &mut McSolver) -> Result<Option<(Answer, bool)>, Error> {
    let Some(arg) = &a.rare_spots else {
        return Ok(None);
    };
    let spots = match arg {
        RareSpotsArg::Every(_) => theta_study::rarespots::all(solver)?,
        RareSpotsArg::Opened(o) => {
            theta_study::rarespots::at(solver, selection::decision(solver, &o.node)?)?
        }
    };
    if spots.to_solve() > 0 {
        solver.leave_gpu(branch::BRANCH_ON_CPU.into())?;
    }
    let (seed, threads) = (a.seed, mc_threads(a).unwrap_or(1));
    let control = crate::control::current().unwrap_or_default();
    let time = match arg {
        RareSpotsArg::Opened(_) => None,
        RareSpotsArg::Every(_) => {
            Some(solver.time_to_learn(&spots, seed, threads, &control.clone().stopped()))
        }
    };
    if let (RareSpotsArg::Every(Every::Time), Some(time)) = (arg, time) {
        let needs = Needs {
            spots: spots.to_solve(),
            learn: spots.learners(),
            seconds: time.as_secs_f64(),
        };
        return Ok(Some((Answer::Needs(needs), false)));
    }
    let mut teller = Teller {
        control: control.clone(),
        started: Instant::now(),
        last: None,
        time,
    };
    let mut between = |solver: &McSolver, progress: Progress| {
        teller.tell(solver, progress);
        crate::control::chunk_done(solver);
    };
    let mut aim = Aim {
        seed,
        threads,
        control,
        between: &mut between,
        evs_are_from_before: SOLVED_SINCE,
    };
    let aimed = solver.aim_at(spots, &mut aim);
    let stopped = !aimed.left.is_empty();
    Ok(Some((Answer::Done(Done::of(aimed, solver)), stopped)))
}

impl Done {
    fn of(aimed: Aimed, solver: &McSolver) -> Self {
        let seats = theta_preflop::named::shown_names(solver.setup.players(), solver.setup.skip_sb);
        let refused = aimed.refused.into_iter().filter_map(|(at, why)| {
            let node = &solver.nodes[at];
            node.decision().map(|d| Refused {
                path: node.path_string(),
                seat: seats[d.actor].clone(),
                why,
            })
        });
        Done {
            deals_each: AIMED_DEALS,
            learned: aimed.learned,
            finished: aimed.finished.len(),
            refused: refused.collect(),
            left: aimed.left.len(),
        }
    }
}

/// Says how far the deals are.
struct Teller {
    control: Control,
    started: Instant,
    last: Option<Instant>,
    /// How long all was thought to take. None for a spot that was opened: nobody is told.
    time: Option<Duration>,
}

impl Teller {
    fn tell(&mut self, solver: &McSolver, progress: Progress) {
        let (Some(tell), Some(next)) = (&self.control.progress, progress.next) else {
            return;
        };
        if self.last.is_some_and(|last| last.elapsed() < BETWEEN_WORDS) {
            return;
        }
        self.last = Some(Instant::now());
        let passed = self.started.elapsed();
        let status = match self.time {
            None => "Solving this spot".into(),
            Some(time) => status(progress.learners, progress.done, time, passed),
        };
        let node = &solver.nodes[next];
        tell(&json!({
            "phase": "rare_spots", "learn": progress.learners, "fraction": progress.done, "path": node.path_string(),
            "player": node.decision().map(|d| d.actor), "elapsed_ms": passed.as_millis() as u64, "status": status,
            "done": false, "cancelled": false,
        }));
    }
}

/// Progress is told no more often than this: a turn can take a hundredth of a second.
const BETWEEN_WORDS: Duration = Duration::from_millis(200);

/// The share of the turns from which on the time they took says better than the measurement before them how long the rest takes.
const WELL_BEGUN: f64 = 0.1;

/// "Solving rare spots (1,146 decisions), 12 %, about 2 min left".
fn status(learners: usize, done: f64, needs: Duration, passed: Duration) -> String {
    let left = if done < WELL_BEGUN {
        needs.mul_f64(1.0 - done)
    } else {
        passed.mul_f64((1.0 - done) / done)
    };
    format!(
        "Solving rare spots ({learners} decisions), {:.0} %, about {} left",
        100.0 * done,
        theta_study::report_queue::duration(left.as_secs_f64())
    )
}

/// What the answer says: `rare_pass`, the last pass over the hand (whenever it ran), and of this call `rare_spots`, with its lines in the text.
pub(super) fn say(
    answer: Option<Answer>,
    pass: Option<AimedPass>,
    value: &mut Value,
    text: &mut String,
) {
    if let Some(pass) = pass {
        value["rare_pass"] = json!(pass);
        if answer.is_none() {
            let AimedPass {
                seed,
                deals_each,
                finished,
                refused,
                left,
                ..
            } = pass;
            text.push_str(&format!("\nits rare spots were solved with {deals_each} deals each (seed {seed}): {finished} solved, {refused} refused, {left} left\n"));
        }
    }
    let done = match answer {
        None => return,
        Some(Answer::Done(done)) => done,
        Some(Answer::Needs(needs)) => {
            text.push_str(&format!("\nrare spots: {} to solve, {} decisions learn for it, about {} (nothing was changed)\n", needs.spots, needs.learn, theta_study::report_queue::duration(needs.seconds)));
            value["rare_spots"] = json!(needs);
            return;
        }
    };
    let Done {
        deals_each,
        learned,
        finished,
        refused,
        left,
    } = &done;
    text.push_str(&format!("\nrare spots: {finished} solved, {} refused, {left} left ({learned} decisions learnt together, {deals_each} deals each)\n", refused.len()));
    for Refused { path, seat, why } in refused.iter().take(REFUSED_SHOWN) {
        text.push_str(&format!("  {path} {seat}: {why}\n"));
    }
    if refused.len() > REFUSED_SHOWN {
        text.push_str(&format!("  and {} more\n", refused.len() - REFUSED_SHOWN));
    }
    value["rare_spots"] = json!(done);
}
