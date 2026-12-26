//! The line of actions to a node of a viewer save (`.hrcv`), read from the
//! file's records without a solver, for what HRC offers on such a file: the
//! ranges that reach a decision (`ReachRanges` on `SavedDecisionNode`, for
//! "Create Postflop Calculation") and the "Bunching" tab.
//!
//! A viewer save has strategies for the decisions of its first street only.
//! A range that needs the strategy of a later decision cannot be had; HRC
//! fails there (a null array) and this returns an error.

use super::Selector;
use theta_preflop::betting::{format_path, Action};
use theta_preflop::cards::CardSet;
use theta_preflop::hands::{combos, NUM_CLASSES, NUM_COMBOS};
use theta_preflop::mc::{mask_range, saved_strategy, Subtree};
use theta_save::{Body, Save};

/// A decision of the file: its id, the actions from the start of the hand and its street.
pub(crate) struct SavedDecision {
    pub id: usize,
    pub path: Vec<Action>,
    pub street: usize,
}

/// The decisions the file has, in the order a walk from the root meets them
/// (the order of the other operations' decision numbers).
pub(crate) fn decisions(save: &Save) -> Vec<SavedDecision> {
    let mut out = Vec::new();
    let mut stack = vec![(0usize, Vec::new())];
    while let Some((id, mut path)) = stack.pop() {
        let Some(node) = save.nodes.get(id) else { continue };
        path.extend(&node.actions);
        if let Body::Decision { street, children, .. } = &node.body {
            for child in children.iter().rev().flatten() {
                stack.push((*child, path.clone()));
            }
            out.push(SavedDecision { id, path, street: usize::from(*street) });
        }
    }
    out
}

fn normal(path: &str) -> String {
    path.trim().trim_start_matches('[').trim_end_matches(']').replace(' ', "")
}

/// The decision a selector names: its position among [`decisions`], or its path.
pub(crate) fn find<'a>(decisions: &'a [SavedDecision], selector: &Selector) -> Result<&'a SavedDecision, String> {
    match selector {
        Selector::Index(i) => decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len())),
        Selector::Label(label) => decisions
            .iter()
            .find(|d| normal(&format_path(&d.path)) == normal(label))
            .ok_or_else(|| super::amounts::not_found("no decision is reached by", label, decisions.iter().map(|d| format_path(&d.path)))),
    }
}

/// The decisions from the root to `node`, each with the index of the action taken there.
pub(crate) fn line_to(save: &Save, node: usize) -> Result<Vec<(usize, usize)>, String> {
    let mut line = Vec::new();
    let mut at = node;
    while let Some(parent) = save.nodes[at].parent {
        let Body::Decision { children, .. } = &save.nodes[parent].body else {
            return Err(format!("node {parent} of the file is no decision"));
        };
        let action = children.iter().position(|&c| c == Some(at)).ok_or_else(|| format!("node {at} is not below its parent"))?;
        line.push((parent, action));
        at = parent;
    }
    line.reverse();
    Ok(line)
}

/// How often each bucket takes `action` at a decision of the file (`SavedDecisionNode.m1551_b`).
pub(crate) fn action_strategy(save: &Save, decision: usize, action: usize) -> Result<Vec<f64>, String> {
    let Body::Decision { children, data, street, .. } = &save.nodes[decision].body else {
        return Err(format!("node {decision} of the file is no decision"));
    };
    let data = data.as_ref().ok_or_else(|| {
        format!("the file has no strategies for decisions on street {street}: a viewer save keeps those of its first street only")
    })?;
    let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
    let locked: Vec<(usize, Vec<f64>)> = data.locked.iter().map(|(a, f)| (*a, f.iter().map(|&x| f64::from(x)).collect())).collect();
    (0..data.buckets)
        .map(|bucket| {
            saved_strategy(data.kind, children.len(), &values, &locked, bucket)
                .map(|s| s[action])
                .ok_or_else(|| format!("node {decision} has data of the unsupported type {}", data.kind))
        })
        .collect()
}

