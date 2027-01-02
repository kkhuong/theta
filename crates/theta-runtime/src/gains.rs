//! The accuracy numbers of a solve, read so that a NaN or an infinity is an error and never a small gain.
//!
//! `fold(0.0, f64::max)` skips NaN: a solve whose gains were all NaN would read "0 % of the pot", count its target as
//! met and return a result. Every loop that stops on a gain takes the largest one from [`worst_gain`] (or checks its
//! numbers with [`all_finite`]) once per check, so a broken solve ends with an error. A best response takes its
//! maximum over the actions with [`max32`] / [`max64`], which keep a NaN: `f32::max` would drop the broken action and
//! the exploitability would read too low.

use crate::error::Error;
use crate::err;

/// An error naming the first of `values` that is not a finite number (`what`: what they are).
pub fn all_finite(what: &str, values: &[f64]) -> Result<(), Error> {
    let Some(i) = values.iter().position(|x| !x.is_finite()) else { return Ok(()) };
    let which = if values.len() > 1 { format!(" ({} of {})", i + 1, values.len()) } else { String::new() };
    Err(crate::fault::said::broke_down().error(format!("the solve broke down: {what}{which} is {}, not a finite number. No result is given: its strategies cannot be trusted", values[i])))
}

/// Whether a solve ever broke down: the first round in which a hand of a player's was worth something that is not a finite number. Such a value reaches
/// the root from wherever it arose (it stays one in every sum, and times a frequency of 0), so a look at the root's values after every round finds
/// it. It is remembered, as the regrets may not show it later: a NaN stands as a regret nobody plays by, and 16-bit storage makes a 0 of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BrokeDown(Option<u32>);

impl BrokeDown {
    /// Looks at the values of a player's hands at the root after his part of `round`; `weights`: his range (a hand outside it may have no value).
    pub fn look(&mut self, round: u32, values: &[f32], weights: &[f32]) {
        if self.0.is_none() && values.iter().zip(weights).any(|(value, &weight)| weight > 0.0 && !value.is_finite()) {
            self.0 = Some(round);
        }
    }

    /// The error of a solve that broke down.
    pub fn check(self) -> Result<(), Error> {
        let Some(round) = self.0 else { return Ok(()) };
        Err(crate::fault::said::broke_down().error(format!("the solve broke down: in round {round} the value of a hand was not a finite number. No result is given: its strategies cannot be trusted")))
    }

    /// `gains`, or none that is a number if the solve broke down: whoever holds them against a target gets an error. (Gains that are broken themselves stay
    /// as they are: they say whose.)
    pub fn of(self, mut gains: Gains) -> Gains {
        let sound = gains.gain.iter().chain([&gains.average]).all(|gain| gain.is_finite());
        if self.0.is_some() && sound {
            gains.average = f64::NAN;
            gains.gain.fill(f64::NAN);
        }
        gains
    }
}

/// The largest best-response gain of a player, 0 where none is above 0 (rounding can put a gain just below 0).
/// An error when any gain is not a finite number.
pub fn worst_gain(gains: &[f64]) -> Result<f64, Error> {
    all_finite("a player's best-response gain", gains)?;
    Ok(gains.iter().copied().fold(0.0, f64::max))
}

/// Which number a solve's target is held against: the setting `accuracy_of` of a 2-way solve, by the same words in a call,
/// an answer and a file. Pots with more players always stop by [`Rule::Worst`], and Pio's algorithms by [`Rule::Average`], as Pio does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Rule {
    /// The mean of the players' gains.
    #[serde(rename = "mean gain")]
    Average,
    /// The largest gain of a player.
    #[serde(rename = "largest gain")]
    Worst,
}

/// The rule where a call names none.
impl Default for Rule {
    fn default() -> Rule {
        Rule::TWO_WAY
    }
}

impl Rule {
    /// The rule of every 2-way solve that names none (the owner, 2026-12-27), two players left in the pot, however many were dealt in: BTN against
    /// BB at a full table as well as a heads-up game (only two dealt in, the small blind on the button). The one place that says it. Pots with
    /// more players stop by [`Rule::Worst`].
    pub const TWO_WAY: Rule = Rule::Worst;
    /// The setting's name, in every call, answer and file.
    pub const KEY: &'static str = "accuracy_of";
    /// The rule of what was solved before the setting existed (until 2026-12-28): a file or a session that names none.
    pub const BEFORE: Rule = Rule::Average;

