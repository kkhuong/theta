//! When a solve measures its exploitability (a *check*).
//!
//! A check never changes the solve, but it is a full best-response walk (on a GPU solve also a copy of the rows back
//! to the CPU), and a solve learns that it reached its target only from a check. The plain spacing
//! ([`crate::settle::spacing`]: a quarter of the iterations done, 10 to 50) spends most of its checks far from the
//! target, where none of them can end the solve.
//!
//! [`CheckPlan`] keeps the plain spacing as a grid (the loop still iterates in the same chunks) and leaves out grid
//! points that cannot be the last check: CFR's exploitability falls roughly as a power of the iteration count, so
//! the Theil–Sen line ([`crate::convergence::theil_sen`]) through the recent checks on a log-log scale says about
//! when the target will be met, and the next check goes part of the way there ([`REACH`]), never more than
//! [`STRETCH`] x the iterations done nor [`MOST_STEPS`] grid steps ahead. With no usable trend (too few checks, a
//! slope flatter than [`FLATTEST`], a rise) every grid point is a check, as before.
//!
//! Accuracy: a solve still stops only at a check that meets its target, and every check is a grid point the plain
//! spacing would also have checked, so a solve never stops earlier than with the plain spacing; it stops at the
//! same grid point, or a later one when the trend promised more time than the solve needed.
//!
//! Idea from GTOpen 1.64.1 (PR #283, `check_plan.rs`, Apache-2.0; github.com/MatthewPDingle/GTOpen): keep the grid,
//! predict the target's iteration from the log-log trend, skip to most of the way there. Re-implemented in theta's
//! own terms (Theil–Sen over the recent checks, anchored at the latest; theta's grid; the loop's limits and the
//! spike guard force checks); no code was copied (results/check_timing_2026-12-22).
//!
//! `THETA_CHECK_TIMING=fixed` forces the plain spacing (A/B, goldens); `predict` (the default) the plan. A caller
//! that gives its own `check_every` always gets that fixed spacing.
//!
//! The plan reads only iterations and exploitability, never the clock: the same solve checks at the same iterations
//! on every machine. Safe code only.

use crate::convergence::{theil_sen, Check};
// `ln` / `exp` pinned (jmath, fdlibm): the same check iterations on every OS.
use theta_runtime::jmath::{exp, ln};

/// Share of the way to the predicted target iteration the next check goes. REACH, STRETCH and MOST_STEPS were chosen
/// on the recorded checks of nine flop solves (results/settled_root_2026-12-18/traces, targets 0.5 to 0.05 %): 38 %
/// fewer checks, every solve stopping at the same iteration; a REACH of 0.65 already stopped one later.
pub const REACH: f64 = 0.55;
/// The next check at most this share of the iterations done further on ...
pub const STRETCH: f64 = 1.0;
/// ... and at most this many grid steps (the plain spacing) further on.
pub const MOST_STEPS: u64 = 6;
/// A slope of ln exploitability on ln iteration flatter than this (a plateau, a rise) gives no prediction.
pub const FLATTEST: f64 = -0.25;
/// Checks the trend needs.
pub const MIN_CHECKS: usize = 3;
/// The trend's checks: the latest and those at or after this share of its iteration (at least [`MIN_CHECKS`]).
pub const WINDOW: f64 = 0.4;

/// Which check timing a solve uses.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckTiming {
    /// Every grid point is a check (the plain spacing, as before 2026-12-22).
    Fixed,
    /// [`CheckPlan`] leaves out grid points before the predicted target.
    Predict,
}

impl CheckTiming {
    /// `THETA_CHECK_TIMING`: `fixed` or `predict` (unset, empty: predict). Anything else is an error.
    pub fn from_env() -> Result<Self, String> {
        Self::parse(std::env::var("THETA_CHECK_TIMING").ok().as_deref())
    }

    pub fn parse(v: Option<&str>) -> Result<Self, String> {
        match v.map(str::trim) {
            None | Some("") => Ok(CheckTiming::Predict),
            Some(s) if s.eq_ignore_ascii_case("predict") => Ok(CheckTiming::Predict),
            Some(s) if s.eq_ignore_ascii_case("fixed") => Ok(CheckTiming::Fixed),
            Some(s) => Err(format!("THETA_CHECK_TIMING={s}: fixed (the plain spacing) or predict (the default)")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CheckTiming::Fixed => "fixed",
            CheckTiming::Predict => "predict",
        }
    }
}

/// The check plan of one solve loop. The loop iterates in the grid's chunks; at the end of each chunk it asks
/// [`CheckPlan::due`] (and checks anyway at its limits, on a cancel, while the spike guard extends); after every
/// check it calls [`CheckPlan::measured`].
#[derive(Clone, Debug)]
pub struct CheckPlan {
    pub timing: CheckTiming,
    target_pct: f64,
    /// The planned check: the last grid point at or before it is checked (None: every grid point).
    next: Option<u64>,
}

impl CheckPlan {
    pub fn new(timing: CheckTiming, target_pct: f64) -> Self {
        CheckPlan { timing, target_pct, next: None }
    }

