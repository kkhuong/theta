//! Why the rules refuse something.

use super::BetAction;
use crate::{MAX_PLAYERS, MIN_PLAYERS};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleError {
    Players(usize),
    NoSuchButton(usize),
    /// The small blind is half a small bet, in whole chips.
    OddStakes(u32),
    /// Fewer players left in the event than sit in this hand.
    EventTooSmall {
        left: usize,
        seated: usize,
    },
    NothingToPost {
        seat: usize,
    },
    NotBetting,
    IllegalBet(BetAction),
    NotDrawing,
    /// A discard mask with bits beyond the four cards.
    DiscardMask(u8),
    NoDrawLeft,
    DeckEmpty,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use RuleError::*;
        match self {
            Players(n) => write!(f, "Badugi takes {MIN_PLAYERS} to {MAX_PLAYERS} players, not {n}"),
            NoSuchButton(seat) => write!(f, "button: there is no seat {seat}"),
            OddStakes(bet) => write!(f, "small bet {bet}: an even number of chips above 0, so that the small blind is half of it"),
            EventTooSmall { left, seated } => write!(f, "{left} players left in the event, but {seated} sit in this hand"),
            NothingToPost { seat } => write!(f, "seat {seat} has no chips to post"),
            NotBetting => f.write_str("not a betting turn"),
            IllegalBet(a) => write!(f, "{} is not legal now", a.word()),
            NotDrawing => f.write_str("not a draw turn"),
            DiscardMask(m) => write!(f, "discard mask {m}: 0 to 15"),
            NoDrawLeft => f.write_str("no draw after the last betting round"),
            DeckEmpty => f.write_str("no card left to draw"),
        }
    }
}

impl std::error::Error for RuleError {}
