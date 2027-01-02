//! Progress of a sampling run: deals, speed, HRC's estimate of the time
//! left, and a way to stop.
//!
//! While HRC samples "until CI value is reached" its job shows, next to the
//! convergence indicator, how fast it deals and when it expects to be done:
//!
//! ```text
//! CI: 4.20 [1.234mio h/s, 56.7 m] ETA: 12min
//! ```
//!
//! The estimate is made in two places: `mq` keeps the latest estimates of
//! the indicator with their time and number of deals (`mr`) and the speed
//! between the last two; the job's listener (`bM.a(WeakReference, lW,
//! double, long, IProgressMonitor)`) turns them into a progress bar and a
//! time. [`TimeLeft`] is both. The model behind it: the indicator `c` falls
//! with the number of deals `n` like `n^(-1/1.7)`, so `c^-1.7` grows
//! linearly, and the share of the way from an earlier estimate `c0` to the
//! target `t` that is done is `(c^-1.7 - c0^-1.7) / (t^-1.7 - c0^-1.7)`.
//!
//! [`McSolver::sample_until`] is the port's own loop around the sampling:
//! it reports a [`Progress`] between chunks of deals and looks at a cancel
//! flag there. HRC's progress monitors and thread pools are not ported.

use theta_runtime::error::Error;
use super::memory::java_fixed;
use super::settled::{Look, MIN_DEALS};
use super::{Convergence, McSolver};
use crate::jmath;
use std::collections::VecDeque;
use crate::interrupt::{self, Watch};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// One estimate of the indicator (`mr`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Position among the estimates of the run, from 0.
    pub index: i32,
    /// When it was made, in milliseconds.
    pub time_ms: i64,
    /// Deals sampled by then.
    pub deals: i64,
    pub ci: f64,
}

/// `Math.max(double, double)`: not a number if either is.
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

/// `String.format("%.nf", x)`, also for values that are not finite.
fn java_format(x: f64, decimals: usize) -> String {
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        java_fixed(x, decimals)
    }
}

/// HRC's bookkeeping for the progress bar and the "ETA" of a run with a
/// target for the indicator. Times are milliseconds of one clock, which
/// must be positive (HRC's is `System.currentTimeMillis()`).
#[derive(Debug, Clone, PartialEq)]
pub struct TimeLeft {
    /// The latest estimates (`mq.a_LinkedList`): at least three are kept,
    /// more unless they are from the first quarter of the run or, in a long
    /// run, more than two hours old.
    pub samples: VecDeque<Sample>,
    /// The first estimate of the run (`mq.a_ConvergenceSample`).
    pub first: Option<Sample>,
    /// The indicator (`mq.a`); not a number before the first estimate.
    pub ci: f64,
    /// Deals per millisecond between the last two estimates (`mq.b`).
    pub rate: f64,
    /// When the indicator was last looked at (`mq.b_long`).
    pub last_update_ms: i64,
    /// When the run should reach its target; not positive while there is
    /// no estimate (0 before the first look at the indicator, then -1).
    pub eta_ms: i64,
    /// Parts in 100000 of the progress bar that are filled; never goes back.
    pub worked: i32,
}

impl TimeLeft {
    /// At the start of a run (`mq` is created with the clock's time).
    pub fn new(now_ms: i64) -> Self {
        TimeLeft {
            samples: VecDeque::new(),
            first: None,
            ci: f64::NAN,
            rate: 0.0,
            last_update_ms: now_ms,
            eta_ms: 0,
            worked: 0,
        }
    }

