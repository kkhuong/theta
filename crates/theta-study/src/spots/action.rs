//! An action at a decision: what every answer says of one ([`Action`]), how often it is taken and what it is worth there ([`Taken`]), and a decision with its
//! actions as the program reads them ([`Node`]). Written into the answers by these structs, and read back by them where an operation takes another's answer.

use super::engine::NodeKind;
use super::{fmt_num, fmt_pct, mean, street_chips, Spot, CHIPS_APART};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use theta_runtime::error::Error;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Fold,
    Check,
    Call,
    Bet,
    Raise,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Action {
    /// Its step in a path ("b33").
    pub token: String,
    pub action: Kind,
    /// Of a bet or a raise, as all below but the label (a call has its amount).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allin: Option<bool>,
    /// The chips it puts in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    /// The player's chips since the root, and on this street: a bet's size, a raise's "raise to" (GTO Wizard's and Pio's raise label).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub street_to: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pct_pot: Option<f64>,
    /// The menu name: `b33` (33 % of the pot) or `r55` (the call plus 55 % of the pot after calling).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    pub label: String,
}

impl Action {
    /// What the child `tok` of a decision means. `street0`: each player's chips since the root when the street began (`street_chips`).
    fn of(tok: &str, player: usize, pot: f64, inv: [f64; 2], stack: f64, street0: f64) -> Action {
        let max = inv[0].max(inv[1]);
        let to_call = max - inv[player];
        let plain = |action, amount: Option<f64>, label: String| Action { token: tok.into(), action, allin: None, amount, to: None, street_to: None, pct_pot: None, size: None, label };
        match tok {
            "f" => plain(Kind::Fold, None, "Fold".into()),
            "c" if to_call > CHIPS_APART => plain(Kind::Call, Some(to_call), format!("Call {}", fmt_num(to_call))),
            "c" => plain(Kind::Check, None, "Check".into()),
            t => {
                // A token has two decimals; the all-in of a stack with more (17.0625: b17.06) is of the stack.
                let jam = t.strip_prefix('b').is_some_and(|x| x == theta_postflop::tree::fmt_chips(stack));
                let to: f64 = if jam { stack } else { t.trim_start_matches('b').parse().unwrap_or(0.0) };
                let extra = to - max;
                let base = pot + inv[0] + inv[1] + to_call;
                let pct = if base > 0.0 { extra / base * 100.0 } else { 0.0 };
                let raise = to_call > CHIPS_APART;
                let allin = to >= stack - CHIPS_APART;
                let amount = to - inv[player];
                let street_to = to - street0;
                let label = if allin {
                    format!("All-in {}", fmt_num(amount))
                } else if raise {
                    // Raise to the street total (a re-raise showed the chips added: "Raise 80" for a raise to 90 after a
                    // 10 bet, before 2026-12-22).
                    format!("Raise {} ({:.0}%)", fmt_num(street_to), pct)
                } else {
                    format!("Bet {} ({:.0}%)", fmt_num(amount), pct)
                };
                let size = if allin { "allin".to_string() } else { format!("{}{}", if raise { 'r' } else { 'b' }, fmt_pct(pct)) };
                let action = if raise { Kind::Raise } else { Kind::Bet };
                Action { allin: Some(allin), to: Some(to), street_to: Some(street_to), pct_pot: Some(pct), size: Some(size), ..plain(action, Some(amount), label) }
            }
        }
    }

    /// The same action on every board: "check", "bet 75", "raise 100", "allin", "call", "fold".
    pub fn key(&self) -> String {
        match self.action {
            _ if self.is_allin() => "allin".into(),
            Kind::Bet => format!("bet {:.0}", self.pct_pot.unwrap_or(0.0)),
            Kind::Raise => format!("raise {:.0}", self.pct_pot.unwrap_or(0.0)),
            Kind::Fold => "fold".into(),
            Kind::Check => "check".into(),
            Kind::Call => "call".into(),
        }
    }

