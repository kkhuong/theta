//! The spike guard's arguments, JSON and text for the solve operations (`postflop_solve` and every operation that
//! runs its solve loop, `postflop_solve_multiway`). The detector and the policy are theta-postflop's
//! `convergence` module; this is only how a call sets them and how an answer shows them.

use serde_json::{json, Value};
use theta_postflop::convergence::{AccuracyWarning, Check, GuardConfig, GuardReport};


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
    GuardConfig::with(last_iterate, on, grace)
}

/// `spike_guard` / `spike_grace` of a JSON object of arguments (a spot's settings).
pub fn args_of(v: &Value) -> (Option<bool>, Option<f64>) {
    (v.get("spike_guard").and_then(Value::as_bool), v.get("spike_grace").and_then(Value::as_f64))
}

/// The checks: `[{"iteration", "exploitability_pct"}]`.
///
/// `gains`: of each check the mean of the two gains and the larger, % of the pot (the check's own number is the one of the two that stops the solve).
pub fn checks_json(checks: &[Check], gains: &[[f64; 2]]) -> Value {
    Value::Array(checks.iter().zip(gains).map(|(c, [mean, largest])| json!({"iteration": c.iteration, "exploitability_pct": mean, "largest_gain_pct": largest})).collect())
}

/// The percentages of a warning or an extension (`keys`: the number's name, the name of its iteration; no such name: the last check) as the mean of the
/// gains, which these fields have always been, where the solve stops by the larger.
pub fn as_means(v: &mut Value, keys: &[(&str, &str)], checks: &[Check], gains: &[[f64; 2]]) {
    for (number, at) in keys {
        let i = match v[*at].as_u64() {
            Some(it) => checks.iter().rposition(|c| c.iteration == it),
            None => checks.len().checked_sub(1),
        };
        if let (false, Some([mean, _])) = (v[*number].is_null(), i.and_then(|i| gains.get(i))) {
            v[*number] = json!(mean);
        }
    }
}

/// What the guard did past a limit (None: it did not extend the solve).
pub fn extension_json(r: &GuardReport) -> Option<Value> {
    let e = r.extension?;
    Some(json!({
        "limit": e.limit.name(),
        "at_iteration": e.at_iteration,
        "spike_pct": e.spike.pct,
        "best_pct": e.best.map(|b| b.pct),
        "best_iteration": e.best.map(|b| b.iteration),
        "max_iterations": e.max_iterations,
        "max_seconds": e.max_secs,
        "grace": r.grace,
        "grace_iterations": r.grace_iterations,
        "grace_seconds": r.grace_secs,
        "ending": r.ending.map(|x| x.name()),
    }))
}

/// The `accuracy_warning` object.
pub fn warning_json(w: &AccuracyWarning) -> Value {
    json!({
        "kind": w.kind,
        "exploitability_pct": w.final_pct,
        "best_exploitability_pct": w.best_pct,
        "best_iteration": w.best_iteration,
        "limit": w.limit.name(),
        "grace_iterations": w.grace_iterations,
        "grace_seconds": w.grace_secs,
    })
}

/// The lines a text answer adds for a run (`run` of a solve's JSON): the accuracy warning, or what the guard did past a limit; and why a
/// storage without averages stopped above its target (`run.last_iterate_note`). None when there is nothing to say.
pub fn run_text(run: &Value) -> Option<String> {
    let lines: Vec<String> = guard_text(run).into_iter().chain(run["last_iterate_note"].as_str().map(String::from)).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// A solve in `storage`, which keeps no averages, stopped above its target; `out`: the storages that get nearer. 2-way and 3+ way.
pub fn last_iterate_text(storage: &str, out: &str) -> String {
    format!("stopped above its target: storage {storage} keeps no average strategy, and the last iterate it answers with goes up and down; storage {out} gets nearer")
}

fn guard_text(run: &Value) -> Option<String> {
    let f = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    if let Some(w) = run.get("accuracy_warning").filter(|w| w.is_object()) {
        return Some(format!(
            "accuracy warning: unstable solve, the last iterate was still spiking when the grace ran out: {} of the pot at the end, best {} at iteration {} ({} limit; grace {} iterations, {:.1} s); the answer may be unreliable",
            pct(f(w, "exploitability_pct")), pct(f(w, "best_exploitability_pct")), w["best_iteration"], w["limit"].as_str().unwrap_or("?"),
            w["grace_iterations"], f(w, "grace_seconds")
        ));
    }
    let e = run.get("spike_guard").filter(|e| e.is_object())?;
    Some(format!(
        "spike guard: {} at the {} limit (iteration {}), {} more iterations ({:.1} s) until {}",
        pct(f(e, "spike_pct")), e["limit"].as_str().unwrap_or("?"), e["at_iteration"], e["grace_iterations"], f(e, "grace_seconds"),
        match e["ending"].as_str() {
            Some("target") => "the target",
            Some("cancelled") => "cancelled",
            _ => "back near the recent best",
        }
    ))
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
        let w = r.warning.unwrap();
        let j = warning_json(&w);
        assert_eq!(j["kind"], "spike");
        assert_eq!(j["best_iteration"], 180);
        assert_eq!(j["grace_iterations"], 50);
        assert_eq!(j["limit"], "iterations");
        let x = extension_json(&r).unwrap();
        assert_eq!(x["ending"], "grace_exhausted");
        let text = run_text(&json!({"accuracy_warning": j, "spike_guard": x})).unwrap();
        assert!(text.contains("6.00% of the pot at the end, best 1.11% at iteration 180"), "{text}");
        assert!(run_text(&json!({"spike_guard": x})).unwrap().starts_with("spike guard: 6.00% at the iterations limit (iteration 200), 50 more"));
        assert!(run_text(&json!({"checks": []})).is_none());
        assert_eq!(checks_json(&r.checks, &[[1.0, 2.0]; 30]).as_array().unwrap().len(), 30);
        assert_eq!(args_of(&json!({"spike_guard": false, "spike_grace": 0.5})), (Some(false), Some(0.5)));
    }
}