    /// One look at the indicator, `deals` into the run (`mq.a(long)` once
    /// its 15 seconds are over, then the listener). `estimate` is the
    /// indicator if a new estimate was made, which takes new updates in the
    /// watched nodes ([`Convergence::update`]).
    pub fn update(&mut self, target: f64, now_ms: i64, deals: i64, estimate: Option<f64>) {
        if let Some(ci) = estimate {
            self.ci = ci;
            let sample = match self.samples.back() {
                None => Sample { index: 0, time_ms: now_ms, deals, ci },
                Some(last) => {
                    self.rate = (deals - last.deals) as f64 / (now_ms - self.last_update_ms) as f64;
                    Sample { index: last.index + 1, time_ms: now_ms, deals, ci }
                }
            };
            let first = *self.first.get_or_insert(sample);
            self.samples.push_back(sample);
            let horizon = now_ms - ((now_ms - first.time_ms) as f64 * 0.75).min(7_200_000.0) as i64;
            while self.samples.len() > 3 && self.samples[0].time_ms < horizon {
                self.samples.pop_front();
            }
        }
        self.last_update_ms = now_ms;

        self.eta_ms = -1;
        if self.samples.len() >= 3 {
            let reference = self.samples[0];
            let done = self.done(target, Some(&reference));
            if !(done <= 0.0) {
                let deals = (self.samples[self.samples.len() - 1].deals - reference.deals) as f64;
                let more = deals / done - deals;
                self.eta_ms = now_ms.wrapping_add(jmath::round(java_max(more / self.rate, 0.0)));
            }
        }
        let done = if self.samples.len() < 2 { 0.0 } else { self.done(target, self.first.as_ref()) };
        self.worked = self.worked.max(jmath::round(100_000.0 * done) as i32);
    }

    /// Share of the way from `reference` to `target` that is done
    /// (`mq.a(double, mr)`): 0 while the indicator is above the reference.
    pub fn done(&self, target: f64, reference: Option<&Sample>) -> f64 {
        let Some(reference) = reference else { return 0.0 };
        if reference.ci < self.ci {
            return 0.0;
        }
        if self.ci <= target {
            return 1.0;
        }
        let from = jmath::pow(reference.ci, -1.7);
        let now = jmath::pow(self.ci, -1.7);
        let to = jmath::pow(target, -1.7);
        java_max(0.0, 1.0 - (to - now) / (to - from))
    }

    /// The progress bar, 0 to 1.
    pub fn fraction(&self) -> f64 {
        f64::from(self.worked) / 100_000.0
    }

    /// Milliseconds until HRC expects the target to be reached, if it has
    /// an estimate; negative when that moment has passed.
    pub fn time_left_ms(&self, now_ms: i64) -> Option<i64> {
        (self.eta_ms > 0).then(|| self.eta_ms - now_ms)
    }

    /// The estimate as HRC writes it: `ETA: <1min`, `ETA: 12min`,
    /// `ETA: 2.5h`, or nothing.
    pub fn eta_text(&self, now_ms: i64) -> String {
        match self.time_left_ms(now_ms) {
            None => String::new(),
            Some(left) => {
                let minutes = left as f64 / 60000.0;
                if minutes < 1.0 {
                    "ETA: <1min".into()
                } else if minutes < 100.0 {
                    format!("ETA: {}min", java_format(minutes, 0))
                } else {
                    format!("ETA: {}h", java_format(minutes / 60.0, 1))
                }
            }
        }
    }

    /// Millions of deals per second as HRC shows them: between the last two
    /// estimates, or over the whole run (started at `start_ms`) before there are two.
    pub fn speed(&self, now_ms: i64, deals: i64, start_ms: i64) -> f64 {
        if self.rate * 1000.0 > 0.0 {
            self.rate * 1000.0 / 1_000_000.0
        } else {
            deals as f64 * 0.001 / (now_ms - start_ms) as f64
        }
    }

    /// The indicator as HRC writes it (`mq.toString()`).
    pub fn ci_text(&self) -> String {
        if self.ci.is_nan() {
            "CI: ~".into()
        } else {
            format!("CI: {}", java_format(self.ci, 2))
        }
    }

