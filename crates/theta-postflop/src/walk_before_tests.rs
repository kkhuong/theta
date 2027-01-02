//! Two players' walks as they were before `street.rs`, node by node on every street: what the one loop is compared with, bit for bit, until the
//! last of the old walks is gone (results/one_loop_2027-01-01, landing 4).

use std::sync::atomic::Ordering::Relaxed;

use super::variants::Ctx;
use super::*;
use crate::street::learn::Pruned;
use crate::street::DownRows;
use crate::twins::left_out;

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
fn zero_opponent(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    d: crate::kernel::Step,
    pay: Pay<'_>,
) -> bool {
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

/// `walk` at one node, its children through `walk`: every street but the river, and river nodes `river_in_phases` does
/// not take.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
pub(super) fn walk_nodes(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    d: crate::kernel::Step,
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
        } => fold_terminal(
            g,
            trav,
            reach_o,
            pay.fold(trav, *folder, *pot, *invested),
            pay.board,
            out,
        ),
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
                    child.with(|child| walk_nodes(g, child, trav, &rt, &ro, d, pay.deal(c), row));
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
            let pair = if p == trav {
                fold_call(g, &a.children, trav)
            } else {
                None
            };
            let run = |(i, (row, (child, r))): (usize, (&mut [f32], (&mut Node, &[f32])))| {
                if pair.is_some_and(|(f, s)| i == f || i == s) {
                    return;
                }
                if p == trav {
                    walk_nodes(g, child, trav, r, reach_o, d, pay, row)
                } else {
                    walk_nodes(g, child, trav, reach_t, r, d, pay, row)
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
            let Down {
                strat,
                unpacked,
                reach,
            } = &mut down;
            action_up(
                g,
                a,
                trav,
                reach_o,
                d,
                pay,
                (strat, unpacked.as_deref_mut(), reach),
                &mut cfv,
                out,
            );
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
fn action_down(
    g: &Tables,
    a: &crate::tree::ActionNode,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
) -> Down {
    let p = a.player;
    let n_act = a.actions.len();
    let n = g.hands[p].len();
    let mut strat = Buf::new(n_act * n);
    let mut unpacked = a.packed.is_some().then(|| Buf::new(n_act * n));
    let mut reach = Buf::new(n_act * n);
    // Reach of the acting player after each action.
    let base = if p == trav { reach_t } else { reach_o };
    action_down_into(a, n, base, unpacked.as_deref_mut(), &mut strat, &mut reach);
    Down {
        strat,
        unpacked,
        reach,
    }
}

/// `action_down` into the caller's rows: the strategy of `a`'s player (`n` hands), its reach `base` times the strategy
/// and, from packed storage, the decoded regrets (`unpacked`, given exactly when `a.packed` is).
fn action_down_into(
    a: &crate::tree::ActionNode,
    n: usize,
    base: &[f32],
    mut unpacked: Option<&mut [f32]>,
    strat: &mut [f32],
    reach: &mut [f32],
) {
    // 16-bit storage (`Game::set_compression`): decode the regrets first.
    if let Some(pk) = a.packed.as_ref() {
        pk.load_regrets(
            unpacked
                .as_deref_mut()
                .expect("a row for the decoded regrets"),
        );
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

/// The second half of `walk` at a decision: the node value into `out` from the children's
/// values `cfv` (rows of `out.len()`), and at the traverser's own decision the regret and
/// strategy-sum updates.
#[allow(clippy::too_many_arguments)]
fn action_up(
    g: &Tables,
    a: &mut crate::tree::ActionNode,
    trav: usize,
    reach_o: &[f32],
    d: crate::kernel::Step,
    pay: Pay<'_>,
    down: DownRows<'_>,
    cfv: &mut [f32],
    out: &mut [f32],
) {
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
                        for (((r, &c), &v), &m) in
                            rrow.iter_mut().zip(crow).zip(out.iter()).zip(mask)
                        {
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

/// `br_walk` at one node (as `walk_nodes`).
pub(super) fn br_nodes(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    pay: Pay<'_>,
    how: Measure<'_>,
    out: &mut [f32],
) {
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
        } => fold_terminal(
            g,
            trav,
            reach_o,
            pay.fold(trav, *folder, *pot, *invested),
            pay.board,
            out,
        ),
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
            let one =
                |c: Card, child: crate::rivers::Child<'_>, reach_o: &[f32], row: &mut [f32]| {
                    let mut ro = Buf::copy_of(reach_o);
                    for &h in &g.card_hands[1 - trav][c as usize] {
                        ro[h as usize] = 0.0;
                    }
                    if child.first_player() != Some(trav) && no_reach(&ro) {
                        row.fill(0.0);
                    } else {
                        child.with(|child| br_nodes(g, child, trav, &ro, pay.deal(c), how, row));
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
            let skipped = reps
                .iter()
                .flatten()
                .zip(ch.cards.iter())
                .filter_map(|(r, &card)| {
                    r.map(|(rep, pair)| Mirror {
                        card,
                        rep,
                        pair: pair as u8,
                    })
                });
            let own = left_out(
                &[reach_o],
                |_, k| opponent_swap(g, trav, k),
                skipped.chain(ch.mirrors.iter().copied()),
                how.apart,
                |m, r| {
                    let mut row = Buf::new(n);
                    one(ch.cards[m.rep], ch.child(m.rep), &r[0], &mut row);
                    row
                },
            );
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
                        br_nodes(g, child, trav, reach_o, pay, how, row)
                    }
                };
                if par {
                    cfv.par_chunks_mut(nt)
                        .zip(a.children.par_iter())
                        .enumerate()
                        .for_each(run);
                } else {
                    cfv.chunks_mut(nt)
                        .zip(a.children.iter())
                        .enumerate()
                        .for_each(run);
                }
                if let Some(fs) = pair {
                    fold_call_rows(g, &a.children, fs, trav, reach_o, pay, &mut cfv, nt);
                }
                br_own(a, how.avg, &cfv, out);
            } else {
                let mut reach = Buf::new(a.actions.len() * n);
                br_reach(a, n, reach_o, &mut reach);
                let run = |(row, (child, r)): (&mut [f32], (&Node, &[f32]))| {
                    br_nodes(g, child, trav, r, pay, how, row)
                };
                if par {
                    cfv.par_chunks_mut(nt)
                        .zip(a.children.par_iter().zip(reach.par_chunks(n)))
                        .for_each(run);
                } else {
                    cfv.chunks_mut(nt)
                        .zip(a.children.iter().zip(reach.chunks(n)))
                        .for_each(run);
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
            out[h] = (0..a.children.len())
                .map(|i| cfv[i * n + h] * st[i * n + h])
                .sum();
        }
    }
    if let Some(l) = a.strategy_lock() {
        for h in 0..n {
            if l.mask[h] {
                out[h] = (0..a.children.len())
                    .map(|i| cfv[i * n + h] * l.strategy[i * n + h])
                    .sum();
            }
        }
    }
}

/// The update of every rule as it was for two players before `street/learn.rs`: `walk_k`'s regret and strategy-sum updates at a traverser's decision that is not locked: `down` its decoded regrets
/// (packed storage) and reaches, `cfv` its action rows, `out` the node's values; `pruned` what a pruning iteration leaves out.
#[allow(clippy::too_many_arguments)]
fn update_before(
    a: &mut crate::tree::ActionNode,
    n: usize,
    ctx: super::variants::Ctx<'_>,
    down: (Option<&mut [f32]>, &[f32]),
    cfv: &[f32],
    out: &[f32],
    pruned: Option<Pruned<'_>>,
    aux: Option<&mut crate::kernel::Remembered>,
) {
    let (mut unpacked, reach) = down;
    let step = ctx.step;
    let n_act = a.actions.len();
    let (pos, neg, clip, inst) = (step.pos, step.neg, step.clip, step.inst);
    let (skip, held) = (
        pruned.map(|p| p.skipped_actions),
        pruned.map_or(&[][..], |p| p.unknown_entries),
    );
    // Hands that learn nothing here: nodelocked or frozen ones, and those of unknown value.
    let both: Vec<bool>;
    let mask = match (
        crate::tree::learn_mask(&a.extra),
        pruned.and_then(|p| p.unknown_hands),
    ) {
        (Some(x), Some(y)) => {
            both = x.iter().zip(y).map(|(&x, &y)| x || y).collect();
            Some(&both[..])
        }
        (x, y) => x.or(y),
    };
    // A hand under a lock of Pio's plays its regrets as they are: no prediction beside them.
    let still: Option<Vec<bool>> = a
        .frozen()
        .filter(|_| a.strategy_lock().is_none())
        .map(<[bool]>::to_vec);
    let regrets: &mut [f32] = match unpacked.as_deref_mut() {
        Some(b) => b,
        None => &mut a.regrets,
    };
    let kept: Vec<f32> = held.iter().map(|&i| regrets[i]).collect();
    // A row's entries that a pruning iteration knows nothing about: their predictions stay too.
    let known =
        |act: usize, h: usize| !out[h].is_nan() && held.binary_search(&(act * n + h)).is_err();
    let (mut pred, mut acc) = match aux.filter(|_| step.predictive) {
        Some(x) => (
            Some(&mut x.prediction[..]),
            Some(&mut x.misses_and_moves[..]).filter(|a| !a.is_empty()),
        ),
        None => (None, None),
    };
    for (act, (rrow, crow)) in regrets
        .chunks_exact_mut(n)
        .zip(cfv.chunks_exact(n))
        .enumerate()
    {
        if skip.is_some_and(|s| s.has(act)) {
            continue;
        }
        // APCFR+: |r_t - r_t-1|^2 and |R_t+1 - R_t|^2 per hand (old R kept for the second).
        let old = acc.is_some().then(|| Buf::copy_of(rrow));
        match mask {
            None if clip && inst == 1.0 => {
                for ((x, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                    let coef = if *x > 0.0 { pos } else { neg };
                    *x = (*x * coef + (c - v)).max(0.0);
                }
            }
            None if inst == 1.0 => {
                for ((x, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                    let coef = if *x > 0.0 { pos } else { neg };
                    *x = *x * coef + (c - v);
                }
            }
            None => {
                for ((x, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                    let coef = if *x > 0.0 { pos } else { neg };
                    let y = *x * coef + inst * (c - v);
                    *x = if clip { y.max(0.0) } else { y };
                }
            }
            Some(mask) => {
                for (((x, &c), &v), &m) in rrow.iter_mut().zip(crow).zip(out.iter()).zip(mask) {
                    if !m {
                        let coef = if *x > 0.0 { pos } else { neg };
                        let y = *x * coef + inst * (c - v);
                        *x = if clip { y.max(0.0) } else { y };
                    }
                }
            }
        }
        if let (Some(a), Some(old), Some(p)) = (acc.as_deref_mut(), old.as_deref(), pred.as_deref())
        {
            let m_old = &p[act * n..(act + 1) * n];
            for h in (0..n).filter(|&h| pruned.is_none() || known(act, h)) {
                let dr = (crow[h] - out[h]) - m_old[h];
                let dq = rrow[h] - old[h];
                a[h] += dr * dr;
                a[n + h] += dq * dq;
            }
        }
        if let Some(p) = pred.as_deref_mut() {
            for (h, ((m, &c), &v)) in p[act * n..(act + 1) * n]
                .iter_mut()
                .zip(crow)
                .zip(out.iter())
                .enumerate()
            {
                if pruned.is_none() || known(act, h) {
                    *m = c - v;
                }
            }
            for h in still.iter().flat_map(|f| (0..n).filter(|&h| f[h])) {
                p[act * n + h] = 0.0;
            }
        }
    }
    for (&i, &r) in held.iter().zip(&kept) {
        regrets[i] = r;
    }
    let gamma = step.strat;
    // A hand of unknown value does not reach the node: it adds nothing to its sums, which are discounted as every hand's are.
    let update = |s: &mut [f32]| match crate::tree::learn_mask(&a.extra) {
        None => {
            for (x, &r) in s.iter_mut().zip(reach.iter()) {
                *x = *x * gamma + r;
            }
        }
        Some(mask) => {
            for (srow, rrow) in s.chunks_exact_mut(n).zip(reach.chunks_exact(n)) {
                for ((x, &r), &m) in srow.iter_mut().zip(rrow).zip(mask) {
                    if !m {
                        *x = *x * gamma + r;
                    }
                }
            }
        }
    };
    let sums = !ctx.k.opts.last_iterate && !ctx.k.opts.variant.last_iterate_only();
    if let Some(pk) = a.packed.as_deref_mut() {
        pk.store_regrets(unpacked.as_deref().unwrap(), n);
        if sums {
            let mut ss = Buf::new(n_act * n);
            pk.load_strat(&mut ss);
            update(&mut ss);
            pk.store_strat(&ss);
        }
    } else if sums && !a.strat_sum.is_empty() {
        update(&mut a.strat_sum);
    }
}

/// The walk of every rule but DCFR for two players, pruned or not, before the one loop (`street.rs`) took the last of them.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::needless_range_loop
)]
pub(super) fn walk_k_nodes(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    ctx: Ctx<'_>,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    let own = matches!(node, Node::Action(a) if a.player == trav);
    if !own && no_reach(reach_o) {
        // Worth 0; our decisions below still learn while we reach them (`street::nodes`,
        // results/b200_stall_2026-12-23).
        out.fill(0.0);
        if no_reach(reach_t) {
            return;
        }
        match node {
            Node::Fold { .. } | Node::Showdown { .. } => return,
            Node::Chance(_) => {}
            Node::Action(a) => {
                let nt = out.len();
                let par = a.board.len() < crate::kernel::split_below() && a.children.len() > 1;
                let one = |child: &mut Node| {
                    let mut row = Buf::new(nt);
                    walk_k_nodes(g, child, trav, reach_t, reach_o, ctx, pay, &mut row);
                };
                if par {
                    a.children.par_iter_mut().for_each(one);
                } else {
                    a.children.iter_mut().for_each(one);
                }
                return;
            }
        }
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            if ctx.k.opts.prune.is_some() {
                ctx.k.terminals.fetch_add(1, Relaxed);
            }
            fold_terminal(
                g,
                trav,
                reach_o,
                pay.fold(trav, *folder, *pot, *invested),
                pay.board,
                out,
            )
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            if ctx.k.opts.prune.is_some() {
                ctx.k.terminals.fetch_add(1, Relaxed);
            }
            let c = pay.showdown(trav, *pot, *invested);
            showdown_terminal(g, table, trav, reach_o, c, pay.board, out)
        }
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let k = ch.cards.len();
            let mut cfv = Buf::new(k * n);
            let reps = iso_reps(g, &ch.board, &ch.cards);
            // Shared river subtrees (compact storage) as instances (`crate::rivers`), not built where the walk would
            // not enter.
            ch.par_children_mut(cfv.chunks_mut(n).collect(), |i, c, child, row| {
                if reps.as_ref().is_some_and(|r| r[i].is_some()) {
                    return;
                }
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                if child.first_player() != Some(trav) && no_reach(&ro) && no_reach(&rt) {
                    row.fill(0.0);
                } else {
                    child.with(|child| {
                        walk_k_nodes(g, child, trav, &rt, &ro, ctx, pay.deal(c), row)
                    });
                }
                for &h in &g.card_hands[trav][c as usize] {
                    row[h as usize] = 0.0;
                }
            });
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref(), &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let a = &mut **a;
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below();
            let step = ctx.step;
            let mut unpacked = a.packed.as_ref().map(|pk| {
                let mut b = Buf::new(n_act * n);
                pk.load_regrets(&mut b);
                b
            });
            let mut strat = Buf::new(n_act * n);
            {
                let regrets: &[f32] = unpacked.as_deref().unwrap_or(&a.regrets[..]);
                match ctx.k.remembered.as_ref().filter(|_| step.predictive) {
                    Some(all) => {
                        let mut slot = all.slot(a.id);
                        let x = slot.get_or_insert_default();
                        x.fit(&step, n_act, n);
                        // Optimistic regrets: this iteration's discount of R plus the prediction
                        // (with its own step: SAPCFR+ 1/3, APCFR+ adaptive per hand).
                        let mut q = Buf::new(n_act * n);
                        match step.adaptive {
                            None => {
                                for ((q, &r), &m) in q.iter_mut().zip(regrets).zip(&x.prediction) {
                                    *q = r * step.hat + m * step.pred;
                                }
                            }
                            Some(amax) => {
                                let w: Vec<f32> = (0..n)
                                    .map(|h| {
                                        let (num, den) =
                                            (x.misses_and_moves[h], x.misses_and_moves[n + h]);
                                        let a = if den > 0.0 {
                                            (num / den).sqrt().min(amax)
                                        } else {
                                            amax
                                        };
                                        1.0 / (1.0 + a)
                                    })
                                    .collect();
                                for (qrow, (rrow, mrow)) in q
                                    .chunks_exact_mut(n)
                                    .zip(regrets.chunks_exact(n).zip(x.prediction.chunks_exact(n)))
                                {
                                    for (((q, &r), &m), &w) in
                                        qrow.iter_mut().zip(rrow).zip(mrow).zip(&w)
                                    {
                                        *q = r * step.hat + m * w;
                                    }
                                }
                            }
                        }
                        regret_match_into(&q, n, &mut strat);
                    }
                    None => regret_match_into(regrets, n, &mut strat),
                }
            }
            if let Some(l) = crate::tree::lock_of(&a.extra) {
                for (srow, lrow) in strat.chunks_exact_mut(n).zip(l.strategy.chunks_exact(n)) {
                    for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(&l.mask) {
                        if m {
                            *s = x;
                        }
                    }
                }
            }
            let base = if p == trav { reach_t } else { reach_o };
            let mut reach = Buf::copy_of(&strat);
            for row in reach.chunks_exact_mut(n) {
                for (r, &b) in row.iter_mut().zip(base) {
                    *r *= b;
                }
            }
            // Pruning: the traverser's actions played by no hand and far enough below the
            // hand's best regret. Never at locked nodes.
            let mut skip = vec![false; n_act];
            let learns = !a.locked && a.strategy_lock().is_none() && a.frozen().is_none();
            if p == trav && learns {
                if let Some(pr) = ctx.prune {
                    let th = pr.threshold;
                    let regrets: &[f32] = unpacked.as_deref().unwrap_or(&a.regrets[..]);
                    let mut best = Buf::copy_of(&regrets[..n]);
                    for row in regrets[n..].chunks_exact(n) {
                        for (b, &r) in best.iter_mut().zip(row) {
                            *b = b.max(r);
                        }
                    }
                    for (act, s) in skip.iter_mut().enumerate() {
                        let (srow, rrow) = (
                            &strat[act * n..(act + 1) * n],
                            &regrets[act * n..(act + 1) * n],
                        );
                        *s = (0..n).all(|h| {
                            (pr.unreached && reach_t[h] == 0.0)
                                || (srow[h] == 0.0 && rrow[h] <= -th * best[h])
                        });
                    }
                    // Keep at least one action walked (all-zero rows cannot happen: regret
                    // matching sums to one).
                    if skip.iter().all(|&s| s) {
                        skip.fill(false);
                    }
                    ctx.k.decisions.fetch_add(1, Relaxed);
                    ctx.k
                        .pruned
                        .fetch_add(skip.iter().filter(|&&s| s).count() as u64, Relaxed);
                }
            }
            let mut cfv = Buf::new(n_act * nt);
            // (Since 2027-01-02 a fold and a showdown share one sweep here too, as in DCFR's walk.)
            let pair =
                fold_call(g, &a.children, trav).filter(|_| p == trav && !skip.contains(&true));
            if let Some(pair) = pair {
                fold_call_rows(g, &a.children, pair, trav, reach_o, pay, &mut cfv, nt);
                if ctx.k.opts.prune.is_some() {
                    ctx.k.terminals.fetch_add(1, Relaxed);
                }
            }
            let run = |(i, (row, (child, r))): (usize, (&mut [f32], (&mut Node, &[f32])))| {
                if pair.is_some_and(|(fold, showdown)| i == fold || i == showdown) {
                    return;
                }
                if skip[i] {
                    row.fill(0.0);
                    return;
                }
                if p == trav {
                    walk_k_nodes(g, child, trav, r, reach_o, ctx, pay, row)
                } else {
                    walk_k_nodes(g, child, trav, reach_t, r, ctx, pay, row)
                }
            };
            if par && n_act > 1 {
                cfv.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut().zip(reach.par_chunks(n)))
                    .enumerate()
                    .for_each(run);
            } else {
                cfv.chunks_mut(nt)
                    .zip(a.children.iter_mut().zip(reach.chunks(n)))
                    .enumerate()
                    .for_each(run);
            }
            if p != trav {
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
                return;
            }
            add_incentives(g, a, trav, reach_o, pay.board, &mut cfv);
            // Pruning ignores hands of ours that do not reach the node: such a hand would play a skipped action here, so
            // its value is not known this iteration. It goes up as a NaN and stops at the decision where the hand turns
            // away (it plays that action with probability 0): the regret that would learn from it stays as it is, like
            // a skipped action's. Until 2026-12-23 the hand got the mean value of the walked actions instead, and nine
            // iterations in ten the decision above learned from that made-up number: solves with pruning stalled
            // (results/reference_fuzz_2026-12-23: 0.8 % of the pot with dcfr).
            let mut unknown: Option<Vec<bool>> = None;
            let mut held: Vec<usize> = vec![];
            if ctx.prune.is_some() {
                let mut unk = vec![false; n];
                for act in 0..n_act {
                    for h in 0..n {
                        let i = act * n + h;
                        if skip[act] {
                            unk[h] |= strat[i] > 0.0;
                        } else if cfv[i].is_nan() {
                            cfv[i] = 0.0;
                            if strat[i] > 0.0 {
                                unk[h] = true;
                            } else {
                                held.push(i);
                            }
                        }
                    }
                }
                unknown = unk.iter().any(|&u| u).then_some(unk);
            }
            out.copy_from_slice(&cfv[..n]);
            for (o, s) in out.iter_mut().zip(&strat[..n]) {
                *o *= *s;
            }
            for (crow, srow) in cfv[n..].chunks_exact(n).zip(strat[n..].chunks_exact(n)) {
                for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                    *o += c * s;
                }
            }
            if let Some(unk) = &unknown {
                for (o, _) in out.iter_mut().zip(unk).filter(|x| *x.1) {
                    *o = f32::NAN;
                }
            }
            if a.locked {
                return;
            }
            let mut slot = ctx
                .k
                .remembered
                .as_ref()
                .filter(|_| step.predictive)
                .map(|all| all.slot(a.id));
            let memory = slot.as_mut().and_then(|x| x.as_deref_mut());
            let pruned = ctx.prune.is_some().then_some(Pruned {
                skipped_actions: crate::street::Skipped::of(skip.iter().copied()),
                unknown_hands: unknown.as_deref(),
                unknown_entries: &held,
            });
            update_before(
                a,
                n,
                ctx,
                (unpacked.as_deref_mut(), &reach),
                &cfv,
                out,
                pruned,
                memory,
            );
        }
    }
}

/// The best response of `trav` against `reach_o` below `node`, written into `trav`'s decisions; `out`
/// gets its value per hand (as `br_walk(.., avg = false, ..)`).
pub(super) fn install_before(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_o: &[f32],
    pay: Pay<'_>,
    out: &mut [f32],
) {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => br_walk(
            g,
            node,
            trav,
            reach_o,
            pay,
            Measure {
                avg: false,
                apart: &Default::default(),
            },
            out,
        ),
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let mut cfv = Buf::new(ch.cards.len() * n);
            let cards = ch.cards.clone();
            // Every built child is walked (no shared rivers: the caller unshared them).
            cfv.par_chunks_mut(n)
                .zip(ch.children_mut().par_iter_mut().zip(cards.par_iter()))
                .for_each(|(row, (child, &c))| {
                    let mut ro = Buf::copy_of(reach_o);
                    for &h in &g.card_hands[1 - trav][c as usize] {
                        ro[h as usize] = 0.0;
                    }
                    install_before(g, child, trav, &ro, pay.deal(c), row);
                    for &h in &g.card_hands[trav][c as usize] {
                        row[h as usize] = 0.0;
                    }
                });
            let sum = chance_sum(g, trav, &cfv, n, None, &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let a = &mut **a;
            let p = a.player;
            let n = g.hands[p].len();
            let nt = out.len();
            let k = a.children.len();
            let mut cfv = Buf::new(k * nt);
            if p == trav {
                cfv.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut())
                    .for_each(|(row, child)| install_before(g, child, trav, reach_o, pay, row));
                write_best_before(a, n, &cfv, out);
            } else {
                let mut reach = Buf::new(a.actions.len() * n);
                average_of(a, n, &mut reach);
                // The locked rows themselves (16-bit and 8-bit rows hold no copy of a lock).
                if let Some(l) = a.strategy_lock() {
                    for h in (0..n).filter(|&h| l.mask[h]) {
                        for i in 0..a.actions.len() {
                            reach[i * n + h] = l.strategy[i * n + h];
                        }
                    }
                }
                for row in reach.chunks_exact_mut(n) {
                    for (r, &b) in row.iter_mut().zip(reach_o) {
                        *r *= b;
                    }
                }
                cfv.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut().zip(reach.par_chunks(n)))
                    .for_each(|(row, (child, r))| install_before(g, child, trav, r, pay, row));
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
            }
        }
    }
}

