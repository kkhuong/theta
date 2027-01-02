//! The one solve-and-stop loop: iterate, check how exact the strategy is, stop at the target or a limit. No poker in it: a
//! [`Solve`] is any engine on any device with any number of players, and the loop is called once per stretch of iterations.
//!
//! What it holds for every solve:
//! - the number returned is that of the strategy returned: a solve that stopped between two checks is measured once more;
//! - a number that is no number is an error, never a target met or missed;
//! - a fault (an iteration or a check that failed, a device that did another count than it was asked) ends the run at once. The
//!   loop asks nothing more of the solve, so no answer mixes rows from before and after it;
//! - a target counts only on the game that was asked for: not while a change of the game is still to come (a timed unlock), and
//!   the spike guard and the settled root forget what they saw before one.
//!
//! When to check is [`Grid`] and `crate::check_timing`; a limit that arrives in a spike, `crate::convergence`; the settled root,
//! `crate::settle`.

use crate::check_timing::{CheckPlan, CheckTiming};
use crate::convergence::{Check, Guard, GuardConfig, GuardReport, Limit, State};
use crate::settle::Settle;
use std::time::Instant;
use theta_runtime::control::Pace;

/// What is solved.
pub trait Solve {
    /// How it fails. A loop's own errors are texts.
    type Fault: From<theta_runtime::error::Error>;
    /// Iterations done, in the count the limits are in.
    fn iterations(&self) -> u64;
    /// `n` more. `then_check`: a check follows, so a device brings back what it reads. (A check that a cancel or the clock
    /// forces comes without it.)
    fn iterate(&mut self, n: u64, then_check: bool) -> Result<(), Self::Fault>;
    /// How exact the strategy is now, in the target's unit and by the rule the solve is held to.
    fn measure(&mut self) -> Result<f64, Self::Fault>;
    /// The first decisions' frequencies for the settled root (asked at a check, only when `settle` is on); None: not at this one.
    fn frequencies(&mut self, _settle: &Settle) -> Option<Vec<Vec<f64>>> {
        None
    }
    /// The first iteration at or after `from` at which the game itself changes (a timed unlock).
    fn next_change(&self, _from: u64) -> Option<u64> {
        None
    }
    /// Makes the change that is due now.
    fn change(&mut self) -> Result<(), Self::Fault> {
        Ok(())
    }
    /// Whether `reached` (what `measure` gave) meets `target`. A solve that shows one unit and holds its target in another says it
    /// there: the last digit can differ.
    fn meets(&self, reached: f64, target: f64) -> bool {
        reached <= target
    }
    /// Somebody can stop it or waits to hear how far it is: the loop then stops to look every [`theta_runtime::control::LOOK`].
    fn watched(&self) -> bool {
        false
    }
    fn cancelled(&self) -> bool {
        false
    }
    /// After every stretch of iterations, and its check if it had one.
    fn progress(&mut self, _now: &Now) {}
}

/// Where a run is.
pub struct Now<'a> {
    pub iterations: u64,
    /// The iteration limit now (the spike guard can extend it).
    pub cap: u64,
    /// The check just made; None where the stretch ended without one.
    pub checked: Option<f64>,
    pub guard: &'a Guard,
    pub settle: &'a Settle,
}

/// Where a check can be.
#[derive(Clone, Copy)]
pub enum Grid<'a> {
    /// At the multiples of this count, wherever the run started.
    Multiples(u64),
    /// This many iterations after the one given.
    Steps(&'a dyn Fn(u64) -> u64),
}

impl Grid<'_> {
    /// Iterations from `done` to the next grid point (closer while the guard extends the run).
    fn step(self, done: u64, guard: &Guard) -> u64 {
        match self {
            Grid::Multiples(n) if guard.extending() => guard.spacing(n),
            Grid::Multiples(n) => n - done % n,
            Grid::Steps(after) => guard.spacing(after(done)),
        }
    }
}

/// When to stop, and when to look.
#[derive(Clone, Copy)]
pub struct Limits<'a> {
    /// Most iterations, in the solve's own count.
    pub cap: u64,
    /// Stop at a check at or under this; None: never.
    pub target: Option<f64>,
    /// Seconds from `since` on. Looked at after every stretch, so at least one is run.
    pub clock: Option<f64>,
    /// When the clock began: what a caller did first (a GPU's set-up) can count.
    pub since: Instant,
    pub grid: Grid<'a>,
    pub timing: CheckTiming,
    pub guard: GuardConfig,
    /// Most iterations between two looks at the clock and the cancel.
    pub stretch: u64,
    /// The checks of the runs this one goes on from ([`Ended::made`]), in its own count; later ones than where it starts are not looked at.
    pub earlier: &'a [Check],
}

impl<'a> Limits<'a> {
    /// No clock, a check at every grid point, no spike guard.
    pub fn new(cap: u64, target: Option<f64>, grid: Grid<'a>) -> Self {
        Limits { cap, target, clock: None, since: Instant::now(), grid, timing: CheckTiming::Fixed, guard: GuardConfig::for_last_iterate(false), stretch: u64::MAX, earlier: &[] }
    }
}

/// Why a run stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Target,
    /// The settled root's early stop.
    Settled,
    /// The spike a limit arrived in was over.
    Recovered,
    Iterations,
    Time,
    Cancelled,
}

