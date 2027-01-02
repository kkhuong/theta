//! The walk that learns: one player's values below a node, his regrets and strategy sums updated on the way. Written once for any number of players
//! (results/one_loop_2027-01-01 has the trial, the numbers and the steps; what measures is `street/measure.rs`).
//!
//! It has two forms with the same bits. `nodes` goes node by node, the actions split over threads where that pays. `walk` takes a whole street in phases:
//! every decision's strategy and reaches on the way down, then the ends, several at a time, then values and updates on the way up. `enter` chooses.
//!
//! What differs between games is asked of traits: a tree's decisions (`Decision`: where its numbers are kept) and the game (`Game`: how many hands each
//! has, what an end is worth, how a card is dealt). They are fixed when the program is built, and so is the number of players `N`: two players pay
//! nothing for the other seats.

use rayon::prelude::*;

use crate::multiway::tree::MAX_PLAYERS;
pub(crate) use crate::solver::fast::Buf;
pub(crate) use crate::solver::fast::no_reach;
use crate::solver::fast::regret_match_into;
use crate::solver::Discount;

pub(crate) mod measure;

/// A decision's 16-bit (or 8-bit) rows.
pub(crate) trait PackedRows {
    fn load_regrets(&self, to: &mut [f32]);
    fn store_regrets(&mut self, from: &[f32], hands: usize);
    fn load_sums(&self, to: &mut [f32]);
    fn store_sums(&mut self, from: &[f32]);
}

/// What an update writes: the f32 rows, or the packed ones (then the f32 rows are empty), and the hands that do not learn.
pub(crate) struct Stored<'a, P> {
    pub regrets: &'a mut [f32],
    pub sums: &'a mut [f32],
    pub packed: Option<&'a mut P>,
    pub held: Option<&'a [bool]>,
}

/// A decision of a tree.
pub(crate) trait Decision {
    type Node;
    type Packed: PackedRows;
    fn player(&self) -> usize;
    fn children(&mut self) -> &mut [Self::Node];
    /// The f32 regrets (empty when packed).
    fn regrets(&self) -> &[f32];
    fn packed(&self) -> Option<&Self::Packed>;
    /// The locked hands and the rows they play.
    fn lock(&self) -> Option<(&[bool], &[f32])>;
    /// Whether anything is learned here.
    fn learns(&self) -> bool;
    fn stored(&mut self) -> Stored<'_, Self::Packed>;
    /// The average strategy of the player's `hands` into `to`.
    fn average(&self, hands: usize, to: &mut [f32]);
    /// Whether some hand's play is fixed here (a lock, a frozen hand), so that its best answer is that play.
    fn has_fixed(&self) -> bool;
    fn fixed(&self, hand: usize) -> bool;
}

/// A tree's node.
pub(crate) trait Node: Send + Sync + Sized {
    type Decision: Decision<Node = Self>;
    fn decision(&mut self) -> Option<&mut Self::Decision>;
    /// `decision`, to look at.
    fn seen(&self) -> Option<&Self::Decision>;
    /// What follows each action, if this is a decision.
    fn actions(&self) -> Option<&[Self]>;
}

/// A card still to come, put off to the end of the way down: its chance node, the reaches there, where its values go. The cards of a street's lines are
/// then worked on together.
pub(crate) struct Deal<const N: usize, T> {
    pub node: T,
    pub reach: [usize; N],
    pub out: usize,
}

/// Everybody's reach, by seat.
pub(crate) type Reaches<'r, const N: usize> = [&'r [f32]; N];

