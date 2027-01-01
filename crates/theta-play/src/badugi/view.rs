//! What a session shows: plain values for whoever draws the table.

use theta_cards::badugi::{evaluate, hand_text};
use theta_cards::cards::Card;
use theta_draw::rules::{Phase, Street};

#[derive(Clone, Debug)]
pub struct HandView {
    pub cards: String,
    pub name: String,
    pub size: u8,
    pub live: u8,
}

pub(super) fn cards_view(cards: [Card; 4]) -> HandView {
    let h = evaluate(cards);
    HandView { cards: hand_text(cards), name: h.name(), size: h.size, live: h.live }
}

#[derive(Clone, Debug)]
pub struct PlayView {
    pub hand_no: u32,
    pub street: &'static str,
    pub phase: &'static str,
    pub pot: u32,
    pub stacks: [u32; 2],
    pub button: usize,
    pub human: usize,
    pub actor: Option<usize>,
    pub hero: HandView,
    pub bot: Option<HandView>,
    pub legal: Vec<&'static str>,
    pub drawing: bool,
    pub draw_hint: Option<String>,
    pub your_turn: bool,
    pub draw_counts: [[u8; 3]; 2],
    pub log: Vec<String>,
    pub last_iterations: usize,
    pub last_exploitability: Option<f64>,
    /// Pot at the start of that solve.
    pub last_pot: f64,
    /// How many of `draw_counts` have happened.
    pub draws_done: [usize; 2],
    pub bunching: &'static str,
    pub cap: bool,
    /// "blueprint" or "quick": the bot playing this hand.
    pub bot_kind: &'static str,
    pub bot_status: String,
}

pub(super) fn street_name(s: Street) -> &'static str {
    match s {
        Street::PreDraw => "pre-draw",
        Street::Draw1 => "draw 1",
        Street::Draw2 => "draw 2",
        Street::Draw3 => "draw 3",
    }
}

pub(super) fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Betting => "betting",
        Phase::Drawing => "drawing",
        Phase::Showdown => "showdown",
        Phase::Over => "over",
    }
}

