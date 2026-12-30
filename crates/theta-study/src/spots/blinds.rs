//! The blinds and the ante of a spot, `small_blind`, `big_blind`, `ante` and `ante_type` at the top of every operation that takes one (two players, three and more, a report's `spot`): what
//! a chip is worth. Every file says them and opens in their unit. Under chip EV and ICM they change no answer; the payout models that play the next hands (FGS,
//! continuation) and the folding charts' depth (`seats`) go by them.
//!
//! The ante is never guessed (the owner, 2026-12-26): where it changes the answer, a call that does not say it is refused ([`ante_is_said`], `nash` too).

use serde_json::{json, Map, Value};
use crate::equity::AnteKind;
use theta_preflop::grain::Grain;
use theta_preflop::named::ante_type;
use theta_runtime::fault::said;

/// In the spot's chips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blinds {
    pub small: f64,
    pub big: f64,
    /// The call, or its cash game, names them; else they are the program's.
    pub named: bool,
    /// Chips; None: nobody said (0 is "none").
    pub ante: Option<f64>,
    /// Of an ante above 0, now or at the raised level; None: nobody said.
    pub ante_type: Option<AnteKind>,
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
        Ok(Blinds { small, big, named, ante: None, ante_type: None })
    }

    /// With the ante a call gives, or none.
    pub fn with_ante(self, ante: Option<f64>, kind: Option<AnteKind>) -> Result<Blinds, String> {
        if let Some(a) = ante.filter(|a| !(a.is_finite() && *a >= 0.0)) {
            return Err(said::blinds("ante").text(format!("an ante of {a}: chips, 0 for none")));
        }
        ante_is_said(ante, kind, None, false)?;
        Ok(Blinds { ante, ante_type: kind, ..self })
    }

    /// The same for a model that plays the next hands ([`ante_is_said`]); `next_level`: the ante of the raised level, as far as the call has one and says it.
    pub fn for_next_hands(self, next_level: Option<Option<f64>>) -> Result<(), String> {
        ante_is_said(self.ante, self.ante_type, next_level, true)
    }

    /// Of a spot's arguments; its cash game's where it names none.
    pub fn of(spot: &Value) -> Result<Blinds, String> {
        let number = |k: &str| match &spot[k] {
            Value::Null => Ok(None),
            v => v.as_f64().map(Some).ok_or_else(|| said::blinds(k).text(format!("'{k}' must be a number"))),
        };
        let (small, big, ante) = (number("small_blind")?, number("big_blind")?, number("ante")?);
        let kind = match &spot["ante_type"] {
            Value::Null => None,
            k => Some(serde_json::from_value(k.clone()).map_err(|e| said::blinds("ante_type").text(format!("ante_type: {e}")))?),
        };
        // (A cash game has no ante.)
        let ante = ante.or(spot["cash"].is_string().then_some(0.0));
        let blinds = match spot["cash"].as_str().filter(|_| small.is_none() && big.is_none()) {
            Some(name) => crate::cash::require(name).and_then(|p| Blinds::filled(Some(p.small_blind), Some(p.big_blind))),
            None => Blinds::filled(small, big),
        }?;
        blinds.with_ante(ante, kind)
    }

    /// Of a list a file holds.
    pub fn of_a_list(small: f64, big: f64, given: bool, ante: Option<f64>, kind: &Option<String>) -> Result<Blinds, String> {
        checked(small, big)?;
        let kind = kind.as_ref().map(|k| KINDS.into_iter().find(|a| ante_type((*a).into()) == k).ok_or_else(|| format!("no way to post an ante: {k}"))).transpose()?;
        let list = Blinds { small, big, named: given, ante: None, ante_type: None }.with_ante(ante, kind);
        list.map_err(|e| said::file_unreadable("This file").text(format!("the list's ante and ante_type: {e}")))
    }

    /// Of a list whose payoffs play the next hands ([`Self::for_next_hands`]): an ante nobody said is no ante of 0, and an amount says who posts it.
    pub fn plays_on(self, next_level: Option<f64>) -> Result<(), String> {
        self.for_next_hands(next_level.map(Some)).map_err(|e| said::file_unreadable("This file").text(format!("the list's payoffs play the next hands: {e}")))
    }

    /// The big blind for a file's summary: null where nobody named it.
    pub fn big_if_named(self) -> Option<f64> {
        self.named.then_some(self.big)
    }

    /// `ante_type` as a list has it: null where nobody said who posts it, as nothing is posted.
    pub fn kind_of_a_list(self) -> Option<String> {
        self.ante_type.map(|k| ante_type(k.into()).into())
    }

    /// [`Self::put_back`] into typed settings.
    pub fn say(self, small: &mut Option<f64>, big: &mut Option<f64>, ante: &mut Option<f64>, kind: &mut Option<AnteKind>, equity: Option<&Value>) {
        (*small, *big) = if self.named { (Some(self.small), Some(self.big)) } else { (None, None) };
        (*ante, *kind) = (self.ante, self.kind_said(equity));
    }

    /// Who posts the ante, where that is more than is understood.
    fn kind_said(self, equity: Option<&Value>) -> Option<AnteKind> {
        let raised = equity.is_some_and(|e| e["next_level"]["ante"].as_f64() > Some(0.0));
        self.ante_type.filter(|k| self.ante.is_some_and(|a| a > 0.0 || raised || *k != AnteKind::Regular))
    }

    /// Into the spot a file gives back: the list's where the call named them. Filled-in ones are left out there, as they were in the call: named, they
    /// would say more than it did (the charts of a table's folded players go by blinds that somebody named).
    pub fn put_back(self, spot: &mut Value) {
        if self.named {
            self.put(spot);
        } else if let Some(m) = spot.as_object_mut() {
            ["small_blind", "big_blind"].iter().for_each(|k| drop(m.shift_remove(*k)));
        }
        if let Some(m) = spot.as_object_mut() {
            ["ante", "ante_type"].iter().for_each(|k| drop(m.shift_remove(*k)));
        }
        if let Some(a) = self.ante {
            spot["ante"] = json!(a);
            if let Some(kind) = self.kind_said(spot.get("equity")) {
                spot["ante_type"] = json!(kind);
            }
        }
    }

    /// Into a spot's arguments, whatever they say.
    pub fn put(self, spot: &mut Value) {
        (spot["small_blind"], spot["big_blind"]) = (json!(self.small), json!(self.big));
    }

    /// A blind or the ante in parts of a chip. `next_hands`: a model that plays them, for which a blind of no part would be another game.
    pub fn units(self, blind: f64, grain: Grain, next_hands: bool) -> Result<i64, String> {
        match grain.units(blind) {
            0 if blind > 0.0 && next_hands => Err(said::blinds("big_blind").text(format!("{blind} as a blind or ante is less than {} of a chip, the smallest amount this hand can hold", grain.smallest()))),
            0 if blind > 0.0 => Ok(1),
            u => Ok(u),
        }
    }
}