/// A game of `N` players as one player walks it. Reaches are offsets into the walk's `rows`, one for each seat.
pub(crate) trait Game<const N: usize>: Sync + Sized {
    /// Whether a decision of the walker that neither an opponent nor he reaches still has its regrets discounted when the walk comes straight to it. The
    /// two-player solver does; the general one leaves it alone, with two players too, as both 3-way GPU kernels do (they ask the decision's own reach only).
    const DISCOUNTS_WHERE_NOBODY_COMES: bool;
    type Node: Node;
    /// The ends noted on the way down.
    type Jobs;
    fn walker(&self) -> usize;
    fn hands(&self, player: usize) -> usize;
    /// This thread's scratch, emptied.
    fn scratch(&self) -> Box<Scratch<Self::Jobs>>;
    fn put_back(&self, scratch: Box<Scratch<Self::Jobs>>);
    /// Notes `node` if the walk stops there; whether it does.
    fn end(
        &self,
        node: &Self::Node,
        rows: &[f32],
        reach: [usize; N],
        out: usize,
        jobs: &mut Self::Jobs,
    ) -> bool;
    /// Whether `node`'s street is walked in phases (`walk`) if all opponents come there and it is not too large; else node by node.
    fn in_phases(&self, node: &Self::Node) -> bool;
    /// Whether the actions below `a` are worth a thread each.
    fn splits(&self, a: &<Self::Node as Node>::Decision) -> bool;
    /// Whether nothing below `node` can learn: an end, or the walker has folded.
    fn nothing_to_learn(&self, node: &Self::Node) -> bool;
    /// The value of `node` if the walk stops there; whether it does. (`end`, when it stands alone.)
    fn value_now(&self, node: &Self::Node, reach: Reaches<'_, N>, out: &mut [f32]) -> bool;
    /// The next card: every one dealt, each walked on its own (`enter`), and their sum.
    fn cards(&self, node: &mut Self::Node, reach: Reaches<'_, N>, out: &mut [f32]);
    /// `together`, valued at once into the action rows `cfv`.
    fn together_now(
        &self,
        _children: &[Self::Node],
        _reach: Reaches<'_, N>,
        _cfv: &mut [f32],
        _wide: usize,
    ) -> Pair {
        None
    }
    /// Two children of a decision of the walker that share one sweep, if there are such; they are noted here. Action `i`'s values go
    /// to `cfv + i * wide`.
    fn together(
        &self,
        _children: &[Self::Node],
        _reach: [usize; N],
        _cfv: usize,
        _wide: usize,
        _jobs: &mut Self::Jobs,
    ) -> Pair {
        None
    }
    /// The noted ends' values into `vals`. `split`: the batches across threads.
    fn value(&self, jobs: &mut Self::Jobs, rows: &[f32], vals: &mut [f32], split: bool);
    /// The values of the cards still to come into `vals`.
    fn deal(
        &self,
        deals: Vec<Deal<N, &mut Self::Node>>,
        rows: &[f32],
        vals: &mut [f32],
        split: bool,
    ) {
        deal_apart(self, deals, rows, vals, split);
    }
    /// What `a`'s player (of `n` hands, here with `base`) plays this round: `play`, unless the rule predicts.
    fn plays(
        &self,
        a: &<Self::Node as Node>::Decision,
        n: usize,
        base: &[f32],
        unpacked: Option<&mut [f32]>,
        strat: &mut [f32],
        reach: &mut [f32],
    ) {
        play(a, n, base, unpacked, strat, reach)
    }
    /// A decision of the walker after its children (`learn`, and what the game adds to it).
    fn update(
        &self,
        a: &mut <Self::Node as Node>::Decision,
        reach: Reaches<'_, N>,
        down: DownRows<'_>,
        cfv: &mut [f32],
        out: &mut [f32],
    );
}

/// A decision's strategy, decoded regrets (packed storage) and the player's reach after each action.
pub(crate) type DownRows<'a> = (&'a [f32], Option<&'a mut [f32]>, &'a [f32]);

/// What the way down did at a node, in visiting order (parents first); the way up visits the same nodes in the same order.
#[derive(Clone, Copy)]
enum Step {
    /// An end, or a subtree an opponent does not reach.
    Leaf,
    /// Somebody else's decision: its children's values.
    Theirs { cfv: usize },
    /// The walker's: strategy and reaches after it in `rows`, decoded regrets in `dec`, everybody's reach there.
    Ours {
        cfv: usize,
        strat: usize,
        dec: usize,
        pair: Pair,
        reach: [usize; MAX_PLAYERS],
    },
}

/// A walk's scratch, kept per thread; it only grows within a walk, stale contents.
#[derive(Default)]
pub(crate) struct Scratch<J> {
    pub rows: Vec<f32>,
    pub vals: Vec<f32>,
    dec: Vec<f32>,
    steps: Vec<Step>,
    pub jobs: J,
}

/// An action on the way through it: where its values go, what follows it, its player's reach behind it.
type Action<'a, T> = (&'a mut [f32], (&'a mut T, &'a [f32]));

