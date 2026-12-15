//! theta-multiway: exact-cards multiway (3-way, up to 4) postflop solver.
//!
//! - `tree`: multiway betting tree with side-pot-aware sizing, all-in runouts, live caps.
//! - `payoff`: side pots, rake, and theta-core's hand-end valuation (chip EV, ICM, bounties, FGS).
//! - `showdown`: terminal values with exact card removal (O(n * 52) chip-EV path, O(n^2) general path,
//!   brute force for tests and 4-way).
//! - `solver`: Discounted CFR with vectors over hands; per-player best-response gain.
//! - `json`: `solve(args) -> result`, the JSON interface (schema in README.md).
//!
//! `cards`, `eval`, `range` are copied from theta-postflop (hiros-rs) so this crate does not depend on
//! the HU engine at build time.

pub mod bunching;
pub mod cards;
pub mod eval;
pub mod json;
pub mod payoff;
pub mod range;
pub mod save;
pub mod showdown;
pub mod solver;
pub mod tree;

pub use json::{schema, solve, solve_with};
pub use solver::Game;
