//! The walks of two to four players as they were before `street.rs`, node by node on every street: what the one loop is compared with, bit for bit,
//! until the last of the old walks is gone (results/one_loop_2027-01-01, landing 4).

use rayon::prelude::*;

use super::river::{price_all_in, Purpose};
use super::runouts;
use super::scratch::Buf;
use super::solver::{
    chance_factor, chance_sum, deal, terminal_refs, values, Ctx, Disc, Mode, PAR_WORK,
};
use super::tree::{ActionNode, Node, MAX_PLAYERS};
use crate::by_decision::ByDecision;
use crate::cards::Card;
use crate::kernel::Remembered;

/// `cfr` at one node, its children through `cfr`.
pub(super) fn cfr_node(
    ctx: &Ctx,
    node: &mut Node,
    trav: usize,
    reach: &[&[f32]],
    out: &mut [f32],
    d: Disc,
    board: u64,
) {
    let n = ctx.n;
    // Worth 0 to the traverser where some opponent has no reach (every terminal value is a sum over the opponents'
    // hands together). The traverser's decisions below still learn while it reaches them itself: DCFR discounts
    // their regrets and adds its own reach times its current strategy to their strategy sums, whatever the
    // opponents' reach. Returning here (as until 2026-12-23) left them frozen at stale or uniform averages that the
    // best responses exploit: the 2-way walks' `street::nodes` (results/b200_stall_2026-12-23), for 3 ways
    // results/multiway_zero_reach_2026-12-23. The subtree is skipped only when the traverser does not reach it either.
    if opponents_empty(reach, trav) {
        out.fill(0.0);
        // (Who has folded learns nothing more.)
        if reach[trav].iter().all(|&x| x == 0.0) || node.has_folded(trav) {
            return;
        }
        match node {
            Node::Terminal(_) => return,
            Node::Action(a) if a.player != trav => {
                // An opponent's decision: every child stays without that opponent's reach, so the reaches pass down
                // as they are (only the traverser's matters below) and the opponent's regret match is not needed.
                let nt = out.len();
                let one = |child: &mut Node| {
                    let mut row = Buf::zeroed(nt);
                    cfr_node(ctx, child, trav, reach, &mut row, d, board);
                };
                if a.work > PAR_WORK {
                    a.children.par_iter_mut().for_each(one);
                } else {
                    a.children.iter_mut().for_each(one);
                }
                return;
            }
            // The traverser's decision (children worth 0: its regrets only discounted, its strategy sums updated) and
            // chance nodes (each card's subtree the same way) go on below.
            _ => {}
        }
    }
    if let Some(t) = ctx.end_for(node, trav) {
        // (One end can take seconds: `showdown/hardly_dealt.rs`.)
        if ctx.given_up() {
            return out.fill(0.0);
        }
        return terminal_refs(ctx, &t, trav, reach, out, board);
    }
    if runouts::all_in_payoff(node).is_some() {
        if !opponents_empty(reach, trav) {
            price_all_in(ctx, node, trav, reach, out, board, Purpose::Learn);
        }
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`end_for` has it"),
        Node::Chance(_) if ctx.given_up() => out.fill(0.0),
        Node::Chance(c) => {
            let c: &mut crate::multiway::tree::ChanceNode = c;
            let f = chance_factor(ctx, board);
            let par = c.work > PAR_WORK;
            let nt = out.len();
            // One buffer for the children's values (rows of nt), no vector per child.
            let mut rows = Buf::zeroed(c.children.len() * nt);
            let one = |(row, (child, &card)): (&mut [f32], (&mut Node, &Card))| {
                // Every player's reach with the card's hands removed, in one buffer.
                let total: usize = reach[..n].iter().map(|r| r.len()).sum();
                let mut dealt = Buf::uninit(total);
                let mut at = 0;
                for p in 0..n {
                    let r = &mut dealt[at..at + reach[p].len()];
                    r.copy_from_slice(reach[p]);
                    ctx.take_out(p, card, r);
                    at += reach[p].len();
                }
                let mut refs: [&[f32]; MAX_PLAYERS] = [&[]; MAX_PLAYERS];
                let mut rest: &[f32] = &dealt;
                for r in refs.iter_mut().take(n).zip(reach) {
                    let (a, b) = rest.split_at(r.1.len());
                    *r.0 = a;
                    rest = b;
                }
                cfr_node(ctx, child, trav, &refs[..n], row, d, board | 1 << card);
                ctx.take_out(trav, card, row);
            };
            if par {
                rows.par_chunks_mut(nt)
                    .zip(c.children.par_iter_mut().zip(c.cards.par_iter()))
                    .for_each(one);
            } else {
                rows.chunks_mut(nt)
                    .zip(c.children.iter_mut().zip(c.cards.iter()))
                    .for_each(one);
            }
            // (A solving walk does not ask: its rows are tied.)
            chance_sum(ctx, c, trav, |i| &rows[i * nt..(i + 1) * nt], |_| None, out);
            for o in out.iter_mut() {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let (strat, mut decoded) = play(a, nh, &d);
            let nt = out.len();
            let mut rows = Buf::zeroed(na * nt);
            // Only the acting player's reach changes below an action.
            let run = |(row, (child, srow)): (&mut [f32], (&mut Node, &[f32]))| {
                let mut rp = Buf::uninit(reach[p].len());
                for ((o, &r), &s) in rp.iter_mut().zip(reach[p]).zip(srow) {
                    *o = r * s;
                }
                let mut refs: [&[f32]; MAX_PLAYERS] = [&[]; MAX_PLAYERS];
                refs[..n].copy_from_slice(reach);
                refs[p] = &rp;
                cfr_node(ctx, child, trav, &refs[..n], row, d, board);
            };
            if a.work > PAR_WORK {
                rows.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut().zip(strat.par_chunks(nh)))
                    .for_each(run);
            } else {
                rows.chunks_mut(nt)
                    .zip(a.children.iter_mut().zip(strat.chunks(nh)))
                    .for_each(run);
            }
            if p == trav {
                learn(a, &strat, decoded.as_deref_mut(), &rows, reach[p], out, d);
            } else {
                out.fill(0.0);
                for row in rows.chunks_exact(nt) {
                    out.iter_mut().zip(row).for_each(|(o, &x)| *o += x);
                }
            }
        }
    }
}

