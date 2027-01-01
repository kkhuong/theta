//! Why a decision is not nodelocked. `path`, `line`: the decision, as the 2-way and the 3-way tree name it.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::{said, Fault};

#[derive(Clone, Debug, PartialEq)]
pub enum LockError {
    // The storage has no place for it.
    SixteenBit,
    EightBit { path: String },
    // The strategy does not fit the decision.
    Values { path: String, values: usize, actions: usize, hands: usize },
    Mask { path: String, values: usize, hands: usize },
    Actions { line: String, actions: usize, given: usize },
    EmptyRow { path: String, hand: usize },
    NoWeight { line: String },
    WeightsTooLarge { line: String },
    // The player.
    NoPlayer { line: String, player: usize, last: usize },
    OtherPlayer { line: String, player: usize, asked: usize },
    /// A reduced tree solves one suit for both hands.
    TwinsParted { line: String, hand: String, twin: String },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use LockError::*;
        match self {
            SixteenBit => f.write_str(crate::support::NO_LOCKS_IN_16_BITS),
            EightBit { path } => write!(f, "{path}: the compact storage cannot lock a decision kept in 8-bit rows (the river); solve with low_memory or f32 storage to lock it"),
            Values { path, values, actions, hands } => write!(f, "{path}: the strategy has {values} values, the decision needs {} ({actions} actions x {hands} hands)", actions * hands),
            Mask { path, values, hands } => write!(f, "{path}: the mask has {values} values, the decision has {hands} hands"),
            Actions { line, actions, given } => write!(f, "line '{line}' has {actions} actions, the lock gives {given}"),
            EmptyRow { path, hand } => write!(f, "{path}, hand {hand}: the locked row must have a positive sum"),
            NoWeight { line } => write!(f, "the lock at '{line}' has a weight that is negative or not a number"),
            WeightsTooLarge { line } => write!(f, "the lock at '{line}' has weights too large to add up"),
            NoPlayer { line, player, last } => write!(f, "the lock at '{line}' is for player {player}: this pot has the players 0 to {last}"),
            OtherPlayer { line, player, asked } => write!(f, "line '{line}' is player {player}'s decision, not player {asked}'s"),
            TwinsParted { line, hand, twin } => write!(
                f,
                "the lock at '{line}' does not treat {hand} as {twin}, and this tree solves one suit for both: build it with every suit (isomorphism off)"
            ),
        }
    }
}

impl std::error::Error for LockError {}

impl Case for LockError {
    fn fault(&self) -> Option<Fault> {
        matches!(self, LockError::SixteenBit | LockError::EightBit { .. }).then(said::storage_lock)
    }
}
