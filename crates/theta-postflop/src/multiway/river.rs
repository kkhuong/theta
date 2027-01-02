//! Two to four players in the one loop (`street.rs`): what an end is worth, how a card is dealt, and a street's ends valued several at a time (`lanes.rs`,
//! three players; grouped by kernel). The measuring walk (`worth`, `street/measure.rs`) has the same
//! phases. The bits are the node-by-node walk's (`river_phases_give_the_recursive_bits`, `walk_before_tests.rs`), but for the ends that a
//! round of the solve counts by the weights of pairs (`Walk::goes_by_pairs`): their last digits are others.
//!
//! Before the river the deals wait until the way down is done. A deal with decisions is a walk of its own for each card; the all-ins of the street's lines are
//! valued together, board by board (`runouts.rs` has the boards), so that they share sweeps: alone, each has a table to itself. `price_all_in` does the same
//! for one all-in, whoever walks and for any number of players. Safe code only.

use std::cell::{Cell, RefCell};

use rayon::prelude::*;

use super::lanes;
use super::runouts::{self, Final, Part};
use super::scratch::Buf;
use super::showdown::{is_one_number, Route, Terminal};
use super::solver::{chance_factor, chance_sum, terminal_refs, Ctx, Disc, PAR_WORK};
use super::tree::{ActionNode, Node, TerminalNode, MAX_PLAYERS};
use crate::simd::v;
use crate::solver::Discount;
use crate::street::learn::{update, Memory};
use crate::street::measure::{best_actions, come_to_answer, deal_apart, each_row, repeat, Measured, Worth};
use crate::street::{self, take};
use crate::tree::Mirror;
use crate::twins::{self, Own};

/// Players of the lane kernels.
const LANE_PLAYERS: usize = 3;

/// A terminal to value: its table, each player's reach (offsets into `Scratch::reach`), where its values go
/// (`Scratch::vals`) and its kernel.
struct Job {
    pay: u32,
    river: u32,
    reach: [usize; MAX_PLAYERS],
    out: usize,
    route: Route,
}

/// What the all-ins of one board are priced in (`Walk::showdowns`), kept per thread; stale contents.
#[derive(Default)]
struct Scratch {
    reach: Vec<f32>,
    vals: Vec<f32>,
    jobs: Vec<Job>,
}

#[cfg(test)]
thread_local! {
    /// This thread walks node by node (the tests' reference; their trees are small enough for one thread).
    static OFF: Cell<bool> = const { Cell::new(false) };
}

/// One batch's buffers: the kernels', the interleaved reaches of the two opponents, the values.
struct Wide<const K: usize> {
    lanes: lanes::Scratch<K>,
    reach: [Vec<[f32; K]>; 2],
    out: Vec<[f32; K]>,
}
type Slot<const K: usize> = Cell<Option<Box<Wide<K>>>>;

thread_local! {
    // A stack: a thread that waits for its batches or its river deals may start another walk, which takes the next one.
    #[allow(clippy::vec_box)] // moved in and out at every walk
    static SCRATCH: RefCell<Vec<Box<Scratch>>> = const { RefCell::new(Vec::new()) };
    #[allow(clippy::vec_box)]
    static ROUNDS: RefCell<Vec<Box<street::Scratch<Vec<Job>>>>> = const { RefCell::new(Vec::new()) };
    static WIDE4: Slot<4> = const { Cell::new(None) };
    static WIDE8: Slot<8> = const { Cell::new(None) };
}

/// A deal put off to the end of the way down, or (`C` a payoff) an all-in among them.
type Deal<C> = street::Deal<MAX_PLAYERS, C>;

/// The all-ins of `deals`, by their payoffs, and the other deals.
fn all_ins_apart<const N: usize, C>(deals: Vec<street::Deal<N, C>>, node: impl Fn(&C) -> &Node) -> (Vec<Deal<u32>>, Vec<street::Deal<N, C>>) {
    let (mut ends, mut open) = (vec![], vec![]);
    for d in deals {
        match runouts::all_in_payoff(node(&d.node)) {
            Some(pay) => ends.push(Deal { node: pay, reach: std::array::from_fn(|p| d.reach.get(p).copied().unwrap_or(0)), out: d.out }),
            None => open.push(d),
        }
    }
    (ends, open)
}

/// Prices `node` for `trav` into `out` if it is an all-in before the river; whether it is one.
pub(super) fn price_all_in(ctx: &Ctx, node: &Node, trav: usize, reach: &[&[f32]], out: &mut [f32], board: u64, purpose: Purpose) -> bool {
    let Some(pay) = runouts::all_in_payoff(node) else { return false };
    let mut at = 0;
    let end = Deal {
        node: pay,
        reach: std::array::from_fn(|p| {
            let start = at;
            at += reach.get(p).map_or(0, |r| r.len());
            start
        }),
        out: 0,
    };
    Walk { ctx, trav, board, purpose }.runouts(&[end], &reach.concat(), out, node.work() > PAR_WORK);
    true
}

/// `f` of each item, across threads when `par`, in order.
fn each<T: Send, R: Send>(items: Vec<T>, par: bool, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    if par {
        items.into_par_iter().map(&f).collect()
    } else {
        items.into_iter().map(f).collect()
    }
}

/// What a walk is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// A round of the solver: suit twins play alike (`ActionNode::tie`), so one stands for the other without asking.
    Learn,
    /// What the strategies are worth: where an opponent plays suit twins apart each is valued on its own (`twins::left_out`).
    Measure,
}

#[derive(Clone, Copy)]
struct Walk<'a> {
    ctx: &'a Ctx,
    trav: usize,
    board: u64,
    purpose: Purpose,
}

/// A player's walk in a round, for the one loop (`street.rs`).
struct Round<'a> {
    walk: Walk<'a>,
    rule: Rule,
}

