//! Why a tournament structure has no payouts or no description: HRC throws on each of these.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureError {
    NegativePlaces,
    /// The prizes start below this place.
    NoPrize(i32),
    FirstPrizeIsZero,
    NoFactor,
    NoBountyType,
}

impl fmt::Display for StructureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use StructureError::*;
        match self {
            NegativePlaces => f.write_str("the structure pays a negative number of places"),
            NoPrize(place) => write!(f, "no prize is defined for place {place}"),
            FirstPrizeIsZero => f.write_str("the first prize of a structure cannot be 0"),
            NoFactor => f.write_str("the progressive factor is not set"),
            NoBountyType => f.write_str("the bounty type is not set"),
        }
    }
}

impl std::error::Error for StructureError {}

impl Case for StructureError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