    /// HRC's status line of the run.
    pub fn status(&self, now_ms: i64, deals: i64, start_ms: i64) -> String {
        format!(
            "{} [{}mio h/s, {} m] {}",
            self.ci_text(),
            java_format(self.speed(now_ms, deals, start_ms), 3),
            java_format(deals as f64 / 1_000_000.0, 1),
            self.eta_text(now_ms)
        )
    }
}

/// When a sampling run ends, unless it is stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Until {
    /// After exactly this many deals.
    Deals(u64),
    /// When HRC's indicator ([`Convergence`]) is under `target`, or after `most` deals. A new estimate every `interval` deals; with 0, HRC's way: when 15
    /// seconds have passed since the last one, or 50 times what that one took if that is more.
    Indicator { target: f64, interval: u64, most: u64 },
    /// When the hand has settled ([`super::settled`]). Only for the whole tree.
    Settled,
}

impl Until {
    /// Whether it deals a hand at all. (A settled hand that is asked to settle deals none; that is seen when it looks.)
    pub fn deals(self) -> bool {
        self.least() > 0
    }

    /// The deals it is sure to take, or may take under a target: what an estimate of its time goes by.
    pub fn least(self) -> u64 {
        match self {
            Until::Deals(most) | Until::Indicator { most, .. } => most,
            Until::Settled => MIN_DEALS,
        }
    }

    /// The deals it takes at most: what its sampling ([`super::Stretch`]) is made for.
    pub fn most(self) -> u64 {
        match self {
            Until::Deals(most) | Until::Indicator { most, .. } => most,
            Until::Settled => u64::MAX,
        }
    }

    fn target(self) -> Option<f64> {
        match self {
            Until::Indicator { target, .. } => Some(target),
            Until::Deals(_) | Until::Settled => None,
        }
    }
}

/// Where a sampling run stands; given to [`RunControl::progress`] between
/// chunks of deals and once at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// Deals sampled by this run so far.
    pub deals: u64,
    /// The most this run samples; for one that goes on until the hand has settled, those up to its next look.
    pub total: u64,
    pub elapsed_ms: u64,
    /// The convergence indicator, once there is an estimate (runs with a target).
    pub ci: Option<f64>,
    pub target_ci: Option<f64>,
    /// The progress bar, 0 to 1: with a target HRC's ([`TimeLeft::fraction`]),
    /// otherwise the share of the deals.
    pub fraction: f64,
    /// HRC's estimate of the time left, in milliseconds; only for a run
    /// with a target, and only once it has three estimates of the indicator.
    pub time_left_ms: Option<u64>,
    /// As HRC writes it (`ETA: 12min`); empty without an estimate.
    pub eta: String,
    /// Deals per second: as HRC shows it for a run with a target (between
    /// the last two estimates once there are two), else over the whole run.
    pub deals_per_second: f64,
    /// HRC's status line for a run with a target; empty otherwise.
    pub status: String,
    /// What the last look found, for a run that goes on until the hand has settled; None before the first.
    pub look: Option<Look>,
    /// It deals no hands now: it measures what can still be gained, which takes minutes on a large table with play after the flop.
    pub measuring: bool,
    /// The run has ended: target reached, all deals sampled, or stopped.
    pub done: bool,
    /// It was stopped by the cancel flag.
    pub cancelled: bool,
}

/// What a caller can give a run to watch and stop it.
#[derive(Default)]
pub struct RunControl<'a> {
    /// Looked at between chunks of deals: once set, the run ends and the
    /// solver keeps everything sampled so far.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Called between chunks and once at the end, on the calling thread.
    pub progress: Option<&'a mut dyn FnMut(&Progress)>,
    /// Deals per chunk of a run that has no estimate interval; 0 for the default, 25000.
    pub chunk: u64,
    /// CPU threads a look may take; 0 counts as 1.
    pub threads: usize,
}

impl RunControl<'_> {
    /// Whether anybody watches: a run without a target is sampled in one go otherwise.
    pub fn active(&self) -> bool {
        self.cancel.is_some() || self.progress.is_some()
    }

    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