/// What a walk does at the player's decisions.
#[derive(Clone, Copy)]
enum Rule {
    /// A round's update.
    Learn(Disc),
    /// His best answer to what the others play on average is written into his average strategy.
    Answer,
    /// Nothing: it measures.
    Measure,
}

/// `trav`'s values at `node` into `out`, his regrets and strategy sums updated.
pub(super) fn learn_round(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[&[f32]], out: &mut [f32], d: Disc, board: u64) {
    change(&Round { walk: Walk { ctx, trav, board, purpose: Purpose::Learn }, rule: Rule::Learn(d) }, node, reach, out)
}

/// `trav`'s best answer to the others' average strategies, written into his; what it is worth to each of his hands into `out`.
pub(super) fn walk_to_answer(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[Vec<f32>], out: &mut [f32], board: u64) {
    let every_hand = vec![1.0; out.len()];
    let reach: Vec<&[f32]> = (0..ctx.n).map(|p| if p == trav { &every_hand[..] } else { &reach[p][..] }).collect();
    change(&Round { walk: Walk { ctx, trav, board, purpose: Purpose::Measure }, rule: Rule::Answer }, node, &reach, out)
}

fn change(round: &Round<'_>, node: &mut Node, reach: &[&[f32]], out: &mut [f32]) {
    match *reach {
        [a, b] => street::enter(round, node, [a, b], out),
        [a, b, c] => street::enter(round, node, [a, b, c], out),
        [a, b, c, e] => street::enter(round, node, [a, b, c, e], out),
        _ => unreachable!("a tree has two to four players"),
    }
}

impl Round<'_> {
    /// `f` of this walk behind `card`, with everybody's reach there, into the row of values: 0 for the hands the card takes.
    fn behind<const N: usize>(&self, card: u8, reach: street::Reaches<'_, N>, row: &mut [f32], f: impl FnOnce(&Self, street::Reaches<'_, N>, &mut [f32])) {
        let Walk { ctx, trav, board, .. } = self.walk;
        let dealt: [street::Buf; N] = std::array::from_fn(|p| {
            let mut r = street::Buf::copy_of(reach[p]);
            ctx.take_out(p, card, &mut r);
            r
        });
        f(&Round { walk: Walk { board: board | 1 << card, ..self.walk }, rule: self.rule }, std::array::from_fn(|p| &dealt[p][..]), row);
        row.chunks_exact_mut(ctx.hands[trav].len()).for_each(|row| ctx.take_out(trav, card, row));
    }
}

impl Round<'_> {
    /// What the walker's hands are worth at `child`, behind `card`.
    fn measure_behind<const N: usize, const K: usize>(&self, child: &Node, card: u8, reach: street::Reaches<'_, N>, ask: [Worth; K], row: &mut [f32]) {
        self.behind(card, reach, row, |on, reach, row| {
            if street::all_come(&reach, self.walk.trav) {
                on.measure(child, reach, ask, row)
            } else {
                row.fill(0.0)
            }
        });
    }
}

