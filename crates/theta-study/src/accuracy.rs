//! The setting `accuracy_of` in the schemas: which number the accuracy of a 2-way solve is held against (`theta_runtime::gains::Rule`).

use serde_json::{json, Value};
use theta_runtime::gains::Rule;

const WORDS: &str = "What the accuracy is held against in a 2-way pot (two players left in the hand, however many were dealt in). \"largest gain\": the solve stops when every player's mistake is within the accuracy \
    (what the player could still win by switching to the best response). \"mean gain\": it stops when the average of the two is, as every solve did until 2026-12-28: \
    fewer iterations, and one player's mistake can then be up to twice the accuracy. The answer always has both numbers (exploitability_pct is the average, worst_gain the largest). \
    Pio's own algorithms and its text commands stop by the average whatever is set here, as Pio does; pots with three and more players by the largest gain.";

/// Of an operation that solves a new spot.
pub fn schema() -> Value {
    json!({"type": "string", "enum": [Rule::Worst.name(), Rule::Average.name()], "default": Rule::default().name(), "description": WORDS})
}

/// Of an operation that solves an open spot again.
pub fn schema_again() -> Value {
    json!({"type": "string", "enum": [Rule::Worst.name(), Rule::Average.name()],
        "description": "What the accuracy is held against (as postflop_solve's accuracy_of): \"largest gain\", every player's mistake, or \"mean gain\", the average of the two. Default: as the spot was solved last (a file from before 2026-12-28: mean gain)."})
}

/// Of the postflop solves that value a preflop solve's flops (`postflop: realization`).
pub fn schema_of_flops() -> Value {
    json!({"type": "string", "enum": [Rule::Worst.name(), Rule::Average.name()], "default": Rule::default().name(),
        "description": "What target_pct is held against in each postflop solve for chips (as postflop_solve's accuracy_of): \"largest gain\", every player's mistake, or \"mean gain\", the average of the two. Under a tournament model (tournament) it is always the larger."})
}

/// " for each player" or " on average" behind a target or a number of `rule` (the app's: `ruleWords` in web/app/js/stoprule.js).
pub fn words(rule: &Value) -> &'static str {
    match rule.as_str() {
        Some(r) if r == Rule::Worst.name() => " for each player",
        Some(r) if r == Rule::Average.name() => " on average",
        _ => "",
    }
}

/// "iteration limit reached before the target 0.5 % for each player": a solve that ended above its target, from its `run`, so that no text reads as if it
/// had arrived. None where it did, and where nothing was to be reached (accuracy 0, no iterations).
pub fn not_reached(run: &Value) -> Option<String> {
    let target = run["target_exploitability_pct"].as_f64().filter(|t| *t > 0.0)?;
    if run["converged"] != false || run["iterations"].as_u64()? == 0 {
        return None;
    }
    let why = match run["stopped_by"].as_str() {
        _ if run["cancelled"] == true => "stopped",
        Some("settled") => "settled",
        Some("time") => "time limit reached",
        _ => "iteration limit reached",
    };
    Some(format!("{why} before the target {target} %{}", words(&run[Rule::KEY])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solve_above_its_target_says_so() {
        let run = |more: Value| {
            let mut r = json!({"target_exploitability_pct": 0.5, "converged": false, "iterations": 40, "accuracy_of": "largest gain", "cancelled": false});
            r.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            not_reached(&r)
        };
        assert_eq!(run(json!({})).unwrap(), "iteration limit reached before the target 0.5 % for each player");
        assert_eq!(run(json!({"accuracy_of": "mean gain", "stopped_by": "time"})).unwrap(), "time limit reached before the target 0.5 % on average");
        assert_eq!(run(json!({"cancelled": true})).unwrap(), "stopped before the target 0.5 % for each player");
        for arrived in [json!({"converged": true}), json!({"target_exploitability_pct": 0}), json!({"iterations": 0})] {
            assert_eq!(run(arrived), None);
        }
        assert_eq!(not_reached(&Value::Null), None);
    }
}
