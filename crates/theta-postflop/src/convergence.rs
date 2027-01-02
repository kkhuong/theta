//! Convergence read from a solve's exploitability checks, and the spike guard of the last-iterate modes.
//!
//! A solve measures its exploitability every few iterations (a *check*: iteration, exploitability as % of the pot).
//! With strategy sums (DCFR's average strategy) the checks fall steadily. Without them (`low_memory`, `storage:
//! "compact"`, a last-iterate-only variant) the answer is the last iterate, which can spike for a few checks: a
//! small turn toy read 10.6 % of the pot at iteration 120 and was back under 0.3 % within 30-50 iterations
//! (results/speed_pass_2026-12-17); E3's turn_srp jumped from 0.96 % to 16 % at iteration 110
//! (results/experiments_2026-12-14). The exploitability a solve reports is measured on its final state, so the number
//! is honest, but a solve stopped by an iteration or time limit in the middle of a spike keeps a worse strategy than
//! it had a few checks earlier.
//!
//! [`Monitor`] classifies every check ([`State`]): at the target, a spike, still converging, or on a plateau
//! (oscillating). [`Guard`] is the policy of every stop path (the solve loop, `crate::run`): when a limit arrives while the latest check is a spike, keep going for a grace budget
//! (`grace` x the limit; default 0.25) with the checks twice as close, stop at the first check that is back in the
//! band of the recent best or at the target, and when the grace runs out still spiking, stop anyway and report an
//! [`AccuracyWarning`]. A solve that never meets a spike at a limit runs exactly as without the guard.
//!
//! Method: robust statistics on y = ln(exploitability) against x = ln(iteration) (CFR's error falls roughly as a
//! power of the iteration count, so its log-log trend is close to a line).
//! - **Reference**: the last `window` checks before the latest that were not spikes themselves and lie in the recent
//!   part of the solve (iteration at least `horizon` x the latest's). Excluding earlier spikes keeps a spike that
//!   lasts several checks from becoming its own reference; the horizon lets a lasting change of level become the new
//!   reference once it fills the recent part of the solve.
//! - **Trend**: the Theil–Sen line through the reference (slope: the median of the pairwise slopes; intercept: the
//!   median of y - slope x; Theil 1950, Sen 1968). It ignores up to ~29 % of wild points.
//! - **Spread**: 1.4826 x the median absolute deviation of the reference's residuals from that line (the MAD,
//!   Hampel 1974; the factor makes it the standard deviation for normal noise), at least `spread_floor`.
//! - **Spike**: all of (a) a robust z-score of the latest's residual (y - trend at its x) / spread above `z` (3.5:
//!   the modified z-score outlier rule of Iglewicz and Hoaglin 1993), (b) at least `min_factor` times the recent
//!   best (the reference's lowest check), and (c) at least max(`min_rise_pct`, `target_share` x target) % of the pot
//!   above it. (b) and (c) are the practical gates: a spike at least doubles the answer's distance from equilibrium
//!   (the measured spikes were 8-35x; the oscillation of a plateau, e.g. turn_srp's 0.06-0.14 %, is not one), and a
//!   check at or under the target is never one. With fewer than `trend_points` reference checks there is no trend or
//!   spread yet: (a) is skipped and (b) needs `min_factor_early` (3x: the first checks of a solve swing widely).
//!   Hysteresis: after a spike, a check stays a spike until it is back in the recent best's band (`best_band`: at
//!   most `min_factor` times the best, or less than (c) above it). The trend through a spike's run-up rises, and its
//!   robust band can cover the spike's tail (the compact turn toy: 7.7 % at 150, 1.3 % at 160, 0.72 % at 170 with
//!   the best at 0.16 %).
//! - **Converging or plateau**: over the longer recent history (up to `trend_window` non-spike checks in the
//!   horizon) and the latest, Theil–Sen slope at most `descending_slope` and Kendall's tau (rising minus falling
//!   pairs over all pairs) at most -`descending_tau`: still descending; else a plateau (oscillating around a level).
//!   The longer window matters late in a solve: with evenly spaced checks, 8 of them span a small range of
//!   ln(iteration), over which a true descent is no bigger than the noise.
//!
//! An established statistics crate was considered and not taken (results/spike_guard_2026-12-18): what this needs is
//! a median, a MAD and a Theil–Sen slope over at most a dozen points (about 60 lines here); `statrs` has medians but
//! no Theil–Sen and brings nalgebra and rand into the engine's build; the Theil–Sen crates on crates.io are small
//! single-author ones, no better maintained than these lines and their tests. The estimators are the published ones
//! named above, re-implemented; no code was copied.
//!
//! Safe code only. A classification sorts a few dozen numbers: nothing next to the exploitability walk of a check.

// `ln` / `exp` pinned (jmath, fdlibm): the same stop decisions on every OS (2026-12-18).
use theta_runtime::error::Error;
use theta_runtime::err;
use theta_runtime::jmath::{exp, ln};

/// One exploitability check of a solve.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// Iterations done when it was measured (the game's count).
    pub iteration: u64,
    /// Exploitability, % of the pot (or of what the pot is worth under a tournament model).
    pub pct: f64,
}