    pub fn is_allin(&self) -> bool {
        self.allin == Some(true)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Taken {
    #[serde(flatten)]
    pub action: Action,
    /// None: nobody gets there.
    pub frequency: Option<f64>,
    /// Some(None): no hand has an EV; None: not measured.
    #[serde(default, deserialize_with = "said", skip_serializing_if = "Option::is_none")]
    pub ev: Option<Option<f64>>,
}

impl Taken {
    /// Whether the play after it is solved: a fold, or an action the range takes often enough for both players to have learned it.
    pub fn is_solved(&self) -> bool {
        self.action.action == Kind::Fold || crate::why::split::is_learned(self.frequency.unwrap_or(0.0))
    }
}

pub(crate) fn said<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

/// A hand at a decision, by its place among the 1326.
pub(crate) struct Hand {
    pub at: usize,
    pub weight: f64,
    pub equity: Option<f64>,
    /// How often it takes each action.
    pub strategy: Vec<f64>,
    /// NaN where the hand never takes the action.
    pub action_ev: Vec<f64>,
}

/// A node's report (`read_node`), and what the program itself reads of it.
pub(crate) struct Node {
    pub json: Value,
    pub path: String,
    /// The actions from the root in words.
    pub line: Vec<String>,
    pub kind: NodeKind,
    pub actions: Vec<Taken>,
    /// Only where the hands were asked for.
    pub hands: Vec<Hand>,
    /// OOP's and IP's.
    pub values: [Worth; 2],
    pub rows: [Rows; 2],
    /// How many hands each has there, and how often they are dealt against the other's: what an average of EVs over several nodes goes by.
    pub combos: [f64; 2],
    pub dealt: [f64; 2],
    /// (0 but at a decision, as `to_call`.)
    pub behind: [f64; 2],
    pub to_call: f64,
    /// The pot in the unit of the EVs (0 but at a decision).
    pub pot_value: f64,
    /// Under payouts, what the pot is worth to the player to act (`equity::pot_swing`): what the quiz holds a loss against.
    pub pot_swing: Option<f64>,
    /// The pot EQR divides by, of each player (NaN but at a decision).
    pub eqr_pot: [f64; 2],
    /// Nodelocked by one of Theta's operations.
    pub locked: bool,
    /// Nodelocked to shares of the range, and another range gets here now (`set_shares`).
    pub shares_note: Option<String>,
    /// "payout" or "chips".
    pub ev_units: &'static str,
    /// How many can be dealt, where one is.
    pub cards: usize,
    /// As a text answer says it.
    pub text: String,
}

/// What a player's range is worth at a node, or one kind of hand in it: averages weighted by reach x matchups.
#[derive(Serialize, Clone, Default)]
pub(crate) struct Worth {
    pub ev: Option<f64>,
    pub eq: Option<f64>,
    pub eqr: Option<f64>,
    /// Of a kind of hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combos: Option<f64>,
    /// Under a payout model: the chip EV EQR comes from (Some(None): none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip_ev: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icm_units: Option<Value>,
}

/// A player's 1326 hands at a node, NaN where one has no value.
#[derive(Default)]
pub(crate) struct Rows {
    pub range: Vec<f64>,
    pub ev: Option<Vec<f64>>,
    pub equity: Option<Vec<f64>>,
    /// How often each hand is dealt there: reach x the opponent's combos it leaves.
    pub dealt: Vec<f64>,
}

impl NodeKind {
    /// As an answer says it.
    pub fn name(&self) -> &'static str {
        match self {
            NodeKind::Decision { .. } => "decision",
            NodeKind::Chance { .. } => "chance",
            NodeKind::End { .. } => "end",
        }
    }
}

/// A decision: who acts, the pot at the hand's beginning and the chips of each since then.
pub(super) struct DecisionAt {
    pub player: usize,
    pub pot: f64,
    pub invested: [f64; 2],
}

impl DecisionAt {
    /// Chips in the pot, bets of this street too.
    pub fn pot_now(&self) -> f64 {
        self.pot + self.invested[0] + self.invested[1]
    }