/// Two actions of a decision of ours that are valued together, so that the walk leaves them out.
pub(crate) type Pair = Option<(usize, usize)>;

/// Whether action `i` is one of them.
fn is_of(pair: Pair, i: usize) -> bool {
    pair.is_some_and(|(x, y)| i == x || i == y)
}

impl Step {
    /// Where the values of the actions start, and the two that are there already; None where nothing is left to do on the way up.
    fn actions(self) -> Option<(usize, Pair)> {
        match self {
            Step::Leaf => None,
            Step::Theirs { cfv } => Some((cfv, None)),
            Step::Ours { cfv, pair, .. } => Some((cfv, pair)),
        }
    }
}

/// The actions the walk goes down, of `n_act`, each with the place of its `hands` values (they start at `cfv`): all but `pair`.
pub(crate) fn rows_below(
    pair: Pair,
    n_act: usize,
    (cfv, hands): (usize, usize),
) -> impl Iterator<Item = (usize, usize)> {
    (0..n_act)
        .filter(move |&i| !is_of(pair, i))
        .map(move |i| (i, cfv + i * hands))
}

/// A decision's row of `hands` at `out` of `vals`, and the rows of its actions, `all` values from `cfv` on.
pub(crate) fn value_rows(
    vals: &mut [f32],
    (out, hands): (usize, usize),
    (cfv, all): (usize, usize),
) -> (&mut [f32], &mut [f32]) {
    let (above, here) = vals.split_at_mut(cfv);
    (&mut above[out..out + hands], &mut here[..all])
}

#[cfg(test)]
impl<J> Scratch<J> {
    /// Entries of `rows`, `vals`, `dec`.
    pub(crate) fn sizes(&self) -> [usize; 3] {
        [&self.rows, &self.vals, &self.dec].map(Vec::len)
    }
}

/// How much of each row of `Scratch` is in use.
#[derive(Default)]
pub(crate) struct Used {
    rows: usize,
    vals: usize,
    dec: usize,
}

/// A street in phases as it begins: whether its work is split over threads, the scratch with everybody's reach in it (at `at`), the place of its values.
struct Begun<const N: usize, J> {
    split: bool,
    s: Box<Scratch<J>>,
    used: Used,
    at: [usize; N],
    root: usize,
}

impl<const N: usize, J> Begun<N, J> {
    /// From `node`, whose values take `wide` entries.
    fn of<G: Game<N, Jobs = J>>(g: &G, node: &G::Node, reach: Reaches<'_, N>, wide: usize) -> Self {
        let (mut s, mut used) = (g.scratch(), Used::default());
        let at = reach.map(|r| {
            let at = take(&mut s.rows, &mut used.rows, r.len());
            s.rows[at..at + r.len()].copy_from_slice(r);
            at
        });
        let root = take(&mut s.vals, &mut used.vals, wide);
        Begun {
            split: node.seen().is_some_and(|a| g.splits(a)),
            s,
            used,
            at,
            root,
        }
    }
}

/// The next `len` entries after `*at` of `v`, grown if needed; returns their start.
pub(crate) fn take(v: &mut Vec<f32>, at: &mut usize, len: usize) -> usize {
    let s = *at;
    *at += len;
    if v.len() < *at {
        v.resize(*at, 0.0);
    }
    s
}