    /// Whether the grid point `done` is a check, `next_grid` being the grid point after it.
    pub fn due(&self, done: u64, next_grid: u64) -> bool {
        self.next.is_none_or(|n| done >= n || next_grid > n)
    }

    /// The planned check (None: every grid point), for tests and reports.
    pub fn planned(&self) -> Option<u64> {
        self.next
    }

    /// Every grid point is a check until the next [`CheckPlan::measured`] (the loop's dense stretches: near a limit
    /// with the spike guard on).
    pub fn dense(&mut self) {
        self.next = None;
    }

    /// Plans the next check after a check: `checks` the loop's checks so far (the latest last; iterations in the
    /// loop's count, % of the pot), `step` the grid step after the latest (the plain spacing there).
    pub fn measured(&mut self, checks: &[Check], step: u64) {
        self.next = match self.timing {
            CheckTiming::Fixed => None,
            CheckTiming::Predict => plan_next(checks, self.target_pct, step),
        };
    }
}

/// The iteration the trend through `checks` reaches `target_pct` (module docs), or None without a usable trend.
pub fn predict(checks: &[Check], target_pct: f64) -> Option<f64> {
    let last = *checks.last()?;
    if !(target_pct > 0.0 && last.pct.is_finite() && last.pct > target_pct && last.iteration > 0) {
        return None;
    }
    let from = WINDOW * last.iteration as f64;
    let usable = |c: &&Check| c.iteration > 0 && c.pct.is_finite() && c.pct > 0.0;
    let mut pts: Vec<(f64, f64)> = checks.iter().rev().filter(usable).enumerate().take_while(|(i, c)| *i < MIN_CHECKS || c.iteration as f64 >= from).map(|(_, c)| (ln(c.iteration as f64), ln(c.pct))).collect();
    if pts.len() < MIN_CHECKS {
        return None;
    }
    pts.reverse();
    let (b, _) = theil_sen(&pts)?;
    if !(b.is_finite() && b <= FLATTEST) {
        return None;
    }
    // Anchored at the latest check: t* = t (target / pct)^(1 / b).
    let t = last.iteration as f64 * exp(ln(target_pct / last.pct) / b);
    t.is_finite().then_some(t)
}

/// The next planned check after the latest of `checks` (None: every grid point).
pub fn plan_next(checks: &[Check], target_pct: f64, step: u64) -> Option<u64> {
    let done = checks.last()?.iteration;
    let expected = predict(checks, target_pct)?;
    let step = step.max(1);
    let far = ((STRETCH * done as f64) as u64).min(MOST_STEPS * step);
    let ahead = (REACH * (expected - done as f64)).max(0.0).min(far as f64) as u64;
    // Less than two grid steps: no grid point would be left out.
    (ahead >= 2 * step).then(|| done + ahead)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settle::spacing;

    /// Replays a loop on the plain grid (from 0, a quarter of the iterations, 10 to 50) with checks where `plan`
    /// says, on the exploitability series `pct(t)`: (checks, the stopping iteration).
    fn replay(timing: CheckTiming, pct: impl Fn(u64) -> f64, target: f64, cap: u64) -> (Vec<u64>, u64) {
        let mut plan = CheckPlan::new(timing, target);
        let mut checks: Vec<Check> = vec![];
        let mut done = 0;
        while done < cap {
            done += spacing(done).min(cap - done);
            let next_grid = done + spacing(done);
            if done < cap && !plan.due(done, next_grid) {
                continue;
            }
            let p = pct(done);
            checks.push(Check { iteration: done, pct: p });
            if p <= target {
                break;
            }
            plan.measured(&checks, spacing(done));
        }
        (checks.iter().map(|c| c.iteration).collect(), done)
    }

    #[test]
    fn parses_the_env_value() {
        assert_eq!(CheckTiming::parse(None), Ok(CheckTiming::Predict));
        assert_eq!(CheckTiming::parse(Some("")), Ok(CheckTiming::Predict));
        assert_eq!(CheckTiming::parse(Some("Fixed")), Ok(CheckTiming::Fixed));
        assert_eq!(CheckTiming::parse(Some("predict")), Ok(CheckTiming::Predict));
        assert!(CheckTiming::parse(Some("sometimes")).is_err());
    }

    /// A power law is predicted where it reaches the target.
    #[test]
    fn predicts_a_power_law() {
        let f = |t: u64| 300.0 * (t as f64).powf(-1.2);
        let checks: Vec<Check> = [100, 150, 200, 250].iter().map(|&t| Check { iteration: t, pct: f(t) }).collect();
        let want = (300.0f64 / 0.05).powf(1.0 / 1.2);
        let got = predict(&checks, 0.05).unwrap();
        assert!((got / want - 1.0).abs() < 1e-6, "{got} {want}");
        // Flat, rising, too few, at the target: none.
        let flat: Vec<Check> = (1..=5).map(|i| Check { iteration: 100 * i, pct: 1.0 + 0.01 * i as f64 }).collect();
        assert_eq!(predict(&flat, 0.1), None);
        assert_eq!(predict(&checks[..2], 0.05), None);
        assert_eq!(predict(&checks, 1.0), None);
        assert_eq!(predict(&checks, 0.0), None);
    }

    /// The plan stops at the same iteration as the plain spacing on power laws of several slopes, a curve whose
    /// slope flattens (CFR's usual shape) and one that steepens, with fewer checks; never earlier.
    #[test]
    fn same_stop_with_fewer_checks() {
        type Curve = Box<dyn Fn(u64) -> f64>;
        let curves: Vec<(&str, Curve)> = vec![
            ("t^-1", Box::new(|t| 100.0 / t as f64)),
            ("t^-0.7", Box::new(|t| 40.0 * (t as f64).powf(-0.7))),
            ("t^-1.6", Box::new(|t| 900.0 * (t as f64).powf(-1.6))),
            ("flattening", Box::new(|t| 50.0 / t as f64 + 2.0 * (t as f64).powf(-0.5))),
            ("steepening", Box::new(|t| 20.0 * (t as f64).powf(-0.6) * (-(t as f64) / 3000.0).exp())),
        ];
        for (name, f) in &curves {
            for target in [0.5, 0.22, 0.05] {
                let (fixed, stop) = replay(CheckTiming::Fixed, f, target, 5000);
                let (pred, stop2) = replay(CheckTiming::Predict, f, target, 5000);
                assert!(stop2 >= stop, "{name} {target}: {stop2} < {stop}");
                // Every check is a grid point the plain spacing checks (or the limit).
                let grid: Vec<u64> = std::iter::successors(Some(0u64), |&d| Some(d + spacing(d))).skip(1).take_while(|&d| d <= 5000).collect();
                assert!(pred.iter().all(|c| grid.contains(c) || *c == 5000), "{name}: {pred:?}");
                if stop < 5000 {
                    assert!(pred.len() <= fixed.len(), "{name} {target}: {} > {}", pred.len(), fixed.len());
                    // Smooth curves: the same stop (at most one grid step later on the steepening one).
                    assert!(stop2 <= stop + spacing(stop), "{name} {target}: {stop2} vs {stop}");
                }
                if stop > 400 {
                    assert!(pred.len() * 3 <= fixed.len() * 2, "{name} {target}: {} vs {} checks", pred.len(), fixed.len());
                }
            }
        }
    }

    /// Fixed timing checks every grid point; a noisy plateau and a rise give no prediction (every grid point).
    #[test]
    fn fixed_and_plateau_check_every_grid_point() {
        let mut plan = CheckPlan::new(CheckTiming::Fixed, 0.05);
        let checks: Vec<Check> = [100, 150, 200].iter().map(|&t| Check { iteration: t, pct: 100.0 / t as f64 }).collect();
        plan.measured(&checks, 50);
        assert!(plan.due(250, 300) && plan.planned().is_none());
        let mut plan = CheckPlan::new(CheckTiming::Predict, 0.05);
        let plateau: Vec<Check> = (1..=8).map(|i| Check { iteration: 50 * i, pct: 0.3 + 0.05 * (i % 2) as f64 }).collect();
        plan.measured(&plateau, 50);
        assert!(plan.planned().is_none());
        // The prediction caps: at most STRETCH x done and MOST_STEPS steps (here 200 on from 200: 0.55 x 1800 more).
        plan.measured(&checks, 50);
        assert_eq!(plan.planned(), Some(400));
        assert!(!plan.due(250, 300) && !plan.due(350, 400) && plan.due(350, 401) && plan.due(400, 450));
        plan.dense();
        assert!(plan.due(250, 300));
    }
}
