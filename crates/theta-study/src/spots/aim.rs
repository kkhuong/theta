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

/// The target of a spot's last solve.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub(super) struct Aim {
    /// % of the pot. 0: it was to run its iterations out.
    #[serde(rename = "accuracy_pct")]
    pub accuracy: f64,
    #[serde(rename = "max_iterations")]
    pub max: u64,
    #[serde(rename = "time_limit_s", deserialize_with = "resolved::named")]
    pub time_limit: Option<f64>,
    /// % of the pot, by its rule's number, where that solve ended. None: no iteration was done, or that number says nothing (`Spot::aimed`).
    #[serde(rename = "reached_pct", deserialize_with = "resolved::named")]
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
    /// Of a file: numbers a solve can go to.
    pub fn check(&self) -> Result<(), String> {
        let numbers = [("accuracy_pct", Some(self.accuracy)), ("time_limit_s", self.time_limit), ("reached_pct", self.reached)];
        match numbers.iter().find(|(_, x)| x.is_some_and(|x| !(x.is_finite() && x >= 0.0))) {
            Some((k, Some(x))) => Err(format!("{k}: {x} is below 0")),
            _ => Ok(()),
        }
    }

    /// Of a spot nobody has solved to anything (one made by upi commands).
    pub fn none(board: &str) -> Aim {
        Aim { accuracy: 0.0, max: crate::mode::default_max_iterations(crate::mode::board_cards(board)), time_limit: None, reached: None }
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
        self.kept.target.aim.goal(accuracy, max, &self.board)
    }

    /// What a solve again goes to where its call names nothing, as an answer says it.
    pub(super) fn target_said(&self) -> Value {
        let goal = self.goal(None, None);
        json!({"accuracy_pct": goal.accuracy, "accuracy_of": self.stops_by(), "max_iterations": goal.max, "from": goal.from})
    }

    /// The spot's target from now on, after a solve to it: with where that ended.
    pub(super) fn aimed(&mut self, accuracy: f64, max: u64, time_limit: Option<f64>, solved: bool) {
        // (Around a lock of Pio's commands the gains count what the locked hands could win: no measure of how exact the solve is.)
        let measured = solved && !(self.fast && self.engine.may_edit_locks().is_err());
        let reached = (self.results.held(self.stops_by()) / self.scale * 100.0).max(0.0);
        self.kept.target.aim = Aim { accuracy: accuracy.max(0.0), max, time_limit, reached: Some(reached).filter(|x| measured && x.is_finite()) };
    }

    /// `solve` to the goal of `call`, by the rule it names (None: as before), which gives its `run`. The spot, and so its file, says that target and rule
    /// from then on only where that run solved: a nodelock without a solve leaves the strategies as another target left them. (The run's own count: the
    /// spot's starts again with a model or a trusted read, so it can be the same after a solve and another one without.)
    pub(super) fn solve_again(&mut self, call: Again, solve: impl FnOnce(&mut Spot, Goal) -> Result<Run, String>) -> Result<Run, String> {
        let (before, goal) = (self.kept.target.rule, self.goal(call.accuracy, call.max));
        self.stop_by(call.accuracy_of);
        let mut run = solve(self, goal);
        let iterated = run.as_ref().is_ok_and(|r| r.iterations > 0);
        // (An exact answer, where nothing was left to solve, is no target anybody asked for: only a number the call names is.)
        let exact = run.as_ref().is_ok_and(|r| r.exact_best_response == Some(true));
        if iterated || exact && call.accuracy > Some(0.0) {
            self.aimed(goal.accuracy, goal.max, None, true);
        } else {
            self.kept.target.rule = before;
        }
        if let Some(run) = run.as_mut().ok().filter(|_| goal.max > 0) {
            run.target_from = Some(goal.from.into());
            if exact && !iterated {
                run.target_stays_pct = Some(self.goal(None, None).accuracy);
            }
        }
        run
    }
}

/// A file's spot solved from the start to `goal`, and its run. No clock stops it, not Fast mode's either: a slower machine would stop earlier.
pub(super) fn to_the_end(a: &SolveArgs, goal: Goal) -> Result<(Spot, Run), String> {
    let (spot, info) = build_and_solve(&SolveArgs { time_limit: Some(0.0), ..a.clone() }, None)?;
    Ok((spot, Run { target_from: Some(goal.from.into()), ..info.solved()?.run }))
}