/// The checks a game's solve has made, which its file carries: a solve that goes on judges by them as if it had never stopped ([`Guard::after`]). Of the
/// game as it is: a change of it (a nodelock) empties them.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    /// Which number was measured.
    pub accuracy_of: theta_runtime::gains::Rule,
    /// The iteration a solve that goes on counts from, for where its looks are and how the error falls: 0, or where the clock stood when the game last changed
    /// (two players: a nodelock sets it back). None: nothing solved since.
    #[serde(deserialize_with = "crate::inputs::named")]
    pub counted_from: Option<u32>,
    /// Their iterations are the game's.
    pub made: Vec<Check>,
}

impl Checks {
    /// Those a solve by `rule` goes on from.
    pub fn by(self, rule: theta_runtime::gains::Rule) -> Checks {
        if self.accuracy_of == rule { self } else { Checks { accuracy_of: rule, ..Checks::default() } }
    }

    /// Iterations that count, of a game `iteration` iterations in.
    pub fn done(&self, iteration: u32) -> u64 {
        self.counted_from.map_or(0, |from| iteration.saturating_sub(from).into())
    }

    /// Those made, in the count from `counted_from`.
    pub fn counted(&self) -> Vec<Check> {
        let from = u64::from(self.counted_from.unwrap_or(0));
        self.made.iter().map(|check| Check { iteration: check.iteration - from, ..*check }).collect()
    }

    /// Of a file whose solve is `iteration` iterations in.
    pub fn possible(&self, iteration: u32) -> Result<(), Error> {
        let from = self.counted_from.unwrap_or(0);
        if from > iteration || self.counted_from.is_none() && !self.made.is_empty() {
            return Err(err!("checks.counted_from: {:?}, of {iteration} iterations and {} checks", self.counted_from, self.made.len()));
        }
        let mut before = u64::from(from);
        for (at, check) in self.made.iter().enumerate() {
            if check.iteration <= before || check.iteration > u64::from(iteration) {
                return Err(err!("checks.made[{at}].iteration: {}, after {before} and of {iteration} in all", check.iteration));
            }
            if !(check.pct.is_finite() && check.pct >= 0.0) {
                return Err(err!("checks.made[{at}].pct: {} is below 0", check.pct));
            }
            before = check.iteration;
        }
        Ok(())
    }
}

/// What the latest check says about the solve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Still falling (or too few checks to tell).
    Converging,
    /// At or under the target.
    AtTarget,
    /// Well above the recent best: the last iterate is spiking.
    Spike,
    /// Neither falling nor spiking: oscillating around a level.
    Plateau,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Converging => "converging",
            State::AtTarget => "at_target",
            State::Spike => "spike",
            State::Plateau => "plateau",
        }
    }
}

/// The detector's settings (module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detector {
    /// Reference checks of the spike test at most (the most recent non-spike ones).
    pub window: usize,
    /// Checks of the converging / plateau test at most (non-spike ones in the horizon).
    pub trend_window: usize,
    /// Reference checks only from iteration `horizon` x the latest's on.
    pub horizon: f64,
    /// Robust z-score of a spike's residual.
    pub z: f64,
    /// A spike is at least this factor over the recent best ...
    pub min_factor: f64,
    /// ... or this one while the reference has fewer than `trend_points` checks.
    pub min_factor_early: f64,
    /// ... and at least this many % of the pot above it ...
    pub min_rise_pct: f64,
    /// ... and at least this share of the target above it.
    pub target_share: f64,
    /// Smallest spread, in natural-log units (a run of near-equal checks has a MAD of 0).
    pub spread_floor: f64,
    /// Checks needed for a trend and a spread.
    pub trend_points: usize,
    /// Theil–Sen slope of ln exploitability on ln iteration at most this, ...
    pub descending_slope: f64,
    /// ... and Kendall's tau at most minus this: still converging.
    pub descending_tau: f64,
}

impl Default for Detector {
    fn default() -> Self {
        Detector {
            window: 8,
            trend_window: 24,
            horizon: 0.25,
            z: 3.5,
            min_factor: 2.0,
            min_factor_early: 3.0,
            min_rise_pct: 0.02,
            target_share: 0.5,
            spread_floor: 0.05,
            trend_points: 4,
            descending_slope: -0.25,
            descending_tau: 0.4,
        }
    }
}

/// The verdict on one check and the numbers behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assessment {
    pub state: State,
    /// The reference's lowest check (None: no reference yet).
    pub best: Option<Check>,
    /// Reference checks used.
    pub reference: usize,
    /// Theil–Sen slope of the reference (and the latest when it is not a spike); None with too few checks.
    pub slope: Option<f64>,
    /// Robust z-score of the latest's residual from the reference's trend.
    pub z: Option<f64>,
    /// The highest exploitability (% of the pot) the latest could have had and not be a spike.
    pub band_pct: f64,
}

