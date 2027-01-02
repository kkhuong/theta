//! The walks of Restricted Nash Response (`solver/rnr.rs`; Johanson, Zinkevich & Bowling,
//! "Computing Robust Counter-Strategies", NIPS 2007).
//!
//! The villain is one of two types, drawn once before the hand and known only to him: the
//! *read* (the game's own arenas; his locked hands play their locks) with probability `p`, and
//! the *free* villain (his own arenas in an `Alt` tree beside the game's, no locks) otherwise.
//! The hero does not know which one he faces. Since terminal values are linear in the
//! opponent's reach, the hero's pass carries the villain's reach as two blocks (read, free,
//! each already weighted by its type's chance) and every terminal is valued against their sum,
//! which is exact. The read villain's pass is the ordinary `walk`; the free villain's pass is
//! `free_walk` on the `Alt` arenas.
//!
//! The arithmetic of a hero decision is `walk`'s, step for step, so that `p = 0` is the
//! unlocked solve and `p = 1` the locked solve (tests in `solver/rnr.rs`). 16-bit storage and
//! the fast isomorphism are not supported here (`Game::set_trust` refuses or turns them off);
//! a reduced (isomorphic) tree is fine: its mirrors are summed by `chance_sum` as in `walk`, and the two walks that measure
//! ask first whether suit twins come to the deal alike, in each block (`left_out_cards`), as `br_walk` does.

use rayon::prelude::*;

use super::super::rnr::Alt;
use super::{add_incentives, average_into, average_of, chance_sum, dealt, fold_terminal, no_reach, opponent_swap, regret_match_into, showdown_terminal, take_out, Buf, Measure, Own, Pay, Tables};
use crate::street::measure::{come_on_average, each_row, worth};
use crate::kernel::Step;
use crate::street::learn::update;
use crate::street::{come_after, learn_regrets, learn_sums, played_value, sum_rows};
use crate::tree::{ActionNode, ChanceNode, Node};
use crate::twins::left_out;

/// The opponent reach of `trav` at a terminal: the two blocks summed (`k = 2`) or the one.
fn summed(reach_o: &[f32], n_o: usize) -> Buf {
    if reach_o.len() == n_o {
        return Buf::copy_of(reach_o);
    }
    let mut r = Buf::copy_of(&reach_o[..n_o]);
    for (x, &y) in r.iter_mut().zip(&reach_o[n_o..]) {
        *x += y;
    }
    r
}

fn terminal(g: &Tables, node: &Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, out: &mut [f32]) -> bool {
    match node {
        Node::Fold { folder, pot, invested, .. } => {
            let r = summed(reach_o, g.hands[1 - trav].len());
            fold_terminal(g, trav, &r, pay.fold(trav, *folder, *pot, *invested), pay.board, out);
            true
        }
        Node::Showdown { pot, invested, table, .. } => {
            let r = summed(reach_o, g.hands[1 - trav].len());
            let c = pay.showdown(trav, *pot, *invested);
            showdown_terminal(g, table, trav, &r, c, pay.board, out);
            true
        }
        _ => false,
    }
}

/// At a deal of a measuring walk for `trav`: the left-out cards whose twin does not stand for them, each valued by
/// `walk(the twin's place, the reach)` (`twins::left_out`). Every block of `reach_o` is an opponent of its own: the two types of
/// villain play apart from here on, so two that part twins the opposite way are not alike, whatever their sum.
fn left_out_cards(g: &Tables, trav: usize, ch: &ChanceNode, reach_o: &[f32], apart: &std::sync::atomic::AtomicU64, walk: impl Fn(usize, &[f32]) -> Buf + Sync) -> Own<Buf> {
    if ch.mirrors.is_empty() {
        return Own::NONE;
    }
    let blocks: Vec<&[f32]> = reach_o.chunks_exact(g.hands[1 - trav].len()).collect();
    left_out(&blocks, |_, k| opponent_swap(g, trav, k), ch.mirrors.iter().copied(), apart, |m, swapped| walk(m.rep, &swapped.concat()))
}

fn chance_children(alt: &Alt) -> &[Alt] {
    match alt {
        Alt::Chance(c) => c,
        _ => panic!("RNR: the free villain's tree does not match the game's"),
    }
}

/// The current (regret-matched) strategy of a decision of the game, locked hands at their lock.
fn current(a: &ActionNode, n: usize) -> Buf {
    let mut strat = Buf::new(a.actions.len() * n);
    regret_match_into(&a.regrets, n, &mut strat);
    a.play_locked(&mut strat);
    strat
}

