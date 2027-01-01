//! The spike guard's arguments, JSON and text for the solve operations (`postflop_solve` and every operation that
//! runs its solve loop, `postflop_solve_multiway`). The detector and the policy are theta-postflop's
//! `convergence` module; this is only how a call sets them and how an answer shows them.

use crate::spots::Run;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_postflop::convergence::{AccuracyWarning, Check, Ending, GuardConfig, GuardReport};


/// Schema of the `spike_guard` argument.
pub fn schema() -> Value {
    json!({"type": "boolean",
           "description": "Spike guard (default: on for the last-iterate modes, low_memory and storage compact, off otherwise). Without strategy sums the answer is the last iterate, which can spike for a few checks; when max_iterations or time_limit arrives while the latest check is a spike (robust test on the recent checks), the solve goes on for spike_grace more (checks twice as often) and stops at the first check back near the recent best or at the target. If the grace runs out still spiking, it stops anyway and the answer carries accuracy_warning. A solve that meets no spike at a limit is unchanged. true turns it on for any mode, false off."})
}

/// Schema of the `spike_grace` argument.
pub fn grace_schema() -> Value {
    json!({"type": "number", "minimum": 0, "maximum": 10, "default": 0.25,
           "description": "With the spike guard: the extra iterations (and time) past a limit, as a share of max_iterations (and of time_limit). 0: detect and flag only."})
}

/// The guard's settings from a call's `spike_guard` / `spike_grace` (absent: the mode's default).
pub fn config(last_iterate: bool, on: Option<bool>, grace: Option<f64>) -> Result<GuardConfig, String> {
    GuardConfig::with(last_iterate, on, grace).map_err(String::from)
}

/// A check of a solve. (The number that stops the solve is one of the two.)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Checked {
    pub iteration: u64,
    /// The mean of the two gains and the larger, % of the pot.
    pub exploitability_pct: f64,
    pub largest_gain_pct: f64,
}

/// `gains`: of each check the mean and the larger.
pub fn checked(checks: &[Check], gains: &[[f64; 2]]) -> Vec<Checked> {
    checks.iter().zip(gains).map(|(c, [mean, largest])| Checked { iteration: c.iteration, exploitability_pct: *mean, largest_gain_pct: *largest }).collect()
}

/// The percentage `pct` of the check `at` (None: the last) as the mean of the gains, which a warning's and an extension's have always been, where the
/// solve stops by the larger.
fn as_mean(pct: f64, at: Option<u64>, checks: &[Check], gains: &[[f64; 2]]) -> f64 {
    let i = match at {
        Some(it) => checks.iter().rposition(|c| c.iteration == it),
        None => checks.len().checked_sub(1),
    };
    i.and_then(|i| gains.get(i)).map_or(pct, |[mean, _]| *mean)
}

/// What the guard did past a limit (`run.spike_guard`).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Extended {
    pub limit: String,
    pub at_iteration: u64,
    pub spike_pct: f64,
    pub best_pct: Option<f64>,
    pub best_iteration: Option<u64>,
    pub max_iterations: u64,
    pub max_seconds: Option<f64>,
    pub grace: f64,
    pub grace_iterations: u64,
    pub grace_seconds: f64,
    pub ending: Option<String>,
}

impl Extended {
    /// None: it did not extend the solve. `gains`: [`checked`]'s.
    pub fn of(r: &GuardReport, gains: &[[f64; 2]]) -> Option<Extended> {
        let e = r.extension?;
        Some(Extended {
            limit: e.limit.name().into(), at_iteration: e.at_iteration, spike_pct: as_mean(e.spike.pct, Some(e.at_iteration), &r.checks, gains),
            best_pct: e.best.map(|b| as_mean(b.pct, Some(b.iteration), &r.checks, gains)), best_iteration: e.best.map(|b| b.iteration), max_iterations: e.max_iterations,
            max_seconds: e.max_secs, grace: r.grace, grace_iterations: r.grace_iterations, grace_seconds: r.grace_secs, ending: r.ending.map(|x| x.name().into()),
        })
    }

    fn text(&self) -> String {
        let until = match self.ending.as_deref() {
            Some(e) if e == Ending::Target.name() => "the target",
            Some(e) if e == Ending::Cancelled.name() => "cancelled",
            _ => "back near the recent best",
        };
        format!("spike guard: {} at the {} limit (iteration {}), {} more iterations ({:.1} s) until {until}", pct(self.spike_pct), self.limit, self.at_iteration, self.grace_iterations, self.grace_seconds)
    }
}