pub struct RunReport {
    pub deals: u64,
    /// The indicator; not a number without a target or an estimate.
    pub ci: f64,
    /// What the last look found, for a run that went on until the hand had settled.
    pub look: Option<Look>,
    pub cancelled: bool,
}

fn clock_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_millis() as i64).max(1)
}

/// The clock of a run and what it has found, for its reports.
struct Run {
    until: Until,
    /// The deals the hand had before.
    learnt_before: u64,
    started: Instant,
    start_ms: i64,
    /// Deals so far, and up to where they go as far as is known.
    dealt: u64,
    total: u64,
    /// HRC's bookkeeping, for a run with a target.
    time_left: TimeLeft,
    look: Option<Look>,
}

impl McSolver {
    /// Samples in chunks until `until` says it is enough or `control` says stop. The tree below `root` is the one HRC's indicator watches.
    /// `step(solver, deals)` does the sampling of one chunk and says how many deals it was (the GPU ends a batch it began); its error ends the run (the
    /// chunks before it stay).
    ///
    /// With a number of deals and nobody watching, all deals are one chunk. Until the hand has settled the chunks end where it looks.
    pub fn sample_until(
        &mut self,
        root: usize,
        until: Until,
        step: &mut dyn FnMut(&mut McSolver, u64) -> Result<u64, theta_runtime::error::Error>,
        control: &mut RunControl,
    ) -> Result<RunReport, Error> {
        if until == Until::Settled && (root != 0 || self.nodes[0].decision().is_none_or(|first| first.street > 0)) {
            return Err("only a whole hand that begins before the flop is dealt until it has settled: give a number of deals".into());
        }
        // HRC takes its first snapshot when the run is set up.
        let mut convergence = until.target().map(|_| Convergence::new(self, root));
        let reached = |c: &Option<Convergence>| matches!((c, until.target()), (Some(c), Some(t)) if c.reached(t));
        self.remember_the_start();
        let start_ms = clock_ms();
        let mut run = Run { until, learnt_before: self.learnt_from(), started: Instant::now(), start_ms, dealt: 0, total: 0, time_left: TimeLeft::new(start_ms), look: None };
        let mut cancelled = false;
        match until {
            Until::Deals(most) | Until::Indicator { most, .. } => run.total = most,
            // (A hand may have settled before: in its file, or in the run before.)
            Until::Settled => cancelled = !self.look_in(&mut run, control)?,
        }
        let chunk = match until {
            Until::Indicator { interval, .. } if interval > 0 => interval,
            Until::Deals(most) if !control.active() => most,
            _ if control.chunk == 0 => 25_000,
            _ => control.chunk,
        };
        let (mut since, mut gap_ms) = (Instant::now(), 15_000u128);
        while !cancelled && run.dealt < run.total && !reached(&convergence) {
            if control.cancelled() {
                cancelled = true;
                break;
            }
            let deals = chunk.min(run.total - run.dealt);
            run.dealt += step(self, deals)?;
            if let (Some(c), Until::Indicator { target, interval, .. }) = (&mut convergence, until) {
                if interval > 0 || since.elapsed().as_millis() >= gap_ms {
                    let begun = Instant::now();
                    let before = c.estimates();
                    c.update(self);
                    run.time_left.update(target, clock_ms(), run.dealt as i64, (c.estimates() > before).then_some(c.ci));
                    gap_ms = 15_000.max(begun.elapsed().as_millis() * 50);
                    since = Instant::now();
                }
            }
            // (The GPU ends a batch it began: it can be past the look.)
            if until == Until::Settled && run.dealt >= run.total {
                cancelled = !self.look_in(&mut run, control)?;
            }
            if !cancelled && run.dealt < run.total && !reached(&convergence) {
                run.report(control, At::Dealing);
            }
        }
        if let Some(indicator) = &mut convergence {
            if indicator.ci.is_nan() {
                indicator.update(self);
                run.time_left.ci = indicator.ci;
            }
        }
        run.report(control, if cancelled { At::Stopped } else { At::Done });
        Ok(RunReport { deals: run.dealt, ci: convergence.map_or(f64::NAN, |indicator| indicator.ci), look: run.look, cancelled })
    }

