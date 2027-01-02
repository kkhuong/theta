//! Two players in the one loop (`street.rs`): what an end is worth, how a card is dealt, and the river in three phases, so its ends are valued several at a time (`lanes.rs`).
//! The phases, learning and measuring alike:
//!
//! 1. **down**: every decision's strategy and reaches, depth-first, into one scratch block; each terminal the
//!    opponent reaches becomes a job (its reach row, its payoff, where its values go);
//! 2. **terminals**: a river subtree has one showdown table, so its showdowns are swept several at a time (`v::batches`), then its
//!    folds;
//! 3. **up**: node values, regret and strategy-sum updates, children before parents.
//!
//! Every decision and every terminal does the node-by-node walk's operations on its numbers in its order (decisions do not
//! read each other's rows within a walk), so the bits are the same: test `river_phases_give_the_recursive_bits`.
//! Safe code only.

use std::cell::Cell;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, RwLockWriteGuard};

use super::br_install::write_best;
use super::variants;
use super::{
    add_incentives, fold_call, opponent_swap, sum_of_cards, take_out, Measure, fold_into, lanes, no_reach,
    played_value, showdown_into, Buf, chance_sum, dealt, fold_call_rows, fold_terminal, iso_reps, from_twins, walked_cards, showdown_terminal, Own, Pay, Tables,
};
use crate::simd::v;
use crate::cards::Card;
use crate::by_decision::Slot;
use crate::kernel::{Pruning, Remembered};
use crate::street::learn::{match_expected, unknown_values, update, Memory, Pruned, Skipped};
use crate::street::measure::{come_to_answer, Measured, Worth};
use crate::street::{self, DownRows, Pair, Reaches};
use crate::tree::{ActionNode, Node, Showdown};
use crate::twins::left_out;

#[cfg(test)]
thread_local! {
    /// This thread walks node by node (the tests' reference; a river subtree stays on its thread).
    static OFF: Cell<bool> = const { Cell::new(false) };
}

/// `f` with every walk of this thread node by node, by the old walks where there are some.
#[cfg(test)]
pub(super) fn node_by_node<R>(f: impl FnOnce() -> R) -> R {
    OFF.set(true);
    let r = f();
    OFF.set(false);
    r
}

/// Whether this thread is in `node_by_node`.
#[cfg(test)]
pub(super) fn is_node_by_node() -> bool {
    OFF.get()
}

/// Whether a walk takes `node` as a whole river subtree if the opponent reaches it and it is not too large (`street::fits`; else the walk goes node by
/// node and asks again at each child): a river decision, no bunching weights (they weigh pairs per board), no split of river nodes across threads
/// (`kernel::set_split_below(6)`), and the phases on (`kernel::phases`, the default).
///
/// Only the river: with their turn in phases too two players gave the same bits but were 3 to 8 % slower on 4 threads (the street's own decisions then
/// sit on one thread, results/one_loop_2027-01-01).
#[inline(always)]
pub(super) fn in_phases(g: &Tables, node: &Node) -> bool {
    #[cfg(test)]
    if OFF.get() {
        return false;
    }
    matches!(node, Node::Action(a) if a.board.len() == 5) && g.bunching.is_none() && crate::kernel::split_below() <= 5 && crate::kernel::phases()
}

/// A terminal to value: the opponent's reach at `reach` in `Scratch::rows`, the values to `out` in `Scratch::vals`.
struct Show {
    reach: usize,
    out: usize,
    coef: (f64, f64, f64),
    /// `fold_call`: the traverser folding instead, `(value, its row in vals)`.
    fold: Option<(f64, usize)>,
}

struct Fold {
    reach: usize,
    out: usize,
    u: f64,
}

/// The ends noted on the way down.
#[derive(Default)]
pub(crate) struct Jobs {
    shows: Vec<Show>,
    folds: Vec<Fold>,
    table: Option<Arc<Showdown>>,
}

type Scratch = street::Scratch<Jobs>;

impl Jobs {
    fn clear(&mut self) {
        self.shows.clear();
        self.folds.clear();
        self.table = None;
    }
}

thread_local! {
    static SCRATCH: Cell<Option<Box<Scratch>>> = const { Cell::new(None) };
}

/// This thread's scratch without the last walk's jobs. Put it back with `SCRATCH.set`.
fn cleared() -> Box<Scratch> {
    let mut s = SCRATCH.take().unwrap_or_default();
    s.jobs.clear();
    s
}

