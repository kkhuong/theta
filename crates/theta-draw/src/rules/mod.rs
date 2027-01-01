//! The rules of one hand: dealing, limit betting, draws, pots. Nothing here knows a solver.

mod deck;
mod error;
mod hand;

pub use deck::Deck;
pub use error::RuleError;
pub(crate) use hand::side_pots;
pub use hand::{BetAction, Hand, Phase, Setup, Stakes, Street};
