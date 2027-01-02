//! The settled-root check: a solve's first decisions have stopped moving.
//!
//! An exploitability target says how far the whole strategy is from an equilibrium in chips. It does not say that
//! the frequencies a report or a review shows have reached their final values: where a node's actions have close
//! values, a loose target (1.5 % of the pot) is met while that node's regrets are still separating, and the root
//! frequencies are still near the uniform start (results/report_flops44_btn_bb_40bb_2026-12-18: 44 flops stopped at
//! 62-120 iterations with BB leading 52 % where GTO Wizard's library leads 0 %). This check watches the frequencies
//! themselves.
//!
//! At every exploitability check the solve loop records the *tracked decisions'* range-weighted action
//! frequencies (each action's share of the acting player's range there, 0 to 1): the root and, where it is a
//! decision, the in-position player's first decision after a check (`r:0:c`), the two nodes a flop report shows.
//! The solve is **settled** at a check when
//! - it has run at least `min_iterations` iterations, and
//! - over the window, the last half of the solve (`span` 0.5: every check from the latest one at or before half the
//!   iterations so far; at least `window` checks), every tracked action's frequency stayed within a band of `band_pp`
//!   percentage points (largest minus smallest), and
//! - the spike guard did not class the latest check as a spike (crate::convergence): a spike's last iterate is not
//!   the answer the solve is converging to.
//!
//! A window in log-iterations, not a count of checks: DCFR's average moves as a power of the iteration count, so a
//! frequency that moves by B points over the last half of the solve is, roughly, B / ln 2 points per unit of ln t
//! from its limit (results/settled_root_2026-12-18: a fixed count of checks 50 iterations apart let a steady drift
//! through late in a solve).
//!
//! **The last-iterate modes** (low_memory, the compact storage) answer with the current regret match, which
//! oscillates from check to check. Their frequencies are smoothed first: each check's frequencies are replaced by
//! the mean of the last `smooth` usable checks (default 3 there, 1 = none for DCFR's average strategy), and the band
//! is applied to the smoothed series. A check the spike guard classed as a spike is left out of the series.
//!
//! The policy is the caller's, one of two:
//! - **require** (reports, Play reviews): a solve stops at its exploitability target only when it is also settled,
//!   and keeps going up to its own limits (iterations, time) otherwise; a solve that reaches a limit unsettled carries
//!   the flag (theta-study `settle`: `settle_warning`). Thresholds measured in results/settled_root_2026-12-18.
//! - **early** (the app's Sims solves, results/sims_settled_2026-12-20): a solve stops at its target as without the
//!   check, *or earlier*, at the first check where it is settled with a tighter band ([`EARLY_BAND_PP`]) and its
//!   exploitability is at most a loose floor ([`SettleConfig::floor_pct`], the minimum accuracy the answer always
//!   has, shown in the app). The floor is a share of the pot like the target; a floor at or under the target
//!   never stops a solve early. [`Settle::stop_early`].
//!
//! Safe code only; a check reads a few decisions' strategies, nothing next to the exploitability walk.

use theta_runtime::error::Error;
use theta_runtime::err;

/// The check's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettleConfig {
    /// Track and require the settled root.
    pub on: bool,
    /// Band of the window, percentage points of the range.
    pub band_pp: f64,
    /// Checks in the window at least (2 or more).
    pub window: usize,
    /// The window covers at least this share of the iterations so far (0.5: the last half of the solve, from the
    /// latest check at or before half the iterations); 0: exactly the last `window` checks.
    pub span: f64,
    /// No solve is settled before this many iterations.
    pub min_iterations: u64,
    /// Moving average over this many checks before the band test (1: none).
    pub smooth: usize,
    /// Early stop (the policy "early" above): settled with exploitability at most `floor_pct` stops the solve
    /// before its target. false: settled is required at the target ("require").
    pub early: bool,
    /// The early stop's floor: never stop early above this exploitability (% of the pot, or of what the pot is
    /// worth under a tournament model).
    pub floor_pct: f64,
}

