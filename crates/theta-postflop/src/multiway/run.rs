//! A run of the mode for 3 and more players, by the one solve loop (`crate::run`): iterate (or sample, MCCFR) until the iteration
//! count or the target, measure every player's best-response gain every `every` iterations, lift timed locks. theta-api's
//! `postflop_solve_multiway` formats what this returns. With the spike guard on (`Plan::guard`; the low-memory
//! last iterate) an iteration limit that arrives while the largest gain spikes is extended (`crate::convergence`).

use theta_runtime::error::Error;
use super::solver::Game;
use crate::method::CfrVariant;
use crate::convergence::{Checks, GuardConfig, GuardReport};
use crate::run::{self, Ended, Grid, Limits, Now, Solve, Why};
use crate::settle::{Settle, SettleConfig};
use theta_runtime::control::{self, Control};
use theta_runtime::gains::{Gains, Rule};

/// What to run.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Stop at this iteration count (counted from the game's, which a loaded save sets).
    pub iterations: u32,
    /// Measure the gains every this many iterations (and at the last).
    pub every: u32,
    /// Stop when the largest gain is at most this % of `pot` (only when `stop_at_target`).
    pub target_pct: f64,
    pub stop_at_target: bool,
    /// The starting pot (chips), the unit of the target.
    pub pot: f64,
    /// MCCFR: sampled deals per player per "iteration".
    pub mccfr_samples: usize,
    /// `(iteration, line)`: lift the lock at `line` when the game reaches the iteration. The target waits for it: until then
    /// the solve answers the locked game, which reaches the target on its own.
    pub unlock_at: Vec<(u32, String)>,
    /// The spike guard (on for the low-memory last iterate; `GuardConfig::for_last_iterate`).
    pub guard: GuardConfig,
}

impl Plan {
    /// The locks to lift before iteration `it` + 1. One at or past `iterations` never comes, not even while the spike
    /// guard extends the run: a game unlocked for its last few iterations is no answer.
    pub fn unlocks(&self, it: u32) -> impl Iterator<Item = &str> {
        self.unlock_at.iter().filter(move |&&(u, _)| u == it && u < self.iterations).map(|(_, line)| line.as_str())
    }

    /// The iteration of the first timed unlock at or after `from`, if one is still to come.
    pub fn next_unlock(&self, from: u64) -> Option<u64> {
        self.unlock_at.iter().filter(|&&(u, _)| u as u64 >= from && u < self.iterations).map(|&(u, _)| u as u64).min()
    }

    /// Takes `s` through the loop, after the checks its game has had: how it ended, and the checks the game has now. They are at the multiples of `every`,
    /// also where the run goes on with a solve.
    pub fn follow<S: Solve>(&self, s: &mut S, earlier: &Checks) -> Result<(Ended, Checks), S::Fault> {
        let target = self.stop_at_target.then_some(self.target_pct);
        let limits = Limits { guard: self.guard, earlier: &earlier.made, ..Limits::new(self.iterations as u64, target, Grid::Multiples(self.every.max(1) as u64)) };
        let mut ended = run::solve(s, &limits, &mut Settle::new(SettleConfig::OFF))?;
        // (More players count from the start, whatever changed since.)
        let checks = Checks { accuracy_of: Rule::Worst, counted_from: Some(0), made: std::mem::take(&mut ended.made) };
        Ok((ended, checks))
    }
}

/// Where the run is, after every stretch of iterations.
#[derive(Clone, Debug)]
pub struct Step {
    pub iteration: u32,
    /// The iteration limit now (the spike guard can extend it).
    pub cap: u32,
    /// The measurement just made; None where the stretch ended without one.
    pub check: Option<Check>,
}

/// One measurement of the loop.
#[derive(Clone, Debug)]
pub struct Check {
    pub iteration: u32,
    /// Largest best-response gain of a player (payoff units).
    pub max_gain: f64,
    /// `100 * max_gain / pot`.
    pub max_gain_pct_pot: f64,
}

/// The loop's result: every player's EV and best-response gain at the end, and the measurements.
pub struct Outcome {
    /// Somebody stopped it before its target and its limit.
    pub cancelled: bool,
    pub ev: Vec<f64>,
    pub gain: Vec<f64>,
    /// The checks (since the last lift) and what the spike guard did.
    pub guard: GuardReport,
    /// Each player's root values under the average strategies at the end (`Gains::root`; empty where a GPU solved): `Game::hand_evs_from` gives the hand EVs
    /// without another walk.
    pub root_values: Vec<Vec<f32>>,
}

