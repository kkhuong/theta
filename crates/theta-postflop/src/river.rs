//! `walk` (and `variants::walk_k`, `br_walk`) over a river subtree in three phases, so its terminals are valued several at a time (`lanes.rs`):
//!
//! 1. **down**: every decision's strategy and reaches, depth-first, into one scratch block; each terminal the
//!    opponent reaches becomes a job (its reach row, its payoff, where its values go);
//! 2. **terminals**: a river subtree has one showdown table, so its showdowns are swept several at a time (`v::batches`), then its
//!    folds;
//! 3. **up**: node values, regret and strategy-sum updates, children before parents.
//!
//! Every decision and every terminal does `walk`'s operations on `walk`'s numbers in `walk`'s order (decisions do not
//! read each other's rows within a walk), so the bits are `walk`'s: test `river_phases_give_the_recursive_bits`.
//!
//! An earlier version (results/pf_perf_2026-12-15, before the arena storage) lost end to end on an M3: a smaller gain
//! per showdown (its lanes read every reach row apart) and a larger scratch. Safe code only.

use std::cell::Cell;
use std::sync::Arc;

use super::variants::{self, update_k, walk_k_nodes};
use super::{
    action_down_into, action_up, br_own, br_reach, fold_call, fold_into, lanes, no_reach,
    played_value, showdown_into, sum_rows, walk_nodes, Buf, Discount, Pay, Tables,
};
use crate::simd::v;
use crate::tree::{Node, Showdown};

#[cfg(test)]
thread_local! {
    /// This thread walks node by node (the tests' reference; a river subtree stays on its thread).
    static OFF: Cell<bool> = const { Cell::new(false) };
}

/// Whether the subtree of `node` has at most `kernel::PHASE_ROWS` action rows.
pub(super) fn fits(node: &Node) -> bool {
    #[cfg(test)]
    if OFF.get() {
        return false;
    }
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

/// What `down` did at a node, in visiting order (parents first); `up` visits the same nodes in the same order.
#[derive(Clone, Copy)]
enum Step {
    /// A terminal, or a subtree the opponent does not reach: its row is a job's or 0.
    Leaf,
    /// The opponent's decision: its children's values.
    Theirs { cfv: usize },
    /// The traverser's: strategy, decoded regrets (packed storage) and reaches in `rows`, `fold_call`'s pair.
    Ours {
        cfv: usize,
        strat: usize,
        dec: usize,
        pair: Option<(usize, usize)>,
        reach_o: usize,
    },
}

/// One river walk's scratch, kept per thread. `rows` and `vals` only grow within a walk; stale contents, as `Buf`.
#[derive(Default)]
pub(super) struct Scratch {
    rows: Vec<f32>,
    vals: Vec<f32>,
    /// 16-bit regrets decoded on the way down and updated on the way up.
    dec: Vec<f32>,
    steps: Vec<Step>,
    shows: Vec<Show>,
    folds: Vec<Fold>,
    table: Option<Arc<Showdown>>,
}

thread_local! {
    static SCRATCH: Cell<Option<Box<Scratch>>> = const { Cell::new(None) };
}

impl Scratch {
    /// This thread's scratch without the last walk's steps and jobs. Put it back with `SCRATCH.set`.
    fn cleared() -> Box<Scratch> {
        let mut s = SCRATCH.take().unwrap_or_default();
        s.steps.clear();
        s.shows.clear();
        s.folds.clear();
        s.table = None;
        s
    }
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

/// The update a walk makes at the traverser's decisions.
#[derive(Clone, Copy)]
enum Rule<'a> {
    /// `fast::walk`'s DCFR.
    Dcfr(Discount),
    /// `variants::walk_k`'s step (without predictions or pruning).
    Step(variants::Ctx<'a>),
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    g: &'a Tables,
    trav: usize,
    rule: Rule<'a>,
    pay: Pay<'a>,
}

/// `walk` at a river decision the opponent reaches, without bunching weights.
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
    phases(
        Ctx {
            g,
            trav,
            rule: Rule::Dcfr(d),
            pay,
        },
        node,
        reach_t,
        reach_o,
        out,
    )
}

/// `variants::walk_k` at such a decision, for a step without predictions or pruning.
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_k(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    ctx: variants::Ctx<'_>,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    phases(
        Ctx {
            g,
            trav,
            rule: Rule::Step(ctx),
            pay,
        },
        node,
        reach_t,
        reach_o,
        out,
    )
}

