//! Why a card group (bucket) cannot be given: the board, the hand or the player is not one the abstraction was made for.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BucketError {
    NoBoard,
    NoStreet(usize),
    NotDealt(usize),
    NoCards(usize),
    OtherBoard,
    NoHand(i32),
    NoPlayer(usize),
    NoRange(usize),
    NoBuckets,
    NoBucketsOn(usize),
    NoAbstraction(usize),
    NoPrecomputed(usize),
    RuleNeedsFlop,
    RuleNeedsTurn,
    RuleNeedsRiver,
    RuleForOtherBoards,
}

impl fmt::Display for BucketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use BucketError::*;
        match self {
            NoBoard => f.write_str("no board"),
            NoStreet(street) => write!(f, "the boards have no street {street}"),
            NotDealt(street) => write!(f, "no card was dealt on street {street}"),
            NoCards(street) => write!(f, "the board has no cards for street {street}"),
            OtherBoard => f.write_str("the boards do not continue the fixed board"),
            NoHand(hand) => write!(f, "no hand with index {hand}"),
            NoPlayer(player) => write!(f, "no player {player}"),
            NoRange(player) => write!(f, "player {player} has no range"),
            NoBuckets => f.write_str("the abstraction has no buckets"),
            NoBucketsOn(street) => write!(f, "the abstraction has no buckets on street {street}"),
            NoAbstraction(street) => write!(f, "no abstraction for street {street}"),
            NoPrecomputed(street) => write!(f, "no precomputed abstractions for street {street}"),
            RuleNeedsFlop => f.write_str("the flop rule needs the boards up to the flop"),
            RuleNeedsTurn => f.write_str("the turn rule needs the boards up to the turn"),
            RuleNeedsRiver => f.write_str("the river rule needs all four boards"),
            RuleForOtherBoards => f.write_str("the rule does not fit the number of boards"),
        }
    }
}

impl std::error::Error for BucketError {}

impl Case for BucketError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
