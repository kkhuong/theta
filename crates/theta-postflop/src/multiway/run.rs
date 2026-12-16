//! The solve loop of the 3-player mode: iterate (or sample, MCCFR) until the iteration count or the target,
//! measure every player's best-response gain every `every` iterations, lift timed locks. theta-api's
//! `postflop_solve_multiway` formats what this returns.

use super::solver::{Algorithm, Game};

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
}

/// Run `plan` on `g`. `on_check` sees every measurement as it is made (the caller adds wall and CPU time).
pub fn run(g: &mut Game, plan: &Plan, on_check: &mut dyn FnMut(&Check)) -> Result<Outcome, String> {
    let every = plan.every.max(1);
    let (mut ev, mut gain) = (vec![], vec![]);
    let mut rng = 0x2545F4914F6CDD1Du64;
    while g.iterations < plan.iterations {
        for (u, line) in &plan.unlock_at {
            if g.iterations == *u {
                g.unlock(line)?;
            }
        }
        if g.algorithm == Algorithm::Mccfr {
            // One "iteration" = `mccfr_samples` sampled deals per player.
            let done = g.iterations;
            g.mccfr(plan.mccfr_samples, &mut rng);
            g.iterations = done + 1;
        } else {
            g.iterate();
        }
        if g.iterations % every == 0 || g.iterations == plan.iterations {
            (ev, gain) = g.exploitability();
            let worst = gain.iter().cloned().fold(0.0, f64::max);
            let pct = 100.0 * worst / plan.pot;
            on_check(&Check { iteration: g.iterations, max_gain: worst, max_gain_pct_pot: pct });
            if plan.stop_at_target && pct <= plan.target_pct {
                break;
            }
        }
    }
    if ev.is_empty() {
        (ev, gain) = g.exploitability();
    }
    Ok(Outcome { ev, gain })
}
