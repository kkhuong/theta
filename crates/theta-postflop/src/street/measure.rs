//! The walk that measures: what the average strategies are worth to one player, as he plays (`Worth::Played`) and with his best answer (`Worth::Best`), one
//! or both at once. Nothing is updated. The same two forms as the walk that learns: node by node, and a street in phases.
//!
//! A node's values are `K` rows of hands, one for each worth asked for, one after the other (`wide` values in all). An end is worth the same whatever is
//! asked, so it is valued once, into the first row.

use rayon::prelude::*;

use super::{all_come, fits, play_locked, rows_below, rows_of, sum_rows, take, value_rows};
use super::{is_of, Begun, Buf, Deal, Decision, Game, Node, Reaches, Scratch, Used};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Worth {
    /// Under the walker's own average strategy.
    Played,
    /// With his best action, hand by hand; where a hand's play is fixed (a lock, a frozen hand), that play.
    Best,
}

/// What a measuring walk asks of a game beside `Game`.
pub(crate) trait Measured<const N: usize>: Game<N> {
    /// The next card: every one dealt, each measured on its own (`measure`), and their sum. Cards a reduced tree leaves out are measured on their own
    /// where an opponent plays suit twins apart.
    fn cards_measured<const K: usize>(
        &self,
        node: &Self::Node,
        reach: Reaches<'_, N>,
        ask: [Worth; K],
        out: &mut [f32],
    );
    /// The cards still to come of a street's lines into `vals`, all `K` rows of each.
    fn deal_measured<const K: usize>(
        &self,
        deals: Vec<Deal<N, &Self::Node>>,
        ask: [Worth; K],
        rows: &[f32],
        vals: &mut [f32],
        split: bool,
    ) {
        deal_apart(self, deals, ask, rows, vals, split);
    }

    /// The worth of `node` to the walker, `K` rows of his hands. His own reach is not read.
    fn measure<const K: usize>(
        &self,
        node: &Self::Node,
        reach: Reaches<'_, N>,
        ask: [Worth; K],
        out: &mut [f32],
    ) {
        if !all_come(&reach, self.walker()) {
            return out.fill(0.0);
        }
        if self.in_phases(node) && fits(node) {
            return self.street(node, reach, ask, out);
        }
        self.measure_node(node, reach, ask, out)
    }

    /// `measure` at one node that every opponent reaches, what is below through `measure`.
    fn measure_node<const K: usize>(
        &self,
        node: &Self::Node,
        reach: Reaches<'_, N>,
        ask: [Worth; K],
        out: &mut [f32],
    ) {
        let me = self.walker();
        let nt = self.hands(me);
        if self.value_now(node, reach, &mut out[..nt]) {
            return repeat::<K>(out);
        }
        let (Some(a), Some(after)) = (node.seen(), node.actions()) else {
            return self.cards_measured(node, reach, ask, out);
        };
        let wide = K * nt;
        let split = self.splits(a);
        let mut cfv = Buf::new(after.len() * wide);
        let p = a.player();
        if p == me {
            let pair = self.together_now(after, reach, &mut cfv, wide);
            each_row(&mut cfv, wide, after, split, |i, next, row| {
                if is_of(pair, i) {
                    repeat::<K>(row)
                } else {
                    self.measure(next, reach, ask, row)
                }
            });
            worth(a, after.len(), ask, &cfv, out);
        } else {
            let n = self.hands(p);
            let mut below = Buf::new(after.len() * n);
            come_on_average(a, n, reach[p], &mut below);
            each_row(&mut cfv, wide, after, split, |i, next, row| {
                let mut there = reach;
                there[p] = &below[i * n..(i + 1) * n];
                self.measure(next, there, ask, row)
            });
            sum_rows(&cfv, out);
        }
    }