const KINDS: [AnteKind; 3] = [AnteKind::Regular, AnteKind::BbAnteFirst, AnteKind::BbBlindFirst];

/// Blinds a hand can have.
pub fn checked(small: f64, big: f64) -> Result<(), String> {
    let good = big.is_finite() && big > 0.0 && (0.0..=big).contains(&small);
    if good { Ok(()) } else { Err(said::blinds("big_blind").text(format!("blinds of {small} and {big}: a big blind above 0 and a small blind from 0 to the big one, in chips"))) }
}

/// The arguments, for the operations' schemas; with `rules`, which every spot takes too.
pub fn schema(properties: &mut Value) {
    let d = &crate::defaults::TODAY;
    properties["rules"] = crate::rules::schema();
    properties["parts_of_a_chip"] = crate::equity::parts_schema();
    properties["small_blind"] = json!({"type": "number", "minimum": 0, "description": format!("The small blind, in the spot's chips (default {}; half the big blind where only that is given).", d.small_blind)});
    properties["big_blind"] = json!({"type": "number", "exclusiveMinimum": 0, "description": format!("The big blind, in the spot's chips (default {}): 1/3 and 2500/5000 are given as they are. It says what a chip is worth, in every file too. It changes no answer under chip EV; fgs and continuation play the next hands at these blinds, and seats (which needs it named, or depth_bb) reads the depth of its charts by it.", d.big_blind)});
    properties["ante"] = json!({"type": "number", "minimum": 0, "description": "The ante, in the spot's chips; 0: none. Its chips are in the pot already: it changes no answer under chip EV and ICM, and may be left out there by a call that saves nothing (such an answer is not kept in the solve cache). Every file says it, so a call that saves needs it. fgs and continuation play the next hands with it: there it has to be given."});
    properties["ante_type"] = json!({"type": "string", "enum": ["regular", "bb_ante_first", "bb_blind_first"], "description": "Who posts the ante, as in nash: every player (regular), or the big blind for the whole table, before or after the blind. To be given with every ante above 0, also where only equity.next_level has one."});
}