fn median(v: &mut [f64]) -> f64 {
    debug_assert!(!v.is_empty());
    v.sort_unstable_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// Theil–Sen line through `pts` (x, y): (slope, intercept). At least two points with different x.
pub fn theil_sen(pts: &[(f64, f64)]) -> Option<(f64, f64)> {
    let mut slopes = Vec::with_capacity(pts.len() * pts.len() / 2);
    for (i, &(xi, yi)) in pts.iter().enumerate() {
        for &(xj, yj) in &pts[i + 1..] {
            if xj != xi {
                slopes.push((yj - yi) / (xj - xi));
            }
        }
    }
    if slopes.is_empty() {
        return None;
    }
    let b = median(&mut slopes);
    let mut ints: Vec<f64> = pts.iter().map(|&(x, y)| y - b * x).collect();
    Some((b, median(&mut ints)))
}

/// 1.4826 x the median absolute deviation of `r` from its median (the standard deviation for normal noise).
pub fn mad_sigma(r: &[f64]) -> f64 {
    if r.is_empty() {
        return 0.0;
    }
    let mut v = r.to_vec();
    let m = median(&mut v);
    let mut d: Vec<f64> = r.iter().map(|x| (x - m).abs()).collect();
    1.4826 * median(&mut d)
}

/// Kendall's tau of `y` against its order: (rising pairs - falling pairs) / pairs, in [-1, 1].
pub fn kendall_tau(y: &[f64]) -> f64 {
    let n = y.len();
    if n < 2 {
        return 0.0;
    }
    let mut s = 0i64;
    for i in 0..n {
        for j in i + 1..n {
            s += (y[j] > y[i]) as i64 - (y[j] < y[i]) as i64;
        }
    }
    s as f64 / (n * (n - 1) / 2) as f64
}

fn xy(c: &Check) -> (f64, f64) {
    (ln(c.iteration.max(1) as f64), ln(c.pct.max(1e-12)))
}

/// The band of a recent best (`best`, % of the pot): at most `min_factor` times it, or less than a spike's absolute
/// rise above it. A spike ends, and an extension stops, back in it.
pub fn best_band(d: &Detector, best: f64, target_pct: f64) -> f64 {
    (best * d.min_factor).max(best + d.min_rise_pct.max(d.target_share * target_pct))
}

/// Classifies `latest` against `recent` (the checks before it that count, oldest first; the last `window` of them
/// are the spike test's reference).
fn classify(recent: &[Check], latest: Check, target_pct: f64, d: &Detector) -> Assessment {
    let reference = &recent[recent.len().saturating_sub(d.window)..];
    let best = reference.iter().copied().min_by(|a, b| a.pct.total_cmp(&b.pct));
    let mut out = Assessment { state: State::Converging, best, reference: reference.len(), slope: None, z: None, band_pct: f64::INFINITY };
    if !latest.pct.is_finite() {
        return out;
    }
    let Some(best) = best else {
        if latest.pct <= target_pct {
            out.state = State::AtTarget;
        }
        return out;
    };
    let pts: Vec<(f64, f64)> = reference.iter().map(xy).collect();
    let trended = reference.len() >= d.trend_points;
    let fit = if trended { theil_sen(&pts) } else { None };
    let (x, y) = xy(&latest);
    // The three gates as the exploitability each needs (module docs); a spike passes all of them.
    let factor = if fit.is_some() { d.min_factor } else { d.min_factor_early };
    let mut band = (best.pct * factor).max(best.pct + d.min_rise_pct.max(d.target_share * target_pct));
    if let Some((b, a)) = fit {
        let res: Vec<f64> = pts.iter().map(|&(px, py)| py - (a + b * px)).collect();
        let s = mad_sigma(&res).max(d.spread_floor);
        out.z = Some((y - (a + b * x)) / s);
        band = band.max(exp(a + b * x + d.z * s));
    }
    out.band_pct = band;
    if latest.pct <= target_pct {
        out.state = State::AtTarget;
        return out;
    }
    if latest.pct > band {
        out.state = State::Spike;
        return out;
    }
    let mut with: Vec<(f64, f64)> = recent.iter().map(xy).collect();
    with.push((x, y));
    if with.len() >= d.trend_points {
        if let Some((b, _)) = theil_sen(&with) {
            out.slope = Some(b);
            let ys: Vec<f64> = with.iter().map(|p| p.1).collect();
            out.state = if b <= d.descending_slope && kendall_tau(&ys) <= -d.descending_tau { State::Converging } else { State::Plateau };
        }
    }
    out
}

/// Classifies the checks of a solve as they come (module docs).
#[derive(Clone, Debug)]
pub struct Monitor {
    pub detector: Detector,
    pub target_pct: f64,
    checks: Vec<Check>,
    /// Whether each check was a spike (spikes are left out of later references).
    spike: Vec<bool>,
    last: Option<Assessment>,
}

impl Monitor {
    pub fn new(detector: Detector, target_pct: f64) -> Self {
        Monitor { detector, target_pct, checks: vec![], spike: vec![], last: None }
    }

    /// Adds a check and classifies it.
    pub fn push(&mut self, iteration: u64, pct: f64) -> Assessment {
        let latest = Check { iteration, pct };
        let from = (iteration as f64 * self.detector.horizon).floor() as u64;
        let n = self.detector.trend_window.max(self.detector.window);
        let mut recent: Vec<Check> = self
            .checks
            .iter()
            .zip(&self.spike)
            .rev()
            .filter(|(c, &s)| !s && c.pct.is_finite() && c.iteration >= from && c.iteration < iteration)
            .take(n)
            .map(|(c, _)| *c)
            .collect();
        // A spike that has lasted through the whole recent part of the solve is its new level.
        if recent.is_empty() {
            recent = self.checks.iter().rev().filter(|c| c.pct.is_finite() && c.iteration >= from && c.iteration < iteration).take(n).copied().collect();
        }
        recent.reverse();
        let mut a = classify(&recent, latest, self.target_pct, &self.detector);
        // Hysteresis: after a spike a check stays one until it is back in the recent best's band. Entering takes the
        // three gates; the trend through a spike's run-up rises, and its robust band can cover the spike's tail.
        if self.spike.last() == Some(&true) && !matches!(a.state, State::Spike | State::AtTarget) {
            if let Some(b) = a.best {
                if latest.pct > best_band(&self.detector, b.pct, self.target_pct) {
                    a.state = State::Spike;
                }
            }
        }
        self.checks.push(latest);
        self.spike.push(a.state == State::Spike);
        self.last = Some(a);
        a
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    /// The verdict on the latest check.
    pub fn last(&self) -> Option<Assessment> {
        self.last
    }

    /// The lowest check so far.
    pub fn best(&self) -> Option<Check> {
        self.checks.iter().copied().filter(|c| c.pct.is_finite()).min_by(|a, b| a.pct.total_cmp(&b.pct))
    }
}

/// Classifies every check of `history` in order (each against the ones before it).
pub fn assess(history: &[Check], target_pct: f64, detector: &Detector) -> Vec<Assessment> {
    let mut m = Monitor::new(*detector, target_pct);
    history.iter().map(|c| m.push(c.iteration, c.pct)).collect()
}

/// The spike guard's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardConfig {
    /// Detect spikes and extend at a limit.
    pub on: bool,
    /// Grace budget: this share of the iteration limit (and of the time limit) beyond it.
    pub grace: f64,
    pub detector: Detector,
}

/// The guard's default grace: a quarter of the limit.
pub const DEFAULT_GRACE: f64 = 0.25;

impl GuardConfig {
    /// On for the last-iterate modes (no strategy sums: the answer is the last iterate), off otherwise.
    pub fn for_last_iterate(last_iterate: bool) -> Self {
        GuardConfig { on: last_iterate, grace: DEFAULT_GRACE, detector: Detector::default() }
    }

    /// `on` / `grace` as a call gives them (None: the mode's default).
    pub fn with(last_iterate: bool, on: Option<bool>, grace: Option<f64>) -> Result<Self, Error> {
        let mut c = Self::for_last_iterate(last_iterate);
        if let Some(o) = on {
            c.on = o;
        }
        if let Some(g) = grace {
            if !(g.is_finite() && (0.0..=10.0).contains(&g)) {
                return Err(err!("spike_grace {g}: a share of the limit from 0 to 10 (0.25: a quarter more)"));
            }
            c.grace = g;
        }
        Ok(c)
    }
}

/// Which limit a solve reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Iterations,
    Time,
}