impl<const N: usize> street::Game<N> for Round<'_> {
    const DISCOUNTS_WHERE_NOBODY_COMES: bool = false;
    type Node = Node;
    type Jobs = Vec<Job>;
    fn walker(&self) -> usize {
        self.walk.trav
    }
    fn hands(&self, player: usize) -> usize {
        self.walk.ctx.hands[player].len()
    }
    fn scratch(&self) -> Box<street::Scratch<Vec<Job>>> {
        let mut s = ROUNDS.with_borrow_mut(Vec::pop).unwrap_or_default();
        s.jobs.clear();
        s
    }
    fn put_back(&self, scratch: Box<street::Scratch<Vec<Job>>>) {
        ROUNDS.with_borrow_mut(|v| v.push(scratch));
    }
    fn end(&self, node: &Node, rows: &[f32], reach: [usize; N], out: usize, jobs: &mut Vec<Job>) -> bool {
        let Walk { ctx, trav, board, .. } = self.walk;
        let Some(t) = ctx.end_for(node, trav) else { return false };
        let refs: street::Reaches<'_, N> = street::rows_of(self, rows, reach);
        let route = ctx.terminal_route(&t, trav, &refs, board);
        jobs.push(Job { pay: t.pay, river: t.river, reach: std::array::from_fn(|p| reach.get(p).copied().unwrap_or(0)), out, route });
        true
    }
    fn plays(&self, a: &ActionNode, n: usize, base: &[f32], unpacked: Option<&mut [f32]>, strat: &mut [f32], reach: &mut [f32]) {
        match &self.rule {
            Rule::Learn(Disc { step, .. }) if step.predictive => street::play_by(a, base, unpacked, |regrets, strat| a.match_expected(regrets, n, step, strat), strat, reach),
            Rule::Answer => come_to_answer(a, a.player == self.walk.trav, n, base, reach),
            _ => street::play(a, n, base, unpacked, strat, reach),
        }
    }
    /// Every street from three players on: a street's all-ins share their sweeps. Four players go node by node where a decision is worth several threads: in
    /// phases its street's decisions sit on one (a turn 4 % slower on 4 threads, results/one_loop_2027-01-01). Two players have no lanes here, nothing to
    /// share; bunching weights scale reaches end by end.
    fn in_phases(&self, node: &Node) -> bool {
        #[cfg(test)]
        if OFF.get() {
            return false;
        }
        let Node::Action(a) = node else { return false };
        let threads_pay = N > LANE_PLAYERS && a.work > PAR_WORK && rayon::current_num_threads() > 1;
        N >= LANE_PLAYERS && !threads_pay && self.walk.ctx.bunching.is_none() && crate::kernel::phases()
    }
    fn splits(&self, a: &ActionNode) -> bool {
        a.work > PAR_WORK
    }
    fn nothing_to_learn(&self, node: &Node) -> bool {
        matches!(node, Node::Terminal(_)) || node.has_folded(self.walk.trav) || runouts::all_in_payoff(node).is_some()
    }
    fn value_now(&self, node: &Node, reach: street::Reaches<'_, N>, out: &mut [f32]) -> bool {
        let Walk { ctx, trav, board, purpose } = self.walk;
        // (One end can take seconds: `showdown/hardly_dealt.rs`.)
        if ctx.given_up() {
            out.fill(0.0);
            return true;
        }
        if let Some(t) = ctx.end_for(node, trav) {
            terminal_refs(ctx, &t, trav, &reach, out, board);
            return true;
        }
        price_all_in(ctx, node, trav, &reach, out, board, purpose)
    }
    fn cards(&self, node: &mut Node, reach: street::Reaches<'_, N>, out: &mut [f32]) {
        let Walk { ctx, trav, board, .. } = self.walk;
        let Node::Chance(c) = node else { unreachable!("neither a decision nor an end") };
        let c = &mut **c;
        let one = |(row, (child, &card)): (&mut [f32], (&mut Node, &u8))| self.behind(card, reach, row, |on, reach, row| street::enter(on, child, reach, row));
        let nt = out.len();
        let mut rows = street::Buf::new(c.children.len() * nt);
        if c.work > PAR_WORK {
            rows.par_chunks_mut(nt).zip(c.children.par_iter_mut().zip(c.cards.par_iter())).for_each(one);
        } else {
            rows.chunks_mut(nt).zip(c.children.iter_mut().zip(c.cards.iter())).for_each(one);
        }
        // (A left-out card plays the answer just written for its twin.)
        let own = match self.rule {
            Rule::Answer if !c.iso.is_empty() => ctx.left_out(c, trav, &reach.map(<[f32]>::to_vec), |child, card, reach| {
                let mut row = street::Buf::new(nt);
                let reach: street::Reaches<'_, N> = std::array::from_fn(|p| &reach[p][..]);
                self.measure_behind(child, card, reach, [Worth::Played], &mut row);
                row
            }),
            _ => Own::NONE,
        };
        chance_sum(ctx, c, trav, |i| &rows[i * nt..(i + 1) * nt], |i| own.row(i).map(|r| &r[..]), out);
        let f = chance_factor(ctx, board);
        out.iter_mut().for_each(|o| *o *= f);
    }
    fn value(&self, jobs: &mut Vec<Job>, rows: &[f32], vals: &mut [f32], split: bool) {
        self.walk.value_ends(jobs, rows, vals, split);
    }
    fn deal(&self, deals: Vec<street::Deal<N, &mut Node>>, rows: &[f32], vals: &mut [f32], split: bool) {
        let (ends, open) = all_ins_apart(deals, |n| n);
        self.walk.runouts(&ends, rows, vals, split);
        street::deal_apart(self, open, rows, vals, split);
    }
    fn update(
        &self,
        decision: &mut ActionNode,
        _reach: street::Reaches<'_, N>,
        down: street::DownRows<'_>,
        _skipped: street::Skipped,
        action_values: &mut [f32],
        hand_values: &mut [f32],
    ) {
        let rule = match self.rule {
            Rule::Learn(rule) => rule,
            Rule::Answer => return write_answer(decision, action_values, hand_values),
            Rule::Measure => unreachable!("a measuring walk changes nothing"),
        };
        let step = rule.step;
        if rule.is_plain() {
            street::learn(decision, Discount { pos: step.pos, neg: step.neg, strat: step.strat }, down, action_values, hand_values);
            decision.tie();
        } else {
            let (strategy, unpacked, reach) = down;
            street::played_value(action_values, strategy, hand_values);
            let (entries, hands) = (action_values.len(), hand_values.len());
            let (mut prediction, mut misses_and_moves) = (std::mem::take(&mut decision.pred), std::mem::take(&mut decision.acc));
            if step.predictive && prediction.len() != entries {
                prediction = vec![0.0; entries];
            }
            if step.adaptive.is_some() && misses_and_moves.len() != 2 * hands {
                misses_and_moves = vec![0.0; 2 * hands];
            }
            // The first round counts, against a prediction of 0, as with two players and in the
            // paper (arXiv 2503.12770, eq. 10: the sums start at round 1, with r^0 = 0).
            let memory = step.predictive.then(|| Memory {
                prediction: &mut prediction,
                misses_and_moves: step.adaptive.is_some().then_some(&mut misses_and_moves[..]),
            });
            update(decision, (&step, rule.sums), (unpacked, reach), action_values, hand_values, memory, None);
            (decision.pred, decision.acc) = (prediction, misses_and_moves);
            decision.tie();
        }
    }
}

/// At a decision of the player: per hand the action of highest value, written into his strategy sums as a pure row where no lock holds the hand.
fn write_answer(decision: &mut ActionNode, action_values: &[f32], hand_values: &mut [f32]) {
    let mut best = best_actions(decision, action_values, hand_values);
    let (hands, actions) = (hand_values.len(), decision.actions.len());
    let locked: Vec<bool> = (0..hands).map(|hand| decision.locked(hand)).collect();
    // Suit twins are written alike (`update` ties them), so where the others play them apart the second plays what is best for the first.
    // A nodelocked first plays its lock, but the others still get its row: they take what is best for the first of them that is free.
    let mut lead: Vec<usize> = (0..hands).collect();
    for &(hand, first) in decision.twins.iter().flat_map(|twins| &twins.pairs) {
        let (hand, first) = (hand as usize, first as usize);
        if locked[hand] {
            continue;
        }
        if locked[first] && lead[first] == first {
            lead[first] = hand;
            best[first] = best[hand];
        }
        best[hand] = best[first];
        hand_values[hand] = action_values[best[hand] * hands + hand];
    }
    decision.update(|_, strat_sum| {
        for hand in (0..hands).filter(|&hand| !locked[hand] || lead[hand] != hand) {
            for action in 0..actions {
                strat_sum[action * hands + hand] = (action == best[hand]) as u8 as f32;
            }
        }
    });
}

