//! The settled-root check's argument, JSON and text for the solve operations (`postflop_solve`, and
//! `postflop_report`, which turns it on for every flop). The check itself is theta-postflop's `settle` module;
//! this is only how a call sets it and how an answer shows it.

use serde_json::{json, Value};
use theta_postflop::settle::{SettleConfig, SettleReport, DEFAULT_BAND_PP, DEFAULT_MIN_ITERATIONS, DEFAULT_SPAN, DEFAULT_WINDOW};

/// The decisions the check tracks: the root and the in-position player's first decision after a check.
pub const DECISIONS: [&str; 2] = ["r:0", "r:0:c"];

/// Schema of the `settle` argument.
pub fn schema() -> Value {
    json!({"type": ["boolean", "object"], "default": false, "additionalProperties": false,
           "description": format!("Settled-root check (default off; postflop_report turns it on). true: the solve stops at its accuracy target only when the first decisions' frequencies have also settled: at the root and at the in-position player's first decision after a check, every action's share of the range stayed within band_pp percentage points over the last half of the solve (span; at least `checks` exploitability checks), after at least min_iterations iterations (the last-iterate modes, low_memory and storage compact, average `smooth` checks first; a check the spike guard calls a spike does not count). Otherwise it keeps going up to max_iterations / time_limit; one that stops there unsettled carries settle_warning. run.settle has the verdict and every check's frequencies. An object sets the thresholds (defaults band_pp {DEFAULT_BAND_PP}, checks {DEFAULT_WINDOW}, span {DEFAULT_SPAN}, min_iterations {DEFAULT_MIN_ITERATIONS}, smooth 1, or 3 for the last-iterate modes)."),
           "properties": {"band_pp": {"type": "number", "description": "Band, percentage points of the range."},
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
        Some(Value::Object(m)) => {
            let mut c = SettleConfig::default_for(last_iterate);
            for (k, v) in m {
                let bad = || format!("settle.{k}: {v} is not a valid value");
                match k.as_str() {
                    "band_pp" => c.band_pp = v.as_f64().ok_or_else(bad)?,
                    "checks" => c.window = v.as_u64().ok_or_else(bad)? as usize,
                    "min_iterations" => c.min_iterations = v.as_u64().ok_or_else(bad)?,
                    "smooth" => c.smooth = v.as_u64().ok_or_else(bad)? as usize,
                    "span" => c.span = v.as_f64().ok_or_else(bad)?,
                    _ => return Err(format!("settle: unknown setting \"{k}\" (band_pp, checks, span, min_iterations, smooth)")),
                }
            }
            c
        }
        Some(other) => return Err(format!("settle: true, false or an object of thresholds, not {other}")),
    };
    c.validate()?;
    Ok(c)
}

/// `settle` of a JSON object of arguments (a spot's settings).
pub fn arg_of(v: &Value) -> Option<Value> {
    v.get("settle").filter(|x| !x.is_null()).cloned()
}

fn r5(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1e5).round() / 1e5)
    } else {
        Value::Null
    }
}

/// `run.settle`: the verdict, the thresholds, the tracked decisions and every check's frequencies.
/// `target_iteration`: the first check at the accuracy target (None: never).
pub fn run_json(r: &SettleReport, decisions: &[String], target_iteration: Option<u64>) -> Value {
    let c = r.config;
    json!({
        "settled": r.settled,
        "movement_pp": r.movement_pp.map_or(Value::Null, r5),
        "band_pp": c.band_pp, "checks": c.window, "span": c.span, "min_iterations": c.min_iterations, "smooth": c.smooth,
        "decisions": decisions,
        "settled_since": r.settled_since,
        "target_iteration": target_iteration,
        "history": r.snapshots.iter().map(|s| {
            let mut h = json!({"iteration": s.iteration,
                               "frequencies": s.freqs.iter().map(|d| d.iter().map(|&x| r5(x)).collect::<Vec<_>>()).collect::<Vec<_>>()});
            if s.spike {
                h["spike"] = json!(true);
            }
            h
        }).collect::<Vec<_>>(),
    })
}

/// The `settle_warning` of an answer that stopped at a limit unsettled (None: settled, or the check off).
/// `limit`: "iterations" or "time".
pub fn warning_json(r: &SettleReport, limit: &str) -> Option<Value> {
    if !r.config.on || r.settled {
        return None;
    }
    Some(json!({
        "kind": "unsettled",
        "movement_pp": r.movement_pp.map_or(Value::Null, r5),
        "band_pp": r.config.band_pp,
        "span": r.config.span,
        "iterations": r.iteration,
        "limit": limit,
    }))
}

/// The line a text answer adds: the warning, or nothing.
pub fn run_text(answer: &Value) -> Option<String> {
    let w = answer.get("settle_warning").filter(|w| w.is_object())?;
    let moved = match w["movement_pp"].as_f64() {
        Some(m) => format!("still moved {m:.1} points over the last half of the solve (band {})", w["band_pp"].as_f64().unwrap_or(f64::NAN)),
        None => "had too few checks to judge".to_string(),
    };
    Some(format!(
        "unsettled: the first decisions' frequencies {moved} when the {} limit stopped the solve at iteration {}; the answer may not be final",
        w["limit"].as_str().unwrap_or("?"),
        w["iterations"]
    ))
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
        assert_eq!(arg_of(&json!({"settle": true})), Some(json!(true)));
        assert_eq!(arg_of(&json!({})), None);
    }

    #[test]
    fn json_and_text() {
        let mut s = Settle::new(config(Some(&json!({"band_pp": 2, "checks": 2, "span": 0, "min_iterations": 0})), false).unwrap());
        s.record(10, vec![vec![0.5, 0.5]], false);
        s.record(20, vec![vec![0.45, 0.55]], false);
        let r = s.report();
        let j = run_json(&r, &["r:0".to_string()], Some(20));
        assert_eq!(j["settled"], false);
        assert_eq!(j["movement_pp"], 5.0);
        assert_eq!(j["history"][1]["frequencies"][0][0], 0.45);
        assert_eq!(j["target_iteration"], 20);
        let w = warning_json(&r, "iterations").unwrap();
        assert_eq!((w["kind"].as_str(), w["iterations"].as_u64()), (Some("unsettled"), Some(20)));
        let text = run_text(&json!({"settle_warning": w})).unwrap();
        assert!(text.starts_with("unsettled: the first decisions' frequencies still moved 5.0 points over the last half of the solve (band 2)"), "{text}");
        s.record(30, vec![vec![0.45, 0.55]], false);
        assert!(warning_json(&s.report(), "iterations").is_none());
        assert!(run_text(&json!({})).is_none());
    }
}
