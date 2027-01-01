//! Hands as the solvers see them: every four cards by number, suit twins, and what a hand is worth to draw to.

pub mod classes;
mod combos;
pub mod draw_value;
pub mod range;


pub use combos::{all_combos, combo_index, combos, Combo};
