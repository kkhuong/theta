//! The walk behind `OpenDecision::values` (`solver::open_decision`): the values of every hand of the traverser against
//! a batch of opponent pieces at once: the opponent on his average strategy, the traverser on his own or, with [`Whole`],
//! on one best reply to the opponent's whole range, the same against every piece.
//!
//! The idea is GTOpen's (github.com/MatthewPDingle/GTOpen, Apache-2.0, PR #229,
//! `Solver::traverse_reply_against`): instead of one walk of the tree per piece of the other
//! range, walk it once for many pieces, carrying each piece's few hands and their reach, so the
//! tree, the strategies and the chance nodes are read once per batch and nothing is spent on the
//! opponent's hands outside the pieces. Re-implemented on theta's walks (`br_walk`), not copied: a
//! column here is a piece (one combo or a suit orbit), so without a best reply a column gives
//! exactly the numbers of `br_walk` with `avg` on that piece's reach.
//!
//! **Same answers.** Per column the arithmetic is `br_walk`'s, in the same order: f32 values,
//! `o += c * s` at the traverser's decisions, `copy + add` in child order at the opponent's,
//! `chance_sum`'s f64 sums with the same twins and mirrors, and terminal values
//! `f32(cw * W + cl * L + cm * matched)` / `f32(u * matched)` from f64 sums of the piece's reach.
//! For a one-hand piece those sums hold one f32 each, so the result is bit-identical; for an orbit
//! (2-6 hands) the f64 sums of a few f32 numbers are exact in practice, and the test
//! `many_groups_a_walk_give_the_numbers_of_one` checks bit equality on isomorphic trees. Marginal bunching
//! weights the terminals here as `br_walk` does (2026-12-24); separable and exact weights fall back to the piece walks.

use std::sync::atomic::AtomicU64;

use rayon::prelude::*;

use super::{br_reach, br_walk, chance_sum_into, iso_reps, opponent_swap, Buf, Buf64, Measure, Pay};
use crate::solver::Tables;
use crate::tree::{ActionNode, ChanceNode, Mirror, Node};
use crate::twins::left_out;

/// Most columns a walk takes.
pub(crate) const MAX_COLS: usize = 64;

/// A batch of opponent pieces: column `c` holds the opponent hands `members[off[c]..off[c + 1]]`.
pub(crate) struct Cols<'a> {
    members: Vec<u32>,
    off: &'a [usize],
    /// The card masks of the members, and of every hand of the traverser ([`masks`]).
    mmask: Vec<u64>,
    hmask: &'a [u64],
    /// Per suit pair the range allows (`Tables::suit_perm`): the place of each member's suit twin, in the same column.
    /// `u32::MAX` where the column has no such member: it holds the hands with reach, so the twin has none.
    twins: [Vec<u32>; 6],
}

/// All the opponent's hands beside the columns, for the best reply to them.
#[derive(Clone, Copy)]
pub(crate) struct Whole<'a> {
    pub reach: &'a [f32],
    /// The traverser's hands that play their average strategy all the same (suit twins alike).
    pub own: &'a [bool],
}

/// The card mask of each hand of the traverser.
pub(crate) fn masks(g: &Tables, trav: usize) -> Vec<u64> {
    g.hands[trav].iter().map(|&(a, b)| mask(a, b)).collect()
}

impl<'a> Cols<'a> {
    pub(crate) fn new(g: &Tables, trav: usize, members: Vec<u32>, off: &'a [usize], hmask: &'a [u64]) -> Cols<'a> {
        let twins = std::array::from_fn(|pair| {
            let Some(swap) = g.suit_perm[1 - trav][pair].as_ref() else { return vec![] };
            let place = |of: &[usize]| {
                let (lo, col) = (of[0], &members[of[0]..of[1]]);
                col.iter().map(|&j| col.iter().position(|&i| i == swap[j as usize]).map_or(u32::MAX, |i| (lo + i) as u32)).collect::<Vec<_>>()
            };
            off.windows(2).flat_map(place).collect()
        });
        let mmask = members.iter().map(|&j| g.hands[1 - trav][j as usize]).map(|(a, b)| mask(a, b)).collect();
        Cols { members, off, mmask, hmask, twins }
    }

    /// The same columns with every member's suits swapped; a member keeps its reach. (Not the reach moved to the twin's
    /// place, as in `br_walk`: a twin without reach has no place here.)
    fn swapped(&self, g: &Tables, trav: usize, pair: u8) -> Cols<'a> {
        let swap = super::opponent_swap(g, trav, pair);
        Cols::new(g, trav, self.members.iter().map(|&j| swap[j as usize]).collect(), self.off, self.hmask)
    }

    fn len(&self) -> usize {
        self.off.len() - 1
    }
}