impl Limit {
    pub fn name(self) -> &'static str {
        match self {
            Limit::Iterations => "iterations",
            Limit::Time => "time",
        }
    }
}

/// How an extension ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// A check reached the target.
    Target,
    /// A check came back within the band of the recent best.
    Recovered,
    /// The grace ran out while still spiking (the answer carries an [`AccuracyWarning`]).
    GraceExhausted,
    /// Cancelled during the extension.
    Cancelled,
}

impl Ending {
    pub fn name(self) -> &'static str {
        match self {
            Ending::Target => "target",
            Ending::Recovered => "recovered",
            Ending::GraceExhausted => "grace_exhausted",
            Ending::Cancelled => "cancelled",
        }
    }
}

/// An extension past a limit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extension {
    pub limit: Limit,
    /// Iterations and seconds when the limit arrived.
    pub at_iteration: u64,
    pub at_secs: f64,
    /// The extended limits.
    pub max_iterations: u64,
    pub max_secs: Option<f64>,
    /// The check at the limit and the recent best then.
    pub spike: Check,
    pub best: Option<Check>,
}

/// The flag on an answer the guard could not wait out: the last iterate was still spiking when the grace ran out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccuracyWarning {
    /// "spike".
    pub kind: &'static str,
    /// The final check, % of the pot.
    pub final_pct: f64,
    /// The lowest check of the solve and its iteration.
    pub best_pct: f64,
    pub best_iteration: u64,
    /// The limit that arrived, and the grace spent past it.
    pub limit: Limit,
    pub grace_iterations: u64,
    pub grace_secs: f64,
}

/// What the guard did, for the result.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardReport {
    pub on: bool,
    pub grace: f64,
    pub checks: Vec<Check>,
    /// The state of the last check (None: no check or the guard off).
    pub last_state: Option<State>,
    pub extension: Option<Extension>,
    /// Iterations and seconds past the limit, and how the extension ended.
    pub grace_iterations: u64,
    pub grace_secs: f64,
    pub ending: Option<Ending>,
    pub warning: Option<AccuracyWarning>,
}

impl GuardReport {
    /// Of a run that began `before` iterations into the count, in a count of its own. (A best from before it is at 0.)
    pub fn of_the_run(mut self, before: u64) -> GuardReport {
        let own = |iteration: &mut u64| *iteration = iteration.saturating_sub(before);
        self.checks.iter_mut().for_each(|check| own(&mut check.iteration));
        if let Some(extension) = &mut self.extension {
            extension.of_the_run(before);
        }
        if let Some(warning) = &mut self.warning {
            own(&mut warning.best_iteration);
        }
        self
    }
}