    /// Looks whether the hand has settled; if not, the run goes on to the next look. False: it was stopped meanwhile.
    fn look_in(&mut self, run: &mut Run, control: &mut RunControl) -> Result<bool, Error> {
        let learnt = self.learnt_from();
        // (Too few hands, or not a doubling since the last time: whatever a look would find, the run goes on.)
        let is_a_look = self.accuracy.as_ref().map_or_else(|| self.doubled_at(), |measured| measured.doubled_at) == Some(learnt);
        if learnt >= MIN_DEALS && is_a_look {
            if self.accuracy.is_none() {
                run.report(control, At::Measuring);
            }
            // (A look takes seconds on a large table: it must see a stop too.)
            let look = {
                let _watch = interrupt::for_now(control.cancel.clone().map(|stop| Watch { stop, phase: None }));
                self.look(control.threads.max(1))
            };
            run.look = match look {
                Ok(look) => look,
                Err(_) if control.cancelled() => return Ok(false),
                Err(error) => return Err(error),
            };
            // (A hand that cannot be measured never settles: it ends here and says that nothing is measured.)
            if run.look.as_ref().is_none_or(Look::settled) {
                return Ok(true);
            }
        }
        run.total = run.dealt + self.next_look(learnt) - learnt;
        Ok(true)
    }
}

/// What a run is at when it reports.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Dealing,
    Measuring,
    Done,
    Stopped,
}

