//! When a sampled hand before the flop is settled: the owner's rule of 2027-01-01, in numbers. What is settled is good (`theta_runtime::quality`).

use super::{Accuracy, Gain};

/// A solve that stops by itself deals at least this many hands.
pub const MIN_DEALS: u64 = 35_000_000;
/// All seats together can gain less than this by playing otherwise, big blinds, in a hand that is checked down after its first street.
pub const SETTLED_GAIN_BB: f64 = 0.01;
/// The same in a hand that is played on.
pub const SETTLED_GAIN_PLAYED_ON_BB: f64 = 0.1;
/// No common decision's frequencies moved this far over the last doubling of the hands, points.
pub const SETTLED_MOVE_POINTS: f64 = 1.5;

/// Standard errors a bound that is looked at once is taken with, to be sure of it.
pub const ERRORS_TO_BE_SURE: f64 = 2.0;

/// What all seats together can still gain on the hand's first street, in the unit of the gains it is made of. The truth is between the two bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AllSeats {
    pub at_least: f64,
    /// The standard error of `at_least`.
    pub error: f64,
    pub at_most: f64,
}

impl AllSeats {
    /// What is surely less than the truth, and what is surely more: each bound is a number of its own deals and has their noise, `errors` standard errors of it
    /// at most. Who looks many times and stops at the first good look needs more of them than who looks once ([`ERRORS_TO_BE_SURE`]).
    pub fn surely_between(&self, errors: f64) -> (f64, f64) {
        (
            self.at_least - errors * self.error,
            self.at_most + errors * self.error,
        )
    }

    pub fn of(gains: &[Gain]) -> AllSeats {
        let sum = |of: fn(&Gain) -> f64| gains.iter().map(of).sum::<f64>();
        AllSeats {
            at_least: sum(|gain| gain.at_least),
            error: sum(|gain| gain.error * gain.error).sqrt(),
            at_most: sum(|gain| gain.at_most),
        }
    }
}

impl Accuracy {
    /// What all seats together can gain in a settled hand of this kind, big blinds.
    pub fn settled_gain_bb(&self) -> f64 {
        if self.plays_on {
            SETTLED_GAIN_PLAYED_ON_BB
        } else {
            SETTLED_GAIN_BB
        }
    }
}
