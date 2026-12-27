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
use super::{add_incentives, average_into, average_of, chance_sum, fold_terminal, no_reach, opponent_swap, regret_match_into, showdown_terminal, Buf, Discount, Measure, Own, Pay, Tables};
use crate::tree::{ChanceNode, Node};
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

/// `reach_o` (one or two blocks of the opponent's hands) with the hands holding `c` removed.
fn deal_opp(g: &Tables, trav: usize, c: u8, reach_o: &[f32]) -> Buf {
    let n_o = g.hands[1 - trav].len();
    let mut ro = Buf::copy_of(reach_o);
    for block in ro.chunks_exact_mut(n_o) {
        for &h in &g.card_hands[1 - trav][c as usize] {
            block[h as usize] = 0.0;
        }
    }
    ro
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
fn current(a: &crate::tree::ActionNode, n: usize, with_lock: bool) -> Buf {
    let mut strat = Buf::new(a.actions.len() * n);
    regret_match_into(&a.regrets, n, &mut strat);
    if with_lock {
        if let Some(l) = a.strategy_lock() {
            for (srow, lrow) in strat.chunks_exact_mut(n).zip(l.strategy.chunks_exact(n)) {
                for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(&l.mask) {
                    if m {
                        *s = x;
                    }
                }
            }
        }
    }
    strat
}

/// The hero's DCFR pass (`walk` with `trav = hero`) against the two villain types: `reach_o`
/// holds the read's reach, then the free villain's.
#[allow(clippy::too_many_arguments)]
pub(in crate::solver) fn hero_walk(g: &Tables, node: &mut Node, alt: &Alt, hero: usize, reach_t: &[f32], reach_o: &[f32], d: Discount, pay: Pay<'_>, out: &mut [f32]) {
    // Worth 0 without opponent reach, but walked on while we reach it ourselves: our decisions below still learn
    // (`fast::zero_opponent`, results/b200_stall_2026-12-23).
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
                let mut rt = Buf::copy_of(reach_t);
                for &h in &g.card_hands[hero][c as usize] {
                    rt[h as usize] = 0.0;
                }
                let ro = deal_opp(g, hero, c, reach_o);
                child.with(|child| hero_walk(g, child, ak, hero, &rt, &ro, d, pay.deal(c), row));
                for &h in &g.card_hands[hero][c as usize] {
                    row[h as usize] = 0.0;
                }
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
                let strat = current(a, n, true);
                let mut reach = Buf::copy_of(&strat);
                for row in reach.chunks_exact_mut(n) {
                    for (r, &b) in row.iter_mut().zip(reach_t) {
                        *r *= b;
                    }
                }
                let run = |(row, ((child, r), ak)): (&mut [f32], ((&mut Node, &[f32]), &Alt))| hero_walk(g, child, ak, hero, r, reach_o, d, pay, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter_mut().zip(reach.par_chunks(n)).zip(alt_kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter_mut().zip(reach.chunks(n)).zip(alt_kids.iter())).for_each(run);
                }
                if a.incentives().is_some() {
                    add_incentives(g, a, hero, &summed(reach_o, g.hands[1 - hero].len()), pay.board, &mut cfv);
                }
                out.copy_from_slice(&cfv[..n]);
                for (o, s) in out.iter_mut().zip(&strat[..n]) {
                    *o *= *s;
                }
                for (crow, srow) in cfv[n..].chunks_exact(n).zip(strat[n..].chunks_exact(n)) {
                    for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                        *o += c * s;
                    }
                }
                if !a.locked {
                    // (Pio's held hands too: until 2026-12-26 the hero's learned.)
                    learn(&mut a.regrets, &mut a.strat_sum, crate::tree::learn_mask(&a.extra), &cfv, out, &reach, n, d);
                }
            } else {
                // The villain: the read plays the game's strategy (locks included), the free
                // villain his own; each block of reach follows its type.
                let s_read = current(a, n, true);
                let mut s_free = Buf::new(n_act * n);
                regret_match_into(alt_regrets, n, &mut s_free);
                let mut reach = Buf::new(n_act * 2 * n);
                for k in 0..n_act {
                    let row = &mut reach[k * 2 * n..(k + 1) * 2 * n];
                    for h in 0..n {
                        row[h] = s_read[k * n + h] * reach_o[h];
                        row[n + h] = s_free[k * n + h] * reach_o[n + h];
                    }
                }
                let run = |(row, ((child, r), ak)): (&mut [f32], ((&mut Node, &[f32]), &Alt))| hero_walk(g, child, ak, hero, reach_t, r, d, pay, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter_mut().zip(reach.par_chunks(2 * n)).zip(alt_kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter_mut().zip(reach.chunks(2 * n)).zip(alt_kids.iter())).for_each(run);
                }
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
            }
        }
        _ => unreachable!(),
    }
}

