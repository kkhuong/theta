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
//! - showdown: one sweep over sentinel-terminated strength lists (`Showdown::items`), zero
//!   opponent reach skipped, every sum and the payoff arithmetic in f64 until the final value
//!   (GTOpen PR #219's cancellation); at the traverser's own decision a fold child and a call
//!   (showdown) child share that sweep (`fold_call`); fold: four banks of f64 sums (no
//!   store-to-load chains between hands that share a card). Measured in
//!   results/pf_perf_2026-12-15 (K72r: -14 % CPU time; terminals were 67 % of it);
//! - every node before the river splits its children across rayon threads into disjoint rows
//!   and sums them in order, so a result does not depend on the thread count.
//!
//! The f64 reference walk, the EV / MES readers and theta-pio's Pio walks keep the f64 helpers
//! (`solver.rs`); nothing here changes their output.

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};

use rayon::prelude::*;

use super::{Discount, Rake, Tables};

/// `Game::iterate_with` (CFR variants, pruning: `crate::kernel`).
#[path = "variants.rs"]
pub(super) mod variants;
/// The walks of Restricted Nash Response (`Game::set_trust`).
#[path = "rnr_walk.rs"]
pub(super) mod rnr_walk;
/// The exact best response written into a player's strategy (`Game::install_best_response`).
#[path = "br_install.rs"]
pub(super) mod br_install;
/// The values of every hand against many groups of the other player's hands in one walk.
#[path = "group_walk.rs"]
pub(super) mod group_walk;
/// The showdown sweep (`showdown_into`), whose unchecked reads are measured faster (phase 6). The
/// `checked-kernels` feature selects its bounds-checked twin (same bits; safety/unsafe_sites.toml).
#[path = "sweep.rs"]
mod sweep;
/// Several terminals of one river board in one sweep, one per SIMD lane.
#[path = "lanes.rs"]
mod lanes;
/// `walk` over a river subtree in phases, its terminals in lanes.
#[path = "river.rs"]
mod river;
#[cfg(not(feature = "checked-kernels"))]
use sweep::showdown_into;
#[cfg(feature = "checked-kernels")]
use sweep::showdown_into_checked as showdown_into;
use crate::payoff::TerminalTable;
use crate::cards::Card;
use crate::tree::{Mirror, Node, Showdown};
use crate::twins::{left_out, Own};

/// Size classes of the scratch pools: class `c` holds vectors of `2^(c-1) + 1 ..= 2^c` entries (class 0: 0 or 1).
const CLASSES: usize = usize::BITS as usize + 1;

/// The pool class of a scratch request of `len` entries: the smallest `c` with `2^c >= len`. A vector keeps the
/// largest length asked of it, which stays in its class, so it goes back to the class it came from.
#[inline]
fn class(len: usize) -> usize {
    if len <= 1 { 0 } else { (usize::BITS - (len - 1).leading_zeros()) as usize }
}

thread_local! {
    /// Per-thread free lists of scratch vectors, one per size class (`class`), so the walk does not call the
    /// allocator per node. One list for all sizes (before 2026-12-18) let a decision's row take a chance node's
    /// `cards x hands` vector and keep it, so every pooled vector grew to the largest size (about 11 MB per thread
    /// on a GTO Wizard turn, the most of a turn solve's memory; results/arena_storage_2026-12-18); by class, a
    /// vector holds at most twice what it was asked for.
    static POOL: RefCell<[Vec<Vec<f32>>; CLASSES]> = const { RefCell::new([const { Vec::new() }; CLASSES]) };
}

/// Scratch `[f32]` from `POOL`. Its contents are stale: every user overwrites all of it.
struct Buf(Vec<f32>, usize);

impl Buf {
    fn new(len: usize) -> Buf {
        let mut v = POOL.with(|p| p.borrow_mut()[class(len)].pop()).unwrap_or_default();
        if v.len() < len {
            // Exactly `len` (no doubling of the capacity: the vector stays in its class's bytes).
            v.reserve_exact(len - v.len());
            v.resize(len, 0.0);
        }
        // The vector came from `len`'s class (or is new and now `len` long): it goes back there.
        debug_assert_eq!(class(v.len()), class(len));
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
        POOL.with(|p| p.borrow_mut()[class(v.len())].push(v));
    }
}

thread_local! {
    /// `POOL` for f64 scratch (the showdown sweep's per-hand sums), by size class as `POOL`.
    static POOL64: RefCell<[Vec<Vec<f64>>; CLASSES]> = const { RefCell::new([const { Vec::new() }; CLASSES]) };
}

/// Scratch `[f64]` from `POOL64`; stale contents, as `Buf`.
struct Buf64(Vec<f64>, usize);

impl Buf64 {
    fn new(len: usize) -> Buf64 {
        // Kani (the unsafe gate's proofs, sweep.rs) cannot compile the thread-local pool: a plain vector there.
        #[cfg(kani)]
        return Buf64(vec![0.0; len], len);
        #[cfg_attr(kani, allow(unreachable_code))]
        let mut v = POOL64.with(|p| p.borrow_mut()[class(len)].pop()).unwrap_or_default();
        if v.len() < len {
            v.reserve_exact(len - v.len());
            v.resize(len, 0.0);
        }
        Buf64(v, len)
    }
}

impl Deref for Buf64 {
    type Target = [f64];
    fn deref(&self) -> &[f64] {
        &self.0[..self.1]
    }
}

impl DerefMut for Buf64 {
    fn deref_mut(&mut self) -> &mut [f64] {
        &mut self.0[..self.1]
    }
}

impl Drop for Buf64 {
    fn drop(&mut self) {
        let v = std::mem::take(&mut self.0);
        #[cfg(not(kani))]
        POOL64.with(|p| p.borrow_mut()[class(v.len())].push(v));
        #[cfg(kani)]
        drop(v);
    }
}

/// How terminals pay: chips (zero-sum, with rake) or a utility table (general-sum, e.g. ICM).
#[derive(Clone, Copy)]
pub(super) enum PayKind<'a> {
    /// Rake, and whether folds are raked.
    Chips(Rake, bool),
    Table(&'a TerminalTable),
}

impl<'a> PayKind<'a> {
    /// By the table where the game has one, else in chips.
    pub(super) fn of(table: Option<&'a TerminalTable>, rake: Rake, rake_folds: bool) -> PayKind<'a> {
        table.map_or(PayKind::Chips(rake, rake_folds), PayKind::Table)
    }
}

/// A `PayKind` and the board of the node being walked (a card mask: only the bunching weights,
/// `Tables::bunching`, read it).
#[derive(Clone, Copy)]
pub(super) struct Pay<'a> {
    pub kind: PayKind<'a>,
    pub board: u64,
}

impl<'a> Pay<'a> {
    pub(super) fn new(kind: PayKind<'a>, board: &[Card]) -> Pay<'a> {
        Pay { kind, board: board.iter().fold(0u64, |m, &c| m | 1 << c) }
    }

    /// The same pay below a dealt card.
    #[inline]
    fn deal(self, c: Card) -> Pay<'a> {
        Pay { board: self.board | 1 << c, ..self }
    }

    /// Value of `trav` when `folder` folds.
    #[inline]
    fn fold(self, trav: usize, folder: usize, pot: f64, invested: [f64; 2]) -> f64 {
        match self.kind {
            PayKind::Chips(rake, folds) => {
                if folder == trav {
                    -invested[trav]
                } else {
                    let paid = if folds { rake.taken(pot, invested) } else { 0.0 };
                    pot + invested[1 - trav] - paid
                }
            }
            PayKind::Table(t) => t.fold(trav, folder, pot, invested),
        }
    }

    /// Showdown coefficients of `trav`: value = `cw * W + cl * L + cm * matched` with W / L the
    /// opponent reach we beat / lose to and `matched` all compatible opponent reach.
    #[inline]
    fn showdown(self, trav: usize, pot: f64, invested: [f64; 2]) -> (f64, f64, f64) {
        match self.kind {
            PayKind::Chips(rake, _) => {
                let pot = pot - rake.taken(pot, invested);
                let a = pot / 2.0 + invested[trav];
                (a, -a, pot / 2.0)
            }
            PayKind::Table(t) => {
                let [w, l, tie] = t.showdown(trav, pot, invested);
                (w - tie, l - tie, tie)
            }
        }
    }
}

/// No hand has reach (reach is never negative; NaN does not count, as in the `f32::max` fold this was). Blocks of
/// comparisons: a float maximum is one serial chain of the whole row, and most rows show a reach in the first block.
#[inline]
pub(crate) fn no_reach(reach: &[f32]) -> bool {
    !reach.chunks(32).any(|c| c.iter().fold(false, |m, &r| m | (r > 0.0)))
}

/// `walk` at a node that is not `trav`'s decision and that the opponent does not reach (`reach_o` all 0; the
/// values, already written as 0 by the caller, stay 0). Returns whether the node is done; false sends a chance node
/// on through `walk`'s own deal (each card's subtree walked the same way).
///
/// Vanilla CFR, and DCFR on top of it, update every decision of the traverser on every iteration: the regrets are
/// discounted and the strategy sums get the traverser's own reach times its current strategy, whatever the
/// opponent's reach. Skipping the subtree (as `walk` did until 2026-12-23) left the strategy sums of the
/// traverser's decisions below an opponent action the opponent had stopped taking at 0 (their average strategy
/// uniform: folding half of a hand's range to a 45-chip all-in into a 1925-chip pot) or stale; the other player's
/// best response steered there, and the solve stalled at several % of the pot
/// (results/b200_stall_2026-12-23: 3bp100_co_btn_t84r with IP's flop bets b80 and b200, IP's best-response gain flat
/// at 23 chips from iteration 100 to 400; with the full menu, 17 chips from 50 to 1500).
///
/// Without our own reach either, nothing below changes what any reader sees (the regret discounts leave the regret
/// match as it is and the strategy-sum discount scales each row), so the subtree is still skipped.
fn zero_opponent(g: &Tables, node: &mut Node, trav: usize, reach_t: &[f32], reach_o: &[f32], d: Discount, pay: Pay<'_>) -> bool {
    if no_reach(reach_t) {
        return true;
    }
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => true,
        Node::Chance(_) => false,
        Node::Action(a) => {
            // The opponent's decision: its reach after every action is still 0 (its strategy times 0), so its
            // regret match is not needed; only our decisions below learn.
            let nt = g.hands[trav].len();
            let one = |child: &mut Node| {
                let mut row = Buf::new(nt);
                walk_nodes(g, child, trav, reach_t, reach_o, d, pay, &mut row);
            };
            if a.board.len() < crate::kernel::split_below() && a.children.len() > 1 {
                a.children.par_iter_mut().for_each(one);
            } else {
                a.children.iter_mut().for_each(one);
            }
            true
        }
    }
}

/// Values of `trav` at `node` into `out` (one entry per `trav` hand), updating `trav`'s regrets
/// and strategy sums on the way. River subtrees go through `river::walk` (the same bits).
#[allow(clippy::too_many_arguments)]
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
    if river_in_phases(g, node) && !no_reach(reach_o) && river::fits(node) {
        return river::walk(g, node, trav, reach_t, reach_o, d, pay, out);
    }
    walk_nodes(g, node, trav, reach_t, reach_o, d, pay, out)
}