fn mask(a: u8, b: u8) -> u64 {
    1u64 << a | 1u64 << b
}

/// A walk of `trav`'s hands against every column of `cols`. `apart` counts the left-out cards walked on their own (`twins::left_out`: suit twins
/// play apart).
#[derive(Clone, Copy)]
pub(crate) struct Walk<'w> {
    pub g: &'w Tables,
    pub trav: usize,
    pub cols: &'w Cols<'w>,
    pub apart: &'w AtomicU64,
}

// One method per kind of node, compiled as one function: apart they cost WHY about 1 % more time.
impl Walk<'_> {
    /// The values at `node` into `out` (column-major: `out[c * n..(c + 1) * n]`, `n` = `trav`'s hands). `reach` is the opponent's reach of each
    /// member (`cols.members` order).
    ///
    /// `whole`: given, `trav` plays on with the best reply to all the opponent's hands in place of the average strategy, the same play against
    /// every column, so that the columns still add up. `out` then has one more column for the best reply's values against them all (`br_walk`'s).
    pub(crate) fn walk(&self, node: &Node, reach: &[f32], whole: Option<Whole>, pay: Pay<'_>, out: &mut [f32]) {
        let Walk { g, trav, cols, apart } = *self;
        let (k, _, n) = self.columns(whole, out);
        let against_all = |out: &mut [f32]| {
            if let Some(w) = whole {
                br_walk(g, node, trav, w.reach, pay, Measure { avg: false, apart }, &mut out[k * n..]);
            }
        };
        // `br_walk`'s pruning, per column: anything but our own decision is worth 0 without reach.
        let ours = matches!(node, Node::Action(a) if a.player == trav);
        assert!(k <= MAX_COLS);
        let mut live = [false; MAX_COLS];
        for (c, l) in live[..k].iter_mut().enumerate() {
            *l = ours || reach[cols.off[c]..cols.off[c + 1]].iter().fold(0.0f32, |m, &r| m.max(r)) != 0.0;
        }
        if !live.iter().any(|&x| x) {
            out[..k * n].fill(0.0);
            return against_all(out);
        }
        match node {
            Node::Fold { .. } | Node::Showdown { .. } => {
                against_all(out);
                let out = &mut out[..k * n];
                match g.bunching.as_deref().and_then(|b| b.at(pay.board).marginal()) {
                None => terminal(g, node, trav, cols, reach, pay, &live[..k], out),
                // Marginal bunching, as `fold_terminal` / `showdown_terminal`: the members' reach and our values times the
                // hands' weights on this board.
                Some((rb, q)) => {
                    let mut ro = Buf::copy_of(reach);
                    for (r, &j) in ro.iter_mut().zip(&cols.members) {
                        *r *= q[1 - trav][j as usize];
                    }
                    terminal(g, node, trav, cols, &ro, pay, &live[..k], out);
                    out.chunks_exact_mut(n).for_each(|col| super::marginal_scale(col, rb, &q[trav]));
                }
                }
            }
            Node::Chance(ch) => self.cards_dealt(ch, reach, whole, pay, &live[..k], out),
            Node::Action(a) if ours => self.own_decision(a, reach, whole, pay, out),
            Node::Action(a) => self.other_decision(a, reach, whole, pay, &live[..k], out),
        }
    }

    /// How many pieces there are, how many columns (that of `whole` too), and the traverser's hands in each.
    #[inline(always)]
    fn columns(&self, whole: Option<Whole>, out: &[f32]) -> (usize, usize, usize) {
        let k = self.cols.len();
        let columns = k + usize::from(whole.is_some());
        (k, columns, out.len() / columns)
    }

    /// The values after each action of a decision, one after the other (`size` each). `given`: the members' reach and the opponent's whole range after
    /// the action.
    #[inline(always)]
    fn each_action<'r>(&self, a: &ActionNode, pay: Pay<'_>, size: usize, given: impl Fn(usize) -> (&'r [f32], Option<Whole<'r>>) + Sync) -> Buf {
        let na = a.children.len();
        let mut rows = Buf::new(na * size);
        let run = |(i, (row, child)): (usize, (&mut [f32], &Node))| {
            let (reach, whole) = given(i);
            self.walk(child, reach, whole, pay, row)
        };
        if a.board.len() < crate::kernel::split_below() && na > 1 {
            rows.par_chunks_mut(size).zip(a.children.par_iter()).enumerate().for_each(run);
        } else {
            rows.chunks_mut(size).zip(a.children.iter()).enumerate().for_each(run);
        }
        rows
    }

    /// A card is dealt: the values after each, added up.
    #[inline(always)]
    fn cards_dealt(&self, ch: &ChanceNode, reach: &[f32], whole: Option<Whole>, pay: Pay<'_>, live: &[bool], out: &mut [f32]) {
        let Walk { g, trav, cols, apart } = *self;
        let (k, columns, n) = self.columns(whole, out);
        let nc = ch.cards.len();
        let mut rows = Buf::new(nc * columns * n);
        let reps = iso_reps(g, &ch.board, &ch.cards);
        // Shared river subtrees (compact storage) as instances (`crate::rivers`).
        let one = |card: u8, child: crate::rivers::Child<'_>, cols: &Cols, whole: Option<Whole>, row: &mut [f32]| {
            let mut ro = Buf::copy_of(reach);
            for (r, &mj) in ro.iter_mut().zip(&cols.mmask) {
                if mj & 1u64 << card != 0 {
                    *r = 0.0;
                }
            }
            let dealt = whole.map(|w| {
                let mut reach = Buf::copy_of(w.reach);
                for &h in &g.card_hands[1 - trav][card as usize] {
                    reach[h as usize] = 0.0;
                }
                reach
            });
            let whole = whole.zip(dealt.as_deref()).map(|(w, reach)| Whole { reach, ..w });
            child.with(|child| Walk { cols, ..*self }.walk(child, &ro, whole, pay.deal(card), row));
            for col in row.chunks_exact_mut(n) {
                for &h in &g.card_hands[trav][card as usize] {
                    col[h as usize] = 0.0;
                }
            }
        };
        ch.par_children(rows.chunks_mut(columns * n).collect(), |i, card, child, row| {
            if !reps.as_ref().is_some_and(|r| r[i].is_some()) {
                one(card, child, cols, whole, row)
            }
        });
        // As `br_walk`, for all columns together: one that parts twins has the card walked for each.
        let skipped = reps.iter().flatten().zip(ch.cards.iter()).filter_map(|(r, &card)| r.map(|(rep, pair)| Mirror { card, rep, pair: pair as u8 }));
        let opponents: Vec<&[f32]> = [reach].into_iter().chain(whole.map(|w| w.reach)).collect();
        let twin = |i: usize, pair: u8| if i == 0 { &cols.twins[pair as usize][..] } else { opponent_swap(g, trav, pair) };
        let own = left_out(&opponents, twin, skipped.chain(ch.mirrors.iter().copied()), apart, |m, swapped| {
            let mut row = Buf::new(columns * n);
            one(ch.cards[m.rep], ch.child(m.rep), &cols.swapped(g, trav, m.pair), whole.zip(swapped.get(1)).map(|(w, reach)| Whole { reach, ..w }), &mut row);
            row
        });
        let mut sum = vec![0.0f64; n];
        for (c, col) in out.chunks_exact_mut(n).enumerate() {
            if c < k && !live[c] {
                col.fill(0.0);
                continue;
            }
            chance_sum_into(g, trav, |i| &rows[(i * columns + c) * n..(i * columns + c + 1) * n], nc, reps.as_deref(), &ch.mirrors, |i| own.row(i).map(|r| &r[c * n..(c + 1) * n]), &mut sum);
            for (o, s) in col.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
    }

    /// The traverser acts: his strategy's mix of what each action is worth.
    #[inline(always)]
    fn own_decision(&self, a: &ActionNode, reach: &[f32], whole: Option<Whole>, pay: Pay<'_>, out: &mut [f32]) {
        let rows = self.each_action(a, pay, out.len(), |_| (reach, whole));
        let (k, columns, n) = self.columns(whole, out);
        // The traverser's own hands: `n` of them.
        let (np, na) = (n, a.children.len());
        let mut st = Buf::new(na * np);
        super::average_of(a, np, &mut st);
        let mut best = None;
        if let Some(w) = whole {
            let own = Buf::copy_of(&st);
            play_best(a, |i| &rows[(i * columns + k) * n..(i * columns + columns) * n], &mut st);
            // The column of all hands is the best reply's, whoever plays otherwise.
            best = Some(Buf::copy_of(&st));
            for h in (0..np).filter(|&h| w.own[h]) {
                (0..na).for_each(|i| st[i * np + h] = own[i * np + h]);
            }
        }
        out.fill(0.0);
        for (i, (crows, srow)) in rows.chunks_exact(columns * n).zip(st.chunks_exact(np)).enumerate() {
            for (c, (col, crow)) in out.chunks_exact_mut(n).zip(crows.chunks_exact(n)).enumerate() {
                let srow = best.as_ref().filter(|_| c == k).map_or(srow, |b| &b[i * np..(i + 1) * np]);
                for ((o, &x), &s) in col.iter_mut().zip(crow).zip(srow) {
                    *o += x * s;
                }
            }
        }
    }

    /// The opponent acts: each action with the hands that take it, added up.
    #[inline(always)]
    fn other_decision(&self, a: &ActionNode, reach: &[f32], whole: Option<Whole>, pay: Pay<'_>, live: &[bool], out: &mut [f32]) {
        let (np, na) = (self.g.hands[a.player].len(), a.children.len());
        let mut st = Buf::new(na * np);
        super::average_of(a, np, &mut st);
        // Each child's member reach: the strategy times the reach (`br_walk`'s order).
        let mut rch = Buf::new(na * reach.len());
        for (rrow, srow) in rch.chunks_exact_mut(reach.len()).zip(st.chunks_exact(np)) {
            for ((r, &j), &b) in rrow.iter_mut().zip(&self.cols.members).zip(reach) {
                *r = srow[j as usize];
                *r *= b;
            }
        }
        let after = whole.map(|w| {
            let mut all = Buf::new(na * np);
            br_reach(a, np, w.reach, &mut all);
            all
        });
        let rows = self.each_action(a, pay, out.len(), |i| {
            let whole = whole.zip(after.as_ref()).map(|(w, all)| Whole { reach: &all[i * np..(i + 1) * np], ..w });
            (&rch[i * reach.len()..(i + 1) * reach.len()], whole)
        });
        let size = out.len();
        out.copy_from_slice(&rows[..size]);
        for crows in rows[size..].chunks_exact(size) {
            for (o, &x) in out.iter_mut().zip(crows) {
                *o += x;
            }
        }
        let (k, _, n) = self.columns(whole, out);
        for (c, col) in out.chunks_exact_mut(n).take(k).enumerate() {
            if !live[c] {
                col.fill(0.0);
            }
        }
    }
}