/// The DCFR update of one decision (`walk`'s, f32 storage): regrets of the hands outside `mask`
/// learn from `cfv - out`, their strategy sums add `reach`.
#[allow(clippy::too_many_arguments)]
fn learn(regrets: &mut [f32], strat_sum: &mut [f32], mask: Option<&[bool]>, cfv: &[f32], out: &[f32], reach: &[f32], n: usize, d: Discount) {
    let (pos, neg) = (d.pos, d.neg);
    for (rrow, crow) in regrets.chunks_exact_mut(n).zip(cfv.chunks_exact(n)) {
        for (h, ((r, &c), &v)) in rrow.iter_mut().zip(crow).zip(out.iter()).enumerate() {
            if mask.is_some_and(|m| m[h]) {
                continue;
            }
            let coef = if *r > 0.0 { pos } else { neg };
            *r = *r * coef + (c - v);
        }
    }
    let gamma = d.strat;
    for (k, (s, &r)) in strat_sum.iter_mut().zip(reach.iter()).enumerate() {
        if mask.is_some_and(|m| m[k % n]) {
            continue;
        }
        *s = *s * gamma + r;
    }
}

/// The free villain's DCFR pass: `walk` with `trav = villain` on the `Alt` arenas, no locks at
/// his decisions; the hero plays the game's current strategy.
#[allow(clippy::too_many_arguments)]
pub(in crate::solver) fn free_walk(g: &Tables, node: &Node, alt: &mut Alt, villain: usize, reach_t: &[f32], reach_o: &[f32], d: Discount, pay: Pay<'_>, out: &mut [f32]) {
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
                let mut rt = Buf::copy_of(reach_t);
                for &h in &g.card_hands[villain][c as usize] {
                    rt[h as usize] = 0.0;
                }
                let ro = deal_opp(g, villain, c, reach_o);
                child.with(|child| free_walk(g, child, ak, villain, &rt, &ro, d, pay.deal(c), row));
                for &h in &g.card_hands[villain][c as usize] {
                    row[h as usize] = 0.0;
                }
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
                current(a, n, true)
            };
            let base = if p == villain { reach_t } else { reach_o };
            let mut reach = Buf::copy_of(&strat);
            for row in reach.chunks_exact_mut(n) {
                for (r, &b) in row.iter_mut().zip(base) {
                    *r *= b;
                }
            }
            let run = |(row, ((child, r), ak)): (&mut [f32], ((&Node, &[f32]), &mut Alt))| {
                if p == villain {
                    free_walk(g, child, ak, villain, r, reach_o, d, pay, row)
                } else {
                    free_walk(g, child, ak, villain, reach_t, r, d, pay, row)
                }
            };
            if par {
                cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(reach.par_chunks(n)).zip(kids.par_iter_mut())).for_each(run);
            } else {
                cfv.chunks_mut(nt).zip(a.children.iter().zip(reach.chunks(n)).zip(kids.iter_mut())).for_each(run);
            }
            if p == villain {
                add_incentives(g, a, villain, reach_o, pay.board, &mut cfv);
                out.copy_from_slice(&cfv[..n]);
                for (o, s) in out.iter_mut().zip(&strat[..n]) {
                    *o *= *s;
                }
                for (crow, srow) in cfv[n..].chunks_exact(n).zip(strat[n..].chunks_exact(n)) {
                    for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                        *o += c * s;
                    }
                }
                learn(regrets, strat_sum, None, &cfv, out, &reach, n, d);
            } else {
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
            }
        }
        _ => panic!("RNR: the free villain's tree does not match the game's"),
    }
}