    pub fn name(self) -> &'static str {
        match self {
            Rule::Average => "mean gain",
            Rule::Worst => "largest gain",
        }
    }

    /// The number of `gains`, one of each player. (A gain that is no number is the largest: [`max64`].)
    pub fn of(self, gains: &[f64]) -> f64 {
        match self {
            Rule::Average => gains.iter().sum::<f64>() / gains.len() as f64,
            Rule::Worst => gains.iter().copied().fold(0.0, max64),
        }
    }

    pub fn parse(s: &str) -> Result<Rule, Error> {
        [Rule::Average, Rule::Worst].into_iter().find(|r| r.name() == s).ok_or_else(|| err!("accuracy_of is \"largest gain\" (every player's mistake within the accuracy) or \"mean gain\" (the average of the two), not {s:?}"))
    }

    /// The rule `args` name under [`Rule::KEY`]; None where they name none.
    pub fn named(args: &serde_json::Value) -> Result<Option<Rule>, Error> {
        match &args[Rule::KEY] {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) => Rule::parse(s).map(Some),
            other => Rule::parse(&other.to_string()).map(Some),
        }
    }
}

/// How exact a solve has to be: `pct` % of the pot, held against `rule`'s number. A bare number is held by the default rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub pct: f64,
    pub rule: Rule,
}

impl From<f64> for Target {
    fn from(pct: f64) -> Target {
        Target { pct, rule: Rule::default() }
    }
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

/// How exact a solve ended: both numbers, whichever it stopped by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reached {
    /// The mean of the players' gains.
    pub average: f64,
    /// The largest gain of a player; None where nobody measured it (chips without rake under [`Rule::Average`]).
    pub largest: Option<f64>,
}

impl Reached {
    /// The same as % of `pot`.
    pub fn pct_of(self, pot: f64) -> Reached {
        let pct = |x: f64| x / pot * 100.0;
        Reached { average: pct(self.average), largest: self.largest.map(pct) }
    }
}

impl Gains {
    /// The rule's number; NaN where a gain it needs is none.
    pub fn number(&self) -> f64 {
        match self.rule {
            Rule::Average => self.average,
            Rule::Worst => self.largest().unwrap_or(f64::NAN),
        }
    }

    /// The largest gain of a player, at least 0; None where the players' values were not walked (`gain` is empty).
    pub fn largest(&self) -> Option<f64> {
        (!self.gain.is_empty()).then(|| Rule::Worst.of(&self.gain))
    }

    /// Both numbers of a check, for who shows them.
    pub fn reached(&self) -> Reached {
        Reached { average: self.average, largest: self.largest() }
    }

    /// The number to hold against a target. An error where it is not finite, so no loop can take a broken solve for a solved one.
    pub fn held(&self) -> Result<f64, Error> {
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

    /// A call, an answer and a file say the rule in the same words, and a word nobody knows is an error, never the default.
    #[test]
    fn a_rule_is_one_word_everywhere() {
        for r in [Rule::Average, Rule::Worst] {
            assert_eq!((Rule::parse(r.name()), serde_json::to_value(r).unwrap()), (Ok(r), serde_json::json!(r.name())));
            assert_eq!(serde_json::from_value::<Rule>(serde_json::json!(r.name())).unwrap(), r);
            assert_eq!(Rule::named(&serde_json::json!({"accuracy_of": r.name()})), Ok(Some(r)));
        }
        assert_eq!(Rule::named(&serde_json::json!({"accuracy": 1})), Ok(None));
        for bad in [serde_json::json!("average"), serde_json::json!(1)] {
            assert!(Rule::named(&serde_json::json!({"accuracy_of": bad})).unwrap_err().to_string().contains("largest gain"));
        }
    }

    #[test]
    fn a_broken_gain_is_an_error_wherever_it_stands() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(worst_gain(&[bad, bad, bad]).is_err());
            for i in 0..3 {
                let mut g = [0.5, 0.0, 2.0];
                g[i] = bad;
                let e = worst_gain(&g).unwrap_err();
                assert!(e.is(crate::fault::Code::BrokeDown), "{e:?}");
                assert!(e.to_string().contains(&format!("({} of 3)", i + 1)), "{e}");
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
            assert!(of(Rule::Average, &[], bad).held().unwrap_err().to_string().contains("the exploitability"));
            assert!(of(Rule::Worst, &[0.5, bad], 0.5).held().unwrap_err().to_string().contains("(2 of 2)"));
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