/// The update a walk makes at the traverser's decisions.
#[derive(Clone, Copy)]
enum Rule<'a> {
    /// A round's update.
    Learn(variants::Ctx<'a>),
    /// His best answer is written into his strategy (`br_install.rs`).
    Answer,
    /// None: a measuring walk. Counts the left-out cards it walks on their own.
    None(&'a std::sync::atomic::AtomicU64),
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    g: &'a Tables,
    trav: usize,
    rule: Rule<'a>,
    pay: Pay<'a>,
}

/// Values of `trav` at `node` into `out` (one for each of his hands), his regrets and strategy sums updated on the way, by any rule (`kernel::CfrVariant`),
/// pruned or not: the one loop (`street.rs`).
#[allow(clippy::too_many_arguments)]
pub(in crate::solver) fn walk(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    ctx: variants::Ctx<'_>,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    // (The tests' reference.)
    #[cfg(test)]
    if OFF.get() {
        return super::walk_before_tests::walk_k_nodes(g, node, trav, reach_t, reach_o, ctx, pay, out);
    }
    street::enter(&Ctx { g, trav, rule: Rule::Learn(ctx), pay }, node, seats(trav, reach_t, reach_o), out)
}

/// The best answer of `trav` to what the opponent plays on average, written into his decisions; what it is worth to each of his hands into `out`.
pub(in crate::solver) fn walk_to_answer(g: &Tables, node: &mut Node, trav: usize, pay: Pay<'_>, out: &mut [f32]) {
    let every_hand = vec![1.0; out.len()];
    street::enter(&Ctx { g, trav, rule: Rule::Answer, pay }, node, seats(trav, &every_hand, &g.weights[1 - trav]), out)
}

/// The values of `node`, if it is an end, into `out`; whether it is.
#[inline(always)]
pub(super) fn value_end(g: &Tables, node: &Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, out: &mut [f32]) -> bool {
    match node {
        Node::Fold { folder, pot, invested } => fold_terminal(g, trav, reach_o, pay.fold(trav, *folder, *pot, *invested), pay.board, out),
        Node::Showdown { pot, invested, table } => showdown_terminal(g, table, trav, reach_o, pay.showdown(trav, *pot, *invested), pay.board, out),
        _ => return false,
    }
    true
}

/// A deal of a walk that changes what is below: every card dealt, each walked by `below(card, its tree, the reaches, its values)`, and their sum.
#[inline(always)]
pub(super) fn cards_walked(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach: Reaches<'_, 2>,
    out: &mut [f32],
    below: impl Fn(Card, &mut Node, Reaches<'_, 2>, &mut [f32]) + Sync + Send,
) {
    let Node::Chance(ch) = node else { unreachable!("neither a decision nor an end") };
    let ch = &mut **ch;
    let n = out.len();
    let mut cfv = Buf::new(ch.cards.len() * n);
    let reps = iso_reps(g, &ch.board, &ch.cards);
    // Shared river subtrees (compact storage) are walked as instances (`crate::rivers`); one the walk would not enter (no
    // opponent reach, not our decision) is not built.
    ch.par_children_mut(cfv.chunks_mut(n).collect(), |i, c, child, row| {
        if reps.as_ref().is_some_and(|r| r[i].is_some()) {
            return;
        }
        let dealt = [0, 1].map(|p| dealt(g, p, c, reach[p]));
        if child.first_player() != Some(trav) && no_reach(&dealt[1 - trav]) && no_reach(&dealt[trav]) {
            row.fill(0.0);
        } else {
            child.with(|child| below(c, child, [&dealt[0], &dealt[1]], row));
        }
        take_out(g, trav, c, row);
    });
    let sum = chance_sum(g, trav, &cfv, n, reps.as_deref(), &ch.mirrors, &Own::NONE);
    for (o, s) in out.iter_mut().zip(&sum) {
        *o = (s * ch.weight) as f32;
    }
}

/// A deal of a walk that measures: every card dealt, each measured by `below(card, its tree, the opponent's reach, its values)`, and their sum. A card the
/// tree leaves out whose twin does not stand for it is measured on its own (`twins::left_out`; they are counted in `apart`). `reach_o` has a block of
/// hands for each kind of opponent in the seat.
#[inline(always)]
pub(super) fn cards_measured_by(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    apart: &std::sync::atomic::AtomicU64,
    out: &mut [f32],
    below: impl Fn(Card, &Node, &[f32], &mut [f32]) + Sync + Send,
) {
    let Node::Chance(ch) = node else { unreachable!("a measuring walk at a card") };
    let wide = out.len();
    let mut cfv = Buf::new(ch.cards.len() * wide);
    let reps = iso_reps(g, &ch.board, &ch.cards);
    // Shared river subtrees as instances (`crate::rivers`), not built where the walk would not enter.
    let one = |c: Card, child: crate::rivers::Child<'_>, reach_o: &[f32], row: &mut [f32]| {
        let ro = dealt(g, 1 - trav, c, reach_o);
        if no_reach(&ro) {
            row.fill(0.0);
        } else {
            child.with(|child| below(c, child, &ro, row));
        }
        take_out(g, trav, c, row);
    };
    walked_cards(ch, &reps, &mut cfv, wide, |c, child, row| one(c, child, reach_o, row));
    let kinds: Vec<&[f32]> = reach_o.chunks_exact(g.hands[1 - trav].len()).collect();
    let own = left_out(&kinds, |_, k| opponent_swap(g, trav, k), from_twins(ch, &reps), apart, |m, swapped| {
        let mut row = Buf::new(wide);
        one(ch.cards[m.rep], ch.child(m.rep), &swapped.concat(), &mut row);
        row
    });
    sum_of_cards(g, trav, ch, &reps, &cfv, &own, |_| true, out);
}

