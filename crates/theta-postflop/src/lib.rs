//! hiros engine: a heads-up postflop solver. See the README for the plan and `re/NOTES.md` for
//! what has been learned about PioSOLVER's behaviour.

mod avx_approx;

pub mod arena;
pub mod bunching;
pub mod estimate;
/// Exploit view, trust levels, the WHY split by kind of hand, the least-exploitable fit (was in theta-api).
pub mod exploit;
pub mod payoff;
/// The 3-player mode (2 to 4 players; was theta-multiway, refactor phase 2).
pub mod multiway;
/// One heads-up flop with postflop and check-down EVs per hand, for theta-preflop's equity realization.
pub mod realize;
pub mod pf_tables;
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu;
pub mod kernel;
pub mod pio_mem;
mod river_order;
pub mod save;
pub mod simd;
pub mod solver;
pub mod tree;

// The foundations, from theta-cards (refactor phase 1), under the paths this crate and its users had.
pub use theta_cards::{cards, equity, iso};
/// The evaluator (theta-cards) and Pio's river showdown order on top of it.
pub mod eval {
    pub use crate::river_order::*;
    pub use theta_cards::eval::*;
}
/// Ranges: theta-cards' combo range (`ComboRange`, here `Range`) and the 13x13 grid order.
pub mod range {
    pub use theta_cards::combo_range::*;
    pub use theta_cards::combo_range::ComboRange as Range;
}

pub use avx_approx::rcp_unfused_scale;
pub use solver::Game;
pub use tree::{Action, Node, StreetSizes, TreeConfig, IP, OOP};
