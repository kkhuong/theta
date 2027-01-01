//! What every measuring walk of a multiway game checks of suit twins, for any number of players: `crate::twins`, the same check the
//! 2-way walks run (results/suit_check_2026-12-24, results/twin_check_multiway_2026-12-25). This file translates: hands are combo
//! numbers here, a chance node's left-out cards `(card, child, swap)`. Which solves have been tested so: `support::untested`.

use theta_runtime::error::Error;
use super::showdown::combo_cards_table;
use super::solver::{Ctx, Game};
use super::tree::{ChanceNode, Node};
use crate::cards::Card;
use crate::tree::{board_pairs, Mirror};
use crate::twins::{self, Own};

impl Ctx {
    /// At a deal of a measuring walk for `trav`: the left-out cards whose twin does not stand for them, because some opponent comes
    /// here in another way with the two hands of a pair of twins, each valued by `walk(the twin's child, its card, the reaches)`. The rows are in
    /// the twin's frame, as the child's own (`twins::left_out`). `trav`'s own reach is not asked: it values nothing.
    pub(super) fn left_out<R: Send>(&self, c: &ChanceNode, trav: usize, reach: &[Vec<f32>], walk: impl Fn(&Node, Card, &[Vec<f32>]) -> R + Sync) -> Own<R> {
        if c.iso.is_empty() {
            return Own::NONE;
        }
        let others: Vec<usize> = (0..self.n).filter(|&p| p != trav).collect();
        let opponents: Vec<&[f32]> = others.iter().map(|&p| &reach[p][..]).collect();
        let swap = |i: usize, k: u8| &self.perm[others[i]][k as usize][..];
        twins::left_out(&opponents, swap, left(c), &self.apart, |m, swapped| {
            let mut reach = reach.to_vec();
            for (&p, r) in others.iter().zip(swapped) {
                reach[p].copy_from_slice(r);
            }
            walk(&c.children[m.rep], c.cards[m.rep], &reach)
        })
    }

    /// The swaps the tree was reduced by: those that keep the starting board and every range.
    pub(super) fn swaps(&self) -> [bool; 6] {
        board_pairs(&self.cfg.board, &self.cfg.iso_swaps)
    }

    /// Whether the bunching weights `w` treat suit twins alike (`twins::weights`).
    pub(super) fn verify_weights(&self, w: &super::bunching::Weights) -> Result<(), Error> {
        let boards: Vec<u64> = w.boards.keys().copied().collect();
        twins::weights(&self.cfg.board, &self.swaps(), &boards, |board, twin, k| {
            let (a, Some(b)) = (&w.boards[&board], w.boards.get(&twin)) else { return false };
            a.rb.to_bits() == b.rb.to_bits()
                && self.perm.iter().zip(a.q.iter().zip(&b.q)).all(|(swaps, (a, b))| a.iter().zip(&swaps[k]).all(|(x, &t)| x.to_bits() == b[t as usize].to_bits()))
        })
    }
}

/// A chance node's left-out cards.
fn left(c: &ChanceNode) -> impl Iterator<Item = Mirror> + Clone + '_ {
    c.iso.iter().map(|&(card, rep, pair)| Mirror { card, rep: rep as usize, pair })
}

impl Game {
    /// How many left-out cards the measuring walks of this game (`exploitability`, `ev`, `best_response`, hand and node EVs) have
    /// valued on their own: 0 while suit twins play alike and every left-out card is read from its twin (`crate::Game::left_out_walks`).
    pub fn left_out_walks(&self) -> u64 {
        self.ctx.apart.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The suit swaps this game reads through, checked against its hands, its tree and its bunching weights: what no walk could
    /// notice (`crate::Game::verify_twins`). Run when a game is built.
    pub fn verify_twins(&self) -> Result<(), Error> {
        fn deals(n: &Node, board: &mut Vec<Card>, check: &mut impl FnMut(&[Card], &ChanceNode) -> Result<(), Error>) -> Result<(), Error> {
            match n {
                Node::Action(a) if board.len() < 5 => a.children.iter().try_for_each(|c| deals(c, board, check)),
                Node::Chance(c) => {
                    check(board, c)?;
                    // A river deal's subtrees deal no more cards.
                    if board.len() > 3 {
                        return Ok(());
                    }
                    c.children.iter().zip(c.cards.iter()).try_for_each(|(n, &card)| {
                        board.push(card);
                        let done = deals(n, board, check);
                        board.pop();
                        done
                    })
                }
                _ => Ok(()),
            }
        }
        let ctx = &self.ctx;
        let (root, sym, cc) = (&ctx.cfg.board, ctx.swaps(), combo_cards_table());
        let hands: Vec<Vec<(Card, Card)>> = ctx.hands.iter().map(|h| h.iter().map(|&c| cc[c as usize]).collect()).collect();
        // Only the swaps the tree uses: another one takes some hands to hands nobody can hold.
        let swaps: Vec<Vec<Option<Vec<u32>>>> = ctx.perm.iter().map(|p| (0..6).map(|k| sym[k].then(|| p[k].clone())).collect()).collect();
        let seats: Vec<twins::Seat> = (0..ctx.n).map(|p| twins::Seat { hands: &hands[p], weights: &ctx.init[p], swaps: &swaps[p] }).collect();
        twins::swaps(root, &sym, &seats)?;
        let held = hands.iter().flatten().fold(0u64, |m, &(a, b)| m | 1 << a | 1 << b);
        deals(&self.root, &mut root.clone(), &mut |board, c| twins::deal(board, root.len(), &c.cards, &left(c).collect::<Vec<_>>(), &sym, held))?;
        ctx.bunching.as_deref().map_or(Ok(()), |w| ctx.verify_weights(w))
    }
}