/// The two reaches by seat.
pub(super) fn seats<'r>(trav: usize, reach_t: &'r [f32], reach_o: &'r [f32]) -> [&'r [f32]; 2] {
    if trav == 0 { [reach_t, reach_o] } else { [reach_o, reach_t] }
}

impl Ctx<'_> {
    /// The pruning rule, if this iteration prunes.
    fn prunes(&self) -> Option<Pruning> {
        match &self.rule {
            Rule::Learn(on) => on.prune,
            _ => None,
        }
    }

    /// Counts the ends valued, where pruning is configured (`kernel::KernelStats`).
    #[inline]
    fn count_ends(&self, ends: usize) {
        if let Rule::Learn(on) = &self.rule {
            if on.k.opts.prune.is_some() {
                on.k.terminals.fetch_add(ends as u64, Relaxed);
            }
        }
    }
}

impl street::Game<2> for Ctx<'_> {
    const DISCOUNTS_WHERE_NOBODY_COMES: bool = true;
    type Node = Node;
    type Jobs = Jobs;
    fn walker(&self) -> usize {
        self.trav
    }
    fn hands(&self, player: usize) -> usize {
        self.g.hands[player].len()
    }
    fn scratch(&self) -> Box<Scratch> {
        cleared()
    }
    fn put_back(&self, scratch: Box<Scratch>) {
        SCRATCH.set(Some(scratch));
    }
    #[inline(always)]
    fn end(&self, node: &Node, _rows: &[f32], reach: [usize; 2], out: usize, jobs: &mut Jobs) -> bool {
        let (trav, pay, reach) = (self.trav, self.pay, reach[1 - self.trav]);
        match node {
            Node::Fold { folder, pot, invested } => jobs.folds.push(Fold { reach, out, u: pay.fold(trav, *folder, *pot, *invested) }),
            Node::Showdown { pot, invested, table } => {
                show(jobs, table, Show { reach, out, coef: pay.showdown(trav, *pot, *invested), fold: None })
            }
            _ => return false,
        }
        true
    }
    /// (A pruning iteration leaves actions out one decision at a time.)
    #[inline(always)]
    fn in_phases(&self, node: &Node) -> bool {
        in_phases(self.g, node) && self.prunes().is_none()
    }
    fn splits(&self, a: &ActionNode) -> bool {
        a.board.len() < crate::kernel::split_below() && a.children.len() > 1
    }
    fn nothing_to_learn(&self, node: &Node) -> bool {
        matches!(node, Node::Fold { .. } | Node::Showdown { .. })
    }
    #[inline(always)]
    fn value_now(&self, node: &Node, reach: Reaches<'_, 2>, out: &mut [f32]) -> bool {
        let end = value_end(self.g, node, self.trav, reach[1 - self.trav], self.pay, out);
        if end {
            self.count_ends(1);
        }
        end
    }
    fn cards(&self, node: &mut Node, reach: Reaches<'_, 2>, out: &mut [f32]) {
        cards_walked(self.g, node, self.trav, reach, out, |card, child, reach, row| {
            street::enter(&Ctx { pay: self.pay.deal(card), ..*self }, child, reach, row)
        });
    }
    #[inline]
    fn together_now(&self, children: &[Node], reach: Reaches<'_, 2>, cfv: &mut [f32], wide: usize) -> Pair {
        let pair = fold_call(self.g, children, self.trav)?;
        self.count_ends(1);
        fold_call_rows(self.g, children, pair, self.trav, reach[1 - self.trav], self.pay, cfv, wide);
        Some(pair)
    }
    #[inline]
    fn together(&self, children: &[Node], reach: [usize; 2], cfv: usize, wide: usize, jobs: &mut Jobs) -> Pair {
        let pair = fold_call(self.g, children, self.trav)?;
        show_pair(jobs, children, pair, self.trav, self.pay, reach[1 - self.trav], cfv, wide);
        Some(pair)
    }
    fn value(&self, jobs: &mut Jobs, rows: &[f32], vals: &mut [f32], _split: bool) {
        self.count_ends(jobs.shows.len() + jobs.folds.len());
        terminals(self.g, self.trav, jobs, rows, vals);
    }
    #[inline]
    fn plays(&self, a: &ActionNode, n: usize, base: &[f32], unpacked: Option<&mut [f32]>, strat: &mut [f32], reach: &mut [f32]) {
        match &self.rule {
            Rule::Learn(on) if on.step.predictive => play_expected(on, a, n, base, unpacked, strat, reach),
            Rule::Answer => come_to_answer(a, a.player == self.trav, n, base, reach),
            _ => street::play(a, n, base, unpacked, strat, reach),
        }
    }
    #[inline(always)]
    fn skips(&self, a: &ActionNode, base: &[f32], strat: &[f32], unpacked: Option<&[f32]>) -> Skipped {
        match &self.rule {
            Rule::Learn(on) => on.prune.map_or(Skipped::default(), |rule| skips(on, rule, a, base, strat, unpacked)),
            _ => Skipped::default(),
        }
    }
    fn update(
        &self,
        decision: &mut ActionNode,
        reach: Reaches<'_, 2>,
        down: DownRows<'_>,
        skipped: Skipped,
        action_values: &mut [f32],
        hand_values: &mut [f32],
    ) {
        let &Ctx { g, trav, rule, pay } = self;
        if let Rule::Answer = rule {
            return write_best(decision, action_values, hand_values);
        }
        add_incentives(g, decision, trav, reach[1 - trav], pay.board, action_values);
        match rule {
            Rule::Learn(on) => update_by_rule(&on, decision, down, skipped, action_values, hand_values),
            Rule::Answer | Rule::None(_) => unreachable!("neither learns"),
        }
    }
}

