//! The solve loop of the 3-player mode: iterate (or sample, MCCFR) until the iteration count or the target,
//! measure every player's best-response gain every `every` iterations, lift timed locks. theta-api's
//! `postflop_solve_multiway` formats what this returns. With the spike guard on (`Plan::guard`; the low-memory
//! last iterate) an iteration limit that arrives while the largest gain spikes is extended (`crate::convergence`).

use super::solver::{Algorithm, Game};
use crate::convergence::{Guard, GuardConfig, GuardReport, Limit};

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
    /// `(iteration, line)`: lift the lock at `line` when the game reaches the iteration (the target waits for it:
    /// `unlock_pending`).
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

    /// The iteration of the next timed unlock after `it`, if one is still to come.
    pub fn next_unlock(&self, it: u32) -> Option<u32> {
        self.unlock_at.iter().map(|&(u, _)| u).filter(|&u| u > it && u < self.iterations).min()
    }

    /// Whether a timed unlock is still to come at iteration `it`. The loops do not stop on the target before it: until
    /// then the solve answers the locked game, which reaches the target on its own.
    pub fn unlock_pending(&self, it: u32) -> bool {
        self.unlock_at.iter().any(|&(u, _)| u >= it && u < self.iterations)
    }

    /// The spike guard of a run, new at the start and at every lift: the checks before a lift measured another game, and
    /// the gain's jump after it is no spike.
    pub fn new_guard(&self) -> Guard {
        Guard::new(self.guard, if self.stop_at_target { self.target_pct } else { 0.0 })
    }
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
    pub ev: Vec<f64>,
    pub gain: Vec<f64>,
    /// The checks and what the spike guard did.
    pub guard: GuardReport,
    /// Each player's root values under the average strategies at the end (`Game::exploitability_values`, from the
    /// last check, made at the final iteration; empty if it was not): `Game::hand_evs_from` gives the hand EVs
    /// without another walk.
    pub root_values: Vec<Vec<f32>>,
}

/// MCCFR's generator at the start of a run on a game `done` iterations in: a fixed seed for a new solve (the same run
/// repeats), mixed with the count for a run that continues one (a later call, a loaded save), so it draws new numbers.
/// Until 2026-12-22 every run started from the fixed seed: a continued solve dealt the first run's hands again.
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

/// Run `plan` on `g`. `on_check` sees every measurement as it is made (the caller adds wall and CPU time).
pub fn run(g: &mut Game, plan: &Plan, on_check: &mut dyn FnMut(&Check)) -> Result<Outcome, String> {
    let every = plan.every.max(1);
    let (mut ev, mut gain, mut root_values) = (vec![], vec![], vec![]);
    let mut checked_at = None;
    let mut rng = mccfr_seed(g.iterations);
    let mut guard = plan.new_guard();
    let mut cap = plan.iterations;
    // While the guard extends the run: the iteration of the next check (checks twice as close).
    let mut next_check: Option<u32> = None;
    let t0 = std::time::Instant::now();
    while g.iterations < cap {
        for line in plan.unlocks(g.iterations) {
            g.unlock(line)?;
            guard = plan.new_guard();
        }
        if g.algorithm == Algorithm::Mccfr {
            // One "iteration" = `mccfr_samples` sampled deals per player.
            let done = g.iterations;
            g.mccfr(plan.mccfr_samples, &mut rng)?;
            g.iterations = done + 1;
        } else {
            g.iterate();
        }
        let check = match next_check {
            Some(n) => g.iterations >= n || g.iterations == cap,
            None => g.iterations % every == 0 || g.iterations == plan.iterations,
        };
        if check {
            (ev, gain, root_values) = g.exploitability_values();
            checked_at = Some(g.iterations);
            // A NaN in any hand's root value reaches its player's gain (the average values sum over every action), so
            // this one test covers the root values too.
            let worst = theta_runtime::gains::worst_gain(&gain)?;
            let pct = 100.0 * worst / plan.pot;
            on_check(&Check { iteration: g.iterations, max_gain: worst, max_gain_pct_pot: pct });
            guard.record(g.iterations as u64, pct);
            let pending = plan.unlock_pending(g.iterations);
            if plan.stop_at_target && pct <= plan.target_pct && !pending {
                break;
            }
            if guard.settled() && !pending {
                break;
            }
            if g.iterations >= cap && guard.extend(Limit::Iterations, g.iterations as u64, t0.elapsed().as_secs_f64(), plan.iterations as u64, None) {
                cap = u32::try_from(guard.iteration_cap(cap as u64)).unwrap_or(u32::MAX);
            }
            if guard.extending() {
                next_check = Some(g.iterations.saturating_add(guard.spacing(every as u64) as u32));
            }
        }
    }
    if ev.is_empty() {
        (ev, gain, root_values) = g.exploitability_values();
        checked_at = Some(g.iterations);
        theta_runtime::gains::worst_gain(&gain)?;
    }
    if checked_at != Some(g.iterations) {
        // Not checked at the final iteration (the loop always checks there; kept safe): no values to reuse.
        root_values.clear();
    }
    Ok(Outcome { ev, gain, guard: guard.finish(g.iterations as u64, t0.elapsed().as_secs_f64(), false), root_values })
}
