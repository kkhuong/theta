//! What the errors of a hand's setup mean to a person (theta-runtime `fault`; the sentences are in `fault::said`).

use crate::betting::HandSetup;
use theta_runtime::error::Error;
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
    if setup.stacks.iter().any(|&stack| stack <= 0) {
        said::seat_stacks()
    } else {
        blinds(setup.big_blind as f64, setup.small_blind as f64)
    }
}

/// A table the engines cannot seat.
#[track_caller]
pub fn players() -> Error {
    said::players().error("between 2 and 10 players are supported")
}

#[track_caller]
pub fn no_decision() -> Error {
    said::no_decision().error("nobody has a decision in this hand")
}

/// The stacks, the blinds or the ante of a Monte Carlo hand are not above 0, if one is not.
#[track_caller]
pub fn check_stacks_and_blinds(setup: &HandSetup) -> Result<(), Error> {
    let usable = setup.stacks.iter().all(|&stack| stack > 0)
        && setup.big_blind > 0
        && setup.small_blind >= 0
        && setup.ante >= 0;
    if usable {
        Ok(())
    } else {
        Err(stacks_or_blinds(setup).error("stacks and blinds must be positive"))
    }
}

/// `most`: "200000 nodes", `fewer`: "raise sizes".
#[track_caller]
pub fn tree_too_large(most: &str, fewer: &str) -> Error {
    said::tree_too_large(fewer).error(format!("the tree has more than {most}; use fewer {fewer}"))
}

/// A setting of the equity model. `field`: as the operation names it; `what`: "must be between 0 and 1".
#[track_caller]
pub fn setting(field: &str, name: &str, what: &str, text: &str) -> Error {
    said::value(name, what, "").field(field).error(text)
}
