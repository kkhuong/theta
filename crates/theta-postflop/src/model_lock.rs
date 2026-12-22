//! Play as model: lock every decision of one player at once (theta-api's player models,
//! `postflop_play_as_model`). After GTOpen's "Play as model" (github.com/MatthewPDingle/GTOpen,
//! Apache-2.0; docs/using_gtopen.md), reimplemented here.
//!
//! A walk over the built tree hands each decision of the player, with its line, its actions,
//! its average strategy and the player's reach, to a function that returns the rows to lock (or
//! `None` to leave the decision free). The locks are the same as `lock_strategy`'s (whole node,
//! the strategy sum set to the locked rows). On a suit-isomorphic tree each built decision stands
//! for its suit twins too; the rows are derived from the decision's own strategy and reach, which
//! are suit-symmetric where the tree is, so the reduced tree stays exact without expanding it.

use super::{fast, Game};
use crate::tree::{child_id, Node, NodeLock};

/// What the function sees of one decision.
pub struct ModelNode<'a> {
    /// The decision's path (`r:0:...`).
    pub path: &'a str,
    pub player: usize,
    /// The child tokens (`f`, `c`, `b<to>`), as in paths.
    pub tokens: Vec<String>,
    /// The pot before this street and each player's chips in on this street (as `postflop_node`).
    pub pot: f64,
    pub invested: [f64; 2],
    /// Cards on the board at the decision (3 flop, 4 turn, 5 river).
    pub board_len: usize,
    /// The actions before it in the tree: (player, token, board length when taken).
    pub line: &'a [(usize, String, usize)],
}

impl Game {
    /// Locks every decision of `player` the function returns rows for (`actions x hands`,
    /// action-major, normalised here) and that `skip` does not exclude (e.g. the user's own
    /// locks). Returns the paths locked.
    pub fn lock_player_with(
        &mut self,
        player: usize,
        skip: &dyn Fn(&str) -> bool,
        f: &mut dyn FnMut(&ModelNode, &[f32], &[f32]) -> Option<Vec<f32>>,
    ) -> Result<Vec<String>, String> {
        if self.is_compressed() {
            return Err("turn compression off before locking".into());
        }
        if self.t.fast_iso {
            self.sync_isomorphic();
        }
        // Locks are kept on the nodes: shared river subtrees (compact storage) are built for good first.
        self.unshare_rivers();
        // A decision of the reduced tree stands for its suit twins, whose paths the walk never names: a `skip` that
        // leaves out one twin and not another (the user's nodelock on the 5h turn, not the 5d) needs the full tree.
        if self.reduced {
            let perms = suit_perms(&self.t.sym);
            if !perms.is_empty() && skip_splits_twins(&self.root, player, &mut vec![("r:0".to_string(), None)], &perms, skip) {
                self.expand_isomorphic();
            }
        }
        let hands = self.t.hands[player].clone();
        let weights = self.t.weights[player].clone();
        let mut locked = Vec::new();
        let mut line = Vec::new();
        walk(&mut self.root, player, &hands, weights, "r:0".to_string(), &mut line, skip, f, &mut locked)?;
        if !locked.is_empty() {
            self.t.fast_iso = false;
            self.expand_if_asymmetric();
            if self.iteration > 0 {
                self.restart_pending = true;
            }
        }
        Ok(locked)
    }

    /// Removes the locks of `player`'s decisions, except where `keep` says so. Returns how many.
    pub fn unlock_player(&mut self, player: usize, keep: &dyn Fn(&str) -> bool) -> usize {
        fn go(n: &mut Node, player: usize, path: String, keep: &dyn Fn(&str) -> bool, count: &mut usize) {
            match n {
                Node::Action(a) => {
                    if a.player == player && a.strategy_lock().is_some() && !keep(&path) {
                        a.set_strategy_lock(None);
                        *count += 1;
                    }
                    let inv = a.invested;
                    for c in a.children.iter_mut() {
                        let p = format!("{path}:{}", child_id(inv, c));
                        go(c, player, p, keep, count);
                    }
                }
                // Shared river subtrees (compact storage) are never locked (a lock unshares its deal).
                Node::Chance(c) => {
                    for (card, child) in c.cards.clone().into_iter().zip(c.built_children_mut().iter_mut()) {
                        go(child, player, format!("{path}:{}", crate::cards::card_str(card)), keep, count);
                    }
                }
                _ => {}
            }
        }
        let mut count = 0;
        go(&mut self.root, player, "r:0".to_string(), keep, &mut count);
        if count > 0 && self.iteration > 0 {
            self.restart_pending = true;
        }
        count
    }
}