/// MCCFR's generator on a game `done` iterations in that has drawn nothing ([`Game::drawn`]): a fixed seed for a new solve (the same run repeats), mixed
/// with the count for one another algorithm began. A run that continues MCCFR goes on where the generator stands, on an opened file too. (Until 2026-12-22
/// every run started from the fixed seed, a continued solve dealt the first run's hands again; until 2026-12-29 one started from the count.)
fn mccfr_seed(done: u32) -> u64 {
    const SEED: u64 = 0x2545F4914F6CDD1D;
    if done == 0 {
        return SEED;
    }
    // splitmix64 of the count; xorshift needs a state other than 0.
    let mut z = SEED ^ u64::from(done).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)).max(1)
}

/// The game as the solve loop takes it.
struct Cpu<'a> {
    g: &'a mut Game,
    plan: &'a Plan,
    rng: u64,
    /// The last measurement.
    last: Option<Gains>,
    control: Option<Control>,
    on_step: &'a mut dyn FnMut(&Step),
}

impl Solve for Cpu<'_> {
    type Fault = Error;
    fn iterations(&self) -> u64 {
        self.g.iterations as u64
    }
    fn iterate(&mut self, n: u64, _: bool) -> Result<(), Error> {
        for _ in 0..n {
            if self.g.algorithm == CfrVariant::Mccfr {
                // One "iteration" = `mccfr_samples` sampled deals per player.
                let done = self.g.iterations;
                let drawn = self.g.mccfr(self.plan.mccfr_samples, &mut self.rng);
                self.g.drawn = self.rng;
                drawn?;
                self.g.iterations = done + 1;
            } else if let Some(control) = self.control.as_ref().filter(|_| self.g.iterations == 0) {
                // On a wide flop one iteration is minutes: the first is given up where it is, a later one ends before the cancel is seen.
                self.g.iterate_or_give_up(&control.cancel)?;
            } else {
                self.g.iterate();
            }
        }
        Ok(())
    }
    fn measure(&mut self) -> Result<f64, Error> {
        // Stopped before anything was solved: to measure a wide flop takes as long as an iteration, and for nothing.
        if self.g.iterations == 0 && self.cancelled() {
            return Err(theta_runtime::interrupt::STOPPED.into());
        }
        // A NaN in any hand's root value reaches its player's gain (the average values sum over every action), so
        // this one test covers the root values too.
        let now = self.last.insert(self.g.gains());
        Ok(100.0 * now.held()? / self.plan.pot)
    }
    fn next_change(&self, from: u64) -> Option<u64> {
        self.plan.next_unlock(from)
    }
    fn change(&mut self) -> Result<(), Error> {
        self.plan.unlocks(self.g.iterations).try_for_each(|line| self.g.unlock(line))
    }
    fn progress(&mut self, now: &Now) {
        let check = now.checked.zip(self.last.as_ref()).map(|(pct, last)| Check { iteration: now.iterations as u32, max_gain: last.number(), max_gain_pct_pot: pct });
        (self.on_step)(&Step { iteration: now.iterations as u32, cap: now.cap as u32, check });
    }
    fn watched(&self) -> bool {
        self.control.is_some()
    }
    fn cancelled(&self) -> bool {
        self.control.as_ref().is_some_and(Control::is_cancelled)
    }
}

/// Run `plan` on `g`, until the thread's control stops it at the latest. `on_step` sees how far it is and every measurement as it is made (the caller
/// adds wall and CPU time).
pub fn run(g: &mut Game, plan: &Plan, on_step: &mut dyn FnMut(&Step)) -> Result<Outcome, Error> {
    let rng = if g.drawn != 0 { g.drawn } else { mccfr_seed(g.iterations) };
    let earlier = std::mem::take(&mut g.checks);
    let mut s = Cpu { rng, g, plan, last: None, control: control::current(), on_step };
    let (ended, checks) = plan.follow(&mut s, &earlier)?;
    let last = s.last.expect("the loop measures what it returns");
    g.checks = checks;
    Ok(Outcome { cancelled: ended.why == Why::Cancelled, ev: last.ev, gain: last.gain, guard: ended.guard, root_values: last.root })
}
