//! The answer of `my_hands`, written and (by Practice, which deals its decisions again) read by one definition. A review comes from outside there and may be
//! an older one: what Practice needs has to be in it, by its name; what it only hands on may be missing. (`Option::deserialize`: null is a value, a name that is not there is an error.)

use theta_runtime::quality::Quality;

/// Why nobody knows how good the charts of push or fold are that hands are reviewed with.
pub const PUSH_OR_FOLD: &str = "the push or fold charts come from a fixed number of steps, as HRC's do, and are not measured (nash solves one such hand and measures it)";
use super::hand::{Act, Player};
use crate::equity::AnteKind;
use serde::de::{Deserializer, Error};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
}

impl Street {
    /// By how many times cards were dealt before it.
    pub fn of(boards: usize) -> Street {
        [Street::Preflop, Street::Flop, Street::Turn, Street::River][boards.min(3)]
    }

    pub fn name(self) -> &'static str {
        ["preflop", "flop", "turn", "river"][self as usize]
    }
}

/// A graded decision of the hero.
#[derive(Serialize, Clone)]
#[serde(untagged)]
pub enum Decision {
    Preflop(Box<PushFold>),
    Postflop(Box<Postflop>),
}

impl<'de> Deserialize<'de> for Decision {
    /// By its street, so that what is wrong is said of the one it is.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Decision, D::Error> {
        #[derive(Deserialize)]
        struct At {
            street: Street,
        }
        let v = Value::deserialize(d)?;
        match At::deserialize(&v).map_err(Error::custom)?.street {
            Street::Preflop => PushFold::deserialize(v).map(|p| Decision::Preflop(Box::new(p))),
            _ => Postflop::deserialize(v).map(|p| Decision::Postflop(Box::new(p))),
        }
        .map_err(Error::custom)
    }
}

