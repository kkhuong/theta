//! What nodelocks a game holds, for the choice of the device and the GPU kernels.

use crate::solver::average;
use crate::tree::Node;
use crate::Game;

/// Whether some decision of `game` has a lock, frozen hands or is locked (`subtree_plan::lock_entry` is Some).
pub fn has_locks(game: &Game) -> bool {
    fn walk(n: &Node) -> bool {
        match n {
            Node::Action(a) => a.locked || a.extra.as_deref().is_some_and(|e| e.lock.is_some() || e.frozen.is_some()) || a.children.iter().any(walk),
            Node::Chance(c) => c.built_children().iter().any(walk),
            _ => false,
        }
    }
    walk(&game.root)
}

/// Bytes of one copy of the list of `game`'s locks a GPU run is given (`subtree_plan::lock_entry`: a flag per hand and the strategy rows, 4 bytes
/// each).
pub fn lock_list_bytes(game: &Game) -> u64 {
    fn walk(n: &Node, hands: [u64; 2]) -> u64 {
        match n {
            Node::Action(a) => {
                let mine = if a.locked || a.strategy_lock().is_some() || a.frozen().is_some() { 4 * hands[a.player] * (1 + a.actions.len() as u64) } else { 0 };
                mine + a.children.iter().map(|c| walk(c, hands)).sum::<u64>()
            }
            Node::Chance(c) => c.built_children().iter().map(|c| walk(c, hands)).sum(),
            _ => 0,
        }
    }
    walk(&game.root, [game.t.hands[0].len() as u64, game.t.hands[1].len() as u64])
}

/// The hands of Pio's locks (`ActionNode::locked`, `ActionNode::frozen`) play, while Theta's kernel solves on, the average strategy they
/// had when they were locked: what every answer shows, and what Pio's walks play. Theta's kernel plays the match of a hand's regrets, and a
/// locked hand's stay as they are, so they are set to its average here. Call it after Pio's lock commands; again it changes no strategy.
/// (Until 2026-12-26 the opponent learned against the last iterate: a turn spot solved on stood still at 0.54 % of the pot.)
pub fn play_the_average(game: &mut Game) {
    fn walk(n: &mut Node, hands: [usize; 2]) {
        match n {
            Node::Action(a) => {
                // The node itself, so its rows borrow as separate fields.
                let a = &mut **a;
                let (n, n_act) = (hands[a.player], a.children.len());
                let held: Vec<usize> = a.plays_its_rows().map(|held| (0..n).filter(|&h| held(h)).collect()).unwrap_or_default();
                if !held.is_empty() {
                    let avg = average(&a.sums(), n_act, n);
                    // As large as the row's largest: 16 bits keep it as well as the others.
                    let write = |regrets: &mut [f32]| {
                        let top = regrets.iter().fold(0.0f32, |m, &x| m.max(x));
                        let top = if top > 0.0 && top.is_finite() { top } else { 1.0 };
                        held.iter().for_each(|&h| (0..n_act).for_each(|k| regrets[k * n + h] = top * avg[k * n + h]));
                    };
                    // (A last iterate has no other average than its regrets' match.)
                    match a.packed.as_deref_mut() {
                        Some(p) if !p.is_fp8() || p.has_sums8() => {
                            let mut r = vec![0.0; n_act * n];
                            p.load_regrets(&mut r);
                            write(&mut r);
                            p.store_regrets(&r, n);
                        }
                        None if !a.strat_sum.is_empty() && a.regrets.len() == n_act * n => write(&mut a.regrets),
                        _ => {}
                    }
                }
                a.children.iter_mut().for_each(|c| walk(c, hands));
            }
            Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| walk(c, hands)),
            _ => {}
        }
    }
    let hands = [0, 1].map(|p| game.t.hands[p].len());
    walk(&mut game.root, hands);
}
