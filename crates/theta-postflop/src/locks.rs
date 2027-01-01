//! Making a nodelock, and what nodelocks a game holds (for the choice of the device and the GPU kernels).

use crate::kernel::Aux;
use crate::solver::average;
use crate::lock_error::LockError;
use crate::tree::{Node, NodeLock};
use crate::Game;

/// The nodelock of a decision of `actions` actions from `strategy` (`actions x hands`), for the hands of `mask`: each hand's frequencies made to add up
/// to 1, negative ones 0. Refused: rows that don't fit the decision, and a hand without any frequency, for which there is nothing to play.
pub(crate) fn nodelock(path: &str, mut strategy: Vec<f32>, mask: Vec<bool>, actions: usize) -> Result<NodeLock, LockError> {
    let hands = mask.len();
    if strategy.len() != actions * hands {
        return Err(LockError::Values { path: path.into(), values: strategy.len(), actions, hands });
    }
    for hand in (0..hands).filter(|&hand| mask[hand]) {
        let sum: f32 = (0..actions).map(|action| strategy[action * hands + hand].max(0.0)).sum();
        if !(sum > 0.0) || !sum.is_finite() {
            return Err(LockError::EmptyRow { path: path.into(), hand });
        }
        for action in 0..actions {
            let frequency = &mut strategy[action * hands + hand];
            *frequency = frequency.max(0.0) / sum;
        }
    }
    Ok(NodeLock { strategy, mask })
}

/// Whether decision `a` has a lock, frozen hands or is locked (`subtree_plan::lock_entry` is Some).
pub fn is_locked(a: &crate::tree::ActionNode) -> bool {
    a.locked || a.extra.as_deref().is_some_and(|e| e.lock.is_some() || e.frozen.is_some())
}

/// Whether some decision of `game` is locked ([`is_locked`]).
pub fn has_locks(game: &Game) -> bool {
    fn walk(n: &Node) -> bool {
        match n {
            Node::Action(a) => is_locked(a) || a.children.iter().any(walk),
            Node::Chance(c) => c.built_children().iter().any(walk),
            _ => false,
        }
    }
    walk(&game.root)
}

/// Takes every lock of Pio's (`ActionNode::locked`, `ActionNode::frozen`) off the game; Theta's nodelocks and all rows stay.
pub fn clear_pios(game: &mut Game) {
    fn walk(n: &mut Node) {
        match n {
            Node::Action(a) => {
                a.locked = false;
                a.set_frozen(None);
                a.children.iter_mut().for_each(walk);
            }
            Node::Chance(c) => c.built_children_mut().iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut game.root);
}

/// Whether some decision has a nodelock of Theta's (`Game::lock_strategy`, `Game::lock_decisions`).
pub fn has_nodelocks(game: &Game) -> bool {
    fn walk(n: &Node) -> bool {
        match n {
            Node::Action(a) => a.strategy_lock().is_some() || a.children.iter().any(walk),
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
/// locked hand's stay as they are, so they are set to its average here. Call it after Pio's lock commands; again it changes nothing.
/// (Until 2026-12-26 the opponent learned against the last iterate: a turn spot solved on stood still at 0.54 % of the pot.)
/// The predictions of the predictive variants beside those regrets go to 0.
/// Whether there is such a lock.
pub fn play_the_average(game: &mut Game) -> bool {
    let mut found = false;
    // (The predictions' tree has a decision's or a deal's children where a solve has been, else none.)
    fn walk_all(kids: &mut [Node], aux: Option<&mut Aux>, hands: [usize; 2], found: &mut bool) {
        let mut aux = aux.filter(|x| x.kids.len() == kids.len());
        for (i, c) in kids.iter_mut().enumerate() {
            walk(c, aux.as_deref_mut().map(|x| &mut x.kids[i]), hands, found);
        }
    }
    fn walk(n: &mut Node, mut aux: Option<&mut Aux>, hands: [usize; 2], found: &mut bool) {
        match n {
            Node::Action(a) => {
                // The node itself, so its rows borrow as separate fields.
                let a = &mut **a;
                let (n, n_act) = (hands[a.player], a.children.len());
                let held: Vec<usize> = a.plays_its_rows().map(|held| (0..n).filter(|&h| held(h)).collect()).unwrap_or_default();
                *found |= a.locked || a.frozen().is_some();
                if !held.is_empty() {
                    let avg = average(&a.sums(), n_act, n);
                    // As large as the row's largest: 16 bits keep it as well as the others.
                    let write = |regrets: &mut [f32]| {
                        let top = regrets.iter().fold(0.0f32, |m, &x| m.max(x));
                        let top = if top > 0.0 && top.is_finite() { top } else { 1.0 };
                        for &h in &held {
                            let sum: f32 = (0..n_act).map(|k| regrets[k * n + h].max(0.0)).sum();
                            if (0..n_act).any(|k| sum <= 0.0 || (regrets[k * n + h].max(0.0) / sum - avg[k * n + h]).abs() > 1e-6) {
                                (0..n_act).for_each(|k| regrets[k * n + h] = top * avg[k * n + h]);
                            }
                        }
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
                    if let Some(x) = aux.as_deref_mut().filter(|x| x.pred.len() == n_act * n) {
                        held.iter().for_each(|&h| (0..n_act).for_each(|k| x.pred[k * n + h] = 0.0));
                    }
                }
                walk_all(&mut a.children, aux, hands, found);
            }
            Node::Chance(c) => walk_all(c.built_children_mut(), aux, hands, found),
            _ => {}
        }
    }
    let hands = [0, 1].map(|p| game.t.hands[p].len());
    let mut aux = game.take_predictions();
    walk(&mut game.root, aux.as_mut(), hands, &mut found);
    game.set_predictions(aux);
    found
}
