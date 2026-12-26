//! The blinds of a spot, `small_blind` and `big_blind` at the top of every operation that takes one (two players, three and more, a report's `spot`): what
//! a chip is worth. Every file says them and opens in their unit. Under chip EV they change no answer; the payout models that play the next hands (FGS,
//! continuation) and the folding charts' depth (`seats`) go by them.

use serde_json::{json, Map, Value};
use theta_preflop::grain::Grain;
use theta_runtime::fault::said;

/// In the spot's chips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blinds {
    pub small: f64,
    pub big: f64,
    /// The call, or its cash game, names them; else they are the program's.
    pub named: bool,
}

impl Blinds {
    /// What a call names, the rest filled in (`crate::defaults`): the only place that does. A big blind alone has the small blind that the default one has of its own.
    pub fn filled(small: Option<f64>, big: Option<f64>) -> Result<Blinds, String> {
        let d = crate::defaults::now();
        let (small, big, named) = match (small, big) {
            (None, None) => (d.small_blind, d.big_blind, false),
            (small, Some(big)) => (small.unwrap_or(big * d.small_blind / d.big_blind), big, true),
            (Some(_), None) => return Err(said::blinds("big_blind").text("small_blind without big_blind: give both, in the spot's chips")),
        };
        checked(small, big)?;
        Ok(Blinds { small, big, named })
    }

    /// Of a spot's arguments; its cash game's where it names none.
    pub fn of(spot: &Value) -> Result<Blinds, String> {
        let number = |k: &str| match &spot[k] {
            Value::Null => Ok(None),
            v => v.as_f64().map(Some).ok_or_else(|| said::blinds(k).text(format!("'{k}' must be a number"))),
        };
        let (small, big) = (number("small_blind")?, number("big_blind")?);
        match spot["cash"].as_str().filter(|_| small.is_none() && big.is_none()) {
            Some(name) => crate::cash::require(name).and_then(|p| Blinds::filled(Some(p.small_blind), Some(p.big_blind))),
            None => Blinds::filled(small, big),
        }
    }

    /// Of a list a file holds.
    pub fn of_a_list(small: f64, big: f64, given: bool) -> Result<Blinds, String> {
        checked(small, big)?;
        Ok(Blinds { small, big, named: given })
    }

    /// Into the spot a file gives back: the list's where the call named them. Filled-in ones are left out there, as they were in the call: named, they
    /// would say more than it did (the charts of a table's folded players go by blinds that somebody named).
    pub fn put_back(self, spot: &mut Value) {
        if self.named {
            self.put(spot);
        } else if let Some(m) = spot.as_object_mut() {
            ["small_blind", "big_blind"].iter().for_each(|k| drop(m.shift_remove(*k)));
        }
    }

    /// Into a spot's arguments, whatever they say.
    pub fn put(self, spot: &mut Value) {
        (spot["small_blind"], spot["big_blind"]) = (json!(self.small), json!(self.big));
    }

    /// One of them in parts of a chip. `next_hands`: a model that plays them, for which a blind of no part would be another game.
    pub fn units(self, blind: f64, grain: Grain, next_hands: bool) -> Result<i64, String> {
        match grain.units(blind) {
            0 if blind > 0.0 && next_hands => Err(said::blinds("big_blind").text(format!("a blind of {blind} is less than {} of a chip, the smallest amount this hand can hold", grain.smallest()))),
            0 if blind > 0.0 => Ok(1),
            u => Ok(u),
        }
    }

    /// The blinds the program fills in.
    pub fn are_the_default(self) -> bool {
        let d = crate::defaults::now();
        (self.small, self.big) == (d.small_blind, d.big_blind)
    }
}

/// Blinds a hand can have.
pub fn checked(small: f64, big: f64) -> Result<(), String> {
    let good = big.is_finite() && big > 0.0 && (0.0..=big).contains(&small);
    if good { Ok(()) } else { Err(said::blinds("big_blind").text(format!("blinds of {small} and {big}: a big blind above 0 and a small blind from 0 to the big one, in chips"))) }
}

/// The two arguments, for the operations' schemas.
pub fn schema(properties: &mut Value) {
    let d = &crate::defaults::TODAY;
    properties["small_blind"] = json!({"type": "number", "minimum": 0, "description": format!("The small blind, in the spot's chips (default {}; half the big blind where only that is given).", d.small_blind)});
    properties["big_blind"] = json!({"type": "number", "exclusiveMinimum": 0, "description": format!("The big blind, in the spot's chips (default {}): 1/3 and 2500/5000 are given as they are. It says what a chip is worth, in every file too. It changes no answer under chip EV; fgs and continuation play the next hands at these blinds, and seats (which needs it named, or depth_bb) reads the depth of its charts by it.", d.big_blind)});
}

/// What a solve that plays the next hands says where nobody named the blinds.
pub fn not_named() -> String {
    let d = crate::defaults::now();
    format!("small_blind and big_blind are not given: the hands that follow are played at {}/{}", d.small_blind, d.big_blind)
}

/// The same where it names no ante; one of 0 is an answer.
pub const NO_ANTE: &str = "no ante given: the hands that follow are played without one";

/// For the solve cache's key: the blinds of a spot as the solve fills them in; the default ones not at all where no answer goes by them: one question, whoever names them. (FGS and
/// continuation always name them: until 2026-12-26 they took a tenth of the pot.)
pub fn as_one_question(spot: &mut Map<String, Value>) {
    let next_hands = spot.get("equity").is_some_and(|e| e["model"] == "fgs" || e["model"] == "continuation");
    let mut said = Value::Object(std::mem::take(spot));
    if let Ok(b) = Blinds::of(&said) {
        Blinds { named: next_hands || !b.are_the_default(), ..b }.put_back(&mut said);
    }
    if let Value::Object(m) = said {
        *spot = m;
    }
}
