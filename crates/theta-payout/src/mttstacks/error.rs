//! Why no stacks are made up for the other tables.

use super::{LARGEST_SHAPE, MOST_PLAYERS};
use std::fmt;
use theta_runtime::error::Case;

/// What is typed in the dialog, or the table it starts from, does not go together.
#[derive(Clone, Debug, PartialEq)]
pub enum StacksError {
    NoActiveStacks,
    /// Both the total chips and the chip average were given.
    TotalAndAverage,
    TooManyPlayers(i64),
    /// No more players than sit at the active table.
    TooFewPlayers {
        at_the_table: i64,
    },
    TotalTooSmall,
    AverageTooSmall,
    Shape,
    NoOtherTables,
    Numerics(NumericsError),
}

impl fmt::Display for StacksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use StacksError::*;
        match self {
            NoActiveStacks => f.write_str("the active table has no stacks"),
            TotalAndAverage => {
                f.write_str("give the total chips or the chip average, not both (HRC's dialog keeps one of them)")
            }
            TooManyPlayers(players) => {
                write!(f, "Remaining Players: {players} are too many (at most {MOST_PLAYERS}); check the total chips")
            }
            TooFewPlayers { at_the_table } => {
                write!(f, "Remaining Players must be more than the {at_the_table} players of the active table")
            }
            TotalTooSmall => f.write_str("Total Chips is too small"),
            AverageTooSmall => f.write_str("Chip Avg. is too small"),
            Shape => write!(f, "Shape must be between 0 and {LARGEST_SHAPE}"),
            NoOtherTables => f.write_str("no players at other tables"),
            Numerics(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for StacksError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StacksError::Numerics(why) => Some(why),
            _ => None,
        }
    }
}

impl Case for StacksError {}

impl From<NumericsError> for StacksError {
    fn from(why: NumericsError) -> StacksError {
        StacksError::Numerics(why)
    }
}

/// A quantile of the log-normal distribution that Commons Math's steps do not reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumericsError {
    FractionDiverges,
    FractionDoesNotConverge,
    SeriesDoesNotConverge,
    NoProbability(f64),
    EmptyInterval,
    NoRootBetween,
}

impl std::error::Error for NumericsError {}

impl fmt::Display for NumericsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use NumericsError::*;
        match self {
            FractionDiverges => f.write_str("the continued fraction diverges"),
            FractionDoesNotConverge => f.write_str("the continued fraction does not converge"),
            SeriesDoesNotConverge => f.write_str("the series does not converge"),
            NoProbability(p) => write!(f, "{p} is not a probability"),
            EmptyInterval => f.write_str("the solver's interval is empty"),
            NoRootBetween => f.write_str("the solver's interval does not bracket a root"),
        }
    }
}
