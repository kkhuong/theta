//! What a game is solving, as one number (`Game::problem_fingerprint`), and how far it is (`Game::state_fingerprint`):
//! whoever wants to continue a solve compares these instead of a list of settings somebody has to keep complete.
//! `Game` and `NodeExtra` are taken apart without `..`: a new setting does not compile until it is counted here.
//!
//! The numbers hold within one process and one built game (payoff tables and bunching weights are told apart by
//! where they are, so the same table set again counts as another problem: a caller then solves anew, which is right,
//! only slower).

use theta_runtime::error::Error;
use super::symmetry::in_frame;
use super::{twin_child, Frame, Game, Tables};
use crate::tree::{ActionNode, ChanceNode, Node, NodeExtra, NodeLock};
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
            // What the walks found, not the problem.
            apart: _,
            // What its files say of it.
            notes: _,
            strategies_of: _,
            #[cfg(test)]
            untied: _,
            // `state_fingerprint`.
            iteration: _, restarts: _, restart_pending: _, averaging: _,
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
        (self.iteration, self.restarts, self.restart_pending, self.averaging).hash(&mut h);
        h.finish()
    }

    /// Everything attached to `from` (nodelocks, player models, frozen hands, incentives, trust), set on this game
    /// too, in place of what it had: the same tree (board, hands, pots, menus and cards), else an error, and the
    /// attachments stay as they were. Each side may be the full tree or a reduced one (suit isomorphism, dead-card
    /// rivers merged). An attachment builds the cards it tells apart, so this side is first built out as far as `from`
    /// is; then every decision here takes what the decision standing for it there has, in its own hands.
    pub fn attach_from(&mut self, from: &Game) -> Result<(), Error> {
        let mask = |g: &Game| crate::cards::mask_of(&g.cfg.board);
        if self.t.hands != from.t.hands || mask(self) != mask(from) {
            return Err("the two spots have different ranges or boards".into());
        }
        if !from.reduced {
            self.expand_isomorphic();
        } else if !from.has_dead_rivers() {
            self.unmerge_dead_rivers();
        }
        self.unshare_rivers();
        if !same_tree(&self.root, &from.root, &from.t, None, LeftOut::Alike) {
            return Err("the two spots have different trees".into());
        }
        copy_attached(&mut self.root, &from.root, &from.t, None);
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

/// The subtree of card `i` at a deal (shared river subtrees, compact storage: their one shape, which never holds
/// attachments).
fn subtree(c: &ChanceNode, i: usize) -> &Node {
    c.shape().unwrap_or_else(|| &c.children()[i])
}

/// What [`same_tree`] asks of the cards `to` leaves out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LeftOut {
    /// Left out in `from` too, for the same card.
    Alike,
    /// Whichever: nothing in `from` tells twins apart.
    Any,
}

/// Whether `to` is the tree `from` (tables `g`) stands for, or a part of it left out in `from` too: the same decisions,
/// menus, pots and terminals, the same cards at every deal. `frame`: `to`'s cards and hands in `from` (`twin_child`).
pub(super) fn same_tree(to: &Node, from: &Node, g: &Tables, frame: Option<&Frame>, left_out: LeftOut) -> bool {
    match (to, from) {
        (Node::Action(t), Node::Action(f)) => {
            (t.player, t.pot, t.invested) == (f.player, f.pot, f.invested)
                && t.actions[..] == f.actions[..]
                && t.children.len() == f.children.len()
                && t.children
                    .iter()
                    .zip(&f.children)
                    .all(|(t, f)| same_tree(t, f, g, frame, left_out))
        }
        (Node::Chance(t), Node::Chance(f)) => {
            // As many cards, every built one there, and every left-out one left out there for the same card: the same.
            t.weight == f.weight
                && t.cards.len() + t.mirrors.len() == f.cards.len() + f.mirrors.len()
                && (left_out == LeftOut::Any || t.mirrors.iter().all(|m| {
                    frame.is_none()
                        && f.mirrors.iter().any(|n| {
                            (n.card, n.pair, f.cards[n.rep]) == (m.card, m.pair, t.cards[m.rep])
                        })
                }))
                && t.cards.iter().zip(t.children()).all(|(&card, t)| {
                    twin_child(g, f, card, frame).is_some_and(|(i, below)| {
                        same_tree(t, subtree(f, i), g, below.as_ref().or(frame), left_out)
                    })
                })
        }
        (
            Node::Fold {
                folder: tf,
                pot: tp,
                invested: ti,
            },
            Node::Fold {
                folder,
                pot,
                invested,
            },
        ) => (tf, tp, ti) == (folder, pot, invested),
        (
            Node::Showdown {
                pot: tp,
                invested: ti,
                ..
            },
            Node::Showdown { pot, invested, .. },
        ) => (tp, ti) == (pot, invested),
        _ => false,
    }
}

/// What sits on the decisions from `from` on, set on the same decisions of `to`, a tree that begins there and may offer more at its first
/// decision (`tree::Inside::more_sizes`). `g`, `frame`: as [`same_tree`].
pub(super) fn attach_below(to: &mut Node, from: &Node, g: &Tables, frame: Option<&Frame>) -> Result<(), Error> {
    let other = || Error::new("the hand's tree was changed since it was built: a part of it cannot be built again");
    let (Node::Action(t), Node::Action(f)) = (&mut *to, from) else { return Err(other()) };
    if t.actions.len() == f.actions.len() {
        if !same_tree(to, from, g, frame, LeftOut::Any) {
            return Err(other());
        }
        copy_attached(to, from, g, frame);
        return Ok(());
    }
    for (action, below) in f.actions.iter().zip(&f.children) {
        let at = t.actions.iter().position(|a| a == action).ok_or_else(other)?;
        if !same_tree(&t.children[at], below, g, frame, LeftOut::Any) {
            return Err(other());
        }
        copy_attached(&mut t.children[at], below, g, frame);
    }
    Ok(())
}

/// `Game::attach_from` on two trees `same_tree` accepts: every decision of `to` gets exactly the attachments of the
/// decision standing for it in `from`.
fn copy_attached(to: &mut Node, from: &Node, g: &Tables, frame: Option<&Frame>) {
    match (to, from) {
        (Node::Action(t), Node::Action(f)) => {
            let t = &mut **t;
            t.locked = f.locked;
            t.extra = match (f.extra.as_deref(), frame) {
                (Some(e), Some(fr)) => Some(Box::new(in_frame(e, &fr.perm[f.player]))),
                (e, _) => e.cloned().map(Box::new),
            };
            if let Some(NodeLock { strategy, mask }) = crate::tree::lock_of(&t.extra) {
                let row = if t.strat_sum.is_empty() {
                    &mut t.regrets
                } else {
                    &mut t.strat_sum
                };
                // 8-bit rows have no place for it: the readers take the lock itself.
                for (i, x) in row.iter_mut().enumerate() {
                    if mask[i % mask.len()] {
                        *x = strategy[i];
                    }
                }
            }
            for (t, f) in t.children.iter_mut().zip(&f.children) {
                copy_attached(t, f, g, frame);
            }
        }
        (Node::Chance(t), Node::Chance(f)) => {
            let cards = t.cards.clone();
            for (t, &card) in t.children_mut().iter_mut().zip(&cards) {
                let (i, below) =
                    twin_child(g, f, card, frame).expect("same_tree checked the cards");
                copy_attached(t, subtree(f, i), g, below.as_ref().or(frame));
            }
        }
        _ => {}
    }
}
