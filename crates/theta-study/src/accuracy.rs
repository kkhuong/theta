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
        "description": "What the accuracy is held against (as postflop_solve's accuracy_of): \"largest gain\", every player's mistake, or \"mean gain\", the average of the two. Default: as the spot was solved last."})
}

/// `accuracy` of an operation that solves an open spot again.
pub fn schema_of_the_target_again() -> Value {
    json!({"type": "number", "description": "Solve until the mistakes (accuracy_of) are at most this % of the pot; it is the spot's target from then on. Default: what the spot was last solved to (0.05 stays 0.05); a spot that ran its iterations out: what it had reached. The answer's run says the target (target_exploitability_pct), where it is from (target_from) and whether it got there (converged)."})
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
    Some(format!("{why} before the target {} %{}", pct(target), words(&run[Rule::KEY])))
}

/// A target as people write it, in plain decimals: three of them, or two digits that count (the one a solve had reached has all its digits).
fn pct(x: f64) -> String {
    let places = if x > 0.0 { (1.0 - x.log10().floor()).max(3.0) as usize } else { 0 };
    let short = format!("{x:.places$}");
    if short.contains('.') { short.trim_end_matches('0').trim_end_matches('.').to_string() } else { short }
}

/// What a solve again went to and where that number was from (`target_from`, crate::spots::aim), and why it stopped before.
pub fn went_to(run: &Value) -> Vec<String> {
    if let Some(stays) = run["target_stays_pct"].as_f64() {
        return vec![format!("exact, as nothing was left to solve: the spot is solved again to {} %{}", pct(stays), words(&run[Rule::KEY]))];
    }
    let to = |t: f64| Some(format!("solved to {} %{}: {}", pct(t), words(&run[Rule::KEY]), run["target_from"].as_str()?));
    let target = run["target_exploitability_pct"].as_f64().filter(|t| *t > 0.0);
    target.and_then(to).into_iter().chain(not_reached(run)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_written_in_plain_decimals() {
        assert_eq!([0.5, 0.05, 0.0573, 0.0499302952, 0.42318, 3.5e-5, 1e-7, 20.0, 0.0].map(pct), ["0.5", "0.05", "0.057", "0.05", "0.423", "0.000035", "0.0000001", "20", "0"]);
    }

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