/// How a run ended.
#[derive(Clone, Debug)]
pub struct Ended {
    pub iterations: u64,
    /// How exact the strategy is that it ended with.
    pub reached: f64,
    pub why: Why,
    /// Every check (since the game last changed), and what the spike guard did.
    pub guard: GuardReport,
    /// The checks a longer run would have made too, those before this run among them (since the game last changed): at the grid's points, not where a
    /// limit, a cancel or the guard made one.
    pub made: Vec<Check>,
}

fn measured<S: Solve + ?Sized>(s: &mut S) -> Result<f64, S::Fault> {
    let x = s.measure()?;
    theta_runtime::gains::all_finite("how exact it is", &[x])?;
    Ok(x)
}

/// Runs `s` until the target, a limit or a cancel. `settle`: the settled root's check, off or on; it keeps what it saw.
pub fn solve<S: Solve + ?Sized>(s: &mut S, limits: &Limits, settle: &mut Settle) -> Result<Ended, S::Fault> {
    let secs = || limits.since.elapsed().as_secs_f64();
    let out = |clock: Option<f64>| clock.is_some_and(|t| secs() >= t);
    let aim = limits.target.unwrap_or(0.0);
    let start = s.iterations();
    let (mut done, mut cap, mut clock) = (start, limits.cap, limits.clock);
    let mut made: Vec<Check> = limits.earlier.iter().filter(|c| c.iteration <= start).copied().collect();
    let mut guard = Guard::after(limits.guard, aim, &made);
    let mut plan = CheckPlan::new(limits.timing, aim);
    // (From the last of the regular checks on, so that they are where they would be had it never stopped.)
    let mut next = made.last().map_or(done, |check| check.iteration);
    while next <= done {
        next = next.saturating_add(limits.grid.step(next, &guard).max(1));
    }
    if !made.is_empty() {
        plan.measured(guard.all_checks(), next - done);
    }
    let mut last = None;
    let mut why = Why::Iterations;
    let mut pace = Pace::default();
    while done < cap {
        if s.cancelled() {
            why = Why::Cancelled;
            break;
        }
        if done > start && out(clock) {
            if !guard.extend(Limit::Time, done, secs(), limits.cap, limits.clock) {
                why = Why::Time;
                break;
            }
            (cap, clock) = (guard.iteration_cap(cap), guard.time_cap(clock));
            next = done.saturating_add(limits.grid.step(done, &guard));
        }
        if s.next_change(done) == Some(done) {
            // The checks so far measured another game: a jump of the next one is no spike.
            s.change()?;
            guard = Guard::new(limits.guard, aim);
            made.clear();
            plan.dense();
            *settle = settle.anew();
        }
        let change = s.next_change(done + 1).unwrap_or(u64::MAX);
        let stretch = if s.watched() { pace.stretch().min(limits.stretch) } else { limits.stretch };
        let stop = next.min(cap).min(change).min(done.saturating_add(stretch));
        // Near a limit the guard needs every check to know a spike.
        if guard.config.on && (stop.saturating_mul(4) >= cap.saturating_mul(3) || clock.is_some_and(|t| secs() >= 0.75 * t)) {
            plan.dense();
        }
        let planned = stop >= cap || (stop == next && (guard.extending() || plan.due(stop, stop.saturating_add(limits.grid.step(stop, &guard)))));
        let began = Instant::now();
        s.iterate(stop - done, planned)?;
        pace.took(stop - done, began.elapsed());
        if s.iterations() != stop {
            return Err(theta_runtime::err!("the solve broke down: at iteration {} where {stop} was asked for", s.iterations()).into());
        }
        done = stop;
        let checked = if planned || s.cancelled() || out(clock) { Some(measured(s)?) } else { None };
        if let Some(x) = checked {
            last = Some((done, x));
            if done == next && !guard.extending() {
                made.push(Check { iteration: done, pct: x });
            }
            let spike = guard.record(done, x) == State::Spike;
            plan.measured(guard.all_checks(), limits.grid.step(done, &guard));
            if settle.on() {
                if let Some(f) = s.frequencies(settle) {
                    settle.record(done, f, spike);
                }
            }
        }
        s.progress(&Now { iterations: done, cap, checked, guard: &guard, settle });
        if let Some(x) = checked {
            let met = limits.target.is_some_and(|t| s.meets(x, t));
            let ended = if s.next_change(done).is_some() {
                None
            } else if met && settle.may_stop_at_target() {
                Some(Why::Target)
            } else if guard.settled() {
                Some(Why::Recovered)
            } else {
                (!met && settle.stop_early(x)).then_some(Why::Settled)
            };
            if let Some(w) = ended {
                why = w;
                break;
            }
            if done >= cap && !met && guard.extend(Limit::Iterations, done, secs(), limits.cap, limits.clock) {
                (cap, clock) = (guard.iteration_cap(cap), guard.time_cap(clock));
            }
        }
        if checked.is_some() || done == next {
            next = done.saturating_add(limits.grid.step(done, &guard));
        }
    }
    let reached = match last {
        Some((at, x)) if at == done => x,
        _ => measured(s)?,
    };
    Ok(Ended { iterations: done, reached, why, guard: guard.finish(done, secs(), why == Why::Cancelled), made })
}