    /// The chips a call puts in (0: there is no bet to call).
    pub fn to_call(&self) -> f64 {
        self.invested[1 - self.player] - self.invested[self.player]
    }
}

impl Spot {
    pub(super) fn decision_at(&mut self, path: &str) -> Result<DecisionAt, Error> {
        match self.node(path)? {
            NodeKind::Decision { player, pot, invested, .. } => Ok(DecisionAt { player, pot, invested }),
            NodeKind::Chance { .. } => Err("nobody acts at the end of this line: a card comes here. Add it to the line, such as 7c".into()),
            NodeKind::End { .. } => Err("nobody acts at the end of this line: the hand is over there (a fold, a showdown or an all-in that was called). End the line one step earlier".into()),
        }
    }

    /// What `chips` of a pot are worth in the unit of the EVs: prize money under a payout model (the root's value per chip).
    pub(super) fn worth_of(&self, chips: f64) -> f64 {
        if self.general { chips * self.scale / self.pot } else { chips }
    }

    /// Under payouts, what the pot of `pot_now` chips is worth to `player` where each has put `invested` in since the spot began (`equity::pot_swing`).
    pub(super) fn pot_swing(&self, player: usize, invested: [f64; 2], pot_now: f64) -> Result<Option<f64>, Error> {
        let Some(payoffs) = &self.payoffs else { return Ok(None) };
        let behind = [0, 1].map(|who| payoffs.start()[who] - invested[who]);
        payoffs.pot_swing(player, behind, pot_now)
    }

    /// The actions at the decision `path`, in the order of its strategy's rows.
    pub(super) fn actions(&mut self, path: &str) -> Result<Vec<Action>, String> {
        let at = self.decision_at(path)?;
        Ok(self.children(path)?.iter().map(|c| self.action(path, c, at.player, at.pot, at.invested)).collect())
    }

    /// One of them, at a decision that is known.
    pub(super) fn action(&self, path: &str, tok: &str, player: usize, pot: f64, invested: [f64; 2]) -> Action {
        Action::of(tok, player, pot, invested, self.tree_stack, street_chips(path))
    }
}

/// How often each action is taken by the hands `of` of a range.
pub(super) fn taken(actions: Vec<Action>, strat: &[Vec<f64>], range: &[f64], of: &[usize]) -> Vec<Taken> {
    actions.into_iter().enumerate().map(|(k, action)| Taken { action, frequency: strat.get(k).and_then(|r| mean(r, range, of)), ev: None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What an answer says of an action is read back as it was, by the same names; one misspelled or missing is refused.
    #[test]
    fn an_action_is_read_as_it_was_written() {
        for (tok, inv, size) in [("f", [10.0, 0.0], None), ("c", [10.0, 0.0], None), ("c", [0.0, 0.0], None), ("b10", [0.0, 0.0], Some("b50")), ("b30", [0.0, 10.0], Some("r50")), ("b40", [10.0, 0.0], Some("allin"))] {
            let action = Action::of(tok, if inv[0] > 0.0 { 1 } else { 0 }, 20.0, inv, 40.0, 0.0);
            assert_eq!(action.size.as_deref(), size, "{action:?}");
            for ev in [None, Some(None), Some(Some(1.5))] {
                let t = Taken { action: action.clone(), frequency: Some(0.25), ev };
                let said = json!(t);
                assert_eq!(Taken::deserialize(&said).unwrap(), t);
                for name in ["token", "action", "label"] {
                    let mut less = said.clone();
                    less.as_object_mut().unwrap().remove(name);
                    assert!(Taken::deserialize(&less).is_err(), "{name}");
                }
            }
        }
    }
}
