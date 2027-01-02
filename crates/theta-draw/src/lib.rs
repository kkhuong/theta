//! Draw poker, badugi first: the rules of a hand, hands as a solver sees them, and the solvers.
//!
//! - [`rules`]: dealing, limit betting, draws, pots, for 2 to 8 players.
//! - [`hands`]: hands by number, suit twins, what a hand is worth to draw to.
//! - [`solve`]: the solvers. They do not know who asks; Play is in theta-play.
//!
//! Ranking is [`theta_cards::badugi`].

// Loops here run one index over several arrays at once (hands, actions, draw counts).
#![allow(clippy::needless_range_loop)]

pub mod hands;
pub mod rules;
pub mod solve;

/// Table sizes the rules accept.
pub const MIN_PLAYERS: usize = 2;
pub const MAX_PLAYERS: usize = 8;
