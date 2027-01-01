//! An amount of chips, counted: whole millionths of a chip as the caller gives it ([`Amount`]).
//!
//! What a hand's money does (bets, calls, what is left of a stack) is added and compared in whole numbers, so nothing is left over of a stack that is
//! in, whether the chips are blinds of 0.5 and 1 with an ante of 0.125 or of 2,500 and 5,000. The caller's numbers stay doubles outside, and
//! [`Amount::chips`] gives back the double that was typed (4.33, not 4.330000001). EVs, frequencies and prizes are no amounts.

use crate::error::Error;
use crate::err;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Sub};

/// Units of a chip.
const PER_CHIP: f64 = 1e6;

/// The most chips one amount may be: sums of a hand's amounts stay far inside an `i64`.
pub const MOST_CHIPS: f64 = 1e12;

/// Chips in doubles, outside [`Amount`], are the same amount up to this: a thousandth of the smallest amount that is counted, far above what sums of doubles
/// are off by.
pub const CHIPS_APART: f64 = 1e-9;

/// Whether `x` is a whole number, up to what doubles are off by ([`CHIPS_APART`]): it is written without decimals.
pub fn is_whole(x: f64) -> bool {
    (x - x.round()).abs() < CHIPS_APART
}

/// Big blinds as the app writes them (js/practicemodel.js `bb`): two decimals under 10 bb, one from 10 bb, no last zeros: "7.25", "3.13", "34.3", "2".
/// Halves away from zero, as the app's numbers.
pub fn big_blinds_text(big_blinds: f64) -> String {
    let (factor, decimals) = if big_blinds.abs() < 10.0 { (100.0, 2) } else { (10.0, 1) };
    let text = format!("{:.decimals$}", (big_blinds * factor).round() / factor);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Millionths of a chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Amount(i64);

impl Amount {
    pub const ZERO: Amount = Amount(0);

    /// The nearest amount to `chips`; `what` it is, for the refusal of one that cannot be counted.
    pub fn of(what: &str, chips: f64) -> Result<Amount, Error> {
        if !chips.is_finite() || chips.abs() > MOST_CHIPS {
            return Err(err!("{what}: {chips} chips; at most {MOST_CHIPS:e} can be counted"));
        }
        let a = Amount::near(chips);
        if chips != 0.0 && a == Amount::ZERO {
            return Err(err!("{what}: {chips} chips; the smallest amount is a millionth of a chip"));
        }
        Ok(a)
    }

    /// The nearest amount to a computed number of chips (a share of the pot), at most [`MOST_CHIPS`] either way.
    pub fn near(chips: f64) -> Amount {
        Amount((chips.clamp(-MOST_CHIPS, MOST_CHIPS) * PER_CHIP).round() as i64)
    }

    /// Whole millionths of a chip, for what must be the same number everywhere (a file's fingerprint).
    pub fn units(self) -> i64 {
        self.0
    }

    pub fn chips(self) -> f64 {
        self.0 as f64 / PER_CHIP
    }

    /// How many parts of a chip this is, at `per_chip` of them (a power of ten up to a million): None where it is no whole number of them.
    pub fn parts(self, per_chip: i64) -> Option<i64> {
        let part = PER_CHIP as i64 / per_chip;
        (self.0 % part == 0).then_some(self.0 / part)
    }

    /// `share` of this amount, to the nearest unit.
    pub fn times(self, share: f64) -> Amount {
        Amount::near(self.chips() * share)
    }
}

impl Add for Amount {
    type Output = Amount;
    fn add(self, o: Amount) -> Amount {
        Amount(self.0 + o.0)
    }
}

impl Sub for Amount {
    type Output = Amount;
    fn sub(self, o: Amount) -> Amount {
        Amount(self.0 - o.0)
    }
}

impl AddAssign for Amount {
    fn add_assign(&mut self, o: Amount) {
        self.0 += o.0;
    }
}

impl Sum for Amount {
    fn sum<I: Iterator<Item = Amount>>(i: I) -> Amount {
        i.fold(Amount::ZERO, Add::add)
    }
}

/// How many steps a computed amount is (a share of the pot): to the nearest millionth of a step, then half a step upwards. A share that is half a step by hand is
/// one here, whatever its product of doubles says, so blinds and chips give the same number.
pub fn steps(amount: f64, step: f64) -> f64 {
    ((amount / step * 1e6).round() / 1e6 + 0.5).floor()
}

/// What bets are multiples of: one amount, so that multiples of it added up are multiples of it (a third of a chip is 333,333 units, three of them 999,999).
#[derive(Clone, Copy, Debug)]
pub struct Step {
    one: Amount,
    /// As given.
    chips: f64,
}

impl Step {
    /// `chips` above 0.
    pub fn new(chips: f64) -> Step {
        Step { one: Amount::near(chips).max(Amount(1)), chips }
    }

    /// The step itself.
    pub fn one(self) -> Amount {
        self.one
    }

    /// A given amount: as many steps as it is of the step as given (1 chip is three thirds), and what is left over, less than a step. So as many steps fit
    /// into a stack as in the numbers given (300,001 of a three-hundredth in 1000.005, though 300,001 times 3,333 units is less).
    pub fn count(self, chips: f64) -> Amount {
        let nearest = (chips / self.chips).round();
        let whole = (nearest * self.chips - chips).abs() < 0.5 / PER_CHIP;
        let k = if whole { nearest } else { (chips / self.chips).floor() };
        let rest = if whole { 0 } else { Amount::near(chips - k * self.chips).0.clamp(0, self.one.0 - 1) };
        (k as i64).checked_mul(self.one.0).and_then(|x| x.checked_add(rest)).map_or_else(|| Amount::near(chips), Amount)
    }

    /// `x` in chips: whole steps are as many of the step as given (three thirds are 1 chip, not 0.999999), to the nearest millionth. The inverse of [`Self::count`].
    pub fn chips(self, x: Amount) -> f64 {
        Amount::near(x.0.div_euclid(self.one.0) as f64 * self.chips + Amount(x.0.rem_euclid(self.one.0)).chips()).chips()
    }

    /// The multiple nearest to `x`, half a step upwards.
    pub fn nearest(self, x: Amount) -> Amount {
        let (down, up) = (self.down(x), self.up(x));
        if up - x <= x - down { up } else { down }
    }

    /// The multiple nearest to a computed number of chips ([`steps`]).
    pub fn nearest_share(self, chips: f64) -> Amount {
        Amount::near(steps(chips, self.one.chips()) * self.one.chips())
    }

    /// The multiple nearest to a number of chips as doubles divide: half a step goes either way (5.175 is 103.49999999999999 times 0.05).
    pub fn nearest_of_doubles(self, chips: f64) -> Amount {
        Amount::near((chips / self.chips).round() * self.one.chips())
    }

    /// The largest multiple that is not above `x`.
    pub fn down(self, x: Amount) -> Amount {
        Amount(x.0.div_euclid(self.one.0) * self.one.0)
    }

    /// The smallest multiple that is not below `x`.
    pub fn up(self, x: Amount) -> Amount {
        Amount(-(-x.0).div_euclid(self.one.0) * self.one.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_blinds_as_the_app_writes_them() {
        for (x, text) in [(7.25, "7.25"), (3.125, "3.13"), (2.5, "2.5"), (2.0, "2"), (0.0, "0"), (34.26, "34.3"), (100.0, "100"), (9.999, "10"), (12.0, "12"), (-7.25, "-7.25")] {
            assert_eq!(big_blinds_text(x), text);
        }
    }

    #[test]
    fn what_is_typed_comes_back_and_sums_leave_nothing() {
        for x in [0.0, 0.125, 0.5, 1.0, 4.33, 40.1, 2500.0, 97.49, 123456789.01] {
            assert_eq!(Amount::of("x", x).unwrap().chips(), x);
        }
        // 0.1 + 0.2 and 0.3, tenth by tenth.
        assert_eq!((0..10).map(|_| Amount::near(0.1)).sum::<Amount>(), Amount::near(1.0));
        assert_eq!(Amount::near(4.33) - Amount::near(4.0) - Amount::near(0.33), Amount::ZERO);
        // The same share in blinds and in chips.
        for (bb, chips) in [(7.0, 35_000.0), (0.35, 1_750.0)] {
            assert_eq!(Amount::near(bb).times(0.07).chips() * 5000.0, Amount::near(chips).times(0.07).chips());
        }
    }

    #[test]
    fn what_cannot_be_counted_is_refused() {
        for x in [f64::NAN, f64::INFINITY, 1.1e12, -1.1e12, 1e-8] {
            let e = Amount::of("stack", x).unwrap_err();
            assert!(e.to_string().starts_with("stack: "), "{e}");
        }
        assert_eq!(Amount::near(1e300).chips(), MOST_CHIPS);
    }

    #[test]
    fn steps() {
        let s = Step::new(0.05);
        let near = Amount::near;
        assert_eq!((s.nearest(near(4.33)), s.down(near(4.34)), s.up(near(4.31)), s.up(near(4.35)), s.down(near(4.35))), (near(4.35), near(4.3), near(4.35), near(4.35), near(4.35)));
        // A stack that is no whole number of very fine steps: as many as fit.
        for step in [1.0 / 300.0, 1.0 / 3000.0] {
            let s = Step::new(step);
            assert_eq!((s.down(s.count(1000.005)), s.chips(s.count(1000.005))), (s.count((1000.005 / step).floor() * step), 1000.005));
        }
        // Half a step, in blinds and in chips.
        assert_eq!((s.nearest_share(5.175), Step::new(250.0).nearest_share(25_875.0)), (near(5.2), near(26_000.0)));
        // Thirds: one amount, whole numbers of it, and a chip is three.
        let third = Step::new(1.0 / 3.0);
        assert_eq!([third.chips(third.count(1.0)), third.chips(third.one()), third.chips(near(0.5)), Step::new(1.0 / 60.0).chips(Step::new(1.0 / 60.0).count(1.0))], [1.0, 0.333333, 0.5, 1.0]);
        assert_eq!((third.count(1.0), third.count(100.0), third.count(0.5)), (near(0.999999), near(99.9999), near(0.5)));
        assert_eq!((third.nearest(near(100.1)), third.up(third.count(1.0)), third.down(third.count(1.0))), (near(99.9999), near(0.999999), near(0.999999)));
    }
}