impl Extension {
    /// As [`GuardReport::of_the_run`].
    pub fn of_the_run(&mut self, before: u64) {
        let Extension { at_iteration, max_iterations, spike, best, .. } = self;
        let best = best.as_mut().map(|check| &mut check.iteration);
        [at_iteration, max_iterations, &mut spike.iteration].into_iter().chain(best).for_each(|iteration| *iteration = iteration.saturating_sub(before));
    }
}

/// The spike guard of one solve loop (module docs). The loop calls [`Guard::record`] after every check; when it
/// is about to stop at a limit (not at the target, not cancelled) it asks [`Guard::extend`]; while extending it
/// takes its limits from [`Guard::iteration_cap`] / [`Guard::time_cap`], its check spacing from
/// [`Guard::spacing`] and stops when [`Guard::settled`]; at the end [`Guard::finish`] gives the report.
#[derive(Clone, Debug)]
pub struct Guard {
    pub config: GuardConfig,
    monitor: Monitor,
    /// How many of its checks an earlier run made.
    earlier: usize,
    ext: Option<Extension>,
}

impl Guard {
    pub fn new(config: GuardConfig, target_pct: f64) -> Self {
        Guard { config, monitor: Monitor::new(config.detector, target_pct.max(0.0)), earlier: 0, ext: None }
    }

    /// Of a solve that goes on after the checks `earlier`.
    pub fn after(config: GuardConfig, target_pct: f64, earlier: &[Check]) -> Self {
        let mut guard = Guard::new(config, target_pct);
        earlier.iter().for_each(|c| _ = guard.record(c.iteration, c.pct));
        guard.earlier = earlier.len();
        guard
    }

    /// Records the check after `iteration` iterations (every loop records its checks, guard on or off).
    pub fn record(&mut self, iteration: u64, pct: f64) -> State {
        if self.config.on {
            self.monitor.push(iteration, pct).state
        } else {
            // Off: only the history (no classification, nothing changes).
            self.monitor.checks.push(Check { iteration, pct });
            self.monitor.spike.push(false);
            State::Converging
        }
    }

    /// This run's checks.
    pub fn checks(&self) -> &[Check] {
        &self.monitor.checks()[self.earlier..]
    }

    /// Those of the runs before it too.
    pub fn all_checks(&self) -> &[Check] {
        self.monitor.checks()
    }

    /// The latest check's state (None with the guard off or before the first check).
    pub fn state(&self) -> Option<State> {
        if self.config.on {
            self.monitor.last().map(|a| a.state)
        } else {
            None
        }
    }

    pub fn extending(&self) -> bool {
        self.ext.is_some()
    }

    pub fn extension(&self) -> Option<Extension> {
        self.ext
    }

    /// The loop reached `limit` after `iterations` iterations and `secs` seconds (its limits: `max_iterations`,
    /// `time_limit`). True: keep going (the latest check is a spike and there is grace); the extended limits are
    /// then [`Guard::iteration_cap`] and [`Guard::time_cap`]. False: stop (as without the guard). Extends once.
    pub fn extend(&mut self, limit: Limit, iterations: u64, secs: f64, max_iterations: u64, time_limit: Option<f64>) -> bool {
        if !self.config.on || self.ext.is_some() {
            return false;
        }
        let Some(a) = self.monitor.last() else { return false };
        if a.state != State::Spike {
            return false;
        }
        let spike = *self.monitor.checks().last().expect("a check was assessed");
        let extra = (self.config.grace * max_iterations as f64).ceil() as u64;
        let extra_secs = time_limit.map(|t| self.config.grace * t);
        self.ext = Some(Extension {
            limit,
            at_iteration: iterations,
            at_secs: secs,
            max_iterations: max_iterations.max(iterations).saturating_add(extra),
            max_secs: time_limit.map(|t| t.max(secs) + extra_secs.unwrap_or(0.0)),
            spike,
            best: a.best,
        });
        // No grace at all (`grace` 0, or a limit of 0): detection only, the answer is flagged.
        extra > 0 || extra_secs.is_some_and(|s| s > 0.0)
    }

    /// The iteration limit now (`normal` unless extending).
    pub fn iteration_cap(&self, normal: u64) -> u64 {
        self.ext.map_or(normal, |e| e.max_iterations)
    }

    /// The time limit now (`normal` unless extending).
    pub fn time_cap(&self, normal: Option<f64>) -> Option<f64> {
        match self.ext {
            Some(e) => e.max_secs,
            None => normal,
        }
    }

    /// Iterations to the next check: `normal`, halved while extending.
    pub fn spacing(&self, normal: u64) -> u64 {
        if self.ext.is_some() {
            (normal / 2).max(1)
        } else {
            normal
        }
    }

    /// While extending: the latest check is at the target or back in the band of the recent best at the limit
    /// (within `min_factor` of it, or the absolute rise of a spike above it), so the loop stops now. Stricter than
    /// "not a spike": a spike's tail can fall inside the trend's robust band (the trend through a spike's run-up
    /// rises) while still several times the best.
    pub fn settled(&self) -> bool {
        let (Some(e), Some(a)) = (self.ext, self.monitor.last()) else { return false };
        if a.state == State::AtTarget {
            return true;
        }
        let last = self.monitor.checks().last().map_or(f64::INFINITY, |c| c.pct);
        match e.best {
            Some(b) => last <= self.recovery_band(b.pct),
            None => a.state != State::Spike,
        }
    }