/// Whether a walk takes `node` as a whole river subtree (`river.rs`) if the opponent reaches it and it is not too large
/// (`river::fits`; else the walk goes node by node and asks again at each child): a river decision, no bunching weights (they
/// weigh pairs per board), no split of river nodes across threads (`kernel::set_split_below(6)`), and the phases on
/// (`kernel::phases`, the default).
#[inline]
fn river_in_phases(g: &Tables, node: &Node) -> bool {
    matches!(node, Node::Action(a) if a.board.len() == 5) && g.bunching.is_none() && crate::kernel::split_below() <= 5 && crate::kernel::phases()
}

/// `walk` at one node, its children through `walk`: every street but the river, and river nodes `river_in_phases` does
/// not take.
#[allow(clippy::too_many_arguments)]
fn walk_nodes(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    d: Discount,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    // Anything but our own decision is worth 0 without opponent reach. Our decisions below it still
    // learn: DCFR discounts their regrets and adds our own reach to their strategy sums whatever the
    // opponent's reach (`zero_opponent`).
    let pruned = !matches!(node, Node::Action(a) if a.player == trav);
    if pruned && no_reach(reach_o) {
        out.fill(0.0);
        if zero_opponent(g, node, trav, reach_t, reach_o, d, pay) {
            return;
        }
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            fold_terminal(g, trav, reach_o, pay.fold(trav, *folder, *pot, *invested), pay.board, out)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let (cw, cl, cm) = pay.showdown(trav, *pot, *invested);
            showdown_terminal(g, table, trav, reach_o, (cw, cl, cm), pay.board, out)
        }
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let k = ch.cards.len();
            let mut cfv = Buf::new(k * n);
            let reps = iso_reps(g, &ch.board, &ch.cards);
            // Every chance node is before the river. Shared river subtrees (compact storage) are walked as instances
            // (`crate::rivers`); one the walk would not enter (no opponent reach, not our decision) is not built.
            ch.par_children_mut(cfv.chunks_mut(n).collect(), |i, c, child, row| {
                if reps.as_ref().is_some_and(|r| r[i].is_some()) {
                    return;
                }
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                if child.first_player() != Some(trav) && no_reach(&ro) && no_reach(&rt) {
                    row.fill(0.0);
                } else {
                    child.with(|child| walk(g, child, trav, &rt, &ro, d, pay.deal(c), row));
                }
                for &h in &g.card_hands[trav][c as usize] {
                    row[h as usize] = 0.0;
                }
            });
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref(), &ch.mirrors, &Own::NONE);
            let w = ch.weight;
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * w) as f32;
            }
        }
        Node::Action(a) => {
            let n = g.hands[a.player].len();
            let nt = out.len();
            let n_act = a.actions.len();
            let p = a.player;
            let par = a.board.len() < crate::kernel::split_below();
            let mut down = action_down(g, a, trav, reach_t, reach_o);
            let mut cfv = Buf::new(n_act * nt);
            let pair = if p == trav { fold_call(g, &a.children, trav) } else { None };
            let run = |(i, (row, (child, r))): (usize, (&mut [f32], (&mut Node, &[f32])))| {
                if pair.is_some_and(|(f, s)| i == f || i == s) {
                    return;
                }
                if p == trav {
                    walk(g, child, trav, r, reach_o, d, pay, row)
                } else {
                    walk(g, child, trav, reach_t, r, d, pay, row)
                }
            };
            if par && n_act > 1 {
                cfv.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut().zip(down.reach.par_chunks(n)))
                    .enumerate()
                    .for_each(run);
            } else {
                cfv.chunks_mut(nt)
                    .zip(a.children.iter_mut().zip(down.reach.chunks(n)))
                    .enumerate()
                    .for_each(run);
            }
            if let Some(fs) = pair {
                fold_call_rows(g, &a.children, fs, trav, reach_o, pay, &mut cfv, nt);
            }
            let Down { strat, unpacked, reach } = &mut down;
            action_up(g, a, trav, reach_o, d, pay, (strat, unpacked.as_deref_mut(), reach), &mut cfv, out);
        }
    }
}

/// What a decision passes down in the fast walk: the acting player's current strategy (regret
/// match, locked rows replaced), the regrets decoded from 16-bit storage (if packed), and the
/// acting player's reach after each action (`strategy x reach`, action-major).
struct Down {
    strat: Buf,
    unpacked: Option<Buf>,
    reach: Buf,
}

/// The first half of `walk` at a decision (before the children).
fn action_down(g: &Tables, a: &crate::tree::ActionNode, trav: usize, reach_t: &[f32], reach_o: &[f32]) -> Down {
    let p = a.player;
    let n_act = a.actions.len();
    let n = g.hands[p].len();
    let mut strat = Buf::new(n_act * n);
    let mut unpacked = a.packed.is_some().then(|| Buf::new(n_act * n));
    let mut reach = Buf::new(n_act * n);
    // Reach of the acting player after each action.
    let base = if p == trav { reach_t } else { reach_o };
    action_down_into(a, n, base, unpacked.as_deref_mut(), &mut strat, &mut reach);
    Down { strat, unpacked, reach }
}

/// `action_down` into the caller's rows: the strategy of `a`'s player (`n` hands), its reach `base` times the strategy
/// and, from packed storage, the decoded regrets (`unpacked`, given exactly when `a.packed` is).
fn action_down_into(a: &crate::tree::ActionNode, n: usize, base: &[f32], mut unpacked: Option<&mut [f32]>, strat: &mut [f32], reach: &mut [f32]) {
    // 16-bit storage (`Game::set_compression`): decode the regrets first.
    if let Some(pk) = a.packed.as_ref() {
        pk.load_regrets(unpacked.as_deref_mut().expect("a row for the decoded regrets"));
    }
    regret_match_into(unpacked.as_deref().unwrap_or(&a.regrets[..]), n, strat);
    // Locked hands play their locked rows.
    if let Some(l) = a.strategy_lock() {
        for (srow, lrow) in strat.chunks_exact_mut(n).zip(l.strategy.chunks_exact(n)) {
            for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(&l.mask) {
                if m {
                    *s = x;
                }
            }
        }
    }
    // One pass (strategy x reach), not a copy and then a multiply: the same products.
    for (row, srow) in reach.chunks_exact_mut(n).zip(strat.chunks_exact(n)) {
        for ((r, &x), &b) in row.iter_mut().zip(srow).zip(base) {
            *r = x * b;
        }
    }
}

/// The value of a traverser's decision: the strategy-weighted sum of the action rows.
fn played_value(cfv: &[f32], strat: &[f32], out: &mut [f32]) {
    let n = out.len();
    for ((o, &c), &s) in out.iter_mut().zip(&cfv[..n]).zip(&strat[..n]) {
        *o = c * s;
    }
    for (crow, srow) in cfv[n..].chunks_exact(n).zip(strat[n..].chunks_exact(n)) {
        for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
            *o += c * s;
        }
    }
}

/// The sum of the action rows `cfv` into `out` (the opponent's decision).
fn sum_rows(cfv: &[f32], out: &mut [f32]) {
    let nt = out.len();
    out.copy_from_slice(&cfv[..nt]);
    for row in cfv[nt..].chunks_exact(nt) {
        for (o, &c) in out.iter_mut().zip(row) {
            *o += c;
        }
    }
}

/// `Down`'s rows as `action_up` takes them: strategy, decoded regrets, reaches.
type DownRows<'a> = (&'a [f32], Option<&'a mut [f32]>, &'a [f32]);

/// Incentives (Pio's `set_incentives_node`; theta's least-exploitable frequency fit): each action's value (the rows of `cfv`)
/// gains incentive x the hand's matchup, before the regret update. The readers (EVs, best responses) never see them. Every
/// walk that updates regrets calls this at the traverser's decisions, or its solve goes on as if there were none
/// (until 2026-12-26 only `walk` did: not the other variants, the last iterate, nor a trusted read's hero and free player).
#[inline]
pub(super) fn add_incentives(g: &Tables, a: &crate::tree::ActionNode, trav: usize, reach_o: &[f32], board: u64, cfv: &mut [f32]) {
    if let Some(inc) = a.incentives() {
        add_bonus(g, inc, trav, reach_o, board, cfv);
    }
}

#[cold]
fn add_bonus(g: &Tables, inc: &[f32], trav: usize, reach_o: &[f32], board: u64, cfv: &mut [f32]) {
    let n = g.hands[trav].len();
    if inc.len() * n != cfv.len() || inc.iter().all(|&x| x == 0.0) {
        return;
    }
    let mut m = Buf::new(n);
    fold_terminal(g, trav, reach_o, 1.0, board, &mut m);
    for (row, &b) in cfv.chunks_exact_mut(n).zip(inc) {
        if b != 0.0 {
            for (c, &x) in row.iter_mut().zip(m.iter()) {
                *c += b * x;
            }
        }
    }
}

/// The second half of `walk` at a decision: the node value into `out` from the children's
/// values `cfv` (rows of `out.len()`), and at the traverser's own decision the regret and
/// strategy-sum updates.
#[allow(clippy::too_many_arguments)]
fn action_up(g: &Tables, a: &mut crate::tree::ActionNode, trav: usize, reach_o: &[f32], d: Discount, pay: Pay<'_>, down: DownRows<'_>, cfv: &mut [f32], out: &mut [f32]) {
    let p = a.player;
    let n_act = a.actions.len();
    let n = g.hands[p].len();
    let (strat, mut unpacked, reach) = down;
    if p == trav {
        add_incentives(g, a, trav, reach_o, pay.board, cfv);
        played_value(cfv, strat, out);
        // A locked node keeps the regret-match it had. Children still see that
        // strategy, and the opponent's reach still flows through it.
        if !a.locked {
            let (pos, neg) = (d.pos, d.neg);
            let regrets: &mut [f32] = match unpacked.as_deref_mut() {
                Some(b) => b,
                None => &mut a.regrets,
            };
            // Hands that do not learn: a `lock_strategy` mask, else the frozen hands
            // (theta-pio's `combo_lock_node`: a frozen hand keeps playing its regret match).
            let mask = crate::tree::learn_mask(&a.extra);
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
                pk.store_regrets(unpacked.as_deref().unwrap(), n);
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
        sum_rows(cfv, out);
    }
}

/// What a measuring walk (`br_walk`) values, and what it found.
#[derive(Clone, Copy)]
pub(super) struct Measure<'a> {
    /// The average strategy of the traverser, or (`false`) his best response.
    pub avg: bool,
    /// Counts the left-out cards walked on their own (`twins::left_out`).
    pub apart: &'a std::sync::atomic::AtomicU64,
}

/// Best-response values of `trav` against the opponent's average strategy (`Mode::BestResponse`
/// of `values`, in f32 with this file's terminals and parallel split). Exact on a reduced tree whether or not suit
/// twins play alike (`twins::left_out`).
/// River subtrees go through `river::br_walk` (the same bits).
pub(super) fn br_walk(g: &Tables, node: &Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, how: Measure<'_>, out: &mut [f32]) {
    if river_in_phases(g, node) && !no_reach(reach_o) && river::fits(node) {
        return river::br_walk(g, node, trav, reach_o, pay, how.avg, out);
    }
    br_nodes(g, node, trav, reach_o, pay, how, out)
}

