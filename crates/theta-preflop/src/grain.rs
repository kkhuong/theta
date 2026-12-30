//! How finely the chips of a hand are counted.
//!
//! The engine counts whole hundredths of a chip (HRC's unit). A hand that needs more is counted as the same hand in larger
//! numbers: every amount of chips is multiplied by 100 or by 10,000 ([`Grain::times`]) before it becomes hundredths. A hand
//! needs more when its amounts do (an ante of 0.125 with a big blind of 1: the engine plays big blind 100 with ante 12.5, to
//! the bit), or when a hundredth of a chip is more than [`SMALLEST_OF_BIG_BLIND`] of its big blind: a hand typed in big blinds
//! is played as the same hand in chips of a hundredth of a blind. [`Grain::for_hand`] is the one choice, made once for a new
//! hand; a file says the grain its hand was solved in and keeps it, whatever the choice is by then.
//! The grain stays on the hand ([`crate::betting::HandSetup::grain`]) and on its actions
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

/// The most that the unit of a new hand may be of its big blind: the pots that players share, the bets that follow the
/// action ("2.3x", "33%") and the stacks of the next hands are whole units. To count new hands finer or coarser, change this
/// line; saved hands stay as they are.
pub const SMALLEST_OF_BIG_BLIND: f64 = 0.001;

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

    /// The grain with [`Self::per_chip`] `parts`, if there is one.
    pub fn of_parts(parts: i64) -> Option<Grain> {
        Grain::ALL.into_iter().find(|g| g.per_chip() == parts)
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

    /// The grain of a new hand with these amounts (the caller's chips): the coarsest whose unit is at most
    /// [`SMALLEST_OF_BIG_BLIND`] of the big blind and that holds all of them. When none holds them (a third of a chip), the
    /// coarsest of those that comes as near as the finest one allowed. A finer grain is allowed while every amount stays below
    /// [`MOST_CHIPS_FINER`] in it; when no allowed one is fine enough for the blind, the finest. `big_blind` None: a spot after
    /// the flop whose call names none, where the amounts alone decide.
    pub fn for_hand(amounts: &[f64], big_blind: Option<f64>) -> Grain {
        Grain::with_unit_of(SMALLEST_OF_BIG_BLIND, amounts, big_blind)
    }

    /// [`Self::for_hand`] with another share of the big blind.
    fn with_unit_of(smallest: f64, amounts: &[f64], big_blind: Option<f64>) -> Grain {
        let largest = amounts.iter().fold(0f64, |m, x| m.max(x.abs()));
        let allowed = Grain::ALL.into_iter().filter(|g| *g == Grain::ONE || largest * (g.times() as f64) < MOST_CHIPS_FINER);
        let finest = allowed.clone().next_back().unwrap_or(Grain::ONE);
        let holds = |g: Grain| {
            amounts.iter().all(|&x| {
                g.rounded(x).is_none() || (finest.rounded(x).is_some() && g.units(x) != 0 && g.chips(g.units(x)) == finest.chips(finest.units(x)))
            })
        };
        // (A double's own error: 0.01 is a thousandth of 10.)
        let fine = |g: Grain| big_blind.is_none_or(|b| g.smallest() <= smallest * b * (1.0 + 1e-9));
        allowed.into_iter().find(|&g| fine(g) && holds(g)).unwrap_or(finest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_coarsest_grain_that_holds_every_amount() {
        let times = |amounts: &[f64]| Grain::for_hand(amounts, None).times();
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

    /// The one line to change: what the choice is with a hundredth, a thousandth and a ten-thousandth of the big blind.
    #[test]
    fn the_unit_follows_the_big_blind() {
        // Big blind, stack; the grain's times at 0.01, 0.001 and 0.0001 of the big blind.
        for (big, stack, times) in [
            (1.0, 40.0, [1, 100, 100]),
            (0.02, 2.0, [100, 10_000, 10_000]),
            (2.0, 200.0, [1, 100, 100]),
            (10.0, 400.0, [1, 1, 100]),
            (100.0, 1500.0, [1, 1, 1]),
            (1e4, 1e6, [1, 1, 1]),
            // What was typed is held all the same.
            (100.0, 12.125, [100; 3]),
            (1.0, 15.43125, [10_000; 3]),
            // Too many chips for a finer count of a small blind: the finest that a file can hold.
            (1.0, 9.9e9, [1, 100, 100]),
            (0.02, 9.9e9, [100; 3]),
            (1.0, 1e10, [1; 3]),
        ] {
            let of = |smallest: f64| Grain::with_unit_of(smallest, &[big, big / 2.0, stack], Some(big)).times();
            assert_eq!([0.01, 0.001, 0.0001].map(of), times, "{stack} chips at a big blind of {big}");
        }
        let (amounts, big) = ([1.0, 0.5, 40.0], Some(1.0));
        assert_eq!(Grain::for_hand(&amounts, big), Grain::with_unit_of(SMALLEST_OF_BIG_BLIND, &amounts, big));
        assert_eq!(Grain::for_hand(&amounts, None), Grain::ONE, "no big blind: the amounts alone");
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
