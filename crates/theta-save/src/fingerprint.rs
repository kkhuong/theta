//! The fingerprint of a hand before the flop as it was built: SHA-256 of everything but the payoffs that makes it another hand, as the engine has it. A file
//! from which this Theta builds another hand is refused by it. (What the ends pay is not in it: those functions differ in the last bit between machines.
//! theta-hrc's `compare` says a difference there, with both numbers.)
//!
//! In order: the poker game (`theta_runtime::poker`), then 64-bit little-endian words: the rules; the table; for a calculation from a later street the boards and every seat's weights (their bits); then the
//! nodes from the root, each before its children: the actions on the way to it, and of a decision its street, player, number of card groups and actions, of an
//! end its players and the street it is on.

use theta_runtime::error::Error;
use crate::encode_action;
use theta_preflop::abstraction::sha256::Sha256;
use theta_preflop::betting::{Action, AnteType, HandSetup, Straddle};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, NodeKind, Subtree};
use theta_preflop::nash::{EquityModel, Solver};
use theta_preflop::tree::caps::{BetCaps, StreetCaps};

/// Of the hand alone: a file's has its list beside ([`with_the_list`]).
fn of_the_hand(solver: &McSolver) -> String {
    of_game(solver, &theta_runtime::poker::in_a_fingerprint())
}

/// The fingerprint a file of `solver` has whose list is `list` (`settings.inputs`). Null: settings of HRC's, which have no list yet: of the hand alone, until
/// they get one ([`with_the_list`], `theta_hrc::files::for_theta`).
pub fn fingerprint(solver: &McSolver, list: &serde_json::Value) -> String {
    let own = of_the_hand(solver);
    if list.is_null() { own } else { with_the_list(&own, list) }
}

/// Of the hand (`own`) and what its list says beside (`theta_runtime::answers`: the payoffs, the card groups, what a flop is worth).
pub fn with_the_list(own: &str, list: &serde_json::Value) -> String {
    let mut sum = Sha256::new();
    sum.update(own.as_bytes());
    sum.update(&theta_runtime::answers::of_a_list(list));
    sum.finish_hex()
}

fn of_game(solver: &McSolver, game: &[u8]) -> String {
    let node = |id: usize| {
        let node = &solver.nodes[id];
        let part = match &node.kind {
            NodeKind::Decision(d) => Part::Decision { street: d.street as u64, actor: d.actor as u64, groups: d.buckets() as u64, children: &d.children },
            NodeKind::End(e) => Part::End(&e.players, e.street),
        };
        (&node.edge[..], part)
    };
    of_the_tree(&solver.setup, &solver.valuation.model, solver.subtree(), &node, game)
}

/// The fingerprint of a hand of the enumerated engine whose list is `list`: made as a dealt hand's of the same tree.
pub fn of_enumerated(solver: &Solver, list: &serde_json::Value) -> String {
    let node = |id: usize| {
        let node = &solver.nodes[id];
        let part = match node.decision() {
            Some(d) => Part::Decision { street: 0, actor: d.actor as u64, groups: NUM_CLASSES as u64, children: &d.children },
            None => Part::End(&node.players, node.end().map(|e| e.street)),
        };
        (&node.edge[..], part)
    };
    with_the_list(&of_the_tree(&solver.setup, &solver.valuation.model, None, &node, &theta_runtime::poker::in_a_fingerprint()), list)
}

/// The fingerprint the solver of `save` would have, a file of HRC's in memory, without building it.
/// Of the hand `solver` was built as, whose settings are `settings`.
pub fn of_its_settings(solver: &McSolver, settings: &serde_json::Value) -> String {
    fingerprint(solver, settings.get(crate::inputs::KEY).unwrap_or(&serde_json::Value::Null))
}

pub fn of_a_save(save: &crate::Save, setup: &HandSetup, model: &EquityModel, subtree: Option<&Subtree>, list: &serde_json::Value) -> Result<String, Error> {
    use crate::Body;
    // Who is still in, node by node (a parent has the smaller number or is met first: the walk goes down from the root).
    let mut players: Vec<Vec<usize>> = vec![vec![]; save.nodes.len()];
    let mut below: Vec<Vec<usize>> = vec![vec![]; save.nodes.len()];
    let mut stack = vec![(0usize, (0..setup.players()).collect::<Vec<_>>())];
    while let Some((id, mut still)) = stack.pop() {
        let node = save.nodes.get(id).ok_or("the tree has no such node")?;
        still.retain(|p| !node.actions.iter().any(|a| a.kind == theta_preflop::betting::ActionKind::Fold && usize::from(a.player) == *p));
        if let Body::Decision { children, .. } = &node.body {
            below[id] = children.iter().map(|c| c.ok_or("the file does not have the whole tree (a viewer save?)")).collect::<Result<_, _>>()?;
            stack.extend(below[id].iter().map(|&c| (c, still.clone())));
        }
        players[id] = still;
    }
    let node = |id: usize| {
        let node = &save.nodes[id];
        let part = match &node.body {
            Body::Decision { street, player, data, .. } => {
                Part::Decision { street: u64::from(*street), actor: u64::from(*player), groups: data.as_ref().map_or(0, |d| d.buckets as u64), children: &below[id] }
            }
            Body::End { street, .. } => Part::End(&players[id], *street),
        };
        (&node.actions[..], part)
    };
    Ok(with_the_list(&of_the_tree(setup, model, subtree, &node, &theta_runtime::poker::in_a_fingerprint()), list))
}