    /// The band of a recent best `best` (% of the pot) a check must be back in to end an extension.
    pub fn recovery_band(&self, best: f64) -> f64 {
        best_band(&self.config.detector, best, self.monitor.target_pct)
    }

    /// The report at the end of the loop (`iterations`, `secs`: where it stopped; `cancelled`: by the caller).
    pub fn finish(&self, iterations: u64, secs: f64, cancelled: bool) -> GuardReport {
        let last_state = self.state();
        let mut r = GuardReport {
            on: self.config.on,
            grace: self.config.grace,
            checks: self.checks().to_vec(),
            last_state,
            extension: self.ext,
            grace_iterations: 0,
            grace_secs: 0.0,
            ending: None,
            warning: None,
        };
        let Some(e) = self.ext else { return r };
        r.grace_iterations = iterations.saturating_sub(e.at_iteration);
        r.grace_secs = (secs - e.at_secs).max(0.0);
        let settled = self.settled();
        let ending = match last_state {
            _ if cancelled => Ending::Cancelled,
            Some(State::AtTarget) => Ending::Target,
            _ if settled => Ending::Recovered,
            _ => Ending::GraceExhausted,
        };
        r.ending = Some(ending);
        if !settled {
            let best = self.monitor.best().unwrap_or(e.spike);
            let last = *self.monitor.checks().last().expect("checks were recorded");
            r.warning = Some(AccuracyWarning {
                kind: "spike",
                final_pct: last.pct,
                best_pct: best.pct,
                best_iteration: best.iteration,
                limit: e.limit,
                grace_iterations: r.grace_iterations,
                grace_secs: r.grace_secs,
            });
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hist(pairs: &[(u64, f64)]) -> Vec<Check> {
        pairs.iter().map(|&(iteration, pct)| Check { iteration, pct }).collect()
    }

    fn states(h: &[Check], target: f64) -> Vec<State> {
        assess(h, target, &Detector::default()).into_iter().map(|a| a.state).collect()
    }

    /// Deterministic noise in [-1, 1] (a hash, no dependency).
    fn noise(i: u64) -> f64 {
        let mut x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
        x ^= x >> 31;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 29;
        (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    #[test]
    fn estimators() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 2.0, 3.0]), 2.5);
        // A line with one wild point: Theil–Sen keeps the line.
        let pts: Vec<(f64, f64)> = (0..9).map(|i| (i as f64, 2.0 - 0.5 * i as f64 + if i == 6 { 40.0 } else { 0.0 })).collect();
        let (b, a) = theil_sen(&pts).unwrap();
        assert!((b + 0.5).abs() < 1e-12 && (a - 2.0).abs() < 1e-12, "{b} {a}");
        assert!(theil_sen(&[(1.0, 1.0), (1.0, 2.0)]).is_none());
        // MAD: of 1..=5 the deviations from 3 are 2,1,0,1,2 -> 1.
        assert!((mad_sigma(&[1.0, 2.0, 3.0, 4.0, 5.0]) - 1.4826).abs() < 1e-12);
        assert_eq!(kendall_tau(&[5.0, 4.0, 3.0, 2.0]), -1.0);
        assert_eq!(kendall_tau(&[1.0, 2.0, 3.0]), 1.0);
        assert_eq!(kendall_tau(&[1.0, 1.0]), 0.0);
    }

    /// A clean power-law descent: converging all the way, at the target at the end, never a spike.
    #[test]
    fn clean_descent() {
        let h: Vec<Check> = (1..=40).map(|i| Check { iteration: 10 * i, pct: 30.0 * (i as f64).powf(-0.9) }).collect();
        let s = states(&h, 1.1);
        assert!(!s.contains(&State::Spike) && !s.contains(&State::Plateau), "{s:?}");
        assert_eq!(s[0], State::Converging);
        assert_eq!(*s.last().unwrap(), State::AtTarget);
    }

    /// A noisy descent (+-25 % multiplicative noise) never reads as a spike.
    #[test]
    fn noisy_descent() {
        let h: Vec<Check> = (1..=60).map(|i| Check { iteration: 10 * i, pct: 20.0 / i as f64 * (1.0 + 0.25 * noise(i)) }).collect();
        let s = states(&h, 0.05);
        assert!(!s.contains(&State::Spike), "{s:?}");
        assert!(s[10..].iter().filter(|&&x| x == State::Converging).count() > 40, "{s:?}");
    }

    /// One spike in a descent: that check alone, then back in band.
    #[test]
    fn single_spike() {
        let mut h: Vec<Check> = (1..=30).map(|i| Check { iteration: 10 * i, pct: 20.0 / i as f64 }).collect();
        h[19].pct = 8.0; // iteration 200: 1.0 expected
        h[20].pct = 3.0; // still high, decaying
        let a = assess(&h, 0.1, &Detector::default());
        assert_eq!(a[19].state, State::Spike, "{:?}", a[19]);
        assert_eq!(a[20].state, State::Spike, "{:?}", a[20]);
        assert_eq!(a[21].state, State::Converging, "{:?}", a[21]);
        // The spike left the reference: its best is from before it.
        assert!(a[20].best.unwrap().iteration < 200);
        assert!(a.iter().enumerate().all(|(i, x)| (i == 19 || i == 20) == (x.state == State::Spike)));
    }