/// Where a rule that predicts keeps what it remembers of `decision`.
fn remembered<'k>(on: &variants::Ctx<'k>, decision: &ActionNode) -> Option<RwLockWriteGuard<'k, Slot<Remembered>>> {
    on.step.predictive.then(|| on.k.remembered.as_ref().expect("`iterate_with` made the places").slot(decision.id))
}

/// `street::play` of a rule that predicts.
fn play_expected(on: &variants::Ctx<'_>, decision: &ActionNode, hands: usize, base: &[f32], unpacked: Option<&mut [f32]>, strat: &mut [f32], reach: &mut [f32]) {
    let mut kept = remembered(on, decision).expect("a rule that predicts");
    let kept = kept.get_or_insert_default();
    kept.fit(&on.step, decision.children.len(), hands);
    let Memory { prediction, misses_and_moves } = kept.memory();
    let matched = |regrets: &[f32], strat: &mut [f32]| match_expected(regrets, (prediction, misses_and_moves.as_deref()), &on.step, hands, strat);
    street::play_by(decision, base, unpacked, matched, strat, reach)
}

/// A decision of the walker after its children, by any rule.
pub(super) fn update_by_rule(on: &variants::Ctx<'_>, decision: &mut ActionNode, down: DownRows<'_>, skipped: Skipped, action_values: &mut [f32], hand_values: &mut [f32]) {
    let (strategy, unpacked, reach) = down;
    let unknown = on.prune.map(|_| unknown_values(strategy, skipped, action_values, hand_values.len()));
    played_value(action_values, strategy, hand_values);
    let pruned = unknown.as_ref().map(|(hands, entries)| Pruned { skipped_actions: skipped, unknown_hands: hands.as_deref(), unknown_entries: entries });
    if let Some(hands) = pruned.and_then(|pruned| pruned.unknown_hands) {
        hand_values.iter_mut().zip(hands).filter(|(_, &unknown)| unknown).for_each(|(value, _)| *value = f32::NAN);
    }
    let mut kept = remembered(on, decision);
    let memory = kept.as_mut().and_then(|kept| kept.as_deref_mut()).map(Remembered::memory);
    update(decision, (&on.step, on.keeps_sums()), (unpacked, reach), action_values, hand_values, memory, pruned);
}

/// Our actions that no hand plays and that are far enough below each hand's best regret. Never at a locked decision.
fn skips(on: &variants::Ctx<'_>, rule: Pruning, decision: &ActionNode, base: &[f32], strat: &[f32], unpacked: Option<&[f32]>) -> Skipped {
    let Pruning { threshold, unreached, .. } = rule;
    if decision.locked || decision.strategy_lock().is_some() || decision.frozen().is_some() {
        return Skipped::default();
    }
    let hands = base.len();
    let regrets = unpacked.unwrap_or(&decision.regrets);
    let mut best = Buf::copy_of(&regrets[..hands]);
    for row in regrets[hands..].chunks_exact(hands) {
        for (best, &regret) in best.iter_mut().zip(row) {
            *best = best.max(regret);
        }
    }
    let skip = |(strat, regrets): (&[f32], &[f32])| {
        (0..hands).all(|hand| (unreached && base[hand] == 0.0) || (strat[hand] == 0.0 && regrets[hand] <= -threshold * best[hand]))
    };
    let mut skipped = Skipped::of(strat.chunks_exact(hands).zip(regrets.chunks_exact(hands)).map(skip));
    // (A decision no hand of ours reaches: something is walked all the same.)
    if skipped.count() == decision.children.len() {
        skipped = Skipped::default();
    }
    on.k.decisions.fetch_add(1, Relaxed);
    on.k.pruned.fetch_add(skipped.count() as u64, Relaxed);
    skipped
}

/// Queue a showdown. The river's one table is kept for `terminals` (the builder makes one per board).
fn show(s: &mut Jobs, table: &Arc<Showdown>, job: Show) {
    let t = s.table.get_or_insert_with(|| table.clone());
    assert!(
        Arc::ptr_eq(t, table),
        "a river subtree with two showdown tables"
    );
    s.shows.push(job);
}

