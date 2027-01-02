//! Why a saved GTO Wizard tree is not read, or has no range at a spot. `spot`: its name in the file.

use std::fmt;
use theta_preflop::hands::{NUM_CLASSES, NUM_COMBOS};
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Debug)]
pub enum ChartError {
    NotJson(serde_json::Error),
    NoMeta,
    NoOrder,
    /// The entry of `meta.order` as it stands in the file.
    NoClass(String),
    /// How many names `meta.order` has.
    OrderLength(usize),
    NoNodes,
    NoActions {
        spot: String,
    },
    NoFrequencies {
        spot: String,
    },
    OtherRows {
        spot: String,
        actions: usize,
        rows: usize,
    },
    NoRow {
        spot: String,
    },
    RowLength {
        spot: String,
        numbers: usize,
    },
    NoNumber {
        spot: String,
        given: String,
    },
    /// A decision of the line that the file does not hold: a range without it would be wrong.
    NoSpot {
        before: String,
        line: String,
    },
    NoAction {
        actor: String,
        code: String,
        before: String,
    },
    /// How many numbers an array of weights per combo has.
    ComboCount(usize),
    Weight(f64),
}

impl fmt::Display for ChartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ChartError::*;
        match self {
            NotJson(why) => write!(f, "not JSON: {why}"),
            NoMeta => f.write_str("no \"meta\": not a kk/1 tree"),
            NoOrder => f.write_str("meta has no \"order\" (the 169 class names)"),
            NoClass(name) => write!(f, "bad class name {name}"),
            OrderLength(names) => write!(f, "meta.order has {names} names, not {NUM_CLASSES}"),
            NoNodes => f.write_str("no \"nodes\" object"),
            NoActions { spot } => write!(f, "{spot}: no actions"),
            NoFrequencies { spot } => write!(f, "{spot}: no \"f\""),
            OtherRows {
                spot,
                actions,
                rows,
            } => write!(f, "{spot}: {actions} actions but {rows} frequency rows"),
            NoRow { spot } => write!(f, "{spot}: a frequency row is not an array"),
            RowLength { spot, numbers } => {
                write!(f, "{spot}: a row has {numbers} numbers, not {NUM_CLASSES}")
            }
            NoNumber { spot, given } => write!(f, "{spot}: not a number: {given}"),
            NoSpot { before, line } => {
                write!(f, "the tree has no spot at {before:?} (line {line:?})")
            }
            NoAction {
                actor,
                code,
                before,
            } => write!(f, "{actor} has no action {code:?} at {before:?}"),
            ComboCount(numbers) => write!(
                f,
                "a GTO Wizard combo array has {NUM_COMBOS} numbers, not {numbers}"
            ),
            Weight(weight) => write!(f, "a range weight must be a number >= 0, not {weight}"),
        }
    }
}

impl std::error::Error for ChartError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ChartError::NotJson(why) => Some(why),
            _ => None,
        }
    }
}

impl Case for ChartError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
