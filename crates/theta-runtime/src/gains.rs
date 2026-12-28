//! The accuracy numbers of a solve, read so that a NaN or an infinity is an error and never a small gain.
//!
//! `fold(0.0, f64::max)` skips NaN: a solve whose gains were all NaN would read "0 % of the pot", count its target as
//! met and return a result. Every loop that stops on a gain takes the largest one from [`worst_gain`] (or checks its
//! numbers with [`all_finite`]) once per check, so a broken solve ends with an error. A best response takes its
//! maximum over the actions with [`max32`] / [`max64`], which keep a NaN: `f32::max` would drop the broken action and
//! the exploitability would read too low.

/// An error naming the first of `values` that is not a finite number (`what`: what they are).
pub fn all_finite(what: &str, values: &[f64]) -> Result<(), String> {
    let Some(i) = values.iter().position(|x| !x.is_finite()) else { return Ok(()) };
    let which = if values.len() > 1 { format!(" ({} of {})", i + 1, values.len()) } else { String::new() };
    Err(crate::fault::said::broke_down().text(format!("the solve broke down: {what}{which} is {}, not a finite number. No result is given: its strategies cannot be trusted", values[i])))
}

/// The largest best-response gain of a player, 0 where none is above 0 (rounding can put a gain just below 0).
/// An error when any gain is not a finite number.
pub fn worst_gain(gains: &[f64]) -> Result<f64, String> {
    all_finite("a player's best-response gain", gains)?;
    Ok(gains.iter().copied().fold(0.0, f64::max))
}

/// Which number a solve's target is held against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The mean of the players' gains.
    Average,
    /// The largest gain of a player.
    Worst,
}

impl Rule {
    /// The rule of every 2-way solve, two players left in the pot, however many were dealt in: BTN against BB at a full table as
    /// well as a heads-up game (only two dealt in, the small blind on the button). The one place that says it. Pots with more players
    /// stop by [`Rule::Worst`].
    pub const TWO_WAY: Rule = Rule::Average;
}

/// What one accuracy check says of the strategies a solve has now: one entry per player, any number of players.
#[derive(Clone, Debug)]
pub struct Gains {
    /// The rule asked for: what [`Gains::held`] gives.
    pub rule: Rule,
    /// Each player's value as it is reported (chips; the whole equity under a tournament model). Empty where nobody asked and the
    /// rule can do without: a 2-way pot for chips without rake, whose values sum to the pot.
    pub ev: Vec<f64>,
    /// Each player's best-response value, as `ev`.
    pub best: Vec<f64>,
    /// What each player could still win by a best response. Empty with `ev`. Rounding can put a gain just below 0.
    pub gain: Vec<f64>,
    /// The mean of the gains (known without `ev` too).
    pub average: f64,
    /// Each player's value per hand at the root, as the walk gave it: the engine's `hand_evs_from` makes the hands' EVs of it
    /// without another walk. Empty with `ev`.
    pub root: Vec<Vec<f32>>,
    /// Left-out cards this check walked on their own, because matching hands (suit twins) did not play alike.
    pub apart: u64,
}

impl Gains {
    /// The rule's number; NaN where a gain it needs is none.
    pub fn number(&self) -> f64 {
        match self.rule {
            Rule::Average => self.average,
            Rule::Worst => self.gain.iter().copied().fold(if self.gain.is_empty() { f64::NAN } else { 0.0 }, max64),
        }
    }

    /// The number to hold against a target. An error where it is not finite, so no loop can take a broken solve for a solved one.
    pub fn held(&self) -> Result<f64, String> {
        if self.rule == Rule::Worst {
            all_finite("a player's best-response gain", &self.gain)?;
        }
        let x = self.number();
        all_finite("the exploitability", &[x])?;
        Ok(x)
    }
}

/// `a.max(b)` (the same bits), but NaN when either is NaN.
#[inline(always)]
pub fn max32(a: f32, b: f32) -> f32 {
    if a.is_nan() | b.is_nan() { f32::NAN } else { a.max(b) }
}

/// `a.max(b)` (the same bits), but NaN when either is NaN.
#[inline(always)]
pub fn max64(a: f64, b: f64) -> f64 {
    if a.is_nan() | b.is_nan() { f64::NAN } else { a.max(b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_gain_is_an_error_wherever_it_stands() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(worst_gain(&[bad, bad, bad]).is_err());
            for i in 0..3 {
                let mut g = [0.5, 0.0, 2.0];
                g[i] = bad;
                let e = worst_gain(&g).unwrap_err();
                assert!(e.contains(&format!("({} of 3)", i + 1)), "{e}");
            }
        }
        assert_eq!(worst_gain(&[0.5, -1e-9, 2.0]), Ok(2.0));
        assert_eq!(worst_gain(&[-1e-9, -3.0]), Ok(0.0));
        assert_eq!(worst_gain(&[]), Ok(0.0));
    }

    #[test]
    fn a_rule_gives_its_own_number_or_an_error() {
        let of = |rule, gain: &[f64], average| Gains { rule, ev: vec![], best: vec![], gain: gain.to_vec(), average, root: vec![], apart: 0 };
        assert_eq!(of(Rule::Average, &[0.25, 0.75], 0.5).held(), Ok(0.5));
        assert_eq!(of(Rule::Worst, &[0.25, 0.75], 0.5).held(), Ok(0.75));
        assert_eq!(of(Rule::Worst, &[-1e-9, -3.0], -1.5).held(), Ok(0.0));
        assert_eq!(of(Rule::Average, &[], 0.5).held(), Ok(0.5));
        assert!(of(Rule::Worst, &[], 0.5).held().is_err(), "gains nobody measured are not 0");
        for bad in [f64::NAN, f64::INFINITY] {
            assert!(of(Rule::Average, &[], bad).held().unwrap_err().contains("the exploitability"));
            assert!(of(Rule::Worst, &[0.5, bad], 0.5).held().unwrap_err().contains("(2 of 2)"));
            assert!(!of(Rule::Worst, &[bad, 0.5], 0.5).number().is_finite());
        }
    }

    #[test]
    fn the_maximum_keeps_a_nan() {
        assert!(max32(f32::NAN, 1.0).is_nan() && max32(1.0, f32::NAN).is_nan());
        assert!(max64(f64::NAN, 1.0).is_nan() && max64(1.0, f64::NAN).is_nan());
        for (a, b) in [(1.0, 2.0), (2.0, 1.0), (-0.0, 0.0), (0.0, -0.0), (f64::NEG_INFINITY, -3.0)] {
            assert_eq!(max64(a, b).to_bits(), a.max(b).to_bits());
            assert_eq!(max32(a as f32, b as f32).to_bits(), (a as f32).max(b as f32).to_bits());
        }
    }
}