/// Everybody's reach at the offsets `at` of `rows`.
pub(crate) fn rows_of<'r, const N: usize, G: Game<N>>(
    g: &G,
    rows: &'r [f32],
    at: [usize; N],
) -> Reaches<'r, N> {
    std::array::from_fn(|p| &rows[at[p]..at[p] + g.hands(p)])
}

/// Whether every opponent of `me` comes here with some hand.
#[inline(always)]
pub(crate) fn all_come<const N: usize>(reach: &Reaches<'_, N>, me: usize) -> bool {
    (0..N).all(|p| p == me || !no_reach(reach[p]))
}

/// `all_come` at the offsets `at` of `rows`. (Only the opponents' rows are looked up.)
#[inline(always)]
fn all_come_at<const N: usize, G: Game<N>>(g: &G, rows: &[f32], at: [usize; N], me: usize) -> bool {
    (0..N).all(|p| p == me || !no_reach(&rows[at[p]..at[p] + g.hands(p)]))
}

/// Whether `node`'s street has at most `kernel::PHASE_ROWS` action rows from here.
pub(crate) fn fits<T: Node>(node: &T) -> bool {
    crate::kernel::in_phase_rows(node, &T::actions, &mut crate::kernel::phase_rows())
}

/// The walk below `node`: the walker's values into `out`, its decisions updated.
#[inline(always)]
pub(crate) fn enter<const N: usize, G: Game<N>>(
    g: &G,
    node: &mut G::Node,
    reach: Reaches<'_, N>,
    out: &mut [f32],
) {
    if g.in_phases(node) && all_come(&reach, g.walker()) && fits(node) {
        return walk(g, node, reach, out);
    }
    nodes(g, node, reach, out)
}

/// `enter` at one node, what is below through `enter`.
pub(crate) fn nodes<const N: usize, G: Game<N>>(
    g: &G,
    node: &mut G::Node,
    reach: Reaches<'_, N>,
    out: &mut [f32],
) {
    let me = g.walker();
    let nt = out.len();
    let own = node.decision().is_some_and(|a| a.player() == me);
    // Where an opponent does not come everything is worth 0, but our decisions still learn: DCFR discounts their regrets and adds
    // our own reach to their strategy sums whatever the opponents do. Skipping them stalls a solve (results/b200_stall_2026-12-23,
    // results/multiway_zero_reach_2026-12-23). Where we do not come either, nothing a reader sees would change.
    if (!own || !G::DISCOUNTS_WHERE_NOBODY_COMES) && !all_come(&reach, me) {
        out.fill(0.0);
        if no_reach(reach[me]) || g.nothing_to_learn(node) {
            return;
        }
        if let Some(a) = node.decision().filter(|_| !own) {
            // Somebody else's decision: every child stays without that reach, so the reaches pass down as they are.
            let split = g.splits(a);
            each(a.children(), split, |child| {
                enter(g, child, reach, &mut Buf::new(nt))
            });
            return;
        }
    }
    if g.value_now(node, reach, out) {
        return;
    }
    let Some(a) = node.decision() else {
        return g.cards(node, reach, out);
    };
    let p = a.player();
    let n = g.hands(p);
    let len = a.children().len() * n;
    let split = g.splits(a);
    let (mut strat, mut below) = (Buf::new(len), Buf::new(len));
    let mut decoded = a.packed().is_some().then(|| Buf::new(len));
    g.plays(
        a,
        n,
        reach[p],
        decoded.as_deref_mut(),
        &mut strat,
        &mut below,
    );
    let mut cfv = Buf::new(a.children().len() * nt);
    let pair = if own {
        g.together_now(a.children(), reach, &mut cfv, nt)
    } else {
        None
    };
    let one = |(i, (row, (child, r))): (usize, Action<'_, G::Node>)| {
        if !is_of(pair, i) {
            let mut next = reach;
            next[p] = r;
            enter(g, child, next, row);
        }
    };
    if split {
        cfv.par_chunks_mut(nt)
            .zip(a.children().par_iter_mut().zip(below.par_chunks(n)))
            .enumerate()
            .for_each(one);
    } else {
        cfv.chunks_mut(nt)
            .zip(a.children().iter_mut().zip(below.chunks(n)))
            .enumerate()
            .for_each(one);
    }
    if own {
        g.update(
            a,
            reach,
            (&strat, decoded.as_deref_mut(), &below),
            &mut cfv,
            out,
        );
    } else {
        sum_rows(&cfv, out);
    }
}

