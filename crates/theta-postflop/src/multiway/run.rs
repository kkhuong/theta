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
    /// `(iteration, line)`: lift the lock at `line` when the game reaches the iteration.
    pub unlock_at: Vec<(u32, String)>,
    /// The spike guard (on for the low-memory last iterate; `GuardConfig::for_last_iterate`).
    pub guard: GuardConfig,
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

/// Run `plan` on `g`. `on_check` sees every measurement as it is made (the caller adds wall and CPU time).
pub fn run(g: &mut Game, plan: &Plan, on_check: &mut dyn FnMut(&Check)) -> Result<Outcome, String> {
    let every = plan.every.max(1);
    let (mut ev, mut gain, mut root_values) = (vec![], vec![], vec![]);
    let mut checked_at = None;
    let mut rng = 0x2545F4914F6CDD1Du64;
    let mut guard = Guard::new(plan.guard, if plan.stop_at_target { plan.target_pct } else { 0.0 });
    let mut cap = plan.iterations;
    // While the guard extends the run: the iteration of the next check (checks twice as close).
    let mut next_check: Option<u32> = None;
    let t0 = std::time::Instant::now();
    while g.iterations < cap {
        for (u, line) in &plan.unlock_at {
            if g.iterations == *u {
                g.unlock(line)?;
            }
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
            if plan.stop_at_target && pct <= plan.target_pct {
                break;
            }
            if guard.settled() {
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