    /// After a spike, a check stays one until it is back near the best, even where the trend's band covers it.
    #[test]
    fn a_spike_lasts_until_back_near_the_best() {
        // The compact turn toy's checks (tests/spike_guard.rs, cap 170): a run-up at 130-140, the spike at 150.
        let h = hist(&[(10, 9.92), (20, 3.12), (30, 0.975), (40, 0.500), (50, 0.397), (60, 0.298), (70, 0.221), (80, 0.308), (90, 0.221),
                       (100, 0.157), (110, 0.160), (120, 0.180), (130, 0.208), (140, 0.374), (150, 7.74), (160, 1.31), (170, 0.722), (180, 0.30)]);
        let s = states(&h, 0.01);
        assert_eq!(&s[14..17], &[State::Spike, State::Spike, State::Spike]);
        assert_ne!(s[17], State::Spike);
    }

    /// An oscillating plateau (0.06-0.14 % of the pot, as turn_srp's last iterate after iteration 420) under a
    /// deeper target: a plateau, never a spike.
    #[test]
    fn oscillation_plateau() {
        let h: Vec<Check> = (1..=40).map(|i| Check { iteration: 400 + 10 * i, pct: 0.10 + 0.04 * (i as f64 * 1.7).sin() }).collect();
        let s = states(&h, 0.01);
        assert!(!s.contains(&State::Spike), "{s:?}");
        assert!(s[8..].iter().filter(|&&x| x == State::Plateau).count() >= 28, "{s:?}");
        // The same plateau above a 0.3 % target is all at the target.
        assert!(states(&h, 0.3).iter().all(|&x| x == State::AtTarget));
    }

    /// Few checks: no trend yet; a 3x rise over the best is needed, and the first check is never a spike.
    #[test]
    fn early_checks() {
        let s = states(&hist(&[(10, 20.0), (20, 50.0)]), 0.3);
        assert_eq!(s, vec![State::Converging, State::Converging]); // 2.5x: under the early 3x
        let s = states(&hist(&[(10, 20.0), (20, 12.0), (30, 30.0)]), 0.3);
        assert_eq!(s[2], State::Converging);
        let s = states(&hist(&[(10, 20.0), (20, 12.0), (30, 40.0)]), 0.3);
        assert_eq!(s[2], State::Spike);
        let s = states(&hist(&[(10, 0.2)]), 0.3);
        assert_eq!(s, vec![State::AtTarget]);
    }

    /// Noise near the target: a check at the target is never a spike; under a deep target a rise must also be
    /// `min_rise_pct` of the pot, and a rise under 2x is not one, however far outside the spread.
    #[test]
    fn noise_near_the_target_never_triggers() {
        let mut h: Vec<Check> = (1..=20).map(|i| Check { iteration: 50 * i, pct: 0.40 + 0.01 * noise(i) }).collect();
        h.push(Check { iteration: 1050, pct: 0.29 });
        assert_eq!(*states(&h, 0.3).last().unwrap(), State::AtTarget);
        h.pop();
        h.push(Check { iteration: 1050, pct: 0.75 }); // 1.9x, far outside the spread
        assert_ne!(*states(&h, 0.3).last().unwrap(), State::Spike);
        h.pop();
        h.push(Check { iteration: 1050, pct: 0.85 }); // 2.1x
        assert_eq!(*states(&h, 0.3).last().unwrap(), State::Spike);
        // A deep target (0.005 %): 0.012 -> 0.03 is 2.5x but only 0.018 % of the pot.
        let mut h: Vec<Check> = (1..=20).map(|i| Check { iteration: 50 * i, pct: 0.012 + 0.0003 * noise(i) }).collect();
        h.push(Check { iteration: 1050, pct: 0.03 });
        assert_ne!(*states(&h, 0.005).last().unwrap(), State::Spike);
        h.pop();
        h.push(Check { iteration: 1050, pct: 0.05 });
        assert_eq!(*states(&h, 0.005).last().unwrap(), State::Spike);
    }

    /// A lasting change of level becomes the reference once it fills the recent part of the solve.
    #[test]
    fn a_new_level_becomes_the_reference() {
        let mut h: Vec<Check> = (1..=10).map(|i| Check { iteration: 10 * i, pct: 1.0 }).collect();
        h.extend((11..=60).map(|i| Check { iteration: 10 * i, pct: 4.0 }));
        let s = states(&h, 0.1);
        assert_eq!(s[10], State::Spike);
        assert_ne!(*s.last().unwrap(), State::Spike, "{s:?}");
    }

    fn run_loop(guard: GuardConfig, series: impl Fn(u64) -> f64, every: u64, max: u64, target: f64) -> (u64, GuardReport) {
        let mut g = Guard::new(guard, target);
        let mut done = 0;
        let mut cap = max;
        while done < cap {
            done += g.spacing(every).min(cap - done);
            let pct = series(done);
            g.record(done, pct);
            if pct <= target || g.settled() {
                break;
            }
            if done >= cap && g.extend(Limit::Iterations, done, 0.0, max, None) {
                cap = g.iteration_cap(max);
            }
        }
        (done, g.finish(done, 0.0, false))
    }