#[allow(clippy::too_many_arguments)]
fn walk(
    n: &mut Node,
    player: usize,
    hands: &[(u8, u8)],
    reach: Vec<f32>,
    path: String,
    line: &mut Vec<(usize, String, usize)>,
    skip: &dyn Fn(&str) -> bool,
    f: &mut dyn FnMut(&ModelNode, &[f32], &[f32]) -> Option<Vec<f32>>,
    locked: &mut Vec<String>,
) -> Result<(), String> {
    match n {
        Node::Action(a) => {
            let nh = hands.len();
            let n_act = a.actions.len();
            let tokens: Vec<String> = a.children.iter().map(|c| child_id(a.invested, c)).collect();
            // Only the player's own decisions matter here (the other player's hands differ in number).
            let mut avg = Vec::new();
            if a.player == player {
                avg = vec![0f32; n_act * nh];
                if !a.strat_sum.is_empty() || a.packed.is_some() || !a.regrets.is_empty() {
                    fast::average_of(a, nh, &mut avg);
                } else {
                    avg.iter_mut().for_each(|x| *x = 1.0 / n_act as f32);
                }
            }
            if a.player == player && n_act >= 2 && !skip(&path) {
                // The player's reach, without hands the board blocks.
                let r: Vec<f32> = (0..nh).map(|h| if a.board.contains(&hands[h].0) || a.board.contains(&hands[h].1) { 0.0 } else { reach[h] }).collect();
                let node = ModelNode { path: &path, player, tokens: tokens.clone(), pot: a.pot, invested: a.invested, board_len: a.board.len(), line };
                if let Some(mut st) = f(&node, &avg, &r) {
                    if st.len() != n_act * nh {
                        return Err(format!("{path}: {} values for {n_act} actions x {nh} hands", st.len()));
                    }
                    for h in 0..nh {
                        let sum: f32 = (0..n_act).map(|i| st[i * nh + h].max(0.0)).sum();
                        for i in 0..n_act {
                            st[i * nh + h] = if sum > 0.0 && sum.is_finite() { st[i * nh + h].max(0.0) / sum } else if i == 0 { 1.0 } else { 0.0 };
                        }
                    }
                    if a.packed.is_none() && a.strat_sum.len() == st.len() {
                        a.strat_sum.copy_from_slice(&st);
                    }
                    a.set_strategy_lock(Some(NodeLock { strategy: st, mask: vec![true; nh] }));
                    locked.push(path.clone());
                }
            }
            // The strategy that leads on: the lock where there is one.
            let play: Vec<f32> = match a.strategy_lock() {
                Some(l) if a.player == player => l.strategy.clone(),
                _ => avg,
            };
            let board_len = a.board.len();
            let actor = a.player;
            for (i, c) in a.children.iter_mut().enumerate() {
                let next: Vec<f32> = if actor == player { (0..nh).map(|h| reach[h] * play[i * nh + h]).collect() } else { reach.clone() };
                line.push((actor, tokens[i].clone(), board_len));
                walk(c, player, hands, next, format!("{path}:{}", tokens[i]), line, skip, f, locked)?;
                line.pop();
            }
        }
        Node::Chance(c) => {
            let cards = c.cards.clone();
            for (card, child) in cards.into_iter().zip(c.children_mut().iter_mut()) {
                walk(child, player, hands, reach.clone(), format!("{path}:{}", crate::cards::card_str(card)), line, skip, f, locked)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Every suit permutation but the identity made of the swaps in `sym` (`tree::SUIT_PAIRS`): the twins of a path.
fn suit_perms(sym: &[bool; 6]) -> Vec<[u8; 4]> {
    let mut all = vec![[0u8, 1, 2, 3]];
    let mut i = 0;
    while i < all.len() {
        for (k, &(a, b)) in crate::tree::SUIT_PAIRS.iter().enumerate() {
            if sym[k] {
                let mut q = all[i];
                q.swap(a as usize, b as usize);
                if !all.contains(&q) {
                    all.push(q);
                }
            }
        }
        i += 1;
    }
    all.split_off(1)
}

/// Whether `skip` tells apart two suit twins (`perms`) of a decision of `player`. `parts` is the path so far, each
/// part with its card when it is a deal.
fn skip_splits_twins(n: &Node, player: usize, parts: &mut Vec<(String, Option<u8>)>, perms: &[[u8; 4]], skip: &dyn Fn(&str) -> bool) -> bool {
    let join = |perm: Option<&[u8; 4]>, parts: &[(String, Option<u8>)]| {
        let mut s = String::new();
        for (i, (text, card)) in parts.iter().enumerate() {
            if i > 0 {
                s.push(':');
            }
            match (perm, card) {
                (Some(q), Some(c)) => s.push_str(&crate::cards::card_str((c & !3) | q[(c & 3) as usize])),
                _ => s.push_str(text),
            }
        }
        s
    };
    match n {
        Node::Action(a) => {
            if a.player == player && a.actions.len() >= 2 && parts.iter().any(|p| p.1.is_some()) {
                let here = skip(&join(None, parts));
                if perms.iter().any(|q| skip(&join(Some(q), parts)) != here) {
                    return true;
                }
            }
            a.children.iter().any(|c| {
                parts.push((child_id(a.invested, c), None));
                let split = skip_splits_twins(c, player, parts, perms, skip);
                parts.pop();
                split
            })
        }
        Node::Chance(c) => c.cards.iter().zip(c.built_children().iter()).any(|(&card, child)| {
            parts.push((crate::cards::card_str(card), Some(card)));
            let split = skip_splits_twins(child, player, parts, perms, skip);
            parts.pop();
            split
        }),
        _ => false,
    }
}