    /// A street in phases: `measure` at a decision every opponent reaches.
    fn street<const K: usize>(
        &self,
        node: &Self::Node,
        reach: Reaches<'_, N>,
        ask: [Worth; K],
        out: &mut [f32],
    ) {
        let wide = out.len();
        let Begun {
            split,
            mut s,
            mut used,
            at,
            root,
        } = Begun::of(self, node, reach, wide);
        let mut later = Later {
            met: Vec::with_capacity(DECISIONS),
            ends: vec![],
            deals: vec![],
        };
        self.down::<K>(node, &mut s, &mut used, at, root, &mut later);
        let Later { met, ends, deals } = later;
        let Scratch {
            rows, vals, jobs, ..
        } = &mut *s;
        self.value(jobs, rows, vals, split);
        if K > 1 {
            ends.iter()
                .for_each(|&end| repeat::<K>(&mut vals[end..end + wide]));
        }
        if !deals.is_empty() {
            self.deal_measured(deals, ask, rows, vals, split);
        }
        // Nothing is changed below a decision, so the way up is the list from its end: what is below comes before its parent.
        for Met { a, n_act, cfv, out } in met.into_iter().rev() {
            let (out, cfv) = value_rows(vals, (out, wide), (cfv, n_act * wide));
            if a.player() == self.walker() {
                worth(a, n_act, ask, cfv, out);
            } else {
                sum_rows(cfv, out);
            }
        }
        out.copy_from_slice(&vals[root..root + wide]);
        self.put_back(s);
    }

    /// The way down of a street: reaches, ends and decisions from `node` on, its values to go to `out`.
    fn down<'n, const K: usize>(
        &self,
        node: &'n Self::Node,
        s: &mut Scratch<Self::Jobs>,
        used: &mut Used,
        at: [usize; N],
        out: usize,
        later: &mut Later<'n, N, Self::Node>,
    ) {
        let me = self.walker();
        let wide = K * self.hands(me);
        if !all_come(&rows_of(self, &s.rows, at), me) {
            return s.vals[out..out + wide].fill(0.0);
        }
        if self.end(node, &s.rows, at, out, &mut s.jobs) {
            // (With one worth asked there is nothing to repeat.)
            if K > 1 {
                later.ends.push(out);
            }
            return;
        }
        let (Some(a), Some(after)) = (node.seen(), node.actions()) else {
            return later.deals.push(Deal {
                node,
                reach: at,
                out,
            });
        };
        let p = a.player();
        let n = self.hands(p);
        let n_act = after.len();
        let cfv = take(&mut s.vals, &mut used.vals, n_act * wide);
        later.met.push(Met { a, n_act, cfv, out });
        let (mut pair, mut below) = (None, None);
        if p == me {
            pair = self.together(after, at, cfv, wide, &mut s.jobs);
            if let (Some((x, y)), true) = (pair, K > 1) {
                later.ends.extend([cfv + x * wide, cfv + y * wide]);
            }
        } else {
            let to = take(&mut s.rows, &mut used.rows, n_act * n);
            let (above, here) = s.rows.split_at_mut(to);
            come_on_average(a, n, &above[at[p]..at[p] + n], &mut here[..n_act * n]);
            below = Some(to);
        }
        for (i, row) in rows_below(pair, n_act, (cfv, wide)) {
            let mut next = at;
            if let Some(below) = below {
                next[p] = below + i * n;
            }
            self.down::<K>(&after[i], s, used, next, row, later);
        }
    }
}

/// The first of `K` rows copied to the others.
pub(crate) fn repeat<const K: usize>(rows: &mut [f32]) {
    let nt = rows.len() / K;
    (1..K).for_each(|k| rows.copy_within(..nt, k * nt));
}

/// `f` of each item with its place and its row of `wide` values.
pub(crate) fn each_row<T: Sync>(
    rows: &mut [f32],
    wide: usize,
    items: &[T],
    split: bool,
    f: impl Fn(usize, &T, &mut [f32]) + Sync,
) {
    if split {
        rows.par_chunks_mut(wide)
            .zip(items)
            .enumerate()
            .for_each(|(i, (row, item))| f(i, item, row));
    } else {
        rows.chunks_mut(wide)
            .zip(items)
            .enumerate()
            .for_each(|(i, (row, item))| f(i, item, row));
    }
}