/// Queue `fold_call`'s two children `(f, sh)` of a decision whose child rows start at `cfv`, as one sweep.
#[allow(clippy::too_many_arguments)]
fn show_pair(
    s: &mut Jobs,
    children: &[Node],
    (f, sh): (usize, usize),
    trav: usize,
    pay: Pay<'_>,
    reach: usize,
    cfv: usize,
    nt: usize,
) {
    let (
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        },
        Node::Showdown {
            pot: sp,
            invested: si,
            table,
            ..
        },
    ) = (&children[f], &children[sh])
    else {
        unreachable!("fold_call gives a fold and a showdown")
    };
    let u = pay.fold(trav, *folder, *pot, *invested);
    show(
        s,
        table,
        Show {
            reach,
            out: cfv + sh * nt,
            coef: pay.showdown(trav, *sp, *si),
            fold: Some((u, cfv + f * nt)),
        },
    );
}

/// The jobs' values into `vals`.
fn terminals(g: &Tables, trav: usize, s: &Jobs, rows: &[f32], vals: &mut [f32]) {
    let (nt, no) = (g.hands[trav].len(), g.hands[1 - trav].len());
    if let Some(t) = s.table.as_deref() {
        for batch in v::batches(&s.shows, v::widest()) {
            match batch.len() {
                1 => {
                    let j = &batch[0];
                    let mut f = j.fold.map(|_| Buf::new(nt));
                    let fold = j.fold.zip(f.as_deref_mut()).map(|((u, _), f)| (u, f));
                    let (cw, cl, cm) = j.coef;
                    showdown_into(
                        g,
                        t,
                        trav,
                        &rows[j.reach..j.reach + no],
                        cw,
                        cl,
                        cm,
                        &mut vals[j.out..j.out + nt],
                        fold,
                    );
                    if let (Some((_, to)), Some(f)) = (j.fold, f) {
                        vals[to..to + nt].copy_from_slice(&f);
                    }
                }
                2 => shows::<2>(g, t, trav, batch, rows, vals),
                3 | 4 => shows::<4>(g, t, trav, batch, rows, vals),
                _ => shows::<8>(g, t, trav, batch, rows, vals),
            }
        }
    }
    for batch in v::batches(&s.folds, v::widest()) {
        match batch.len() {
            1 => fold_into(
                g,
                trav,
                &rows[batch[0].reach..batch[0].reach + no],
                batch[0].u,
                &mut vals[batch[0].out..batch[0].out + nt],
            ),
            2 => folds::<2>(g, trav, batch, rows, vals),
            3 | 4 => folds::<4>(g, trav, batch, rows, vals),
            _ => folds::<8>(g, trav, batch, rows, vals),
        }
    }
}

/// `batch` (at most `K` jobs) in one sweep; spare lanes repeat the last job, unread.
fn shows<const K: usize>(
    g: &Tables,
    t: &Showdown,
    trav: usize,
    batch: &[Show],
    rows: &[f32],
    vals: &mut [f32],
) {
    let (nt, no) = (g.hands[trav].len(), g.hands[1 - trav].len());
    let job = |k: usize| &batch[k.min(batch.len() - 1)];
    let (mut r, mut vb) = (Buf::new(K * no), Buf::new(K * nt));
    let (r, vs) = (r.as_chunks_mut::<K>().0, vb.as_chunks_mut::<K>().0);
    v::interleave::<K>(
        std::array::from_fn(|k| &rows[job(k).reach..job(k).reach + no]),
        r,
    );
    let sums = lanes::showdowns::<K>(g, t, trav, r, std::array::from_fn(|k| job(k).coef), vs);
    v::lanes_to(vs, batch.iter().map(|j| j.out), vals);
    if batch.iter().any(|j| j.fold.is_some()) {
        lanes::fold_of_sums::<K>(
            g,
            trav,
            r,
            &sums,
            std::array::from_fn(|k| job(k).fold.map_or(0.0, |f| f.0)),
            vs,
        );
        if batch.iter().all(|j| j.fold.is_some()) {
            v::lanes_to(vs, batch.iter().map(|j| j.fold.map_or(0, |f| f.1)), vals);
        } else {
            for (k, j) in batch.iter().enumerate() {
                if let Some((_, to)) = j.fold {
                    v::lane(vs, k, &mut vals[to..to + nt]);
                }
            }
        }
    }
}

fn folds<const K: usize>(g: &Tables, trav: usize, batch: &[Fold], rows: &[f32], vals: &mut [f32]) {
    let (nt, no) = (g.hands[trav].len(), g.hands[1 - trav].len());
    let job = |k: usize| &batch[k.min(batch.len() - 1)];
    let (mut r, mut vb) = (Buf::new(K * no), Buf::new(K * nt));
    let (r, vs) = (r.as_chunks_mut::<K>().0, vb.as_chunks_mut::<K>().0);
    v::interleave::<K>(
        std::array::from_fn(|k| &rows[job(k).reach..job(k).reach + no]),
        r,
    );
    lanes::folds::<K>(g, trav, r, std::array::from_fn(|k| job(k).u), vs);
    v::lanes_to(vs, batch.iter().map(|j| j.out), vals);
}

