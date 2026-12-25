//! The exact best response written into one player's strategy, in one walk (`Game::install_best_response`).
//!
//! Against a player whose every decision is locked (a player model on every villain decision,
//! `postflop_play_as_model`), the other player's best response is the answer: no iterations, nothing
//! to converge. This is `br_walk` (`avg = false`, locks respected) that also writes, at each of the
//! player's decisions, the action with the highest value for each hand as a pure row (the lowest
//! action index on a tie, as `install_exploitative`), so the player's EV afterwards equals the
//! best-response value `exploitability` reports, to f32 rounding. Hands the player's own lock fixes
//! (`strategy_lock`, by mask) keep their rows and are valued by them, as `br_walk` does.
//!
//! What is written, by storage: the strategy sums (the average strategy) and the regrets (the current
//! strategy) both get the pure row, so the answer is the same whichever a reader looks at, and further
//! iterations against the same locked player stay on it (the other actions' regrets only fall). 16-bit
//! rows (`packed`) through `PackedRows::store`; last-iterate games (no sums) the regrets alone.
//!
//! Every subtree is walked (no isomorphic skipping: the caller turns `fast_iso` off) and in parallel
//! across a decision's children and a chance node's cards, as `br_walk`.

use super::*;
use crate::tree::ActionNode;

/// The best response of `trav` against `reach_o` below `node`, written into `trav`'s decisions; `out`
/// gets its value per hand (as `br_walk(.., avg = false, ..)`).
pub(crate) fn install(g: &Tables, node: &mut Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, out: &mut [f32]) {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => br_walk(g, node, trav, reach_o, pay, Measure { avg: false, apart: &Default::default() }, out),
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            let cards = ch.cards.clone();
            // Every built child is walked (no shared rivers: the caller unshared them).
            cfv.par_chunks_mut(n).zip(ch.children_mut().par_iter_mut().zip(cards.par_iter())).for_each(|(row, (child, &c))| {
                let mut ro = Buf::copy_of(reach_o);
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                install(g, child, trav, &ro, pay.deal(c), row);
                for &h in &g.card_hands[trav][c as usize] {
                    row[h as usize] = 0.0;
                }
            });
            let sum = chance_sum(g, trav, &cfv, n, None, &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let a = &mut **a;
            let p = a.player;
            let n = g.hands[p].len();
            let nt = out.len();
            let k = a.children.len();
            let mut cfv = Buf::new(k * nt);
            if p == trav {
                cfv.par_chunks_mut(nt).zip(a.children.par_iter_mut()).for_each(|(row, child)| install(g, child, trav, reach_o, pay, row));
                write_best(a, n, &cfv, out);
            } else {
                let mut reach = Buf::new(a.actions.len() * n);
                average_of(a, n, &mut reach);
                // The locked rows themselves (16-bit and 8-bit rows hold no copy of a lock).
                if let Some(l) = a.strategy_lock() {
                    for h in (0..n).filter(|&h| l.mask[h]) {
                        for i in 0..a.actions.len() {
                            reach[i * n + h] = l.strategy[i * n + h];
                        }
                    }
                }
                for row in reach.chunks_exact_mut(n) {
                    for (r, &b) in row.iter_mut().zip(reach_o) {
                        *r *= b;
                    }
                }
                cfv.par_chunks_mut(nt).zip(a.children.par_iter_mut().zip(reach.par_chunks(n))).for_each(|(row, (child, r))| install(g, child, trav, r, pay, row));
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
            }
        }
    }
}

/// At a decision of the player: per hand the action of highest value (`cfv`, rows of `n`), written as a
/// pure row where no lock holds the hand; `out` its value (a locked hand: its locked mix, as `br_walk`).
fn write_best(a: &mut ActionNode, n: usize, cfv: &[f32], out: &mut [f32]) {
    let k = a.children.len();
    let mut choice = vec![0usize; n];
    for h in 0..n {
        let mut best = cfv[h];
        for i in 1..k {
            // Strictly greater: a tie keeps the lowest action index.
            if cfv[i * n + h] > best {
                best = cfv[i * n + h];
                choice[h] = i;
            }
        }
        out[h] = best;
    }
    let lock = a.strategy_lock().cloned();
    let held = |h: usize| lock.as_ref().is_some_and(|l| l.mask[h]);
    if let Some(l) = &lock {
        for h in (0..n).filter(|&h| l.mask[h]) {
            out[h] = (0..k).map(|i| cfv[i * n + h] * l.strategy[i * n + h]).sum();
        }
    }
    // The chosen action's entry: 1 in the sums; in the regrets the row's largest magnitude (at least 1), so a
    // 16-bit or 8-bit row (scaled to its largest entry) cannot round it to 0 beside a held hand's large regrets.
    let put = |row: &mut [f32]| {
        let top = row.iter().fold(1.0f32, |m, x| m.max(x.abs()));
        for h in (0..n).filter(|&h| !held(h)) {
            for i in 0..k {
                row[i * n + h] = if i == choice[h] { top } else { 0.0 };
            }
        }
    };
    let put_sums = |row: &mut [f32]| {
        for h in (0..n).filter(|&h| !held(h)) {
            for i in 0..k {
                row[i * n + h] = if i == choice[h] { 1.0 } else { 0.0 };
            }
        }
    };
    match a.packed.as_deref_mut() {
        Some(pk) => {
            let (mut r, mut s) = (vec![0f32; k * n], vec![0f32; k * n]);
            pk.load_regrets(&mut r);
            put(&mut r);
            pk.store_regrets(&r, n);
            // Sums where the body holds them (`store_strat` stores nothing otherwise; the regrets then stand for them).
            pk.load_strat(&mut s);
            put_sums(&mut s);
            pk.store_strat(&s);
        }
        None => {
            if a.regrets.len() == k * n {
                put(&mut a.regrets);
            }
            if a.strat_sum.len() == k * n {
                put_sums(&mut a.strat_sum);
            }
        }
    }
}
