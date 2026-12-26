//! How finely the chips of a hand are counted.
//!
//! The engine counts whole hundredths of a chip (HRC's unit). A hand whose amounts need more, such as an ante of 0.125
//! with a big blind of 1, is counted as the same hand in larger numbers: every amount of chips is multiplied by 100 or
//! by 10,000 ([`Grain::times`]) before it becomes hundredths, so the engine plays big blind 100 with ante 12.5, to the
//! bit. The grain stays on the hand ([`crate::betting::HandSetup::grain`]) and on its actions
//! ([`crate::betting::Action::grain`]), and whoever shows an amount or an EV in chips divides by it.
//!
//! Three kinds of numbers:
//! - *the caller's chips*, what a call says and its answer shows;
//! - *the hand's chips*, the caller's times [`Grain::times`]: what the engine's EVs are in under chip EV, and what the
//!   stacks an equity model holds as numbers (`other_stacks`, a milestone `target`) must be in;
//! - *units*, hundredths of the hand's chips: every `i64` amount of the engine.
//!
//! A hand that hundredths hold has [`Grain::ONE`], where the caller's chips are the hand's chips.

use theta_runtime::amount::{self, Amount};

/// The largest amount of chips taken, in the hand's chips: ten stacks of it, in hundredths, stay whole numbers both as
/// integers and as doubles.
pub const MOST_CHIPS: f64 = 1e13;

/// A finer grain is taken only while every amount stays below this many of the hand's chips: a saved action has 48 bits.
pub const MOST_CHIPS_FINER: f64 = 1e12;

/// See the module's documentation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Grain(u8);

impl std::fmt::Debug for Grain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Grain({})", self.times())
    }
}

impl Grain {
    /// Hundredths of a chip.
    pub const ONE: Grain = Grain(0);
    /// Every grain, the coarsest first.
    pub const ALL: [Grain; 3] = [Grain(0), Grain(1), Grain(2)];

    /// How many of the hand's chips one of the caller's is: 1, 100 or 10,000.
    pub const fn times(self) -> i64 {
        [1, 100, 10_000][self.0 as usize]
    }

    /// The grain with [`Self::times`] `times`, if there is one.
    pub fn of_times(times: i64) -> Option<Grain> {
        Grain::ALL.into_iter().find(|g| g.times() == times)
    }

    /// How many units one of the caller's chips is: 100, 10,000 or 1,000,000.
    pub const fn per_chip(self) -> i64 {
        100 * self.times()
    }

    /// An amount in the caller's chips, in units (the nearest). Counted as every tree counts what was typed ([`Amount`], millionths); an amount that is
    /// no whole number of units, or too large to be counted so, is rounded once, from the number given: HRC's rounding.
    pub fn units(self, chips: f64) -> i64 {
        let counted = if chips.abs() <= amount::MOST_CHIPS { Amount::near(chips).parts(self.per_chip()) } else { None };
        counted.unwrap_or_else(|| (chips * self.per_chip() as f64).round() as i64)
    }

    /// Units in the caller's chips.
    pub fn chips(self, units: i64) -> f64 {
        units as f64 / self.per_chip() as f64
    }

    /// The smallest amount above 0, in the caller's chips.
    pub fn smallest(self) -> f64 {
        self.chips(1)
    }

    /// The caller's chips as the hand's, for amounts the engine keeps as numbers. The decimal point moves in the number's
    /// shortest text, so 40.1 becomes the double nearest to 4010 and not a neighbour of it.
    pub fn inner(self, chips: f64) -> f64 {
        self.shifted(chips, 2 * i32::from(self.0))
    }

    /// The hand's chips as the caller's (the inverse of [`Self::inner`]).
    pub fn outer(self, chips: f64) -> f64 {
        self.shifted(chips, -2 * i32::from(self.0))
    }

    fn shifted(self, x: f64, places: i32) -> f64 {
        if self == Grain::ONE || !x.is_finite() {
            return x;
        }
        format!("{x}e{places}").parse().unwrap_or(x)
    }

    /// A value the engine computed in the hand's chips (an EV under chip EV), in the caller's.
    pub fn value(self, chips: f64) -> f64 {
        if self == Grain::ONE { chips } else { chips / self.times() as f64 }
    }

    /// What the caller's amount becomes when this grain cannot hold it; `None` when it does. A double's own error (0.1 +
    /// 0.2) is no difference.
    pub fn rounded(self, chips: f64) -> Option<f64> {
        let kept = self.chips(self.units(chips));
        ((kept - chips).abs() > (1e-14 * chips.abs()).max(1e-9)).then_some(kept)
    }

