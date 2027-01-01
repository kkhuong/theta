//! Small numbers that mean one thing in several places of the study services. (Amounts of chips: `theta_runtime::amount`.)

/// A pot, a blind or a bet is divided by at least this: a percentage of nothing is a number, not infinite. Below every amount there is (a millionth).
pub const NOT_ZERO: f64 = 1e-9;

/// An action played less often than this is left out of a sentence: it would read 0 %.
pub const WORTH_SAYING: f64 = 0.005;

/// Actions whose EVs are less than this share of the pot apart are equally good: a solve to its usual accuracy (0.05 % to 0.5 % of the pot, for the
/// whole range) does not tell them apart.
pub const AS_GOOD: f64 = 1e-3;

/// A decision that loses more than this, in big blinds, is a mistake: losses are kept to six decimals.
pub const LOSES: f64 = 1e-6;