/// The defaults (results/settled_root_2026-12-18).
pub const DEFAULT_BAND_PP: f64 = 5.0;
pub const DEFAULT_WINDOW: usize = 3;
pub const DEFAULT_SPAN: f64 = 0.5;
pub const DEFAULT_MIN_ITERATIONS: u64 = 100;
/// Smoothing of the last-iterate modes.
pub const LAST_ITERATE_SMOOTH: usize = 3;
/// The early stop's band (percentage points over the last half of the solve; results/sims_settled_2026-12-20).
pub const EARLY_BAND_PP: f64 = 2.0;
/// The early stop's floor (% of the pot): Default mode's target, so an early stop is never less accurate than a
/// Default solve (results/sims_settled_2026-12-20).
pub const EARLY_FLOOR_PCT: f64 = 0.5;

impl SettleConfig {
    /// Off: nothing is tracked and every check counts as settled.
    pub const OFF: SettleConfig =
        SettleConfig { on: false, band_pp: DEFAULT_BAND_PP, window: DEFAULT_WINDOW, span: DEFAULT_SPAN, min_iterations: DEFAULT_MIN_ITERATIONS, smooth: 1, early: false, floor_pct: EARLY_FLOOR_PCT };

    /// On with the defaults for the solve's kind of answer (`last_iterate`: no strategy sums).
    pub fn default_for(last_iterate: bool) -> Self {
        SettleConfig { on: true, smooth: if last_iterate { LAST_ITERATE_SMOOTH } else { 1 }, ..Self::OFF }
    }

    /// The early stop with its defaults ([`EARLY_BAND_PP`], [`EARLY_FLOOR_PCT`]).
    pub fn early_for(last_iterate: bool) -> Self {
        SettleConfig { early: true, band_pp: EARLY_BAND_PP, floor_pct: EARLY_FLOOR_PCT, ..Self::default_for(last_iterate) }
    }

    /// Checks the settings a caller gave.
    pub fn validate(&self) -> Result<(), Error> {
        if !(self.band_pp.is_finite() && self.band_pp > 0.0 && self.band_pp <= 100.0) {
            return Err(err!("settle band_pp {}: percentage points of the range, above 0 and at most 100", self.band_pp));
        }
        if !(2..=50).contains(&self.window) {
            return Err(err!("settle checks {}: 2 to 50 checks in the window", self.window));
        }
        if !(self.span.is_finite() && (0.0..=0.9).contains(&self.span)) {
            return Err(err!("settle span {}: a share of the iterations from 0 to 0.9", self.span));
        }
        if !(1..=20).contains(&self.smooth) {
            return Err(err!("settle smooth {}: 1 (none) to 20 checks", self.smooth));
        }
        if !(self.floor_pct.is_finite() && self.floor_pct > 0.0 && self.floor_pct <= 100.0) {
            return Err(err!("settle floor_pct {}: a share of the pot, above 0 and at most 100", self.floor_pct));
        }
        Ok(())
    }

}

/// The tracked decisions' frequencies at one check.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Iterations done (the loop's count).
    pub iteration: u64,
    /// Per tracked decision, each action's share of the acting player's range (0 to 1); empty for a decision that
    /// is not there or that the range does not reach.
    pub freqs: Vec<Vec<f64>>,
    /// The spike guard classed this check as a spike: left out of the series.
    pub spike: bool,
}

impl Snapshot {
    fn shape(&self) -> Vec<usize> {
        self.freqs.iter().map(Vec::len).collect()
    }

    fn usable(&self) -> bool {
        !self.spike && self.freqs.iter().flatten().all(|x| x.is_finite())
    }
}

/// The verdict at one check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub iteration: u64,
    pub settled: bool,
    /// The window's largest band (percentage points; after smoothing); None with too few usable checks.
    pub movement_pp: Option<f64>,
}

