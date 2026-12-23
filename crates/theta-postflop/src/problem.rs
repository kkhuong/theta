//! What a game is solving, as one number (`Game::problem_fingerprint`), and how far it is (`Game::state_fingerprint`):
//! whoever wants to continue a solve compares these instead of a list of settings somebody has to keep complete.
//! `Game` and `NodeExtra` are taken apart without `..`: a new setting does not compile until it is counted here.
//!
//! The numbers hold within one process and one built game (payoff tables and bunching weights are told apart by
//! where they are, so the same table set again counts as another problem: a caller then solves anew, which is right,
//! only slower).

use super::Game;
use crate::tree::{ActionNode, Node, NodeExtra, NodeLock};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

fn floats(h: &mut DefaultHasher, v: &[f32]) {
    v.len().hash(h);
    v.iter().for_each(|x| x.to_bits().hash(h));
}

fn attached(h: &mut DefaultHasher, a: &ActionNode) {
    if a.locked {
        (a.id, "locked").hash(h);
    }
    if let Some(e) = a.extra.as_deref() {
        let NodeExtra { lock, frozen, incentives } = e;
        a.id.hash(h);
        if let Some(NodeLock { strategy, mask }) = lock {
            "nodelock".hash(h);
            floats(h, strategy);
            mask.hash(h);
        }
        frozen.hash(h);
        if let Some(i) = incentives {
            "incentives".hash(h);
            floats(h, i);
        }
    }
}

fn walk(h: &mut DefaultHasher, n: &Node) {
    match n {
        Node::Action(a) => {
            attached(h, a);
            a.children.iter().for_each(|c| walk(h, c));
        }
        Node::Chance(c) => c.built_children().iter().for_each(|c| walk(h, c)),
        _ => {}
    }
}

impl Game {
    fn hash_problem(&self, h: &mut DefaultHasher) {
        let Game {
            cfg, t, root, rake_fraction, rake_cap, payoff, rake_folds, trust, kernel, last_iterate, compact_sums,
            // How the tree is held, not what it is.
            reduced: _, stamp: _, parked: _,
            // `state_fingerprint`.
            iteration: _, restarts: _, restart_pending: _,
        } = self;
        format!("{cfg:?}").hash(h);
        for p in 0..2 {
            t.hands[p].hash(h);
            floats(h, &t.weights[p]);
        }
        t.bunching.as_ref().map(|b| std::sync::Arc::as_ptr(b) as usize).hash(h);
        (rake_fraction.to_bits(), rake_cap.to_bits(), rake_folds, last_iterate, compact_sums).hash(h);
        payoff.as_ref().map(|p| std::sync::Arc::as_ptr(p) as usize).hash(h);
        format!("{:?}", kernel.opts).hash(h);
        trust.as_ref().and_then(|_| self.trust()).map(|(hero, p)| (hero, p.to_bits())).hash(h);
        walk(h, root);
    }

    /// The whole problem: tree, menus, ranges, payoffs, rake, bunching, trust, solver options and everything attached
    /// to a decision (nodelocks, a player model's too, frozen hands, incentives).
    pub fn problem_fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.hash_problem(&mut h);
        h.finish()
    }

    /// The problem and where its solve is: iterations, restarts of the averages, and a restart still to come. Equal
    /// numbers mean nothing was set, removed or solved in between.
    pub fn state_fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.hash_problem(&mut h);
        (self.iteration, self.restarts, self.restart_pending).hash(&mut h);
        h.finish()
    }

    /// Everything attached to `from` (nodelocks, player models, frozen hands, incentives, trust), set on this game
    /// too, which must be the same tree. Dead-card rivers may be merged on one side only: an attachment on a river
    /// builds them one by one (`unmerge_dead_rivers`), on this side too then.
    pub fn attach_from(&mut self, from: &Game) -> Result<(), String> {
        fn copy(to: &mut Node, from: &Node) -> bool {
            match (to, from) {
                (Node::Action(t), Node::Action(f)) => {
                    if t.actions[..] != f.actions[..] {
                        return false;
                    }
                    t.locked = f.locked;
                    t.extra = f.extra.clone();
                    if let Some(NodeLock { strategy, mask }) = f.strategy_lock() {
                        let row = if t.strat_sum.is_empty() { &mut t.regrets } else { &mut t.strat_sum };
                        // 8-bit rows have no place for it: the readers take the lock itself.
                        for (i, x) in row.iter_mut().enumerate() {
                            if mask[i % mask.len()] {
                                *x = strategy[i];
                            }
                        }
                    }
                    t.children.iter_mut().zip(&f.children).all(|(t, f)| copy(t, f))
                }
                (Node::Chance(t), Node::Chance(f)) => {
                    // Neither a shared river deal (compact storage) nor one with dead-card rivers merged holds attachments.
                    let merged = |c: &crate::tree::ChanceNode| c.mirrors.iter().any(|m| m.pair == crate::tree::IDENTITY_PAIR);
                    f.is_shared() || (merged(f) && !merged(t)) || (t.cards == f.cards && t.children_mut().iter_mut().zip(f.children()).all(|(t, f)| copy(t, f)))
                }
                (Node::Action(_) | Node::Chance(_), _) | (_, Node::Action(_) | Node::Chance(_)) => false,
                _ => true,
            }
        }
        if !from.reduced {
            self.expand_isomorphic();
        } else if !from.has_dead_rivers() {
            self.unmerge_dead_rivers();
        }
        self.unshare_rivers();
        // Reduced by dead-card rivers alone (no suit swap), `from` stands for the full tree too.
        let dead_only = from.reduced && !from.t.sym.contains(&true);
        if (self.reduced != from.reduced && !dead_only) || !copy(&mut self.root, &from.root) {
            return Err("the two spots have different trees".into());
        }
        match from.trust() {
            Some((hero, p)) => self.set_trust(hero, p)?,
            None => self.clear_trust(),
        }
        if self.iteration > 0 {
            self.restart_pending = true;
        }
        Ok(())
    }
}
