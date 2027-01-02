//! A range: one weight per hand of [`super::all_combos`].

/// Scale a range so that its most likely hand weighs 1. A range with nothing left becomes every hand: whoever is
/// still in the game holds something.
pub fn scale(r: &mut [f64]) {
    let max = r.iter().copied().fold(0.0, f64::max);
    if max > 0.0 {
        r.iter_mut().for_each(|x| *x /= max);
    } else {
        r.fill(1.0);
    }
}