/// The check over one solve loop: [`Settle::record`] after every exploitability check, [`Settle::settled`] in the
/// loop's stop condition, [`Settle::report`] at the end.
#[derive(Clone, Debug)]
pub struct Settle {
    pub config: SettleConfig,
    /// Iterations of the runs this one goes on from: how the decisions moved is looked at in this run alone, by its own count.
    before: u64,
    snaps: Vec<Snapshot>,
    last: Option<Verdict>,
    /// The first check of the current settled run (None while unsettled).
    since: Option<u64>,
}

/// What the check saw, for the answer.
#[derive(Clone, Debug, PartialEq)]
pub struct SettleReport {
    pub config: SettleConfig,
    /// Settled at the last check.
    pub settled: bool,
    /// The last check's iteration and window band (None: too few checks).
    pub iteration: u64,
    pub movement_pp: Option<f64>,
    /// The first check of the settled run the solve ended in (None: it ended unsettled).
    pub settled_since: Option<u64>,
    pub snapshots: Vec<Snapshot>,
}

/// The largest band (percentage points) of every tracked action over the window, or None when the usable snapshots
/// (one shape, oldest first) do not fill it yet. Each value is first the mean of `smooth` consecutive snapshots; the
/// window is the last `window` of those means, extended back to the latest one at or before `(1 - span)` x the
/// iterations of the last (so it covers at least that share of the solve).
pub fn window_band(snaps: &[&Snapshot], window: usize, span: f64, smooth: usize) -> Option<f64> {
    let smooth = smooth.max(1);
    if snaps.len() < smooth {
        return None;
    }
    // The smoothed series: (iteration of its last snapshot, values).
    let series: Vec<(u64, Vec<f64>)> = (smooth - 1..snaps.len())
        .map(|i| {
            let part = &snaps[i + 1 - smooth..=i];
            let vals = (0..snaps[i].freqs.len())
                .flat_map(|d| (0..snaps[i].freqs[d].len()).map(move |a| (d, a)))
                .map(|(d, a)| part.iter().map(|x| x.freqs[d][a]).sum::<f64>() / smooth as f64)
                .collect();
            (snaps[i].iteration, vals)
        })
        .collect();
    let last = series.last()?.0;
    let mut from = series.len().checked_sub(window)?;
    if span > 0.0 {
        let cut = (last as f64 * (1.0 - span)).floor() as u64;
        let back = series.iter().rposition(|x| x.0 <= cut)?;
        from = from.min(back);
    }
    let tail = &series[from..];
    let mut band = 0.0f64;
    for a in 0..tail[0].1.len() {
        let (lo, hi) = tail.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x.1[a]), hi.max(x.1[a])));
        band = band.max(hi - lo);
    }
    Some(band * 100.0)
}

/// The most iterations between two checks where the caller names no spacing.
pub const MOST_BETWEEN_CHECKS: u64 = 50;

/// The default check spacing of theta's solve loop (theta-study's `pace`): after `iteration` iterations
/// the next check comes a quarter of them later, 10 to [`MOST_BETWEEN_CHECKS`].
pub fn spacing(iteration: u64) -> u64 {
    (iteration / 4).clamp(10, MOST_BETWEEN_CHECKS)
}

impl Settle {
    pub fn new(config: SettleConfig) -> Self {
        Settle { config, before: 0, snaps: vec![], last: None, since: None }
    }

    /// With nothing seen: of a game that has changed.
    pub fn anew(&self) -> Self {
        Settle::new(self.config).after(self.before)
    }

    /// Of a run that goes on after `before` iterations of others.
    pub fn after(self, before: u64) -> Self {
        Settle { before, ..self }
    }

    pub fn on(&self) -> bool {
        self.config.on
    }

