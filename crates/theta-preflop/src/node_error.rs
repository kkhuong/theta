//! Why a question about the tree of a hand has no answer: its node or action is not there, or is no decision.

use std::fmt;
use theta_runtime::error::Case;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeError {
    NoNode(usize),
    NotADecision(usize),
    NoActionAt {
        node: usize,
        action: usize,
    },
    NoAction(usize),
    /// The action, or the list of them, is not one of that many.
    ActionsAt {
        node: usize,
        actions: usize,
    },
    Actions(usize),
}

impl fmt::Display for NodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use NodeError::*;
        match self {
            NoNode(node) => write!(f, "there is no node {node}"),
            NotADecision(node) => write!(f, "node {node} is not a decision"),
            NoActionAt { node, action } => write!(f, "node {node} has no action {action}"),
            NoAction(action) => write!(f, "the node has no action {action}"),
            ActionsAt { node, actions } => write!(f, "node {node} has {actions} actions"),
            Actions(actions) => write!(f, "the node has {actions} actions"),
        }
    }
}

impl std::error::Error for NodeError {}

impl Case for NodeError {}
