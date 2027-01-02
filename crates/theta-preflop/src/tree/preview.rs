//! The tree the rules build, before anything is solved: what HRC's "Preview"
//! tab of the betting setup shows (`TreeConfigPage`, a `GameTreeSpec` under
//! the label provider `bD`).

use theta_runtime::err;
use theta_runtime::error::Error;
use super::{CheckRules, PostflopRules, TreeRules};
use crate::betting::{Action, HandSetup, Position};

/// One action of a decision and where it leads.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// The action and whatever is forced after it (a player all-in calling
    /// for nothing, a hand checked down), as in the solvers' trees.
    pub actions: Vec<Action>,
    /// Index of the decision it leads to, `None` at the end of the hand.
    pub child: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// Index of the decision above and of the edge taken there.
    pub parent: Option<(usize, usize)>,
    /// All actions before the decision.
    pub path: Vec<Action>,
    pub actor: usize,
    /// 0 preflop .. 3 river.
    pub street: u8,
    pub edges: Vec<Edge>,
}

/// Every decision in depth-first order (the order of the solvers' nodes) and
/// the number of ends. Fails above `limit` decisions, and where a size
/// setting is null at a decision that needs it (see [`super::take_error`]).
pub fn preview(
    setup: &HandSetup,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    check: &CheckRules,
    limit: usize,
) -> Result<(Vec<Decision>, usize), Error> {
    super::take_error();
    let mut out: Vec<Decision> = Vec::new();
    let mut ends = 0;
    let root = crate::nash::settle(Position::new(setup), postflop);
    let mut stack: Vec<(Position, bool, Option<(usize, usize)>)> = vec![(root, true, None)];
    while let Some((pos, fold_when_checking, parent)) = stack.pop() {
        let kids = crate::nash::children(&pos, max_active, fold_when_checking, rules, postflop, check);
        if kids.is_empty() {
            ends += 1;
            continue;
        }
        if out.len() >= limit {
            return Err(err!("the tree has more than {limit} decisions"));
        }
        let index = out.len();
        if let Some((above, edge)) = parent {
            out[above].edges[edge].child = Some(index);
        }
        let edges = kids.iter().map(|(kid, _)| Edge { actions: kid.actions[pos.actions.len()..].to_vec(), child: None }).collect();
        out.push(Decision {
            parent,
            path: pos.actions.clone(),
            actor: pos.actor.expect("a decision has an actor"),
            street: pos.state.street,
            edges,
        });
        for (edge, (kid, flag)) in kids.into_iter().enumerate().rev() {
            stack.push((kid, flag, Some((index, edge))));
        }
    }
    match super::take_error() {
        Some(message) => Err(message),
        None => Ok((out, ends)),
    }
}