fn each<T: Send>(items: &mut [T], split: bool, f: impl Fn(&mut T) + Sync + Send) {
    if split {
        items.par_iter_mut().for_each(f);
    } else {
        items.iter_mut().for_each(f);
    }
}

/// The walk of a street from a decision every opponent reaches: the walker's values into `out`, its decisions updated.
pub(crate) fn walk<const N: usize, G: Game<N>>(
    g: &G,
    node: &mut G::Node,
    reach: Reaches<'_, N>,
    out: &mut [f32],
) {
    let Begun {
        split,
        mut s,
        mut used,
        at,
        root,
    } = Begun::of(g, node, reach, out.len());
    s.steps.clear();
    let mut deals = vec![];
    down(g, node, &mut s, &mut used, at, root, &mut deals);
    let Scratch {
        rows, vals, jobs, ..
    } = &mut *s;
    g.value(jobs, rows, vals, split);
    if !deals.is_empty() {
        g.deal(deals, rows, vals, split);
    }
    up(g, node, &mut s, &mut 0, root);
    out.copy_from_slice(&s.vals[root..root + out.len()]);
    g.put_back(s);
}

fn down<'n, const N: usize, G: Game<N>>(
    g: &G,
    node: &'n mut G::Node,
    s: &mut Scratch<G::Jobs>,
    used: &mut Used,
    at: [usize; N],
    out: usize,
    deals: &mut Vec<Deal<N, &'n mut G::Node>>,
) {
    let me = g.walker();
    let nt = g.hands(me);
    let own = node.decision().is_some_and(|a| a.player() == me);
    if (!own || !G::DISCOUNTS_WHERE_NOBODY_COMES) && !all_come_at(g, &s.rows, at, me) {
        nodes(g, node, rows_of(g, &s.rows, at), &mut s.vals[out..out + nt]);
        s.steps.push(Step::Leaf);
        return;
    }
    if g.end(node, &s.rows, at, out, &mut s.jobs) {
        s.steps.push(Step::Leaf);
        return;
    }
    if node.decision().is_none() {
        deals.push(Deal {
            node,
            reach: at,
            out,
        });
        s.steps.push(Step::Leaf);
        return;
    }
    let Some(a) = node.decision() else {
        unreachable!("asked above")
    };
    let p = a.player();
    let n = g.hands(p);
    let n_act = a.children().len();
    let len = n_act * n;
    let cfv = take(&mut s.vals, &mut used.vals, n_act * nt);
    let (pair, below);
    if own {
        let strat = take(&mut s.rows, &mut used.rows, 2 * len);
        let dec = if a.packed().is_some() {
            take(&mut s.dec, &mut used.dec, len)
        } else {
            0
        };
        below = strat + len;
        let (above, here) = s.rows.split_at_mut(strat);
        let (st, re) = here[..2 * len].split_at_mut(len);
        let un = a.packed().is_some().then(|| &mut s.dec[dec..dec + len]);
        g.plays(a, n, &above[at[p]..at[p] + n], un, st, re);
        pair = g.together(a.children(), at, cfv, nt, &mut s.jobs);
        s.steps.push(Step::Ours {
            cfv,
            strat,
            dec,
            pair,
            reach: std::array::from_fn(|p| at.get(p).copied().unwrap_or(0)),
        });
    } else {
        // Their strategy is needed only for the reaches: not kept.
        below = take(&mut s.rows, &mut used.rows, len);
        pair = None;
        let mut st = Buf::new(len);
        let mut un = a.packed().is_some().then(|| Buf::new(len));
        let (above, here) = s.rows.split_at_mut(below);
        g.plays(
            a,
            n,
            &above[at[p]..at[p] + n],
            un.as_deref_mut(),
            &mut st,
            &mut here[..len],
        );
        s.steps.push(Step::Theirs { cfv });
    }
    for (i, child) in a.children().iter_mut().enumerate() {
        if is_of(pair, i) {
            continue;
        }
        let row = cfv + i * nt;
        let mut next = at;
        next[p] = below + i * n;
        down(g, child, s, used, next, row, deals);
    }
}