/// The hero's DCFR pass (`walk` with `trav = hero`) against the two villain types: `reach_o`
/// holds the read's reach, then the free villain's.
#[allow(clippy::too_many_arguments)]
pub(in crate::solver) fn hero_walk(g: &Tables, node: &mut Node, alt: &Alt, hero: usize, reach_t: &[f32], reach_o: &[f32], step: &Step, pay: Pay<'_>, out: &mut [f32]) {
    // Worth 0 without opponent reach, but walked on while we reach it ourselves: our decisions below still learn
    // (`street::nodes`, results/b200_stall_2026-12-23).
    let pruned = !matches!(node, Node::Action(a) if a.player == hero);
    if pruned && no_reach(reach_o) && no_reach(reach_t) {
        out.fill(0.0);
        return;
    }
    if terminal(g, node, hero, reach_o, pay, out) {
        return;
    }
    match node {
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            let kids = chance_children(alt);
            // Shared river subtrees (compact storage) as instances (`crate::rivers`).
            ch.par_children_mut(cfv.chunks_mut(n).zip(kids.iter()).collect(), |_, c, child, (row, ak)| {
                let rt = dealt(g, hero, c, reach_t);
                let ro = dealt(g, 1 - hero, c, reach_o);
                child.with(|child| hero_walk(g, child, ak, hero, &rt, &ro, step, pay.deal(c), row));
                take_out(g, hero, c, row);
            });
            let sum = chance_sum(g, hero, &cfv, n, None, &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let a = &mut **a;
            let Alt::Action { regrets: alt_regrets, children: alt_kids, .. } = alt else {
                panic!("RNR: the free villain's tree does not match the game's");
            };
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below() && n_act > 1;
            let mut cfv = Buf::new(n_act * nt);
            if p == hero {
                let strat = current(a, n);
                let mut reach = Buf::new(n_act * n);
                come_after(reach_t, &strat, &mut reach);
                let run = |(row, ((child, r), ak)): (&mut [f32], ((&mut Node, &[f32]), &Alt))| hero_walk(g, child, ak, hero, r, reach_o, step, pay, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter_mut().zip(reach.par_chunks(n)).zip(alt_kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter_mut().zip(reach.chunks(n)).zip(alt_kids.iter())).for_each(run);
                }
                if a.incentives().is_some() {
                    add_incentives(g, a, hero, &summed(reach_o, g.hands[1 - hero].len()), pay.board, &mut cfv);
                }
                // (Held hands do not learn, and a locked decision does not at all.)
                played_value(&cfv, &strat, out);
                update(a, (step, true), (None, &reach), &cfv, out, None, None);
            } else {
                // The villain: the read plays the game's strategy (locks included), the free
                // villain his own; each block of reach follows its type.
                let s_read = current(a, n);
                let mut s_free = Buf::new(n_act * n);
                regret_match_into(alt_regrets, n, &mut s_free);
                let mut reach = Buf::new(n_act * 2 * n);
                both_come(reach_o, &s_read, &s_free, &mut reach);
                let run = |(row, ((child, r), ak)): (&mut [f32], ((&mut Node, &[f32]), &Alt))| hero_walk(g, child, ak, hero, reach_t, r, step, pay, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter_mut().zip(reach.par_chunks(2 * n)).zip(alt_kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter_mut().zip(reach.chunks(2 * n)).zip(alt_kids.iter())).for_each(run);
                }
                sum_rows(&cfv, out);
            }
        }
        _ => unreachable!(),
    }
}

/// The free villain's DCFR pass: `walk` with `trav = villain` on the `Alt` arenas, no locks at
/// his decisions; the hero plays the game's current strategy.
#[allow(clippy::too_many_arguments)]
pub(in crate::solver) fn free_walk(g: &Tables, node: &Node, alt: &mut Alt, villain: usize, reach_t: &[f32], reach_o: &[f32], step: &Step, pay: Pay<'_>, out: &mut [f32]) {
    // As `hero_walk`: walked on while we reach it ourselves (results/b200_stall_2026-12-23).
    let pruned = !matches!(node, Node::Action(a) if a.player == villain);
    if pruned && no_reach(reach_o) && no_reach(reach_t) {
        out.fill(0.0);
        return;
    }
    if terminal(g, node, villain, reach_o, pay, out) {
        return;
    }
    match (node, alt) {
        (Node::Chance(ch), Alt::Chance(kids)) => {
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            ch.par_children(cfv.chunks_mut(n).zip(kids.iter_mut()).collect(), |_, c, child, (row, ak)| {
                let rt = dealt(g, villain, c, reach_t);
                let ro = dealt(g, 1 - villain, c, reach_o);
                child.with(|child| free_walk(g, child, ak, villain, &rt, &ro, step, pay.deal(c), row));
                take_out(g, villain, c, row);
            });
            let sum = chance_sum(g, villain, &cfv, n, None, &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        (Node::Action(a), Alt::Action { regrets, strat_sum, children: kids }) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below() && n_act > 1;
            let mut cfv = Buf::new(n_act * nt);
            let strat = if p == villain {
                let mut s = Buf::new(n_act * n);
                regret_match_into(regrets, n, &mut s);
                s
            } else {
                current(a, n)
            };
            let base = if p == villain { reach_t } else { reach_o };
            let mut reach = Buf::new(n_act * n);
                come_after(base, &strat, &mut reach);
            let run = |(row, ((child, r), ak)): (&mut [f32], ((&Node, &[f32]), &mut Alt))| {
                if p == villain {
                    free_walk(g, child, ak, villain, r, reach_o, step, pay, row)
                } else {
                    free_walk(g, child, ak, villain, reach_t, r, step, pay, row)
                }
            };
            if par {
                cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(reach.par_chunks(n)).zip(kids.par_iter_mut())).for_each(run);
            } else {
                cfv.chunks_mut(nt).zip(a.children.iter().zip(reach.chunks(n)).zip(kids.iter_mut())).for_each(run);
            }
            if p == villain {
                add_incentives(g, a, villain, reach_o, pay.board, &mut cfv);
                played_value(&cfv, &strat, out);
                learn_regrets(regrets, step, &cfv, out);
                learn_sums(strat_sum, None, step.strat, &reach);
            } else {
                sum_rows(&cfv, out);
            }
        }
        _ => panic!("RNR: the free villain's tree does not match the game's"),
    }
}

