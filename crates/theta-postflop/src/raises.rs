//! How many raises one street of a tree can hold. Without a limit of the user's, raises by a sliver of the pot go on until the stack is in: a made-up file
//! with raises of 0.01 % took the program down (one call within another per raise), whatever its memory limit.

use theta_runtime::error::Error;
use theta_runtime::err;

/// The most raises on one street of a tree whose own cap allows more. (With raises of a third of the pot 1,000 big blinds are in after a dozen.)
pub const MOST: u32 = 300;

/// Refuses a tree with a line of more than [`MOST`] raises on a street. In any one unit: the pot, a player's chips behind, `step`, the least a bet or
/// raise goes up. `sizes`: every raise in % of the pot, of all streets and players. `cap`: the raises the tree's own limits allow. Counted from the
/// smallest raise of all from the first chip on, so it is never too few.
pub fn check(pot: f64, stack: f64, step: f64, sizes: impl Iterator<Item = f64>, cap: u32) -> Result<(), Error> {
    let least = sizes.fold(f64::INFINITY, f64::min);
    if cap <= MOST || !least.is_finite() {
        return Ok(());
    }
    let step = step.max(f64::MIN_POSITIVE);
    let (mut bet, mut up) = (step, step);
    for _ in 0..MOST {
        if bet >= stack {
            return Ok(());
        }
        let next = (bet + up).max(bet + least / 100.0 * (pot + 2.0 * bet));
        (bet, up) = (next, next - bet);
    }
    Err(err!("raises of {least} % of the pot without a limit: more than {MOST} on one street before the stack is in. Set a cap of at most {MOST} bets and raises per street, or larger raises"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_endless_raises_are_refused() {
        let one = |stack: f64, step: f64, size: f64, cap: u32| super::check(100.0, stack, step, [75.0, size].into_iter(), cap);
        assert!(one(1e6, 1.0, 33.0, u32::MAX).is_ok() && one(1e9, 1e-6, 25.0, 1000).is_ok());
        assert!(one(1e6, 1.0, 0.001, 4).is_ok() && one(200.0, 1.0, 0.001, u32::MAX).is_ok());
        assert!(one(1e6, 1.0, 0.001, 1000).unwrap_err().to_string().contains("0.001 %"));
        assert!(super::check(1.0, 1e6, 1.0, std::iter::empty(), u32::MAX).is_ok(), "all-ins alone");
    }
}
