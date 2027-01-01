//! `solver::cfr` over a 3-player river or turn subtree in three phases, so its terminals are valued several at a time
//! (`lanes.rs`), as `solver/fast`'s `river.rs` does 2-way: every decision's strategy and reaches on the way down,
//! then the terminals (grouped by kernel, several at a time), then values and updates on the way up. The operations
//! at each decision and terminal, and their numbers, are `cfr_node`'s, so the bits are too
//! (`river_phases_give_the_recursive_bits`).
//!
//! On the turn the river deals wait until the way down is done. A deal with decisions is `cfr_node`'s, each river a walk
//! of its own; the all-in runouts of the turn's lines (one showdown per river card) are valued together, card by card
//! (`runouts`), so that they share sweeps: alone, each has a table to itself. Safe code only.

use std::cell::{Cell, RefCell};

use rayon::prelude::*;

use super::lanes;
use super::scratch::Buf;
use super::showdown::{Purpose, Route, Terminal};
use super::solver::{
    both_own, both_theirs, cfr_node, learn, play, sum_rows, terminal_refs, Ctx, Disc, PAR_WORK,
};
use super::solver::{chance_factor, chance_sum_rows, deal, values_both as both_values};
use super::tree::{ChanceNode, Node, TerminalNode};
use crate::cards::Card;
use crate::simd::v;
use crate::twins::Own;

/// Players of the lane kernels.
const N: usize = 3;

/// Whether the subtree of `node` has at most `kernel::PHASE_ROWS` action rows (a turn's count stops at its river deals,
/// which are walks of their own).
pub(super) fn fits(node: &Node) -> bool {
    fn count(node: &Node, left: &mut usize) -> bool {
        let Node::Action(a) = node else { return true };
        let n = a.actions.len();
        *left >= n && {
            *left -= n;
            a.children.iter().all(|c| count(c, left))
        }
    }
    count(node, &mut crate::kernel::phase_rows())
}

/// Whether `cfr` takes `node` as a whole subtree if it `fits`: a turn or river decision of a 3-player game without bunching weights
/// (they scale reaches per terminal), with the phases on (`kernel::phases`, the default).
#[inline]
pub(super) fn in_phases(ctx: &Ctx, node: &Node, board: u64) -> bool {
    #[cfg(test)]
    if OFF.get() {
        return false;
    }
    matches!(node, Node::Action(_))
        && ctx.n == N
        && matches!(board.count_ones(), 4 | 5)
        && ctx.bunching.is_none()
        && crate::kernel::phases()
}

/// A terminal to value: its table, each player's reach (offsets into `Scratch::reach`), where its values go
/// (`Scratch::vals`) and its kernel.
struct Job {
    pay: u32,
    river: u32,
    reach: [usize; N],
    out: usize,
    route: Route,
}

/// What the way down did at a node, in visiting order (parents first).
enum Step {
    /// A terminal's job, a river deal, or a subtree already done.
    Leaf,
    /// `values_both`: a river deal whose best-response values are in `best` already.
    Both,
    /// A decision: its children's rows, the strategy and decoded regrets (`solver::play`; the traverser's only), the
    /// player's reach.
    Decision {
        rows: usize,
        own: Option<(Buf, Option<Buf>)>,
        reach: usize,
    },
}

/// A walk's scratch, kept per thread; stale contents.
#[derive(Default)]
struct Scratch {
    reach: Vec<f32>,
    vals: Vec<f32>,
    /// `values_both`: the best responses' values, laid out as `vals`.
    best: Vec<f32>,
    steps: Vec<Step>,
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
    static WIDE4: Slot<4> = const { Cell::new(None) };
    static WIDE8: Slot<8> = const { Cell::new(None) };
}

/// The next `len` entries after `*at` of `v`, grown if needed; returns their start.
fn take(v: &mut Vec<f32>, at: &mut usize, len: usize) -> usize {
    let s = *at;
    *at += len;
    if v.len() < *at {
        v.resize(*at, 0.0);
    }
    s
}

/// Whether a two-way payoff is one number whatever the live opponent holds (`Terminal::two_way`'s test).
fn flat(om: &[f64; 3]) -> bool {
    om[0] == om[2] && om[1] == om[2]
}

