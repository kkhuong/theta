//! A 2-way game solved by the one loop (`theta_postflop::run`), for this crate's tests (`src/lib.rs` takes this file too).

#![allow(dead_code)] // Each test program takes what it needs.

use theta_runtime::error::Error;
use theta_postflop::convergence::{Checks, GuardConfig, GuardReport};
use theta_postflop::kernel::KernelOptions;
use theta_postflop::run::{self, Grid, Limits, Solve};
use theta_postflop::settle::{Settle, SettleConfig};
use theta_postflop::solver::{Rule, Target};
use theta_postflop::Game;

struct TwoWay<'a>(&'a mut Game, Rule);

impl Solve for TwoWay<'_> {
    type Fault = Error;
    fn iterations(&self) -> u64 {
        self.0.iteration as u64
    }
    fn iterate(&mut self, n: u64, _: bool) -> Result<(), Error> {
        (0..n).for_each(|_| self.0.iterate());
        Ok(())
    }
    fn measure(&mut self) -> Result<f64, Error> {
        Ok(100.0 * self.0.gains(self.1, false).held()? / self.0.cfg.pot)
    }
}

pub struct Solved {
    /// This solve's.
    pub iterations: u32,
    /// The mean gain, % of the pot, whatever the rule.
    pub exploitability_pct: f64,
    pub guard: GuardReport,
}

/// `most` more iterations with `opts`, or until `target`, a check at every tenth; the spike guard as every solve has it.
pub fn solve(g: &mut Game, opts: KernelOptions, target: impl Into<Target>, most: u32) -> Result<Solved, Error> {
    g.set_kernel_options(opts);
    let guard = GuardConfig::for_last_iterate(g.is_last_iterate());
    solve_guarded(g, target, most, guard)
}

/// The same with the game's own options and the guard given.
pub fn solve_guarded(g: &mut Game, target: impl Into<Target>, most: u32, guard: GuardConfig) -> Result<Solved, Error> {
    // A restart of the averages moves the count back: before it starts.
    g.settle();
    let (start, target) = (g.iteration, target.into());
    let earlier = std::mem::take(&mut g.checks);
    let limits = Limits { guard, earlier: &earlier.by(target.rule).made, ..Limits::new((start + most) as u64, Some(target.pct), Grid::Multiples(10)) };
    let ended = run::solve(&mut TwoWay(g, target.rule), &limits, &mut Settle::new(SettleConfig::OFF))?;
    g.checks = Checks { accuracy_of: target.rule, counted_from: Some(0), made: ended.made };
    Ok(Solved { iterations: g.iteration - start, exploitability_pct: 100.0 * g.exploitability_fast().0 / g.cfg.pot, guard: ended.guard })
}
