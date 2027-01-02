//! Why a pack of charts is not read. Which file and node: the context around it.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    NoDepth,
    OtherOrder,
    NoLine,
    NoSeat,
    NoActions,
    NoHands,
    ActionWithoutCode,
    /// How many hands an encoded row has.
    RowLength(usize),
    Character(char),
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use PackError::*;
        match self {
            NoDepth => f.write_str("no depth"),
            OtherOrder => f.write_str("the hands are not in chart order"),
            NoLine => f.write_str("no line"),
            NoSeat => f.write_str("no seat"),
            NoActions => f.write_str("no actions"),
            NoHands => f.write_str("no hands"),
            ActionWithoutCode => f.write_str("an action without a code"),
            RowLength(hands) => write!(f, "an encoded row of {hands} hands, not 169"),
            Character(character) => write!(f, "bad character {character:?}"),
        }
    }
}

impl std::error::Error for PackError {}

impl Case for PackError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
