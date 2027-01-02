//! What a session shows: plain values for whoever draws the table.

use super::bot::BotKind;
use theta_cards::badugi::{evaluate, hand_text};
use theta_cards::cards::Card;
use theta_draw::rules::{BetAction, Hand, Phase, Street};
use theta_draw::solve::spot::Seat;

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

pub(super) fn draw_counts(hand: &Hand) -> Vec<[u8; 3]> {
    let of = |seat| [0, 1, 2].map(|draw| hand.draw_count(seat, draw));
    (0..hand.n()).map(of).collect()
}

/// How many draws each of two players has behind it.
pub(super) fn draws_done(hand: &Hand) -> Vec<usize> {
    let before = 3 - hand.street().draws_left();
    let now = |seat| hand.phase() == Phase::Drawing && hand.has_acted(seat);
    (0..hand.n())
        .map(|seat| before + usize::from(now(seat)))
        .collect()
}

#[derive(Clone, Debug)]
pub struct PlayView {
    pub hand_no: u32,
    pub street: Street,
    pub phase: Phase,
    pub pot: u32,
    /// By seat, as everything below that is a list.
    pub stacks: Vec<u32>,
    pub seats: Vec<Seat>,
    pub folded: Vec<bool>,
    /// The hands the others show at the end.
    pub shown: Vec<Option<HandView>>,
    pub button: usize,
    pub human: usize,
    pub actor: Option<usize>,
    pub hero: HandView,
    pub legal: Vec<BetAction>,
    pub drawing: bool,
    pub draw_hint: Option<String>,
    pub your_turn: bool,
    pub draw_counts: Vec<[u8; 3]>,
    pub log: Vec<String>,
    pub last_iterations: usize,
    /// What the player who could win more by playing otherwise still could, in chips.
    pub last_exploitability: Option<f64>,
    /// Pot at the start of that solve.
    pub last_pot: f64,
    /// How many of `draw_counts` have happened.
    pub draws_done: Vec<usize>,
    pub cap: bool,
    /// The bot playing this hand.
    pub bot_kind: BotKind,
    pub bot_status: String,
    /// The bot asked for is still being trained, and another plays.
    pub bot_training: bool,
}

impl PlayView {
    /// How many cards each seat has drawn, draw by draw.
    pub fn drew(&self) -> Vec<&[u8]> {
        let of = self.draw_counts.iter().zip(&self.draws_done);
        of.map(|(counts, &done)| &counts[..done]).collect()
    }
}
