//! The settled-root check's argument, JSON and text for the solve operations (`postflop_solve`, and
//! `postflop_report`, which turns it on for every flop; the app's Sims solves pass `"early"`). The check itself is
//! theta-postflop's `settle` module; this is only how a call sets it and how an answer shows it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_postflop::convergence::Limit;
use theta_postflop::settle::{SettleConfig, SettleReport, DEFAULT_BAND_PP, DEFAULT_MIN_ITERATIONS, DEFAULT_SPAN, DEFAULT_WINDOW, EARLY_BAND_PP, EARLY_FLOOR_PCT};

/// The decisions the check tracks: the root and the in-position player's first decision after a check. The early
/// policy tracks these and the decisions one step after each of them (the answers to a bet; spots::settled).
pub const DECISIONS: [&str; 2] = ["r:0", "r:0:c"];

/// Schema of the `settle` argument.
pub fn schema() -> Value {
    json!({"type": ["boolean", "string", "object"], "default": false, "additionalProperties": false,
           "description": format!("Settled-root check (default off; postflop_report turns it on). true: the solve stops at its accuracy target only when the first decisions' frequencies have also settled: at the root and at the in-position player's first decision after a check, every action's share of the range stayed within band_pp percentage points over the last half of the solve (span; at least `checks` exploitability checks), after at least min_iterations iterations (the last-iterate modes, low_memory and storage compact, average `smooth` checks first; a check the spike guard calls a spike does not count). Otherwise it keeps going up to max_iterations / time_limit; one that stops there unsettled carries settle_warning. \"early\" (the app's Sims solves): the solve stops at its accuracy target as without the check, or earlier, at the first check where the street's first decisions (the root, its decision children and those of the in-position player's first decision after a check) are settled with band_pp {EARLY_BAND_PP} and exploitability is at most floor_pct ({EARLY_FLOOR_PCT} % of the pot, never above it); run.stopped_by says \"settled\" or \"target\". run.settle has the verdict and every check's frequencies. An object sets the thresholds (defaults band_pp {DEFAULT_BAND_PP}, checks {DEFAULT_WINDOW}, span {DEFAULT_SPAN}, min_iterations {DEFAULT_MIN_ITERATIONS}, smooth 1, or 3 for the last-iterate modes; with early true band_pp {EARLY_BAND_PP} and floor_pct {EARLY_FLOOR_PCT})."),
           "properties": {"early": {"type": "boolean", "description": "The early stop (as \"early\")."},
                          "floor_pct": {"type": "number", "description": "Early stop: never stop early above this exploitability, % of the pot (above 0, at most 100)."},
                          "band_pp": {"type": "number", "description": "Band, percentage points of the range."},
                          "checks": {"type": "integer", "description": "Checks in the window at least (2 to 50)."},
                          "span": {"type": "number", "description": "The window covers at least this share of the iterations so far (0 to 0.9; 0: exactly the last `checks` checks)."},
                          "min_iterations": {"type": "integer", "description": "No solve is settled before this many iterations."},
                          "smooth": {"type": "integer", "description": "Average this many checks before the band test (1: none)."}}})
}

/// The check's settings from a call's `settle` (absent or false: off; true: the defaults; an object: on with its
/// thresholds) for a solve whose answer is the last iterate or not.
pub fn config(arg: Option<&Value>, last_iterate: bool) -> Result<SettleConfig, String> {
    let c = match arg {
        None | Some(Value::Null) | Some(Value::Bool(false)) => return Ok(SettleConfig::OFF),
        Some(Value::Bool(true)) => SettleConfig::default_for(last_iterate),
        Some(Value::String(s)) if s == "early" => SettleConfig::early_for(last_iterate),
        Some(Value::Object(m)) => {
            let early = match m.get("early") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(v) => return Err(format!("settle.early: {v} is not true or false")),
            };
            let mut c = if early { SettleConfig::early_for(last_iterate) } else { SettleConfig::default_for(last_iterate) };
            for (k, v) in m {
                let bad = || format!("settle.{k}: {v} is not a valid value");
                match k.as_str() {
                    "early" => {}
                    "floor_pct" if early => c.floor_pct = v.as_f64().ok_or_else(bad)?,
                    "floor_pct" => return Err("settle.floor_pct: only with early true (the early stop's floor)".into()),
                    "band_pp" => c.band_pp = v.as_f64().ok_or_else(bad)?,
                    "checks" => c.window = v.as_u64().ok_or_else(bad)? as usize,
                    "min_iterations" => c.min_iterations = v.as_u64().ok_or_else(bad)?,
                    "smooth" => c.smooth = v.as_u64().ok_or_else(bad)? as usize,
                    "span" => c.span = v.as_f64().ok_or_else(bad)?,
                    _ => return Err(format!("settle: unknown setting \"{k}\" (early, floor_pct, band_pp, checks, span, min_iterations, smooth)")),
                }
            }
            c
        }
        Some(other) => return Err(format!("settle: true, false, \"early\" or an object of thresholds, not {other}")),
    };
    c.validate()?;
    Ok(c)
}

fn r5(x: f64) -> Option<f64> {
    x.is_finite().then(|| (x * 1e5).round() / 1e5)
}

