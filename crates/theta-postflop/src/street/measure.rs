//! The walk that measures: what the average strategies are worth to one player, as he plays (`Worth::Played`) and with his best answer (`Worth::Best`), one
//! or both at once. Nothing is updated. The same two forms as the walk that learns: node by node, and a street in phases.
//!
//! A node's values are `K` rows of hands, one for each worth asked for, one after the other (`wide` values in all). An end is worth the same whatever is
//! asked, so it is valued once, into the first row.

use rayon::prelude::*;

use super::{all_come, all_come_at, fits, play_locked, rows_of, sum_rows, take, value_rows};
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
    /// The reach `base` of `a`'s player, not the walker, after each action, as he plays on average.
    #[inline(always)]
    fn come(
        &self,
        a: &<Self::Node as Node>::Decision,
        hands: usize,
        base: &[f32],
        below: &mut [f32],
    ) {
        come_on_average(a, hands, base, below)
    }
    /// The worth of a decision of the walker from that of its actions (`worth`).
    #[inline(always)]
    fn worth<const K: usize>(
        &self,
        a: &<Self::Node as Node>::Decision,
        ask: [Worth; K],
        action_values: &[f32],
        out: &mut [f32],
    ) {
        worth(a, action_values.len() / out.len(), ask, action_values, out)
    }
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

    /// The worth of `node` to the walker, `K` rows of his hands, where every opponent comes: the caller has asked (`all_come`; else it is worth 0). Asked
    /// once, because on a flop a second look at the reach behind every card is 1 % of a check. His own reach is not read.
    #[inline(always)]
    fn measure<const K: usize>(
        &self,
        node: &Self::Node,
        reach: Reaches<'_, N>,
        ask: [Worth; K],
        out: &mut [f32],
    ) {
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
            self.worth(a, ask, &cfv, out);
        } else {
            let n = self.hands(p);
            let mut below = Buf::new(after.len() * n);
            self.come(a, n, reach[p], &mut below);
            each_row(&mut cfv, wide, after, split, |i, next, row| {
                let mut there = reach;
                there[p] = &below[i * n..(i + 1) * n];
                if all_come(&there, me) {
                    self.measure(next, there, ask, row)
                } else {
                    row.fill(0.0)
                }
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
            met: Decisions::default(),
            ends: vec![],
            deals: vec![],
        };
        self.down::<K>(node, &mut s, &mut used, at, root, &mut later);
        let Scratch {
            rows, vals, jobs, ..
        } = &mut *s;
        self.value(jobs, rows, vals, split);
        if K > 1 {
            later
                .ends
                .iter()
                .for_each(|&end| repeat::<K>(&mut vals[end..end + wide]));
        }
        if !later.deals.is_empty() {
            self.deal_measured(std::mem::take(&mut later.deals), ask, rows, vals, split);
        }
        // Nothing is changed below a decision, so the way up is the list from its end: what is below comes before its parent.
        for &Met { a, n_act, cfv, out } in later.met.last_to_first() {
            let (out, cfv) = value_rows(vals, (out, wide), (cfv, n_act * wide));
            if a.player() == self.walker() {
                self.worth(a, ask, cfv, out);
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
        if !all_come_at(self, &s.rows, at, me) {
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
            self.come(a, n, &above[at[p]..at[p] + n], &mut here[..n_act * n]);
            below = Some(to);
        }
        for (i, child) in after.iter().enumerate() {
            if is_of(pair, i) {
                continue;
            }
            let mut next = at;
            if let Some(below) = below {
                next[p] = below + i * n;
            }
            self.down::<K>(child, s, used, next, cfv + i * wide, later);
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

/// Each hand's best action's worth, from the rows of the actions (a value that is not a number stays).
pub(crate) fn best_worth<'v>(mut actions: impl Iterator<Item = &'v [f32]>, out: &mut [f32]) {
    out.copy_from_slice(actions.next().expect("a decision has actions"));
    for values in actions {
        for (best, &value) in out.iter_mut().zip(values) {
            *best = theta_runtime::gains::max32(*best, value);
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
        // (The values of each action under this question.)
        let rows = || {
            cfv.chunks_exact(K * nt)
                .map(|all| &all[k * nt..(k + 1) * nt])
        };
        match ask[k] {
            Worth::Played => {
                let st = average.as_deref().expect("made above");
                out.fill(0.0);
                for (row, srow) in rows().zip(st.chunks_exact(nt)) {
                    for ((o, &c), &s) in out.iter_mut().zip(row).zip(srow) {
                        *o += c * s;
                    }
                }
            }
            Worth::Best => {
                best_worth(rows(), out);
                // A best answer cannot deviate where a hand's play is fixed.
                if a.has_fixed() {
                    let st = average.as_deref_mut().expect("made above");
                    play_locked(a, st);
                    for h in (0..nt).filter(|&h| a.fixed(h)) {
                        out[h] = rows()
                            .zip(st.chunks_exact(nt))
                            .map(|(row, s)| row[h] * s[h])
                            .sum();
                    }
                }
            }
        }
    }
}

/// The walker's best answer at a decision, hand by hand: the first of the actions that are worth most to it. Its worth (`Worth::Best`) into `hand_values`.
pub(crate) fn best_actions<D: Decision>(
    decision: &D,
    action_values: &[f32],
    hand_values: &mut [f32],
) -> Vec<usize> {
    let hands = hand_values.len();
    let n_act = action_values.len() / hands;
    worth(decision, n_act, [Worth::Best], action_values, hand_values);
    let first = |(hand, &best): (usize, &f32)| {
        (0..n_act)
            .find(|action| action_values[action * hands + hand] == best)
            .unwrap_or(0)
    };
    hand_values.iter().enumerate().map(first).collect()
}

/// The reaches of a walk that writes a best answer (the rule `Answer` of both games): the others play their averages, and the walker (`own`) comes to every
/// decision of his with every hand, whatever it will answer there.
pub(crate) fn come_to_answer<D: Decision>(
    decision: &D,
    own: bool,
    hands: usize,
    base: &[f32],
    below: &mut [f32],
) {
    if own {
        below
            .chunks_exact_mut(hands)
            .for_each(|row| row.copy_from_slice(base));
    } else {
        come_on_average(decision, hands, base, below);
    }
}

/// A decision the way down came to: its actions' values from `cfv` on, its own at `out`.
pub(crate) struct Met<'n, D> {
    a: &'n D,
    n_act: usize,
    cfv: usize,
    out: usize,
}

/// A street's decisions in the order of the way down. The first are kept in place: with few hands an allocation for every street shows in the time of a check.
struct Decisions<'n, D> {
    first: [Option<Met<'n, D>>; FIRST_DECISIONS],
    more: Vec<Met<'n, D>>,
    len: usize,
}

/// Few streets have more decisions.
const FIRST_DECISIONS: usize = 24;

impl<D> Default for Decisions<'_, D> {
    fn default() -> Self {
        Decisions {
            first: [const { None }; FIRST_DECISIONS],
            more: vec![],
            len: 0,
        }
    }
}

impl<'n, D> Decisions<'n, D> {
    fn push(&mut self, met: Met<'n, D>) {
        match self.first.get_mut(self.len) {
            Some(place) => *place = Some(met),
            None => self.more.push(met),
        }
        self.len += 1;
    }

    fn last_to_first(&self) -> impl Iterator<Item = &Met<'n, D>> {
        let kept = &self.first[..self.len.min(FIRST_DECISIONS)];
        self.more.iter().rev().chain(kept.iter().rev().flatten())
    }
}

/// What the way down leaves for later: the decisions, parents before what is below them; where an end's first row is to be repeated; the cards.
pub(crate) struct Later<'n, const N: usize, T: Node> {
    met: Decisions<'n, T::Decision>,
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