/// Whose values a measuring walk here gives.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::solver) enum Who {
    /// The hero's, against the two villain types at their average strategies: the reach has a block for each.
    Hero,
    /// The free villain's, against the hero's average strategy.
    FreeVillain,
}

/// What `who` (player `trav`) gets by hand: with his own average strategy (`how.avg`) or his best response. The hero's locked hands keep their lock, as in
/// `br_walk`; the free villain has no lock anywhere.
#[allow(clippy::too_many_arguments)]
pub(in crate::solver) fn values(g: &Tables, node: &Node, alt: &Alt, who: Who, trav: usize, reach_o: &[f32], pay: Pay<'_>, how: Measure<'_>, out: &mut [f32]) {
    if !matches!(node, Node::Action(a) if a.player == trav) && no_reach(reach_o) {
        return out.fill(0.0);
    }
    if terminal(g, node, trav, reach_o, pay, out) {
        return;
    }
    match (node, alt) {
        (Node::Chance(ch), Alt::Chance(kids)) => {
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            let one = |c: u8, child: crate::rivers::Child<'_>, ak: &Alt, reach_o: &[f32], row: &mut [f32]| {
                let ro = dealt(g, 1 - trav, c, reach_o);
                child.with(|child| values(g, child, ak, who, trav, &ro, pay.deal(c), how, row));
                take_out(g, trav, c, row);
            };
            ch.par_children(cfv.chunks_mut(n).zip(kids.iter()).collect(), |_, c, child, (row, ak)| one(c, child, ak, reach_o, row));
            let own = left_out_cards(g, trav, ch, reach_o, how.apart, |rep, ro| {
                let mut row = Buf::new(n);
                one(ch.cards[rep], ch.child(rep), &kids[rep], ro, &mut row);
                row
            });
            let sum = chance_sum(g, trav, &cfv, n, None, &ch.mirrors, &own);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        (Node::Action(a), Alt::Action { strat_sum, children: kids, .. }) => {
            let n = g.hands[a.player].len();
            let n_act = a.actions.len();
            let nt = out.len();
            let own = a.player == trav;
            // What comes below each action: our own reach is not asked, the opponent's has his blocks.
            let wide = if own { 0 } else { reach_o.len() };
            let mut below = Buf::new(n_act * wide);
            match who {
                _ if own => {}
                Who::Hero => {
                    let (mut read, mut free) = (Buf::new(n_act * n), Buf::new(n_act * n));
                    average_of(a, n, &mut read);
                    average_into(strat_sum, n, &mut free);
                    both_come(reach_o, &read, &free, &mut below);
                }
                Who::FreeVillain => come_on_average(&**a, n, reach_o, &mut below),
            }
            let mut cfv = Buf::new(n_act * nt);
            let par = a.board.len() < crate::kernel::split_below() && n_act > 1;
            each_row(&mut cfv, nt, &a.children, par, |i, child, row| {
                let reach_o = if own { reach_o } else { &below[i * wide..(i + 1) * wide] };
                values(g, child, &kids[i], who, trav, reach_o, pay, how, row)
            });
            match who {
                _ if !own => sum_rows(&cfv, out),
                Who::Hero => worth(&**a, n_act, [how.worth()], &cfv, out),
                Who::FreeVillain if how.avg => {
                    let mut st = Buf::new(n_act * n);
                    average_into(strat_sum, n, &mut st);
                    played_value(&cfv, &st, out);
                }
                Who::FreeVillain => {
                    out.copy_from_slice(&cfv[..nt]);
                    for row in cfv[nt..].chunks_exact(nt) {
                        for (o, &c) in out.iter_mut().zip(row) {
                            *o = theta_runtime::gains::max32(*o, c);
                        }
                    }
                }
            }
        }
        _ => panic!("RNR: the free villain's tree does not match the game's"),
    }
}

/// The two villain types after each action: the read's block of `reach_o` by his strategy `read`, the free villain's by his own, `free`.
fn both_come(reach_o: &[f32], read: &[f32], free: &[f32], below: &mut [f32]) {
    let n = reach_o.len() / 2;
    for ((row, read), free) in below.chunks_exact_mut(2 * n).zip(read.chunks_exact(n)).zip(free.chunks_exact(n)) {
        for h in 0..n {
            row[h] = read[h] * reach_o[h];
            row[n + h] = free[h] * reach_o[n + h];
        }
    }
}
