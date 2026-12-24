//! `solver::cfr` over a 3-player river subtree in three phases, so its terminals are valued several at a time
//! (`lanes.rs`), as `solver/fast`'s `river.rs` does heads-up: every decision's strategy and reaches on the way down,
//! then the terminals (grouped by kernel, `LANES` at a time), then values and updates on the way up. The operations
//! at each decision and terminal, and their numbers, are `cfr_node`'s, so the bits are too
//! (`river_phases_give_the_recursive_bits`). Safe code only.

use std::cell::Cell;

use rayon::prelude::*;

use super::lanes;
use super::scratch::Buf;
use super::showdown::Route;
use super::solver::{cfr_node, learn, play, sum_rows, terminal_refs, Ctx, Disc, PAR_WORK};
use super::tree::{Node, TerminalNode};
use crate::simd::v;

const LANES: usize = 4;
/// Players of the lane kernels.
const N: usize = 3;

/// Whether `cfr` takes `node` as a whole river subtree: a river decision of a 3-player game without bunching weights
/// (they scale reaches per terminal).
#[inline]
pub(super) fn in_phases(ctx: &Ctx, node: &Node, board: u64) -> bool {
    #[cfg(test)]
    if OFF.get() {
        return false;
    }
    matches!(node, Node::Action(_)) && ctx.n == N && board.count_ones() == 5 && ctx.bunching.is_none()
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
    /// A terminal's job, or a subtree already done.
    Leaf,
    /// A decision: its children's rows, the strategy and decoded regrets (`solver::play`; the traverser's only), the
    /// player's reach.
    Decision { rows: usize, own: Option<(Buf, Option<Buf>)>, reach: usize },
}

/// A walk's scratch, kept per thread; stale contents.
#[derive(Default)]
struct Scratch {
    reach: Vec<f32>,
    vals: Vec<f32>,
    steps: Vec<Step>,
    jobs: Vec<Job>,
}

#[cfg(test)]
thread_local! {
    /// This thread walks node by node (the tests' reference; their trees are small enough for one thread).
    static OFF: Cell<bool> = const { Cell::new(false) };
}

/// One batch's buffers: the kernels', the interleaved reaches of the two opponents, the values.
struct Wide {
    lanes: lanes::Scratch<LANES>,
    reach: [Vec<[f32; LANES]>; 2],
    out: Vec<[f32; LANES]>,
}

thread_local! {
    // Taken while in use: a thread that waits for its batches may start another river walk, which gets its own.
    static SCRATCH: Cell<Option<Box<Scratch>>> = const { Cell::new(None) };
    static WIDE: Cell<Option<Box<Wide>>> = const { Cell::new(None) };
}

/// The next `len` entries after `*at` of `v`, grown if needed; returns their start.
fn take(v: &mut Vec<f32>, at: &mut usize, len: usize) -> usize {
    let s = *at;
    *at += len;
    if v.len() < *at {
        v.resize((*at).max(2 * v.len()), 0.0);
    }
    s
}

/// Whether a two-way payoff is one number whatever the live opponent holds (`Terminal::two_way`'s test).
fn flat(om: &[f64; 3]) -> bool {
    om[0] == om[2] && om[1] == om[2]
}

struct Walk<'a> {
    ctx: &'a Ctx,
    trav: usize,
    d: Disc,
    board: u64,
}

pub(super) fn cfr(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[&[f32]], out: &mut [f32], d: Disc, board: u64) {
    let mut s = SCRATCH.take().unwrap_or_default();
    s.steps.clear();
    s.jobs.clear();
    let (mut ra, mut va) = (0, 0);
    let mut at = [0; N];
    for p in 0..N {
        at[p] = take(&mut s.reach, &mut ra, reach[p].len());
        s.reach[at[p]..at[p] + reach[p].len()].copy_from_slice(reach[p]);
    }
    let nt = out.len();
    let root = take(&mut s.vals, &mut va, nt);
    let w = Walk { ctx, trav, d, board };
    w.down(node, &mut s, &mut ra, &mut va, at, root);
    w.terminals(&mut s, matches!(node, Node::Action(a) if a.work > PAR_WORK));
    let mut steps = std::mem::take(&mut s.steps);
    w.up(node, &mut s, &mut steps.drain(..), root);
    s.steps = steps;
    out.copy_from_slice(&s.vals[root..root + nt]);
    SCRATCH.set(Some(s));
}