/// The hero's values against the two villain types at their AVERAGE strategies (`reach_o` in
/// two blocks): his own average strategy (`how.avg`) or his best response
/// (locked hero hands keep their lock), as `br_walk`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in crate::solver) fn hero_values(g: &Tables, node: &Node, alt: &Alt, hero: usize, reach_o: &[f32], pay: Pay<'_>, how: Measure<'_>, out: &mut [f32]) {
    let pruned = !matches!(node, Node::Action(a) if a.player == hero);
    if pruned && reach_o.iter().fold(0.0f32, |m, &r| m.max(r)) == 0.0 {
        out.fill(0.0);
        return;
    }
    if terminal(g, node, hero, reach_o, pay, out) {
        return;
    }
    match (node, alt) {
        (Node::Chance(ch), Alt::Chance(kids)) => {
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            let one = |c: u8, child: crate::rivers::Child<'_>, ak: &Alt, reach_o: &[f32], row: &mut [f32]| {
                let ro = deal_opp(g, hero, c, reach_o);
                child.with(|child| hero_values(g, child, ak, hero, &ro, pay.deal(c), how, row));
                for &h in &g.card_hands[hero][c as usize] {
                    row[h as usize] = 0.0;
                }
            };
            ch.par_children(cfv.chunks_mut(n).zip(kids.iter()).collect(), |_, c, child, (row, ak)| one(c, child, ak, reach_o, row));
            let own = left_out_cards(g, hero, ch, reach_o, how.apart, |rep, ro| {
                let mut row = Buf::new(n);
                one(ch.cards[rep], ch.child(rep), &kids[rep], ro, &mut row);
                row
            });
            let sum = chance_sum(g, hero, &cfv, n, None, &ch.mirrors, &own);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        (Node::Action(a), Alt::Action { strat_sum, children: kids, .. }) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below() && n_act > 1;
            let mut cfv = Buf::new(n_act * nt);
            if p == hero {
                let run = |(row, (child, ak)): (&mut [f32], (&Node, &Alt))| hero_values(g, child, ak, hero, reach_o, pay, how, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter().zip(kids.iter())).for_each(run);
                }
                combine_own(a, &cfv, n, nt, !how.avg, out);
            } else {
                let mut s_read = Buf::new(n_act * n);
                average_of(a, n, &mut s_read);
                let mut s_free = Buf::new(n_act * n);
                average_into(strat_sum, n, &mut s_free);
                let mut reach = Buf::new(n_act * 2 * n);
                for k in 0..n_act {
                    let row = &mut reach[k * 2 * n..(k + 1) * 2 * n];
                    for h in 0..n {
                        row[h] = s_read[k * n + h] * reach_o[h];
                        row[n + h] = s_free[k * n + h] * reach_o[n + h];
                    }
                }
                let run = |(row, ((child, r), ak)): (&mut [f32], ((&Node, &[f32]), &Alt))| hero_values(g, child, ak, hero, r, pay, how, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(reach.par_chunks(2 * n)).zip(kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter().zip(reach.chunks(2 * n)).zip(kids.iter())).for_each(run);
                }
                sum_rows(&cfv, nt, out);
            }
        }
        _ => panic!("RNR: the free villain's tree does not match the game's"),
    }
}

