//! WSOP Badugi engine: rules, draws, reshuffle, raise cap, showdown.
//!
//! Ranking is [`theta_cards::badugi`]. Hold'em engines stay hold'em.

// Loops here run one index over several arrays at once (hands, actions, draw counts).
#![allow(clippy::needless_range_loop)]

mod classes;
mod deck;
mod draw_solver;
mod hand;
mod hands;
mod last_round;
mod multiway;
mod play;
#[cfg(test)]
mod referee;
mod sampler;
mod showdown;
mod tree;

pub use deck::Deck;
pub use hand::{BetAction, Hand, Phase, Setup, Street};
pub use hands::{all_combos, combo_index, Combo};
pub use last_round::{sample_combos, LastRound, LastRoundSpot};
pub use draw_solver::{choose_draw, discard_text, Continuation, DrawChoice, DrawTable};
pub use play::{solve_last_round_hand, HandView, HuPlay, LastRoundReport, PlayView, Reviewed};
pub use sampler::blueprint::Blueprint;
pub use sampler::{Cuts, Deals, Menu, Recall, Sampler, SamplerSpec};
pub use multiway::{Multiway, MultiwaySpec};
pub use tree::Act;

/// Table sizes the rules accept.
pub const MIN_PLAYERS: usize = 2;
pub const MAX_PLAYERS: usize = 8;