/// `run.settle`: the verdict, the thresholds, the tracked decisions and every check's frequencies.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Verdict {
    pub settled: bool,
    pub movement_pp: Option<f64>,
    pub band_pp: f64,
    pub checks: usize,
    pub span: f64,
    pub min_iterations: u64,
    pub smooth: usize,
    pub decisions: Vec<String>,
    pub settled_since: Option<u64>,
    /// The first check at the accuracy target (None: never).
    pub target_iteration: Option<u64>,
    pub history: Vec<Frequencies>,
    /// Of the early policy: these three. `stopped_early`: the solve stopped settled before its target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub early: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floor_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_early: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Frequencies {
    pub iteration: u64,
    /// Of each tracked decision, of each action.
    pub frequencies: Vec<Vec<Option<f64>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spike: Option<bool>,
}

impl Verdict {
    pub fn of(r: &SettleReport, decisions: Vec<String>, target_iteration: Option<u64>, stopped_early: bool) -> Verdict {
        let c = r.config;
        let history = r.snapshots.iter().map(|s| Frequencies {
            iteration: s.iteration, frequencies: s.freqs.iter().map(|d| d.iter().map(|&x| r5(x)).collect()).collect(), spike: s.spike.then_some(true),
        });
        Verdict {
            settled: r.settled, movement_pp: r.movement_pp.and_then(r5), band_pp: c.band_pp, checks: c.window, span: c.span, min_iterations: c.min_iterations, smooth: c.smooth, decisions,
            settled_since: r.settled_since, target_iteration, history: history.collect(),
            early: c.early.then_some(true), floor_pct: c.early.then_some(c.floor_pct), stopped_early: c.early.then_some(stopped_early),
        }
    }
}

/// The `settle_warning` of an answer that stopped at a limit unsettled.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Unsettled {
    pub kind: String,
    pub movement_pp: Option<f64>,
    pub band_pp: f64,
    pub span: f64,
    pub iterations: u64,
    /// "iterations" or "time".
    pub limit: String,
}

impl Unsettled {
    /// None: settled, or the check off.
    pub fn of(r: &SettleReport, limit: Limit) -> Option<Unsettled> {
        (r.config.on && !r.settled).then(|| Unsettled {
            kind: "unsettled".into(), movement_pp: r.movement_pp.and_then(r5), band_pp: r.config.band_pp, span: r.config.span, iterations: r.iteration, limit: limit.name().into(),
        })
    }

    /// The line a text answer adds.
    pub fn text(&self) -> String {
        let moved = match self.movement_pp {
            Some(m) => format!("still moved {m:.1} points over the last half of the solve (band {})", self.band_pp),
            None => "had too few checks to judge".to_string(),
        };
        format!("unsettled: the first decisions' frequencies {moved} when the {} limit stopped the solve at iteration {}; the answer may not be final", self.limit, self.iterations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::settle::Settle;

    #[test]
    fn arguments() {
        assert!(!config(None, false).unwrap().on);
        assert!(!config(Some(&json!(false)), true).unwrap().on);
        let c = config(Some(&json!(true)), true).unwrap();
        assert!(c.on && c.smooth == 3);
        let c = config(Some(&json!({"band_pp": 1.5, "checks": 3, "min_iterations": 40})), false).unwrap();
        assert_eq!((c.band_pp, c.window, c.min_iterations, c.smooth), (1.5, 3, 40, 1));
        assert!(config(Some(&json!({"band": 1})), false).is_err());
        assert!(config(Some(&json!({"checks": 1})), false).is_err());
        assert!(config(Some(&json!("yes")), false).is_err());
        // The early stop: "early", or an object with early: true (its band unless given), floor_pct.
        let e = config(Some(&json!("early")), false).unwrap();
        assert!(e.on && e.early && e.band_pp == EARLY_BAND_PP && e.floor_pct == EARLY_FLOOR_PCT);
        let e = config(Some(&json!({"early": true, "floor_pct": 0.8})), true).unwrap();
        assert!(e.early && e.band_pp == EARLY_BAND_PP && e.floor_pct == 0.8 && e.smooth == 3);
        assert!(!config(Some(&json!({"band_pp": 3})), false).unwrap().early);
        assert!(config(Some(&json!({"early": true, "floor_pct": 0})), false).is_err());
        assert!(config(Some(&json!("late")), false).is_err());
    }

    #[test]
    fn json_and_text() {
        let mut s = Settle::new(config(Some(&json!({"band_pp": 2, "checks": 2, "span": 0, "min_iterations": 0})), false).unwrap());
        s.record(10, vec![vec![0.5, 0.5]], false);
        s.record(20, vec![vec![0.45, 0.55]], false);
        let r = s.report();
        let j = json!(Verdict::of(&r, vec!["r:0".to_string()], Some(20), false));
        assert!(j.get("early").is_none());
        assert_eq!(j["settled"], false);
        assert_eq!(j["movement_pp"], 5.0);
        assert_eq!(j["history"][1]["frequencies"][0][0], 0.45);
        assert_eq!(j["target_iteration"], 20);
        let w = Unsettled::of(&r, Limit::Iterations).unwrap();
        assert_eq!((w.kind.as_str(), w.iterations), ("unsettled", 20));
        let text = w.text();
        assert!(text.starts_with("unsettled: the first decisions' frequencies still moved 5.0 points over the last half of the solve (band 2)"), "{text}");
        s.record(30, vec![vec![0.45, 0.55]], false);
        assert!(Unsettled::of(&s.report(), Limit::Iterations).is_none());
    }
}
