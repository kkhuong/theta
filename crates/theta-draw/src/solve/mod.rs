//! The solvers. Each works on the public [`tree`], which is read off the rules, and none knows who uses its answer.
//!
//! - [`last_round`]: exact, for the betting after the last draw.
//! - [`pairs`]: a whole heads-up hand, by dealing one pair of hands at a time.
//! - [`ranges`]: the same game, with both whole ranges at once.
//! - [`multiway`]: three players, by dealing.
//! - [`blueprint`]: a finished strategy, saved and read.

pub mod blueprint;
mod error;
pub mod last_round;
pub mod multiway;
pub mod pairs;
pub(crate) mod ranges;
#[cfg(test)]
mod referee;
pub mod showdown;
pub mod tree;

pub use error::SolveError;
