//! theta-multiway: exact-cards multiway (3-way, up to 4) postflop solver.
//!
//! - `tree`: multiway betting tree with side-pot-aware sizing, all-in runouts, live caps.
//! - `payoff`: side pots, rake, and theta-preflop's hand-end valuation (chip EV, ICM, bounties, FGS).
//! - `showdown`: terminal values with exact card removal (O(n * 52) chip-EV path, O(n^2) general path,
//!   brute force for tests and 4-way).
//! - `solver`: Discounted CFR with vectors over hands; per-player best-response gain.
//! - `json`: `solve(args) -> result`, the JSON interface (schema in README.md).
//!
//! `cards`, `eval`, `range` are theta-cards' (refactor phase 1; they were copies of theta-postflop's).

pub mod bunching;
pub mod json;
pub mod payoff;
pub mod save;
pub mod showdown;
pub mod solver;
pub mod tree;

pub use theta_cards::{cards, eval};
/// Ranges: theta-cards' combo range (`ComboRange`, here `Range`).
pub mod range {
    pub use theta_cards::combo_range::*;
    pub use theta_cards::combo_range::ComboRange as Range;
}

pub use json::{schema, solve, solve_with};
pub use solver::Game;
