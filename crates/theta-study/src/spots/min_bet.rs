//! The smallest bet of a spot after the flop: one big blind, and with it no-limit's smallest raise (the owner, 2026-12-30: a bet of 0.66bb is not legal).
//! [`fill`] decides it, for two players and for more, before a call is read; what it decides goes into the call's `caps.min_bet`, and from there into the
//! spot's list and its file. So a file has the smallest bet it was solved with, also none, and is never asked here again.
//!
//! The settings that a file of before gives back name no smallest bet: solved as a new spot they play by the rule, and the answer says that sizes were lifted to it
//! ([`lifted`], where they really were). A file that says `"none"` gives the word back, and stays the tree it is.
//!
//! None is filled in where
//! - nobody names the big blind (the program's own is a guess: `Blinds::named`),
//! - one of Pio's algorithms solves the spot: its trees have no smallest bet, and have to stay Pio's,
//! - HRC's rules are followed (`theta_preflop::compat`), as before,
//! - the call says `"none"`: Theta's kernel on a tree that is to be Pio's.

use super::{blinds::Blinds, Algorithm};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// `caps.min_bet` as a call gives it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged, expecting = "caps.min_bet: a number of chips or \"none\"")]
pub enum MinBet {
    Chips(f64),
    By(Unbound),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Unbound {
    None,
}

impl MinBet {
    pub fn chips(self) -> Option<f64> {
        match self {
            MinBet::Chips(x) => Some(x),
            MinBet::By(Unbound::None) => None,
        }
    }
}

/// What of a spot's arguments decides it, two players or more.
#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    algorithm: Option<Solver>,
    #[serde(default)]
    cash: Option<String>,
    #[serde(default)]
    caps: Option<super::CapsArgs>,
}

/// Two players' algorithms, or the name of another (three players').
#[derive(Deserialize)]
#[serde(untagged)]
enum Solver {
    Two(Algorithm),
    Other(serde::de::IgnoredAny),
}

/// Fills in `caps.min_bet` of a spot's arguments, of two players or more: the big blind, or the cash game's own smallest bet where that is larger (three blinds,
/// a straddle). An error where the call gives one below the big blind.
pub fn fill(args: &mut Value) -> Result<(), String> {
    // (Arguments and blinds that cannot be are refused by who reads them.)
    let (Ok(asked), Ok(blinds)) = (Asked::deserialize(&*args), Blinds::of(args)) else { return Ok(()) };
    if !blinds.named || theta_preflop::compat::hrc() || matches!(asked.algorithm, Some(Solver::Two(Algorithm::Pio(_)))) {
        return Ok(());
    }
    let big = blinds.big;
    let caps = asked.caps.unwrap_or_default();
    for (name, most) in [("max_bet", caps.max_bet), ("max_bet_total", caps.max_bet_total)] {
        if let Some(x) = most.filter(|x| *x < big * (1.0 - 1e-9) && caps.min_bet != Some(MinBet::By(Unbound::None))) {
            return Err(theta_runtime::fault::said::max_bet(name).text(format!("caps.{name} {x}: less than the smallest bet, one big blind ({big}), so nobody could bet. Give a larger {name}, or no bet sizes")));
        }
    }
    match caps.min_bet {
        // (A double's own error is no smaller bet: a third of a blind times three.)
        Some(MinBet::Chips(x)) if x < big * (1.0 - 1e-9) => Err(theta_runtime::fault::said::min_bet().text(format!(
            "caps.min_bet {x}: less than the big blind, {big}. No-limit hold'em's smallest bet is one big blind: leave min_bet out for that, or give a larger one (\"none\": a tree without a smallest bet, as PioSolver builds)"
        ))),
        Some(_) => Ok(()),
        None => {
            let games = asked.cash.as_deref().and_then(crate::cash::find).and_then(|g| g.min_bet).unwrap_or(0.0);
            let smallest = json!(games.max(big * crate::defaults::now().smallest_bet));
            if let Some(spot) = args.as_object_mut() {
                match spot.entry("caps").or_insert(Value::Null) {
                    Value::Object(caps) => drop(caps.insert("min_bet".into(), smallest)),
                    caps => *caps = json!({"min_bet": smallest}),
                }
            }
            Ok(())
        }
    }
}

/// `caps.min_bet`, for the operations' schemas.
pub fn schema() -> Value {
    json!({"type": ["number", "string"], "description": "The smallest bet, and the least a raise goes up by, in chips; a raise also goes up by at least the last bet or raise (all-in for less stays allowed). Left out: one big blind where big_blind (or a cash game) is given, the game's own where that is larger; without a big blind, and with a pio_* algorithm or HRC's rules, there is no smallest bet. Less than the big blind is refused. \"none\": no smallest bet and no smallest raise, for a tree that has to equal PioSolver's."})
}

/// What a new solve says where the smallest bet made its tree another one than its sizes alone give (theta-postflop `smallest_bet_matters`).
/// None: the smallest bet is not the rule's (a call that names no big blind and types one, a game's own).
pub fn lifted(chips: Option<f64>, blinds: Blinds) -> Option<String> {
    let chips = chips.filter(|x| blinds.named && *x == blinds.big)?;
    Some(format!("sizes below no-limit's smallest bet ({chips} chips) or smallest raise are played as that: another tree than a file or an answer has that was solved before Theta had this rule (2026-12-30)"))
}

/// The smallest bet a spot was built with, for an answer's text.
pub fn in_words(chips: f64) -> String {
    format!("smallest bet {chips} chips, raises by at least the last bet or raise")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(mut v: Value) -> Value {
        fill(&mut v).unwrap();
        v.pointer("/caps/min_bet").cloned().unwrap_or_default()
    }

    /// HRC's rules, which the tests of this crate run by, fill in nothing (tests/min_bet.rs of theta-api has the program's own).
    #[test]
    fn hrcs_rules_and_a_word_fill_in_nothing() {
        if theta_preflop::compat::hrc() {
            assert_eq!(filled(json!({"big_blind": 2})), Value::Null);
            assert_eq!(filled(json!({"big_blind": 2, "caps": {"min_bet": 1}})), json!(1));
        }
        let read = |v: Value| serde_json::from_value::<MinBet>(v).map(MinBet::chips).ok();
        assert_eq!([read(json!(2)), read(json!("none")), read(json!("off"))], [Some(Some(2.0)), Some(None), None]);
        assert_eq!(json!(MinBet::By(Unbound::None)), json!("none"));
    }
}