/// `br_walk` at one node (as `walk_nodes`).
fn br_nodes(g: &Tables, node: &Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, how: Measure<'_>, out: &mut [f32]) {
    // Anything but our own decision is worth 0 without opponent reach (our decisions still
    // discount their regrets).
    let pruned = !matches!(node, Node::Action(a) if a.player == trav);
    if pruned && no_reach(reach_o) {
        out.fill(0.0);
        return;
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            fold_terminal(g, trav, reach_o, pay.fold(trav, *folder, *pot, *invested), pay.board, out)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let (cw, cl, cm) = pay.showdown(trav, *pot, *invested);
            showdown_terminal(g, table, trav, reach_o, (cw, cl, cm), pay.board, out)
        }
        Node::Chance(ch) => {
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            let reps = iso_reps(g, &ch.board, &ch.cards);
            // Shared river subtrees as instances (`crate::rivers`), not built where the walk would not enter.
            let one = |c: Card, child: crate::rivers::Child<'_>, reach_o: &[f32], row: &mut [f32]| {
                let mut ro = Buf::copy_of(reach_o);
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                if child.first_player() != Some(trav) && no_reach(&ro) {
                    row.fill(0.0);
                } else {
                    child.with(|child| br_walk(g, child, trav, &ro, pay.deal(c), how, row));
                }
                for &h in &g.card_hands[trav][c as usize] {
                    row[h as usize] = 0.0;
                }
            };
            ch.par_children(cfv.chunks_mut(n).collect(), |i, c, child, row| {
                if !reps.as_ref().is_some_and(|r| r[i].is_some()) {
                    one(c, child, reach_o, row)
                }
            });
            // The left-out cards in `chance_sum`'s order: those the walk skips, then those not in the tree.
            let skipped = reps.iter().flatten().zip(ch.cards.iter()).filter_map(|(r, &card)| r.map(|(rep, pair)| Mirror { card, rep, pair: pair as u8 }));
            let own = left_out(&[reach_o], |_, k| opponent_swap(g, trav, k), skipped.chain(ch.mirrors.iter().copied()), how.apart, |m, r| {
                let mut row = Buf::new(n);
                one(ch.cards[m.rep], ch.child(m.rep), &r[0], &mut row);
                row
            });
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref(), &ch.mirrors, &own);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below() && a.children.len() > 1;
            let mut cfv = Buf::new(a.children.len() * nt);
            if p == trav {
                let pair = fold_call(g, &a.children, trav);
                let run = |(i, (row, child)): (usize, (&mut [f32], &Node))| {
                    if !pair.is_some_and(|(f, s)| i == f || i == s) {
                        br_walk(g, child, trav, reach_o, pay, how, row)
                    }
                };
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter()).enumerate().for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter()).enumerate().for_each(run);
                }
                if let Some(fs) = pair {
                    fold_call_rows(g, &a.children, fs, trav, reach_o, pay, &mut cfv, nt);
                }
                br_own(a, how.avg, &cfv, out);
            } else {
                let mut reach = Buf::new(a.actions.len() * n);
                br_reach(a, n, reach_o, &mut reach);
                let run = |(row, (child, r)): (&mut [f32], (&Node, &[f32]))| br_walk(g, child, trav, r, pay, how, row);
                if par {
                    cfv.par_chunks_mut(nt).zip(a.children.par_iter().zip(reach.par_chunks(n))).for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(a.children.iter().zip(reach.chunks(n))).for_each(run);
                }
                sum_rows(&cfv, out);
            }
        }
    }
}

/// `br_walk` at the opponent's decision: its reach after each action, the average strategy times `reach_o`.
fn br_reach(a: &crate::tree::ActionNode, n: usize, reach_o: &[f32], reach: &mut [f32]) {
    average_of(a, n, reach);
    for row in reach.chunks_exact_mut(n) {
        for (r, &b) in row.iter_mut().zip(reach_o) {
            *r *= b;
        }
    }
}

/// `br_walk` at the traverser's decision: the action rows `cfv` weighted by the average strategy (`avg`), or the
/// best action's value per hand.
fn br_own(a: &crate::tree::ActionNode, avg: bool, cfv: &[f32], out: &mut [f32]) {
    let n = out.len();
    if avg {
        let mut st = Buf::new(a.actions.len() * n);
        average_of(a, n, &mut st);
        out.fill(0.0);
        for (crow, srow) in cfv.chunks_exact(n).zip(st.chunks_exact(n)) {
            for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                *o += c * s;
            }
        }
        return;
    }
    out.copy_from_slice(&cfv[..n]);
    for row in cfv[n..].chunks_exact(n) {
        for (o, &c) in out.iter_mut().zip(row) {
            *o = theta_runtime::gains::max32(*o, c);
        }
    }
    // A best response cannot deviate where the strategy is locked: Pio's locks (`lock_node`, `combo_lock_node`), whose
    // hands play the average, then a strategy lock. (Until 2026-12-26 the first took the best action here: 24.0 chips
    // to be won where 0.81 were.)
    if let Some(held) = a.plays_its_rows() {
        let mut st = Buf::new(a.actions.len() * n);
        average_of(a, n, &mut st);
        for h in (0..n).filter(|&h| held(h)) {
            out[h] = (0..a.children.len()).map(|i| cfv[i * n + h] * st[i * n + h]).sum();
        }
    }
    if let Some(l) = a.strategy_lock() {
        for h in 0..n {
            if l.mask[h] {
                out[h] = (0..a.children.len()).map(|i| cfv[i * n + h] * l.strategy[i * n + h]).sum();
            }
        }
    }
}

/// At a decision of the traverser: a child where the traverser folds and a showdown child
/// (calling), which share the opponent's reach, so one showdown sweep gives both rows
/// (`fold_call_rows`). Not with bunching (its terminals weigh pairs per board).
pub(super) fn fold_call(g: &Tables, children: &[Node], trav: usize) -> Option<(usize, usize)> {
    if g.bunching.is_some() {
        return None;
    }
    let f = children.iter().position(|c| matches!(c, Node::Fold { folder, .. } if *folder == trav))?;
    let s = children.iter().position(|c| matches!(c, Node::Showdown { .. }))?;
    Some((f, s))
}

/// The rows of `fold_call`'s two children in `cfv` (rows of `nt`), from one sweep.
#[allow(clippy::too_many_arguments)]
pub(super) fn fold_call_rows(g: &Tables, children: &[Node], (f, s): (usize, usize), trav: usize, reach_o: &[f32], pay: Pay<'_>, cfv: &mut [f32], nt: usize) {
    let (Node::Fold { folder, pot, invested, .. }, Node::Showdown { pot: sp, invested: si, table, .. }) = (&children[f], &children[s]) else {
        unreachable!("fold_call gives a fold and a showdown")
    };
    let u = pay.fold(trav, *folder, *pot, *invested);
    let (cw, cl, cm) = pay.showdown(trav, *sp, *si);
    let (frow, srow) = if f < s {
        let (lo, hi) = cfv.split_at_mut(s * nt);
        (&mut lo[f * nt..(f + 1) * nt], &mut hi[..nt])
    } else {
        let (lo, hi) = cfv.split_at_mut(f * nt);
        (&mut hi[..nt], &mut lo[s * nt..(s + 1) * nt])
    };
    showdown_into(g, table, trav, reach_o, cw, cl, cm, srow, Some((u, frow)));
}

