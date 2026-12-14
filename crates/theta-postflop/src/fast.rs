//! Fast DCFR kernel behind `Game::iterate` (the generic DCFR, not a Pio walk).
//!
//! Same algorithm as `cfr` in solver.rs (alpha 1.5, negative regrets x0.5, gamma 2, strategy sum
//! weighted by own reach, alternating updates), restructured after postflop-solver by Wataru
//! Inariba (https://github.com/b-inary/postflop-solver, AGPL-3.0-or-later; `solve_recursive` in
//! solver.rs, `evaluate_internal` in game/evaluation.rs, sliceop.rs):
//! - counterfactual values are f32 and written into the caller's buffer; every node uses one
//!   `actions x hands` buffer for its children instead of a vector per child;
//! - regret matching and the regret / strategy-sum update are straight slice loops that
//!   auto-vectorise (NEON on arm64, SSE/AVX on x86_64);
//! - showdown: two sweeps over sentinel-terminated strength lists (`Showdown::items`), zero
//!   opponent reach skipped; fold: zero reach skipped; f64 accumulators in both;
//! - every node before the river splits its children across rayon threads into disjoint rows
//!   and sums them in order, so a result does not depend on the thread count.
//!
//! The Pio walks (`v4_walk`, `v4l_walk`, `pio_cfr_walk`, `original_pio_walk`) and the EV / MES
//! readers keep the f64 helpers; nothing here changes their output.

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};

use rayon::prelude::*;

use super::{Discount, Rake, Tables};
use crate::payoff::TerminalTable;
use crate::cards::{Card, NUM_CARDS};
use crate::tree::{Node, ShowItem, Showdown};

thread_local! {
    /// Per-thread free list of scratch vectors, so the walk does not call the allocator per node.
    static POOL: RefCell<Vec<Vec<f32>>> = const { RefCell::new(Vec::new()) };
}

/// Scratch `[f32]` from `POOL`. Its contents are stale: every user overwrites all of it.
struct Buf(Vec<f32>, usize);

impl Buf {
    fn new(len: usize) -> Buf {
        let mut v = POOL.with(|p| p.borrow_mut().pop()).unwrap_or_default();
        if v.len() < len {
            v.resize(len, 0.0);
        }
        Buf(v, len)
    }
    fn copy_of(src: &[f32]) -> Buf {
        let mut b = Buf::new(src.len());
        b.copy_from_slice(src);
        b
    }
}

impl Deref for Buf {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        &self.0[..self.1]
    }
}

impl DerefMut for Buf {
    fn deref_mut(&mut self) -> &mut [f32] {
        &mut self.0[..self.1]
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        let v = std::mem::take(&mut self.0);
        POOL.with(|p| p.borrow_mut().push(v));
    }
}

/// How terminals pay: chips (zero-sum, with rake) or a utility table (general-sum, e.g. ICM).
#[derive(Clone, Copy)]
pub(super) enum Pay<'a> {
    /// Rake, and whether folds are raked.
    Chips(Rake, bool),
    Table(&'a TerminalTable),
}

impl Pay<'_> {
    /// Value of `trav` when `folder` folds.
    #[inline]
    fn fold(self, trav: usize, folder: usize, pot: f64, invested: [f64; 2]) -> f64 {
        match self {
            Pay::Chips(rake, folds) => {
                if folder == trav {
                    -invested[trav]
                } else {
                    let paid = if folds { rake.taken(pot, invested) } else { 0.0 };
                    pot + invested[1 - trav] - paid
                }
            }
            Pay::Table(t) => t.fold(trav, folder, pot, invested),
        }
    }

    /// Showdown coefficients of `trav`: value = `cw * W + cl * L + cm * matched` with W / L the
    /// opponent reach we beat / lose to and `matched` all compatible opponent reach.
    #[inline]
    fn showdown(self, trav: usize, pot: f64, invested: [f64; 2]) -> (f64, f64, f64) {
        match self {
            Pay::Chips(rake, _) => {
                let pot = pot - rake.taken(pot, invested);
                let a = pot / 2.0 + invested[trav];
                (a, -a, pot / 2.0)
            }
            Pay::Table(t) => {
                let [w, l, tie] = t.showdown(trav, pot, invested);
                (w - tie, l - tie, tie)
            }
        }
    }
}

