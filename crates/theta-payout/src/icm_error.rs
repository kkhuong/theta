//! Why tournament equities are not worked out ([`crate::mtt`], [`crate::mtt_de`]).

use crate::mtt_de::MAX_TABLE;
use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

/// The two ways to a tournament's equities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IcmModel {
    /// HRC's.
    Mtt,
    De,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IcmError {
    NoPrizes,
    TableTooLarge,
    StackNotPositive,
    /// A stack or a prize is an infinity or a NaN.
    NotFinite,
    TooFarApart,
    /// As `TooFarApart`, of a player outside the pot.
    OutsiderTooShort,
    NoNumber(IcmModel),
    /// A file's or a call's two words for the method go with no method.
    UnknownMethod {
        method: String,
        chosen: String,
    },
}

impl fmt::Display for IcmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use IcmError::*;
        match self {
            NoPrizes => f.write_str("at least one prize is required"),
            TableTooLarge => write!(f, "at most {MAX_TABLE} players at a table"),
            StackNotPositive => f.write_str("stacks must be positive"),
            NotFinite => f.write_str("stacks and prizes must be finite"),
            TooFarApart => f.write_str("stacks differ by more than a factor of 1e9; DE-ICM is not made for that"),
            OutsiderTooShort => {
                f.write_str("a player outside the pot has less than a billionth of the largest stack: check the stacks")
            }
            NoNumber(IcmModel::Mtt) => f.write_str("MTT ICM equity is not a number; check the stacks"),
            NoNumber(IcmModel::De) => f.write_str("DE-ICM equity is not a number; check the stacks"),
            UnknownMethod { method, chosen } => {
                write!(f, "no method of tournament ICM: method {method}, method_chosen {chosen}")
            }
        }
    }
}

impl std::error::Error for IcmError {}

impl Case for IcmError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
