//! The engine's 3-player mode (2 and 4 players work too): exact cards, side pots, rake, live caps and any
//! hand-end valuation (chip EV, ICM, MTT ICM, satellites, FGS, bounties) passed in as a
//! [`payoff::EndValue`]. Was the crate theta-multiway (refactor phase 2, docs/REFACTOR_2026-12.md); the
//! JSON interface (`postflop_solve_multiway`, `postflop_load_multiway`) is theta-api's
//! `postflop::multiway`.
//!
//! - `tree`: multiway betting tree with side-pot-aware sizing, all-in runouts, live caps. Node bodies,
//!   action and child lists are in the tree's node arena and the regrets / strategy sums are rows of the
//!   engine's arenas (`crate::arena`), as in the 2-way mode.
//! - `payoff`: side pots, rake and the hand-end valuation.
//! - `showdown`: terminal values with exact card removal for 2 to 4 players (chip EV, any payoff, brute force for tests);
//!   sums in f64.
//! - `lanes`: `showdown`'s 3-player kernels for several terminals of one river at once, one per SIMD lane.
//! - `river`: the solver's walk over one street's subtree in phases, so that its terminals can be valued in lanes.
//! - `runouts`: the boards an all-in before the river can end on, each priced once whatever the order of its cards.
//! - `kept`: with few hands, what those all-ins come to hand against hand, counted once and kept between rounds.
//! - `solver`: Discounted CFR and the other CFR variants with vectors over hands; per-player best-response
//!   gain; locks; MCCFR for comparison.
//! - `bunching`: the folded players' card removal (weights from `crate::bunching`).
//! - `save`: theta's own `.theta` save of a multiway game.
//! - `twins`: what every measuring walk checks of suit twins (`crate::twins`, one check for any number of players), and which
//!   solves may use the suit reduction.
//! - `run`: the solve loop (iterations, exploitability checks, timed unlocks, MCCFR samples).

pub mod bunching;
mod lanes;
mod full;
pub use full::{solve_full, ManyAsk};
pub mod inputs;
pub mod payoff;
mod river;
mod kept;
pub mod runouts;
pub mod run;
pub mod save;
mod scratch;

pub mod showdown;
pub mod solver;
pub mod tree;
pub mod twins;
#[cfg(test)]
mod walk_before_tests;

pub use solver::Game;
