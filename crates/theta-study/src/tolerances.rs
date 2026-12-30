//! Small numbers that mean one thing in several places of the study services. (Amounts of chips: `theta_runtime::amount`.)

/// A pot, a blind or a bet is divided by at least this: a percentage of nothing is a number, not infinite. Below every amount there is (a millionth).
pub const NOT_ZERO: f64 = 1e-9;