    /// Records the tracked decisions' frequencies at the check after `iteration` iterations and returns the
    /// verdict. `spike`: the spike guard classed the check as a spike.
    pub fn record(&mut self, iteration: u64, freqs: Vec<Vec<f64>>, spike: bool) -> Verdict {
        let iteration = iteration.saturating_sub(self.before);
        let snap = Snapshot { iteration, freqs, spike };
        let usable_now = snap.usable();
        let shape = snap.shape();
        self.snaps.push(snap);
        let c = self.config;
        let series: Vec<&Snapshot> = self.snaps.iter().filter(|s| s.usable() && s.shape() == shape).collect();
        let movement_pp = if usable_now { window_band(&series, c.window, c.span, c.smooth) } else { None };
        let settled = c.on && usable_now && iteration >= c.min_iterations && movement_pp.is_some_and(|m| m <= c.band_pp);
        if settled {
            self.since.get_or_insert(iteration);
        } else {
            self.since = None;
        }
        let v = Verdict { iteration, settled, movement_pp };
        self.last = Some(v);
        v
    }

    /// Whether a loop that checks more often than [`spacing`] (Play's solves check every 10 iterations) should
    /// record a snapshot at `iteration`: the first check, then one at least [`spacing`] after the last. The window
    /// then covers the same share of the solve as in theta's own loop.
    pub fn due(&self, iteration: u64) -> bool {
        self.snaps.last().is_none_or(|s| iteration >= s.iteration + spacing(s.iteration))
    }

    /// Whether the loop may stop at its target now: settled at the latest check, or the check off.
    pub fn settled(&self) -> bool {
        !self.config.on || self.last.is_some_and(|v| v.settled)
    }

    /// Whether a loop may stop at its exploitability target now: always in the early policy (the target is the
    /// question asked), else only when [`Self::settled`].
    pub fn may_stop_at_target(&self) -> bool {
        self.config.early || self.settled()
    }

    /// The early stop: the check on in the early policy, settled at the latest check and `exploitability_pct` (now)
    /// at most the floor. Never true in the require policy or with the check off.
    pub fn stop_early(&self, exploitability_pct: f64) -> bool {
        let c = &self.config;
        c.on && c.early && exploitability_pct <= c.floor_pct && self.last.is_some_and(|v| v.settled)
    }

    pub fn last(&self) -> Option<Verdict> {
        self.last
    }

    pub fn snapshots(&self) -> &[Snapshot] {
        &self.snaps
    }

    pub fn report(&self) -> SettleReport {
        let last = self.last;
        SettleReport {
            config: self.config,
            settled: self.settled(),
            iteration: last.map_or(0, |v| v.iteration),
            movement_pp: last.and_then(|v| v.movement_pp),
            settled_since: self.since,
            snapshots: self.snaps.clone(),
        }
    }
}

/// How often a range takes each action of a decision: each action's share of `range` (one weight per hand) under `strategy`
/// (action-major: `strategy[a * hands + h]`). Empty when no hand of the range is there: that is no "0 %".
pub fn range_frequencies(strategy: &[f32], range: &[f32]) -> Vec<f64> {
    let hands = range.len();
    if hands == 0 || !strategy.len().is_multiple_of(hands) {
        return vec![];
    }
    frequencies(strategy.len() / hands, hands, |h| range[h] as f64, |action, h| strategy[action * hands + h] as f64)
}

/// [`range_frequencies`] of a strategy with a row per action.
pub fn range_frequencies_by_row(strategy: &[Vec<f64>], range: &[f64]) -> Vec<f64> {
    frequencies(strategy.len(), range.len(), |h| range[h], |action, h| strategy[action][h])
}