/// What a solve that plays the next hands says where nobody named the blinds.
pub fn not_named() -> String {
    let d = crate::defaults::now();
    format!("small_blind and big_blind are not given: the hands that follow are played at {}/{}", d.small_blind, d.big_blind)
}

/// Refuses a call that leaves something about an ante to be guessed: `ante` and `kind` as it gives them, `next_level` the ante of a raised level (None: there is no
/// such level; Some(None): it does not say). `needed`: the answer goes by the ante (a hand before the flop, a model that plays the next hands).
pub fn ante_is_said(ante: Option<f64>, kind: Option<AnteKind>, next_level: Option<Option<f64>>, needed: bool) -> Result<(), String> {
    if ante.is_none() && kind.is_some() {
        return Err(said::ante("ante").text("ante_type without ante: give its size too, in chips (0: none)"));
    }
    if ante.is_none() && needed {
        return Err(said::ante("ante").text("ante is not given: say the ante, in chips (0 for none)"));
    }
    if next_level == Some(None) {
        return Err(said::ante("equity.next_level.ante").text("next_level.ante is not given: say the ante of the raised level, in chips (0 for none)"));
    }
    let above = |x: Option<f64>| x.is_some_and(|x| x > 0.0);
    if kind.is_none() && (above(ante) || above(next_level.flatten())) {
        let which = if above(ante) { "an ante" } else { "an ante at the raised level" };
        return Err(said::ante("ante_type").text(format!(
            "{which} without ante_type: say who posts it: regular (every player), bb_blind_first or bb_ante_first (the big blind for the table, after or before the blind)"
        )));
    }
    Ok(())
}

/// Every file says the ante of its hand (the owner, 2026-12-26: 0 is fine, blank is not), so what writes one asks for it before it solves.
pub fn for_a_file(ante: Option<f64>) -> Result<(), String> {
    if ante.is_none() {
        return Err(said::ante("ante").text("ante is not given, and a file says the ante of its hand: say it, in chips (0 for none), with ante_type above 0"));
    }
    Ok(())
}

/// The same of a list that a file holds: null is no ante of 0.
pub fn of_a_file(ante: Option<f64>) -> Result<(), String> {
    for_a_file(ante).map_err(|_| said::file_unreadable("This file").text("the list's ante is null: a file says the ante of its hand, in chips (0 for none). Solve the spot again with its ante and save that"))
}

/// For the solve cache's key: the blinds and the ante of a spot as the solve reads them. Named, they are another question than left out, also where they are
/// the same: the cache keeps the solve's file and its warnings, which say it.
pub fn as_a_question(spot: &mut Map<String, Value>) {
    let next_hands = spot.get("equity").is_some_and(|e| e["model"] == "fgs" || e["model"] == "continuation");
    let mut said = Value::Object(std::mem::take(spot));
    if let Ok(b) = Blinds::of(&said) {
        b.put_back(&mut said);
        if next_hands && !b.named {
            // (By their numbers: until 2026-12-26 such a solve took a tenth of the pot.)
            said["blinds_filled_in"] = json!([b.small, b.big]);
        }
    }
    if let Value::Object(m) = said {
        *spot = m;
    }
}

/// Why the solve cache keeps no answer without an ante: it keeps the solve's file, and every file says its ante.
pub const ANTE_UNSAID: &str = "the call does not say its ante (ante, 0 for none), and the cache keeps files, which say it";

pub fn ante_unsaid(name: &str, args: &Value) -> bool {
    matches!(name, "postflop_solve" | "postflop_solve_multiway") && args["ante"].is_null() && !args["cash"].is_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blind that the call names is the call's, its cash game named or not.
    #[test]
    fn a_blind_that_is_named_wins_over_the_cash_games() {
        let of = |v: Value| Blinds::of(&v).map(|b| (b.small, b.big)).unwrap();
        assert_eq!(of(json!({"cash": "wa-1-3"})), (1.0, 3.0));
        assert_eq!(of(json!({"cash": "wa-1-3", "big_blind": 10})).1, 10.0);
        assert_eq!(of(json!({"cash": "wa-1-3", "small_blind": 2, "big_blind": 10})), (2.0, 10.0));
    }
}
