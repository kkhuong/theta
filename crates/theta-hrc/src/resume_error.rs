//! Why a solver does not go on where a saved hand left off. `path`: the line to the node.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumeError {
    NotInTheTree(usize),
    OtherActor {
        path: String,
        player: u8,
        street: u8,
    },
    /// Other card groups than the hand was solved with.
    OtherBuckets {
        path: String,
        solved: usize,
        given: usize,
    },
    DataType {
        path: String,
        kind: u32,
    },
    OtherNode(String),
}

impl fmt::Display for ResumeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ResumeError::*;
        match self {
            NotInTheTree(node) => write!(f, "node {node} of the file is not part of its tree"),
            OtherActor { path, player, street } => {
                write!(f, "after [{path}] the file has player {player} on street {street} to act")
            }
            OtherBuckets { path, solved, given } => write!(
                f,
                "the node after [{path}] was solved with {solved} buckets, the abstraction given has {given}"
            ),
            DataType { path, kind } => write!(f, "the node after [{path}] has data of the unsupported type {kind}"),
            OtherNode(path) => write!(f, "the node after [{path}] is not what the file says it is"),
        }
    }
}

impl std::error::Error for ResumeError {}

impl Case for ResumeError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