/// `accuracy_warning`: the last iterate was still spiking when the grace ran out.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Spiking {
    pub kind: String,
    pub exploitability_pct: f64,
    pub best_exploitability_pct: f64,
    pub best_iteration: u64,
    pub limit: String,
    pub grace_iterations: u64,
    pub grace_seconds: f64,
}

impl Spiking {
    pub fn of(w: &AccuracyWarning, checks: &[Check], gains: &[[f64; 2]]) -> Spiking {
        Spiking {
            kind: w.kind.into(), exploitability_pct: as_mean(w.final_pct, None, checks, gains), best_exploitability_pct: as_mean(w.best_pct, Some(w.best_iteration), checks, gains),
            best_iteration: w.best_iteration, limit: w.limit.name().into(), grace_iterations: w.grace_iterations, grace_seconds: w.grace_secs,
        }
    }

    fn text(&self) -> String {
        format!(
            "accuracy warning: unstable solve, the last iterate was still spiking when the grace ran out: {} of the pot at the end, best {} at iteration {} ({} limit; grace {} iterations, {:.1} s); the answer may be unreliable",
            pct(self.exploitability_pct), pct(self.best_exploitability_pct), self.best_iteration, self.limit, self.grace_iterations, self.grace_seconds
        )
    }
}

/// Both for a multiway answer, whose checks have one number.
pub fn extension_json(r: &GuardReport) -> Option<Value> {
    Extended::of(r, &[]).map(|e| json!(e))
}

pub fn warning_json(w: &AccuracyWarning) -> Value {
    json!(Spiking::of(w, &[], &[]))
}

/// The lines a text answer adds for a run: the accuracy warning, or what the guard did past a limit; and why a storage without averages stopped above its
/// target. None when there is nothing to say.
pub fn run_text(run: &Run) -> Option<String> {
    let guard = run.accuracy_warning.as_ref().map(Spiking::text).or_else(|| run.spike_guard.as_ref().map(Extended::text));
    let lines: Vec<String> = guard.into_iter().chain(run.last_iterate_note.clone()).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// A solve in `storage`, which keeps no averages, stopped above its target; `out`: the storages that get nearer. 2-way and 3+ way.
pub fn last_iterate_text(storage: &str, out: &str) -> String {
    format!("stopped above its target: storage {storage} keeps no average strategy, and the last iterate it answers with goes up and down; storage {out} gets nearer")
}

/// "0.312%" under 1 %, "2.31%" above.
fn pct(x: f64) -> String {
    if x < 1.0 {
        format!("{x:.3}%")
    } else {
        format!("{x:.2}%")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::convergence::{Guard, Limit};

    #[test]
    fn json_and_text() {
        let mut g = Guard::new(config(true, None, None).unwrap(), 0.05);
        for i in 1..=20u64 {
            g.record(10 * i, if i >= 19 { 6.0 } else { 200.0 / (10 * i) as f64 });
        }
        assert!(g.extend(Limit::Iterations, 200, 2.0, 200, None));
        for i in 41..=50u64 {
            g.record(5 * i, 6.0);
        }
        let r = g.finish(250, 3.0, false);
        let gains: Vec<[f64; 2]> = r.checks.iter().map(|c| [c.pct, 2.0 * c.pct]).collect();
        let (warned, extended) = (r.warning.as_ref().map(|w| Spiking::of(w, &r.checks, &gains)), Extended::of(&r, &gains));
        let j = json!(warned);
        assert_eq!(j["kind"], "spike");
        assert_eq!(j["best_iteration"], 180);
        assert_eq!(j["grace_iterations"], 50);
        assert_eq!(j["limit"], "iterations");
        assert_eq!(json!(extended)["ending"], "grace_exhausted");
        let text = run_text(&Run { accuracy_warning: warned, spike_guard: extended.clone(), ..Run::default() }).unwrap();
        assert!(text.contains("6.00% of the pot at the end, best 1.11% at iteration 180"), "{text}");
        assert!(run_text(&Run { spike_guard: extended, ..Run::default() }).unwrap().starts_with("spike guard: 6.00% at the iterations limit (iteration 200), 50 more"));
        assert!(run_text(&Run::default()).is_none());
        assert_eq!(checked(&r.checks, &[[1.0, 2.0]; 30]).len(), 30);
    }
}