/// At a decision of the player: per hand the action of highest value (`cfv`, rows of `n`), written as a
/// pure row where no lock holds the hand; `out` its value (a locked hand: its locked mix, as `br_walk`).
fn write_best_before(a: &mut crate::tree::ActionNode, n: usize, cfv: &[f32], out: &mut [f32]) {
    let k = a.children.len();
    let mut choice = vec![0usize; n];
    for h in 0..n {
        let mut best = cfv[h];
        for i in 1..k {
            // Strictly greater: a tie keeps the lowest action index.
            if cfv[i * n + h] > best {
                best = cfv[i * n + h];
                choice[h] = i;
            }
        }
        out[h] = best;
    }
    let lock = a.strategy_lock().cloned();
    let held = |h: usize| lock.as_ref().is_some_and(|l| l.mask[h]);
    if let Some(l) = &lock {
        for h in (0..n).filter(|&h| l.mask[h]) {
            out[h] = (0..k).map(|i| cfv[i * n + h] * l.strategy[i * n + h]).sum();
        }
    }
    // The chosen action's entry: 1 in the sums; in the regrets the row's largest magnitude (at least 1), so a
    // 16-bit or 8-bit row (scaled to its largest entry) cannot round it to 0 beside a held hand's large regrets.
    let put = |row: &mut [f32]| {
        let top = row.iter().fold(1.0f32, |m, x| m.max(x.abs()));
        for h in (0..n).filter(|&h| !held(h)) {
            for i in 0..k {
                row[i * n + h] = if i == choice[h] { top } else { 0.0 };
            }
        }
    };
    let put_sums = |row: &mut [f32]| {
        for h in (0..n).filter(|&h| !held(h)) {
            for i in 0..k {
                row[i * n + h] = if i == choice[h] { 1.0 } else { 0.0 };
            }
        }
    };
    match a.packed.as_deref_mut() {
        Some(pk) => {
            let (mut r, mut s) = (vec![0f32; k * n], vec![0f32; k * n]);
            pk.load_regrets(&mut r);
            put(&mut r);
            pk.store_regrets(&r, n);
            // Sums where the body holds them (`store_strat` stores nothing otherwise; the regrets then stand for them).
            pk.load_strat(&mut s);
            put_sums(&mut s);
            pk.store_strat(&s);
        }
        None => {
            if a.regrets.len() == k * n {
                put(&mut a.regrets);
            }
            if a.strat_sum.len() == k * n {
                put_sums(&mut a.strat_sum);
            }
        }
    }
}

