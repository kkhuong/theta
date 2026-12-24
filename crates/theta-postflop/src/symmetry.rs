//! Whether the whole problem still maps onto itself under a suit swap, for the reduced tree
//! (`BuildOptions::isomorphic`). The tree's part (starting board, ranges, menus) is fixed when it is built:
//! `Tables::sym`, `tree::live_pairs`. This module is the part that is attached to decisions afterwards.
//!
//! Everything a caller attaches to one decision (a nodelock, frozen hands, incentives) goes through
//! `Game::attach_at`. A swap survives an attachment only if it leaves the decision where it is (no turn or river card
//! of its path has one of the two suits) and the attachment as it is (suit twins get the same). If one of the
//! problem's swaps does not survive, the tree is expanded first: a nodelock on one line changes how both players
//! reach every other, so no part of the tree may keep a broken symmetry.
//!
//! `NodeExtra` is taken apart field by field in the two functions below, without `..`: a new kind of attachment does
//! not compile until it says how it behaves under a swap.

use super::Game;
use crate::tree::{live_pairs, Node, NodeExtra, NodeLock};

/// Whether suit twins (`perm`) are treated alike.
fn same_under(e: &NodeExtra, perm: &[u32]) -> bool {
    let NodeExtra { lock, frozen, incentives } = e;
    let n = perm.len();
    let twins = || perm.iter().enumerate().map(|(h, &q)| (h, q as usize)).filter(|(h, q)| h < q);
    let lock_ok = lock.as_ref().is_none_or(|NodeLock { strategy, mask }| {
        twins().all(|(h, q)| {
            mask[h] == mask[q] && (!mask[h] || strategy.chunks_exact(n).all(|row| (row[h] - row[q]).abs() <= 1e-5))
        })
    });
    let frozen_ok = frozen.as_ref().is_none_or(|f| twins().all(|(h, q)| f[h] == f[q]));
    // One number per action, the same for every hand.
    let _ = incentives;
    lock_ok && frozen_ok
}

/// The attachments of a decision whose hand `h` is hand `perm[h]` of the decision `e` belongs to.
pub(super) fn in_frame(e: &NodeExtra, perm: &[u32]) -> NodeExtra {
    let NodeExtra { lock, frozen, incentives } = e;
    let row = |r: &[f32]| perm.iter().map(|&q| r[q as usize]).collect::<Vec<f32>>();
    let flags = |f: &[bool]| perm.iter().map(|&q| f[q as usize]).collect::<Vec<bool>>();
    NodeExtra {
        lock: lock.as_ref().map(|NodeLock { strategy, mask }| NodeLock {
            strategy: strategy.chunks_exact(perm.len()).flat_map(row).collect(),
            mask: flags(mask),
        }),
        frozen: frozen.as_deref().map(flags),
        incentives: incentives.clone(),
    }
}

impl Game {
    /// Makes room for `extra` on the decision at `path` alone: the full tree is built first when the reduced one
    /// could not hold it (the module's comment).
    pub(super) fn attach_at(&mut self, path: &str, extra: &NodeExtra) -> Result<(), String> {
        if self.t.fast_iso {
            self.sync_isomorphic();
            self.t.fast_iso = false;
        }
        if !self.reduced {
            return Ok(());
        }
        // A dead-card river's subtree stands for other cards too (`Builder::dead_rivers`): anything attached goes on
        // the full tree.
        if has_dead_rivers(&self.root) {
            self.expand_isomorphic();
            return Ok(());
        }
        let at = self.walk_path(path)?;
        let Node::Action(a) = at.node else {
            return Err(format!("{path} is not a decision"));
        };
        let stays = live_pairs(&at.board[self.t.root_cards..], &self.t.sym);
        let keeps = (0..6).filter(|&k| self.t.sym[k]).all(|k| stays[k] && self.t.suit_perm[a.player][k].as_ref().is_some_and(|q| same_under(extra, q)));
        if !keeps {
            self.expand_isomorphic();
        }
        Ok(())
    }

    /// Whether everything attached to the reduced tree treats suit twins alike (a decision stands for its twins on
    /// the left-out cards too, as a player model means it): checked after attachments that did not go through
    /// `attach_at` (`lock_player_with`, a loaded file). Always true on a full tree.
    pub fn attachments_symmetric(&self) -> bool {
        fn walk(g: &Game, n: &Node) -> bool {
            match n {
                Node::Action(a) => {
                    a.extra.as_deref().is_none_or(|e| {
                        let live = live_pairs(&a.board[g.t.root_cards..], &g.t.sym);
                        (0..6).filter(|&k| live[k]).all(|k| g.t.suit_perm[a.player][k].as_ref().is_some_and(|q| same_under(e, q)))
                    }) && a.children.iter().all(|c| walk(g, c))
                }
                Node::Chance(c) => c.built_children().iter().all(|c| walk(g, c)),
                _ => true,
            }
        }
        fn attached(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.extra.is_some() || a.children.iter().any(attached),
                Node::Chance(c) => c.built_children().iter().any(attached),
                _ => false,
            }
        }
        !self.reduced || (walk(self, &self.root) && !(has_dead_rivers(&self.root) && attached(&self.root)))
    }

    /// `attachments_symmetric`, or the full tree.
    pub(crate) fn expand_if_asymmetric(&mut self) {
        if !self.attachments_symmetric() {
            self.expand_isomorphic();
        }
    }
}

impl Game {
    /// An error when every pair of hands shares a card: no deal exists and every value is 0 / 0 (as the multiway build
    /// refuses). `new` does not call it: theta-pio builds such trees as PioSOLVER does and answers "undefined".
    /// Stops at the first pair that can be dealt, so only ranges of a few combos are walked at length.
    pub fn check_deal(&self) -> Result<(), String> {
        let [x, y] = &self.t.hands;
        if x.iter().any(|&(a, b)| y.iter().any(|&(c, d)| a != c && a != d && b != c && b != d)) {
            return Ok(());
        }
        Err("no deal: the two ranges share all their cards (no hands for both players at once)".into())
    }
}

/// Whether a reduced tree holds dead-card rivers (`tree::IDENTITY_PAIR` mirrors; `Builder::dead_rivers`).
pub(super) fn has_dead_rivers(n: &Node) -> bool {
    match n {
        Node::Action(a) => a.children.iter().any(has_dead_rivers),
        Node::Chance(c) => c.mirrors.iter().any(|m| m.pair == crate::tree::IDENTITY_PAIR) || c.built_children().iter().any(has_dead_rivers),
        _ => false,
    }
}
