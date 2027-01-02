//! The solvers. Each works on the public [`tree`], which is read off the rules, and none knows who uses its answer.
//!
//! - [`last_round`]: exact, for the betting after the last draw.
//! - [`draw_three`]: that, for the two ranges a table's strategy brings there.
//! - [`rounds`]: the rest of the hand from draw 2 on, in the same way, by hand buckets, and draw 1 with a net for what follows.
//! - [`draw_one`]: how well that plays draw 1.
//! - [`lessons`]: solved spots from draw 2 on, for a net to learn what such a spot is worth.
//! - `net`: that net, read and asked.
//! - [`pairs`]: a whole heads-up hand, by dealing one pair of hands at a time.
//! - [`ranges`]: the same game, with both whole ranges at once.
//! - [`table`]: two to six players, with whole ranges.
//! - [`strategy`]: what a trainer makes, small and read-only, and the one face of all trainers.
//! - [`library`]: the strategies of larger tables this computer has.
//! - `bucket_rows` and `side_by_side`: what the solvers with whole ranges share, for rows of buckets and for threads.
//! - [`blueprint`]: a strategy for a whole hand, saved and read. [`spot`]: one decision of it, for study.

pub mod blueprint;
mod bucket_rows;
#[cfg(feature = "gpu-cubecl")]
mod card_groups;
mod checkpoint;
pub mod draw_one;
pub mod draw_three;
mod error;
mod hand_buckets;
pub mod last_round;
pub mod lessons;
pub mod library;
mod net;
pub mod pairs;
pub mod ranges;
#[cfg(test)]
mod referee;
pub mod rounds;
pub mod showdown;
mod side_by_side;
pub mod spot;
mod stop;
pub mod strategy;
pub mod table;
pub mod tree;

pub use error::{SolveError, StoreError};