/// `fast::br_walk` through the one loop (`street/measure.rs`).
pub(super) fn br_walk(g: &Tables, node: &Node, trav: usize, reach_o: &[f32], pay: Pay<'_>, how: Measure<'_>, out: &mut [f32]) {
    if no_reach(reach_o) {
        return out.fill(0.0);
    }
    Ctx { g, trav, rule: Rule::None(how.apart), pay }.measure(node, seats(trav, &g.weights[trav], reach_o), [how.worth()], out)
}

impl Measure<'_> {
    pub(super) fn worth(&self) -> Worth {
        if self.avg { Worth::Played } else { Worth::Best }
    }
}

impl Measured<2> for Ctx<'_> {
    fn cards_measured<const K: usize>(&self, node: &Node, reach: Reaches<'_, 2>, ask: [Worth; K], out: &mut [f32]) {
        let Rule::None(apart) = self.rule else { unreachable!("a measuring walk") };
        cards_measured_by(self.g, node, self.trav, reach[1 - self.trav], apart, out, |card, child, reach_o, row| {
            let on = Ctx { pay: self.pay.deal(card), ..*self };
            on.measure(child, seats(self.trav, &self.g.weights[self.trav], reach_o), ask, row)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Game;
    use super::super::walk_before_tests::{br_nodes, walk_k_nodes, walk_nodes};
    use super::*;
    use crate::cards::parse_board;
    use crate::kernel::{set_phases, CfrVariant, Kernel, KernelOptions, PHASE_ROWS};
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn bits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    /// Every decision's stored numbers.
    fn rows(n: &Node, out: &mut Vec<u32>) {
        if let Node::Action(a) = n {
            out.extend(bits(&a.regrets));
            out.extend(bits(&a.strat_sum));
            if let Some(p) = a.packed.as_deref() {
                out.extend(p.regrets.iter().map(|&x| x as u16 as u32));
                out.extend(p.strat.iter().map(|&x| x as u32));
                out.extend(bits(&[p.regret_scale, p.strat_scale]));
            }
            a.children.iter().for_each(|c| rows(c, out));
        }
    }

    fn river(board: &str, compressed: bool) -> Game {
        let mut cfg = TreeConfig {
            board: parse_board(board).unwrap(),
            pot: 1000.0,
            eff_stack: 2500.0,
            cap: 3,
            ..Default::default()
        };
        for p in 0..2 {
            cfg.sizes[p][2].bet = vec![33.0, 75.0];
            cfg.sizes[p][2].raise = vec![60.0];
            cfg.sizes[p][2].allin = true;
        }
        let oop = Range::parse(
            "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,98s,87s,76s,65s,A9o-A7o,KTo,QJo",
        )
        .unwrap();
        let ip = Range::parse("22+,A2s+,K9s+,Q9s+,JTs,T9s,65s,54s,ATo+,KQo").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.set_compression(compressed);
        g
    }

    /// The phases against the node-by-node walks, both players, iteration by iteration: node values, every stored
    /// regret and sum, best-response and average values. DCFR and another rule (DCFR+), both storages, a rake, a utility, a range
    /// locked to never bet (so subtrees go unreached), boards with ties (a board that plays).
    #[test]
    fn river_phases_give_the_recursive_bits() {
        let its = if cfg!(miri) { 2 } else { 25 };
        for (case, board) in [
            "Kh 7d 2c 5s 9h",
            "8h 8d 3c 3s Ah",
            "Ts Js Qs Ks As",
            "Qh 9h 4h 2h 7c",
        ]
        .into_iter()
        .enumerate()
        {
            for (compressed, variant) in [
                (false, None),
                (true, None),
                (false, Some(CfrVariant::DcfrPlus)),
                (true, Some(CfrVariant::DcfrPlus)),
            ] {
                let kernel = Kernel::new(KernelOptions {
                    variant: variant.unwrap_or_default(),
                    ..Default::default()
                });
                if compressed && case == 3 {
                    continue; // locks need f32 storage
                }
                let (mut a, mut b) = (river(board, compressed), river(board, compressed));
                for g in [&mut a, &mut b] {
                    match case {
                        1 => g.rake_fraction = 0.05,
                        2 => g
                            .set_icm([4000.0, 3000.0], &[2000.0], &[50.0, 30.0, 20.0])
                            .unwrap(),
                        3 => {
                            // OOP always checks: its bets' subtrees are unreached for IP.
                            let (_, st) = g.strategy_at("r:0").unwrap();
                            let n = g.t.hands[0].len();
                            let lock: Vec<f32> = (0..st.len())
                                .map(|i| if i < n { 1.0 } else { 0.0 })
                                .collect();
                            g.lock_strategy("r:0", &lock, None).unwrap();
                        }
                        _ => {}
                    }
                }
                for t in 1..=its {
                    // Both widths on every target, whatever its default.
                    v::WIDEST_NOW.set([4, 8][t as usize % 2]);
                    for trav in 0..2 {
                        let d = CfrVariant::Dcfr.step(t);
                        let n = a.t.hands[trav].len();
                        let (mut va, mut vb) = (vec![1.0f32; n], vec![2.0f32; n]);
                        let run = |g: &mut Game, out: &mut [f32], phases: bool| {
                            let payoff = g.payoff.clone();
                            let kind = match payoff.as_deref() {
                                Some(t) => super::super::PayKind::Table(t),
                                None => super::super::PayKind::Chips(
                                    super::super::Rake {
                                        fraction: g.rake_fraction,
                                        cap: g.rake_cap,
                                    },
                                    g.rake_folds,
                                ),
                            };
                            let pay = Pay::new(kind, &g.cfg.board);
                            let (rt, ro) = (&g.t.weights[trav], &g.t.weights[1 - trav]);
                            let k = variants::Ctx::unpruned(&kernel, t);
                            match (variant.is_some(), phases) {
                                (_, true) => walk(&g.t, &mut g.root, trav, rt, ro, k, pay, out),
                                (false, false) => node_by_node(|| {
                                    walk_nodes(&g.t, &mut g.root, trav, rt, ro, d, pay, out)
                                }),
                                (true, false) => node_by_node(|| {
                                    walk_k_nodes(&g.t, &mut g.root, trav, rt, ro, k, pay, out)
                                }),
                            }
                            let mut more = vec![];
                            for avg in [false, true] {
                                let mut v = vec![3.0f32; n];
                                let (g, ro) = (&*g, &g.t.weights[1 - trav]);
                                if phases {
                                    br_walk(&g.t, &g.root, trav, ro, pay, Measure { avg, apart: &Default::default() }, &mut v)
                                } else {
                                    let how = super::super::Measure { avg, apart: &Default::default() };
                                    node_by_node(|| br_nodes(&g.t, &g.root, trav, ro, pay, how, &mut v))
                                }
                                more.extend(bits(&v));
                            }
                            more
                        };
                        let ba = run(&mut a, &mut va, true);
                        let bb = run(&mut b, &mut vb, false);
                        assert_eq!(bits(&va), bits(&vb), "values: board {board}, 16-bit {compressed}, {variant:?}, iteration {t}, player {trav}");
                        assert_eq!(ba, bb, "best response / average: board {board}, 16-bit {compressed}, {variant:?}, iteration {t}, player {trav}");
                        let (mut ra, mut rb) = (vec![], vec![]);
                        rows(&a.root, &mut ra);
                        rows(&b.root, &mut rb);
                        assert!(ra == rb, "stored rows: board {board}, 16-bit {compressed}, {variant:?}, iteration {t}, player {trav}");
                        assert!(ra.iter().any(|&x| x != 0));
                    }
                }
            }
        }
    }

    /// A river too large for the scratch (`PHASE_ROWS`) goes node by node until its subtrees fit: the same bits, and a
    /// scratch within the bound.
    #[test]
    fn large_rivers_are_walked_in_parts() {
        // Whatever the target's default or the environment: else both sides go node by node.
        set_phases(true);
        let make = || {
            let mut cfg = TreeConfig {
                board: parse_board("Kh 7d 2c 5s 9h").unwrap(),
                pot: 1000.0,
                eff_stack: 100_000.0,
                cap: 4,
                ..Default::default()
            };
            for p in 0..2 {
                cfg.sizes[p][2].bet = vec![33.0, 75.0, 130.0];
                cfg.sizes[p][2].raise = vec![33.0, 75.0, 130.0];
                cfg.sizes[p][2].allin = true;
            }
            let r = Range::parse("AA,77,KQs,KJo,QJs,T8s,65s,A5s").unwrap();
            let mut g = Game::new(cfg, [&r, &r]).unwrap();
            g.set_compression(true);
            g
        };
        let (mut a, mut b) = (make(), make());
        let Node::Action(root) = &a.root else {
            unreachable!()
        };
        assert!(
            !street::fits(&a.root)
                && root
                    .children
                    .iter()
                    .any(|c| matches!(c, Node::Action(_)) && street::fits(c))
        );
        let n = a.t.hands[0].len();
        let d = CfrVariant::Dcfr.step(1);
        for trav in [0, 1, 0, 1] {
            let (mut va, mut vb) = (vec![1.0f32; n], vec![2.0f32; n]);
            let run = |g: &mut Game, out: &mut [f32]| {
                let pay = Pay::new(
                    super::super::PayKind::Chips(
                        super::super::Rake {
                            fraction: 0.0,
                            cap: 0.0,
                        },
                        false,
                    ),
                    &g.cfg.board,
                );
                let (rt, ro) = (&g.t.weights[trav], &g.t.weights[1 - trav]);
                if is_node_by_node() {
                    walk_nodes(&g.t, &mut g.root, trav, rt, ro, d, pay, out);
                } else {
                    walk(&g.t, &mut g.root, trav, rt, ro, variants::Ctx::unpruned(&Kernel::default(), 1), pay, out);
                }
                let mut br = vec![3.0f32; n];
                (if is_node_by_node() { br_nodes } else { br_walk })(&g.t, &g.root, trav, ro, pay, super::super::Measure { avg: false, apart: &Default::default() }, &mut br);
                bits(&br)
            };
            SCRATCH.set(None);
            // The root goes node by node, its children in phases.
            let ba = run(&mut a, &mut va);
            let [rows_kept, vals, dec] = SCRATCH.take().expect("a subtree in phases").sizes();
            assert!(rows_kept <= (2 * PHASE_ROWS + 2) * n && vals <= (PHASE_ROWS + 1) * n && dec <= PHASE_ROWS * n);
            let bb = node_by_node(|| run(&mut b, &mut vb));
            assert_eq!((bits(&va), ba), (bits(&vb), bb), "player {trav}");
            let (mut ra, mut rb) = (vec![], vec![]);
            rows(&a.root, &mut ra);
            rows(&b.root, &mut rb);
            assert!(
                ra == rb && ra.iter().any(|&x| x != 0),
                "stored rows, player {trav}"
            );
        }
    }

    /// Each lane of the kernels against its own single call, bit for bit: random reaches with zeros, one lane without
    /// any reach, payoffs of both signs, 2 and 4 lanes, with the fold row.
    #[test]
    fn lanes_give_the_single_bits() {
        fn check<const K: usize>(
            g: &Game,
            t: &Showdown,
            trav: usize,
            next: &mut impl FnMut() -> u64,
        ) {
            let (nt, no) = (g.t.hands[trav].len(), g.t.hands[1 - trav].len());
            let empty = (next() % (2 * K as u64)) as usize;
            let reach: [Vec<f32>; K] = std::array::from_fn(|k| {
                (0..no)
                    .map(|_| {
                        if k == empty || next().is_multiple_of(4) {
                            0.0
                        } else {
                            (next() % 1000) as f32 / 997.0
                        }
                    })
                    .collect()
            });
            let coef: [(f64, f64, f64); K] = std::array::from_fn(|_| {
                (
                    next() as f64 % 300.0 - 150.0,
                    next() as f64 % 300.0 - 150.0,
                    next() as f64 % 90.0 - 45.0,
                )
            });
            let u: [f64; K] = std::array::from_fn(|_| next() as f64 % 200.0 - 100.0);
            let mut r = vec![[0.0f32; K]; no];
            v::interleave(std::array::from_fn(|k| &reach[k][..]), &mut r);
            let (mut show, mut pair, mut fold) = (
                vec![[1.0f32; K]; nt],
                vec![[1.0f32; K]; nt],
                vec![[1.0f32; K]; nt],
            );
            let sums = lanes::showdowns::<K>(&g.t, t, trav, &r, coef, &mut show);
            lanes::fold_of_sums::<K>(&g.t, trav, &r, &sums, u, &mut pair);
            lanes::folds::<K>(&g.t, trav, &r, u, &mut fold);
            for k in 0..K {
                let (mut a, mut f, mut o) = (vec![2.0f32; nt], vec![2.0f32; nt], vec![2.0f32; nt]);
                let (cw, cl, cm) = coef[k];
                showdown_into(
                    &g.t,
                    t,
                    trav,
                    &reach[k],
                    cw,
                    cl,
                    cm,
                    &mut a,
                    Some((u[k], &mut f)),
                );
                for (lanes, one) in [(&show, &a), (&pair, &f)] {
                    v::lane(lanes, k, &mut o);
                    assert_eq!(bits(&o), bits(one), "lane {k} of {K}");
                }
                fold_into(&g.t, trav, &reach[k], u[k], &mut a);
                v::lane(&fold, k, &mut o);
                assert_eq!(bits(&o), bits(&a), "fold, lane {k} of {K}");
            }
        }
        fn table(n: &Node) -> Option<&Arc<Showdown>> {
            match n {
                Node::Showdown { table, .. } => Some(table),
                Node::Action(a) => a.children.iter().find_map(table),
                _ => None,
            }
        }
        let mut seed = 0x1a9e5_u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 33
        };
        for board in ["Kh 7d 2c 5s 9h", "8h 8d 3c 3s Ah", "Ts Js Qs Ks As"] {
            let g = river(board, false);
            let t = table(&g.root).unwrap();
            for _ in 0..if cfg!(miri) { 1 } else { 40 } {
                for trav in 0..2 {
                    check::<2>(&g, t, trav, &mut next);
                    check::<4>(&g, t, trav, &mut next);
                    check::<8>(&g, t, trav, &mut next);
                }
            }
        }
    }
}