/// Values of `trav` at `node` into `out` (one entry per `trav` hand), updating `trav`'s regrets
/// and strategy sums on the way.
pub(super) fn walk(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    d: Discount,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    // Anything but our own decision is worth 0 without opponent reach (our decisions still
    // discount their regrets). Reach is never negative, so the max is a branch-free test.
    let pruned = !matches!(node, Node::Action(a) if a.player == trav);
    if pruned && reach_o.iter().fold(0.0f32, |m, &r| m.max(r)) == 0.0 {
        out.fill(0.0);
        return;
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => fold_into(g, trav, reach_o, pay.fold(trav, *folder, *pot, *invested), out),
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let (cw, cl, cm) = pay.showdown(trav, *pot, *invested);
            showdown_into(g, table, trav, reach_o, cw, cl, cm, out)
        }
        Node::Chance(ch) => {
            let n = out.len();
            let k = ch.children.len();
            let mut cfv = Buf::new(k * n);
            let reps = iso_reps(g, &ch.board, &ch.cards);
            let one = |(i, (row, (child, &c))): (usize, (&mut [f32], (&mut Node, &Card)))| {
                if reps.as_ref().is_some_and(|r| r[i].is_some()) {
                    return;
                }
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                walk(g, child, trav, &rt, &ro, d, pay, row);
                for &h in &g.card_hands[trav][c as usize] {
                    row[h as usize] = 0.0;
                }
            };
            // Every chance node is before the river.
            cfv.par_chunks_mut(n)
                .zip(ch.children.par_iter_mut().zip(ch.cards.par_iter()))
                .enumerate()
                .for_each(one);
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref());
            let w = ch.weight;
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * w) as f32;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < 5;
            let mut strat = Buf::new(n_act * n);
            // 16-bit storage (`Game::set_compression`): decode the regrets first.
            let mut unpacked = a.packed.as_ref().map(|pk| {
                let mut b = Buf::new(n_act * n);
                pk.load_regrets(&mut b);
                b
            });
            regret_match_into(unpacked.as_deref().unwrap_or(&a.regrets[..]), n, &mut strat);
            // Locked hands play their locked rows.
            if let Some(l) = a.lock.as_deref() {
                for (srow, lrow) in strat.chunks_exact_mut(n).zip(l.strategy.chunks_exact(n)) {
                    for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(&l.mask) {
                        if m {
                            *s = x;
                        }
                    }
                }
            }
            let mut cfv = Buf::new(n_act * nt);
            // Reach of the acting player after each action.
            let base = if p == trav { reach_t } else { reach_o };
            let mut reach = Buf::copy_of(&strat);
            for row in reach.chunks_exact_mut(n) {
                for (r, &b) in row.iter_mut().zip(base) {
                    *r *= b;
                }
            }
            let run = |(row, (child, r)): (&mut [f32], (&mut Node, &[f32]))| {
                if p == trav {
                    walk(g, child, trav, r, reach_o, d, pay, row)
                } else {
                    walk(g, child, trav, reach_t, r, d, pay, row)
                }
            };
            if par && n_act > 1 {
                cfv.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut().zip(reach.par_chunks(n)))
                    .for_each(run);
            } else {
                cfv.chunks_mut(nt)
                    .zip(a.children.iter_mut().zip(reach.chunks(n)))
                    .for_each(run);
            }
            if p == trav {
                // Node value: strategy-weighted sum of the action values.
                out.copy_from_slice(&cfv[..n]);
                for (o, s) in out.iter_mut().zip(&strat[..n]) {
                    *o *= *s;
                }
                for (crow, srow) in cfv[n..].chunks_exact(n).zip(strat[n..].chunks_exact(n)) {
                    for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                        *o += c * s;
                    }
                }
                // A locked node keeps the regret-match it had. Children still see that
                // strategy, and the opponent's reach still flows through it.
                if !a.locked {
                    let (pos, neg) = (d.pos, d.neg);
                    let regrets: &mut [f32] = match unpacked.as_deref_mut() {
                        Some(b) => b,
                        None => &mut a.regrets,
                    };
                    // Hands that do not learn: a `lock_strategy` mask, else the Pio-style
                    // `combo_lock` bytes (theta-upi's `combo_lock_node`: a nonzero byte freezes
                    // the combo, which keeps playing its regret match).
                    let combo_mask = match (&a.lock, &a.combo_lock) {
                        (None, Some(cl)) => Some(combo_lock_mask(&a.board, &g.hands[p], cl)),
                        _ => None,
                    };
                    let mask = a.lock.as_deref().map(|l| &l.mask[..]).or(combo_mask.as_deref());
                    for (rrow, crow) in regrets.chunks_exact_mut(n).zip(cfv.chunks_exact(n)) {
                        match mask {
                            None => {
                                for ((r, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                                    let coef = if *r > 0.0 { pos } else { neg };
                                    *r = *r * coef + (c - v);
                                }
                            }
                            Some(mask) => {
                                for (((r, &c), &v), &m) in rrow.iter_mut().zip(crow).zip(out.iter()).zip(mask) {
                                    if !m {
                                        let coef = if *r > 0.0 { pos } else { neg };
                                        *r = *r * coef + (c - v);
                                    }
                                }
                            }
                        }
                    }
                    let gamma = d.strat;
                    // Locked hands keep their strategy sum (the locked rows, set by
                    // `Game::lock_strategy`).
                    let keep = |s: &mut [f32], old: &[f32]| {
                        if let Some(mask) = mask {
                            for (srow, orow) in s.chunks_exact_mut(n).zip(old.chunks_exact(n)) {
                                for ((x, &o), &m) in srow.iter_mut().zip(orow).zip(mask) {
                                    if m {
                                        *x = o;
                                    }
                                }
                            }
                        }
                    };
                    if let Some(pk) = a.packed.as_deref_mut() {
                        pk.store_regrets(unpacked.as_deref().unwrap());
                        let mut ss = Buf::new(n_act * n);
                        pk.load_strat(&mut ss);
                        let old = mask.map(|_| Buf::copy_of(&ss));
                        for (s, &r) in ss.iter_mut().zip(reach.iter()) {
                            *s = *s * gamma + r;
                        }
                        if let Some(old) = old {
                            keep(&mut ss, &old);
                        }
                        pk.store_strat(&ss);
                    } else {
                        let old = mask.map(|_| Buf::copy_of(&a.strat_sum));
                        for (s, &r) in a.strat_sum.iter_mut().zip(reach.iter()) {
                            *s = *s * gamma + r;
                        }
                        if let Some(old) = old {
                            keep(&mut a.strat_sum, &old);
                        }
                    }
                }
            } else {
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

/// Best-response values of `trav` against the opponent's average strategy (`Mode::BestResponse`
/// of `values`, in f32 with this file's terminals and parallel split).
pub(super) fn br_walk(g: &Tables, node: &Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, avg: bool, out: &mut [f32]) {
    // Anything but our own decision is worth 0 without opponent reach (our decisions still
    // discount their regrets). Reach is never negative, so the max is a branch-free test.
    let pruned = !matches!(node, Node::Action(a) if a.player == trav);
    if pruned && reach_o.iter().fold(0.0f32, |m, &r| m.max(r)) == 0.0 {
        out.fill(0.0);
        return;
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => fold_into(g, trav, reach_o, pay.fold(trav, *folder, *pot, *invested), out),
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let (cw, cl, cm) = pay.showdown(trav, *pot, *invested);
            showdown_into(g, table, trav, reach_o, cw, cl, cm, out)
        }
        Node::Chance(ch) => {
            let n = out.len();
            let mut cfv = Buf::new(ch.children.len() * n);
            let reps = iso_reps(g, &ch.board, &ch.cards);
            cfv.par_chunks_mut(n)
                .zip(ch.children.par_iter().zip(ch.cards.par_iter()))
                .enumerate()
                .for_each(|(i, (row, (child, &c)))| {
                    if reps.as_ref().is_some_and(|r| r[i].is_some()) {
                        return;
                    }
                    let mut ro = Buf::copy_of(reach_o);
                    for &h in &g.card_hands[1 - trav][c as usize] {
                        ro[h as usize] = 0.0;
                    }
                    br_walk(g, child, trav, &ro, pay, avg, row);
                    for &h in &g.card_hands[trav][c as usize] {
                        row[h as usize] = 0.0;
                    }
                });
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref());
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < 5 && a.children.len() > 1;
            let mut cfv = Buf::new(a.children.len() * nt);
            if p == trav {
                let run = |(row, child): (&mut [f32], &Node)| br_walk(g, child, trav, reach_o, pay, avg, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter()).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter()).for_each(run);
                }
                if avg {
                    let mut st = Buf::new(a.actions.len() * n);
                    average_of(a, n, &mut st);
                    out.fill(0.0);
                    for (crow, srow) in cfv.chunks_exact(nt).zip(st.chunks_exact(n)) {
                        for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                            *o += c * s;
                        }
                    }
                } else {
                    out.copy_from_slice(&cfv[..nt]);
                    for row in cfv[nt..].chunks_exact(nt) {
                        for (o, &c) in out.iter_mut().zip(row) {
                            *o = o.max(c);
                        }
                    }
                    // A best response cannot deviate where the strategy is locked.
                    if let Some(l) = a.lock.as_deref() {
                        for h in 0..n {
                            if l.mask[h] {
                                out[h] = (0..a.children.len()).map(|i| cfv[i * nt + h] * l.strategy[i * n + h]).sum();
                            }
                        }
                    }
                }
            } else {
                let mut reach = Buf::new(a.actions.len() * n);
                average_of(a, n, &mut reach);
                for row in reach.chunks_exact_mut(n) {
                    for (r, &b) in row.iter_mut().zip(reach_o) {
                        *r *= b;
                    }
                }
                let run = |(row, (child, r)): (&mut [f32], (&Node, &[f32]))| br_walk(g, child, trav, r, pay, avg, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(reach.par_chunks(n))).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter().zip(reach.chunks(n))).for_each(run);
                }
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

