//! Why the folded players' cards are not counted, and why the default table has no folding range.

use super::Bunching;
use crate::positions::{names, Position, UnknownSeat};
use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

/// `player`: a folded player's place in the list, from 0.
#[derive(Clone, Debug, PartialEq)]
pub enum BunchingError {
    UnknownMethod(String),
    /// Sampled counting was asked for with the exact model.
    SampledExact,
    NoFlop,
    InvalidFlop,
    GroupSize,
    TooManyFolded,
    /// Sampled counting of no folded player, or of too many.
    SampledFolded,
    RangeLength {
        player: usize,
    },
    NotSuitSymmetric {
        player: usize,
    },
    WeightOutside {
        player: usize,
    },
    EmptyRange {
        player: usize,
    },
    /// No way to deal every folded player a hand of their range.
    NoDeal,
    /// How many weights there are instead of one a hand class.
    ClassWeights(usize),
}

impl fmt::Display for BunchingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use BunchingError::*;
        match self {
            UnknownMethod(name) => write!(f, "unknown bunching method '{name}' (marginal, separable, exact or none)"),
            SampledExact => f.write_str(
                "sampled counting gives the separable model's tables (up to four cards): use exact groups with the exact model",
            ),
            NoFlop => f.write_str("bunching needs a flop"),
            InvalidFlop => f.write_str("invalid flop"),
            GroupSize => f.write_str("bunching group size must be 1 to 3"),
            TooManyFolded => write!(f, "at most {} folded players", Bunching::MAX_FOLDED),
            SampledFolded => write!(f, "sampled counting needs 1 to {} folded players", Bunching::MAX_FOLDED),
            RangeLength { player } => write!(f, "folded range {} must have 1326 weights", player + 1),
            NotSuitSymmetric { player } => {
                write!(f, "folded range {} is not suit-symmetric (give weights per hand class)", player + 1)
            }
            WeightOutside { player } => write!(f, "folded range {}: weights must be in [0, 1]", player + 1),
            EmptyRange { player } => write!(f, "folded range {} is empty", player + 1),
            NoDeal => f.write_str("the folded ranges cannot all be dealt (no disjoint hands)"),
            ClassWeights(found) => write!(f, "{found} class weights (169 needed)"),
        }
    }
}

impl std::error::Error for BunchingError {}

impl Case for BunchingError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

/// Why the default table of folding ranges has no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum FoldTableError {
    UnknownTable(String),
    Seat(UnknownSeat),
    /// A seat that an 8-max table does not have.
    SeatNotAtEight(String),
    TooFewInPot,
    BigBlindOpens,
    /// `seat` acts before `opener` does.
    ActsBefore {
        seat: Position,
        opener: Position,
    },
    NoRow {
        depth_bb: f64,
        row: String,
    },
    /// The table that is built in cannot be read: where.
    Damaged(String),
}

impl fmt::Display for FoldTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use FoldTableError::*;
        match self {
            UnknownTable(name) => write!(f, "no default folding table '{name}' (available: 8max)"),
            Seat(unknown) => unknown.fmt(f),
            SeatNotAtEight(name) => {
                write!(f, "unknown seat '{name}' (8-max: {})", names(8).join(" "))
            }
            TooFewInPot => f.write_str("name at least two seats in the pot"),
            BigBlindOpens => f.write_str("the BB cannot open"),
            ActsBefore { seat, opener } => write!(
                f,
                "{} does not act after {}'s open",
                seat.name(),
                opener.name()
            ),
            NoRow { depth_bb, row } => write!(f, "the {depth_bb}bb table has no '{row}'"),
            Damaged(place) => f.write_str(place),
        }
    }
}

impl std::error::Error for FoldTableError {}

impl Case for FoldTableError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

impl From<UnknownSeat> for FoldTableError {
    fn from(unknown: UnknownSeat) -> FoldTableError {
        FoldTableError::Seat(unknown)
    }
}
