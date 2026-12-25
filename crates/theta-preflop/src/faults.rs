//! What the errors of a hand's setup mean to a person (theta-runtime `fault`; the sentences are in `fault::said`).

use crate::betting::HandSetup;
use theta_runtime::fault::{said, Fault};

/// Which of the blinds and the ante is not usable.
pub fn blinds(big: f64, small: f64) -> Fault {
    said::blinds(match (big > 0.0, small >= 0.0) {
        (false, _) => "big_blind",
        (_, false) => "small_blind",
        _ => "ante",
    })
}

/// Which of the two is not usable: a stack, or the blinds and the ante.
pub fn stacks_or_blinds(setup: &HandSetup) -> Fault {
    if setup.stacks.iter().any(|&s| s <= 0) {
        said::seat_stacks()
    } else {
        blinds(setup.big_blind as f64, setup.small_blind as f64)
    }
}