/// The traverser's decision after its children, as it was before `street/learn.rs`: the node's value from the action rows `rows` and the strategy it
/// played (`play`), then the regret and strategy-sum updates (`own`: its reach).
fn learn(
    a: &mut ActionNode,
    strat: &[f32],
    decoded: Option<&mut [f32]>,
    rows: &[f32],
    own: &[f32],
    out: &mut [f32],
    d: Disc,
) {
    let step = d.step;
    let nt = out.len();
    let nh = nt;
    let na = a.actions.len();
    out.fill(0.0);
    for (v, srow) in rows.chunks_exact(nt).zip(strat.chunks_exact(nh)) {
        for ((o, &x), &s) in out.iter_mut().zip(v).zip(srow) {
            *o += s * x;
        }
    }
    let outv: &[f32] = out;
    // APCFR+: the old prediction for |r_t - r_t-1|^2; 0 in the first round, which counts (arXiv 2503.12770, eq. 10), as with two players.
    let kept = d
        .remembered
        .and_then(|all| all.slot(a.id).take())
        .map_or_else(Default::default, |kept| *kept);
    let (mut pred, mut acc) = (kept.prediction, kept.misses_and_moves);
    let old_pred = step.adaptive.map(|_| {
        if pred.len() == na * nh {
            pred.clone()
        } else {
            vec![0.0; na * nh]
        }
    });
    if step.adaptive.is_some() && acc.len() != 2 * nh {
        acc = vec![0.0; 2 * nh];
    }
    if step.predictive {
        if pred.len() != na * nh {
            pred = vec![0.0; na * nh];
        }
        for (prow, v) in pred.chunks_exact_mut(nh).zip(rows.chunks_exact(nt)) {
            for ((q, &x), &o) in prow.iter_mut().zip(v).zip(outv) {
                *q = x - o;
            }
        }
    }
    let plain = step.inst == 1.0 && step.adaptive.is_none() && d.sums;
    a.update_decoded(decoded, |regrets, strat_sum| {
        if plain {
            for (((rrow, srow), v), st) in regrets
                .chunks_exact_mut(nh)
                .zip(strat_sum.chunks_exact_mut(nh))
                .zip(rows.chunks_exact(nt))
                .zip(strat.chunks_exact(nh))
            {
                for h in 0..nh {
                    let r = &mut rrow[h];
                    let disc = if *r > 0.0 { step.pos } else { step.neg };
                    *r = *r * disc + (v[h] - outv[h]);
                    if step.clip && *r < 0.0 {
                        *r = 0.0;
                    }
                    srow[h] = srow[h] * step.strat + own[h] * st[h];
                }
            }
            return;
        }
        for (i, (rrow, v)) in regrets
            .chunks_exact_mut(nh)
            .zip(rows.chunks_exact(nt))
            .enumerate()
        {
            for h in 0..nh {
                let r = &mut rrow[h];
                let old = *r;
                let disc = if *r > 0.0 { step.pos } else { step.neg };
                let inst = v[h] - outv[h];
                *r = *r * disc + step.inst * inst;
                if step.clip && *r < 0.0 {
                    *r = 0.0;
                }
                if let Some(op) = old_pred.as_deref() {
                    let dr = inst - op[i * nh + h];
                    let dq = *r - old;
                    acc[h] += dr * dr;
                    acc[nh + h] += dq * dq;
                }
            }
        }
        if d.sums && !strat_sum.is_empty() {
            for (srow, st) in strat_sum.chunks_exact_mut(nh).zip(strat.chunks_exact(nh)) {
                for h in 0..nh {
                    srow[h] = srow[h] * step.strat + own[h] * st[h];
                }
            }
        }
    });
    if let Some(all) = d.remembered.filter(|_| step.predictive) {
        *all.slot(a.id) = Some(Box::new(Remembered {
            prediction: pred,
            misses_and_moves: acc,
        }));
    }
}