/// A push, or a call of one, by the push/fold ranges.
#[derive(Serialize, Deserialize, Clone)]
pub struct PushFold {
    pub hand: String,
    pub date: String,
    pub street: Street,
    pub spot: String,
    pub position: String,
    pub cards: String,
    pub class: String,
    pub action: String,
    pub best: String,
    pub verdict: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub loss_bb: Option<f64>,
    #[serde(default)]
    pub loss: Option<f64>,
    #[serde(default)]
    pub units: String,
    #[serde(default)]
    pub prizes_per_bb: Option<f64>,
    #[serde(default)]
    pub range: String,
    /// What the play gained over the other action in bb (negative: lost); chip EV only, null under ICM.
    #[serde(default)]
    pub edge_bb: Option<f64>,
    pub table: Table,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Postflop {
    pub street: Street,
    pub spot: String,
    pub position: String,
    #[serde(default)]
    pub line: Option<String>,
    pub action: String,
    pub best: String,
    #[serde(default)]
    pub action_chips: String,
    #[serde(default)]
    pub best_chips: String,
    #[serde(default)]
    pub played: String,
    pub verdict: String,
    #[serde(default)]
    pub frequency: Option<f64>,
    #[serde(default)]
    pub ev_loss_bb: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub loss_bb: Option<f64>,
    #[serde(default)]
    pub units: String,
    pub mix: Vec<Mixed>,
    /// The spot for Open in Postflop, as `postflop_solve` takes it.
    #[serde(default)]
    pub open: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapped: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfr_variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub whys: Vec<Why>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub odds: Option<Odds>,
    pub table: Table,
    /// How good the solve is at this decision, in big blinds; None: of a review from before it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    /// The loss is within what the solve can tell apart.
    #[serde(default)]
    pub too_close: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    #[serde(default, flatten, skip_serializing_if = "Option::is_none")]
    pub prizes: Option<Prizes>,
    pub hand: String,
    pub date: String,
    pub cards: String,
    pub class: String,
}

/// Under ICM: the losses in prize money (`loss_bb` is its big blinds at this pot's prize value per chip).
#[derive(Serialize, Deserialize, Clone)]
pub struct Prizes {
    pub loss: Option<f64>,
    pub ev_loss: Option<f64>,
    pub prizes_per_bb: Option<f64>,
}

/// An action of the solve at the decision, with the hero's cards.
#[derive(Serialize, Deserialize, Clone)]
pub struct Mixed {
    pub label: String,
    /// In Theta's names, and what it is; none: an older review.
    pub name: Option<String>,
    pub kind: Option<MixKind>,
    #[serde(default)]
    pub label_chips: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub frequency: Option<f64>,
    #[serde(default)]
    pub ev: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub ev_bb: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum MixKind {
    Allin,
    Raise,
    Bet,
    Call,
    Check,
    Fold,
}

/// The table as the hero faced it.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Table {
    /// The cards dealt so far.
    #[serde(default)]
    pub board: String,
    /// After the flop: with every bet in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pot_bb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_call_bb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind_bb: Option<f64>,
    /// The decision's place among the hand's actions.
    #[serde(default)]
    pub at: Option<usize>,
    /// The actions since the flop, before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Vec<Step>>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Step {
    pub street: usize,
    pub player: usize,
    pub name: String,
}

/// What a bet or a call gains over a quieter action, in bb (`postflop_why` for the hero's cards).
#[derive(Serialize, Deserialize, Clone)]
pub struct Why {
    pub target: String,
    pub base: String,
    pub solved: bool,
    pub gain_bb: Option<f64>,
    pub kind: String,
    pub bet: String,
    pub frequency: Option<f64>,
    pub parts: serde_json::Map<String, Value>,
    pub who: serde_json::Map<String, Value>,
    pub notes: Vec<String>,
    pub units: String,
    /// A call against the fold: its four parts (value = favourite, draw = underdog that gains, pays = underdog
    /// that loses, bloat = favourite that loses) and a kind of call in `bet`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closes: Option<bool>,
    #[serde(default, flatten, skip_serializing_if = "Option::is_none")]
    pub against: Option<Against>,
}

/// One of `whys`: the hero's action against another.
#[derive(Serialize, Deserialize, Clone)]
pub struct Against {
    pub other: String,
    /// Which of the two the hero played.
    pub yours: String,
    /// EV(yours) - EV(other) for the hero's cards.
    pub edge_bb: Option<f64>,
    pub best: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Odds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallOdds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mdf: Option<Mdf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bluffs: Vec<Bluff>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct CallOdds {
    pub pot: Option<f64>,
    pub call: Option<f64>,
    pub bet: Option<f64>,
    pub before: Option<f64>,
    #[serde(default)]
    pub raise: bool,
    pub pot_odds: Option<f64>,
    pub equity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eqr: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Mdf {
    pub mdf: Option<f64>,
    pub defends: Option<f64>,
    pub calls: Option<f64>,
    pub raises: Option<f64>,
    pub bet: Option<f64>,
    pub before: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Bluff {
    pub action: String,
    pub mine: bool,
    pub best: bool,
    pub risk: Option<f64>,
    pub pot: Option<f64>,
    pub needs: Option<f64>,
    pub folds: Option<f64>,
    pub semi: bool,
}

/// A hand to be played again on the screen.
#[derive(Serialize, Deserialize)]
pub struct Replay {
    pub hand: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub cards: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub position: String,
    pub players: Vec<Player>,
    pub positions: Vec<String>,
    pub hero: usize,
    pub actions: Vec<Replayed>,
    #[serde(default)]
    pub board: Vec<String>,
    pub big_blind: f64,
    pub small_blind: Option<f64>,
    pub ante: Option<f64>,
    pub ante_type: Option<AnteKind>,
    #[serde(default)]
    pub loss_bb: Option<f64>,
    #[serde(default)]
    pub decisions: usize,
    #[serde(default)]
    pub preflop_not_graded: Option<String>,
    /// How it ended.
    #[serde(default)]
    pub end: Value,
}

/// An action with its poker words: a hand history's raise is a bet when nobody has bet on the street (before the flop the big blind is the first bet).
#[derive(Serialize, Deserialize)]
pub struct Replayed {
    #[serde(flatten)]
    pub act: Act,
    pub verb: Verb,
    /// "bets 2 bb", "raises to 7.5 bb", "calls 1.5 bb", "(all-in)", and the same in the hand's chips.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub chips: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Verb {
    Fold,
    Check,
    Call,
    Bet,
    Raise,
}

/// What Practice reads of an answer.
#[derive(Deserialize)]
pub struct Review {
    decisions: Option<Vec<Value>>,
    #[serde(default)]
    pub replays: Vec<Replay>,
}

impl Review {
    pub fn decisions(&self) -> Result<Vec<Decision>, String> {
        let list = self.decisions.as_ref().ok_or("review: a my_hands result (no decisions)")?;
        list.iter().enumerate().map(|(i, d)| Decision::deserialize(d).map_err(|e| format!("review.decisions[{i}]: {e}"))).collect()
    }
}

/// What both kinds of decision say.
pub struct Common<'a> {
    pub hand: &'a str,
    pub date: &'a str,
    pub street: Street,
    pub spot: &'a str,
    pub position: &'a str,
    pub line: Option<&'a str>,
    pub cards: &'a str,
    pub class: &'a str,
    pub action: &'a str,
    pub best: &'a str,
    pub verdict: &'a str,
    pub loss_bb: Option<f64>,
    pub table: &'a Table,
}

impl Decision {
    pub fn common(&self) -> Common<'_> {
        match self {
            Decision::Preflop(p) => Common {
                hand: &p.hand, date: &p.date, street: p.street, spot: &p.spot, position: &p.position, line: None, cards: &p.cards, class: &p.class,
                action: &p.action, best: &p.best, verdict: &p.verdict, loss_bb: p.loss_bb, table: &p.table,
            },
            Decision::Postflop(p) => Common {
                hand: &p.hand, date: &p.date, street: p.street, spot: &p.spot, position: &p.position, line: p.line.as_deref(), cards: &p.cards, class: &p.class,
                action: &p.action, best: &p.best, verdict: &p.verdict, loss_bb: p.loss_bb, table: &p.table,
            },
        }
    }

    /// How good the solve behind it is.
    pub fn quality(&self) -> Quality {
        match self {
            Decision::Postflop(p) => p.quality.clone(),
            Decision::Preflop(_) => None,
        }
        .unwrap_or_else(|| Quality::not_measured(PUSH_OR_FOLD))
    }

    /// EV was lost.
    pub fn missed(&self) -> bool {
        let c = self.common();
        c.loss_bb.is_some_and(|x| x > crate::tolerances::LOSES) || c.verdict == "mistake"
    }
}