    /// The policy: a limit in a spike extends with checks twice as close and stops back in band; a spike that
    /// outlasts the grace is flagged; off, or with no spike, the loop stops at the limit as before.
    #[test]
    fn guard_policy() {
        let on = GuardConfig::for_last_iterate(true);
        // Descent 20/i % with a spike over iterations 190-230.
        let spiky = |it: u64| if (190..=230).contains(&it) { 6.0 } else { 200.0 / it as f64 };
        let (done, r) = run_loop(on, spiky, 10, 200, 0.05);
        let e = r.extension.unwrap();
        assert_eq!((e.at_iteration, e.max_iterations, e.limit), (200, 250, Limit::Iterations));
        assert_eq!(r.ending, Some(Ending::Recovered));
        assert!(r.warning.is_none());
        // Checks every 5 past the limit: 205 ... 230 spiking, 235 back.
        assert_eq!(done, 235);
        assert_eq!(r.checks.iter().filter(|c| c.iteration > 200).map(|c| c.iteration).collect::<Vec<_>>(), vec![205, 210, 215, 220, 225, 230, 235]);
        assert_eq!(r.grace_iterations, 35);
        // Off: stops at the limit, mid-spike.
        let (done, r) = run_loop(GuardConfig::for_last_iterate(false), spiky, 10, 200, 0.05);
        assert_eq!(done, 200);
        assert!(r.extension.is_none() && r.warning.is_none() && r.last_state.is_none());
        // No spike at the limit: unchanged.
        let (done, r) = run_loop(on, spiky, 10, 150, 0.05);
        assert_eq!((done, r.extension), (150, None));
        // A spike that outlasts the grace: stopped at 250 and flagged.
        let long = |it: u64| if it >= 190 { 6.0 } else { 200.0 / it as f64 };
        let (done, r) = run_loop(on, long, 10, 200, 0.05);
        assert_eq!(done, 250);
        assert_eq!(r.ending, Some(Ending::GraceExhausted));
        let w = r.warning.unwrap();
        assert_eq!((w.kind, w.final_pct, w.best_iteration, w.grace_iterations, w.limit), ("spike", 6.0, 180, 50, Limit::Iterations));
        assert!((w.best_pct - 200.0 / 180.0).abs() < 1e-12);
        // Grace 0: detection only, flagged at the limit.
        let (done, r) = run_loop(GuardConfig { grace: 0.0, ..on }, spiky, 10, 200, 0.05);
        assert_eq!(done, 200);
        assert_eq!(r.warning.unwrap().grace_iterations, 0);
        // Reaching the target during the extension ends it there.
        let dip = |it: u64| if (190..=200).contains(&it) { 6.0 } else if it > 200 { 0.04 } else { 200.0 / it as f64 };
        let (done, r) = run_loop(on, dip, 10, 200, 0.05);
        assert_eq!((done, r.ending), (205, Some(Ending::Target)));
    }

    /// A time limit: the clock gets a quarter more from the moment it ran out, and the iteration limit too.
    #[test]
    fn guard_time_limit() {
        let mut g = Guard::new(GuardConfig::for_last_iterate(true), 0.05);
        for i in 1..=20u64 {
            g.record(10 * i, if i == 20 { 6.0 } else { 200.0 / (10 * i) as f64 });
        }
        assert!(g.extend(Limit::Time, 200, 10.5, 1000, Some(10.0)));
        assert_eq!(g.time_cap(Some(10.0)), Some(13.0));
        assert_eq!(g.iteration_cap(1000), 1250);
        assert_eq!(g.spacing(10), 5);
        // Once only.
        assert!(!g.extend(Limit::Iterations, 1250, 12.0, 1000, Some(10.0)));
        g.record(205, 5.0);
        assert!(!g.settled());
        g.record(210, 0.9);
        assert!(g.settled());
        let r = g.finish(210, 11.0, false);
        assert_eq!((r.ending, r.grace_iterations, r.warning), (Some(Ending::Recovered), 10, None));
        assert!((r.grace_secs - 0.5).abs() < 1e-12);
        assert_eq!(r.extension.unwrap().limit, Limit::Time);
        // Cancelled in a spike: flagged as it stands.
        let mut g = Guard::new(GuardConfig::for_last_iterate(true), 0.05);
        for i in 1..=20u64 {
            g.record(10 * i, if i == 20 { 6.0 } else { 200.0 / (10 * i) as f64 });
        }
        assert!(g.extend(Limit::Iterations, 200, 1.0, 200, None));
        let r = g.finish(200, 1.0, true);
        assert_eq!(r.ending, Some(Ending::Cancelled));
        assert!(r.warning.is_some());
    }

    #[test]
    fn config_from_a_call() {
        assert!(GuardConfig::with(true, None, None).unwrap().on);
        assert!(!GuardConfig::with(false, None, None).unwrap().on);
        assert!(GuardConfig::with(false, Some(true), None).unwrap().on);
        assert!(!GuardConfig::with(true, Some(false), None).unwrap().on);
        assert_eq!(GuardConfig::with(true, None, Some(0.5)).unwrap().grace, 0.5);
        assert!(GuardConfig::with(true, None, Some(-1.0)).is_err());
        assert!(GuardConfig::with(true, None, Some(f64::NAN)).is_err());
    }
}
