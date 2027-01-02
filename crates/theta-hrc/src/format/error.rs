//! Why the numbers of an `.hrcz` are not read or written.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

/// A node is named by its id; `what`: the entry or the record that is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatError {
    EndsEarly { what: &'static str },
    NegativeCount { what: &'static str },
    SizeOverflow,
    // The tree.
    UnknownNodeType { node: usize, kind: u8 },
    NodeTwice(usize),
    NodeOutside { node: usize, nodes: usize },
    DataAfterLastNode,
    NodesMissing,
    // The numbers.
    DataWithoutNode(usize),
    EndDataType { node: usize, kind: u32 },
    // The index.
    NoIndex,
    NoSuchNode { node: usize, nodes: usize },
    PointsOutside(usize),
    PastTheEnd(usize),
    RecordOfAnother { node: usize, found: usize },
    DataOfAnother { node: usize, found: usize },
    // Writing.
    TooManyNodes,
    TooManyActionsBetween,
    TooManyActionsAt,
    TooMuchData,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use FormatError::*;
        match self {
            EndsEarly { what } => write!(f, "{what} ends early"),
            NegativeCount { what } => write!(f, "{what} has a negative count"),
            SizeOverflow => f.write_str("size overflow"),
            UnknownNodeType { node, kind } => write!(f, "node {node} has the unknown type {kind}"),
            NodeTwice(node) => write!(f, "node {node} appears twice"),
            NodeOutside { node, nodes } => write!(f, "node id {node} is outside the tree of {nodes} nodes"),
            DataAfterLastNode => f.write_str("gametree.dat has data after its last node"),
            NodesMissing => f.write_str("gametree.dat does not have every node"),
            DataWithoutNode(node) => write!(f, "nodedata.dat has a record for node {node}, which the tree lacks"),
            EndDataType { node, kind } => write!(f, "end node {node} has data of type {kind}"),
            NoIndex => f.write_str("Invalid save format: the file has neither idx.dat nor index.dat"),
            NoSuchNode { node, nodes } => write!(f, "the file has {nodes} nodes, no node {node}"),
            PointsOutside(node) => write!(f, "the index points node {node} outside gametree.dat"),
            PastTheEnd(node) => write!(f, "the record of node {node} runs past the end of gametree.dat"),
            RecordOfAnother { node, found } => {
                write!(f, "the index points node {node} to the record of node {found}")
            }
            DataOfAnother { node, found } => write!(f, "the index points node {node} to the data of node {found}"),
            TooManyNodes => f.write_str("too many nodes"),
            TooManyActionsBetween => f.write_str("more than 255 actions between two nodes"),
            TooManyActionsAt => f.write_str("too many actions at a node"),
            TooMuchData => f.write_str("a node's data is larger than HRC accepts"),
        }
    }
}

impl std::error::Error for FormatError {}

impl Case for FormatError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