/// The traverser's strategy `st` (the average; actions x hands) made the best reply: each hand takes the action worth most to it, `value(i)` what action
/// `i` is worth to each hand. A hand that a lock holds keeps its play, as in `br_walk`.
fn play_best<'v>(a: &ActionNode, value: impl Fn(usize) -> &'v [f32], st: &mut [f32]) {
    let na = a.children.len();
    let n = st.len() / na;
    let held = a.plays_its_rows();
    for h in (0..n).filter(|&h| !held.as_ref().is_some_and(|held| held(h))) {
        let best = (1..na).fold(0, |b, i| if value(i)[h] > value(b)[h] { i } else { b });
        (0..na).for_each(|i| st[i * n + h] = f32::from(u8::from(i == best)));
    }
    a.play_locked(st);
}

/// [`Walk::walk`] at a fold or a showdown (`reach` with the bunching weights in, `live` the columns with reach).
#[allow(clippy::too_many_arguments)]
fn terminal(g: &Tables, node: &Node, trav: usize, cols: &Cols, reach: &[f32], pay: Pay<'_>, live: &[bool], out: &mut [f32]) {
    let n = out.len() / cols.len();
    match node {
        Node::Fold { folder, pot, invested, .. } => {
            let u = pay.fold(trav, *folder, *pot, *invested);
            let hm = cols.hmask;
            let mut matched = Buf64::new(n);
            for (c, col) in out.chunks_exact_mut(n).enumerate() {
                let (lo, hi) = (cols.off[c], cols.off[c + 1]);
                let total: f64 = reach[lo..hi].iter().map(|&r| r as f64).sum();
                if !live[c] || total == 0.0 {
                    col.fill(0.0);
                    continue;
                }
                if hi - lo == 1 {
                    // One hand: `u * r` where it is not blocked, `u * 0` where it is (the same
                    // f64 sums as below, which hold `0 + r` or `0 + 0`).
                    let (ok, blocked) = ((u * reach[lo] as f64) as f32, (u * 0.0) as f32);
                    col.fill(ok);
                    let (x, y) = g.hands[1 - trav][cols.members[lo] as usize];
                    for card in [x, y] {
                        for &h in &g.card_hands[trav][card as usize] {
                            col[h as usize] = blocked;
                        }
                    }
                    continue;
                }
                // Per hand, the members it does not block, in member order.
                matched.fill(0.0);
                for (&mj, &r) in cols.mmask[lo..hi].iter().zip(&reach[lo..hi]) {
                    let r = r as f64;
                    for (m, &x) in matched.iter_mut().zip(hm) {
                        *m += if x & mj == 0 { r } else { 0.0 };
                    }
                }
                for (o, &m) in col.iter_mut().zip(matched.iter()) {
                    *o = (u * m) as f32;
                }
            }
        }
        Node::Showdown { pot, invested, table, .. } => {
            let (cw, cl, cm) = pay.showdown(trav, *pot, *invested);
            let hm = cols.hmask;
            let (mine, theirs) = (&table.strength[trav], &table.strength[1 - trav]);
            let mut sums = Buf64::new(3 * n);
            for (c, col) in out.chunks_exact_mut(n).enumerate() {
                let (lo, hi) = (cols.off[c], cols.off[c + 1]);
                // The sweep's `cum`: reach of the members off the board.
                let cum: f64 = cols.mmask[lo..hi]
                    .iter()
                    .zip(&reach[lo..hi])
                    .filter(|(&mj, _)| pay.board & mj == 0)
                    .map(|(_, &r)| r as f64)
                    .sum();
                col.fill(0.0);
                if !live[c] || cum == 0.0 {
                    continue;
                }
                if hi - lo == 1 {
                    // One hand (on the board or of zero reach gave `cum == 0`): four values,
                    // `cw * W + cl * L + cm * matched` with each of W, L, matched `0 + r` or `0 + 0`.
                    // Our hands off the board, weakest first: below the member's strength they
                    // lose, equal tie, above win; then the hands sharing a card with it.
                    let (r, t) = (reach[lo] as f64, theirs[cols.members[lo] as usize]);
                    let win = (cw * r + cl * 0.0 + cm * r) as f32;
                    let lose = (cw * 0.0 + cl * r + cm * r) as f32;
                    let tie = (cw * 0.0 + cl * 0.0 + cm * r) as f32;
                    let blocked = (cw * 0.0 + cl * 0.0 + cm * 0.0) as f32;
                    let order = &table.order[trav];
                    let below = order.partition_point(|&h| mine[h as usize] < t);
                    let upto = below + order[below..].partition_point(|&h| mine[h as usize] == t);
                    for (range, v) in [(&order[..below], lose), (&order[below..upto], tie), (&order[upto..], win)] {
                        for &h in range {
                            col[h as usize] = v;
                        }
                    }
                    let (x, y) = g.hands[1 - trav][cols.members[lo] as usize];
                    for card in [x, y] {
                        for &h in &g.card_hands[trav][card as usize] {
                            if hm[h as usize] & pay.board == 0 {
                                col[h as usize] = blocked;
                            }
                        }
                    }
                    continue;
                }
                // W (weaker), L (stronger) and all compatible members of each hand, in member
                // order; a hand on the board, or a member on it or of zero reach, adds nothing.
                sums.fill(0.0);
                let (w, rest) = sums.split_at_mut(n);
                let (l, matched) = rest.split_at_mut(n);
                for ((&j, &mj), &r) in cols.members[lo..hi].iter().zip(&cols.mmask[lo..hi]).zip(&reach[lo..hi]) {
                    if mj & pay.board != 0 || r == 0.0 {
                        continue;
                    }
                    let (r, t) = (r as f64, theirs[j as usize]);
                    for h in 0..n {
                        let ok = hm[h] & (mj | pay.board) == 0;
                        let s = mine[h];
                        matched[h] += if ok { r } else { 0.0 };
                        w[h] += if ok && t < s { r } else { 0.0 };
                        l[h] += if ok && t > s { r } else { 0.0 };
                    }
                }
                for (h, o) in col.iter_mut().enumerate() {
                    if hm[h] & pay.board == 0 {
                        *o = (cw * w[h] + cl * l[h] + cm * matched[h]) as f32;
                    }
                }
            }
        }
        _ => unreachable!("a fold or a showdown"),
    }
}