/// The reach at `own` times each action's row of `strat`, into the rows from `below` on.
fn spread(reach: &mut [f32], own: usize, below: usize, strat: &[f32], nh: usize) {
    let (above, here) = reach.split_at_mut(below);
    for (row, srow) in here.chunks_exact_mut(nh).zip(strat.chunks_exact(nh)) {
        for ((o, &r), &x) in row.iter_mut().zip(&above[own..own + nh]).zip(srow) {
            *o = r * x;
        }
    }
}

/// A river deal put off to the end of the way down: its chance node, the reaches there, where its values go.
struct Deal<C> {
    node: C,
    reach: [usize; N],
    out: usize,
}

impl<C> Deal<C> {
    /// The same deal, its node seen as `node`.
    fn at<D>(&self, node: D) -> Deal<D> {
        Deal {
            node,
            reach: self.reach,
            out: self.out,
        }
    }
}

/// `node`'s chance node when every card ends the hand (an all-in runout).
fn runout(node: &Node) -> Option<&ChanceNode> {
    match node {
        Node::Chance(c) if c.children.iter().all(|n| matches!(n, Node::Terminal(_))) => Some(c),
        _ => None,
    }
}

/// The all-in runouts of `deals` and the other deals.
fn split<C>(deals: Vec<Deal<C>>, node: impl Fn(&C) -> &Node) -> (Vec<Deal<C>>, Vec<Deal<C>>) {
    deals
        .into_iter()
        .partition(|d| runout(node(&d.node)).is_some())
}

/// `f` of each item, across threads when `par`, in order.
fn each<T: Send, R: Send>(items: Vec<T>, par: bool, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    if par {
        items.into_par_iter().map(&f).collect()
    } else {
        items.into_iter().map(f).collect()
    }
}

struct Walk<'a> {
    ctx: &'a Ctx,
    trav: usize,
    board: u64,
    /// (To measure, left-out cards are also valued on their own where suit twins part: `Ctx::left_out`.)
    purpose: Purpose,
}

/// The thread's scratch with the root's reaches in it: their offsets, the root's values (offset 0) and what is used.
fn start(ctx: &Ctx, trav: usize, reach: [&[f32]; N]) -> (Box<Scratch>, [usize; N], usize, usize) {
    let mut s = SCRATCH.with_borrow_mut(|s| s.pop()).unwrap_or_default();
    s.steps.clear();
    s.jobs.clear();
    let (mut ra, mut va) = (0, 0);
    let at = reach.map(|r| {
        let at = take(&mut s.reach, &mut ra, r.len());
        s.reach[at..at + r.len()].copy_from_slice(r);
        at
    });
    take(&mut s.vals, &mut va, ctx.hands[trav].len());
    (s, at, ra, va)
}

/// `solver::values_both` at a river decision every opponent reaches (`in_phases`).
pub(super) fn values_both(
    ctx: &Ctx,
    node: &Node,
    trav: usize,
    reach: &[Vec<f32>],
    avg: &mut [f32],
    best: &mut [f32],
    board: u64,
) {
    let (mut s, at, mut ra, mut va) = start(ctx, trav, std::array::from_fn(|p| &reach[p][..]));
    let w = Walk { ctx, trav, board, purpose: Purpose::Measure };
    let par = matches!(node, Node::Action(a) if a.work > PAR_WORK);
    let mut deals = vec![];
    w.values_down(node, &mut s, &mut ra, &mut va, at, 0, &mut deals);
    w.terminals(&mut s, par);
    let mut steps = std::mem::take(&mut s.steps);
    let Scratch {
        reach,
        vals,
        best: b,
        ..
    } = &mut *s;
    b.resize(vals.len(), 0.0);
    if !deals.is_empty() {
        let nt = avg.len();
        let (allin, open) = split(deals, |n| n);
        let allin: Vec<Deal<&ChanceNode>> = allin
            .iter()
            .filter_map(|d| runout(d.node).map(|c| d.at(c)))
            .collect();
        w.runouts(&allin, reach, vals, par);
        for d in &allin {
            b[d.out..d.out + nt].copy_from_slice(&vals[d.out..d.out + nt]);
        }
        let done = each(open, par, |d: Deal<&Node>| {
            let reach: Vec<Vec<f32>> = w.refs(reach, d.reach).iter().map(|r| r.to_vec()).collect();
            let (mut va, mut vb) = (vec![0.0; nt], vec![0.0; nt]);
            both_values(ctx, d.node, trav, &reach, &mut va, &mut vb, board);
            (d.out, va, vb)
        });
        for (out, va, vb) in done {
            vals[out..out + nt].copy_from_slice(&va);
            b[out..out + nt].copy_from_slice(&vb);
        }
    }
    w.values_up(node, vals, b, &mut steps.drain(..), 0);
    avg.copy_from_slice(&vals[..avg.len()]);
    best.copy_from_slice(&b[..best.len()]);
    s.steps = steps;
    SCRATCH.with_borrow_mut(|v| v.push(s));
}

