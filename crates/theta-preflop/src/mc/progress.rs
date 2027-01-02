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
use super::{Convergence, McSolver};
use crate::jmath;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Where a sampling run stands; given to [`RunControl::progress`] between
/// chunks of deals and once at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// Deals sampled by this run so far.
    pub deals: u64,
    /// The most this run samples.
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
    pub cancel: Option<&'a AtomicBool>,
    /// Called between chunks and once at the end, on the calling thread.
    pub progress: Option<&'a mut dyn FnMut(&Progress)>,
    /// Deals per chunk of a run that has no estimate interval; 0 for the default, 25000.
    pub chunk: u64,
}

impl RunControl<'_> {
    /// Whether anybody watches: a run without a target is sampled in one go otherwise.
    pub fn active(&self) -> bool {
        self.cancel.is_some() || self.progress.is_some()
    }

    fn cancelled(&self) -> bool {
        self.cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunReport {
    pub deals: u64,
    /// The indicator; not a number without a target or an estimate.
    pub ci: f64,
    pub cancelled: bool,
}

fn clock_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_millis() as i64).max(1)
}

impl McSolver {
    /// Samples up to `total` deals in chunks, until the convergence
    /// indicator of the tree below `root` is under `target` if there is
    /// one (HRC: "MC-CFR [Target CI < x]"), or `control` says stop.
    /// `step(solver, deals)` does the sampling of one chunk and says how many
    /// deals it was (the GPU ends a batch it began); its error ends the run
    /// (the chunks before it stay).
    ///
    /// With a target a new estimate of the indicator is made every
    /// `interval` deals; with 0, HRC's way: when 15 seconds have passed
    /// since the last one, or 50 times what that one took if that is more.
    /// Without a target and with nobody watching, all deals are one chunk.
    pub fn sample_until(
        &mut self,
        root: usize,
        total: u64,
        target: Option<f64>,
        interval: u64,
        step: &mut dyn FnMut(&mut McSolver, u64) -> Result<u64, theta_runtime::error::Error>,
        control: &mut RunControl,
    ) -> Result<RunReport, Error> {
        // HRC takes its first snapshot when the run is set up.
        let mut convergence = target.map(|_| Convergence::new(self, root));
        let reached = |c: &Option<Convergence>| matches!((c, target), (Some(c), Some(t)) if c.reached(t));
        let chunk = match (interval, control.chunk) {
            (interval, _) if interval > 0 && target.is_some() => interval,
            (_, 0) => 25_000,
            (_, c) => c,
        };
        let started = Instant::now();
        let start_ms = clock_ms();
        let mut time_left = TimeLeft::new(start_ms);
        let mut done = 0u64;
        let mut since = Instant::now();
        let mut gap_ms = 15_000u128;
        let mut cancelled = false;
        while done < total && !reached(&convergence) {
            if control.cancelled() {
                cancelled = true;
                break;
            }
            let deals = if target.is_some() || control.active() { chunk.min(total - done) } else { total - done };
            done += step(self, deals)?;
            if let (Some(c), Some(t)) = (&mut convergence, target) {
                if interval > 0 || since.elapsed().as_millis() >= gap_ms {
                    let begun = Instant::now();
                    let before = c.estimates();
                    c.update(self);
                    let now = clock_ms();
                    time_left.update(t, now, done as i64, (c.estimates() > before).then_some(c.ci));
                    gap_ms = 15_000.max(begun.elapsed().as_millis() * 50);
                    since = Instant::now();
                }
            }
            if done < total && !reached(&convergence) {
                report(control, &time_left, target, done, total, started, start_ms, false, false);
            }
        }
        if let Some(indicator) = &mut convergence {
            if indicator.ci.is_nan() {
                indicator.update(self);
                time_left.ci = indicator.ci;
            }
        }
        report(control, &time_left, target, done, total, started, start_ms, true, cancelled);
        Ok(RunReport { deals: done, ci: convergence.map_or(f64::NAN, |indicator| indicator.ci), cancelled })
    }
}

#[allow(clippy::too_many_arguments)]
fn report(
    control: &mut RunControl,
    time_left: &TimeLeft,
    target: Option<f64>,
    deals: u64,
    total: u64,
    started: Instant,
    start_ms: i64,
    done: bool,
    cancelled: bool,
) {
    let Some(progress) = control.progress.as_mut() else { return };
    let now = clock_ms();
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let overall = if elapsed_ms > 0 { deals as f64 * 1000.0 / elapsed_ms as f64 } else { 0.0 };
    let state = match target {
        Some(_) => Progress {
            deals,
            total,
            elapsed_ms,
            ci: (!time_left.ci.is_nan()).then_some(time_left.ci),
            target_ci: target,
            fraction: time_left.fraction(),
            time_left_ms: time_left.time_left_ms(now).map(|ms| ms.max(0) as u64),
            eta: time_left.eta_text(now),
            deals_per_second: if time_left.rate * 1000.0 > 0.0 { time_left.rate * 1000.0 } else { overall },
            status: time_left.status(now, deals as i64, start_ms),
            done,
            cancelled,
        },
        None => Progress {
            deals,
            total,
            elapsed_ms,
            ci: None,
            target_ci: None,
            fraction: if total > 0 { deals as f64 / total as f64 } else { 1.0 },
            time_left_ms: None,
            eta: String::new(),
            deals_per_second: overall,
            status: String::new(),
            done,
            cancelled,
        },
    };
    progress(&state);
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