fn phases(c: Ctx<'_>, node: &mut Node, reach_t: &[f32], reach_o: &[f32], out: &mut [f32]) {
    let mut s = Scratch::cleared();
    let (nt, no) = (reach_t.len(), reach_o.len());
    let (mut rows, mut vals, mut dec) = (0, 0, 0);
    let rt = take(&mut s.rows, &mut rows, nt);
    let ro = take(&mut s.rows, &mut rows, no);
    s.rows[rt..rt + nt].copy_from_slice(reach_t);
    s.rows[ro..ro + no].copy_from_slice(reach_o);
    let root = take(&mut s.vals, &mut vals, nt);
    down(
        &c,
        node,
        &mut s,
        (&mut rows, &mut vals, &mut dec),
        rt,
        ro,
        root,
    );
    terminals(c.g, c.trav, &mut s);
    up(&c, node, &mut s, &mut 0, root);
    out.copy_from_slice(&s.vals[root..root + nt]);
    SCRATCH.set(Some(s));
}

fn down(
    c: &Ctx<'_>,
    node: &mut Node,
    s: &mut Scratch,
    at: (&mut usize, &mut usize, &mut usize),
    rt: usize,
    ro: usize,
    out: usize,
) {
    let &Ctx { g, trav, rule, pay } = c;
    let (nt, no) = (g.hands[trav].len(), g.hands[1 - trav].len());
    let own = matches!(node, Node::Action(a) if a.player == trav);
    if !own && no_reach(&s.rows[ro..ro + no]) {
        // `walk_nodes` at an unreached node: worth 0, our decisions below still learn (`zero_opponent`).
        let (reach_t, reach_o, out) = (
            &s.rows[rt..rt + nt],
            &s.rows[ro..ro + no],
            &mut s.vals[out..out + nt],
        );
        match rule {
            Rule::Dcfr(d) => walk_nodes(g, node, trav, reach_t, reach_o, d, pay, out),
            Rule::Step(k) => walk_k_nodes(g, node, None, trav, reach_t, reach_o, k, pay, out),
        }
        s.steps.push(Step::Leaf);
        return;
    }
    let (rows, vals, dec) = at;
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            s.folds.push(Fold {
                reach: ro,
                out,
                u: pay.fold(trav, *folder, *pot, *invested),
            });
            s.steps.push(Step::Leaf);
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            show(
                s,
                table,
                Show {
                    reach: ro,
                    out,
                    coef: pay.showdown(trav, *pot, *invested),
                    fold: None,
                },
            );
            s.steps.push(Step::Leaf);
        }
        Node::Chance(_) => unreachable!("a card dealt on the river"),
        Node::Action(a) => {
            let n_act = a.actions.len();
            let n = g.hands[a.player].len();
            let cfv = take(&mut s.vals, vals, n_act * nt);
            if own {
                let strat = take(&mut s.rows, rows, 2 * n_act * n);
                let reach = strat + n_act * n;
                let dc = if a.packed.is_some() {
                    take(&mut s.dec, dec, n_act * n)
                } else {
                    0
                };
                {
                    let (above, here) = s.rows.split_at_mut(strat);
                    let (st, re) = here[..2 * n_act * n].split_at_mut(n_act * n);
                    let dst = if a.packed.is_some() {
                        Some(&mut s.dec[dc..dc + n_act * n])
                    } else {
                        None
                    };
                    action_down_into(a, n, &above[rt..rt + n], dst, st, re);
                }
                // `walk_k` values a fold and a showdown apart (other last bits).
                let pair = if matches!(rule, Rule::Dcfr(_)) {
                    fold_call(g, &a.children, trav)
                } else {
                    None
                };
                s.steps.push(Step::Ours {
                    cfv,
                    strat,
                    dec: dc,
                    pair,
                    reach_o: ro,
                });
                if let Some(p) = pair {
                    show_pair(s, &a.children, p, trav, pay, ro, cfv, nt);
                }
                for (i, child) in a.children.iter_mut().enumerate() {
                    if !pair.is_some_and(|(f, sh)| i == f || i == sh) {
                        down(
                            c,
                            child,
                            s,
                            (&mut *rows, &mut *vals, &mut *dec),
                            reach + i * n,
                            ro,
                            cfv + i * nt,
                        );
                    }
                }
            } else {
                // Their strategy is needed only for the reaches: not kept.
                let reach = take(&mut s.rows, rows, n_act * n);
                {
                    let mut st = Buf::new(n_act * n);
                    let mut un = a.packed.is_some().then(|| Buf::new(n_act * n));
                    let (above, here) = s.rows.split_at_mut(reach);
                    action_down_into(
                        a,
                        n,
                        &above[ro..ro + n],
                        un.as_deref_mut(),
                        &mut st,
                        &mut here[..n_act * n],
                    );
                }
                s.steps.push(Step::Theirs { cfv });
                for (i, child) in a.children.iter_mut().enumerate() {
                    down(
                        c,
                        child,
                        s,
                        (&mut *rows, &mut *vals, &mut *dec),
                        rt,
                        reach + i * n,
                        cfv + i * nt,
                    );
                }
            }
        }
    }
}

