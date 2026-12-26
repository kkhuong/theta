//! The amounts of chips of a call, and the units they are counted in where a bet's step is a third of a chip.

use super::{num, nums};
use serde_json::Value;
use theta_preflop::grain::Grain;

/// Whether `x` is a whole number, but for a double's own error.
pub(super) fn whole(x: f64) -> bool {
    (x - x.round()).abs() <= 1e-9 * x.abs().max(1.0)
}

/// How many parts a unit of `grain` is cut into for the steps of the bets to be whole numbers of them: 1, or 3 for a step of a third of a chip (a chip at a
/// big blind of 3, typed in blinds), so that three steps are the bet of 1, and named so. Under chip EV only: a tournament's stacks are counted by the grain,
/// and its step is the nearest unit, with a warning.
pub(super) fn parts_of_steps(args: &Value, given: &[(String, f64)], grain: Grain) -> Result<i64, String> {
    let model = args["equity"]["model"].as_str().unwrap_or("chip_ev");
    let steps: Vec<f64> = [num(args, "round_to")?, num(&args["caps"], "bet_increment")?].into_iter().flatten().filter(|x| *x > 0.0).collect();
    if model != "chip_ev" || steps.iter().all(|&x| grain.rounded(x).is_none()) {
        return Ok(1);
    }
    let per = grain.per_chip() as f64;
    let largest = given.iter().fold(0.0, |m: f64, x| m.max(x.1.abs()));
    Ok((2..=1000).find(|&k| largest * per * k as f64 <= 1e15 && steps.iter().all(|x| whole(x * per * k as f64))).unwrap_or(1))
}

/// As `nash`'s `finer_than_hundredths`, for a call of this operation.
pub(crate) fn finer_than_hundredths(args: &Value) -> bool {
    amounts(args).is_ok_and(|a| a.iter().any(|(_, x)| x.is_finite() && Grain::ONE.rounded(*x).is_some()))
}

/// The amounts of chips of a call that the engine keeps in whole units, by name.
pub(super) fn amounts(args: &Value) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    let mut add = |name: &str, v: Option<f64>| out.extend(v.map(|x| (name.to_string(), x)));
    for k in ["pot", "round_to"] {
        add(k, num(args, k)?);
    }
    for k in ["others", "table_stacks"] {
        for (i, x) in nums(args, k)?.into_iter().enumerate() {
            add(&format!("{k}[{i}]"), Some(x));
        }
    }
    for (i, p) in args.get("players").and_then(Value::as_array).into_iter().flatten().enumerate() {
        for k in ["stack", "invested"] {
            add(&format!("players[{i}].{k}"), num(p, k)?);
        }
    }
    let equity = &args["equity"];
    let parts = [
        ("caps", &args["caps"], &["max_bet", "max_bet_total", "bet_increment", "min_bet"][..]),
        ("blinds", &args["blinds"], &["big_blind", "small_blind", "ante"]),
        ("next_level", &equity["next_level"], &["big_blind", "small_blind", "ante"]),
        ("rake", &args["rake"], &["cap"]),
        ("rake", &equity["rake"], &["cap"]),
    ];
    for (part, v, keys) in parts {
        for k in keys {
            // A rake cap of a million chips is no cap: it does not say how finely the hand is counted.
            add(&format!("{part}.{k}"), num(v, k)?.filter(|x| part != "rake" || *x < 1e6));
        }
    }
    Ok(out)
}
