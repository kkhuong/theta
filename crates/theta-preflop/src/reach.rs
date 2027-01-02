//! A player's range by hand class as a hand goes on, for every engine before the flop and for who reads them.

use crate::hands::{class_weight, NUM_CLASSES, NUM_COMBOS};

/// The least share of the hands that reaches a decision whose solve is judged: below it too few deals come by themselves, and its ranges hardly ever come.
pub const LEAST_REACH: f64 = 0.001;

/// A player's range, by hand class, once its hands have taken an action as often as `strategy` says.
pub fn play_on(range: &mut [f64], strategy: &[f64]) {
    range.iter_mut().zip(strategy).for_each(|(r, s)| *r *= s);
}

/// The share of all hands that a range by hand class holds.
pub fn share_of_all_hands(range: &[f64]) -> f64 {
    (0..NUM_CLASSES).map(|class| range[class] * f64::from(class_weight(class))).sum::<f64>() / NUM_COMBOS as f64
}