/// `solver::cfr` at a river decision every opponent reaches (`in_phases`).
pub(super) fn cfr(
    ctx: &Ctx,
    node: &mut Node,
    trav: usize,
    reach: &[&[f32]],
    out: &mut [f32],
    d: Disc,
    board: u64,
) {
    let (mut s, at, mut ra, mut va) = start(ctx, trav, std::array::from_fn(|p| reach[p]));
    let w = Walk { ctx, trav, board, purpose: Purpose::Learn };
    let par = matches!(node, Node::Action(a) if a.work > PAR_WORK);
    let mut deals = vec![];
    w.down(node, d, &mut s, &mut ra, &mut va, at, 0, &mut deals);
    w.terminals(&mut s, par);
    if !deals.is_empty() {
        let nt = out.len();
        let Scratch { reach, vals, .. } = &mut *s;
        let (allin, open) = split(deals, |n| n);
        let allin: Vec<Deal<&ChanceNode>> = allin
            .iter()
            .filter_map(|d| runout(d.node).map(|c| d.at(c)))
            .collect();
        w.runouts(&allin, reach, vals, par);
        let done = each(open, par, |x: Deal<&mut Node>| {
            let mut v = Buf::zeroed(nt);
            cfr_node(ctx, x.node, trav, &w.refs(reach, x.reach), &mut v, d, board);
            (x.out, v)
        });
        for (out, v) in done {
            vals[out..out + nt].copy_from_slice(&v);
        }
    }
    let mut steps = std::mem::take(&mut s.steps);
    w.up(node, d, &mut s, &mut steps.drain(..), 0);
    s.steps = steps;
    out.copy_from_slice(&s.vals[..out.len()]);
    SCRATCH.with_borrow_mut(|v| v.push(s));
}

