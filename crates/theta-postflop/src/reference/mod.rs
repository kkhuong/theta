//! An independent, deliberately slow reference solver (results/reference_solver_2026-12-23).
//!
//! It shares only the GAME DEFINITION with the engine (`RefGame::from_game`: board, ranges, the tree's menus as built,
//! stacks, rake, node locks) and is otherwise written from scratch: its own explicit-node recursion, its own storage,
//! its own card removal, its own showdown evaluator (`naive_showdown`: 21 five-card subsets, no tables), its own best response.
//! No pruning, no skipping of any node for any reach, no SIMD, no `unsafe`, no isomorphism, no chance sampling, f64.
//! Built for tests and the `reference_check` example (feature `reference`); not part of any release binary.

pub mod checks;
pub mod checks3;
pub mod naive_showdown;
pub mod fuzz;
pub mod game;
#[cfg(all(
    test,
    any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")
))]
mod gpu_tests;
pub mod multi;
pub mod multi_solve;
pub mod solve;
#[cfg(test)]
mod tests;

pub use game::RefGame;
pub use multi::{Profile3, RefGame3};
pub use multi_solve::Solver3;
pub use solve::{best_response, ev, exploitability, Profile, Solver, Variant};