/// The free villain's values against the hero's average strategy: his own average
/// (`how.avg`) or a best response with no lock anywhere of his.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in crate::solver) fn villain_values(g: &Tables, node: &Node, alt: &Alt, villain: usize, reach_o: &[f32], pay: Pay<'_>, how: Measure<'_>, out: &mut [f32]) {
    let pruned = !matches!(node, Node::Action(a) if a.player == villain);
    if pruned && reach_o.iter().fold(0.0f32, |m, &r| m.max(r)) == 0.0 {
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
            let one = |c: u8, child: crate::rivers::Child<'_>, ak: &Alt, reach_o: &[f32], row: &mut [f32]| {
                let ro = deal_opp(g, villain, c, reach_o);
                child.with(|child| villain_values(g, child, ak, villain, &ro, pay.deal(c), how, row));
                for &h in &g.card_hands[villain][c as usize] {
                    row[h as usize] = 0.0;
                }
            };
            ch.par_children(cfv.chunks_mut(n).zip(kids.iter()).collect(), |_, c, child, (row, ak)| one(c, child, ak, reach_o, row));
            let own = left_out_cards(g, villain, ch, reach_o, how.apart, |rep, ro| {
                let mut row = Buf::new(n);
                one(ch.cards[rep], ch.child(rep), &kids[rep], ro, &mut row);
                row
            });
            let sum = chance_sum(g, villain, &cfv, n, None, &ch.mirrors, &own);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        (Node::Action(a), Alt::Action { strat_sum, children: kids, .. }) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below() && n_act > 1;
            let mut cfv = Buf::new(n_act * nt);
            if p == villain {
                let run = |(row, (child, ak)): (&mut [f32], (&Node, &Alt))| villain_values(g, child, ak, villain, reach_o, pay, how, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter().zip(kids.iter())).for_each(run);
                }
                if !how.avg {
                    out.copy_from_slice(&cfv[..nt]);
                    for row in cfv[nt..].chunks_exact(nt) {
                        for (o, &c) in out.iter_mut().zip(row) {
                            *o = theta_runtime::gains::max32(*o, c);
                        }
                    }
                } else {
                    let mut st = Buf::new(n_act * n);
                    average_into(strat_sum, n, &mut st);
                    weighted(&cfv, &st, nt, n, out);
                }
            } else {
                let mut reach = Buf::new(n_act * n);
                average_of(a, n, &mut reach);
                for row in reach.chunks_exact_mut(n) {
                    for (r, &b) in row.iter_mut().zip(reach_o) {
                        *r *= b;
                    }
                }
                let run = |(row, ((child, r), ak)): (&mut [f32], ((&Node, &[f32]), &Alt))| villain_values(g, child, ak, villain, r, pay, how, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(reach.par_chunks(n)).zip(kids.par_iter())).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter().zip(reach.chunks(n)).zip(kids.iter())).for_each(run);
                }
                sum_rows(&cfv, nt, out);
            }
        }
        _ => panic!("RNR: the free villain's tree does not match the game's"),
    }
}

fn sum_rows(cfv: &[f32], nt: usize, out: &mut [f32]) {
    out.copy_from_slice(&cfv[..nt]);
    for row in cfv[nt..].chunks_exact(nt) {
        for (o, &c) in out.iter_mut().zip(row) {
            *o += c;
        }
    }
}

fn weighted(cfv: &[f32], st: &[f32], nt: usize, n: usize, out: &mut [f32]) {
    out.fill(0.0);
    for (crow, srow) in cfv.chunks_exact(nt).zip(st.chunks_exact(n)) {
        for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
            *o += c * s;
        }
    }
}

/// The value of our own decision from its children's: average strategy or best response (a
/// locked hand keeps its lock), as `br_walk`.
fn combine_own(a: &crate::tree::ActionNode, cfv: &[f32], n: usize, nt: usize, br: bool, out: &mut [f32]) {
    if !br {
        let mut st = Buf::new(a.actions.len() * n);
        average_of(a, n, &mut st);
        weighted(cfv, &st, nt, n, out);
        return;
    }
    out.copy_from_slice(&cfv[..nt]);
    for row in cfv[nt..].chunks_exact(nt) {
        for (o, &c) in out.iter_mut().zip(row) {
            *o = theta_runtime::gains::max32(*o, c);
        }
    }
    if let Some(held) = a.plays_its_rows() {
        let mut st = Buf::new(a.actions.len() * n);
        average_of(a, n, &mut st);
        for h in (0..n).filter(|&h| held(h)) {
            out[h] = (0..a.children.len()).map(|i| cfv[i * nt + h] * st[i * n + h]).sum();
        }
    }
    if let Some(l) = a.strategy_lock() {
        for h in 0..n {
            if l.mask[h] {
                out[h] = (0..a.children.len()).map(|i| cfv[i * nt + h] * l.strategy[i * n + h]).sum();
            }
        }
    }
}