impl Walk<'_> {
    fn hands(&self, p: usize) -> usize {
        self.ctx.hands[p].len()
    }

    fn refs<'r>(&self, reach: &'r [f32], at: [usize; N]) -> [&'r [f32]; N] {
        std::array::from_fn(|p| &reach[at[p]..at[p] + self.hands(p)])
    }

    fn down(&self, node: &mut Node, s: &mut Scratch, ra: &mut usize, va: &mut usize, at: [usize; N], out: usize) {
        let (ctx, trav) = (self.ctx, self.trav);
        let nt = self.hands(trav);
        let refs = self.refs(&s.reach, at);
        if refs.iter().enumerate().any(|(p, r)| p != trav && r.iter().all(|&x| x == 0.0)) {
            // Unreached: `cfr_node`'s zero values, our decisions below still learn.
            cfr_node(ctx, node, trav, &refs, &mut s.vals[out..out + nt], self.d, self.board);
            s.steps.push(Step::Leaf);
            return;
        }
        match node {
            Node::Terminal(t) => {
                let route = ctx.terminal_route(t, trav, &refs, self.board);
                if matches!(route, Route::TwoWay { .. } | Route::Sweep { .. }) {
                    s.jobs.push(Job { pay: t.pay, river: t.river, reach: at, out, route });
                } else {
                    terminal_refs(ctx, t, trav, &refs, &mut s.vals[out..out + nt], self.board);
                }
                s.steps.push(Step::Leaf);
            }
            Node::Chance(_) => unreachable!("a card dealt on the river"),
            Node::Action(a) => {
                let p = a.player;
                let nh = self.hands(p);
                let na = a.actions.len();
                let (strat, decoded) = play(a, nh, &self.d);
                let rows = take(&mut s.vals, va, na * nt);
                let below = take(&mut s.reach, ra, na * nh);
                let (above, here) = s.reach.split_at_mut(below);
                let own = &above[at[p]..at[p] + nh];
                for (row, srow) in here.chunks_exact_mut(nh).zip(strat.chunks_exact(nh)) {
                    for ((o, &r), &x) in row.iter_mut().zip(own).zip(srow) {
                        *o = r * x;
                    }
                }
                s.steps.push(Step::Decision { rows, own: (p == trav).then_some((strat, decoded)), reach: at[p] });
                for (i, child) in a.children.iter_mut().enumerate() {
                    let mut next = at;
                    next[p] = below + i * nh;
                    self.down(child, s, ra, va, next, rows + i * nt);
                }
            }
        }
    }

    /// The jobs' values: those of one kernel and opponents `LANES` at a time. `par`: the batches across threads (a
    /// river solved on its own; terminals are nearly all of a river walk).
    fn terminals(&self, s: &mut Scratch, par: bool) {
        let key = |j: &Job| match j.route {
            Route::TwoWay { l, d, om } => (flat(&om), l, d, j.river),
            Route::Sweep { j: a, k: b, .. } => (false, a + N as u8, b, j.river),
            _ => unreachable!("not a lane kernel"),
        };
        let Scratch { reach, vals, jobs, .. } = s;
        jobs.sort_by_key(key);
        let batches = jobs.chunk_by(|a, b| key(a) == key(b)).flat_map(|g| g.chunks(LANES));
        let nt = self.hands(self.trav);
        let mut put = |batch: &[Job], v: &[[f32; LANES]]| {
            for (k, j) in batch.iter().enumerate() {
                v::lane(v, k, &mut vals[j.out..j.out + nt]);
            }
        };
        if par {
            let batches: Vec<&[Job]> = batches.collect();
            let done: Vec<Vec<[f32; LANES]>> = batches.par_iter().map(|b| self.batch(b, reach, |v| v.to_vec())).collect();
            batches.iter().zip(&done).for_each(|(b, v)| put(b, v));
        } else {
            batches.for_each(|b| self.batch(b, reach, |v| put(b, v)));
        }
    }

    /// `f` of the values of `batch` (1 to `LANES` jobs of one key), from one sweep: job `k` in lane `k`. Spare lanes
    /// repeat the last job.
    fn batch<R>(&self, batch: &[Job], reach: &[f32], f: impl FnOnce(&[[f32; LANES]]) -> R) -> R {
        let ctx = self.ctx;
        let mut wide = WIDE.take().unwrap_or_else(|| Box::new(Wide { lanes: lanes::Scratch::new(), reach: Default::default(), out: vec![] }));
        let Wide { lanes: sc, reach: [x, y], out } = &mut *wide;
        out.resize(self.hands(self.trav), [0.0; LANES]);
        if let [j] = batch {
            // Alone: the single kernel is cheaper than a sweep of one lane.
            let mut one = Buf::zeroed(out.len());
            let t = TerminalNode { pay: j.pay, river: j.river, active: 0 };
            terminal_refs(ctx, &t, self.trav, &self.refs(reach, j.reach), &mut one, self.board);
            out.iter_mut().zip(one.iter()).for_each(|(o, &v)| o[0] = v);
        } else {
            let job = |k: usize| &batch[k.min(batch.len() - 1)];
            let (strength, order) = if batch[0].river == u32::MAX {
                (&ctx.zero_strength[..], &ctx.natural[..])
            } else {
                let r = &ctx.rivers[batch[0].river as usize];
                (&r.strength[..], &r.order[..])
            };
            let b = lanes::Board { hands: &ctx.hands, strength, order, trav: self.trav };
            let fill = |p: u8, to: &mut Vec<[f32; LANES]>| {
                let n = self.hands(p as usize);
                to.resize(n, [0.0; LANES]);
                v::interleave(std::array::from_fn(|k| &reach[job(k).reach[p as usize]..job(k).reach[p as usize] + n]), to);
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
                    lanes::two_way(&b, sc, (l as usize, x), (d as usize, y), oms, flat(&om), out);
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
                    lanes::sweep_u(&b, sc, (j as usize, x), (k as usize, y), &u, out);
                }
                _ => unreachable!("not a lane kernel"),
            }
        }
        let r = f(out);
        WIDE.set(Some(wide));
        r
    }

    fn up(&self, node: &mut Node, s: &mut Scratch, steps: &mut std::vec::Drain<'_, Step>, out: usize) {
        let Some(Step::Decision { rows, own, reach }) = steps.next().filter(|s| !matches!(s, Step::Leaf)) else { return };
        let Node::Action(a) = node else { unreachable!("a step of another tree") };
        let nt = self.hands(self.trav);
        for (i, child) in a.children.iter_mut().enumerate() {
            self.up(child, s, steps, rows + i * nt);
        }
        let (above, here) = s.vals.split_at_mut(rows);
        let (out, rows) = (&mut above[out..out + nt], &here[..a.actions.len() * nt]);
        match own {
            Some((strat, decoded)) => learn(a, &strat, decoded, rows, &s.reach[reach..reach + nt], out, self.d),
            None => sum_rows(rows, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiway::showdown::{combo_cards_table, Terminal};
    use crate::multiway::solver::{river_strengths, zero_reach_tests::river, Game};

    fn bits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    /// The phases against the node-by-node walk (`cfr_node` recursing into itself) on a 3-way river, iteration by
    /// iteration: values and every stored regret and sum, with the batches on one thread and across threads, and with
    /// a line an opponent never takes (unreached subtrees).
    #[test]
    fn river_phases_give_the_recursive_bits() {
        fn rows(n: &Node, out: &mut Vec<u32>) {
            if let Node::Action(a) = n {
                out.extend(bits(&a.regrets).into_iter().chain(bits(&a.strat_sum)));
                a.children.iter().for_each(|c| rows(c, out));
            }
        }
        fn set_work(n: &mut Node, w: u64) {
            if let Node::Action(a) = n {
                a.work = w;
                a.children.iter_mut().for_each(|c| set_work(c, w));
            }
        }
        for (work, locked) in [(0, false), (PAR_WORK + 1, false), (0, true)] {
            let make = || {
                let mut g: Game = river();
                set_work(&mut g.root, work);
                if locked {
                    // Player 0 never bets.
                    let na = match &g.root {
                        Node::Action(a) => a.actions.len(),
                        _ => unreachable!(),
                    };
                    let st: Vec<Vec<f32>> = (0..na).map(|a| vec![if a == 0 { 1.0 } else { 0.0 }; 1326]).collect();
                    g.lock("", 0, &st, &vec![true; 1326]).unwrap();
                }
                g
            };
            let (mut a, mut b) = (make(), make());
            // The reference stays on this thread, where the phases are off.
            set_work(&mut b.root, 0);
            for t in 1..=12u32 {
                for trav in 0..3 {
                    let d = Disc { pos: 0.9, neg: 0.5, strat: t as f32 / (t as f32 + 1.0), plus: false, pred: false, hat: 1.0, pred_step: 1.0, adaptive: None, inst: 1.0, sums: true };
                    let n = a.ctx.hands[trav].len();
                    let (mut va, mut vb) = (vec![1.0f32; n], vec![2.0f32; n]);
                    let run = |g: &mut Game, out: &mut [f32], phases: bool| {
                        let refs: Vec<&[f32]> = g.ctx.init.iter().map(|v| v.as_slice()).collect();
                        let f = if phases { cfr } else { nodes };
                        f(&g.ctx, &mut g.root, trav, &refs, out, d, g.ctx.board_mask);
                    };
                    run(&mut a, &mut va, true);
                    run(&mut b, &mut vb, false);
                    assert_eq!(bits(&va), bits(&vb), "values: iteration {t}, player {trav}, work {work}, locked {locked}");
                    let (mut ra, mut rb) = (vec![], vec![]);
                    rows(&a.root, &mut ra);
                    rows(&b.root, &mut rb);
                    assert!(ra == rb, "stored rows: iteration {t}, player {trav}, work {work}, locked {locked}");
                }
            }
        }
    }

    /// `cfr_node` with its children node by node too: the walk before the phases.
    fn nodes(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[&[f32]], out: &mut [f32], d: Disc, board: u64) {
        OFF.set(true);
        cfr_node(ctx, node, trav, reach, out, d, board);
        OFF.set(false);
    }

    /// Each lane against its own `Terminal` call, bit for bit: random rivers, ranges and reaches (zeros, repeated values,
    /// a lane without reach), payoffs constant and by class, 2 and 4 lanes.
    #[test]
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
                    (0..1326u16).filter(|&c| !cards.contains(&cc[c as usize].0) && !cards.contains(&cc[c as usize].1) && next() % 100 < keep).collect()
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
            let reach: [Vec<Vec<f32>>; K] = std::array::from_fn(|q| {
                let sparse = next() % 5;
                hands.iter().enumerate().map(|(p, h)| h.iter().map(|_| match next() % 6 {
                    _ if q == empty && p == j => 0.0,
                    x if x < sparse => 0.0,
                    4 => 0.5,
                    _ => (next() >> 8) as f32 / (1u64 << 23) as f32,
                }).collect()).collect()
            });
            let mut pay = || (next() % 20000) as f32 as f64 / 100.0 - 100.0;
            let (us, oms): ([[[f64; 3]; 3]; K], [[f64; 3]; K]) = (std::array::from_fn(|_| std::array::from_fn(|_| std::array::from_fn(|_| pay()))), std::array::from_fn(|_| std::array::from_fn(|_| pay())));
            let wide = |p: usize| {
                let mut w = vec![[0.0f32; K]; hands[p].len()];
                v::interleave(std::array::from_fn(|q| &reach[q][p][..]), &mut w);
                w
            };
            let b = lanes::Board { hands: &hands, strength: &strength, order: &order, trav };
            let nt = hands[trav].len();
            let (table, folded) = (vec![0f32; crate::multiway::payoff::codes(3) * 3], [false; 3]);
            let compare = |lanes: &[[f32; K]], route: &dyn Fn(usize) -> Route, what: &str| {
                for q in 0..K {
                    let refs: Vec<&[f32]> = reach[q].iter().map(|v| v.as_slice()).collect();
                    let t = Terminal { trav, hands: &hands, strength: &strength, n_strength: ns, reach: &refs, table: &table, folded: &folded, board: 0, order: Some(&order) };
                    let (mut one, mut lane) = (vec![1.0f32; nt], vec![2.0f32; nt]);
                    t.eval_routed(&route(q), &mut one);
                    v::lane(lanes, q, &mut lane);
                    assert_eq!(bits(&lane), bits(&one), "{what}: lane {q} of {K}");
                }
            };
            let mut out = vec![[3.0f32; K]; nt];
            let u = std::array::from_fn(|a| std::array::from_fn(|c| std::array::from_fn(|q| us[q][a][c])));
            lanes::sweep_u(&b, sc, (j, &wide(j)), (k, &wide(k)), &u, &mut out);
            compare(&out, &|q| Route::Sweep { j: j as u8, k: k as u8, u: us[q] }, "sweep_u");
            for (l, d) in [(j, k), (k, j)] {
                for constant in [false, true] {
                    let om = |q: usize| if constant { [oms[q][0]; 3] } else { oms[q] };
                    let w = std::array::from_fn(|c| std::array::from_fn(|q| om(q)[c]));
                    lanes::two_way(&b, sc, (l, &wide(l)), (d, &wide(d)), w, constant, &mut out);
                    compare(&out, &|q| Route::TwoWay { l: l as u8, d: d as u8, om: om(q) }, "two_way");
                }
            }
        }
        let mut seed = 0x3aa7_u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed >> 33
        };
        // The scratch is reused across boards: a sweep must leave it clean.
        let (mut s2, mut s4) = (lanes::Scratch::new(), lanes::Scratch::new());
        for _ in 0..if cfg!(miri) { 1 } else { 40 } {
            check::<2>(&mut next, &mut s2);
            check::<4>(&mut next, &mut s4);
        }
    }
}