    /// The grain that a hand with these amounts (the caller's chips) needs: the coarsest that holds all of them. When none
    /// does (a third of a chip), the coarsest that comes as near as the finest one allowed. A finer grain is allowed while
    /// every amount stays below [`MOST_CHIPS_FINER`] in it.
    pub fn for_amounts(amounts: &[f64]) -> Grain {
        let largest = amounts.iter().fold(0f64, |m, x| m.max(x.abs()));
        let allowed = Grain::ALL.into_iter().filter(|g| *g == Grain::ONE || largest * (g.times() as f64) < MOST_CHIPS_FINER);
        let finest = allowed.clone().next_back().unwrap_or(Grain::ONE);
        let holds = |g: Grain| {
            amounts.iter().all(|&x| {
                g.rounded(x).is_none() || (finest.rounded(x).is_some() && g.units(x) != 0 && g.chips(g.units(x)) == finest.chips(finest.units(x)))
            })
        };
        allowed.into_iter().find(|&g| holds(g)).unwrap_or(finest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_coarsest_grain_that_holds_every_amount() {
        let times = |amounts: &[f64]| Grain::for_amounts(amounts).times();
        assert_eq!(times(&[100.0, 12.5, 1500.0]), 1);
        assert_eq!(times(&[1.0, 0.5, 0.13, 40.25]), 1);
        assert_eq!(times(&[1.0, 0.125]), 100);
        assert_eq!(times(&[1.0, 40.125]), 100);
        assert_eq!(times(&[1.0, 15.43125]), 10_000);
        assert_eq!(times(&[0.1 + 0.2, 1.0]), 1, "a double's own error is no finer amount");
        // No grain holds a third: the finest, and the caller is told.
        assert_eq!(times(&[1.0, 1.0 / 3.0]), 10_000);
        assert_eq!(Grain(2).rounded(1.0 / 3.0), Some(0.333333));
        assert_eq!(times(&[1.0, 1e-7]), 10_000, "an amount that vanishes is measured against the finest count");
        // A single-precision 0.1 is nearest to the same 0.1 in every grain.
        assert_eq!(times(&[1.0, f64::from(0.1f32)]), 1);
        // The limit holds after scaling: a finer grain is not allowed, and `rounded` says what is lost.
        assert_eq!(times(&[1e10, 0.125]), 1);
        assert_eq!(times(&[9.9e9, 0.125]), 100);
        assert_eq!(times(&[9.9e9, 0.12345]), 100);
        // A thousandth beside a billion is not a double's error.
        assert_eq!(times(&[1e9 + 0.001]), 100);
    }

    /// Counting an amount first changes no unit: HRC's hundredths are to the bit what they were.
    #[test]
    fn units_are_the_nearest_ones() {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64;
        let mut chips = vec![0.005, 0.015, 1.005, 0.0049999996, 2.675, 1e12, 9.99e12, 1.0 / 3.0, 40.125, f64::from(0.1f32)];
        for i in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let whole = (x >> 20) as f64;
            // Decimals of one to eight places, sevenths, and halves of a hundredth.
            chips.push(match i % 3 { 0 => (whole % 1e9) / 10f64.powi(1 + i % 8), 1 => (whole % 1e7) / 7.0, _ => ((whole % 1e7) + 0.5) / 100.0 });
        }
        for g in Grain::ALL {
            for &c in &chips {
                assert_eq!((g.units(c), g.units(-c)), ((c * g.per_chip() as f64).round() as i64, (-c * g.per_chip() as f64).round() as i64), "{c} at {g:?}");
            }
        }
    }

    #[test]
    fn amounts_go_in_and_come_back() {
        for g in Grain::ALL {
            assert_eq!(Grain::of_times(g.times()), Some(g));
            for x in [0.0, 1.0, 0.5, 40.0, 1234.56, 0.07] {
                assert_eq!(g.chips(g.units(x)), x);
                assert_eq!(g.outer(g.inner(x)), x);
            }
        }
        assert_eq!(Grain::of_times(10), None);
        let g = Grain(1);
        assert_eq!((g.units(0.125), g.chips(1250), g.smallest()), (1250, 0.125, 0.0001));
        // 40.1 * 100 is 4010.0000000000005 in doubles.
        assert_eq!((g.inner(40.1), g.inner(1e-7), g.inner(1e20)), (4010.0, 1e-5, 1e22));
        assert_eq!(Grain::ONE.inner(1.0 / 3.0), 1.0 / 3.0);
    }
}