fn decision_of(save: &Save, id: usize) -> (usize, usize) {
    match &save.nodes[id].body {
        Body::Decision { street, player, .. } => (usize::from(*street), usize::from(*player)),
        Body::End { .. } => (0, usize::MAX),
    }
}

/// The weight of each hand class in `player`'s range at `node`
/// (`TreeNode.m1709_f`): his own preflop strategies along the line.
pub(crate) fn reach_classes(save: &Save, line: &[(usize, usize)], player: usize) -> Result<Vec<f64>, String> {
    let mut range = vec![1.0; NUM_CLASSES];
    for &(parent, action) in line {
        if decision_of(save, parent).1 == player {
            let strategy = action_strategy(save, parent, action)?;
            if strategy.len() != NUM_CLASSES {
                return Err("a decision before the flop without hand classes".into());
            }
            for (r, s) in range.iter_mut().zip(strategy) {
                *r *= s;
            }
        }
    }
    Ok(range)
}

/// The weight of each combo in `player`'s range at the decision `node` on
/// `boards` (`ReachRanges.m1739_a`), as `McSolver::reach_combos` has it for
/// a complete hand. `own` is the board and ranges of a postflop calculation.
/// Outside HRC mode every card of the board at the node is removed
/// ([`theta_preflop::mc::remove_known_board`]).
pub(crate) fn reach_combos(
    save: &Save,
    line: &[(usize, usize)],
    node: usize,
    player: usize,
    boards: &[CardSet],
    own: Option<&Subtree>,
    buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
) -> Result<Vec<f64>, String> {
    let range = reach_combos_as_hrc(save, line, node, player, boards, own, buckets)?;
    Ok(theta_preflop::mc::remove_known_board(range, decision_of(save, node).0, boards, theta_hrc::settings::hand_of(&save.settings)?.0.compat))
}

fn reach_combos_as_hrc(
    save: &Save,
    line: &[(usize, usize)],
    node: usize,
    player: usize,
    boards: &[CardSet],
    own: Option<&Subtree>,
    buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
) -> Result<Vec<f64>, String> {
    let table = combos();
    let board = |street: usize| boards.get(street).copied().ok_or_else(|| format!("the board has no cards for street {street}"));
    let (street, _) = decision_of(save, node);
    let expand = |classes: &[f64], dead: CardSet| -> Vec<f64> {
        (0..NUM_COMBOS).map(|c| if table.cards[c] & dead == 0 { classes[table.class[c] as usize] } else { 0.0 }).collect()
    };
    let Some((&(parent, action), above)) = line.split_last() else {
        return match own {
            None if street == 0 => Ok(expand(&vec![1.0; NUM_CLASSES], board(1)?)),
            None => Err("a calculation that starts after the flop has no ranges".into()),
            Some(subtree) => {
                let range = subtree.ranges[player].clone().unwrap_or_else(|| vec![1.0; NUM_COMBOS]);
                Ok(mask_range(&range, board(street)?))
            }
        };
    };
    let (parent_street, actor) = decision_of(save, parent);
    if parent_street == 0 {
        return Ok(expand(&reach_classes(save, line, player)?, board(1)?));
    }
    let mut range = reach_combos_as_hrc(save, above, parent, player, boards, own, buckets)?;
    if actor != player {
        return Ok(mask_range(&range, board(street)?));
    }
    let bucket = buckets(parent_street, player)?;
    let strategy = action_strategy(save, parent, action)?;
    let dead = board(parent_street)?;
    for (c, r) in range.iter_mut().enumerate() {
        if table.cards[c] & dead == 0 && bucket[c] >= 0 {
            *r *= strategy.get(bucket[c] as usize).copied().ok_or("the abstraction has more buckets than the node")?;
        } else {
            *r = 0.0;
        }
    }
    Ok(range)
}