/// `average_into` of a node's strategy sums, f32 or 16-bit.
pub(super) fn average_of(a: &crate::tree::ActionNode, n: usize, out: &mut [f32]) {
    match a.packed.as_deref() {
        Some(pk) => {
            let mut ss = Buf::new(out.len());
            pk.load_strat(&mut ss);
            average_into(&ss, n, out);
            a.play_locked(out);
        }
        // Low-memory mode (`KernelOptions::last_iterate`): no sums, the current strategy.
        None if a.strat_sum.is_empty() && !a.regrets.is_empty() => {
            regret_match_into(&a.regrets, n, out);
            a.play_locked(out);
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

pub(super) use crate::tree::{swap_suits, SUIT_PAIRS};

/// `Tables::suit_perm` of one player: one entry per `SUIT_PAIRS`, then the identity (`tree::IDENTITY_PAIR`).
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
        .chain(std::iter::once(Some((0..hands.len() as u32).collect())))
        .collect()
}

/// For each card of a chance node: `Some((child index of its representative, suit pair))` when
/// fast isomorphism skips it, or `None` for a walked card. `None` overall when nothing is skipped.
fn iso_reps(g: &Tables, board: &[Card], cards: &[Card]) -> Option<Vec<Option<(usize, usize)>>> {
    if !g.fast_iso {
        return None;
    }
    let reps = crate::tree::iso_mirrors(&board[g.root_cards..], cards, &g.sym);
    reps.iter().any(|r| r.is_some()).then(|| reps.into_iter().map(|r| r.map(|(j, p)| (j, p as usize))).collect())
}

/// The swap table of `trav`'s opponent for a suit pair a reduced tree uses.
pub(super) fn opponent_swap(g: &Tables, trav: usize, pair: u8) -> &[u32] {
    g.suit_perm[1 - trav][pair as usize].as_ref().expect("mirror of an asymmetric range")
}

/// Sum of a chance node's child rows (f64), a skipped card taking its twin's row permuted, and
/// each card left out of the tree (`mirrors`) its representative's row permuted. `own`: the left-out cards (the skipped, then the
/// mirrors) with rows of their own, permuted alike (`twins::left_out`; a solving walk has none).
fn chance_sum(
    g: &Tables,
    trav: usize,
    cfv: &[f32],
    n: usize,
    reps: Option<&[Option<(usize, usize)>]>,
    mirrors: &[Mirror],
    own: &Own<Buf>,
) -> Vec<f64> {
    let mut sum = vec![0.0f64; n];
    chance_sum_into(g, trav, |i| &cfv[i * n..(i + 1) * n], cfv.len() / n, reps, mirrors, |i| own.row(i).map(|r| &r[..]), &mut sum);
    sum
}

/// `chance_sum` into `sum` (overwritten), the child rows given by `row(i)` for `i < rows`, the left-out cards' own by `own(i)`.
#[allow(clippy::too_many_arguments)]
fn chance_sum_into<'r>(
    g: &Tables,
    trav: usize,
    row: impl Fn(usize) -> &'r [f32],
    rows: usize,
    reps: Option<&[Option<(usize, usize)>]>,
    mirrors: &[Mirror],
    own: impl Fn(usize) -> Option<&'r [f32]>,
    sum: &mut [f64],
) {
    sum.fill(0.0);
    let mut left = 0;
    for i in 0..rows {
        match reps.and_then(|r| r[i]) {
            None => {
                for (s, &v) in sum.iter_mut().zip(row(i)) {
                    *s += v as f64;
                }
            }
            Some((j, pair)) => {
                let twin = own(left).unwrap_or_else(|| row(j));
                left += 1;
                let perm = g.suit_perm[trav][pair].as_ref().unwrap();
                for (s, &q) in sum.iter_mut().zip(perm) {
                    *s += twin[q as usize] as f64;
                }
            }
        }
    }
    for (i, m) in mirrors.iter().enumerate() {
        let twin = own(left + i).unwrap_or_else(|| row(m.rep));
        let perm = g.suit_perm[trav][m.pair as usize].as_ref().expect("mirror of an asymmetric range");
        for (s, &q) in sum.iter_mut().zip(perm) {
            *s += twin[q as usize] as f64;
        }
    }
}

/// A card relabelling from a full tree's frame to a reduced tree's frame (`expand`), and the
/// hand permutation it induces per player (full-tree hand -> reduced-tree hand).
pub(crate) struct Frame {
    pub(crate) cards: [Card; 52],
    pub(crate) perm: [Vec<u32>; 2],
}

/// For walks of two trees of one spot together: which of the children built at `c`, a deal of the more reduced tree,
/// stands for `card` of the other tree, whose cards and hands are `c`'s through `frame` (`None`: the same). The
/// child's index, and the frame below it where a suit swap changes it (`None`: as above; a dead-card river's mirror
/// swaps nothing). `None`: the card cannot come at `c`. `g`: the reduced tree's tables.
pub(crate) fn twin_child(
    g: &Tables,
    c: &crate::tree::ChanceNode,
    card: Card,
    frame: Option<&Frame>,
) -> Option<(usize, Option<Frame>)> {
    let x = frame.map_or(card, |f| f.cards[card as usize]);
    if let Some(i) = c.cards.iter().position(|&y| y == x) {
        return Some((i, None));
    }
    let m = c.mirrors.iter().find(|m| m.card == x)?;
    let swaps = m.pair != crate::tree::IDENTITY_PAIR;
    Some((m.rep, swaps.then(|| Frame::then_swap(g, frame, m.pair))))
}

impl Frame {
    /// This frame followed by the swap of `SUIT_PAIRS[pair]` (none for `tree::IDENTITY_PAIR`).
    fn then_swap(g: &Tables, prev: Option<&Frame>, pair: u8) -> Frame {
        let sp = crate::tree::pair_suits(pair);
        let mut cards = [0u8; 52];
        for c in 0..52u8 {
            let x = prev.map_or(c, |f| f.cards[c as usize]);
            cards[c as usize] = swap_suits(x, sp);
        }
        let perm = [0, 1].map(|p| {
            let mut lookup = vec![u32::MAX; crate::cards::NUM_COMBOS];
            for (i, &(a, b)) in g.hands[p].iter().enumerate() {
                lookup[crate::cards::combo_index(a, b)] = i as u32;
            }
            g.hands[p]
                .iter()
                .map(|&(a, b)| {
                    let j = lookup[crate::cards::combo_index(cards[a as usize], cards[b as usize])];
                    assert!(j != u32::MAX, "suit isomorphism of an asymmetric range");
                    j
                })
                .collect()
        });
        Frame { cards, perm }
    }
}

/// `Game::expand_isomorphic`: copy (for a card left out of `src`, with the suits swapped) the
/// regrets and strategy sums of the reduced tree `src` into the full tree `dst` built from the
/// same settings. Copied into `dst`'s own rows, so the full tree keeps its arena layout and the
/// reduced tree's arenas are freed with it.
pub(super) fn expand(g: &Tables, src: &mut Node, dst: &mut Node) {
    match (src, dst) {
        (Node::Action(s), Node::Action(d)) => {
            d.regrets.assign(&s.regrets);
            d.strat_sum.assign(&s.strat_sum);
            match (s.packed.as_deref(), d.packed.as_deref_mut()) {
                (Some(ps), Some(pd)) => {
                    pd.regrets.assign(&ps.regrets);
                    pd.strat.assign(&ps.strat);
                    pd.regret_scale = ps.regret_scale;
                    pd.strat_scale = ps.strat_scale;
                }
                _ => d.packed = s.packed.take(),
            }
            d.locked = s.locked;
            d.extra = s.extra.take();
            s.children.par_iter_mut().zip(d.children.par_iter_mut()).for_each(|(sc, dc)| expand(g, sc, dc));
        }
        (Node::Chance(s), Node::Chance(d)) => {
            let s = &mut **s;
            let d = &mut **d;
            // Mirrored cards (suits swapped), then the built ones.
            {
                let s: &crate::tree::ChanceNode = s;
                let dcards = d.cards.clone();
                d.children_mut().par_iter_mut().zip(dcards.par_iter()).for_each(|(dc, &card)| {
                    if let Some(m) = s.mirrors.iter().find(|m| m.card == card) {
                        let f = Frame::then_swap(g, None, m.pair);
                        copy_framed(g, &s.children()[m.rep], dc, &f);
                    }
                });
            }
            let dcards = d.cards.clone();
            let mut slots: Vec<Option<&mut Node>> = d.children_mut().iter_mut().map(Some).collect();
            let mut pairs: Vec<(&mut Node, &mut Node)> = vec![];
            let scards = s.cards.clone();
            for (sc, &card) in s.children_mut().iter_mut().zip(&scards) {
                let k = dcards.iter().position(|&x| x == card).expect("built card missing from the full tree");
                pairs.push((sc, slots[k].take().unwrap()));
            }
            pairs.into_par_iter().for_each(|(sc, dc)| expand(g, sc, dc));
        }
        _ => {}
    }
}

/// Copy `src` (reduced tree, its own frame) into `dst` (full tree) where `f` maps `dst`'s cards
/// to `src`'s.
fn copy_framed(g: &Tables, src: &Node, dst: &mut Node, f: &Frame) {
    match (src, dst) {
        (Node::Action(s), Node::Action(d)) => {
            let perm = &f.perm[s.player];
            let n = perm.len();
            fn rows<T: Copy>(from: &[T], to: &mut [T], perm: &[u32], n: usize) {
                for (frow, trow) in from.chunks_exact(n).zip(to.chunks_exact_mut(n)) {
                    for (t, &q) in trow.iter_mut().zip(perm) {
                        *t = frow[q as usize];
                    }
                }
            }
            rows(&s.regrets, &mut d.regrets, perm, n);
            // Storage compact_avg: `dst` is built as a compact tree, whose f32 decisions have no sums (the rows come with
            // the copy, as in `expand` and `permute_packed_sums`).
            if d.strat_sum.len() != s.strat_sum.len() {
                d.strat_sum = crate::arena::Row::zeros(s.strat_sum.len());
            }
            rows(&s.strat_sum, &mut d.strat_sum, perm, n);
            if let (Some(ps), Some(pd)) = (s.packed.as_deref(), d.packed.as_deref_mut()) {
                if ps.is_fp8() {
                    // Two codes per word: permute the codes, not the words.
                    let from = ps.fp8_codes();
                    let mut to = vec![0u8; from.len()];
                    rows(&from, &mut to, perm, n);
                    pd.set_fp8_codes(&to, ps.regret_scale);
                } else {
                    rows(&ps.regrets, &mut pd.regrets, perm, n);
                }
                permute_packed_sums(ps, pd, perm, n);
                pd.regret_scale = ps.regret_scale;
                pd.strat_scale = ps.strat_scale;
            }
            d.locked = s.locked;
            d.extra = s.extra.as_deref().map(|e| Box::new(super::symmetry::in_frame(e, perm)));
            for (sc, dc) in s.children.iter().zip(d.children.iter_mut()) {
                copy_framed(g, sc, dc, f);
            }
        }
        (Node::Chance(s), Node::Chance(d)) => {
            let d = &mut **d;
            let dcards = d.cards.clone();
            for (dc, &card) in d.children_mut().iter_mut().zip(&dcards) {
                if let Some((k, below)) = twin_child(g, s, card, Some(f)) {
                    copy_framed(g, &s.children()[k], dc, below.as_ref().unwrap_or(f));
                }
            }
        }
        _ => {}
    }
}

/// A packed body's strategy sums into `pd` with the hands permuted (`perm`, rows of `n`). An 8-bit body's sums
/// (`Packed::has_sums8`, storage compact_avg) end in two words of scale, copied as they are; a body without them (a
/// full tree built for `expand`) gets the rows first, so the copy is not dropped and the copied nodes read their
/// average, not their last iterate.
fn permute_packed_sums(ps: &crate::tree::Packed, pd: &mut crate::tree::Packed, perm: &[u32], n: usize) {
    if pd.strat.len() != ps.strat.len() {
        pd.strat = crate::arena::Row::zeros(ps.strat.len());
    }
    let body = ps.entries().min(ps.strat.len());
    for (frow, trow) in ps.strat[..body].chunks_exact(n).zip(pd.strat[..body].chunks_exact_mut(n)) {
        for (t, &q) in trow.iter_mut().zip(perm) {
            *t = frow[q as usize];
        }
    }
    pd.strat[body..].copy_from_slice(&ps.strat[body..]);
}

/// `Game::sync_isomorphic`.
pub(super) fn sync_isomorphic(g: &Tables, node: &mut Node) {
    match node {
        Node::Action(a) => a.children.iter_mut().for_each(|c| sync_isomorphic(g, c)),
        Node::Chance(ch) => {
            ch.children_mut().par_iter_mut().for_each(|c| sync_isomorphic(g, c));
            if let Some(reps) = iso_reps(g, &ch.board, &ch.cards) {
                for (i, r) in reps.iter().enumerate() {
                    if let Some((j, pair)) = *r {
                        let (src, dst) = if j < i {
                            let (lo, hi) = ch.children_mut().split_at_mut(i);
                            (&lo[j], &mut hi[0])
                        } else {
                            let (lo, hi) = ch.children_mut().split_at_mut(j);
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
                if ps.is_fp8() {
                    // Two codes per word: permute the codes, not the words.
                    let from = ps.fp8_codes();
                    let mut to = vec![0u8; from.len()];
                    for (frow, trow) in from.chunks_exact(n).zip(to.chunks_exact_mut(n)) {
                        for (t, &q) in trow.iter_mut().zip(perm) {
                            *t = frow[q as usize];
                        }
                    }
                    pd.set_fp8_codes(&to, ps.regret_scale);
                } else {
                    for (frow, trow) in ps.regrets.chunks_exact(n).zip(pd.regrets.chunks_exact_mut(n)) {
                        for (t, &q) in trow.iter_mut().zip(perm) {
                            *t = frow[q as usize];
                        }
                    }
                }
                permute_packed_sums(ps, pd, perm, n);
                pd.regret_scale = ps.regret_scale;
                pd.strat_scale = ps.strat_scale;
            }
            for (sc, dc) in s.children.iter().zip(d.children.iter_mut()) {
                copy_swapped(g, sc, dc, pair);
            }
        }
        (Node::Chance(s), Node::Chance(d)) => {
            let d = &mut **d;
            let sp = SUIT_PAIRS[pair];
            let dcards = d.cards.clone();
            for (dc, &card) in d.children_mut().iter_mut().zip(&dcards) {
                let twin = swap_suits(card, sp);
                if let Some(k) = s.cards.iter().position(|&x| x == twin) {
                    copy_swapped(g, &s.children()[k], dc, pair);
                }
            }
        }
        _ => {}
    }
}

/// Regret matching of action-major `regrets` (rows of `n`) into `out`; a hand whose positive
/// regrets sum to zero plays uniformly. Two passes over `regrets` (denominators, then the rows:
/// `simd::regret_match_fused`, same bits as the three-pass loop it replaced and 1-5 % faster;
/// hand-written NEON was not faster: results/kernel_2026-12-14.md).
#[inline(never)]
pub(super) fn regret_match_into(regrets: &[f32], n: usize, out: &mut [f32]) {
    let mut denom = Buf::new(n);
    crate::simd::regret_match_fused(regrets, n, &mut denom, out);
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

/// A fold terminal: `fold_into`, or with the bunching weights of `board` (`Tables::bunching`).
#[inline]
pub(super) fn fold_terminal(g: &Tables, trav: usize, reach_o: &[f32], u: f64, board: u64, out: &mut [f32]) {
    let Some(w) = g.bunching.as_deref().map(|b| b.at(board)) else {
        return fold_into(g, trav, reach_o, u, out);
    };
    match w.marginal() {
        Some((rb, q)) => {
            fold_into(g, trav, &marginal_reach(reach_o, &q[1 - trav]), u, out);
            marginal_scale(out, rb, &q[trav]);
        }
        None => crate::bunching::fold_into(&g.hands, &g.same, w, trav, reach_o, u, out),
    }
}

/// A showdown terminal: `showdown_into`, or with the bunching weights of `board`.
#[inline]
pub(super) fn showdown_terminal(g: &Tables, t: &Showdown, trav: usize, reach_o: &[f32], (cw, cl, cm): (f64, f64, f64), board: u64, out: &mut [f32]) {
    let Some(w) = g.bunching.as_deref().map(|b| b.at(board)) else {
        return showdown_into(g, t, trav, reach_o, cw, cl, cm, out, None);
    };
    match w.marginal() {
        Some((rb, q)) => {
            showdown_into(g, t, trav, &marginal_reach(reach_o, &q[1 - trav]), cw, cl, cm, out, None);
            marginal_scale(out, rb, &q[trav]);
        }
        None => crate::bunching::showdown_into(&g.hands, &g.same, w, t, trav, reach_o, cw, cl, cm, out),
    }
}

/// Bunching, `Marginal` weights: the opponent's reach times its hands' weights.
fn marginal_reach(reach_o: &[f32], q: &[f32]) -> Buf {
    let mut ro = Buf::copy_of(reach_o);
    for (r, &w) in ro.iter_mut().zip(q) {
        *r *= w;
    }
    ro
}

/// Bunching, `Marginal` weights: our values times the board's and our hands' weights.
fn marginal_scale(out: &mut [f32], rb: f64, q: &[f32]) {
    for (o, &w) in out.iter_mut().zip(q) {
        *o = (*o as f64 * rb * w as f64) as f32;
    }
}

/// Banks of fold accumulators (`fold_into`): 4 measured fastest (results/pf_perf_2026-12-15).
const FOLD_BANKS: usize = 4;

/// `u` times the opponent reach that shares no card with each of our hands. The opponent's
/// hands add into `FOLD_BANKS` banks of sums (hand `j` into bank `j % FOLD_BANKS`), so
/// consecutive hands sharing a card (the hand list is sorted by its higher card) do not wait on
/// each other's store; no branch on zero reach (adding +0 changes nothing). f64 throughout.
#[inline(never)]
fn fold_into(g: &Tables, trav: usize, reach_o: &[f32], u: f64, out: &mut [f32]) {
    const B: usize = FOLD_BANKS;
    let opp = 1 - trav;
    let hands = &g.hands[opp];
    assert!(reach_o.len() == hands.len());
    let mut bank = [[0.0f64; 64]; B];
    let mut tot = [0.0f64; B];
    let full = hands.len() / B * B;
    for (hs, rs) in hands[..full].chunks_exact(B).zip(reach_o[..full].chunks_exact(B)) {
        for k in 0..B {
            let r = rs[k] as f64;
            let (a, b) = hs[k];
            tot[k] += r;
            bank[k][a as usize & 63] += r;
            bank[k][b as usize & 63] += r;
        }
    }
    for (&(a, b), &r) in hands[full..].iter().zip(&reach_o[full..]) {
        let r = r as f64;
        tot[0] += r;
        bank[0][a as usize & 63] += r;
        bank[0][b as usize & 63] += r;
    }
    let mut per_card = bank[0];
    let mut total = tot[0];
    for k in 1..B {
        total += tot[k];
        for (p, &x) in per_card.iter_mut().zip(&bank[k]) {
            *p += x;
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
            Node::Chance(c) => c.children().iter().find_map(first_showdown),
            Node::Fold { .. } => None,
        }
    }

    /// A NaN payoff on one line shows in the 2-way exploitability, f32 and 16-bit, at the start and midway. The
    /// best response's plain `f32::max` skipped the broken action, so the exploitability read too low (or negative)
    /// and a stop rule `exploitability <= target` was met.
    #[test]
    fn a_nan_payoff_reaches_the_exploitability() {
        fn break_first_fold(n: &mut Node) -> bool {
            match n {
                Node::Fold { pot, .. } => {
                    *pot = f64::NAN;
                    true
                }
                Node::Action(a) => a.children.iter_mut().any(break_first_fold),
                Node::Chance(c) => c.children_mut().iter_mut().any(break_first_fold),
                Node::Showdown { .. } => false,
            }
        }
        for compressed in [false, true] {
            for before in [0, 10] {
                let mut g = turn_game();
                g.set_compression(compressed);
                for _ in 0..before {
                    g.iterate();
                }
                assert!(g.exploitability_fast().0.is_finite());
                assert!(break_first_fold(&mut g.root));
                assert!(g.exploitability_fast().0.is_nan(), "16-bit {compressed}, after {before}: {}", g.exploitability_fast().0);
                assert!(g.gains(crate::solver::Rule::Worst, false).held().is_err() && crate::two_way::solve(&mut g, Default::default(), 1.0, 20).is_err(), "a loop goes on");
                for _ in 0..10 {
                    g.iterate();
                }
                assert!(!matches!(g.exploitability_fast().0.partial_cmp(&1e9), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)), "16-bit {compressed}, after {before}: a target is met");
                assert!(!matches!(g.exploitability().0.partial_cmp(&1e9), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)), "16-bit {compressed}, after {before}: a target is met (reference walk)");
            }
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
            showdown_into(&g.t, table, trav, &reach, a, -a, *pot / 2.0, &mut got, None);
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

    /// The compact storage (`tree::build_compact`: 8-bit river regrets, f32 turn regrets, no sums) under DCFR+ last
    /// iterate follows the same solve in f32 storage (the safe reference) to the same accuracy, holds 1 byte per river
    /// entry, and its readers (exploitability, `ev`, the save) agree with each other.
    #[test]
    fn compact_storage_follows_f32_last_iterate() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        // Without the memory levers (the default) and with both (`tree::CompactLevers`).
        for levers in [crate::tree::CompactLevers::OFF, crate::tree::CompactLevers::ON] {
            let mut a = crate::tree::build_without_sums(turn_game);
            let mut b = crate::tree::build_compact_with(levers, turn_game);
            a.set_kernel_options(li);
            b.set_kernel_options(li);
            assert!(b.is_compact() && !b.is_compressed() && !a.is_compact());
            assert_eq!(b.compact_levers(), levers);
            // Bytes: turn entries 4, river entries 1 (with the trim lever, the river rows without the hands the river card
            // blocks).
            fn street_entries(n: &Node, e: &mut [usize; 3], kept: &mut usize) {
                match n {
                    Node::Action(x) => {
                        e[x.board.len() - 3] += x.regrets.len().max(x.packed.as_ref().map_or(0, |p| p.entries()));
                        *kept += x.packed.as_ref().map_or(0, |p| p.stored());
                        x.children.iter().for_each(|c| street_entries(c, e, kept));
                    }
                    Node::Chance(c) => c.children_iter().for_each(|(_, c)| c.with(|c| street_entries(c, e, kept))),
                    _ => {}
                }
            }
            let (mut e, mut kept) = ([0; 3], 0);
            street_entries(&b.root, &mut e, &mut kept);
            // Two codes per 16-bit word: a row's odd last code takes a byte more.
            let river = b.storage_bytes() - 4 * (e[0] + e[1]);
            if levers.trim {
                assert!(kept < e[2] && kept > e[2] * 9 / 10, "{kept} of {} river entries kept", e[2]);
            } else {
                assert_eq!(kept, e[2]);
            }
            assert!(river >= kept && river < kept + kept / 100, "{river} bytes for {kept} river entries");
            assert_eq!(a.storage_bytes(), 4 * (e[0] + e[1] + e[2]));
            for _ in 0..200 {
                a.iterate();
                b.iterate();
            }
            let (ea, _) = a.exploitability_fast();
            let (eb, _) = b.exploitability_fast();
            println!("exploitability f32 {ea}, compact {eb} (levers {}, pot {})", levers.name(), a.cfg.pot);
            assert!(eb < 0.005 * a.cfg.pot && eb < 1.5 * ea + 0.0005 * a.cfg.pot, "{ea} vs {eb}");
            // Same bits on any thread count (the rounding is a hash of the row).
            let mut c = crate::tree::build_compact_with(levers, turn_game);
            c.set_kernel_options(li);
            rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
                for _ in 0..200 {
                    c.iterate();
                }
            });
            assert_eq!(c.exploitability_fast().0, eb);
            // The f64 reader agrees with the fast one.
            let (ec, _) = b.exploitability();
            assert!((ec - eb).abs() < 1e-3 * a.cfg.pot, "{ec} vs {eb}");
        }
    }

    /// What a save holds of a compact_avg row (its decoded regrets and sums) stores back as the same row, one with no
    /// regrets included: until 2026-12-23 that one came back with its sums as regrets, and every row's sums were rounded
    /// again, so a reloaded solve went on differently (results/reference_fuzz_2026-12-23, bug 10).
    #[test]
    fn compact_sums_rows_store_back_as_they_were() {
        let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, turn_game);
        g.enable_compact_sums().unwrap();
        g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: false });
        fn rows(n: &mut Node, seen: &mut usize) {
            match n {
                Node::Action(a) => {
                    if let Some(p) = a.packed.as_deref_mut() {
                        *seen += 1;
                        let len = p.entries();
                        if *seen % 5 == 0 {
                            p.store_regrets(&vec![0.0; len], 0);
                        }
                        let (mut r, mut s) = (vec![0.0f32; len], vec![0.0f32; len]);
                        p.load_regrets(&mut r);
                        p.load_strat(&mut s);
                        let before = (p.regrets.to_vec(), p.strat.to_vec());
                        p.store(&r, &s);
                        assert!((p.regrets.to_vec(), p.strat.to_vec()) == before, "row {seen}");
                    }
                    a.children.iter_mut().for_each(|c| rows(c, seen));
                }
                Node::Chance(c) => c.children_mut().iter_mut().for_each(|c| rows(c, seen)),
                _ => {}
            }
        }
        // Some iterations: now and then a row's largest sum rounds to the code below the top one.
        for _ in 0..12 {
            g.iterate();
            let mut seen = 0;
            rows(&mut g.root, &mut seen);
            assert!(seen > 100, "{seen}");
        }
    }

    /// Storage compact_avg (`Game::enable_compact_sums`, results/storage_compare_2026-12-20): the compact tree with
    /// strategy sums under DCFR+ with its average follows the same solve in f32 storage with f32 sums (the safe
    /// reference): the sums are allocated beside every 8-bit row (2 bytes per river entry plus a scale), the readers
    /// read the average (not the last iterate), the answer is the same on 1 and 11 threads, the f64 reader agrees, and
    /// asking for the last iterate again drops the sums.
    #[test]
    fn compact_sums_follow_f32_average() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let avg = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: false };
        let mut a = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, turn_game);
        let before = a.storage_bytes();
        a.enable_compact_sums().unwrap();
        a.set_kernel_options(avg);
        assert!(a.is_compact() && a.has_compact_sums() && !a.is_last_iterate());
        let mut f = turn_game();
        f.set_kernel_options(avg);
        assert!(!f.is_last_iterate());
        fn count(n: &Node, f32_entries: &mut usize, river: &mut usize, sums_ok: &mut bool) {
            match n {
                Node::Action(x) => {
                    match x.packed.as_deref() {
                        Some(p) => {
                            *river += p.entries();
                            *sums_ok &= p.has_sums8() && p.strat.len() == p.entries() + 2;
                        }
                        None => {
                            *f32_entries += x.regrets.len();
                            *sums_ok &= x.strat_sum.len() == x.regrets.len();
                        }
                    }
                    x.children.iter().for_each(|c| count(c, f32_entries, river, sums_ok));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| count(c, f32_entries, river, sums_ok)),
                _ => {}
            }
        }
        let (mut fe, mut re, mut ok) = (0, 0, true);
        count(&a.root, &mut fe, &mut re, &mut ok);
        assert!(ok && re > 0 && fe > 0, "every row has its sums");
        // The 8-bit body's sums count in `Packed::bytes` (2 per word); f32 sums are `strat_sum`.
        assert!(a.storage_bytes() >= before + 2 * re, "{} vs {before} + 2 x {re}", a.storage_bytes());
        for _ in 0..200 {
            a.iterate();
            f.iterate();
        }
        let (ea, _) = a.exploitability_fast();
        let (ef, _) = f.exploitability_fast();
        println!("exploitability f32 dcfr+ average {ef}, compact_avg {ea} (pot {})", f.cfg.pot);
        assert!(ea < 0.005 * f.cfg.pot && ea < 1.5 * ef + 0.0005 * f.cfg.pot, "{ef} vs {ea}");
        // The readers show the average: the root strategy is close to f32's average, not the last iterate's.
        let (Node::Action(ra), Node::Action(rf)) = (&a.root, &f.root) else { panic!("root is a decision") };
        let n = a.t.hands[ra.player].len();
        let (mut sa, mut sf) = (vec![0.0f32; ra.actions.len() * n], vec![0.0f32; rf.actions.len() * n]);
        average_of(ra, n, &mut sa);
        average_of(rf, n, &mut sf);
        // The mean over hands and actions: over 6 seeds of the 8-bit rounding, 0.0016 to 0.0050 for the average and 0.0059
        // to 0.0075 for the last iterate. (Until 2026-12-24 the largest difference of one hand, under 0.1: 4 of 16 seeds
        // were over it, before and after the rounding changed, as the last iterate's 0.07 to 0.24;
        // results/reference_fuzz_2026-12-23.)
        let d = sa.iter().zip(&sf).map(|(x, y)| (x - y).abs()).sum::<f32>() / sa.len() as f32;
        assert!(d < 0.0055, "root average differs by {d} on average");
        // Same bits on one thread.
        let mut c = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, turn_game);
        c.enable_compact_sums().unwrap();
        c.set_kernel_options(avg);
        rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
            for _ in 0..200 {
                c.iterate();
            }
        });
        assert_eq!(c.exploitability_fast().0, ea);
        let (e64, _) = a.exploitability();
        assert!((e64 - ea).abs() < 1e-3 * f.cfg.pot, "{e64} vs {ea}");
        // Back to the last iterate: the sums are dropped.
        a.set_kernel_options(KernelOptions { last_iterate: true, ..avg });
        assert!(!a.has_compact_sums() && a.is_last_iterate() && a.storage_bytes() == before);
        // Refused with the levers.
        let mut l = crate::tree::build_compact_with(crate::tree::CompactLevers::ON, turn_game);
        assert!(l.enable_compact_sums().is_err());
    }

    /// A compact solve saved and installed into a new compact game gives the same answer (the 8-bit rows are saved
    /// as f32 and encode back to the same codes).
    #[test]
    fn compact_storage_saves_and_loads() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        for levers in [crate::tree::CompactLevers::OFF, crate::tree::CompactLevers::ON] {
            let mut g = crate::tree::build_compact_with(levers, turn_game);
            g.set_kernel_options(li);
            for _ in 0..60 {
                g.iterate();
            }
            let e = g.exploitability_fast().0;
            let mut buf = vec![];
            crate::save::save(&g, "{}", std::io::Cursor::new(&mut buf), Default::default()).unwrap();
            let mut h = crate::tree::build_compact_with(levers, turn_game);
            h.set_kernel_options(li);
            crate::save::install(&mut h, &mut std::io::Cursor::new(&buf)).unwrap();
            assert_eq!(h.exploitability_fast().0, e, "levers {}", levers.name());
        }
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
                // (The Pio walks' twin of this test is theta-pio's `walk::tests`.)
                let mut a = turn_game();
                for _ in 0..4 {
                    a.iterate();
                }
                let Node::Action(x) = &a.root else { panic!() };
                let bits = |v: &[f32]| v.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
                (bits(&x.regrets), bits(&x.strat_sum), a.exploitability().0.to_bits())
            })
        };
        assert!(run(1) == run(4));
    }

    #[test]
    fn frozen_hands_do_not_learn() {
        let mut g = turn_game();
        let (n, first) = {
            let Node::Action(a) = &mut g.root else { panic!() };
            let n = g.t.hands[0].len();
            let mut frozen = vec![false; n];
            frozen[0] = true;
            a.set_frozen(Some(frozen));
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

    fn iso_game(board: &str, opts: Option<crate::solver::BuildOptions>) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![75.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s").unwrap();
        match opts {
            None => Game::new(cfg, [&r, &r]).unwrap(),
            Some(o) => Game::with_options(cfg, [&r, &r], o).unwrap(),
        }
    }

    /// The compact storage on a suit-isomorphic tree: the mirrored river cards' 8-bit rows are copied code for code
    /// when the tree is expanded (`expand_isomorphic`), and the full compact tree built from the start solves the
    /// same game to the same accuracy.
    #[test]
    fn compact_storage_on_an_isomorphic_tree() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let iso = Some(crate::solver::BuildOptions { compressed: false, isomorphic: true });
        let mut g = crate::tree::build_compact(|| iso_game("Kh 7h 2h 5d", iso));
        let mut full = crate::tree::build_compact(|| iso_game("Kh 7h 2h 5d", None));
        assert!(g.is_compact() && g.is_isomorphic() && full.is_compact());
        g.set_kernel_options(li);
        full.set_kernel_options(li);
        // As a solve does: check every 10 iterations, stop under 1 % of the pot (a last iterate, f32 or 8-bit, can
        // spike for a few checks on this small tree, so a fixed iteration count is not a fair test).
        let reach = |g: &mut Game| {
            for it in 1..=400 {
                g.iterate();
                if it % 10 == 0 && g.exploitability_fast().0 < 0.01 * g.cfg.pot {
                    return it;
                }
            }
            panic!("not under 1 % of the pot in 400 iterations");
        };
        let (ig, ifull) = (reach(&mut g), reach(&mut full));
        let e = g.exploitability_fast().0;
        g.expand_isomorphic();
        assert!(g.is_compact() && !g.is_isomorphic());
        let after = g.exploitability_fast().0;
        assert!((after - e).abs() < 1e-3 * g.cfg.pot, "{e} -> {after}");
        println!("compact isomorphic {e} at {ig} iterations, expanded {after}; full tree {ifull} iterations (pot {})", g.cfg.pot);
    }

    /// Storage compact_avg on a suit-isomorphic tree: expanding it copies the mirrored river cards' 8-bit sums with
    /// their scale (two words after the sums). They were dropped: the full tree built for the copy has no sums rows,
    /// so the mirrored rivers read their last iterate (exploitability 0.49 -> 2.31 % of the pot here).
    #[test]
    fn compact_sums_survive_isomorphic_expansion() {
        use crate::kernel::{CfrVariant, KernelOptions};
        // A flop too: the left-out turn cards' f32 decisions had the same fault until 2026-12-24.
        for (board, iters) in [("Kh 7h 2h 5d", 150), ("Kh 7h 2c", 8)] {
            let iso = Some(crate::solver::BuildOptions { compressed: false, isomorphic: true });
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, || iso_game(board, iso));
            g.enable_compact_sums().unwrap();
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: false });
            assert!(g.is_isomorphic() && g.has_compact_sums());
            for _ in 0..iters {
                g.iterate();
            }
            let (e, ev) = (g.exploitability_fast().0, g.ev_fast());
            g.expand_isomorphic();
            let (e2, ev2) = (g.exploitability_fast().0, g.ev_fast());
            let pot = g.cfg.pot;
            assert!((e - e2).abs() < 1e-3 * pot && (0..2).all(|p| (ev[p] - ev2[p]).abs() < 1e-3 * pot), "{board}: {e} {ev:?} -> {e2} {ev2:?}");
        }
    }

    /// Storage compact_avg saved and installed into a new compact_avg game: the 8-bit rows' sums are saved (they were
    /// replaced by the regrets, and the loaded river sums stayed 0: exploitability 0.065 -> 46 % of the pot here).
    #[test]
    fn compact_sums_save_and_load() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let mk = || {
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, || iso_game("Kh 7d 2c 5s", None));
            g.enable_compact_sums().unwrap();
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: false });
            g
        };
        let mut g = mk();
        for _ in 0..150 {
            g.iterate();
        }
        let (e, ev) = (g.exploitability_fast().0, g.ev_fast());
        let mut buf = vec![];
        crate::save::save(&g, "{}", std::io::Cursor::new(&mut buf), Default::default()).unwrap();
        let mut h = mk();
        crate::save::install(&mut h, &mut std::io::Cursor::new(&buf)).unwrap();
        let (e2, ev2) = (h.exploitability_fast().0, h.ev_fast());
        let pot = g.cfg.pot;
        // The sums are encoded again on install (to one step of 65535 of each row's largest).
        assert!((e - e2).abs() < 1e-4 * pot && (0..2).all(|p| (ev[p] - ev2[p]).abs() < 1e-4 * pot), "{e} {ev:?} -> {e2} {ev2:?}");
    }

    /// Storage compact_avg, then a lock mid-solve (the averages start again): `restart_averaging` sized an 8-bit row's
    /// sums by `strat.len()`, which holds two scale words more (`has_sums8`), so a two-action river row got a row of
    /// the wrong length (a debug assertion in `store_strat`; release builds encoded the wrong number of entries).
    #[test]
    fn compact_sums_restart_averaging() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, || iso_game("Kh 7d 2c 5s", None));
        g.enable_compact_sums().unwrap();
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: false });
        for _ in 0..30 {
            g.iterate();
        }
        let (player, st) = g.strategy_at("r:0").unwrap();
        g.lock_strategy("r:0", &st, None).unwrap();
        assert_eq!(player, 0);
        g.restart_averaging(10);
        fn sums_zero(n: &Node) -> bool {
            match n {
                Node::Action(a) => {
                    a.packed.as_deref().is_none_or(|p| {
                        let mut v = vec![1.0f32; p.entries()];
                        p.load_strat(&mut v);
                        !p.has_sums8() || v.iter().all(|&x| x == 0.0)
                    }) && a.children.iter().all(sums_zero)
                }
                Node::Chance(c) => c.children().iter().all(sums_zero),
                _ => true,
            }
        }
        assert!(sums_zero(&g.root));
        for _ in 0..30 {
            g.iterate();
        }
        assert!(g.exploitability_fast().0.is_finite());
    }

    #[test]
    fn isomorphic_build_matches_the_full_tree() {
        use crate::solver::BuildOptions;
        for (board, compressed) in [("Ks 7s 2h", false), ("Ks 7s 2s", false), ("Ks 7s 2h", true), ("Ks 7s 2h 5s", false)] {
            let mut full = iso_game(board, None);
            let mut iso = iso_game(board, Some(BuildOptions { compressed, isomorphic: true }));
            if compressed {
                full.set_compression(true);
            }
            assert!(iso.is_isomorphic(), "{board}");
            assert!(iso.storage_bytes() * 10 < full.storage_bytes() * 8, "{board}: {} vs {}", iso.storage_bytes(), full.storage_bytes());
            for _ in 0..40 {
                full.iterate();
                iso.iterate();
            }
            let tol = 2e-4 * full.cfg.pot;
            let (ef, ei) = (full.exploitability_fast().0, iso.exploitability_fast().0);
            assert!((ef - ei).abs() < tol, "{board}: {ef} vs {ei}");
            let (vf, vi) = (full.ev_fast(), iso.ev_fast());
            assert!((vf[0] - vi[0]).abs() < tol && (vf[1] - vi[1]).abs() < tol, "{board}: {vf:?} vs {vi:?}");
            if !compressed {
                // The f64 readers walk the isomorphic tree too.
                let (xf, xi) = (full.exploitability().0, iso.exploitability().0);
                assert!((xf - xi).abs() < tol, "{board}: {xf} vs {xi}");
                let (pf, pi) = (full.results_line(), iso.results_line());
                assert!((pf[4] - pi[4]).abs() < tol, "{board}: {pf:?} vs {pi:?}");
            }
            // A node under a card that is not built (diamonds and clubs are twins on these
            // boards): answered from its twin.
            let path = "r:0:c:c:Qd";
            let (a, wa) = full.node_hand_evs(path, 0).unwrap();
            let (b, wb) = iso.node_hand_evs(path, 0).unwrap();
            // In 16-bit storage the full tree's own suit twins part by up to 1.6e-4 of a weight here, through the random rounding of the strategy sums (69.0327 and 69.0299 for a
            // pair that the reduced tree ties at 69.0329, `Game::tie_suit_twins`); f32 twins stay equal on these boards.
            let near = |h: usize| if compressed { 1e-3 * wa[h].abs().max(wb[h].abs()) + 1e-6 } else { 1e-6 };
            for h in 0..a.len() {
                assert!((wa[h] - wb[h]).abs() < near(h), "{board} weight {h}: {} vs {}", wa[h], wb[h]);
                if wa[h] > 0.0 {
                    assert!((a[h] - b[h]).abs() < tol, "{board} hand {h}: {} vs {}", a[h], b[h]);
                }
            }
            // Expanded, every node holds its strategy: compare a left-out node's sums.
            iso.expand_isomorphic();
            assert!(!iso.is_isomorphic());
            if compressed {
                full.set_compression(false);
                iso.set_compression(false);
            }
            let (Node::Action(x), Node::Action(y)) = (crate::tree::find(&full.root, path).unwrap(), crate::tree::find(&iso.root, path).unwrap()) else { panic!() };
            let n = full.t.hands[x.player].len();
            let (sx, sy) = (crate::solver::average(&x.strat_sum, x.actions.len(), n), crate::solver::average(&y.strat_sum, y.actions.len(), n));
            let worst = sx.iter().zip(&sy).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(worst < if compressed { 2e-2 } else { 2e-3 }, "{board}: strategies differ by {worst}");
            let (xf, xi) = (full.exploitability().0, iso.exploitability().0);
            assert!((xf - xi).abs() < tol, "{board} expanded: {xf} vs {xi}");
            // (theta-pio's `walk::tests` runs the Pio walks on an expanded isomorphic tree.)
        }
    }

    /// The isomorphic build under payoffs and ranges the first test does not cover: rake, ICM, a
    /// range that breaks one suit symmetry (fewer mirrors), a lock (expands), all on a monotone flop.
    #[test]
    fn isomorphic_build_with_rake_icm_and_asymmetric_ranges() {
        use crate::solver::BuildOptions;
        let make = |iso: bool, oop: &str, ip: &str| {
            let mut cfg = TreeConfig { board: parse_board("Ks 7s 2s").unwrap(), pot: 100.0, eff_stack: 120.0, cap: 1, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![75.0];
                }
            }
            let (o, i) = (Range::parse(oop).unwrap(), Range::parse(ip).unwrap());
            Game::with_options(cfg, [&o, &i], BuildOptions { compressed: false, isomorphic: iso }).unwrap()
        };
        let sym = ("AA,KK,QQ,AK,KQ,QJ,JT,T9s,65s", "AA,QQ,JJ,AQ,KJ,QJ,98s,A5s");
        // Clubs and diamonds are no longer interchangeable for OOP (only AcQc, not AdQd): hearts
        // and diamonds still are.
        let asym = ("AA,KK,QQ,AK,KQ,QJ,JT,T9s,65s,AcQc", "AA,QQ,JJ,AQ,KJ,QJ,98s,A5s");
        for (case, (oop, ip)) in [("rake", sym), ("icm", sym), ("asymmetric", asym), ("lock", sym)] {
            let (mut full, mut iso) = (make(false, oop, ip), make(true, oop, ip));
            assert!(iso.is_isomorphic(), "{case}");
            for g in [&mut full, &mut iso] {
                g.rake_fraction = 0.05;
                g.rake_cap = 4.0;
                if case == "icm" {
                    g.set_icm([120.0, 120.0], &[200.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
                }
            }
            if case == "asymmetric" {
                assert!(iso.storage_bytes() > make(true, sym.0, sym.1).storage_bytes(), "fewer mirrors");
            }
            for k in 0..30 {
                if case == "lock" && k == 10 {
                    for g in [&mut full, &mut iso] {
                        let n = g.t.hands[0].len();
                        let mut st = vec![0.0f32; 2 * n];
                        st[..n].fill(1.0);
                        g.lock_strategy("r:0", &st, None).unwrap();
                    }
                    assert!(iso.is_isomorphic(), "a suit-symmetric lock keeps the reduced tree");
                }
                if case == "lock" && k == 20 {
                    // One hand plays differently from its suit twin: the full tree is built.
                    let n = iso.t.hands[0].len();
                    // A suit pair the board leaves interchangeable (same ranks in both suits).
                    let ranks = |s: u8| iso.cfg.board.iter().filter(|&&c| c & 3 == s).map(|&c| c >> 2).collect::<Vec<_>>();
                    let k = (0..6)
                        .find(|&k| iso.t.sym_pairs()[k] && ranks(crate::tree::SUIT_PAIRS[k].0) == ranks(crate::tree::SUIT_PAIRS[k].1))
                        .expect("an interchangeable suit pair");
                    let q = iso.t.suit_perm[0][k].as_ref().unwrap();
                    let h = (0..n).find(|&h| q[h] as usize != h).expect("a hand with a suit twin");
                    for g in [&mut full, &mut iso] {
                        let mut st = vec![0.0f32; 2 * n];
                        st[..n].fill(1.0);
                        st[h] = 0.0;
                        st[n + h] = 1.0;
                        g.lock_strategy("r:0", &st, None).unwrap();
                    }
                    assert!(!iso.is_isomorphic(), "an asymmetric lock expands the tree");
                }
                full.iterate();
                iso.iterate();
            }
            let tol = 3e-4 * full.cfg.pot;
            let (gf, gi) = (full.exploitability_per_player(), iso.exploitability_per_player());
            let (vf, vi) = (full.ev_fast(), iso.ev_fast());
            for p in 0..2 {
                assert!((gf[p] - gi[p]).abs() < tol, "{case}: gaps {gf:?} vs {gi:?}");
                assert!((vf[p] - vi[p]).abs() < tol, "{case}: EVs {vf:?} vs {vi:?}");
            }
        }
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

    /// Microbenchmark of the terminal evaluations (results/pf_perf_2026-12-15): ns per call on
    /// theta-check's river_srp tables, one thread, reaches with a quarter zeros.
    ///   cargo test --release -p theta-postflop --lib terminal_speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn terminal_speed() {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s 9h").unwrap(), pot: 1000.0, eff_stack: 2000.0, ..Default::default() };
        cfg.sizes[0][2].bet = vec![75.0];
        let oop = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
        let ip = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
        let g = Game::new(cfg, [&oop, &ip]).unwrap();
        let Some(Node::Showdown { table, .. }) = first_showdown(&g.root) else { panic!() };
        let mut seed = 11u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed
        };
        let reps = 20000;
        let time = |f: &mut dyn FnMut()| {
            let mut best = f64::MAX;
            for _ in 0..7 {
                let t0 = std::time::Instant::now();
                for _ in 0..reps {
                    f();
                }
                best = best.min(t0.elapsed().as_secs_f64() * 1e9 / reps as f64);
            }
            best
        };
        for trav in 0..2 {
            let reach: Vec<f32> = g.t.weights[1 - trav].iter().map(|&w| if rnd() >> 62 == 0 { 0.0 } else { w * ((rnd() >> 40) as f32 / (1u64 << 24) as f32) }).collect();
            let n = g.t.hands[trav].len();
            let (mut a, mut b) = (vec![0.0f32; n], vec![0.0f32; n]);
            let (cw, cl, cm) = (1500.0, -1500.0, 500.0);
            let t_show = time(&mut || showdown_into(&g.t, table, trav, std::hint::black_box(&reach), cw, cl, cm, &mut a, None));
            let t_fold = time(&mut || fold_into(&g.t, trav, std::hint::black_box(&reach), 123.0, &mut b));
            println!("trav {trav} ({n} vs {} hands): showdown {t_show:.0} ns, fold {t_fold:.0} ns", reach.len());
            // Eight different reaches: one by one and in lanes.
            let rs: Vec<Vec<f32>> = (0..8).map(|_| g.t.weights[1 - trav].iter().map(|&w| if rnd() >> 62 == 0 { 0.0 } else { w * ((rnd() >> 40) as f32 / (1u64 << 24) as f32) }).collect()).collect();
            let mut outs: Vec<Vec<f32>> = vec![vec![0.0; n]; 8];
            let t_sep = time(&mut || {
                for k in 0..8 {
                    showdown_into(&g.t, table, trav, std::hint::black_box(&rs[k]), cw, cl, cm, &mut outs[k], None);
                }
            });
            let want = outs.clone();
            let coef = [(cw, cl, cm); 4];
            let t_l4 = time(&mut || {
                for h in 0..2 {
                    let (mut r, mut v) = (Buf::new(4 * reach.len()), Buf::new(4 * n));
                    let (r, v) = (r.as_chunks_mut::<4>().0, v.as_chunks_mut::<4>().0);
                    crate::simd::v::interleave::<4>(std::array::from_fn(|k| &rs[4 * h + k][..]), r);
                    lanes::showdowns::<4>(&g.t, table, trav, std::hint::black_box(r), coef, v);
                    for k in 0..4 {
                        crate::simd::v::lane(v, k, &mut outs[4 * h + k]);
                    }
                }
            });
            assert_eq!(outs, want, "4 lanes = separate sweeps, bit for bit");
            println!("  8 showdowns: separate {t_sep:.0} ns, 4 lanes twice {t_l4:.0} ns");
        }
    }

    // ---- Terminal precision (GTOpen PR #219's cases): fold and showdown values against an
    // exact f64 pair-by-pair sum, with tiny compatible masses next to large blocked ones.

    /// A river game where every listed hand is in both ranges.
    fn precision_game() -> Game {
        let cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s 9h").unwrap(), pot: 1000.0, eff_stack: 3000.0, ..Default::default() };
        let r = Range::parse("AA,KK,QQ,JJ,TT,AK,AQ,AJ,KQ,QJ,76s,43s").unwrap();
        Game::new(cfg, [&r, &r]).unwrap()
    }

    fn hand(g: &Game, p: usize, s: &str) -> usize {
        let c = parse_board(s).unwrap();
        let i = crate::cards::combo_index(c[0], c[1]);
        g.t.hands[p].iter().position(|&(a, b)| crate::cards::combo_index(a, b) == i).unwrap()
    }

    /// Exact f64 value of each hand: the sum over compatible opponent hands of reach x payoff
    /// (`win`, `lose`, `tie` by strength; no table = a fold paying `win` whatever the cards).
    fn brute(g: &Game, table: Option<&Showdown>, trav: usize, reach_o: &[f32], (win, lose, tie): (f64, f64, f64)) -> Vec<f64> {
        let opp = 1 - trav;
        (0..g.t.hands[trav].len())
            .map(|h| {
                let (a, b) = g.t.hands[trav][h];
                let mut v = 0.0f64;
                for (o, &(c, d)) in g.t.hands[opp].iter().enumerate() {
                    if a == c || a == d || b == c || b == d || reach_o[o] == 0.0 {
                        continue;
                    }
                    let pay = match table {
                        None => win,
                        Some(t) => {
                            let (x, y) = (t.strength[trav][h], t.strength[opp][o]);
                            if x == 0 || y == 0 {
                                continue;
                            }
                            if x > y {
                                win
                            } else if x < y {
                                lose
                            } else {
                                tie
                            }
                        }
                    };
                    v += reach_o[o] as f64 * pay;
                }
                v
            })
            .collect()
    }

    fn close(got: f32, want: f64, what: &str) {
        let tol = 1e-5 * want.abs() + 1e-30;
        assert!((got as f64 - want).abs() <= tol, "{what}: {got:e} vs exact {want:e}");
    }

    #[test]
    fn fold_keeps_a_tiny_compatible_mass() {
        let g = precision_game();
        let me = hand(&g, 0, "AhAd");
        let mut reach = vec![0.0f32; g.t.hands[1].len()];
        reach[hand(&g, 1, "AhAd")] = 1.0; // the identical combo
        reach[hand(&g, 1, "AhKd")] = 1.0; // blocked
        reach[hand(&g, 1, "QsQc")] = 2f32.powi(-26); // compatible
        let mut out = vec![0.0f32; g.t.hands[0].len()];
        fold_into(&g.t, 0, &reach, -7.0, &mut out);
        let want = brute(&g, None, 0, &reach, (-7.0, 0.0, 0.0));
        assert_eq!(want[me], -7.0 * 2f64.powi(-26));
        for h in 0..out.len() {
            close(out[h], want[h], &format!("fold, hand {h}"));
        }
    }

    /// The unsafe gate's differential test of the showdown sweep (safety/unsafe_sites.toml): the unchecked
    /// `sweep::showdown_into` against its checked twin, bit for bit, on random river boards, random ranges, every
    /// showdown terminal, both travellers, random reaches with zeros, with and without the fold row. Under Miri one
    /// board (the reads are checked there too).
    #[test]
    fn sweep_matches_checked_on_random_inputs() {
        use super::sweep::{showdown_into as fast, showdown_into_checked as checked};
        use crate::tree::{StreetSizes, TreeConfig};
        let mut seed = 0x5eed_u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed >> 33
        };
        let classes = ["AA", "KK", "QQ", "JJ", "TT", "99", "55", "22", "AKs", "AKo", "AQs", "KQo", "QJs", "JTs", "T9s", "98s", "76s", "54s", "A5s", "K9o", "Q8o", "J7s", "65o", "43s"];
        let boards = if cfg!(miri) { 1 } else { 12 };
        let mut checked_tables = 0;
        for _ in 0..boards {
            let mut cards: Vec<u64> = Vec::new();
            while cards.len() < 5 {
                let c = next() % 52;
                if !cards.contains(&c) {
                    cards.push(c);
                }
            }
            let text: Vec<String> = cards.iter().map(|&c| format!("{}{}", "23456789TJQKA".as_bytes()[(c / 4) as usize] as char, "cdhs".as_bytes()[(c % 4) as usize] as char)).collect();
            let board = parse_board(&text.join(" ")).unwrap();
            let mut cfg = TreeConfig { board, pot: 100.0 + (next() % 400) as f64, eff_stack: 300.0, cap: 1, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st] = StreetSizes { bet: vec![50.0], raise: vec![], reraise: vec![], donk: None, allin: false };
                }
            }
            let mut pick = || {
                let v: Vec<&str> = classes.iter().copied().filter(|_| next() % 3 != 0).collect();
                Range::parse(&if v.is_empty() { "AA".to_string() } else { v.join(",") }).unwrap()
            };
            let (r0, r1) = (pick(), pick());
            let Ok(g) = Game::new(cfg, [&r0, &r1]) else { continue };
            fn walk<'a>(n: &'a Node, out: &mut Vec<&'a Showdown>) {
                match n {
                    Node::Showdown { table, .. } => out.push(table),
                    Node::Action(a) => a.children.iter().for_each(|c| walk(c, out)),
                    Node::Chance(c) => c.children().iter().for_each(|c| walk(c, out)),
                    Node::Fold { .. } => {}
                }
            }
            let mut tables = Vec::new();
            walk(&g.root, &mut tables);
            for t in tables {
                checked_tables += 1;
                for trav in 0..2 {
                    let reach: Vec<f32> = g.t.hands[1 - trav].iter().map(|_| if next() % 4 == 0 { 0.0 } else { (next() % 1000) as f32 / 997.0 }).collect();
                    let n = g.t.hands[trav].len();
                    let (cw, cm) = (50.0 + (next() % 100) as f64, 25.0 + (next() % 50) as f64);
                    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                    let (mut a, mut b) = (vec![1.0f32; n], vec![2.0f32; n]);
                    let (mut fa, mut fb) = (vec![3.0f32; n], vec![4.0f32; n]);
                    fast(&g.t, t, trav, &reach, cw, -cw, cm, &mut a, Some((-7.5, &mut fa)));
                    checked(&g.t, t, trav, &reach, cw, -cw, cm, &mut b, Some((-7.5, &mut fb)));
                    assert_eq!(bits(&a), bits(&b), "showdown rows differ");
                    assert_eq!(bits(&fa), bits(&fb), "fold rows differ");
                    fast(&g.t, t, trav, &reach, cw, -cw, cm, &mut a, None);
                    checked(&g.t, t, trav, &reach, cw, -cw, cm, &mut b, None);
                    assert_eq!(bits(&a), bits(&b));
                }
            }
        }
        assert!(checked_tables > 0);
    }

    #[test]
    fn showdown_keeps_tiny_and_balanced_masses() {
        // 2^-26 as a literal: Miri perturbs `powi` (its float non-determinism), which moved these masses.
        const TINY: f32 = 1.0 / 67_108_864.0;
        let g = precision_game();
        let Some(Node::Showdown { table: t, .. }) = first_showdown(&g.root) else { panic!() };
        // Chips with rake: pot 1000, rake 50, 3000 invested each: win 3950, lose -3000, tie 475.
        let (cw, cl, cm) = (3475.0, -3475.0, 475.0);
        let pays = (cw + cm, cl + cm, cm);
        let n = g.t.hands[1].len();
        let mut out = vec![0.0f32; g.t.hands[0].len()];
        let mut run = |reach: &[f32], what: &str| {
            showdown_into(&g.t, t, 0, reach, cw, cl, cm, &mut out, None);
            let want = brute(&g, Some(t), 0, reach, pays);
            for h in 0..out.len() {
                close(out[h], want[h], &format!("{what}, hand {h}"));
            }
            want
        };
        // Ties: our AhAd against the identical combo (blocked, reach 1), a blocked AhKd and
        // AcAs at 2^-26 / 3 (a tie); KdKs at 0.7 x 2^-26 beats it.
        let mut reach = vec![0.0f32; n];
        reach[hand(&g, 1, "AhAd")] = 1.0;
        reach[hand(&g, 1, "AhKd")] = 1.0;
        reach[hand(&g, 1, "AcAs")] = TINY / 3.0;
        reach[hand(&g, 1, "KdKs")] = 0.7 * TINY;
        let want = run(&reach, "ties");
        assert!(want[hand(&g, 0, "AhAd")] != 0.0);
        // Near balance for QhQd: its wins against JJ (mass w) are worth within 1e-6 of its losses
        // to AcAs + KdKs (mass l): W and `upto` rounded to f32 (the old sweep) miss by ~5e-5.
        // (With large blocked masses next to such tiny ones even f64 cannot resolve a 1e-6
        // balance; that is not this case.)
        let mut reach = vec![0.0f32; n];
        reach[hand(&g, 1, "AcAs")] = TINY / 3.0;
        reach[hand(&g, 1, "KdKs")] = 0.7 * TINY;
        let l = (TINY / 3.0) as f64 + (0.7 * TINY) as f64;
        let w = l * 3000.0 / 3950.0;
        for (s, f) in [("JcJd", 0.3), ("JcJs", 0.3), ("JdJs", 0.4)] {
            reach[hand(&g, 1, s)] = (w * f * (1.0 + 1e-6)) as f32;
        }
        let want = run(&reach, "balanced");
        let qq = want[hand(&g, 0, "QhQd")];
        assert!(qq != 0.0 && qq.abs() < 1e-4 * 3950.0 * w, "the QQ case should nearly cancel: {qq:e}");
        // What the sweep before 2026-12-15 computed (W and `upto` rounded to f32): off by more
        // than the tolerance, so this case does test the fix.
        let (wm, lm) = (brute(&g, Some(t), 0, &reach, (1.0, 0.0, 0.0)), brute(&g, Some(t), 0, &reach, (0.0, 1.0, 0.0)));
        let mm = brute(&g, Some(t), 0, &reach, (1.0, 1.0, 1.0));
        let q = hand(&g, 0, "QhQd");
        let old = cw * (wm[q] as f32 as f64) + cl * (mm[q] - ((mm[q] - lm[q]) as f32 as f64)) + cm * mm[q];
        assert!((old - qq).abs() > 1e-5 * qq.abs(), "f32 sums: {old:e} vs exact {qq:e}");
        // The same masses scaled up (nothing tiny): agreement as well.
        let big: Vec<f32> = reach.iter().map(|&r| if r < 1.0 { r * (1.0 / TINY) } else { r }).collect();
        run(&big, "balanced, scaled");
    }
}
