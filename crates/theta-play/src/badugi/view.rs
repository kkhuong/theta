//! What a session shows: plain values for whoever draws the table.

use super::bot::BotKind;
use theta_cards::badugi::{evaluate, hand_text};
use theta_cards::cards::Card;
use theta_draw::rules::{BetAction, Phase, Street};

#[derive(Clone, Debug)]
pub struct HandView {
    pub cards: String,
    pub name: String,
    pub size: u8,
    pub live: u8,
}

pub(super) fn cards_view(cards: [Card; 4]) -> HandView {
    let h = evaluate(cards);
    HandView {
        cards: hand_text(cards),
        name: h.name(),
        size: h.size,
        live: h.live,
    }
}

#[derive(Clone, Debug)]
pub struct PlayView {
    pub hand_no: u32,
    pub street: Street,
    pub phase: Phase,
    pub pot: u32,
    pub stacks: [u32; 2],
    pub button: usize,
    pub human: usize,
    pub actor: Option<usize>,
    pub hero: HandView,
    pub bot: Option<HandView>,
    pub legal: Vec<BetAction>,
    pub drawing: bool,
    pub draw_hint: Option<String>,
    pub your_turn: bool,
    pub draw_counts: [[u8; 3]; 2],
    pub log: Vec<String>,
    pub last_iterations: usize,
    /// What the player who could win more by playing otherwise still could, in chips.
    pub last_exploitability: Option<f64>,
    /// Pot at the start of that solve.
    pub last_pot: f64,
    /// How many of `draw_counts` have happened.
    pub draws_done: [usize; 2],
    pub cap: bool,
    /// The bot playing this hand.
    pub bot_kind: BotKind,
    pub bot_status: String,
    /// The bot asked for is still being trained, and another plays.
    pub bot_training: bool,
}

impl PlayView {
    /// How many cards each seat has drawn, draw by draw.
    pub fn drew(&self) -> [&[u8]; 2] {
        [0, 1].map(|s| &self.draw_counts[s][..self.draws_done[s]])
    }
}
