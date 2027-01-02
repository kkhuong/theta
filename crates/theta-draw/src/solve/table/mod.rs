//! Trains a whole hand for two to six players, with whole ranges.
//!
//! The method of [`super::ranges`], for any number of players: a walk trains one player, who tries every bet with
//! every hand bucket at once; each opponent is a range over buckets, whose action is sampled for the range as a whole.
//! No tree is kept. A walk plays the rules engine, and what was learned is found by what the table looks like
//! (`view`), so only places that training reaches cost memory.
//!
//! With more than two players no method promises an equilibrium. What is promised is measured: see
//! [`TableTrainer::responder`]. Approximations: those of `hand_buckets`, and the player's hand is held against each
//! opponent's range by itself, so cards that two opponents both need are not noticed. Cards of players who folded
//! are (`bunching: each folded range against the player's own hand`).
//!
//! - `spec`: the game ([`TableSpec`]), and how closely a line is looked at.
//! - `view`: what a decision looks like. Lines that look alike share a strategy.
//! - `trainer`: learns ([`TableTrainer`]).
//! - `strategy`: what came of it ([`TableStrategy`]), and anyone who can be asked what to do ([`Player`]).
//! - `file`: both on disk.
//! - `draw_one`: solves draw 1 for two with a net for what follows.
//! - `rest`: the rest of a hand from a point on played out whole, to grade a strategy. `duel`: solves it for two, and `card` a
//!   batch of such on a graphics card.

#[cfg(feature = "gpu-cubecl")]
mod card;
mod draw_one;
mod duel;
mod file;
mod rest;
mod spec;
mod strategy;
#[cfg(test)]
mod tests;
mod trainer;
mod tried;
mod view;

#[cfg(feature = "gpu-cubecl")]
pub use card::CardGrade;
#[cfg(feature = "gpu-cubecl")]
pub(super) use card::{card_grades, card_steps, worth_all};
pub(super) use draw_one::DrawOne;
pub(super) use duel::{solve, worth, worth_of_many};
#[cfg(test)]
pub(super) use rest::gains;
pub(super) use rest::{choices_worth, loss, Place};
pub(super) use spec::{after, bets};
pub use spec::{Crowd, Detail, Pots, TableSpec, DEEP_STACK};
pub(super) use strategy::At;
pub use strategy::{act_on, choice_of, passive, play, Player, TableStrategy};
pub use trainer::TableTrainer;
pub use tried::{AllTried, Tried};
