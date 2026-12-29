//! What an open spot is solved to: the target of its last solve, and the target of a solve again whose call names none.
//!
//! An operation that solves the spot itself again (a nodelock and its undo, a player model, a trusted read, postflop_resolve, "solve again" from a
//! file) goes to what the spot was last asked for, by the same rule and with at least its iteration cap; until 2026-12-29 it went to 0.5 %, however
//! exact the spot was. A number the call names wins, and is the spot's from then on. The operations that solve a copy: a ladder's steps go by the
//! spot's own target too (their EVs are compared with the spot's, and the difference is what is read), and so does WHY's copy; neither changes the
//! spot's. A new solve goes by its own defaults, and Pio's commands by their own numbers.

use super::*;

#[cfg(test)]
#[path = "aim_tests.rs"]
mod aim_tests;

/// The target of a spot's last solve (a file's `settings.target`, with the rule, `Spot::rule`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Aim {
    /// % of the pot. 0: it was to run its iterations out.
    pub accuracy: f64,
    pub max: u64,
    pub time_limit: Option<f64>,
    /// % of the pot, by its rule's number, where that solve ended. None: no iteration was done, or that number says nothing (`Spot::aimed`).
    pub reached: Option<f64>,
}

/// What a call that solves again names.
#[derive(Clone, Copy, Default)]
pub(super) struct Again {
    pub accuracy: Option<f64>,
    pub accuracy_of: Option<Rule>,
    pub max: Option<u64>,
}

/// What a solve again goes to, and where that number is from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Goal {
    pub accuracy: f64,
    pub max: u64,
    pub from: &'static str,
}

pub(super) const OF_THE_CALL: &str = "the call's";
pub(super) const OF_THE_SPOT: &str = "the solve's own";
pub(super) const REACHED: &str = "what the solve had reached";
pub(super) const LEAST: &str = "the least a solve again goes to, as the solve had reached less";
pub(super) const OF_A_NEW_SOLVE: &str = "a new solve's";

/// % of the pot. A solve that ran its iterations out may have ended at 0 or a rounding beside it, which no solve again can be held to.
const FLOOR_PCT: f64 = 0.001;

impl Aim {
    /// Of a spot nobody has solved to anything (one made by upi commands).
    pub fn none(board: &str) -> Aim {
        Aim { accuracy: 0.0, max: crate::mode::default_max_iterations(crate::mode::board_cards(board)), time_limit: None, reached: None }
    }

    /// A file's. What it does not say is not filled in.
    pub fn of_file(target: &Value, path: &str) -> Result<(Aim, Rule), String> {
        let missing = |k: &str| said::file_unreadable(path).text(format!("{path}: the file does not say what its solve went to (settings.target.{k})"));
        let rule = Rule::named(target).map_err(|e| said::file_unreadable(path).text(format!("{path}: {e}")))?.ok_or_else(|| missing(Rule::KEY))?;
        let aim = Aim {
            accuracy: target["accuracy_pct"].as_f64().ok_or_else(|| missing("accuracy_pct"))?,
            max: target["max_iterations"].as_u64().ok_or_else(|| missing("max_iterations"))?,
            time_limit: target["time_limit_s"].as_f64(),
            reached: target["reached_pct"].as_f64(),
        };
        Ok((aim, rule))
    }

    pub fn in_words(&self, rule: Rule) -> Value {
        json!({"accuracy_pct": self.accuracy, "max_iterations": self.max, "accuracy_of": rule, "time_limit_s": self.time_limit, "reached_pct": self.reached})
    }

    /// `board`: the spot's, for the street's defaults.
    pub fn goal(&self, accuracy: Option<f64>, max: Option<u64>, board: &str) -> Goal {
        let cards = crate::mode::board_cards(board);
        let (accuracy, from) = match (accuracy, self.reached) {
            (Some(x), _) => (x, OF_THE_CALL),
            (None, _) if self.accuracy > 0.0 => (self.accuracy, OF_THE_SPOT),
            (None, Some(x)) if x < FLOOR_PCT => (FLOOR_PCT, LEAST),
            (None, Some(x)) => (x, REACHED),
            (None, None) => (crate::mode::default_accuracy_pct(cards), OF_A_NEW_SOLVE),
        };
        Goal { accuracy, max: max.unwrap_or(self.max.max(crate::mode::default_max_iterations(cards))), from }
    }
}

impl Spot {
    pub(super) fn goal(&self, accuracy: Option<f64>, max: Option<u64>) -> Goal {
        self.aim.goal(accuracy, max, &self.board)
    }

    /// The spot's target from now on, after a solve to it: with where that ended.
    pub(super) fn aimed(&mut self, accuracy: f64, max: u64, time_limit: Option<f64>, solved: bool) {
        // (Around a lock of Pio's commands the gains count what the locked hands could win: no measure of how exact the solve is.)
        let measured = solved && !(self.fast && self.engine.may_edit_locks().is_err());
        let reached = (self.results.held(self.stops_by()) / self.scale * 100.0).max(0.0);
        self.aim = Aim { accuracy: accuracy.max(0.0), max, time_limit, reached: Some(reached).filter(|x| measured && x.is_finite()) };
    }

    /// `solve` to the goal of `call`, by the rule it names (None: as before), which gives its `run`. The spot, and so its file, says that target and rule
    /// from then on only where that run solved: a nodelock without a solve leaves the strategies as another target left them. (The run's own count: the
    /// spot's starts again with a model or a trusted read, so it can be the same after a solve and another one without.)
    pub(super) fn solve_again(&mut self, call: Again, solve: impl FnOnce(&mut Spot, Goal) -> Result<Value, String>) -> Result<Value, String> {
        let (before, goal) = (self.rule, self.goal(call.accuracy, call.max));
        self.stop_by(call.accuracy_of);
        let mut run = solve(self, goal);
        let iterated = run.as_ref().is_ok_and(|r| r["iterations"].as_u64() > Some(0));
        // (An exact answer, where nothing was left to solve, is no target anybody asked for: only a number the call names is.)
        let exact = run.as_ref().is_ok_and(|r| r["exact_best_response"] == true);
        if iterated || exact && call.accuracy > Some(0.0) {
            self.aimed(goal.accuracy, goal.max, None, true);
        } else {
            self.rule = before;
        }
        if let Some(run) = run.as_mut().ok().filter(|r| r.is_object() && goal.max > 0) {
            run["target_from"] = json!(goal.from);
            if exact && !iterated {
                run["target_stays_pct"] = json!(self.goal(None, None).accuracy);
            }
        }
        run
    }
}

/// A file's spot solved from the start to `goal`, and its run. No clock stops it, not Fast mode's either: a slower machine would stop earlier.
pub(super) fn to_the_end(a: &SolveArgs, goal: Goal) -> Result<(Spot, Value), String> {
    let (spot, mut info) = build_and_solve(&SolveArgs { time_limit: Some(0.0), ..a.clone() }, None)?;
    let mut run = info["run"].take();
    run["target_from"] = json!(goal.from);
    Ok((spot, run))
}
