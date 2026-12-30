//! A hand as `import_hands` gives it (`theta_history::view::hand_json`), as far as My Hands reads it. A hand without one of these names is not read as one
//! with nothing there: it is an error.

use crate::equity::AnteKind;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone)]
pub struct Hand {
    pub site: String,
    pub id: Option<String>,
    pub date: Option<String>,
    /// In the order they act before the flop.
    pub players: Vec<Player>,
    pub hero: Option<usize>,
    pub big_blind: f64,
    pub small_blind: f64,
    pub ante: f64,
    /// None: there is none, or the hand does not say who posted it.
    pub ante_type: Option<AnteKind>,
    /// What each posted, of a hand that is not solvable.
    pub antes: Option<Vec<f64>>,
    /// Played with a dead small blind.
    pub skip_sb: bool,
    /// Flop, turn and river as dealt.
    pub board: Vec<String>,
    pub actions: Vec<Act>,
    /// Why no solve would have its pot.
    pub not_solvable: Option<String>,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Player {
    pub name: String,
    pub seat: i32,
    pub stack: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounty: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cards: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Act {
    /// 0: before the flop.
    pub street: usize,
    pub player: usize,
    pub action: Does,
    /// Of a call the chips it adds, of a raise the total on the street.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_in: Option<bool>,
}

/// (A hand history's raise is a bet where nobody has bet on the street yet.)
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    Fold,
    Check,
    Call,
    Raise,
}

impl Act {
    pub fn chips(&self) -> f64 {
        self.amount.unwrap_or(0.0)
    }

    pub fn is_all_in(&self) -> bool {
        self.all_in == Some(true)
    }
}

impl Hand {
    pub fn count(&self) -> usize {
        self.players.len()
    }

    pub fn id(&self) -> &str {
        self.id.as_deref().unwrap_or("")
    }

    pub fn date(&self) -> &str {
        self.date.as_deref().unwrap_or("")
    }

    pub fn preflop(&self) -> impl Iterator<Item = &Act> {
        self.actions.iter().filter(|a| a.street == 0)
    }
}

/// A hand of a test: `v` with what it leaves out as a hand without it has it.
#[cfg(test)]
pub fn of_a_test(mut v: serde_json::Value) -> Hand {
    let rest = serde_json::json!({"site": "", "id": null, "date": null, "hero": null, "players": [], "big_blind": 0.0, "small_blind": 0.0, "ante": 0.0, "skip_sb": false, "board": [], "actions": [], "text": ""});
    let fill = |v: &mut serde_json::Value, rest: serde_json::Value| {
        for (k, x) in rest.as_object().unwrap() {
            v.as_object_mut().unwrap().entry(k.clone()).or_insert(x.clone());
        }
    };
    fill(&mut v, rest);
    v["players"].as_array_mut().unwrap().iter_mut().for_each(|p| fill(p, serde_json::json!({"name": "", "seat": 0, "stack": 0.0})));
    serde_json::from_value(v).unwrap()
}