fn up<const N: usize, G: Game<N>>(
    g: &G,
    node: &mut G::Node,
    s: &mut Scratch<G::Jobs>,
    step: &mut usize,
    out: usize,
) {
    let this = s.steps[*step];
    *step += 1;
    let Some((cfv, pair)) = this.actions() else {
        return;
    };
    let Some(a) = node.decision() else {
        unreachable!("a step of another tree")
    };
    let nt = g.hands(g.walker());
    let p = a.player();
    let n = g.hands(p);
    let n_act = a.children().len();
    for (i, row) in rows_below(pair, n_act, (cfv, nt)) {
        up(g, &mut a.children()[i], s, step, row);
    }
    let (out, cfv) = value_rows(&mut s.vals, (out, nt), (cfv, n_act * nt));
    match this {
        Step::Ours {
            strat, dec, reach, ..
        } => {
            let len = n_act * n;
            let (st, re) = s.rows[strat..strat + 2 * len].split_at(len);
            let un = a.packed().is_some().then(|| &mut s.dec[dec..dec + len]);
            let reach = rows_of(g, &s.rows, std::array::from_fn(|p| reach[p]));
            g.update(a, reach, (st, un, re), cfv, out);
        }
        _ => sum_rows(cfv, out),
    }
}

/// The cards `deals`, each walked on its own, into `vals`.
pub(crate) fn deal_apart<const N: usize, G: Game<N>>(
    g: &G,
    deals: Vec<Deal<N, &mut G::Node>>,
    rows: &[f32],
    vals: &mut [f32],
    split: bool,
) {
    let nt = g.hands(g.walker());
    let outs: Vec<usize> = deals.iter().map(|d| d.out).collect();
    // One buffer of this thread: rows made on other threads and freed here would empty their pools.
    let mut worth = Buf::new(deals.len() * nt);
    let one = |(row, d): (&mut [f32], Deal<N, &mut G::Node>)| {
        nodes(g, d.node, rows_of(g, rows, d.reach), row)
    };
    if split {
        worth.par_chunks_mut(nt).zip(deals).for_each(one);
    } else {
        worth.chunks_mut(nt).zip(deals).for_each(one);
    }
    worth
        .chunks(nt)
        .zip(outs)
        .for_each(|(row, out)| vals[out..out + nt].copy_from_slice(row));
}

/// The strategy of `a`'s player (`n` hands), its reach `base` times the strategy and, from packed storage, the decoded
/// regrets (`unpacked`, given exactly when `a` is packed).
pub(crate) fn play<D: Decision>(
    a: &D,
    n: usize,
    base: &[f32],
    mut unpacked: Option<&mut [f32]>,
    strat: &mut [f32],
    reach: &mut [f32],
) {
    if let Some(pk) = a.packed() {
        pk.load_regrets(
            unpacked
                .as_deref_mut()
                .expect("a row for the decoded regrets"),
        );
    }
    regret_match_into(unpacked.as_deref().unwrap_or(a.regrets()), n, strat);
    play_locked(a, strat);
    come_after(base, strat, reach);
}

/// Locked hands play their locked rows.
pub(crate) fn play_locked<D: Decision>(a: &D, strat: &mut [f32]) {
    let Some((mask, rows)) = a.lock() else { return };
    let n = mask.len();
    for (srow, lrow) in strat.chunks_exact_mut(n).zip(rows.chunks_exact(n)) {
        for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(mask) {
            if m {
                *s = x;
            }
        }
    }
}

