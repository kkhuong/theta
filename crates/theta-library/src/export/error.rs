//! Why a range or a hand is not exported, in any of the formats. HRC's own export fails in many of these places.

use std::fmt;
use theta_preflop::betting::format_path;
use theta_preflop::betting::Action;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

const STREETS: [&str; 4] = ["preflop", "flop", "turn", "river"];

#[derive(Clone, Debug)]
pub enum ExportError {
    NoNode,
    NoDecision,
    /// As `NoDecision`, of a node the caller named.
    NodeNoDecision(usize),
    /// A hand of the enumerated engine: the node is none of its decisions.
    NoDecisionNode,
    ParentNoDecision,
    NoAction,
    FirstAction,
    NoStrategies,
    /// A Monte Carlo hand: the node is no decision, or has no strategies.
    NoStoredDecision,
    NoEvs,
    NoNodeAverage,
    NoClasses,
    AfterTheFlop,
    BeforeTheFlop,
    ClassesOnly,
    OnlyPreflop,
    MoreBuckets,
    FirstBoard,
    NoFlop,
    /// The street the board has no cards for.
    NoStreet(usize),
    DecisionWithoutBoard {
        path: Vec<Action>,
        street: usize,
    },
    Milestone,
    Continuation,
    NoEquities,
    NoSeatNames,
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ExportError::*;
        f.write_str(match self {
            NodeNoDecision(node) => return write!(f, "node {node} is not a decision"),
            NoStreet(street) => return write!(f, "the board has no cards for street {street}"),
            DecisionWithoutBoard { path, street } => {
                return write!(
                    f,
                    "decision {} is on the {} and needs board cards up to that street (board)",
                    format_path(path),
                    STREETS[(*street).min(3)]
                )
            }
            NoNode => "no such node",
            NoDecision => "not a decision",
            NoDecisionNode => "not a decision node",
            ParentNoDecision => "a parent is a decision",
            NoAction => "no such action",
            FirstAction => "the first action of a decision has no EVs to export (HRC fails on it too)",
            NoStrategies => "the file has no strategies for this decision (HRC's export fails here too)",
            NoStoredDecision => "not a decision with strategies",
            NoEvs => "this decision keeps no EVs (HRC's export fails on it too)",
            NoNodeAverage => {
                "the node filter needs the overall action frequencies of a decision after the flop, which \
                 this hand does not keep (HRC's export fails here too); use threshold 0"
            }
            NoClasses => "a preflop decision without hand classes",
            AfterTheFlop => "a hand of the enumerated engine has no decisions after the flop",
            BeforeTheFlop => "a decision before the flop has hand classes, not combos",
            ClassesOnly => {
                "the text format lists ranges per hand class, which only decisions before the flop have"
            }
            OnlyPreflop => {
                "only preflop decisions can be exported: after the flop a node has buckets, not hand classes"
            }
            MoreBuckets => "the abstraction has more buckets than the node",
            FirstBoard => "the first board must be empty",
            NoFlop => "the board has no flop",
            Milestone => "HRC's JSON export has no milestone satellites",
            Continuation => "HRC's JSON export has no continuation model",
            NoEquities => "the hand has no equities before the hand",
            NoSeatNames => "HRC has no seat names for this many players",
        })
    }
}

impl std::error::Error for ExportError {}

impl Case for ExportError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