/// Hands frozen by a Pio-style `combo_lock` (1326 bytes in combo order; on the river in
/// strength order, as `eval::river_lock_scatter` stores them).
fn combo_lock_mask(board: &[Card], hands: &[(Card, Card)], bytes: &[u8]) -> Vec<bool> {
    let pos = (board.len() == 5).then(|| crate::eval::river_strength_pos(board));
    hands
        .iter()
        .map(|&(a, b)| {
            let i = crate::cards::combo_index(a, b);
            let k = match &pos {
                Some(pos) => pos[i] as usize,
                None => i,
            };
            bytes.get(k).is_some_and(|&x| x != 0)
        })
        .collect()
}

/// `average_into` of a node's strategy sums, f32 or 16-bit.
pub(super) fn average_of(a: &crate::tree::ActionNode, n: usize, out: &mut [f32]) {
    match a.packed.as_deref() {
        Some(pk) => {
            let mut ss = Buf::new(out.len());
            pk.load_strat(&mut ss);
            average_into(&ss, n, out);
        }
        None => average_into(&a.strat_sum, n, out),
    }
}

/// Normalised average strategy of action-major `strat_sum` into `out`; an all-zero hand is uniform.
pub(super) fn average_into(strat_sum: &[f32], n: usize, out: &mut [f32]) {
    let n_act = strat_sum.len() / n;
    let mut denom = Buf::copy_of(&strat_sum[..n]);
    for row in strat_sum[n..].chunks_exact(n) {
        for (d, &x) in denom.iter_mut().zip(row) {
            *d += x;
        }
    }
    let uniform = 1.0 / n_act as f32;
    for (orow, srow) in out.chunks_exact_mut(n).zip(strat_sum.chunks_exact(n)) {
        for ((o, &x), &d) in orow.iter_mut().zip(srow).zip(denom.iter()) {
            *o = if d > 0.0 { x / d } else { uniform };
        }
    }
}