/// The locked hands' rows, written out here: the walk under test has `street::play_locked`.
fn play_locked_before(a: &ActionNode, strategy: &mut [f32]) {
    let Some(lock) = &a.lock else { return };
    let hands = lock.mask.len();
    for h in (0..hands).filter(|&h| lock.mask[h]) {
        for act in 0..a.actions.len() {
            strategy[act * hands + h] = lock.strategy[act * hands + h];
        }
    }
}

/// What a rule that predicts played, before `street::match_expected`: the match of `hat x R + w x m`, `w` fixed or by hand.
fn played_strategy_before(
    a: &ActionNode,
    remembered: Option<&ByDecision<Remembered>>,
    nh: usize,
    hat: f32,
    fixed: f32,
    adaptive: Option<f32>,
) -> Buf {
    let r = a.packed.as_ref().map(|p| p.regrets_buf());
    let r = r.as_deref().unwrap_or(&a.regrets[..]);
    let mut s = Buf::zeroed(r.len());
    let kept = remembered.and_then(|all| all.get(a.id).as_deref().cloned());
    let Remembered {
        prediction: pred,
        misses_and_moves: acc,
    } = kept.unwrap_or_default();
    if pred.is_empty() {
        crate::solver::fast::regret_match_into(r, nh, &mut s);
        return s;
    }
    let w = |h: usize| match adaptive {
        Some(amax) if acc.len() == 2 * nh => {
            let (num, den) = (acc[h], acc[nh + h]);
            1.0 / (1.0
                + if den > 0.0 {
                    (num / den).sqrt().min(amax)
                } else {
                    amax
                })
        }
        Some(amax) => 1.0 / (1.0 + amax),
        None => fixed,
    };
    let expected: Vec<f32> = r
        .iter()
        .zip(&pred)
        .enumerate()
        .map(|(i, (r, m))| r * hat + m * w(i % nh))
        .collect();
    crate::solver::fast::regret_match_into(&expected, nh, &mut s);
    if let Some(t) = &a.twins {
        t.tie(&mut s);
    }
    s
}

/// The current strategy of a decision in an iteration (and the regrets it decoded, for `learn`).
pub(super) fn play(a: &ActionNode, nh: usize, d: &Disc) -> (Buf, Option<Buf>) {
    let step = d.step;
    if step.predictive {
        let mut strategy =
            played_strategy_before(a, d.remembered, nh, step.hat, step.pred, step.adaptive);
        play_locked_before(a, &mut strategy);
        return (strategy, None);
    }
    let decoded = a.packed.as_ref().map(|p| p.regrets_buf());
    let regrets = decoded.as_deref().unwrap_or(&a.regrets[..]);
    let mut strategy = Buf::zeroed(regrets.len());
    crate::solver::fast::regret_match_into(regrets, nh, &mut strategy);
    play_locked_before(a, &mut strategy);
    (strategy, decoded)
}