mod tests {
    use super::super::river::node_by_node;
    use super::super::variants;
    use super::*;
    use crate::bunching::{Bunching, BunchingMethod};
    use crate::cards::parse_board;
    use crate::kernel::{CfrVariant, Kernel, KernelOptions, Pruning};
    use crate::range::Range;
    use crate::solver::{BuildOptions, Game};
    use crate::street::learn::update;
    use crate::tree::{
        build_compact, build_without_sums, ActionNode, NodeExtra, NodeLock, StreetSizes, TreeConfig,
    };

    const OOP: &str = "99-22,A9s-A7s,KTs+,QTs+,JTs,T9s,98s,AJo,KQo";
    const IP: &str = "TT+,77,A2s-A5s,KTs+,QJs,T9s,87s,AQo+,KJo";

    /// What the hand is played for.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Stakes {
        Chips,
        Rake,
        Prizes,
    }

    struct Case {
        storage: &'static str,
        flop: bool,
        settings: bool,
        bunching: Option<BunchingMethod>,
        stakes: Stakes,
        rule: CfrVariant,
    }

    const PLAIN: Case = Case {
        storage: "f32",
        flop: false,
        settings: false,
        bunching: None,
        stakes: Stakes::Chips,
        rule: CfrVariant::Dcfr,
    };

    fn game(storage: &str, flop: bool) -> Game {
        let sizes = StreetSizes {
            bet: if flop { vec![] } else { vec![75.0] },
            raise: if flop { vec![] } else { vec![60.0] },
            allin: true,
            ..Default::default()
        };
        // (Two hearts and two spades: suit twins and left-out cards.)
        let cfg = TreeConfig {
            board: parse_board(if flop { "Kh 7s 2h" } else { "Kh 7s 2h 5s" }).unwrap(),
            pot: 1000.0,
            eff_stack: 2500.0,
            cap: 2,
            sizes: std::array::from_fn(|_| std::array::from_fn(|_| sizes.clone())),
            ..Default::default()
        };
        // (On a flop few hands and one bet, else it takes minutes.)
        let ranges = (if flop {
            ["99,KTs,98s", "TT,A5s,KJo"]
        } else {
            [OOP, IP]
        })
        .map(|r| Range::parse(r).unwrap());
        let make = || {
            Game::with_options(
                cfg.clone(),
                [&ranges[0], &ranges[1]],
                BuildOptions {
                    compressed: storage == "16bit",
                    isomorphic: true,
                },
            )
            .unwrap()
        };
        match storage {
            "compact" => build_compact(make),
            "last iterate" => build_without_sums(make),
            _ => make(),
        }
    }

    /// Settings of single decisions, a different one on each: a few hands locked, hands that do not learn, a decision that does not, incentives; some are left alone.
    fn with_settings(node: &mut Node, hands: [usize; 2], count: &mut usize) {
        match node {
            Node::Action(a) => {
                let (n, n_act) = (hands[a.player], a.actions.len());
                let some: Vec<bool> = (0..n).map(|h| h % 3 == *count % 3).collect();
                match *count % 6 {
                    0 => {
                        a.extra = Some(Box::new(NodeExtra {
                            lock: Some(NodeLock {
                                strategy: (0..n * n_act)
                                    .map(|i| if i < n { 1.0 } else { 0.0 })
                                    .collect(),
                                mask: some,
                            }),
                            ..Default::default()
                        }))
                    }
                    1 => {
                        a.extra = Some(Box::new(NodeExtra {
                            frozen: Some(some),
                            ..Default::default()
                        }))
                    }
                    2 => {
                        a.extra = Some(Box::new(NodeExtra {
                            incentives: Some((0..n_act).map(|i| 30.0 * i as f32).collect()),
                            ..Default::default()
                        }))
                    }
                    3 => a.locked = true,
                    _ => {}
                }
                *count += 1;
                a.children
                    .iter_mut()
                    .for_each(|c| with_settings(c, hands, count));
            }
            Node::Chance(c) => c
                .built_children_mut()
                .iter_mut()
                .for_each(|c| with_settings(c, hands, count)),
            _ => {}
        }
    }

    fn rows(node: &Node, out: &mut Vec<u32>) {
        match node {
            Node::Action(a) => {
                out.extend(
                    a.regrets
                        .iter()
                        .chain(a.strat_sum.iter())
                        .map(|x| x.to_bits()),
                );
                if let Some((regrets, sums, of_regrets, of_sums)) = a.packed_words() {
                    out.extend(
                        regrets
                            .iter()
                            .map(|&x| x as u16 as u32)
                            .chain(sums.iter().map(|&x| x as u32))
                            .chain([of_regrets.to_bits(), of_sums.to_bits()]),
                    );
                }
                a.children.iter().for_each(|c| rows(c, out));
            }
            Node::Chance(c) => c
                .children_iter()
                .for_each(|(_, c)| c.with(|c| rows(c, out))),
            _ => {}
        }
    }

    /// The one loop against the walk of before on a whole turn, round by round: a player's values and every number the tree keeps, in every storage,
    /// with settings of single decisions, rake, prizes, DCFR+, each way of counting the folded players' cards, and on a small flop. (The river alone, and boards that
    /// play: `river::tests::river_phases_give_the_recursive_bits`.)
    #[test]
    #[cfg_attr(miri, ignore = "safe code only, and minutes under Miri")]
    fn the_one_loop_gives_the_bits_of_the_walk_before_it() {
        crate::kernel::set_phases(true);
        let one_thread = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        let bunching = [
            None,
            Some(BunchingMethod::Marginal),
            Some(BunchingMethod::Separable),
            Some(BunchingMethod::Exact),
        ];
        let (plus, last) = (CfrVariant::DcfrPlus, ["last iterate", "compact"]);
        let mut cases = vec![
            Case {
                settings: true,
                ..PLAIN
            },
            Case {
                storage: "16bit",
                ..PLAIN
            },
            Case {
                flop: true,
                ..PLAIN
            },
        ];
        cases.extend(last.map(|storage| Case {
            storage,
            rule: plus,
            ..PLAIN
        }));
        cases.extend(bunching.map(|bunching| Case { bunching, ..PLAIN }));
        cases.extend(bunching.map(|bunching| Case {
            bunching,
            storage: "16bit",
            rule: plus,
            ..PLAIN
        }));
        for stakes in [Stakes::Rake, Stakes::Prizes] {
            cases.push(Case { stakes, ..PLAIN });
            cases.push(Case {
                stakes,
                storage: "16bit",
                rule: plus,
                ..PLAIN
            });
        }
        for Case {
            storage,
            flop,
            settings,
            bunching,
            stakes,
            rule,
        } in cases
        {
            let what = format!(
                "{storage}, flop {flop}, settings {settings}, {bunching:?}, {stakes:?}, {rule:?}"
            );
            let make = || {
                let mut g = game(storage, flop);
                match stakes {
                    Stakes::Chips => {}
                    Stakes::Rake => (g.rake_fraction, g.rake_cap) = (0.05, 100.0),
                    Stakes::Prizes => g
                        .set_icm([3000.0, 2500.0], &[4000.0, 900.0], &[50.0, 30.0, 20.0])
                        .unwrap(),
                }
                if settings {
                    let hands = [0, 1].map(|p| g.t.hands[p].len());
                    with_settings(&mut g.root, hands, &mut 0);
                }
                if let Some(method) = bunching {
                    let folded = [Range::parse("22+,A2s+,KTs+,ATo+").unwrap()];
                    g.set_bunching(&Bunching::new(&folded, &g.cfg.board, method).unwrap())
                        .unwrap();
                }
                g
            };
            let (mut new, mut old) = (make(), make());
            let step_walk = rule != CfrVariant::Dcfr;
            let kernel = Kernel::new(KernelOptions {
                variant: rule,
                last_iterate: last.contains(&storage),
                prune: None,
            });
            for t in 1..=4 {
                for trav in 0..2 {
                    let run = |g: &mut Game, new: bool| {
                        let table = g.payoff.clone();
                        let rake = Rake {
                            fraction: g.rake_fraction,
                            cap: g.rake_cap,
                        };
                        let kind = match table.as_deref() {
                            Some(table) => PayKind::Table(table),
                            None => PayKind::Chips(rake, g.rake_folds),
                        };
                        let pay = Pay::new(kind, &g.cfg.board);
                        let (ours, theirs, d) = (
                            &g.t.weights[trav],
                            &g.t.weights[1 - trav],
                            CfrVariant::Dcfr.step(t),
                        );
                        let mut out = vec![1.0f32; ours.len()];
                        let step = variants::Ctx::unpruned(&kernel, t);
                        match (step_walk, new) {
                            (false, true) => river::walk(
                                &g.t,
                                &mut g.root,
                                trav,
                                ours,
                                theirs,
                                step,
                                pay,
                                &mut out,
                            ),
                            (false, false) => {
                                walk_nodes(&g.t, &mut g.root, trav, ours, theirs, d, pay, &mut out)
                            }
                            (true, true) => river::walk(
                                &g.t,
                                &mut g.root,
                                trav,
                                ours,
                                theirs,
                                step,
                                pay,
                                &mut out,
                            ),
                            (true, false) => one_thread.install(|| {
                                node_by_node(|| {
                                    walk_k_nodes(
                                        &g.t,
                                        &mut g.root,
                                        trav,
                                        ours,
                                        theirs,
                                        step,
                                        pay,
                                        &mut out,
                                    )
                                })
                            }),
                        }
                        let mut kept = vec![];
                        // What the strategies are worth, as he plays and with his best answer.
                        for avg in [true, false] {
                            let (how, mut worth) = (
                                Measure {
                                    avg,
                                    apart: &Default::default(),
                                },
                                vec![1.0f32; ours.len()],
                            );
                            let measure = if new { br_walk } else { br_nodes };
                            measure(&g.t, &g.root, trav, theirs, pay, how, &mut worth);
                            kept.extend(worth.iter().map(|x| (x + 0.0).to_bits()));
                        }
                        rows(&g.root, &mut kept);
                        (out.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), kept)
                    };
                    let (a, b) = (run(&mut new, true), run(&mut old, false));
                    assert!(a.0 == b.0, "values: {what}, round {t}, player {trav}");
                    assert!(
                        a.1 == b.1,
                        "worth or stored: {what}, round {t}, player {trav}"
                    );
                    assert!(a.1.iter().any(|&x| x != 0), "{what}");
                }
            }
        }
    }

    /// The one update against the one of before, on every decision of a turn after a few rounds: each rule that does not change scale, in each storage, with
    /// locked, frozen and free hands, and with what a pruning round leaves out. Action values are made up, so that every branch is met.
    #[test]
    #[cfg_attr(miri, ignore = "safe code only, and minutes under Miri")]
    fn the_one_update_gives_the_bits_of_the_update_before_it() {
        type Numbers = Vec<u32>;
        struct Made<'a> {
            ctx: variants::Ctx<'a>,
            hands: [usize; 2],
            prunes: bool,
            count: u32,
        }
        fn decisions(node: &mut Node, made: &mut Made<'_>, new: bool, kept: &mut Numbers) {
            match node {
                Node::Action(a) => {
                    made.count += 1;
                    let (n, n_act) = (made.hands[a.player], a.actions.len());
                    let of = |i: usize, salt: u32| {
                        (i as u32 ^ made.count.wrapping_mul(salt)).wrapping_mul(2_654_435_761) >> 8
                    };
                    let real = |i: usize, salt: u32| of(i, salt) as f32 / (1 << 24) as f32;
                    let mut cfv: Vec<f32> =
                        (0..n * n_act).map(|i| 40.0 * real(i, 77) - 15.0).collect();
                    let reach: Vec<f32> = (0..n * n_act).map(|i| real(i, 99)).collect();
                    let mut out: Vec<f32> = (0..n).map(|h| 30.0 * real(h, 55) - 10.0).collect();
                    let skip: Vec<bool> = (0..n_act)
                        .map(|act| act > 0 && of(act, 33) % 2 == 0)
                        .collect();
                    let unknown: Vec<bool> = (0..n).map(|h| of(h, 11) % 5 == 0).collect();
                    let held: Vec<usize> = (0..n * n_act)
                        .filter(|&i| !skip[i / n] && !unknown[i % n] && of(i, 22) % 7 == 0)
                        .collect();
                    if made.prunes {
                        held.iter().for_each(|&i| cfv[i] = 0.0);
                        (0..n)
                            .filter(|&h| unknown[h])
                            .for_each(|h| out[h] = f32::NAN);
                    }
                    let pruned = made.prunes.then_some(Pruned {
                        skipped_actions: crate::street::Skipped::of(skip.iter().copied()),
                        unknown_hands: Some(&unknown),
                        unknown_entries: &held,
                    });
                    let step = made.ctx.step;
                    let mut aux = crate::kernel::Remembered::default();
                    if step.predictive {
                        aux.prediction = (0..n * n_act).map(|i| 8.0 * real(i, 44) - 4.0).collect();
                    }
                    if step.adaptive.is_some() {
                        aux.misses_and_moves = (0..2 * n).map(|i| real(i, 66)).collect();
                    }
                    let mut decoded = a.packed.as_ref().map(|packed| {
                        let mut row = Buf::new(n * n_act);
                        packed.load_regrets(&mut row);
                        row
                    });
                    if !a.locked && new {
                        let memory = step.predictive.then(|| aux.memory());
                        update(
                            &mut **a,
                            (&step, made.ctx.keeps_sums()),
                            (decoded.as_deref_mut(), &reach),
                            &cfv,
                            &out,
                            memory,
                            pruned,
                        );
                    } else if !a.locked {
                        update_before(
                            a,
                            n,
                            made.ctx,
                            (decoded.as_deref_mut(), &reach),
                            &cfv,
                            &out,
                            pruned,
                            step.predictive.then_some(&mut aux),
                        );
                    }
                    kept.extend(
                        aux.prediction
                            .iter()
                            .chain(&aux.misses_and_moves)
                            .map(|x| (x + 0.0).to_bits()),
                    );
                    a.children
                        .iter_mut()
                        .for_each(|c| decisions(c, made, new, kept));
                }
                Node::Chance(c) => c
                    .built_children_mut()
                    .iter_mut()
                    .for_each(|c| decisions(c, made, new, kept)),
                _ => {}
            }
        }
        let rules = CfrVariant::ALL
            .into_iter()
            .filter(|v| v.si().is_none() && *v != CfrVariant::Mccfr);
        let mut compared = 0;
        for rule in rules {
            for storage in ["f32", "16bit"] {
                for prunes in [false, true] {
                    for last in [false, true] {
                        let kernel = Kernel::new(KernelOptions {
                            variant: rule,
                            last_iterate: last,
                            prune: None,
                        });
                        let run = |new: bool| {
                            let mut g = game(storage, false);
                            (0..3).for_each(|_| g.iterate());
                            let hands = [0, 1].map(|p| g.t.hands[p].len());
                            with_settings(&mut g.root, hands, &mut 0);
                            let mut kept = vec![];
                            let mut made = Made {
                                ctx: variants::Ctx::unpruned(&kernel, 7),
                                hands,
                                prunes,
                                count: 0,
                            };
                            decisions(&mut g.root, &mut made, new, &mut kept);
                            rows(&g.root, &mut kept);
                            kept
                        };
                        let (a, b) = (run(true), run(false));
                        assert!(
                            a == b,
                            "{rule:?}, {storage}, pruned {prunes}, last iterate {last}"
                        );
                        compared += a.len();
                    }
                }
            }
        }
        assert!(compared > 1_000_000, "{compared}");
    }

    /// The best answer written by the one loop against the walk it had: what it is worth to each hand and every number the tree keeps. Every storage, hands
    /// of both players locked, chips and prizes, a turn with suits reduced and a flop.
    #[test]
    fn a_best_answer_is_written_as_the_walk_before_wrote_it() {
        fn lock_some(node: &mut Node, hands: [usize; 2], count: &mut usize) {
            match node {
                Node::Action(a) => {
                    let (n, n_act) = (hands[a.player], a.actions.len());
                    if *count % 3 == 0 {
                        let strategy: Vec<f32> = (0..n * n_act)
                            .map(|i| if i / n == *count % n_act { 1.0 } else { 0.0 })
                            .collect();
                        let mask: Vec<bool> = (0..n).map(|h| (h + *count) % 4 == 0).collect();
                        // (f32 rows hold a locked hand's strategy, as `lock_strategy` writes it.)
                        let ActionNode {
                            regrets, strat_sum, ..
                        } = &mut **a;
                        for rows in [&mut regrets[..], &mut strat_sum[..]] {
                            rows.iter_mut()
                                .zip(&strategy)
                                .enumerate()
                                .filter(|(i, _)| mask[i % n])
                                .for_each(|(_, (x, &played))| *x = played);
                        }
                        a.extra = Some(Box::new(NodeExtra {
                            lock: Some(NodeLock { strategy, mask }),
                            ..Default::default()
                        }));
                    }
                    *count += 1;
                    a.children
                        .iter_mut()
                        .for_each(|c| lock_some(c, hands, count));
                }
                Node::Chance(c) => c
                    .built_children_mut()
                    .iter_mut()
                    .for_each(|c| lock_some(c, hands, count)),
                _ => {}
            }
        }
        for (storage, flop) in [
            ("f32", false),
            ("16bit", false),
            ("last iterate", false),
            ("compact", false),
            ("f32", true),
        ] {
            for (locked, prizes) in [(false, false), (true, true)] {
                let new = || {
                    let mut g = game(storage, flop);
                    if storage == "last iterate" || storage == "compact" {
                        g.set_kernel_options(KernelOptions {
                            last_iterate: true,
                            ..Default::default()
                        });
                    }
                    (0..4).for_each(|_| g.iterate());
                    g.unshare_rivers();
                    g.t.fast_iso = false;
                    if locked {
                        let hands = [0, 1].map(|p| g.t.hands[p].len());
                        lock_some(&mut g.root, hands, &mut 0);
                    }
                    if prizes {
                        g.set_icm([4000.0, 3000.0], &[2000.0], &[50.0, 30.0, 20.0])
                            .unwrap();
                    }
                    g
                };
                let (mut loops, mut before) = (new(), new());
                for trav in 0..2 {
                    let run = |g: &mut Game, old: bool| {
                        let mut out = vec![1.0f32; g.t.hands[trav].len()];
                        let mut root = std::mem::replace(
                            &mut g.root,
                            Node::Fold {
                                folder: 0,
                                pot: 0.0,
                                invested: [0.0; 2],
                            },
                        );
                        if old {
                            install_before(
                                &g.t,
                                &mut root,
                                trav,
                                &g.t.weights[1 - trav],
                                g.pay(),
                                &mut out,
                            );
                        } else {
                            river::walk_to_answer(&g.t, &mut root, trav, g.pay(), &mut out);
                        }
                        g.root = root;
                        let mut kept: Vec<u32> = out.iter().map(|x| (x + 0.0).to_bits()).collect();
                        rows(&g.root, &mut kept);
                        kept
                    };
                    let (a, b) = (run(&mut loops, false), run(&mut before, true));
                    let hands = loops.t.hands[trav].len();
                    assert!(
                        a[..hands] == b[..hands],
                        "values: {storage}, flop {flop}, locked {locked}, player {trav}"
                    );
                    assert!(
                        a == b,
                        "what is written: {storage}, flop {flop}, locked {locked}, player {trav}"
                    );
                }
            }
        }
    }

    /// Every rule of a two-player solve in the one loop against the walk it had before, round by round: the same stored rows and the same memory of the
    /// last round. f32 and 16-bit rows, rivers shared, with and without sums, a locked hand; the whole tree, and pruned in each of the ways there
    /// are, with the same counts.
    #[test]
    fn every_rule_in_the_loop_is_the_walk_it_was() {
        fn rows(n: &Node, out: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    out.extend(
                        a.regrets
                            .iter()
                            .chain(a.strat_sum.iter())
                            .map(|x| x.to_bits()),
                    );
                    if let Some((r, s, x, y)) = a.packed_words() {
                        out.extend(r.iter().map(|&x| x as u16 as u32));
                        out.extend(s.iter().map(|&x| u32::from(x)));
                        out.extend([x.to_bits(), y.to_bits()]);
                    }
                    a.children.iter().for_each(|c| rows(c, out));
                }
                Node::Chance(c) => c
                    .children_iter()
                    .for_each(|(_, c)| c.with(|c| rows(c, out))),
                _ => {}
            }
        }
        let one_thread = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        for variant in CfrVariant::ALL
            .into_iter()
            .filter(|v| v.si().is_none() && *v != CfrVariant::Mccfr)
        {
            let often = Pruning {
                warmup: 2,
                revisit: 4,
                ..Default::default()
            };
            let ways = [
                None,
                Some(often),
                Some(Pruning {
                    threshold: 0.3,
                    ..often
                }),
                Some(Pruning {
                    unreached: false,
                    ..often
                }),
            ];
            let kinds = [
                ("f32", false, true),
                ("16bit", false, false),
                ("f32", true, false),
                ("shared", true, false),
            ];
            for (prune, (storage, last_iterate, locked)) in ways
                .into_iter()
                .flat_map(|way| kinds.map(|kind| (way, kind)))
            {
                let new = || {
                    let mut cfg = TreeConfig {
                        board: parse_board("Kh 7d 2c 5s").unwrap(),
                        pot: 100.0,
                        eff_stack: 250.0,
                        cap: 2,
                        ..Default::default()
                    };
                    for sizes in &mut cfg.sizes {
                        sizes[1] = StreetSizes {
                            bet: vec![60.0],
                            allin: true,
                            ..Default::default()
                        };
                        sizes[2] = StreetSizes {
                            bet: vec![80.0],
                            allin: true,
                            ..Default::default()
                        };
                    }
                    let ranges = [Range::parse(OOP).unwrap(), Range::parse(IP).unwrap()];
                    let build = || {
                        Game::with_options(
                            cfg,
                            [&ranges[0], &ranges[1]],
                            BuildOptions {
                                compressed: storage == "16bit",
                                isomorphic: false,
                            },
                        )
                        .unwrap()
                    };
                    let mut g = if storage == "shared" {
                        build_compact(build)
                    } else {
                        build()
                    };
                    g.set_kernel_options(KernelOptions {
                        variant,
                        prune,
                        last_iterate,
                    });
                    if let Some(way) = prune {
                        g.prune_all_the_same(way);
                    }
                    if locked {
                        let (_, mut play) = g.strategy_at("r:0").unwrap();
                        let hands = g.t.hands[0].len();
                        play.iter_mut()
                            .enumerate()
                            .for_each(|(i, x)| *x = if i < hands { 1.0 } else { 0.0 });
                        let some: Vec<bool> = (0..hands).map(|h| h % 3 == 0).collect();
                        g.lock_strategy("r:0", &play, Some(&some)).unwrap();
                    }
                    g
                };
                let (mut loops, mut before) = (new(), new());
                for t in 1..=10 {
                    loops.iterate();
                    one_thread.install(|| node_by_node(|| before.iterate()));
                    let (mut x, mut y) = (vec![], vec![]);
                    rows(&loops.root, &mut x);
                    rows(&before.root, &mut y);
                    assert!(
                        x == y && x.iter().any(|&x| x != 0),
                        "{} {storage}, sums {}, {prune:?}, round {t}: other rows",
                        variant.name(),
                        !last_iterate
                    );
                    let kept = |g: &Game| {
                        g.kernel.remembered.as_ref().map(|all| {
                            (0..all.len())
                                .map(|id| (*all.get(id as u32)).clone())
                                .collect::<Vec<_>>()
                        })
                    };
                    assert!(
                        kept(&loops) == kept(&before),
                        "{} {storage}, {prune:?}, round {t}: another memory",
                        variant.name()
                    );
                    assert_eq!(kept(&loops).is_some(), variant.step(2).predictive);
                }
                let counts = [&loops, &before]
                    .map(|g| g.kernel_stats())
                    .map(|k| [k.decisions, k.pruned, k.terminals]);
                assert_eq!(
                    counts[0],
                    counts[1],
                    "{} {storage}, {prune:?}: other counts",
                    variant.name()
                );
                // (A rule without negative regrets leaves nothing out above a threshold.)
                let [decisions, pruned, ends] = counts[0];
                assert!(
                    [decisions > 0, ends > 0] == [prune.is_some(); 2]
                        && (pruned > 0 || prune != Some(often)),
                    "{} {storage}, {prune:?}: {:?}",
                    variant.name(),
                    counts[0]
                );
            }
        }
    }
}