impl Walk<'_> {
    fn hands(&self, p: usize) -> usize {
        self.ctx.hands[p].len()
    }

    fn refs<'r>(&self, reach: &'r [f32], at: [usize; N]) -> [&'r [f32]; N] {
        std::array::from_fn(|p| &reach[at[p]..at[p] + self.hands(p)])
    }

    #[allow(clippy::too_many_arguments)]
    fn down<'n>(
        &self,
        node: &'n mut Node,
        d: Disc,
        s: &mut Scratch,
        ra: &mut usize,
        va: &mut usize,
        at: [usize; N],
        out: usize,
        deals: &mut Vec<Deal<&'n mut Node>>,
    ) {
        let (ctx, trav) = (self.ctx, self.trav);
        let nt = self.hands(trav);
        let refs = self.refs(&s.reach, at);
        if refs
            .iter()
            .enumerate()
            .any(|(p, r)| p != trav && r.iter().all(|&x| x == 0.0))
        {
            // Unreached: `cfr_node`'s zero values, our decisions below still learn.
            cfr_node(
                ctx,
                node,
                trav,
                &refs,
                &mut s.vals[out..out + nt],
                d,
                self.board,
            );
            s.steps.push(Step::Leaf);
            return;
        }
        if matches!(node, Node::Chance(_)) {
            deals.push(Deal {
                node,
                reach: at,
                out,
            });
            s.steps.push(Step::Leaf);
            return;
        }
        match node {
            Node::Terminal(t) => {
                let route = ctx.terminal_route(t, trav, &refs, self.board);
                s.jobs.push(Job {
                    pay: t.pay,
                    river: t.river,
                    reach: at,
                    out,
                    route,
                });
                s.steps.push(Step::Leaf);
            }
            Node::Chance(_) => unreachable!("put off above"),
            Node::Action(a) => {
                let p = a.player;
                let nh = self.hands(p);
                let na = a.actions.len();
                let (strat, decoded) = play(a, nh, &d);
                let rows = take(&mut s.vals, va, na * nt);
                let below = take(&mut s.reach, ra, na * nh);
                spread(&mut s.reach, at[p], below, &strat, nh);
                s.steps.push(Step::Decision {
                    rows,
                    own: (p == trav).then_some((strat, decoded)),
                    reach: at[p],
                });
                for (i, child) in a.children.iter_mut().enumerate() {
                    let mut next = at;
                    next[p] = below + i * nh;
                    self.down(child, d, s, ra, va, next, rows + i * nt, deals);
                }
            }
        }
    }

    /// The values of the all-in runouts `deals` (`cfr_node` at each) into `vals`, river card by river card: a card's
    /// showdowns of every line are jobs of one river.
    fn runouts(&self, deals: &[Deal<&ChanceNode>], reach: &[f32], vals: &mut [f32], par: bool) {
        let ctx = self.ctx;
        let nt = self.hands(self.trav);
        // A turn's lines deal the same rivers.
        for same in deals.chunk_by(|a, b| a.node.cards[..] == b.node.cards[..]) {
            let cards: Vec<(usize, Card)> =
                same[0].node.cards.iter().copied().enumerate().collect();
            let rivers = each(cards, par, |(i, card)| {
                let w = Walk {
                    ctx,
                    trav: self.trav,
                    board: self.board | 1 << card,
                    purpose: self.purpose,
                };
                let mut s = SCRATCH.with_borrow_mut(|s| s.pop()).unwrap_or_default();
                s.jobs.clear();
                let mut ra = 0;
                if s.vals.len() < same.len() * nt {
                    s.vals.resize(same.len() * nt, 0.0);
                }
                for (k, d) in same.iter().enumerate() {
                    let at = std::array::from_fn(|p| {
                        let n = self.hands(p);
                        let at = take(&mut s.reach, &mut ra, n);
                        let row = &mut s.reach[at..at + n];
                        row.copy_from_slice(&reach[d.reach[p]..d.reach[p] + n]);
                        for &h in &ctx.card_hands[p][card as usize] {
                            row[h as usize] = 0.0;
                        }
                        at
                    });
                    let Node::Terminal(t) = &d.node.children[i] else {
                        unreachable!("an all-in runout")
                    };
                    let route = ctx.terminal_route(t, self.trav, &w.refs(&s.reach, at), w.board);
                    s.jobs.push(Job {
                        pay: t.pay,
                        river: t.river,
                        reach: at,
                        out: k * nt,
                        route,
                    });
                }
                w.terminals(&mut s, false);
                let mut out = s.vals[..same.len() * nt].to_vec();
                for row in out.chunks_exact_mut(nt) {
                    for &h in &ctx.card_hands[self.trav][card as usize] {
                        row[h as usize] = 0.0;
                    }
                }
                SCRATCH.with_borrow_mut(|v| v.push(s));
                out
            });
            let f = chance_factor(ctx, self.board);
            let mut rows = Buf::zeroed(rivers.len() * nt);
            for (k, d) in same.iter().enumerate() {
                for (row, river) in rows.chunks_exact_mut(nt).zip(&rivers) {
                    row.copy_from_slice(&river[k * nt..(k + 1) * nt]);
                }
                let out = &mut vals[d.out..d.out + nt];
                let own = if self.purpose == Purpose::Measure { self.left_out(d, reach) } else { Own::NONE };
                chance_sum_rows(ctx, d.node, self.trav, &rows, |k| own.row(k).map(|r| &r[..]), out);
                out.iter_mut().for_each(|o| *o *= f);
            }
        }
    }

    /// The left-out cards of an all-in runout whose twin does not stand for them.
    fn left_out(&self, d: &Deal<&ChanceNode>, reach: &[f32]) -> Own<Vec<f32>> {
        if d.node.iso.is_empty() {
            return Own::NONE;
        }
        let reach: Vec<Vec<f32>> = self.refs(reach, d.reach).iter().map(|r| r.to_vec()).collect();
        self.ctx.left_out(d.node, self.trav, &reach, |child, card, reach| {
            let nt = self.hands(self.trav);
            let (mut v, mut best) = (vec![0.0; nt], vec![0.0; nt]);
            both_values(self.ctx, child, self.trav, &deal(self.ctx, reach, card), &mut v, &mut best, self.board | 1 << card);
            for &h in &self.ctx.card_hands[self.trav][card as usize] {
                v[h as usize] = 0.0;
            }
            v
        })
    }

    /// The jobs' values: those of one kernel and opponents several at a time (`v::batches`). `par`: the batches across threads (a
    /// river solved on its own; terminals are nearly all of a river walk).
    fn terminals(&self, s: &mut Scratch, par: bool) {
        // (kernel, opponents, river); kernels without a lane form (0) are valued one by one.
        let key = |j: &Job| match j.route {
            Route::TwoWay { l, d, om } => (1 + flat(&om) as u8, l, d, j.river),
            Route::Sweep { j: a, k: b, .. } => (3, a, b, j.river),
            Route::Semi { j: a, k: b, .. } => (4, a, b, j.river),
            Route::Folded { j: a, k: b, .. } => (5, a, b, j.river),
            _ => (0, 0, 0, j.river),
        };
        let Scratch {
            reach, vals, jobs, ..
        } = s;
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

    /// Whether these ends, which could share a sweep, are counted one by one by the weights of pairs.
    fn goes_by_pairs(&self, ends: &[Job]) -> bool {
        let opponents_hands = (0..N).filter(|&p| p != self.trav).map(|p| self.hands(p)).sum();
        crate::kernel::pairs() && ends.len() <= Terminal::ends_by_pairs(&ends[0].route, opponents_hands)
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
            let reach = &self.refs(reach, j.reach);
            if self.goes_by_pairs(batch) {
                let end = ctx.terminal(&t, self.trav, reach, self.board);
                end.eval_by_pairs(&j.route, self.purpose, &mut one);
            } else {
                terminal_refs(ctx, &t, self.trav, reach, &mut one, self.board);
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
                        flat(&om),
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

    /// `solver::values_both` on the way down: the average strategies' reaches.
    #[allow(clippy::too_many_arguments)]
    fn values_down<'n>(
        &self,
        node: &'n Node,
        s: &mut Scratch,
        ra: &mut usize,
        va: &mut usize,
        at: [usize; N],
        out: usize,
        deals: &mut Vec<Deal<&'n Node>>,
    ) {
        let nt = self.hands(self.trav);
        let refs = self.refs(&s.reach, at);
        if refs
            .iter()
            .enumerate()
            .any(|(p, r)| p != self.trav && r.iter().all(|&x| x == 0.0))
        {
            s.vals[out..out + nt].fill(0.0);
            s.steps.push(Step::Leaf);
            return;
        }
        if matches!(node, Node::Chance(_)) {
            deals.push(Deal {
                node,
                reach: at,
                out,
            });
            s.steps.push(Step::Both);
            return;
        }
        match node {
            Node::Terminal(t) => {
                let route = self.ctx.terminal_route(t, self.trav, &refs, self.board);
                s.jobs.push(Job {
                    pay: t.pay,
                    river: t.river,
                    reach: at,
                    out,
                    route,
                });
                s.steps.push(Step::Leaf);
            }
            Node::Chance(_) => unreachable!("put off above"),
            Node::Action(a) => {
                let p = a.player;
                let nh = self.hands(p);
                let na = a.actions.len();
                let strat = a.average_strategy(nh);
                let rows = take(&mut s.vals, va, na * nt);
                let mut below = 0;
                if p != self.trav {
                    below = take(&mut s.reach, ra, na * nh);
                    spread(&mut s.reach, at[p], below, &strat, nh);
                }
                s.steps.push(Step::Decision {
                    rows,
                    own: (p == self.trav).then(|| (Buf::of(strat), None)),
                    reach: 0,
                });
                for (i, child) in a.children.iter().enumerate() {
                    let mut next = at;
                    if p != self.trav {
                        next[p] = below + i * nh;
                    }
                    self.values_down(child, s, ra, va, next, rows + i * nt, deals);
                }
            }
        }
    }

    /// `solver::values_both` on the way up. `best` runs beside `vals`: the same offsets, the best responses' values.
    fn values_up(
        &self,
        node: &Node,
        vals: &mut [f32],
        best: &mut [f32],
        steps: &mut std::vec::Drain<'_, Step>,
        out: usize,
    ) {
        let nt = self.hands(self.trav);
        let (rows, own) = match steps.next() {
            Some(Step::Decision { rows, own, .. }) => (rows, own),
            Some(Step::Leaf) => return best[out..out + nt].copy_from_slice(&vals[out..out + nt]),
            Some(Step::Both) => return,
            None => unreachable!("a step per node"),
        };
        let Node::Action(a) = node else {
            unreachable!("a step of another tree")
        };
        let na = a.actions.len();
        for (i, child) in a.children.iter().enumerate() {
            self.values_up(child, vals, best, steps, rows + i * nt);
        }
        let (va, vh) = vals.split_at_mut(rows);
        let (ba, bh) = best.split_at_mut(rows);
        let (avg, best) = (&mut va[out..out + nt], &mut ba[out..out + nt]);
        let rows = (&vh[..na * nt], &bh[..na * nt]);
        match own {
            Some((strat, _)) => both_own(a, &strat, rows, avg, best),
            None => both_theirs(rows, avg, best),
        }
    }

    fn up(
        &self,
        node: &mut Node,
        d: Disc,
        s: &mut Scratch,
        steps: &mut std::vec::Drain<'_, Step>,
        out: usize,
    ) {
        let Some(Step::Decision { rows, own, reach }) = steps.next() else {
            return;
        };
        let Node::Action(a) = node else {
            unreachable!("a step of another tree")
        };
        let nt = self.hands(self.trav);
        for (i, child) in a.children.iter_mut().enumerate() {
            self.up(child, d, s, steps, rows + i * nt);
        }
        let (above, here) = s.vals.split_at_mut(rows);
        let (out, rows) = (&mut above[out..out + nt], &here[..a.actions.len() * nt]);
        match own {
            Some((strat, decoded)) => learn(
                a,
                &strat,
                decoded,
                rows,
                &s.reach[reach..reach + nt],
                out,
                d,
            ),
            None => sum_rows(rows, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiway::showdown::{combo_cards_table, SemiWeights, Terminal};
    use crate::multiway::solver::{
        river_strengths,
        zero_reach_tests::{river, turn},
        Game,
    };

    fn bits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    /// The phases against the node-by-node walk (`cfr_node` recursing into itself) on a 3-way river and turn, iteration by
    /// iteration: values and every stored regret and sum, with the batches on one thread and across threads, and with
    /// a line an opponent never takes (unreached subtrees).
    #[test]
    #[cfg_attr(miri, ignore = "safe code only, and minutes under Miri")]
    fn river_phases_give_the_recursive_bits() {
        crate::kernel::set_pairs(false);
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
                    let d = Disc {
                        pos: 0.9,
                        neg: 0.5,
                        strat: t as f32 / (t as f32 + 1.0),
                        plus: false,
                        pred: false,
                        hat: 1.0,
                        pred_step: 1.0,
                        adaptive: None,
                        inst: 1.0,
                        sums: true,
                    };
                    let n = a.ctx.hands[trav].len();
                    let (mut va, mut vb) = (vec![1.0f32; n], vec![2.0f32; n]);
                    let run = |g: &mut Game, out: &mut [f32], phases: bool| {
                        let refs: Vec<&[f32]> = g.ctx.init.iter().map(|v| v.as_slice()).collect();
                        let f = if phases { cfr } else { nodes };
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

    /// `cfr_node` with its children node by node too: the walk before the phases.
    fn nodes(
        ctx: &Ctx,
        node: &mut Node,
        trav: usize,
        reach: &[&[f32]],
        out: &mut [f32],
        d: Disc,
        board: u64,
    ) {
        OFF.set(true);
        cfr_node(ctx, node, trav, reach, out, d, board);
        OFF.set(false);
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
            let ws: [SemiWeights; K] = std::array::from_fn(|q| SemiWeights {
                ub: us[q],
                lg: oms[q][0],
                le: oms[q][1],
                ag: oms[q][2],
                ae: us[q][2][0],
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