/// The reach `base` of `a`'s player after each action, as he plays on average.
pub(crate) fn come_on_average<D: Decision>(a: &D, n: usize, base: &[f32], below: &mut [f32]) {
    a.average(n, below);
    for row in below.chunks_exact_mut(n) {
        for (r, &b) in row.iter_mut().zip(base) {
            *r *= b;
        }
    }
}

/// The worth of a decision of the walker from that of its `n_act` actions, `cfv`. `Played` is asked before `Best`, which puts locks into the average.
pub(crate) fn worth<const K: usize, D: Decision>(
    a: &D,
    n_act: usize,
    ask: [Worth; K],
    cfv: &[f32],
    out: &mut [f32],
) {
    let nt = out.len() / K;
    assert!(
        ask.windows(2)
            .all(|two| two != [Worth::Best, Worth::Played]),
        "the average is asked first"
    );
    let mut average = (ask.contains(&Worth::Played) || a.has_fixed()).then(|| {
        let mut st = Buf::new(n_act * nt);
        a.average(nt, &mut st);
        st
    });
    for (k, out) in out.chunks_exact_mut(nt).enumerate() {
        // (Action `i`'s values, as far as anybody reads them: to the end of `cfv`.)
        let row = |i: usize| &cfv[(i * K + k) * nt..];
        match ask[k] {
            Worth::Played => {
                let st = average.as_deref().expect("made above");
                out.fill(0.0);
                for (i, srow) in st.chunks_exact(nt).enumerate() {
                    for ((o, &c), &s) in out.iter_mut().zip(row(i)).zip(srow) {
                        *o += c * s;
                    }
                }
            }
            Worth::Best => {
                out.copy_from_slice(&row(0)[..nt]);
                for i in 1..n_act {
                    for (o, &c) in out.iter_mut().zip(row(i)) {
                        *o = theta_runtime::gains::max32(*o, c);
                    }
                }
                // A best answer cannot deviate where a hand's play is fixed.
                if a.has_fixed() {
                    let st = average.as_deref_mut().expect("made above");
                    play_locked(a, st);
                    for h in (0..nt).filter(|&h| a.fixed(h)) {
                        out[h] = (0..n_act).map(|i| row(i)[h] * st[i * nt + h]).sum();
                    }
                }
            }
        }
    }
}

/// A decision the way down came to: its actions' values from `cfv` on, its own at `out`.
pub(crate) struct Met<'n, D> {
    a: &'n D,
    n_act: usize,
    cfv: usize,
    out: usize,
}

/// Room for a street's decisions from the start: few streets have more.
const DECISIONS: usize = 32;

/// What the way down leaves for later: the decisions, parents before what is below them; where an end's first row is to be repeated; the cards.
pub(crate) struct Later<'n, const N: usize, T: Node> {
    met: Vec<Met<'n, T::Decision>>,
    ends: Vec<usize>,
    deals: Vec<Deal<N, &'n T>>,
}

/// The cards `deals`, each measured on its own, into `vals`.
pub(crate) fn deal_apart<const N: usize, const K: usize, G: Measured<N>>(
    g: &G,
    deals: Vec<Deal<N, &G::Node>>,
    ask: [Worth; K],
    rows: &[f32],
    vals: &mut [f32],
    split: bool,
) {
    let wide = K * g.hands(g.walker());
    let mut worth = Buf::new(deals.len() * wide);
    each_row(&mut worth, wide, &deals, split, |_, d, row| {
        g.measure_node(d.node, rows_of(g, rows, d.reach), ask, row)
    });
    worth
        .chunks(wide)
        .zip(&deals)
        .for_each(|(row, d)| vals[d.out..d.out + wide].copy_from_slice(row));
}
