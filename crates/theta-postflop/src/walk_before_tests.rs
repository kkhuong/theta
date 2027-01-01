//! Two players' learning walk as it was before `street.rs`, node by node on every street: what the one loop is compared with, bit for bit, until the
//! last of the old walks is gone (results/one_loop_2027-01-01, landing 4).

use super::*;
use crate::solver::Discount;
use crate::street::DownRows;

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
    d: Discount,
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
    d: Discount,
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
    d: Discount,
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

mod tests {
    use super::super::river::node_by_node;
    use super::super::variants::{self, walk_k_nodes};
    use super::*;
    use crate::bunching::{Bunching, BunchingMethod};
    use crate::cards::parse_board;
    use crate::kernel::{CfrVariant, Kernel, KernelOptions};
    use crate::range::Range;
    use crate::solver::{BuildOptions, Game};
    use crate::tree::{
        build_compact, build_without_sums, NodeExtra, NodeLock, StreetSizes, TreeConfig,
    };

    const OOP: &str = "99-22,A9s-A7s,KTs+,QTs+,JTs,T9s,98s,AJo,KQo";
    const IP: &str = "TT+,77,A2s-A5s,KTs+,QJs,T9s,87s,AQo+,KJo";

    fn turn(storage: &str) -> Game {
        let sizes = StreetSizes {
            bet: vec![75.0],
            raise: vec![60.0],
            allin: true,
            ..Default::default()
        };
        // (Two hearts and two spades: suit twins and left-out cards.)
        let cfg = TreeConfig {
            board: parse_board("Kh 7s 2h 5s").unwrap(),
            pot: 1000.0,
            eff_stack: 2500.0,
            cap: 2,
            sizes: std::array::from_fn(|_| std::array::from_fn(|_| sizes.clone())),
            ..Default::default()
        };
        let ranges = [OOP, IP].map(|r| Range::parse(r).unwrap());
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
    /// with settings of single decisions, and with each way of counting the folded players' cards. (The river alone, with rake, prizes and boards that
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
        let mut cases: Vec<(&str, bool, Option<BunchingMethod>)> = vec![
            ("f32", true, None),
            ("16bit", false, None),
            ("last iterate", false, None),
            ("compact", false, None),
        ];
        cases.extend(bunching.into_iter().map(|b| ("f32", false, b)));
        for (storage, settings, bunching) in cases {
            let what = format!("{storage}, settings {settings}, {bunching:?}");
            let make = || {
                let mut g = turn(storage);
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
            let last = matches!(storage, "last iterate" | "compact");
            let kernel = Kernel::new(KernelOptions {
                variant: CfrVariant::DcfrPlus,
                last_iterate: true,
                prune: None,
            });
            for t in 1..=4 {
                for trav in 0..2 {
                    let run = |g: &mut Game, new: bool| {
                        let pay = Pay::new(
                            PayKind::Chips(
                                Rake {
                                    fraction: 0.0,
                                    cap: 0.0,
                                },
                                false,
                            ),
                            &g.cfg.board,
                        );
                        let (ours, theirs, d) =
                            (&g.t.weights[trav], &g.t.weights[1 - trav], Discount::at(t));
                        let mut out = vec![1.0f32; ours.len()];
                        let step = variants::Ctx::unpruned(&kernel, t);
                        match (last, new) {
                            (false, true) => {
                                walk(&g.t, &mut g.root, trav, ours, theirs, d, pay, &mut out)
                            }
                            (false, false) => {
                                walk_nodes(&g.t, &mut g.root, trav, ours, theirs, d, pay, &mut out)
                            }
                            (true, true) => river::walk_k(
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
                                        None,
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
                        rows(&g.root, &mut kept);
                        (out.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), kept)
                    };
                    let (a, b) = (run(&mut new, true), run(&mut old, false));
                    assert!(a.0 == b.0, "values: {what}, round {t}, player {trav}");
                    assert!(a.1 == b.1, "stored: {what}, round {t}, player {trav}");
                    assert!(a.1.iter().any(|&x| x != 0), "{what}");
                }
            }
        }
    }
}