/// Queue a showdown. The river's one table is kept for `terminals` (the builder makes one per board).
fn show(s: &mut Scratch, table: &Arc<Showdown>, job: Show) {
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
    s: &mut Scratch,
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
fn terminals(g: &Tables, trav: usize, s: &mut Scratch) {
    let (rows, vals) = (&s.rows[..], &mut s.vals[..]);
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

fn up(c: &Ctx<'_>, node: &mut Node, s: &mut Scratch, step: &mut usize, out: usize) {
    let &Ctx { g, trav, rule, pay } = c;
    let this = s.steps[*step];
    *step += 1;
    let (cfv, pair) = match this {
        Step::Leaf => return,
        Step::Theirs { cfv } => (cfv, None),
        Step::Ours { cfv, pair, .. } => (cfv, pair),
    };
    let Node::Action(a) = node else {
        unreachable!("a step of another tree")
    };
    let nt = g.hands[trav].len();
    for (i, child) in a.children.iter_mut().enumerate() {
        if !pair.is_some_and(|(f, sh)| i == f || i == sh) {
            up(c, child, s, step, cfv + i * nt);
        }
    }
    let len = a.actions.len() * nt;
    let (above, here) = s.vals.split_at_mut(cfv);
    let (out, cfv) = (&mut above[out..out + nt], &mut here[..len]);
    match this {
        Step::Ours {
            strat,
            dec,
            reach_o,
            ..
        } => {
            let (st, re) = s.rows[strat..strat + 2 * len].split_at(len);
            let un = a.packed.is_some().then(|| &mut s.dec[dec..dec + len]);
            match rule {
                Rule::Dcfr(d) => {
                    let no = g.hands[1 - trav].len();
                    action_up(
                        g,
                        a,
                        trav,
                        &s.rows[reach_o..reach_o + no],
                        d,
                        pay,
                        (st, un, re),
                        cfv,
                        out,
                    )
                }
                Rule::Step(k) => {
                    played_value(cfv, st, out);
                    if !a.locked {
                        update_k(a, nt, k, (un, re), cfv, out, None, None, None);
                    }
                }
            }
        }
        _ => sum_rows(cfv, out),
    }
}

/// `br_walk` at a river decision the opponent reaches, without bunching weights: the same phases, nothing updated.
pub(super) fn br_walk(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    pay: Pay<'_>,
    avg: bool,
    out: &mut [f32],
) {
    let mut s = Scratch::cleared();
    let (nt, no) = (out.len(), reach_o.len());
    let (mut rows, mut vals) = (0, 0);
    let ro = take(&mut s.rows, &mut rows, no);
    s.rows[ro..ro + no].copy_from_slice(reach_o);
    let root = take(&mut s.vals, &mut vals, nt);
    br_down(g, node, trav, pay, &mut s, (&mut rows, &mut vals), ro, root);
    terminals(g, trav, &mut s);
    br_up(g, node, trav, avg, &mut s, &mut 0, root);
    out.copy_from_slice(&s.vals[root..root + nt]);
    SCRATCH.set(Some(s));
}

#[allow(clippy::too_many_arguments)]
fn br_down(
    g: &Tables,
    node: &Node,
    trav: usize,
    pay: Pay<'_>,
    s: &mut Scratch,
    (rows, vals): (&mut usize, &mut usize),
    ro: usize,
    out: usize,
) {
    let (nt, no) = (g.hands[trav].len(), g.hands[1 - trav].len());
    let own = matches!(node, Node::Action(a) if a.player == trav);
    if !own && no_reach(&s.rows[ro..ro + no]) {
        s.vals[out..out + nt].fill(0.0);
        s.steps.push(Step::Leaf);
        return;
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            s.folds.push(Fold {
                reach: ro,
                out,
                u: pay.fold(trav, *folder, *pot, *invested),
            });
            s.steps.push(Step::Leaf);
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            show(
                s,
                table,
                Show {
                    reach: ro,
                    out,
                    coef: pay.showdown(trav, *pot, *invested),
                    fold: None,
                },
            );
            s.steps.push(Step::Leaf);
        }
        Node::Chance(_) => unreachable!("a card dealt on the river"),
        Node::Action(a) => {
            let cfv = take(&mut s.vals, vals, a.children.len() * nt);
            let pair = if own {
                fold_call(g, &a.children, trav)
            } else {
                None
            };
            let reach = if own {
                ro
            } else {
                take(&mut s.rows, rows, a.actions.len() * no)
            };
            if own {
                s.steps.push(Step::Ours {
                    cfv,
                    strat: 0,
                    dec: 0,
                    pair,
                    reach_o: ro,
                });
            } else {
                let (above, here) = s.rows.split_at_mut(reach);
                br_reach(
                    a,
                    no,
                    &above[ro..ro + no],
                    &mut here[..a.actions.len() * no],
                );
                s.steps.push(Step::Theirs { cfv });
            }
            if let Some(p) = pair {
                show_pair(s, &a.children, p, trav, pay, ro, cfv, nt);
            }
            for (i, child) in a.children.iter().enumerate() {
                if !pair.is_some_and(|(f, sh)| i == f || i == sh) {
                    let r = if own { ro } else { reach + i * no };
                    br_down(
                        g,
                        child,
                        trav,
                        pay,
                        s,
                        (&mut *rows, &mut *vals),
                        r,
                        cfv + i * nt,
                    );
                }
            }
        }
    }
}

fn br_up(
    g: &Tables,
    node: &Node,
    trav: usize,
    avg: bool,
    s: &mut Scratch,
    step: &mut usize,
    out: usize,
) {
    let this = s.steps[*step];
    *step += 1;
    let (cfv, pair) = match this {
        Step::Leaf => return,
        Step::Theirs { cfv } => (cfv, None),
        Step::Ours { cfv, pair, .. } => (cfv, pair),
    };
    let Node::Action(a) = node else {
        unreachable!("a step of another tree")
    };
    let nt = g.hands[trav].len();
    for (i, child) in a.children.iter().enumerate() {
        if !pair.is_some_and(|(f, sh)| i == f || i == sh) {
            br_up(g, child, trav, avg, s, step, cfv + i * nt);
        }
    }
    let (above, here) = s.vals.split_at_mut(cfv);
    let (out, cfv) = (&mut above[out..out + nt], &here[..a.children.len() * nt]);
    match this {
        Step::Ours { .. } => br_own(a, avg, cfv, out),
        _ => sum_rows(cfv, out),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Game;
    use super::super::{br_nodes, walk_nodes};
    use super::*;
    use crate::cards::parse_board;
    use crate::kernel::{set_phases, CfrVariant, Kernel, KernelOptions, PHASE_ROWS};
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn bits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    /// `f` with every walk of this thread node by node.
    fn node_by_node<R>(f: impl FnOnce() -> R) -> R {
        OFF.set(true);
        let r = f();
        OFF.set(false);
        r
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
    /// regret and sum, best-response and average values. DCFR and `walk_k` (DCFR+), both storages, a rake, a utility, a range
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
                        let d = Discount::at(t);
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
                                (false, true) => walk(&g.t, &mut g.root, trav, rt, ro, d, pay, out),
                                (false, false) => node_by_node(|| {
                                    walk_nodes(&g.t, &mut g.root, trav, rt, ro, d, pay, out)
                                }),
                                (true, true) => {
                                    walk_k(&g.t, &mut g.root, trav, rt, ro, k, pay, out)
                                }
                                (true, false) => node_by_node(|| {
                                    walk_k_nodes(&g.t, &mut g.root, None, trav, rt, ro, k, pay, out)
                                }),
                            }
                            let nodes = |g: &Tables, n: &Node, t, r: &[f32], p: Pay<'_>, avg, out: &mut [f32]| {
                                let how = super::super::Measure { avg, apart: &Default::default() };
                                br_nodes(g, n, t, r, p, how, out)
                            };
                            let br: &dyn Fn(&Tables, &Node, usize, &[f32], Pay<'_>, bool, &mut [f32]) = if phases { &br_walk } else { &nodes };
                            let mut more = vec![];
                            for avg in [false, true] {
                                let mut v = vec![3.0f32; n];
                                let mut one = || {
                                    br(
                                        &g.t,
                                        &g.root,
                                        trav,
                                        &g.t.weights[1 - trav],
                                        pay,
                                        avg,
                                        &mut v,
                                    )
                                };
                                if phases {
                                    one()
                                } else {
                                    node_by_node(one)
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
            !fits(&a.root)
                && root
                    .children
                    .iter()
                    .any(|c| matches!(c, Node::Action(_)) && fits(c))
        );
        let n = a.t.hands[0].len();
        let d = Discount::at(1);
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
                super::super::walk_nodes(&g.t, &mut g.root, trav, rt, ro, d, pay, out);
                let mut br = vec![3.0f32; n];
                super::super::br_nodes(&g.t, &g.root, trav, ro, pay, super::super::Measure { avg: false, apart: &Default::default() }, &mut br);
                bits(&br)
            };
            SCRATCH.set(None);
            // `walk_nodes` at the root is what `walk` does there: its children through `walk`.
            let ba = run(&mut a, &mut va);
            let s = SCRATCH.take().expect("a subtree in phases");
            assert!(
                s.rows.len() <= (2 * PHASE_ROWS + 2) * n
                    && s.vals.len() <= (PHASE_ROWS + 1) * n
                    && s.dec.len() <= PHASE_ROWS * n
            );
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
