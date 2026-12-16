//! The engine's 3-player mode (2 and 4 players work too): exact cards, side pots, rake, live caps and any
//! hand-end valuation (chip EV, ICM, MTT ICM, satellites, FGS, bounties) passed in as a
//! [`payoff::EndValue`]. Was the crate theta-multiway (refactor phase 2, docs/REFACTOR_2026-12.md); the
//! JSON interface (`postflop_solve_multiway`, `postflop_load_multiway`) is theta-api's
//! `postflop::multiway`.
//!
//! - `tree`: multiway betting tree with side-pot-aware sizing, all-in runouts, live caps. Node bodies,
//!   action and child lists are in the tree's node arena and the regrets / strategy sums are rows of the
//!   engine's arenas (`crate::arena`), as in the heads-up mode.
//! - `payoff`: side pots, rake and the hand-end valuation.
//! - `showdown`: terminal values with exact card removal (O(n * 52) chip-EV path, O(n^2) general path,
//!   brute force for tests and 4-way); sums in f64.
//! - `solver`: Discounted CFR and the other CFR variants with vectors over hands; per-player best-response
//!   gain; locks; MCCFR for comparison.
//! - `bunching`: the folded players' card removal (weights from `crate::bunching`).
//! - `save`: theta's own `.theta` save of a multiway game.
//! - `run`: the solve loop (iterations, exploitability checks, timed unlocks, MCCFR samples).

pub mod bunching;
pub mod payoff;
pub mod run;
pub mod save;
mod scratch;

pub mod showdown;
pub mod solver;
pub mod tree;

pub use solver::Game;