impl<const N: usize> Measured<N> for Round<'_> {
    fn cards_measured<const K: usize>(&self, node: &Node, reach: street::Reaches<'_, N>, ask: [Worth; K], out: &mut [f32]) {
        let Walk { ctx, trav, board, .. } = self.walk;
        let Node::Chance(c) = node else { unreachable!("neither a decision nor an end") };
        let nt = ctx.hands[trav].len();
        let wide = K * nt;
        let one = |child: &Node, card: u8, reach: street::Reaches<'_, N>, row: &mut [f32]| self.measure_behind(child, card, reach, ask, row);
        let mut rows = street::Buf::new(c.children.len() * wide);
        each_row(&mut rows, wide, &c.children, c.work > PAR_WORK, |i, child, row| one(child, c.cards[i], reach, row));
        let own = if c.iso.is_empty() {
            Own::NONE
        } else {
            ctx.left_out(c, trav, &reach.map(<[f32]>::to_vec), |child, card, reach| {
                let mut row = street::Buf::new(wide);
                one(child, card, std::array::from_fn(|p| &reach[p][..]), &mut row);
                row
            })
        };
        let f = chance_factor(ctx, board);
        for (k, out) in out.chunks_exact_mut(nt).enumerate() {
            let part = k * nt..(k + 1) * nt;
            chance_sum(ctx, c, trav, |i| &rows[i * wide..][part.clone()], |i| own.row(i).map(|r| &r[part.clone()]), out);
            out.iter_mut().for_each(|o| *o *= f);
        }
    }
    fn deal_measured<const K: usize>(&self, deals: Vec<street::Deal<N, &Node>>, ask: [Worth; K], rows: &[f32], vals: &mut [f32], split: bool) {
        let nt = self.walk.hands(self.walk.trav);
        let (ends, open) = all_ins_apart(deals, |n| n);
        self.walk.runouts(&ends, rows, vals, split);
        ends.iter().for_each(|end| repeat::<K>(&mut vals[end.out..end.out + K * nt]));
        deal_apart(self, open, ask, rows, vals, split);
    }
}

/// The worth of `node` to `trav` under the average strategies, `K` rows of his hands.
pub(super) fn worth<const K: usize>(ctx: &Ctx, node: &Node, trav: usize, reach: &[Vec<f32>], ask: [Worth; K], out: &mut [f32], board: u64) {
    if (0..reach.len()).any(|p| p != trav && street::no_reach(&reach[p])) {
        return out.fill(0.0);
    }
    let round = Round { walk: Walk { ctx, trav, board, purpose: Purpose::Measure }, rule: Rule::Measure };
    match reach {
        [a, b] => round.measure(node, [&a[..], b], ask, out),
        [a, b, c] => round.measure(node, [&a[..], b, c], ask, out),
        [a, b, c, e] => round.measure(node, [&a[..], b, c, e], ask, out),
        _ => unreachable!("a tree has two to four players"),
    }
}

