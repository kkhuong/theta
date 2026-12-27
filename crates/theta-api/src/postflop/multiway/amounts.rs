//! The units a call is counted in where a bet's step is a third of a chip.

use super::num;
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

/// The grain and the parts of its unit that `count` parts of a chip are; parts above 1 are a step's ([`parts_of_steps`]).
pub(super) fn grain_and_parts(count: i64) -> Option<(Grain, i64)> {
    let grain = Grain::ALL.into_iter().rev().find(|g| count > 0 && count % g.per_chip() == 0)?;
    let parts = count / grain.per_chip();
    (parts <= 1000).then_some((grain, parts))
}
