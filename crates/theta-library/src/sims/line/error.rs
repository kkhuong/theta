//! Why a line of action codes ("F-F-R2-C") cannot be played.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineError {
    BadRaise {
        line: String,
        code: String,
    },
    UnknownAction {
        line: String,
        code: String,
    },
    /// A table of fewer than two.
    FewPlayers,
    NobodyLeft,
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use LineError::*;
        match self {
            BadRaise { line, code } => write!(f, "line {line:?}: bad raise {code:?}"),
            UnknownAction { line, code } => write!(f, "line {line:?}: unknown action {code:?}"),
            FewPlayers => f.write_str("a table has at least two players"),
            NobodyLeft => f.write_str("the line goes on after everybody acted"),
        }
    }
}

impl std::error::Error for LineError {}

impl Case for LineError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
