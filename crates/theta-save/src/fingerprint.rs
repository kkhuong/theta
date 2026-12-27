//! The fingerprint of a hand before the flop as it was built: SHA-256 of everything but the payoffs that makes it another hand, as the engine has it. A file
//! from which this Theta builds another hand is refused by it. (What the ends pay is not in it: those functions differ in the last bit between machines.
//! theta-hrc's `compare` says a difference there, with both numbers.)
//!
//! In order: the poker game (`theta_runtime::poker`), then 64-bit little-endian words: the rules; the table; for a calculation from a later street the boards and every seat's weights (their bits); then the
//! nodes from the root, each before its children: the actions on the way to it, and of a decision its street, player, number of card groups and actions, of an
//! end its players.

use crate::encode_action;
use theta_preflop::abstraction::sha256::Sha256;
use theta_preflop::betting::{AnteType, HandSetup, Straddle};
use theta_preflop::mc::{McSolver, NodeKind};
use theta_preflop::nash::EquityModel;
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
    let mut words: Vec<u64> = vec![];
    // (Taken apart by name: a setting added to the hand does not compile until it is here.)
    let HandSetup { stacks, big_blind, small_blind, ante, ante_type, straddle, splash, skip_sb, moving_button, caps, compat, grain } = &solver.setup;
    let BetCaps { preflop, postflop } = caps;
    words.extend([u64::from(compat.is_hrc()), grain.times() as u64, stacks.len() as u64]);
    words.extend(stacks.iter().map(|&s| s as u64));
    words.extend([*big_blind, *small_blind, *ante, *splash].map(|x| x as u64));
    // (Nothing is posted, whoever would: 0.)
    let raised = matches!(&solver.valuation.model, EquityModel::Fgs { next_level: Some(l), .. } if l.ante > 0);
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
    match solver.subtree() {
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
        let node = &solver.nodes[id];
        words.push(node.edge.len() as u64);
        words.extend(node.edge.iter().map(encode_action));
        match &node.kind {
            NodeKind::Decision(d) => {
                words.extend([1, d.street as u64, d.actor as u64, d.buckets() as u64, d.children.len() as u64]);
                stack.extend(d.children.iter().rev());
            }
            NodeKind::End(e) => {
                words.extend([2, e.players.len() as u64]);
                words.extend(e.players.iter().map(|&p| p as u64));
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
