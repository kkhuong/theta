//! Why the text of a hand's settings is no JSON as Gson reads it. `at`: the character, from 0.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonError {
    MoreText {
        at: usize,
    },
    OpenString,
    BadEscape,
    EndOfText,
    /// `what`: the sign, or "a name".
    Missing {
        what: &'static str,
        at: usize,
    },
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JsonError::MoreText { at } => write!(f, "JSON: unexpected text at character {at}"),
            JsonError::OpenString => f.write_str("JSON: unterminated string"),
            JsonError::BadEscape => f.write_str("JSON: bad \\u escape"),
            JsonError::EndOfText => f.write_str("JSON: unexpected end"),
            JsonError::Missing { what, at } => {
                write!(f, "JSON: expected {what} at character {at}")
            }
        }
    }
}

impl std::error::Error for JsonError {}

impl Case for JsonError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