impl Run {
    /// Tells who watches where the run stands.
    fn report(&self, control: &mut RunControl, at: At) {
        let Some(progress) = control.progress.as_mut() else { return };
        let now = clock_ms();
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let overall = if elapsed_ms > 0 { self.dealt as f64 * 1000.0 / elapsed_ms as f64 } else { 0.0 };
        let share = |of: u64| if of > 0 { self.dealt as f64 / of as f64 } else { 1.0 };
        let state = Progress {
            deals: self.dealt,
            total: self.total,
            elapsed_ms,
            ci: None,
            target_ci: None,
            fraction: share(self.total),
            time_left_ms: None,
            eta: String::new(),
            deals_per_second: overall,
            status: String::new(),
            look: self.look.clone(),
            measuring: at == At::Measuring,
            done: matches!(at, At::Done | At::Stopped),
            cancelled: at == At::Stopped,
        };
        let t = &self.time_left;
        progress(&match self.until {
            Until::Deals(_) => state,
            Until::Indicator { target, .. } => Progress {
                ci: (!t.ci.is_nan()).then_some(t.ci),
                target_ci: Some(target),
                fraction: t.fraction(),
                time_left_ms: t.time_left_ms(now).map(|ms| ms.max(0) as u64),
                eta: t.eta_text(now),
                deals_per_second: if t.rate * 1000.0 > 0.0 { t.rate * 1000.0 } else { overall },
                status: t.status(now, self.dealt as i64, self.start_ms),
                ..state
            },
            Until::Settled => {
                // (Where it should have settled by what is known; before the first look that is the first look, the earliest there is.)
                let learnt = self.learnt_before + self.dealt;
                let expected = self.look.as_ref().map_or(0, Look::expected_deals).max(self.learnt_before + self.total);
                let more = if matches!(at, At::Done | At::Measuring) { 0 } else { expected - learnt };
                Progress {
                    fraction: share(self.dealt + more),
                    time_left_ms: (overall > 0.0 && at == At::Dealing).then_some((more as f64 / overall * 1000.0) as u64),
                    ..state
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_estimate_before_three_samples() {
        let mut t = TimeLeft::new(1_000);
        t.update(2.0, 16_000, 100_000, Some(40.0));
        assert_eq!((t.eta_ms, t.worked, t.rate), (-1, 0, 0.0));
        t.update(2.0, 31_000, 200_000, Some(30.0));
        assert_eq!(t.eta_ms, -1);
        assert!(t.worked > 0);
        assert_eq!(t.rate, 100_000.0 / 15_000.0);
        t.update(2.0, 46_000, 300_000, Some(20.0));
        assert!(t.eta_ms > 46_000);
        assert_eq!(t.status(46_000, 300_000, 1_000).split(" ETA").next().unwrap(), "CI: 20.00 [0.007mio h/s, 0.3 m]");
        // Above the reference again: no estimate.
        t.update(2.0, 61_000, 400_000, Some(50.0));
        assert_eq!(t.eta_ms, -1);
        assert_eq!(t.eta_text(61_000), "");
    }

    /// A hand of two players whose first decision counts the deals it is told of, without dealing them: nobody learns anything, so it never settles.
    fn counted_only(until_stopped_at: u64) -> (RunReport, Vec<(u64, u64, bool)>) {
        let setup = crate::betting::HandSetup::new(vec![100_000; 2], 10_000, 5_000, 0);
        let model = crate::nash::EquityModel::ChipEv { rake: None };
        let mut mc = McSolver::new(setup, model, 2, &crate::tree::TreeRules::PushFold, super::super::Sampling::Pruned, super::super::Rng::for_worker(1, 0)).unwrap();
        let stop = Arc::new(AtomicBool::new(until_stopped_at == 0));
        let mut told = vec![];
        let mut tell = |p: &Progress| {
            told.push((p.deals, p.total, p.look.is_some()));
            stop.store(p.deals >= until_stopped_at, Ordering::Relaxed);
        };
        let mut step = |mc: &mut McSolver, deals: u64| {
            let before = mc.nodes[0].decision().unwrap().own.store.visits.fetch_add(deals, Ordering::Relaxed);
            mc.times_to_remember(before, before + deals).into_iter().for_each(|at| mc.remember(at));
            mc.accuracy = None;
            Ok(deals)
        };
        if until_stopped_at == 0 {
            step(&mut mc, MIN_DEALS).unwrap();
        }
        let mut control = RunControl { cancel: Some(stop.clone()), progress: Some(&mut tell), chunk: MIN_DEALS / 2, threads: 1 };
        let report = mc.sample_until(0, Until::Settled, &mut step, &mut control).unwrap();
        (report, told)
    }

    #[test]
    fn a_hand_that_does_not_settle_goes_on_to_the_next_doubling_until_it_is_stopped() {
        let (report, told) = counted_only(3 * MIN_DEALS);
        assert_eq!((report.deals, report.cancelled), (3 * MIN_DEALS, true));
        assert!(!report.look.unwrap().settled());
        let ends: Vec<u64> = told.iter().map(|t| t.1 / MIN_DEALS).collect();
        // (Twice where it looks: it measures, then it deals on.)
        assert_eq!(ends, [1, 1, 2, 2, 2, 4, 4, 4, 4], "{told:?}");
        assert_eq!(told.iter().map(|t| t.2).collect::<Vec<_>>(), [false, false, true, true, true, true, true, true, true]);
    }

    #[test]
    fn a_stop_is_seen_while_it_looks() {
        let (report, _) = counted_only(0);
        assert_eq!((report.deals, report.cancelled, report.look), (0, true, None));
    }

    #[test]
    fn eta_texts() {
        let mut t = TimeLeft::new(1);
        t.eta_ms = 1_000_000;
        assert_eq!(t.eta_text(1_000_000 - 59_999), "ETA: <1min");
        assert_eq!(t.eta_text(1_000_000 - 90_000), "ETA: 2min");
        assert_eq!(t.eta_text(1_000_000 - 150_000), "ETA: 3min");
        assert_eq!(t.eta_text(1_000_000 + 5), "ETA: <1min");
        t.eta_ms = 100 * 60_000 + 1;
        assert_eq!(t.eta_text(1), "ETA: 1.7h");
    }
}