/// The suit pairs `(low, high)` that `Tables::suit_perm` is indexed by.
pub(super) const SUIT_PAIRS: [(u8, u8); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

fn swap_suits(c: Card, (s1, s2): (u8, u8)) -> Card {
    let s = c & 3;
    let t = if s == s1 { s2 } else if s == s2 { s1 } else { s };
    (c & !3) | t
}

/// `Tables::suit_perm` of one player.
pub(super) fn suit_perms(hands: &[(Card, Card)], weights: &[f32]) -> Vec<Option<Vec<u32>>> {
    let mut lookup = vec![u32::MAX; crate::cards::NUM_COMBOS];
    for (i, &(a, b)) in hands.iter().enumerate() {
        lookup[crate::cards::combo_index(a, b)] = i as u32;
    }
    SUIT_PAIRS
        .iter()
        .map(|&pair| {
            let mut perm = Vec::with_capacity(hands.len());
            for (h, &(a, b)) in hands.iter().enumerate() {
                let j = lookup[crate::cards::combo_index(swap_suits(a, pair), swap_suits(b, pair))];
                if j == u32::MAX || weights[j as usize] != weights[h] {
                    return None;
                }
                perm.push(j);
            }
            Some(perm)
        })
        .collect()
}

/// For each card of a chance node: `Some((child index of its representative, suit pair))` when
/// fast isomorphism skips it, or `None` for a walked card. `None` overall when nothing is skipped.
fn iso_reps(g: &Tables, board: &[Card], cards: &[Card]) -> Option<Vec<Option<(usize, usize)>>> {
    if !g.fast_iso {
        return None;
    }
    let mut ranks = [0u16; 4];
    for &c in board {
        ranks[(c & 3) as usize] |= 1 << (c >> 2);
    }
    let mut any = false;
    let reps = cards
        .iter()
        .map(|&c| {
            let s = c & 3;
            for low in 0..s {
                let pair = SUIT_PAIRS.iter().position(|&x| x == (low, s)).unwrap();
                if ranks[low as usize] == ranks[s as usize]
                    && g.suit_perm[0][pair].is_some()
                    && g.suit_perm[1][pair].is_some()
                {
                    let twin = (c & !3) | low;
                    if let Some(j) = cards.iter().position(|&x| x == twin) {
                        any = true;
                        return Some((j, pair));
                    }
                }
            }
            None
        })
        .collect();
    any.then_some(reps)
}

/// Sum of a chance node's child rows (f64), a skipped card taking its twin's row permuted.
fn chance_sum(g: &Tables, trav: usize, cfv: &[f32], n: usize, reps: Option<&[Option<(usize, usize)>]>) -> Vec<f64> {
    let mut sum = vec![0.0f64; n];
    for (i, row) in cfv.chunks_exact(n).enumerate() {
        match reps.and_then(|r| r[i]) {
            None => {
                for (s, &v) in sum.iter_mut().zip(row) {
                    *s += v as f64;
                }
            }
            Some((j, pair)) => {
                let twin = &cfv[j * n..(j + 1) * n];
                let perm = g.suit_perm[trav][pair].as_ref().unwrap();
                for (s, &q) in sum.iter_mut().zip(perm) {
                    *s += twin[q as usize] as f64;
                }
            }
        }
    }
    sum
}

/// `Game::sync_isomorphic`.
pub(super) fn sync_isomorphic(g: &Tables, node: &mut Node) {
    match node {
        Node::Action(a) => a.children.iter_mut().for_each(|c| sync_isomorphic(g, c)),
        Node::Chance(ch) => {
            ch.children.par_iter_mut().for_each(|c| sync_isomorphic(g, c));
            if let Some(reps) = iso_reps(g, &ch.board, &ch.cards) {
                for (i, r) in reps.iter().enumerate() {
                    if let Some((j, pair)) = *r {
                        let (src, dst) = if j < i {
                            let (lo, hi) = ch.children.split_at_mut(i);
                            (&lo[j], &mut hi[0])
                        } else {
                            let (lo, hi) = ch.children.split_at_mut(j);
                            (&hi[0], &mut lo[i])
                        };
                        copy_swapped(g, src, dst, pair);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Copy `src`'s regrets and strategy sums into `dst`, the same subtree with the suits of
/// `SUIT_PAIRS[pair]` swapped.
fn copy_swapped(g: &Tables, src: &Node, dst: &mut Node, pair: usize) {
    match (src, dst) {
        (Node::Action(s), Node::Action(d)) => {
            let perm = g.suit_perm[s.player][pair].as_ref().unwrap();
            let n = perm.len();
            let rows = |from: &[f32], to: &mut [f32]| {
                for (frow, trow) in from.chunks_exact(n).zip(to.chunks_exact_mut(n)) {
                    for (t, &q) in trow.iter_mut().zip(perm) {
                        *t = frow[q as usize];
                    }
                }
            };
            rows(&s.regrets, &mut d.regrets);
            rows(&s.strat_sum, &mut d.strat_sum);
            if let (Some(ps), Some(pd)) = (s.packed.as_deref(), d.packed.as_deref_mut()) {
                for (frow, trow) in ps.regrets.chunks_exact(n).zip(pd.regrets.chunks_exact_mut(n)) {
                    for (t, &q) in trow.iter_mut().zip(perm) {
                        *t = frow[q as usize];
                    }
                }
                for (frow, trow) in ps.strat.chunks_exact(n).zip(pd.strat.chunks_exact_mut(n)) {
                    for (t, &q) in trow.iter_mut().zip(perm) {
                        *t = frow[q as usize];
                    }
                }
                pd.regret_scale = ps.regret_scale;
                pd.strat_scale = ps.strat_scale;
            }
            for (sc, dc) in s.children.iter().zip(d.children.iter_mut()) {
                copy_swapped(g, sc, dc, pair);
            }
        }
        (Node::Chance(s), Node::Chance(d)) => {
            let sp = SUIT_PAIRS[pair];
            for (dc, &card) in d.children.iter_mut().zip(&d.cards) {
                let twin = swap_suits(card, sp);
                if let Some(k) = s.cards.iter().position(|&x| x == twin) {
                    copy_swapped(g, &s.children[k], dc, pair);
                }
            }
        }
        _ => {}
    }
}

/// Regret matching of action-major `regrets` (rows of `n`) into `out`; a hand whose positive
/// regrets sum to zero plays uniformly.
#[inline(never)]
pub(super) fn regret_match_into(regrets: &[f32], n: usize, out: &mut [f32]) {
    let n_act = regrets.len() / n;
    for (o, &r) in out.iter_mut().zip(regrets) {
        *o = if r > 0.0 { r } else { 0.0 };
    }
    let mut denom = Buf::copy_of(&out[..n]);
    for row in out[n..].chunks_exact(n) {
        for (d, &x) in denom.iter_mut().zip(row) {
            *d += x;
        }
    }
    let uniform = 1.0 / n_act as f32;
    for row in out.chunks_exact_mut(n) {
        for (x, &d) in row.iter_mut().zip(denom.iter()) {
            *x = if d > 0.0 { *x / d } else { uniform };
        }
    }
}

fn deal(g: &Tables, trav: usize, c: Card, rt: &[f32], ro: &[f32]) -> (Buf, Buf) {
    let mut rt = Buf::copy_of(rt);
    let mut ro = Buf::copy_of(ro);
    for &h in &g.card_hands[trav][c as usize] {
        rt[h as usize] = 0.0;
    }
    for &h in &g.card_hands[1 - trav][c as usize] {
        ro[h as usize] = 0.0;
    }
    (rt, ro)
}

/// `u` times the opponent reach that shares no card with each of our hands.
#[inline(never)]
fn fold_into(g: &Tables, trav: usize, reach_o: &[f32], u: f64, out: &mut [f32]) {
    let opp = 1 - trav;
    // 64 slots indexed with `& 63`: no bounds checks (cards are below 52).
    let mut per_card = [0.0f64; 64];
    let mut total = 0.0f64;
    for (&(a, b), &r) in g.hands[opp].iter().zip(reach_o) {
        if r != 0.0 {
            let r = r as f64;
            total += r;
            per_card[a as usize & 63] += r;
            per_card[b as usize & 63] += r;
        }
    }
    if total == 0.0 {
        out.fill(0.0);
        return;
    }
    assert!(g.same[trav].len() == out.len() && g.hands[trav].len() == out.len());
    for ((o, &(a, b)), &s) in out.iter_mut().zip(&g.hands[trav]).zip(&g.same[trav]) {
        let back = match reach_o.get(s as usize) {
            Some(&r) if s >= 0 => r as f64,
            _ => 0.0,
        };
        *o = (u * (total - per_card[a as usize & 63] - per_card[b as usize & 63] + back)) as f32;
    }
}

/// Showdown values `cw * W + cl * L + cm * matched` (see `Pay::showdown`; chips with equal
/// investments: win = pot + invested, lose = -invested, tie = pot / 2, so `cw = -cl = pot / 2 +
/// invested`, `cm = pot / 2`), from one ascending sweep over the opponent's hands. Hands
/// touching the board are not in `items` and get 0.
#[inline(never)]
fn showdown_into(
    g: &Tables,
    t: &Showdown,
    trav: usize,
    reach_o: &[f32],
    cw: f64,
    cl: f64,
    cm: f64,
    out: &mut [f32],
) {
    let opp = 1 - trav;
    let (mine, theirs) = (&t.items[trav], &t.items[opp]);
    let same = &g.same[trav];
    // Every index in `items` is below the hand count and every card below 52 (built in
    // `Builder::showdown` from the same hand lists), the first item is the 0 sentinel and the
    // last the u32::MAX one; these checks make the unchecked reads below in bounds.
    assert!(reach_o.len() == g.hands[opp].len() && out.len() == g.hands[trav].len());
    assert!(same.len() == out.len() && mine.len() >= 2 && theirs.len() >= 2);
    assert!(theirs[0].strength == 0 && theirs[theirs.len() - 1].strength == u32::MAX);
    out.fill(0.0);
    let valid = &mine[1..mine.len() - 1];
    let last = theirs.len() - 1;

    #[inline(always)]
    fn add(reach_o: &[f32], it: &ShowItem, cum: &mut f64, card: &mut [f64; NUM_CARDS]) {
        // SAFETY: see the asserts in `showdown_into`.
        let r = unsafe { *reach_o.get_unchecked(it.index as usize) };
        if r != 0.0 {
            let r = r as f64;
            *cum += r;
            unsafe {
                *card.get_unchecked_mut(it.cards[0] as usize) += r;
                *card.get_unchecked_mut(it.cards[1] as usize) += r;
            }
        }
    }

    // One ascending sweep adds every opponent hand once. For each group of our hands with equal
    // strength: `out` takes W (opponent reach strictly weaker) before the equal opponents are
    // added, `upto` the reach weaker or equal after. Card removal through per-card sums; our
    // exact combo in the opponent's list ties and is subtracted twice, so it is added back.
    let mut upto = Buf::new(out.len());
    let mut cum = 0.0f64;
    let mut card = [0.0f64; NUM_CARDS];
    let mut j = 1;
    let mut i = 0;
    while i < valid.len() {
        let s = valid[i].strength;
        let mut k = i + 1;
        while k < valid.len() && valid[k].strength == s {
            k += 1;
        }
        // The last item of `theirs` is u32::MAX, larger than any strength, so `j < last`.
        while unsafe { theirs.get_unchecked(j) }.strength < s {
            add(reach_o, unsafe { theirs.get_unchecked(j) }, &mut cum, &mut card);
            j += 1;
        }
        for it in &valid[i..k] {
            unsafe {
                let w = cum - card.get_unchecked(it.cards[0] as usize) - card.get_unchecked(it.cards[1] as usize);
                *out.get_unchecked_mut(it.index as usize) = w as f32;
            }
        }
        while unsafe { theirs.get_unchecked(j) }.strength == s {
            add(reach_o, unsafe { theirs.get_unchecked(j) }, &mut cum, &mut card);
            j += 1;
        }
        for it in &valid[i..k] {
            let h = it.index as usize;
            unsafe {
                let sm = *same.get_unchecked(h);
                let back = if sm >= 0 { *reach_o.get_unchecked(sm as usize) as f64 } else { 0.0 };
                let u = cum - card.get_unchecked(it.cards[0] as usize) - card.get_unchecked(it.cards[1] as usize) + back;
                *upto.get_unchecked_mut(h) = u as f32;
            }
        }
        i = k;
    }
    // Finish the sweep: `cum` / `card` then hold every opponent hand that misses the board.
    for it in &theirs[j..last] {
        add(reach_o, it, &mut cum, &mut card);
    }
    if cum == 0.0 {
        out.fill(0.0);
        return;
    }
    for it in valid {
        let h = it.index as usize;
        unsafe {
            let sm = *same.get_unchecked(h);
            let back = if sm >= 0 { *reach_o.get_unchecked(sm as usize) as f64 } else { 0.0 };
            let matched = cum - card.get_unchecked(it.cards[0] as usize) - card.get_unchecked(it.cards[1] as usize) + back;
            let w = *out.get_unchecked(h) as f64;
            let lose = matched - *upto.get_unchecked(h) as f64;
            *out.get_unchecked_mut(h) = (cw * w + cl * lose + cm * matched) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{fold_values, showdown_values, Game};
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn turn_game() -> Game {
        let mut cfg = TreeConfig {
            board: parse_board("Kh 7d 2c 5s").unwrap(),
            pot: 1000.0,
            eff_stack: 2000.0,
            cap: 2,
            ..Default::default()
        };
        for p in 0..2 {
            for st in 1..3 {
                cfg.sizes[p][st].bet = vec![33.0, 75.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
        let ip = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    fn first_showdown(n: &Node) -> Option<&Node> {
        match n {
            Node::Showdown { .. } => Some(n),
            Node::Action(a) => a.children.iter().find_map(first_showdown),
            Node::Chance(c) => c.children.iter().find_map(first_showdown),
            Node::Fold { .. } => None,
        }
    }

    #[test]
    fn terminals_match_the_f64_helpers() {
        let g = turn_game();
        let Some(Node::Showdown { pot, invested, table, .. }) = first_showdown(&g.root) else {
            panic!()
        };
        let mut seed = 7u64;
        for trav in 0..2 {
            let reach: Vec<f32> = g.t.weights[1 - trav]
                .iter()
                .map(|&w| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    if seed >> 62 == 0 { 0.0 } else { w * ((seed >> 40) as f32 / (1u64 << 24) as f32) }
                })
                .collect();
            let want = showdown_values(&g.t, table, trav, &reach, *pot, invested[trav]);
            let mut got = vec![0.0f32; want.len()];
            let a = *pot / 2.0 + invested[trav];
            showdown_into(&g.t, table, trav, &reach, a, -a, *pot / 2.0, &mut got);
            let want_f = fold_values(&g.t, trav, &reach, 123.0);
            let mut got_f = vec![0.0f32; want.len()];
            fold_into(&g.t, trav, &reach, 123.0, &mut got_f);
            let st = &table.strength[trav];
            for h in 0..want.len() {
                if st[h] != 0 {
                    assert!((want[h] - got[h] as f64).abs() <= 1e-4 * want[h].abs().max(1.0), "showdown {h}: {} vs {}", want[h], got[h]);
                }
                assert!((want_f[h] - got_f[h] as f64).abs() <= 1e-4 * want_f[h].abs().max(1.0), "fold {h}");
            }
        }
    }

    #[test]
    fn fast_exploitability_matches() {
        let mut g = turn_game();
        for _ in 0..20 {
            g.iterate();
        }
        let (a, _) = g.exploitability();
        let (b, _) = g.exploitability_fast();
        assert!((a - b).abs() < 1e-3 * g.cfg.pot, "{a} vs {b}");
    }

    /// KK + 65s vs QQ on KcQd7h4s2c, pot 100, 100 behind, one pot-size (all-in) bet.
    fn polar() -> Game {
        let mut cfg = TreeConfig {
            board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        let oop = Range::parse("KK,65s").unwrap();
        let ip = Range::parse("QQ").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    /// (OOP bet frequency at the root, IP call frequency facing it), range-weighted averages.
    fn polar_freqs(g: &Game) -> (f64, f64) {
        let freq = |path: &str, act: usize| {
            let Node::Action(a) = crate::tree::find(&g.root, path).unwrap() else { panic!() };
            let n = g.t.hands[a.player].len();
            let avg = super::super::average(&a.strat_sum, a.actions.len(), n);
            let w = &g.t.weights[a.player];
            (0..n).map(|h| avg[act * n + h] as f64 * w[h] as f64).sum::<f64>() / w.iter().map(|&x| x as f64).sum::<f64>()
        };
        (freq("r:0", 1), freq("r:0:b100", 1))
    }

    #[test]
    fn icm_winner_take_all_heads_up_equals_chip_ev() {
        let (mut chips, mut icm) = (polar(), polar());
        icm.set_icm([100.0, 100.0], &[], &[1.0]).unwrap();
        for _ in 0..300 {
            chips.iterate();
            icm.iterate();
        }
        let (a, b) = (polar_freqs(&chips), polar_freqs(&icm));
        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} vs {b:?}");
        // Value: chip share of 300 chips; chip EV is the change from the start stack.
        let (ev_c, ev_i) = (chips.ev_fast(), icm.ev_fast());
        for p in 0..2 {
            let from_chips = (100.0 + ev_c[p]) / 300.0;
            assert!((from_chips - ev_i[p]).abs() < 1e-4, "player {p}: {from_chips} vs {}", ev_i[p]);
        }
    }

    #[test]
    fn icm_bubble_makes_the_caller_tighter() {
        let (mut chips, mut icm) = (polar(), polar());
        // 3 left, 2 paid equally: IP busts in 3rd if it calls and loses.
        icm.set_icm([100.0, 100.0], &[150.0], &[0.5, 0.5]).unwrap();
        for _ in 0..2000 {
            chips.iterate();
            icm.iterate();
        }
        let (c, i) = (polar_freqs(&chips), polar_freqs(&icm));
        println!("bet/call frequencies: chips {c:?}, ICM bubble {i:?}");
        assert!((c.1 - 0.5).abs() < 0.05, "chip EV call frequency {c:?}");
        assert!(i.1 < c.1 - 0.1, "ICM call {i:?} vs chips {c:?}");
        let gap = icm.exploitability_per_player();
        println!("ICM per-player exploitability {gap:?}");
        assert!(gap[0].abs() < 2e-3 && gap[1].abs() < 2e-3, "per-player exploitability {gap:?}");
        let (e, _) = chips.exploitability_fast();
        assert!(e < 0.1, "chip exploitability {e}");
    }

    #[test]
    fn terminal_values_in_chips_equal_chip_ev() {
        let (mut chips, mut tv) = (polar(), polar());
        tv.set_terminal_values([100.0, 100.0], |t| {
            [0, 1].map(|p| [0, 1, 2].map(|o| t.stacks[o][p] - 100.0))
        })
        .unwrap();
        assert_eq!(tv.terminals([100.0, 100.0]).len(), 3);
        for _ in 0..200 {
            chips.iterate();
            tv.iterate();
        }
        let (a, b) = (polar_freqs(&chips), polar_freqs(&tv));
        assert!((a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5, "{a:?} vs {b:?}");
    }

    #[test]
    fn raked_fast_walk_matches_the_reference() {
        let (mut a, mut b) = (turn_game(), turn_game());
        for g in [&mut a, &mut b] {
            g.rake_fraction = 0.05;
            g.rake_cap = 30.0;
        }
        for _ in 0..30 {
            a.iterate();
            b.iterate_reference();
        }
        let (ea, eb) = (a.exploitability().0, b.exploitability().0);
        assert!((ea - eb).abs() < 0.01 * a.cfg.pot, "{ea} vs {eb}");
        let (f, _) = a.exploitability_fast();
        assert!((f - ea).abs() < 1e-3 * a.cfg.pot, "fast {f} vs {ea}");
        let (e1, e2) = (a.ev(), a.ev_fast());
        for p in 0..2 {
            assert!((e1[p] - e2[p]).abs() < 1e-3 * a.cfg.pot, "{e1:?} vs {e2:?}");
        }
        // Rake comes out of the pot: the two EVs sum to less than the pot.
        assert!(e1[0] + e1[1] < a.cfg.pot - 1.0);
        // Showdown-only rake leaves more in the pot.
        a.rake_folds = false;
        let e3 = a.ev_fast();
        assert!(e3[0] + e3[1] > e2[0] + e2[1]);
    }

    #[test]
    fn compressed_storage_converges_like_f32() {
        let (mut a, mut b) = (turn_game(), turn_game());
        b.set_compression(true);
        assert!(b.is_compressed() && b.storage_bytes() * 2 == a.storage_bytes());
        for _ in 0..150 {
            a.iterate();
            b.iterate();
        }
        let (ea, _) = a.exploitability_fast();
        let (eb, _) = b.exploitability_fast();
        println!("exploitability f32 {ea}, 16-bit {eb}");
        assert!(eb < 0.01 * a.cfg.pot && (ea - eb).abs() < 0.003 * a.cfg.pot, "{ea} vs {eb}");
        b.set_compression(false);
        assert!(!b.is_compressed());
        let (ec, _) = b.exploitability();
        assert!((ec - eb).abs() < 1e-3 * a.cfg.pot, "{ec} vs {eb}");
    }

    #[test]
    fn locked_always_check_gives_ip_the_showdown_value() {
        let mut g = polar();
        let n = g.t.hands[0].len();
        // Root actions: check, bet. Every OOP hand checks.
        let mut st = vec![0.0f32; 2 * n];
        st[..n].fill(1.0);
        g.lock_strategy("r:0", &st, None).unwrap();
        assert_eq!(g.strategy_locks().len(), 1);
        for _ in 0..50 {
            g.iterate();
        }
        // IP's QQ beats 4 combos of 65s and loses to 3 of KK: 100 * 4 / 7.
        let want = 400.0 / 7.0;
        let ev = g.ev_fast();
        assert!((ev[1] - want).abs() < 1e-3, "IP {} vs {want}", ev[1]);
        let gap = g.exploitability_per_player();
        assert!(gap[0].abs() < 1e-3 && gap[1].abs() < 1e-3, "{gap:?}");
        // Unlock and keep solving from here: back to the equilibrium bet frequency.
        assert!(g.unlock_strategy("r:0").unwrap());
        for _ in 0..3000 {
            g.iterate();
        }
        let (bet, call) = polar_freqs(&g);
        assert!(bet > 0.3 && (call - 0.5).abs() < 0.1, "{bet} {call}");
    }

    #[test]
    fn partial_lock_leaves_the_rest_converging() {
        let mut g = polar();
        let hands = g.t.hands[0].clone();
        let n = hands.len();
        // KK always checks (a mistake); 65s is free.
        let mask: Vec<bool> = hands.iter().map(|&(a, _)| crate::cards::rank(a) == 11).collect();
        assert_eq!(mask.iter().filter(|&&m| m).count(), 3);
        let mut st = vec![0.0f32; 2 * n];
        st[..n].fill(1.0);
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        for _ in 0..2000 {
            g.iterate();
        }
        let gap = g.exploitability_per_player();
        assert!(gap[0] < 0.05 && gap[1] < 0.05, "{gap:?}");
        // The locked combos still check 100%.
        let Node::Action(a) = &g.root else { panic!() };
        let avg = super::super::average(&a.strat_sum, 2, n);
        for h in (0..n).filter(|&h| mask[h]) {
            assert!((avg[h] - 1.0).abs() < 1e-6);
        }
        // With KK never betting, a 65s bet is a pure bluff IP calls against: 65s stops betting.
        let air: f32 = (0..n).filter(|&h| !mask[h]).map(|h| avg[n + h]).sum::<f32>() / 4.0;
        assert!(air < 0.05, "65s bets {air}");
    }

    /// Every walk splits across threads but sums in a fixed order: same bits on 1 and 4 threads.
    #[test]
    fn results_do_not_depend_on_the_thread_count() {
        let run = |threads: usize| {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            pool.install(|| {
                let (mut a, mut b) = (turn_game(), turn_game());
                for _ in 0..4 {
                    a.iterate();
                    b.iterate_v4_small();
                }
                let (Node::Action(x), Node::Action(y)) = (&a.root, &b.root) else { panic!() };
                let bits = |v: &[f32]| v.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
                (bits(&x.regrets), bits(&x.strat_sum), bits(&y.strat_sum), a.exploitability().0.to_bits(), b.ev()[0].to_bits())
            })
        };
        assert!(run(1) == run(4));
    }

    #[test]
    fn pio_combo_lock_freezes_only_those_combos() {
        let mut g = turn_game();
        let (n, first) = {
            let Node::Action(a) = &mut g.root else { panic!() };
            let n = g.t.hands[0].len();
            let (c1, c2) = g.t.hands[0][0];
            let mut bytes = vec![0u8; crate::cards::NUM_COMBOS];
            bytes[crate::cards::combo_index(c1, c2)] = 1;
            a.combo_lock = Some(bytes);
            (n, 0)
        };
        for _ in 0..5 {
            g.iterate();
        }
        let Node::Action(a) = &g.root else { panic!() };
        let n_act = a.actions.len();
        assert!((0..n_act).all(|i| a.regrets[i * n + first] == 0.0 && a.strat_sum[i * n + first] == 0.0));
        assert!((0..n_act).any(|i| a.regrets[i * n + 1] != 0.0));
    }

    #[test]
    fn fast_isomorphism_matches_the_full_walk() {
        let game = || {
            let mut cfg = TreeConfig { board: parse_board("Ks 7s 2h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![75.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s").unwrap();
            Game::new(cfg, [&r, &r]).unwrap()
        };
        let (mut a, mut b) = (game(), game());
        b.set_fast_isomorphism(true);
        let t0 = std::time::Instant::now();
        for _ in 0..30 {
            a.iterate();
        }
        let ta = t0.elapsed();
        let t0 = std::time::Instant::now();
        for _ in 0..30 {
            b.iterate();
        }
        let tb = t0.elapsed();
        println!("full {ta:?}, isomorphic {tb:?}");
        let (ea, eb) = (a.exploitability_fast().0, b.exploitability_fast().0);
        assert!((ea - eb).abs() < 1e-4 * a.cfg.pot, "{ea} vs {eb}");
        let (va, vb) = (a.ev_fast(), b.ev_fast());
        assert!((va[0] - vb[0]).abs() < 1e-4 * a.cfg.pot, "{va:?} vs {vb:?}");
        // After the sync every node holds its strategy: the f64 readers agree too.
        b.sync_isomorphic();
        b.set_fast_isomorphism(false);
        let (fa, fb) = (a.exploitability().0, b.exploitability().0);
        assert!((fa - fb).abs() < 1e-4 * a.cfg.pot, "{fa} vs {fb}");
    }

    #[test]
    fn a_lock_set_mid_solve_reconverges_fast() {
        let mut g = polar();
        for _ in 0..1000 {
            g.iterate();
        }
        let hands = g.t.hands[0].clone();
        let n = hands.len();
        let mask: Vec<bool> = hands.iter().map(|&(a, _)| crate::cards::rank(a) == 11).collect();
        let mut st = vec![0.0f32; 2 * n];
        st[..n].fill(1.0);
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        let air = |g: &Game| {
            let Node::Action(a) = &g.root else { panic!() };
            let avg = super::super::average(&a.strat_sum, 2, n);
            (0..n).filter(|&h| !mask[h]).map(|h| avg[n + h]).sum::<f32>() / 4.0
        };
        let mut took = 0;
        for k in 1..=2000 {
            g.iterate();
            if air(&g) < 0.05 {
                took = k;
                break;
            }
        }
        println!("65s stops bluffing {took} iterations after the lock");
        assert!(took > 0 && took < 300, "took {took}");
        for _ in 0..1000 {
            g.iterate();
        }
        let gap = g.exploitability_per_player();
        assert!(gap[0] < 0.1 && gap[1] < 0.1, "{gap:?}");
    }

    #[test]
    fn node_evs_in_payoff_units() {
        let mut g = polar();
        g.set_icm([100.0, 100.0], &[150.0], &[0.5, 0.5]).unwrap();
        for _ in 0..300 {
            g.iterate();
        }
        let (ev, w) = g.node_hand_evs("r:0", 1).unwrap();
        let want = g.hand_evs_fast(1);
        for h in 0..ev.len() {
            assert!((ev[h] - want[h]).abs() < 1e-6 && w[h] > 0.0);
            assert!(ev[h] > 0.0 && ev[h] < 0.5, "ICM $ equity {}", ev[h]);
        }
        // Facing the bet, IP's EV is in $ too.
        let (ev, _) = g.node_hand_evs("r:0:b100", 1).unwrap();
        assert!(ev.iter().all(|&x| x > 0.0 && x < 0.5), "{ev:?}");
    }

    #[test]
    fn fractional_chip_sizes() {
        let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: 10.0, eff_stack: 20.0, chip_unit: 0.01, ..Default::default() };
        cfg.sizes[0][2].bet = vec![75.0];
        let r = Range::parse("KK,65s,QQ").unwrap();
        let g = Game::new(cfg, [&r, &r]).unwrap();
        let Node::Action(a) = &g.root else { panic!() };
        assert_eq!(a.actions, vec![crate::tree::Action::Check, crate::tree::Action::Bet(7.5)]);
        assert_eq!(crate::tree::child_tokens(&g.root), vec!["c", "b7.50"]);
        assert!(crate::tree::find(&g.root, "r:0:b7.50").is_ok());
    }

    #[test]
    fn fast_iterations_track_the_reference() {
        let (mut a, mut b) = (turn_game(), turn_game());
        for _ in 0..3 {
            a.iterate();
            b.iterate_reference();
        }
        let (Node::Action(x), Node::Action(y)) = (&a.root, &b.root) else { panic!() };
        let scale = y.regrets.iter().fold(0.0f32, |m, r| m.max(r.abs()));
        for (r, s) in x.regrets.iter().zip(&y.regrets) {
            assert!((r - s).abs() <= 1e-4 * scale, "{r} vs {s} (scale {scale})");
        }
        for (r, s) in x.strat_sum.iter().zip(&y.strat_sum) {
            assert!((r - s).abs() <= 1e-5, "{r} vs {s}");
        }
    }
}