/// `values` in both modes at once: `avg` = `values(.., Mode::Avg, ..)`, `best` = `values(.., Mode::Best, ..)`, with
/// the same operations in the same order on each (the opponents' reaches, so every terminal's value, do not depend
/// on the mode: each terminal is evaluated once and its values serve both).
pub(super) fn values_both_before(
    ctx: &Ctx,
    node: &Node,
    trav: usize,
    reach: &[Vec<f32>],
    avg: &mut [f32],
    best: &mut [f32],
    board: u64,
) {
    if opponents_empty(reach, trav) {
        avg.fill(0.0);
        best.fill(0.0);
        return;
    }
    if measured_end(ctx, node, trav, reach, avg, board) {
        best.copy_from_slice(avg);
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`measured_end` has it"),
        Node::Chance(c) => {
            let f = chance_factor(ctx, board);
            let nt = avg.len();
            let one = |child: &Node, card: Card, reach: &[Vec<f32>]| {
                let r = deal(ctx, reach, card);
                let (mut va, mut vb) = (vec![0f32; nt], vec![0f32; nt]);
                values_both_before(ctx, child, trav, &r, &mut va, &mut vb, board | 1 << card);
                ctx.take_out(trav, card, &mut va);
                ctx.take_out(trav, card, &mut vb);
                (va, vb)
            };
            let results = maybe_par2(&c.children, &c.cards, c.work > PAR_WORK, |child, &card| {
                one(child, card, reach)
            });
            let own = ctx.left_out(c, trav, reach, one);
            let (ra, rb): (Vec<Vec<f32>>, Vec<Vec<f32>>) = results.into_iter().unzip();
            chance_sum(
                ctx,
                c,
                trav,
                |i| &ra[i],
                |i| own.row(i).map(|r| &r.0[..]),
                avg,
            );
            chance_sum(
                ctx,
                c,
                trav,
                |i| &rb[i],
                |i| own.row(i).map(|r| &r.1[..]),
                best,
            );
            for o in avg.iter_mut().chain(best.iter_mut()) {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let strat = a.average_strategy(nh);
            let nt = avg.len();
            let idx: Vec<usize> = (0..na).collect();
            let results: Vec<(Vec<f32>, Vec<f32>)> =
                maybe_par2(&a.children, &idx, a.work > PAR_WORK, |child, &i| {
                    let (mut va, mut vb) = (vec![0f32; nt], vec![0f32; nt]);
                    if p == trav {
                        values_both_before(ctx, child, trav, reach, &mut va, &mut vb, board);
                    } else {
                        let mut r = reach.to_vec();
                        for h in 0..nh {
                            r[p][h] *= strat[i * nh + h];
                        }
                        values_both_before(ctx, child, trav, &r, &mut va, &mut vb, board);
                    }
                    (va, vb)
                });
            let (ra, rb): (Vec<Vec<f32>>, Vec<Vec<f32>>) = results.into_iter().unzip();
            let (ra, rb) = (ra.concat(), rb.concat());
            if p == trav {
                both_own(a, &strat, (&ra, &rb), avg, best);
            } else {
                both_theirs((&ra, &rb), avg, best);
            }
        }
    }
}

/// `values_both` at the traverser's decision `a`, from its action rows (average values, best-response values): the
/// average strategy `strat`, and the best action (a nodelocked hand's: its locked row). The one place a decision's best response is taken for
/// `exploitability`, on every street.
pub(super) fn both_own(
    a: &ActionNode,
    strat: &[f32],
    rows: (&[f32], &[f32]),
    avg: &mut [f32],
    best: &mut [f32],
) {
    let nh = avg.len();
    avg.fill(-0.0); // where `Iterator::sum` of f32 starts
    best.fill(f32::NEG_INFINITY);
    for ((va, vb), st) in rows
        .0
        .chunks_exact(nh)
        .zip(rows.1.chunks_exact(nh))
        .zip(strat.chunks_exact(nh))
    {
        for ((o, &x), &p) in avg.iter_mut().zip(va).zip(st) {
            *o += p * x;
        }
        for (o, &x) in best.iter_mut().zip(vb) {
            // (As `values`: a value that is not a number stays one.)
            *o = if o.is_nan() || x.is_nan() {
                f32::NAN
            } else {
                o.max(x)
            };
        }
    }
    let Some(l) = &a.lock else { return };
    for (h, o) in best.iter_mut().enumerate().filter(|&(h, _)| l.mask[h]) {
        *o = rows
            .1
            .iter()
            .skip(h)
            .step_by(nh)
            .zip(strat.iter().skip(h).step_by(nh))
            .map(|(&x, &p)| p * x)
            .sum();
    }
}

/// `values_both` at an opponent's decision: the sums of the action rows.
pub(super) fn both_theirs(rows: (&[f32], &[f32]), avg: &mut [f32], best: &mut [f32]) {
    for (rows, out) in [(rows.0, avg), (rows.1, best)] {
        out.fill(0.0);
        for row in rows.chunks_exact(out.len()) {
            for (o, &x) in out.iter_mut().zip(row) {
                *o += x;
            }
        }
    }
}

fn maybe_par2<T: Sync, F>(
    children: &[Node],
    keys: &[T],
    par: bool,
    f: F,
) -> Vec<(Vec<f32>, Vec<f32>)>
where
    F: Fn(&Node, &T) -> (Vec<f32>, Vec<f32>) + Sync + Send,
{
    if par {
        children
            .par_iter()
            .zip(keys.par_iter())
            .map(|(c, k)| f(c, k))
            .collect()
    } else {
        children.iter().zip(keys).map(|(c, k)| f(c, k)).collect()
    }
}

/// Whether some opponent of `trav` never comes here: everything below is worth 0 to `trav`.
pub(super) fn opponents_empty(reach: &[impl AsRef<[f32]>], trav: usize) -> bool {
    reach
        .iter()
        .enumerate()
        .any(|(p, r)| p != trav && r.as_ref().iter().all(|&x| x == 0.0))
}

/// What a measuring walk for `trav` does not walk below: an end (`Ctx::end_for`), or an all-in before the river, with suit twins an opponent
/// plays apart valued apart. Its value into `out`; whether `node` is one.
fn measured_end(
    ctx: &Ctx,
    node: &Node,
    trav: usize,
    reach: &[Vec<f32>],
    out: &mut [f32],
    board: u64,
) -> bool {
    let refs: Vec<&[f32]> = reach.iter().map(Vec::as_slice).collect();
    if let Some(t) = ctx.end_for(node, trav) {
        terminal_refs(ctx, &t, trav, &refs, out, board);
        return true;
    }
    price_all_in(ctx, node, trav, &refs, out, board, Purpose::Measure)
}

/// A best response written into a player's average strategy, before the one loop.
pub(super) fn install_before(
    ctx: &Ctx,
    node: &mut Node,
    trav: usize,
    reach: &[Vec<f32>],
    out: &mut [f32],
    board: u64,
) {
    if measured_end(ctx, node, trav, reach, out, board) {
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`measured_end` has it"),
        Node::Chance(c) => {
            let c: &mut crate::multiway::tree::ChanceNode = c;
            let f = chance_factor(ctx, board);
            let mut results = vec![];
            for (child, &card) in c.children.iter_mut().zip(&c.cards) {
                let r = deal(ctx, reach, card);
                let mut v = vec![0f32; out.len()];
                install_before(ctx, child, trav, &r, &mut v, board | 1 << card);
                ctx.take_out(trav, card, &mut v);
                results.push(v);
            }
            // (A left-out card plays the response just written for its twin.)
            let nt = out.len();
            let own = ctx.left_out(c, trav, reach, |child, card, reach| {
                let mut v = vec![0f32; nt];
                values(
                    ctx,
                    child,
                    trav,
                    &deal(ctx, reach, card),
                    &mut v,
                    Mode::Avg,
                    board | 1 << card,
                );
                ctx.take_out(trav, card, &mut v);
                v
            });
            chance_sum(
                ctx,
                c,
                trav,
                |i| &results[i],
                |i| own.row(i).map(|r| &r[..]),
                out,
            );
            for o in out.iter_mut() {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let strat = a.average_strategy(nh);
            let mut results = vec![];
            for (i, child) in a.children.iter_mut().enumerate() {
                let mut v = vec![0f32; out.len()];
                let mut r = reach.to_vec();
                if p != trav {
                    for h in 0..nh {
                        r[p][h] *= strat[i * nh + h];
                    }
                }
                install_before(ctx, child, trav, &r, &mut v, board);
                results.push(v);
            }
            if p == trav {
                let locked: Vec<bool> = (0..nh).map(|h| a.locked(h)).collect();
                let mut best = vec![0usize; nh];
                for h in 0..nh {
                    if locked[h] {
                        out[h] = (0..na).map(|i| strat[i * nh + h] * results[i][h]).sum();
                        continue;
                    }
                    best[h] =
                        (0..na).fold(0, |b, i| if results[i][h] > results[b][h] { i } else { b });
                }
                // Suit twins are written alike (`update` ties them), so where the others play them apart the second plays what is best for the first.
                // A nodelocked first plays its lock, but the others still get its row: they take what is best for the first of them that is free.
                let mut lead: Vec<usize> = (0..nh).collect();
                for &(h, first) in a.twins.iter().flat_map(|t| &t.pairs) {
                    let (h, first) = (h as usize, first as usize);
                    if locked[h] {
                        continue;
                    }
                    if locked[first] && lead[first] == first {
                        lead[first] = h;
                        best[first] = best[h];
                    }
                    best[h] = best[first];
                }
                for h in (0..nh).filter(|&h| !locked[h]) {
                    out[h] = results[best[h]][h];
                }
                a.update(|_, strat_sum| {
                    for h in (0..nh).filter(|&h| !locked[h] || lead[h] != h) {
                        for i in 0..na {
                            strat_sum[i * nh + h] = (i == best[h]) as u8 as f32;
                        }
                    }
                });
            } else {
                out.fill(0.0);
                for v in results {
                    for (o, x) in out.iter_mut().zip(v) {
                        *o += x;
                    }
                }
            }
        }
    }
}

mod tests {
    use super::*;
    use crate::bunching::{Bunching, BunchingMethod};
    use crate::cards::parse_board;
    use crate::method::CfrVariant;
    use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel};
    use crate::multiway::river::learn_round;
    use crate::multiway::showdown::Kind;
    use crate::multiway::solver::values_both;
    use crate::multiway::tree::{Caps, TreeConfig, UNIT};
    use crate::multiway::Game;
    use crate::range::Range;
    use std::sync::Arc;
    use theta_runtime::error::Error;

    /// What the chips at the end of a hand are worth: themselves, or prizes, where a chip more is worth less the more one has.
    struct Worth {
        prizes: bool,
    }
    impl EndValue for Worth {
        fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
            let chips = end.stacks.iter().map(|&s| s as f64 / UNIT as f64);
            Ok(if self.prizes {
                chips.map(|c| 100.0 * c / (c + 30.0)).collect()
            } else {
                chips.collect()
            })
        }
        fn chip_ev(&self) -> bool {
            !self.prizes
        }
    }

    /// (No heart and no club: they are suit twins, hands and left-out cards.)
    const TURN: &str = "Ks7s2d9d";
    /// On a flop: few hands and one bet, else it takes minutes.
    const FLOP: &str = "Ks7s2d";
    const FLOP_RANGES: [&str; 4] = ["KQs,77", "AK,T8s", "AA,J9s", "QQ,65s"];
    const RANGES: [&str; 4] = [
        "KQs,K9s,A7s,77,QJs,T8s,65s",
        "AK,98s,88,TT,Q9s,A2s",
        "AA,KJo,A9s,T9s,22,J9s",
        "QQ,KTs,A5s,87s,66",
    ];

    #[derive(Clone, Copy)]
    struct Case {
        players: usize,
        board: &'static str,
        sixteen: bool,
        prizes: bool,
        rule: CfrVariant,
        last: bool,
        bunching: Option<BunchingMethod>,
        lock: Locked,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Locked {
        Nobody,
        /// The first player never bets, so that the lines behind his bets go unreached.
        NeverBets,
        /// Some hands of the first player play a mix, the others learn.
        SomeHands,
    }

    type MeasuringWalk = fn(&Ctx, &Node, usize, &[Vec<f32>], &mut [f32], &mut [f32], u64);
    type LearningWalk = fn(&Ctx, &mut Node, usize, &[&[f32]], &mut [f32], Disc, u64);

    const ROUNDS: u32 = 4;

    const PLAIN: Case = Case {
        players: 3,
        board: TURN,
        sixteen: false,
        prizes: false,
        rule: CfrVariant::Dcfr,
        last: false,
        bunching: None,
        lock: Locked::Nobody,
    };

    fn game(case: Case) -> Game {
        let Case {
            players: n,
            board,
            sixteen,
            prizes,
            rule,
            last,
            bunching,
            lock,
        } = case;
        let u = |x: f64| (x * UNIT as f64).round() as i64;
        let flop = board.len() == FLOP.len();
        let menu = crate::street_sizes::StreetSizes {
            bet: if flop { vec![] } else { vec![75.0] },
            allin: true,
            ..Default::default()
        };
        // (Another stack for each, so that there are side pots.)
        let stacks: Vec<i64> = [25.0, 18.0, 30.0, 12.0][..n]
            .iter()
            .map(|&s| u(s))
            .collect();
        let cfg = TreeConfig {
            board: parse_board(board).unwrap(),
            pot: u(10.0),
            stacks: stacks.clone(),
            menus: vec![[menu.clone(), menu.clone(), menu]; n],
            cap: 1,
            allin_threshold: 0.0,
            allin_commit: [0.0; 3],
            caps: Caps::default(),
            round_to: UNIT,
            chip: UNIT,
            sit_out: vec![false; n],
            iso_swaps: [true; 6],
        };
        let ranges: Vec<Vec<f32>> = (if flop { FLOP_RANGES } else { RANGES })[..n]
            .iter()
            .map(|r| Range::parse(r).unwrap().0)
            .collect();
        let pay = PayoffModel {
            value: Arc::new(Worth { prizes }),
            seat: (0..n).collect(),
            behind: stacks,
            pot: u(10.0),
            before: Default::default(),
            rake: None,
            baseline: vec![0.0; n],
        };
        let mut g = Game::new_with(cfg, &ranges, &pay, Kind::Fast, 1 << 32, Some(sixteen)).unwrap();
        // (Ends counted by the weights of pairs have other last digits: `Ctx::pairs`.)
        g.ctx.pairs = false;
        g.algorithm = rule;
        if last {
            g.set_last_iterate();
        }
        if let Some(method) = bunching {
            let folded = Bunching::new(
                &[Range::parse("22+,A2s+,KTs+,ATo+").unwrap()],
                &parse_board(board).unwrap(),
                method,
            )
            .unwrap();
            g.set_bunching(1, &|dead| folded.rho_mask(dead)).unwrap();
        }
        if lock != Locked::Nobody {
            let Node::Action(a) = &g.root else {
                unreachable!()
            };
            let n_act = a.actions.len();
            let never_bets = |a: usize| if a == 0 { 1.0 } else { 0.0 };
            let mix = |a: usize| {
                if a == 0 {
                    0.7
                } else {
                    0.3 / (n_act - 1) as f32
                }
            };
            let plays = |a: usize| {
                if lock == Locked::NeverBets {
                    never_bets(a)
                } else {
                    mix(a)
                }
            };
            let rows: Vec<Vec<f32>> = (0..n_act).map(|a| vec![plays(a); 1326]).collect();
            // (By rank, so that suit twins are held alike.)
            let cards = crate::multiway::showdown::combo_cards_table();
            let held: Vec<bool> = (0..1326)
                .map(|h| lock == Locked::NeverBets || (cards[h].0 >> 2) % 2 == 0)
                .collect();
            g.lock("", 0, &rows, &held).unwrap();
        }
        g
    }

    fn rows(node: &Node, out: &mut Vec<u32>) {
        if let Node::Action(a) = node {
            out.extend(
                a.regrets
                    .iter()
                    .chain(a.strat_sum.iter())
                    .map(|x| x.to_bits()),
            );
            if let Some(p) = &a.packed {
                out.extend(
                    p.regrets
                        .iter()
                        .map(|&x| x as u16 as u32)
                        .chain(p.strat.iter().map(|&x| x as u32))
                        .chain([p.rscale.to_bits(), p.sscale.to_bits()]),
                );
            }
        }
        node.children().iter().for_each(|c| rows(c, out));
    }

    /// The one loop against the walk of before, round by round: a player's values and every number the tree keeps. Two, three and four players, with side
    /// pots, suits reduced, chips and prizes, both storages, every rule the walk takes, no strategy sums, folded players' cards counted each way, a locked
    /// player whose bets nobody sees, one with some hands locked, and a flop.
    #[test]
    #[cfg_attr(miri, ignore = "safe code only, and minutes under Miri")]
    fn the_one_loop_gives_the_bits_of_the_walk_before_it() {
        crate::kernel::set_phases(true);
        let mut cases = vec![];
        for players in 2..=4 {
            for prizes in [false, true] {
                for sixteen in [false, true] {
                    cases.push(Case {
                        players,
                        prizes,
                        sixteen,
                        ..PLAIN
                    });
                }
            }
            cases.push(Case {
                players,
                bunching: Some(BunchingMethod::Marginal),
                ..PLAIN
            });
            cases.push(Case {
                players,
                lock: Locked::NeverBets,
                ..PLAIN
            });
            cases.push(Case {
                players,
                lock: Locked::SomeHands,
                sixteen: true,
                prizes: true,
                ..PLAIN
            });
            cases.push(Case {
                players,
                board: "Ks7d2c9h4s",
                ..PLAIN
            });
        }
        for rule in crate::support::variants(crate::support::Solver::ManyCpu)
            .filter(|&v| v != CfrVariant::Mccfr)
        {
            for sixteen in [false, true] {
                cases.push(Case {
                    rule,
                    sixteen,
                    ..PLAIN
                });
                cases.push(Case {
                    rule,
                    sixteen,
                    last: true,
                    ..PLAIN
                });
            }
        }
        for players in 2..=3 {
            cases.push(Case {
                players,
                board: FLOP,
                ..PLAIN
            });
        }
        for method in [BunchingMethod::Separable, BunchingMethod::Exact] {
            cases.push(Case {
                bunching: Some(method),
                ..PLAIN
            });
        }
        let mut unreached = 0;
        for case in cases {
            let Case {
                players,
                board,
                sixteen,
                prizes,
                rule,
                last,
                bunching,
                lock,
            } = case;
            let what = format!("{players} players, {board}, 16-bit {sixteen}, prizes {prizes}, {rule:?}, last {last}, bunching {bunching:?}, locked {lock:?}");
            let (mut new, mut old) = (game(case), game(case));
            for round in 1..=ROUNDS {
                for trav in 0..players {
                    let run = |g: &mut Game, walk: LearningWalk, measure: MeasuringWalk| {
                        g.iterations = round;
                        let remembered = g.lend_memory();
                        let (d, reach) = (g.disc(remembered.as_ref()), g.ctx.init.clone());
                        let reach: Vec<&[f32]> = reach.iter().map(Vec::as_slice).collect();
                        let mut out = vec![1.0f32; reach[trav].len()];
                        walk(
                            &g.ctx,
                            &mut g.root,
                            trav,
                            &reach,
                            &mut out,
                            d,
                            g.ctx.board_mask,
                        );
                        let mut kept = vec![];
                        // What the strategies are worth, as he plays and with his best answer.
                        let (mut played, mut best) =
                            (vec![1.0f32; out.len()], vec![1.0f32; out.len()]);
                        if round == ROUNDS {
                            measure(
                                &g.ctx,
                                &g.root,
                                trav,
                                &g.ctx.init,
                                &mut played,
                                &mut best,
                                g.ctx.board_mask,
                            );
                        }
                        kept.extend(played.iter().chain(&best).map(|x| (x + 0.0).to_bits()));
                        for id in 0..remembered.as_ref().map_or(0, |all| all.len()) {
                            let all = remembered.as_ref().expect("asked above");
                            if let Some(of) = all.get(id as u32).as_deref() {
                                kept.extend(
                                    of.prediction
                                        .iter()
                                        .chain(&of.misses_and_moves)
                                        .map(|x| x.to_bits()),
                                );
                            }
                        }
                        g.remembered = remembered;
                        rows(&g.root, &mut kept);
                        // (+ 0.0: a zero has no sign that anybody reads.)
                        (
                            out.iter().map(|x| (x + 0.0).to_bits()).collect::<Vec<_>>(),
                            kept,
                        )
                    };
                    let (a, b) = (
                        run(&mut new, learn_round, values_both),
                        run(&mut old, cfr_node, values_both_before),
                    );
                    assert!(a.0 == b.0, "values: {what}, round {round}, player {trav}");
                    assert!(
                        a.1 == b.1,
                        "worth or stored: {what}, round {round}, player {trav}"
                    );
                    assert!(a.1.iter().any(|&x| x != 0), "{what}");
                }
            }
            if lock == Locked::NeverBets && players == 3 {
                unreached = crate::multiway::solver::zero_reach_tests::dead_own_decisions(&new);
            }
        }
        assert!(unreached > 0, "the lock leaves no decision unreached");
    }

    /// The best answer written by the one loop against the walk it had: what it is worth to each hand and every number the tree keeps. Two to four players,
    /// side pots, prizes, both storages, locks; the others play suit twins apart (their sums are made up), so that left-out cards are valued on their own.
    #[test]
    fn a_best_answer_is_written_as_the_walk_before_wrote_it() {
        fn make_up(node: &mut Node, next: &mut u32) {
            if let Node::Action(a) = node {
                a.update(|_, sums| {
                    for x in sums {
                        *next = next.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        *x = (*next >> 20) as f32;
                    }
                });
            }
            match node {
                Node::Action(a) => a.children.iter_mut().for_each(|c| make_up(c, next)),
                Node::Chance(c) => c.children.iter_mut().for_each(|c| make_up(c, next)),
                Node::Terminal(_) => {}
            }
        }
        let mut cases = vec![];
        for players in 2..=4 {
            for lock in [Locked::Nobody, Locked::NeverBets, Locked::SomeHands] {
                for sixteen in [false, true] {
                    cases.push(Case {
                        players,
                        lock,
                        sixteen,
                        prizes: sixteen,
                        ..PLAIN
                    });
                }
            }
        }
        cases.push(Case {
            players: 2,
            board: FLOP,
            ..PLAIN
        });
        for (case, apart) in cases
            .into_iter()
            .flat_map(|case| [(case, false), (case, true)])
        {
            let (mut new, mut old) = (game(case), game(case));
            for g in [&mut new, &mut old] {
                (0..3).for_each(|_| g.iterate());
                if apart {
                    make_up(&mut g.root, &mut 7);
                }
            }
            for trav in 0..case.players {
                let (mut worth, mut before) = (
                    vec![1.0f32; new.ctx.hands[trav].len()],
                    vec![1.0f32; new.ctx.hands[trav].len()],
                );
                crate::multiway::river::walk_to_answer(
                    &new.ctx,
                    &mut new.root,
                    trav,
                    &new.ctx.init,
                    &mut worth,
                    new.ctx.board_mask,
                );
                install_before(
                    &old.ctx,
                    &mut old.root,
                    trav,
                    &old.ctx.init,
                    &mut before,
                    old.ctx.board_mask,
                );
                let bits = |x: &[f32]| x.iter().map(|x| (x + 0.0).to_bits()).collect::<Vec<_>>();
                let what = format!(
                    "{} players, {}, {:?}, 16-bit {}, twins apart {apart}, player {trav}",
                    case.players, case.board, case.lock, case.sixteen
                );
                assert!(bits(&worth) == bits(&before), "values: {what}");
                let (mut a, mut b) = (vec![], vec![]);
                rows(&new.root, &mut a);
                rows(&old.root, &mut b);
                assert!(a == b, "what is written: {what}");
            }
        }
    }

    /// A rule that keeps no negative regrets drops those it finds at once, whoever left them there: a solve begun with DCFR and gone on with it (a file may be)
    /// learns as if there had been none. As two players do.
    /// (Not the adaptive rules: how far a regret moved sets their next prediction, and the drop is such a move, with two players too.)
    #[test]
    fn a_rule_without_negative_regrets_drops_those_it_finds() {
        fn no_negatives(node: &mut Node) {
            match node {
                Node::Action(a) => {
                    a.regrets.iter_mut().for_each(|r| *r = r.max(0.0));
                    a.children.iter_mut().for_each(no_negatives);
                }
                Node::Chance(c) => c.children.iter_mut().for_each(no_negatives),
                Node::Terminal(_) => {}
            }
        }
        let clipping: Vec<CfrVariant> = crate::support::variants(crate::support::Solver::ManyCpu)
            .filter(|v| v.clips_regrets() && v.step(2).adaptive.is_none())
            .collect();
        assert!(clipping.contains(&CfrVariant::CfrPlus));
        for rule in clipping {
            let begun = || {
                let mut g = game(PLAIN);
                (0..5).for_each(|_| g.iterate());
                g.algorithm = rule;
                g
            };
            let (mut found, mut none) = (begun(), begun());
            no_negatives(&mut none.root);
            let numbers = |g: &Game| {
                let mut all = vec![];
                rows(&g.root, &mut all);
                all
            };
            assert!(
                numbers(&found) != numbers(&none),
                "{rule:?}: nothing to drop"
            );
            found.iterate();
            none.iterate();
            // (A decision nobody comes to is left alone: a negative regret can wait there, and plays as the 0 of the other.)
            let waits = |x: f32, y: f32| x <= 0.0 && y == 0.0;
            let (found, none) = (numbers(&found), numbers(&none));
            assert!(
                found
                    .iter()
                    .zip(&none)
                    .all(|(&x, &y)| x == y || waits(f32::from_bits(x), f32::from_bits(y))),
                "{rule:?}"
            );
        }
    }
}