/// A node as the fingerprint has it, whichever engine it is of.
enum Part<'a> {
    Decision { street: u64, actor: u64, groups: u64, children: &'a [usize] },
    /// Its players and the street it is on.
    End(&'a [usize], Option<u8>),
}

fn of_the_tree<'a>(setup: &HandSetup, model: &EquityModel, subtree: Option<&Subtree>, node: &dyn Fn(usize) -> (&'a [Action], Part<'a>), game: &[u8]) -> String {
    let mut words: Vec<u64> = vec![];
    // (Taken apart by name: a setting added to the hand does not compile until it is here.)
    let HandSetup { stacks, big_blind, small_blind, ante, ante_type, straddle, splash, skip_sb, moving_button, caps, compat, grain } = setup;
    let BetCaps { preflop, postflop } = caps;
    words.extend([u64::from(compat.is_hrc()), grain.times() as u64, stacks.len() as u64]);
    words.extend(stacks.iter().map(|&s| s as u64));
    words.extend([*big_blind, *small_blind, *ante, *splash].map(|x| x as u64));
    // (Nothing is posted, whoever would: 0.)
    let raised = matches!(model, EquityModel::Fgs { next_level: Some(l), .. } if l.ante > 0);
    words.push(match ante_type {
        _ if *ante == 0 && !raised => 0,
        AnteType::Regular => 0,
        AnteType::BigBlindAnteFirst => 1,
        AnteType::BigBlindBlindFirst => 2,
    });
    words.push(match straddle {
        Straddle::Off => 0,
        Straddle::Single => 1,
        Straddle::Double => 2,
        Straddle::Button => 3,
    });
    words.extend([u64::from(*skip_sb), u64::from(*moving_button)]);
    for StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } in [preflop, postflop] {
        for x in [*max_bet, *max_bet_total, max_raises.map(i64::from), *bet_increment, *min_bet] {
            words.extend(x.map_or([0, 0], |x| [1, x as u64]));
        }
    }
    match subtree {
        None => words.push(0),
        Some(start) => {
            words.push(start.boards.len() as u64);
            words.extend(&start.boards);
            for r in &start.ranges {
                words.push(r.as_ref().map_or(0, |r| r.len() as u64));
                words.extend(r.iter().flatten().map(|w| w.to_bits()));
            }
        }
    }
    let mut sum = Sha256::new();
    sum.update(game);
    let mut put = |words: &mut Vec<u64>| {
        sum.update(&words.drain(..).flat_map(u64::to_le_bytes).collect::<Vec<u8>>());
    };
    let mut stack = vec![0usize];
    while let Some(id) = stack.pop() {
        let (edge, part) = node(id);
        words.push(edge.len() as u64);
        words.extend(edge.iter().map(encode_action));
        match part {
            Part::Decision { street, actor, groups, children } => {
                words.extend([1, street, actor, groups, children.len() as u64]);
                stack.extend(children.iter().rev());
            }
            Part::End(players, street) => {
                words.extend([2, players.len() as u64, street.map_or(u64::MAX, u64::from)]);
                words.extend(players.iter().map(|&p| p as u64));
            }
        }
        if words.len() > 4096 {
            put(&mut words);
        }
    }
    put(&mut words);
    sum.finish_hex()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hand_of_another_game_has_another_fingerprint() {
        use theta_preflop::betting::{Compat, HandSetup};
        use super::EquityModel;
        use theta_preflop::mc::{McSolver, Rng, Sampling};
        use theta_preflop::tree::TreeRules;
        let setup = HandSetup::new(vec![1000, 1000], 100, 50, 0).with_compat(Compat::Fixed);
        let solver = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 2, &TreeRules::PushFold, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        let ours = super::of_the_hand(&solver);
        assert_eq!(ours, super::of_game(&solver, b"holdem\0no_limit\0"));
        for other in [&b"plo4\0pot_limit\0"[..], b"holdem\0limit\0"] {
            assert_ne!(ours, super::of_game(&solver, other));
        }
    }
}