impl Walk<'_> {
    fn hands(&self, p: usize) -> usize {
        self.ctx.hands.get(p).map_or(0, Vec::len)
    }

    fn refs<'r>(&self, reach: &'r [f32], at: [usize; MAX_PLAYERS]) -> [&'r [f32]; MAX_PLAYERS] {
        std::array::from_fn(|p| &reach[at[p]..at[p] + self.hands(p)])
    }

    /// The values of the all-ins before the river `ends` (their payoffs, `TerminalNode::pay`) into `vals`, board by board (`Ctx::runouts`): a board's
    /// showdowns of every line are jobs of one river, so that they share sweeps.
    fn runouts(&self, ends: &[Deal<u32>], reach: &[f32], vals: &mut [f32], par: bool) {
        if ends.is_empty() {
            return;
        }
        let ctx = self.ctx;
        let nt = self.hands(self.trav);
        if ctx.given_up() {
            ends.iter().for_each(|end| vals[end.out..end.out + nt].fill(0.0));
            return;
        }
        if let Some(kept) = ctx.kept_on(self.board) {
            let worth = each(ends.iter().collect(), par, |end: &Deal<u32>| {
                let (pay, mut worth) = (end.node as usize, Buf::uninit(nt));
                kept.worth(end.node, &ctx.folded[pay], &ctx.payoffs[pay], self.trav, &self.refs(reach, end.reach)[..ctx.n], &mut worth);
                worth
            });
            ends.iter().zip(worth).for_each(|(end, worth)| vals[end.out..end.out + nt].copy_from_slice(&worth));
            return;
        }
        let runouts = &ctx.runouts[&self.board];
        let parts = each(runouts.parts.iter().collect(), par, |part: &Part| {
            let finals = each(part.finals.iter().collect(), par, |end: &Final| {
                let w = Walk { board: end.board, ..*self };
                w.showdowns(ends, end, reach)
            });
            let mut sums = Buf::zeroed(ends.len() * nt);
            for (k, (end, sum)) in ends.iter().zip(sums.chunks_exact_mut(nt)).enumerate() {
                let row = |i: usize| &finals[i][k * nt..(k + 1) * nt];
                let own = match self.purpose {
                    Purpose::Learn => Own::NONE,
                    Purpose::Measure => self.left_out(part, end, reach),
                };
                sum.copy_from_slice(row(0));
                for i in 1..finals.len() {
                    sum.iter_mut().zip(row(i)).for_each(|(o, &x)| *o += x);
                }
                for (i, twin) in part.twins.iter().enumerate() {
                    let v = own.row(i).map_or(row(twin.of), |r| &r[..]);
                    sum.iter_mut().zip(ctx.suits.hands(twin.renaming, self.trav)).for_each(|(o, &h)| *o += v[h as usize]);
                }
            }
            sums
        });
        let mut factor = runouts.orders;
        let mut board = self.board;
        for &card in &runouts.parts[0].finals[0].cards {
            factor *= chance_factor(ctx, board);
            board |= 1 << card;
        }
        for (k, end) in ends.iter().enumerate() {
            let out = &mut vals[end.out..end.out + nt];
            out.copy_from_slice(&parts[0][k * nt..(k + 1) * nt]);
            for sums in &parts[1..] {
                out.iter_mut().zip(&sums[k * nt..(k + 1) * nt]).for_each(|(o, &x)| *o += x);
            }
            out.iter_mut().for_each(|o| *o *= factor);
        }
    }

    /// The values of the all-ins `ends` on one board (`self.board`), one row of hands after the other; 0 for hands the board's cards take.
    fn showdowns(&self, ends: &[Deal<u32>], on: &Final, reach: &[f32]) -> Vec<f32> {
        let ctx = self.ctx;
        let nt = self.hands(self.trav);
        let mut s = SCRATCH.with_borrow_mut(|s| s.pop()).unwrap_or_default();
        s.jobs.clear();
        let mut used = 0;
        if s.vals.len() < ends.len() * nt {
            s.vals.resize(ends.len() * nt, 0.0);
        }
        for (k, end) in ends.iter().enumerate() {
            let at = std::array::from_fn(|p| {
                let n = self.hands(p);
                let at = take(&mut s.reach, &mut used, n);
                let row = &mut s.reach[at..at + n];
                row.copy_from_slice(&reach[end.reach[p]..end.reach[p] + n]);
                if p < ctx.n {
                    on.cards.iter().for_each(|&card| ctx.take_out(p, card, row));
                }
                at
            });
            let t = TerminalNode { pay: end.node, river: on.river, active: 0 };
            let route = ctx.terminal_route(&t, self.trav, &self.refs(&s.reach, at)[..ctx.n], self.board);
            s.jobs.push(Job { pay: end.node, river: on.river, reach: at, out: k * nt, route });
        }
        let Scratch { reach: rows, vals, jobs } = &mut *s;
        self.value_ends(jobs, rows, vals, false);
        let mut out = s.vals[..ends.len() * nt].to_vec();
        out.chunks_exact_mut(nt).for_each(|row| on.cards.iter().for_each(|&card| ctx.take_out(self.trav, card, row)));
        SCRATCH.with_borrow_mut(|v| v.push(s));
        out
    }

    /// The boards of `part` whose twin does not stand for them, because an opponent comes to this all-in in another way with the twins of a hand.
    fn left_out(&self, part: &Part, end: &Deal<u32>, reach: &[f32]) -> Own<Vec<f32>> {
        let ctx = self.ctx;
        let twins = part.twins.iter().map(|t| Mirror { card: part.finals[t.of].cards[0], rep: t.of, pair: t.renaming });
        let others: Vec<usize> = (0..ctx.n).filter(|&p| p != self.trav).collect();
        let refs = self.refs(reach, end.reach);
        let opponents: Vec<&[f32]> = others.iter().map(|&p| refs[p]).collect();
        // (From the priced board's hands to this one's.)
        let back = |i: usize, renaming: u8| ctx.suits.hands_back(renaming, others[i]);
        twins::left_out(&opponents, back, twins, &ctx.apart, |m, renamed| {
            let mut reach = vec![];
            let at = std::array::from_fn(|p| {
                let at = reach.len();
                if let Some(i) = others.iter().position(|&o| o == p) {
                    reach.extend_from_slice(&renamed[i]);
                } else {
                    reach.resize(at + self.hands(p), 0.0);
                }
                at
            });
            let on = &part.finals[m.rep];
            Walk { board: on.board, ..*self }.showdowns(&[Deal { node: end.node, reach: at, out: 0 }], on, &reach)
        })
    }

    fn value_ends(&self, jobs: &mut [Job], reach: &[f32], vals: &mut [f32], par: bool) {
        // (kernel, opponents, river); kernels without a lane form (0) are valued one by one.
        // So is everything with bunching weights, which `terminal_refs` puts in.
        let bunching = self.ctx.bunching.is_some();
        let key = |j: &Job| match j.route {
            _ if bunching => (0, 0, 0, j.river),
            Route::TwoWay { l, d, om } => (1 + is_one_number(&om) as u8, l, d, j.river),
            Route::Sweep { j: a, k: b, .. } => (3, a, b, j.river),
            Route::Semi { j: a, k: b, .. } => (4, a, b, j.river),
            Route::Folded { j: a, k: b, .. } => (5, a, b, j.river),
            _ => (0, 0, 0, j.river),
        };
        jobs.sort_by_key(key);
        let batches = jobs.chunk_by(|a, b| key(a) == key(b)).flat_map(|g| {
            let most = match key(&g[0]).0 {
                0 => 1,
                1..=3 => v::widest(),
                _ => 4,
            };
            // (One by one where that is quicker than a sweep they do not fill.)
            v::batches(g, most).flat_map(|ends| ends.chunks(if self.goes_by_pairs(ends) { 1 } else { ends.len() }))
        });
        let nt = self.hands(self.trav);
        let mut put = |batch: &[Job], v: &[f32]| {
            let at = batch.iter().map(|j| j.out);
            debug_assert_eq!(v.len(), nt * if batch.len() > 4 { 8 } else { 4 });
            if batch.len() > 4 {
                v::lanes_to(v.as_chunks::<8>().0, at, vals);
            } else {
                v::lanes_to(v.as_chunks::<4>().0, at, vals);
            }
        };
        if par {
            let batches: Vec<&[Job]> = batches.collect();
            let done: Vec<Vec<f32>> = batches
                .par_iter()
                .map(|b| self.batch(b, reach, |v| v.to_vec()))
                .collect();
            batches.iter().zip(&done).for_each(|(b, v)| put(b, v));
        } else {
            batches.for_each(|b| self.batch(b, reach, |v| put(b, v)));
        }
    }

    /// Whether these ends, which could share a sweep, are counted one by one by the weights of pairs (`showdown/three_way.rs`). Never with bunching: only
    /// `bunching::eval_routed` knows the cards of the players who folded.
    fn goes_by_pairs(&self, ends: &[Job]) -> bool {
        let opponents_hands = (0..self.ctx.n).filter(|&p| p != self.trav).map(|p| self.hands(p)).sum();
        self.purpose == Purpose::Learn && self.ctx.pairs && self.ctx.bunching.is_none() && ends.len() <= Terminal::ends_by_pairs(&ends[0].route, opponents_hands)
    }

    /// `f` of the values of `batch` (1 to 8 jobs of one key): per hand 4 lanes, or 8 for more than 4 jobs.
    fn batch<R>(&self, batch: &[Job], reach: &[f32], f: impl FnOnce(&[f32]) -> R) -> R {
        if batch.len() > 4 {
            self.sweep(&WIDE8, batch, reach, f)
        } else {
            self.sweep(&WIDE4, batch, reach, f)
        }
    }

    /// `batch` in one sweep of `K` lanes: job `k` in lane `k`. Spare lanes repeat the last job.
    fn sweep<const K: usize, R>(
        &self,
        slot: &'static std::thread::LocalKey<Slot<K>>,
        batch: &[Job],
        reach: &[f32],
        f: impl FnOnce(&[f32]) -> R,
    ) -> R {
        let ctx = self.ctx;
        let mut wide = slot.take().unwrap_or_else(|| {
            Box::new(Wide {
                lanes: lanes::Scratch::new(),
                reach: Default::default(),
                out: vec![],
            })
        });
        let Wide {
            lanes: sc,
            reach: [x, y],
            out,
        } = &mut *wide;
        out.resize(self.hands(self.trav), [0.0; K]);
        if let [j] = batch {
            // Alone: the single kernel is cheaper than a sweep of one lane.
            let mut one = Buf::zeroed(out.len());
            let t = TerminalNode {
                pay: j.pay,
                river: j.river,
                active: 0,
            };
            let reach = &self.refs(reach, j.reach)[..ctx.n];
            // (One end can take seconds: `showdown/hardly_dealt.rs`.)
            if !ctx.given_up() {
                if self.goes_by_pairs(batch) {
                    let end = ctx.terminal(&t, self.trav, reach, self.board);
                    end.eval_by_pairs(&j.route, &mut one);
                } else {
                    terminal_refs(ctx, &t, self.trav, reach, &mut one, self.board);
                }
            }
            out.iter_mut().zip(one.iter()).for_each(|(o, &v)| o[0] = v);
        } else {
            let job = |k: usize| &batch[k.min(batch.len() - 1)];
            let (strength, order) = if batch[0].river == u32::MAX {
                (&ctx.zero_strength[..], &ctx.natural[..])
            } else {
                let r = &ctx.rivers[batch[0].river as usize];
                (&r.strength[..], &r.order[..])
            };
            let b = lanes::Shared {
                hands: &ctx.hands,
                strength,
                order,
                trav: self.trav,
            };
            let fill = |p: u8, to: &mut Vec<[f32; K]>| {
                let n = self.hands(p as usize);
                to.resize(n, [0.0; K]);
                v::interleave(
                    std::array::from_fn(|k| {
                        &reach[job(k).reach[p as usize]..job(k).reach[p as usize] + n]
                    }),
                    to,
                );
            };
            match batch[0].route {
                Route::TwoWay { l, d, om } => {
                    fill(l, x);
                    fill(d, y);
                    let oms = std::array::from_fn(|c| {
                        std::array::from_fn(|k| match job(k).route {
                            Route::TwoWay { om, .. } => om[c],
                            _ => unreachable!("one kernel per batch"),
                        })
                    });
                    lanes::two_way(
                        &b,
                        sc,
                        (l as usize, x),
                        (d as usize, y),
                        oms,
                        is_one_number(&om),
                        out,
                    );
                }
                Route::Sweep { j, k, .. } => {
                    fill(j, x);
                    fill(k, y);
                    let u = std::array::from_fn(|a| {
                        std::array::from_fn(|c| {
                            std::array::from_fn(|q| match job(q).route {
                                Route::Sweep { u, .. } => u[a][c],
                                _ => unreachable!("one kernel per batch"),
                            })
                        })
                    });
                    lanes::sweep_u(&b, sc, (j as usize, x), (k as usize, y), &u, |h, v| {
                        out[h] = v.map(|x| x as f32)
                    });
                }
                Route::Semi { j, k, .. } => {
                    fill(j, x);
                    fill(k, y);
                    let w = std::array::from_fn(|q| match job(q).route {
                        Route::Semi { w, .. } => w,
                        _ => unreachable!("one kernel per batch"),
                    });
                    lanes::semi(&b, sc, (j as usize, x), (k as usize, y), w, out);
                }
                Route::Folded { j, k, .. } => {
                    fill(j, x);
                    fill(k, y);
                    let u = std::array::from_fn(|c| {
                        std::array::from_fn(|q| match job(q).route {
                            Route::Folded { u, .. } => u[c],
                            _ => unreachable!("one kernel per batch"),
                        })
                    });
                    lanes::folded_showdown(&b, sc, (j as usize, x), (k as usize, y), u, out);
                }
                _ => unreachable!("not a lane kernel"),
            }
        }
        let r = f(out.as_flattened());
        slot.set(Some(wide));
        r
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiway::showdown::{combo_cards_table, SemiWeights, Terminal};
    use crate::multiway::walk_before_tests::cfr_node;
    use crate::multiway::solver::{
        river_strengths,
        zero_reach_tests::{river, turn},
        Game,
    };

    fn bits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    /// The phases against the node-by-node walk (`walk_before_tests.rs`) on a 3-way river and turn, iteration by
    /// iteration: values and every stored regret and sum, with the batches on one thread and across threads, and with
    /// a line an opponent never takes (unreached subtrees).
    #[test]
    #[cfg_attr(miri, ignore = "safe code only, and minutes under Miri")]
    fn river_phases_give_the_recursive_bits() {
        // Whatever the target's default or the environment: else both exploitability walks go node by node.
        crate::kernel::set_phases(true);
        fn rows(n: &Node, out: &mut Vec<u32>) {
            if let Node::Action(a) = n {
                out.extend(bits(&a.regrets).into_iter().chain(bits(&a.strat_sum)));
                a.children.iter().for_each(|c| rows(c, out));
            } else if let Node::Chance(c) = n {
                c.children.iter().for_each(|c| rows(c, out));
            }
        }
        fn set_work(n: &mut Node, w: u64) {
            if let Node::Action(a) = n {
                a.work = w;
                a.children.iter_mut().for_each(|c| set_work(c, w));
            } else if let Node::Chance(c) = n {
                c.work = w;
                c.children.iter_mut().for_each(|c| set_work(c, w));
            }
        }
        for (street, work, locked, its) in [
            ("river", 0, false, 12),
            ("river", PAR_WORK + 1, false, 12),
            ("river", 0, true, 12),
            ("turn", 0, false, 4),
            ("turn", PAR_WORK + 1, false, 4),
            ("turn", 0, true, 4),
        ] {
            if cfg!(miri) && street == "turn" {
                continue;
            }
            let make = || {
                let mut g: Game = if street == "turn" { turn() } else { river() };
                g.ctx.pairs = false;
                set_work(&mut g.root, work);
                if locked {
                    // Player 0 never bets.
                    let na = match &g.root {
                        Node::Action(a) => a.actions.len(),
                        _ => unreachable!(),
                    };
                    let st: Vec<Vec<f32>> = (0..na)
                        .map(|a| vec![if a == 0 { 1.0 } else { 0.0 }; 1326])
                        .collect();
                    g.lock("", 0, &st, &vec![true; 1326]).unwrap();
                }
                g
            };
            let (mut a, mut b) = (make(), make());
            // The reference stays on this thread, where the phases are off.
            set_work(&mut b.root, 0);
            for t in 1..=its {
                for trav in 0..3 {
                    // Both widths on every target, whatever its default.
                    v::WIDEST_NOW.set([4, 8][(t as usize + trav) % 2]);
                    let step = crate::kernel::Step { pos: 0.9, strat: t as f32 / (t as f32 + 1.0), ..crate::method::CfrVariant::Dcfr.step(2) };
                    let d = Disc { step, sums: true };
                    let n = a.ctx.hands[trav].len();
                    let (mut va, mut vb) = (vec![1.0f32; n], vec![2.0f32; n]);
                    let run = |g: &mut Game, out: &mut [f32], phases: bool| {
                        let refs: Vec<&[f32]> = g.ctx.init.iter().map(|v| v.as_slice()).collect();
                        let f = if phases { learn_round } else { cfr_node };
                        f(&g.ctx, &mut g.root, trav, &refs, out, d, g.ctx.board_mask);
                    };
                    run(&mut a, &mut va, true);
                    run(&mut b, &mut vb, false);
                    assert_eq!(bits(&va), bits(&vb), "values: iteration {t}, player {trav}, {street}, work {work}, locked {locked}");
                    let (mut ra, mut rb) = (vec![], vec![]);
                    rows(&a.root, &mut ra);
                    rows(&b.root, &mut rb);
                    assert!(ra == rb, "stored rows: iteration {t}, player {trav}, {street}, work {work}, locked {locked}");
                    // The exploitability walk.
                    let both = |g: &Game, off: bool| {
                        let (mut avg, mut best) = (vec![1.0f32; n], vec![2.0f32; n]);
                        OFF.set(off);
                        crate::multiway::solver::values_both(
                            &g.ctx,
                            &g.root,
                            trav,
                            &g.ctx.init,
                            &mut avg,
                            &mut best,
                            g.ctx.board_mask,
                        );
                        OFF.set(false);
                        (bits(&avg), bits(&best))
                    };
                    assert_eq!(both(&a, false), both(&b, true), "average and best values: iteration {t}, player {trav}, {street}, work {work}, locked {locked}");
                }
            }
        }
    }

    /// Each lane against its own `Terminal` call, bit for bit: random rivers, ranges and reaches (zeros, repeated values,
    /// a lane without reach), payoffs constant and by class, all of other sizes in each lane, 2, 4 and 8 lanes.
    #[test]
    #[cfg_attr(miri, ignore = "safe code only, and minutes under Miri")]
    fn lanes_give_the_single_bits() {
        fn check<const K: usize>(next: &mut impl FnMut() -> u64, sc: &mut lanes::Scratch<K>) {
            let cc = combo_cards_table();
            let mut cards: Vec<u8> = vec![];
            while cards.len() < 5 {
                let c = (next() % 52) as u8;
                if !cards.contains(&c) {
                    cards.push(c);
                }
            }
            let (strength, ns) = river_strengths(&cards);
            let hands: Vec<Vec<u16>> = (0..3)
                .map(|_| {
                    let keep = 10 + next() % 60;
                    (0..1326u16)
                        .filter(|&c| {
                            !cards.contains(&cc[c as usize].0)
                                && !cards.contains(&cc[c as usize].1)
                                && next() % 100 < keep
                        })
                        .collect()
                })
                .collect();
            let order: Vec<Vec<u32>> = hands
                .iter()
                .map(|h| {
                    let mut v: Vec<u32> = (0..h.len() as u32).collect();
                    v.sort_by_key(|&i| strength[h[i as usize] as usize]);
                    v
                })
                .collect();
            let trav = (next() % 3) as usize;
            let (j, k) = [(1, 2), (0, 2), (0, 1)][trav];
            let empty = (next() % (2 * K as u64)) as usize;
            // Reaches and payoffs of very different sizes side by side: a lane's noise bound (`SNAP`) is its own.
            let turn = next() as usize;
            let reach: [Vec<Vec<f32>>; K] = std::array::from_fn(|q| {
                let sparse = next() % 5;
                let size = [1.0f32, 1e-9, 1.0, 1e-5][(q + turn) % 4];
                hands
                    .iter()
                    .enumerate()
                    .map(|(p, h)| {
                        h.iter()
                            .map(|_| match next() % 6 {
                                _ if q == empty && p == j => 0.0,
                                x if x < sparse => 0.0,
                                4 => 0.5 * size,
                                _ => (next() >> 8) as f32 / (1u64 << 23) as f32 * size,
                            })
                            .collect()
                    })
                    .collect()
            });
            let mut pay = |q: usize| {
                let size = [1.0, 1.0, 1e13, 1e-13][(q + turn) % 4];
                ((next() % 20000) as f32 as f64 / 100.0 - 100.0) * size
            };
            let (us, oms): ([[[f64; 3]; 3]; K], [[f64; 3]; K]) = (
                std::array::from_fn(|q| std::array::from_fn(|_| std::array::from_fn(|_| pay(q)))),
                std::array::from_fn(|q| std::array::from_fn(|_| pay(q))),
            );
            let wide = |p: usize| {
                let mut w = vec![[0.0f32; K]; hands[p].len()];
                v::interleave(std::array::from_fn(|q| &reach[q][p][..]), &mut w);
                w
            };
            let b = lanes::Shared {
                hands: &hands,
                strength: &strength,
                order: &order,
                trav,
            };
            let nt = hands[trav].len();
            let (table, folded) = (
                vec![0f32; crate::multiway::payoff::codes(3) * 3],
                [false; 3],
            );
            let compare = |lanes: &[[f32; K]], route: &dyn Fn(usize) -> Route, what: &str| {
                for (q, reach) in reach.iter().enumerate() {
                    let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
                    let t = Terminal {
                        trav,
                        hands: &hands,
                        strength: &strength,
                        n_strength: ns,
                        reach: &refs,
                        table: &table,
                        folded: &folded,
                        board: 0,
                        order: Some(&order),
                    };
                    let (mut one, mut lane) = (vec![1.0f32; nt], vec![2.0f32; nt]);
                    t.eval_routed(&route(q), &mut one);
                    v::lane(lanes, q, &mut lane);
                    assert_eq!(bits(&lane), bits(&one), "{what}: lane {q} of {K}");
                }
            };
            let mut out = vec![[3.0f32; K]; nt];
            let u = std::array::from_fn(|a| {
                std::array::from_fn(|c| std::array::from_fn(|q| us[q][a][c]))
            });
            lanes::sweep_u(&b, sc, (j, &wide(j)), (k, &wide(k)), &u, |h, v| {
                out[h] = v.map(|x| x as f32)
            });
            compare(
                &out,
                &|q| Route::Sweep {
                    j: j as u8,
                    k: k as u8,
                    u: us[q],
                },
                "sweep_u",
            );
            let ws: [SemiWeights; K] = std::array::from_fn(|q| {
                SemiWeights { by_class: us[q], below: [oms[q][0], oms[q][1]], above: [oms[q][2], us[q][2][0]] }
            });
            lanes::semi(&b, sc, (j, &wide(j)), (k, &wide(k)), ws, &mut out);
            compare(
                &out,
                &|q| Route::Semi {
                    j: j as u8,
                    k: k as u8,
                    w: ws[q],
                },
                "semi",
            );
            let w = std::array::from_fn(|c| std::array::from_fn(|q| oms[q][c]));
            lanes::folded_showdown(&b, sc, (j, &wide(j)), (k, &wide(k)), w, &mut out);
            compare(
                &out,
                &|q| Route::Folded {
                    j: j as u8,
                    k: k as u8,
                    u: oms[q],
                },
                "folded_showdown",
            );
            for (l, d) in [(j, k), (k, j)] {
                for constant in [false, true] {
                    let om = |q: usize| if constant { [oms[q][0]; 3] } else { oms[q] };
                    let w = std::array::from_fn(|c| std::array::from_fn(|q| om(q)[c]));
                    lanes::two_way(&b, sc, (l, &wide(l)), (d, &wide(d)), w, constant, &mut out);
                    compare(
                        &out,
                        &|q| Route::TwoWay {
                            l: l as u8,
                            d: d as u8,
                            om: om(q),
                        },
                        "two_way",
                    );
                }
            }
        }
        let mut seed = 0x3aa7_u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 33
        };
        // The scratch is reused across boards: a sweep must leave it clean.
        let (mut s2, mut s4, mut s8) = (
            lanes::Scratch::new(),
            lanes::Scratch::new(),
            lanes::Scratch::new(),
        );
        for _ in 0..if cfg!(miri) { 1 } else { 40 } {
            check::<2>(&mut next, &mut s2);
            check::<4>(&mut next, &mut s4);
            check::<8>(&mut next, &mut s8);
        }
    }
}