/// The reach `base` after each action of `strat`. (One pass, not a copy and then a multiply: the same products.)
pub(crate) fn come_after(base: &[f32], strat: &[f32], reach: &mut [f32]) {
    let n = base.len();
    for (row, srow) in reach.chunks_exact_mut(n).zip(strat.chunks_exact(n)) {
        for ((r, &x), &b) in row.iter_mut().zip(srow).zip(base) {
            *r = x * b;
        }
    }
}

/// The value of a decision of the walker: the strategy-weighted sum of the action rows.
pub(crate) fn played_value(cfv: &[f32], strat: &[f32], out: &mut [f32]) {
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

/// The sum of the action rows `cfv` into `out` (somebody else's decision).
pub(crate) fn sum_rows(cfv: &[f32], out: &mut [f32]) {
    let nt = out.len();
    out.copy_from_slice(&cfv[..nt]);
    for row in cfv[nt..].chunks_exact(nt) {
        for (o, &c) in out.iter_mut().zip(row) {
            *o += c;
        }
    }
}

/// `f` of `row`, the hands `held` as they were.
fn holding(row: &mut [f32], held: Option<&[bool]>, f: impl FnOnce(&mut [f32])) {
    let Some(held) = held else { return f(row) };
    let old = Buf::copy_of(row);
    f(row);
    for (srow, orow) in row
        .chunks_exact_mut(held.len())
        .zip(old.chunks_exact(held.len()))
    {
        for ((x, &o), &m) in srow.iter_mut().zip(orow).zip(held) {
            if m {
                *x = o;
            }
        }
    }
}

/// A decision of the walker after its children: its value into `out` from their values `cfv`, then DCFR's update of the
/// regrets and strategy sums. A decision that does not learn keeps the regret match it had.
pub(crate) fn learn<D: Decision>(
    a: &mut D,
    d: Discount,
    (strat, unpacked, reach): DownRows<'_>,
    cfv: &[f32],
    out: &mut [f32],
) {
    let n = out.len();
    played_value(cfv, strat, out);
    if !a.learns() {
        return;
    }
    let to = a.stored();
    let held = to.held;
    let regrets: &mut [f32] = match unpacked {
        Some(b) => b,
        None => to.regrets,
    };
    learn_regrets(regrets, held, d, cfv, out);
    if let Some(pk) = to.packed {
        pk.store_regrets(regrets, n);
        let mut sums = Buf::new(cfv.len());
        pk.load_sums(&mut sums);
        learn_sums(&mut sums, held, d, reach);
        pk.store_sums(&sums);
    } else {
        learn_sums(to.sums, held, d, reach);
    }
}

/// DCFR's update of a decision's regrets from its actions' values `cfv` and its own `out`; the hands `held` learn nothing.
pub(crate) fn learn_regrets(
    regrets: &mut [f32],
    held: Option<&[bool]>,
    d: Discount,
    cfv: &[f32],
    out: &[f32],
) {
    let n = out.len();
    let learned = |r: f32, c: f32, v: f32| r * if r > 0.0 { d.pos } else { d.neg } + (c - v);
    for (rrow, crow) in regrets.chunks_exact_mut(n).zip(cfv.chunks_exact(n)) {
        match held {
            None => {
                for ((r, &c), &v) in rrow.iter_mut().zip(crow).zip(out) {
                    *r = learned(*r, c, v);
                }
            }
            Some(held) => {
                for (((r, &c), &v), &m) in rrow.iter_mut().zip(crow).zip(out).zip(held) {
                    if !m {
                        *r = learned(*r, c, v);
                    }
                }
            }
        }
    }
}

/// DCFR's update of a decision's strategy sums: the player's own reach after each action is added.
pub(crate) fn learn_sums(sums: &mut [f32], held: Option<&[bool]>, d: Discount, reach: &[f32]) {
    holding(sums, held, |sums| {
        for (s, &r) in sums.iter_mut().zip(reach) {
            *s = *s * d.strat + r;
        }
    });
}