/// `weight(hand)` of the range, `played(action, hand)` of the strategy.
fn frequencies(actions: usize, hands: usize, weight: impl Fn(usize) -> f64, played: impl Fn(usize, usize) -> f64) -> Vec<f64> {
    let total: f64 = (0..hands).map(|h| weight(h).max(0.0)).sum();
    if !(total > 0.0) {
        return vec![];
    }
    let mut out = vec![0.0f64; actions];
    for h in 0..hands {
        let w = weight(h).max(0.0);
        if w == 0.0 {
            continue;
        }
        let row: f64 = (0..actions).map(|a| played(a, h).max(0.0)).sum();
        for (a, o) in out.iter_mut().enumerate() {
            // A hand with no strategy (all zero) plays uniformly, as the readers show it.
            let p = if row > 0.0 { played(a, h).max(0.0) / row } else { 1.0 / actions as f64 };
            *o += w * p;
        }
    }
    out.iter().map(|x| x / total).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(band: f64, window: usize, min: u64, smooth: usize) -> SettleConfig {
        SettleConfig { on: true, band_pp: band, window, span: 0.0, min_iterations: min, smooth, early: false, floor_pct: EARLY_FLOOR_PCT }
    }

    /// The default window: the last half of the solve (at least 3 checks). A drift that a count of checks late in a
    /// solve (50 iterations apart) would pass is caught; a steady frequency settles once half the solve is steady.
    #[test]
    fn the_last_half_of_the_solve() {
        let c = SettleConfig { min_iterations: 0, ..SettleConfig::default_for(false) };
        assert_eq!((c.window, c.span), (3, 0.5));
        let mut s = Settle::new(c);
        // A frequency drifting 1 point per 50 iterations: 3 checks 50 apart span 2 points, the last half more.
        let mut t = 0u64;
        let mut last = None;
        for i in 0..30u64 {
            t += spacing(t).max(if i == 0 { 10 } else { 0 });
            let f = 0.6 - 0.0002 * t as f64;
            last = Some(s.record(t, vec![vec![f, 1.0 - f]], false));
        }
        let v = last.unwrap();
        // At t, the window reaches back to t / 2 or before: at least 0.02 * t / 2 points.
        assert!(!v.settled && v.movement_pp.unwrap() >= 0.01 * v.iteration as f64, "{v:?}");
        // Too early for the span: no verdict until a check at or before half the iterations exists.
        let mut s = Settle::new(c);
        assert_eq!(s.record(10, vec![vec![0.5, 0.5]], false).movement_pp, None);
        assert_eq!(s.record(20, vec![vec![0.5, 0.5]], false).movement_pp, None);
        assert_eq!(s.record(30, vec![vec![0.5, 0.5]], false).movement_pp, Some(0.0));
    }

    /// A frequency converging as f* + c / t settles once the window's spread is under the band and the floor is
    /// passed; never before.
    #[test]
    fn a_converging_root_settles() {
        let mut s = Settle::new(cfg(2.0, 4, 100, 1));
        let mut first = None;
        for i in 1..=60u64 {
            let t = 10 * i;
            let f = 0.2 + 8.0 / t as f64; // 1.0 at t = 10 ... 0.213 at 600
            let v = s.record(t, vec![vec![f, 1.0 - f]], false);
            if v.settled && first.is_none() {
                first = Some(t);
            }
            if let Some(m) = v.movement_pp {
                assert_eq!(v.settled, t >= 100 && m <= 2.0, "{t} {m}");
            }
        }
        // Spread of the last 4 checks (30 iterations): 8 * (1/(t-30) - 1/t) * 100 <= 2 from t = 126.
        assert_eq!(first, Some(130));
        let first = first.unwrap();
        assert!(s.settled());
        let r = s.report();
        assert_eq!(r.settled_since, Some(first));
        assert_eq!(r.snapshots.len(), 60);
    }

    /// Off: always settled, nothing required.
    #[test]
    fn off_is_always_settled() {
        let mut s = Settle::new(SettleConfig::OFF);
        assert!(s.settled());
        let v = s.record(10, vec![vec![0.5, 0.5]], false);
        assert!(!v.settled && s.settled());
    }

    /// The floor: a flat series is not settled before `min_iterations`.
    #[test]
    fn the_iteration_floor() {
        let mut s = Settle::new(cfg(2.0, 3, 100, 1));
        for t in [10, 20, 30, 40, 50, 62, 77, 96] {
            assert!(!s.record(t, vec![vec![0.3, 0.7]], false).settled);
        }
        assert!(s.record(120, vec![vec![0.3, 0.7]], false).settled);
    }

    /// A slow drift that moves under the band between consecutive checks still fails the window's band.
    #[test]
    fn a_drift_is_not_settled() {
        let mut s = Settle::new(cfg(2.0, 4, 0, 1));
        for i in 1..=20u64 {
            let f = 0.5 - 0.009 * i as f64; // 0.9 points per check, 2.7 over the window
            let v = s.record(10 * i, vec![vec![f, 1.0 - f]], false);
            assert!(!v.settled);
            if i >= 4 {
                assert!((v.movement_pp.unwrap() - 2.7).abs() < 1e-9);
            }
        }
    }

    /// An oscillating last iterate: unsettled raw, settled after smoothing when its mean is steady; a spike is
    /// left out and the check that is one is never settled.
    #[test]
    fn smoothing_and_spikes() {
        let osc = |i: u64| 0.4 + if i % 2 == 0 { 0.03 } else { -0.03 };
        let mut raw = Settle::new(cfg(2.0, 4, 0, 1));
        let mut smooth = Settle::new(cfg(2.0, 4, 0, 2));
        for i in 1..=12u64 {
            let f = osc(i);
            let a = raw.record(10 * i, vec![vec![f, 1.0 - f]], false);
            let b = smooth.record(10 * i, vec![vec![f, 1.0 - f]], false);
            assert!(!a.settled);
            assert_eq!(b.settled, i >= 5, "{i} {:?}", b.movement_pp);
        }
        // A spike: that check is unsettled and left out; the next one is settled again.
        let v = smooth.record(130, vec![vec![0.95, 0.05]], true);
        assert!(!v.settled && v.movement_pp.is_none());
        assert!(smooth.record(140, vec![vec![osc(13), 1.0 - osc(13)]], false).settled);
        assert_eq!(smooth.report().settled_since, Some(140));
    }

    /// Two tracked decisions: the band is the larger of the two; a decision that is not there (empty) changes
    /// the shape and starts a new series.
    #[test]
    fn two_decisions_and_shapes() {
        let mut s = Settle::new(cfg(2.0, 3, 0, 1));
        for i in 1..=5u64 {
            let g = 0.1 + 0.02 * i as f64; // the second decision moves 2 points per check
            let v = s.record(10 * i, vec![vec![0.5, 0.5], vec![g, 1.0 - g]], false);
            assert!(!v.settled);
        }
        assert!((s.last().unwrap().movement_pp.unwrap() - 4.0).abs() < 1e-9);
        let v = s.record(60, vec![vec![0.5, 0.5], vec![]], false);
        assert_eq!(v.movement_pp, None);
        s.record(70, vec![vec![0.5, 0.5], vec![]], false);
        assert!(s.record(80, vec![vec![0.5, 0.5], vec![]], false).settled);
        // NaN frequencies are not usable.
        assert!(!s.record(90, vec![vec![f64::NAN, 0.5], vec![]], false).settled);
    }

    #[test]
    fn frequencies_of_a_range() {
        // Two hands, two actions: hand 0 (weight 1) bets 100 %, hand 1 (weight 3) bets 50 %.
        let st = [1.0f32, 0.5, 0.0, 0.5];
        let f = range_frequencies(&st, &[1.0, 3.0]);
        assert!((f[0] - 0.625).abs() < 1e-12 && (f[1] - 0.375).abs() < 1e-12, "{f:?}");
        // Unnormalised rows (strategy sums) are normalised per hand; an all-zero row is uniform.
        let f = range_frequencies(&[4.0, 0.0, 0.0, 0.0], &[1.0, 1.0]);
        assert!((f[0] - 0.75).abs() < 1e-12, "{f:?}");
        assert!(range_frequencies(&st, &[0.0, 0.0]).is_empty());
        let rows = [vec![1.0, 0.0], vec![0.0, 1.0]];
        assert_eq!(range_frequencies_by_row(&rows, &[3.0, 1.0]), vec![0.75, 0.25]);
        assert!(range_frequencies_by_row(&rows, &[0.0, 0.0]).is_empty(), "no hand there is no 0 %");
        assert!(range_frequencies(&[1.0, 0.0, 0.0], &[1.0, 1.0]).is_empty());
    }

    /// A loop checking every 10 iterations snapshots on theta's default spacing.
    #[test]
    fn snapshots_on_the_default_spacing() {
        let mut s = Settle::new(cfg(2.0, 4, 0, 1));
        let mut taken = vec![];
        for t in (10..=400).step_by(10) {
            if s.due(t) {
                s.record(t, vec![vec![0.5, 0.5]], false);
                taken.push(t);
            }
        }
        assert_eq!(taken, vec![10, 20, 30, 40, 50, 70, 90, 120, 150, 190, 240, 290, 340, 390]);
    }

    /// The early policy: settled under the floor stops; settled above the floor (the minimum accuracy) does not; the
    /// require policy and the check off never stop early; the early policy may always stop at its target.
    #[test]
    fn the_early_stop_and_its_floor() {
        let c = SettleConfig { early: true, floor_pct: 1.0, ..cfg(2.0, 3, 100, 1) };
        let mut s = Settle::new(c);
        assert!(s.may_stop_at_target() && !s.stop_early(0.1));
        for t in [40, 60, 80] {
            s.record(t, vec![vec![0.3, 0.7]], false);
        }
        // Flat but under min_iterations: not settled, no early stop.
        assert!(!s.stop_early(0.1));
        s.record(120, vec![vec![0.3, 0.7]], false);
        assert!(s.settled());
        assert!(s.stop_early(0.99) && s.stop_early(1.0));
        // Settled above the floor: the floor holds the solve.
        assert!(!s.stop_early(1.01) && !s.stop_early(f64::NAN));
        // A move out of the band: no longer settled, no early stop under the floor either.
        s.record(150, vec![vec![0.4, 0.6]], false);
        assert!(!s.stop_early(0.1) && s.may_stop_at_target());
        // The require policy: settled never stops early, the target needs settled.
        let mut r = Settle::new(cfg(2.0, 3, 0, 1));
        assert!(!r.may_stop_at_target());
        for t in [40, 60, 80, 120] {
            r.record(t, vec![vec![0.3, 0.7]], false);
        }
        assert!(r.settled() && r.may_stop_at_target() && !r.stop_early(0.0));
        // Off: nothing early, the target always.
        let off = Settle::new(SettleConfig { early: true, ..SettleConfig::OFF });
        assert!(!off.stop_early(0.0) && off.may_stop_at_target());
        // The defaults.
        let e = SettleConfig::early_for(true);
        assert!(e.on && e.early && e.band_pp == EARLY_BAND_PP && e.floor_pct == EARLY_FLOOR_PCT && e.smooth == LAST_ITERATE_SMOOTH);
        assert!(e.validate().is_ok());
        assert!(SettleConfig { floor_pct: 0.0, ..e }.validate().is_err());
    }

    #[test]
    fn validation() {
        assert!(SettleConfig::default_for(false).validate().is_ok());
        assert_eq!(SettleConfig::default_for(true).smooth, LAST_ITERATE_SMOOTH);
        assert!(cfg(0.0, 4, 0, 1).validate().is_err());
        assert!(cfg(2.0, 1, 0, 1).validate().is_err());
        assert!(cfg(2.0, 4, 0, 0).validate().is_err());
        assert!(cfg(f64::NAN, 4, 0, 1).validate().is_err());
    }
}
