//! What must hold for every hand. A failure is a message; the caller shrinks the hand.

use super::chips::Hand;
use super::prizes;
use super::spec::{Dice, Spec};
use super::values::Values;
use theta_preflop::betting::{ActionKind, OUTCOMES_2WAY, OUTCOMES_3WAY};
use theta_preflop::nash::{EquityModel, NodeKind, Solver};
use theta_preflop::tree::TreeRules;

/// Refusals that are right for a random hand: nobody can act, or a pot of four, or a tree too large.
fn refused(e: &str) -> bool {
    e.contains("nobody has a decision in this hand") || e.contains("put chips in is not supported") || e.contains("more than 200000 nodes")
}

macro_rules! check {
    ($cond:expr, $($arg:tt)*) => {{ let holds: bool = $cond; if !holds { return Err(format!($($arg)*)); } }};
}

pub fn build(s: &Spec) -> Result<Option<Solver>, String> {
    match Solver::with_rules(s.setup.clone(), s.model.clone(), s.max_active, s.algorithm, &s.rules, s.check) {
        Ok(x) => Ok(Some(x)),
        Err(e) if refused(&e) => {
            if std::env::var("THETA_FUZZ_REFUSED").is_ok() {
                eprintln!("{e} {:?} {:?}", s.setup.stacks, s.setup.ante);
            }
            Ok(None)
        }
        Err(e) => Err(format!("refused: {e}")),
    }
}

/// The largest amount of money in the hand, for relative bars.
fn scale(s: &Spec) -> f64 {
    let heads = |b: &Option<theta_preflop::nash::Bounty>| match b {
        None => 0.0,
        Some(theta_preflop::nash::Bounty::Knockout(a)) => a * s.n() as f64,
        Some(theta_preflop::nash::Bounty::Progressive { bounties, .. }) => bounties.iter().sum(),
    };
    match &s.model {
        EquityModel::ChipEv { .. } => (s.setup.stacks.iter().sum::<i64>() + s.setup.splash) as f64 / 100.0,
        EquityModel::Icm { payouts, bounty } | EquityModel::MttIcm { payouts, bounty, .. } | EquityModel::Fgs { payouts, bounty, .. } => {
            payouts.iter().sum::<f64>() + heads(bounty) + 1.0
        }
        EquityModel::Milestone { seats, seat_value, extra, .. } => *seats as f64 * seat_value + extra.iter().sum::<f64>(),
        EquityModel::Continuation { payouts, .. } => payouts.iter().sum::<f64>() + 1.0,
    }
}

/// Every path is a legal hand, every decision offers what it must, every end shares out the chips and the money right.
pub fn tree(s: &Spec, solver: &Solver) -> Result<(), String> {
    let raked = matches!(&s.model, EquityModel::ChipEv { rake: Some(r) } if r.fraction > 0.0 && r.cap > 0);
    let bb = s.setup.big_blind;
    let big = scale(s);
    let chips = s.setup.stacks.iter().sum::<i64>() + s.setup.splash;
    let purse = prizes::purse(&s.model, &s.setup.stacks, s.setup.splash);
    // MTT ICM integrates (HRC's rule: about six digits, three when one stack is thousands of times another); the others
    // are closed forms.
    let bar = big * match &s.model {
        EquityModel::MttIcm { method: theta_preflop::mtt_de::MttMethod::De, .. } => 1e-9,
        EquityModel::MttIcm { .. } => 1e-3,
        _ => 1e-9,
    };
    for node in &solver.nodes {
        let path = node.path_string();
        let mut hand = Hand::deal(&s.setup);
        for a in &node.path {
            hand.play(a, bb).map_err(|e| format!("{path}: {e}"))?;
        }
        match &node.kind {
            NodeKind::Decision(d) => {
                check!(hand.owes(d.actor), "{path}: seat {} has nothing to decide ({hand:?})", d.actor);
                let firsts: Vec<_> = d.children.iter().map(|&c| solver.nodes[c].edge[0]).collect();
                check!(firsts.iter().all(|a| a.player as usize == d.actor), "{path}: an action of another seat");
                for (i, a) in firsts.iter().enumerate() {
                    check!(!firsts[..i].contains(a), "{path}: {a} is offered twice");
                }
                let free = hand.front[d.actor] >= hand.top();
                let has = |k: ActionKind| firsts.iter().any(|a| a.kind == k);
                if free {
                    check!(has(ActionKind::Check), "{path}: seat {} may check and is offered {}", d.actor, theta_preflop::betting::format_path(&firsts));
                } else {
                    check!(has(ActionKind::Fold), "{path}: seat {} has no fold", d.actor);
                }
                if s.rules == TreeRules::PushFold && firsts.len() > 1 {
                    check!(has(ActionKind::Raise) == hand.may_raise(d.actor), "{path}: jam offered {} of {}", has(ActionKind::Raise), hand.may_raise(d.actor));
                }
            }
            NodeKind::End(e) => {
                let left = hand.left();
                if left.len() > 1 {
                    for &p in &left {
                        check!(!hand.owes(p) || hand.top() == 0, "{path}: the betting ends with seat {p} still to act");
                    }
                }
                check!(e.own.states.iter().all(|x| x.contestants == left.len()), "{path}: contestants");
                let places: Vec<Vec<u8>> = match left.len() {
                    1 => vec![vec![1]],
                    2 => OUTCOMES_2WAY.iter().map(|o| o.to_vec()).collect(),
                    _ => OUTCOMES_3WAY.iter().map(|o| o.to_vec()).collect(),
                };
                check!(places.len() == e.own.states.len(), "{path}: {} outcomes", e.own.states.len());
                for (k, place) in places.iter().enumerate() {
                    let got = &e.own.states[k];
                    if raked {
                        check!(got.stacks.iter().sum::<i64>() <= chips, "{path} {place:?}: chips appear");
                        continue;
                    }
                    let (stacks, bust) = hand.settle(place);
                    check!(stacks.iter().sum::<i64>() == chips, "{path} {place:?}: the reference loses chips {stacks:?}");
                    check!(got.stacks.iter().sum::<i64>() == chips, "{path} {place:?}: {:?} is not {chips}", got.stacks);
                    check!(got.stacks == stacks, "{path} {place:?}: stacks {:?}, by the rules {stacks:?}", got.stacks);
                    check!(got.busted_by == bust, "{path} {place:?}: knocked out by {:?}, by the rules {bust:?}", got.busted_by);
                    let worth: Vec<f64> = e.own.equity.iter().map(|q| q[k]).collect();
                    check!(worth.iter().all(|x| x.is_finite() && *x >= -bar), "{path} {place:?}: worth {worth:?}");
                    if let Some(total) = purse {
                        let sum: f64 = worth.iter().sum();
                        let bar = if matches!(s.model, EquityModel::Fgs { .. }) { big * 1e-7 } else { bar };
                        check!((sum - total).abs() <= bar, "{path} {place:?}: worth {worth:?} sums to {sum}, the prizes to {total}");
                    }
                    if let Some(want) = prizes::worth(&s.model, &s.setup.stacks, &got.stacks, &got.busted_by) {
                        for p in 0..want.len() {
                            check!((worth[p] - want[p]).abs() <= bar, "{path} {place:?}: stacks {:?} worth {worth:?}, by definition {want:?}", got.stacks);
                        }
                    }
                }
            }
        }
    }
    let start = solver.start_equity().map_err(|e| format!("start: {e}"))?;
    check!(start.iter().all(|x| x.is_finite()), "start {start:?}");
    Ok(())
}

pub fn strategies(solver: &Solver) -> Result<(), String> {
    for node in &solver.nodes {
        let Some(d) = node.decision() else { continue };
        for h in 0..169 {
            let row: Vec<f64> = d.own.strategy.iter().map(|a| a[h]).collect();
            check!(row.iter().all(|x| (0.0..=1.0).contains(x)), "{}: class {h} plays {row:?}", node.path_string());
            check!((row.iter().sum::<f64>() - 1.0).abs() < 1e-9, "{}: class {h} plays {row:?}", node.path_string());
        }
    }
    Ok(())
}

/// Values, conservation and best responses against the reference. `reference`: also the slow part.
pub fn values(s: &Spec, solver: &Solver, reference: bool) -> Result<(), String> {
    let n = s.n();
    let big = scale(s);
    let mut ev = Vec::new();
    let mut gain = Vec::new();
    for p in 0..n {
        ev.push(solver.ev(p).map_err(|e| format!("ev: {e}"))?);
        gain.push(solver.exploitability(p).map_err(|e| format!("exploitability: {e}"))?);
    }
    check!(ev.iter().chain(&gain).all(|x| x.is_finite()), "ev {ev:?} gain {gain:?}");
    if let Some(total) = prizes::purse(&s.model, &s.setup.stacks, s.setup.splash) {
        let sum: f64 = ev.iter().sum();
        check!((sum - total).abs() < 1e-7 * big, "EVs {ev:?} sum to {sum}, the money is {total}");
    }
    check!(gain.iter().all(|g| *g > -1e-7 * big), "a best response loses: {gain:?}");
    // Before the first iteration a player with a free check stands at "fold" while the showdown behind the check already
    // counts them in: the start of the solve, not an answer.
    let unsolved = solver.iterations == 0
        && solver.nodes.iter().filter_map(|x| x.decision()).any(|d| solver.nodes[d.children[0]].edge[0].kind == ActionKind::Fold && d.children.get(1).is_some_and(|&c| solver.nodes[c].edge[0].kind == ActionKind::Check));
    if reference && !unsolved {
        let v = Values::new(solver);
        for p in 0..n {
            let (own, best) = (v.root(p, false), v.root(p, true));
            check!((own - ev[p]).abs() < 1e-7 * big, "EV of seat {p}: {} and by the reference {own}", ev[p]);
            check!((best - own - gain[p]).abs() < 1e-7 * big, "seat {p} can gain {} and by the reference {}", gain[p], best - own);
        }
    }
    Ok(())
}

/// Nodelocks: rows of 0 %, 100 % and in between on any decision (unreachable ones too) or on everything a player does,
/// before the first iteration or later; the row stays, the rest adds up, and it all comes off again.
pub fn nodelocks(s: &Spec, solver: &mut Solver, d: &mut Dice, reference: bool) -> Result<(), String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let whole = d.chance(0.25);
    let first = d.pick(&decisions);
    let seat = solver.nodes[first].decision().unwrap().actor;
    let chosen: Vec<usize> =
        if whole { decisions.iter().copied().filter(|&i| solver.nodes[i].decision().unwrap().actor == seat).collect() } else { vec![first] };
    let mut rows = Vec::new();
    for &node in &chosen {
        let actions = solver.nodes[node].decision().unwrap().children.len();
        let action = d.below(actions);
        let kind = d.below(4);
        let row: Vec<f64> = (0..169)
            .map(|h| match kind {
                0 => 0.0,
                1 => 1.0,
                2 => f64::from(u8::from(h % 3 == 0)),
                _ => (h % 5) as f64 / 4.0,
            })
            .collect();
        // One action alone always plays 100 %.
        let row = if actions == 1 { vec![1.0; 169] } else { row };
        solver.lock(node, action, &row).map_err(|e| format!("nodelock: {e}"))?;
        rows.push((node, action, row));
    }
    let keeps = |solver: &Solver, when: &str| -> Result<(), String> {
        for (node, action, row) in &rows {
            let now = &solver.nodes[*node].decision().unwrap().own.strategy[*action];
            check!(now.iter().zip(row).all(|(a, b)| (a - b).abs() < 1e-12), "nodelock {when}: the row of {} moved", solver.nodes[*node].path_string());
        }
        Ok(())
    };
    let wrap = |e: String| format!("with a nodelock on {:?} {:?}: {e}", chosen, rows.iter().map(|r| (r.1, r.2[0], r.2[1])).collect::<Vec<_>>());
    keeps(solver, "at once")?;
    strategies(solver).map_err(wrap)?;
    values(s, solver, reference && whole).map_err(|e| wrap(format!("at once: {e}")))?;
    solver.restart();
    solver.iterate(3).map_err(|e| wrap(format!("iterate: {e}")))?;
    keeps(solver, "after 3 iterations")?;
    strategies(solver).map_err(wrap)?;
    values(s, solver, reference).map_err(|e| wrap(format!("solved on: {e}")))?;
    for (node, action, _) in &rows {
        solver.unlock(*node, *action)?;
    }
    solver.iterate(2).map_err(|e| wrap(format!("removed: iterate: {e}")))?;
    strategies(solver).map_err(wrap)?;
    values(s, solver, false).map_err(|e| wrap(format!("removed: {e}")))
}

/// A read on a whole player, as player models set it: every decision nodelocked to rows of their own, or trusted in part.
pub fn reads(s: &Spec, solver: &mut Solver, d: &mut Dice, reference: bool) -> Result<(), String> {
    let seats: Vec<usize> = solver.nodes.iter().filter_map(|n| n.decision().map(|d| d.actor)).collect();
    let seat = d.pick(&seats);
    let mine: Vec<(usize, usize)> =
        solver.nodes.iter().enumerate().filter_map(|(i, n)| n.decision().filter(|d| d.actor == seat).map(|d| (i, d.children.len()))).collect();
    let rows: Vec<(usize, Vec<Vec<f64>>)> = mine
        .iter()
        .map(|&(node, k)| {
            let (kind, one) = (d.below(3), d.below(k));
            let row = |a: usize| (0..169).map(move |h| match kind {
                0 => f64::from(u8::from(a == one)),
                1 => f64::from(u8::from(a == h % k)),
                _ => 1.0 / k as f64,
            });
            (node, (0..k).map(|a| row(a).collect()).collect())
        })
        .collect();
    let trust = d.pick(&[None, None, Some(0.0), Some(0.5), Some(1.0)]);
    let wrap = |e: String| format!("a read on seat {seat} (trust {trust:?}): {e}");
    match trust {
        None => rows.iter().try_for_each(|(node, r)| solver.lock_strategy(*node, r)).map_err(wrap)?,
        Some(p) => solver.set_trust(&rows, p).map_err(wrap)?,
    }
    strategies(solver).map_err(wrap)?;
    values(s, solver, false).map_err(wrap)?;
    solver.restart();
    solver.iterate(4).map_err(|e| wrap(format!("iterate: {e}")))?;
    strategies(solver).map_err(wrap)?;
    values(s, solver, reference).map_err(wrap)?;
    if trust.is_none() || trust == Some(1.0) {
        for (node, r) in &rows {
            let now = &solver.nodes[*node].decision().unwrap().own.strategy;
            check!(now.iter().flatten().zip(r.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-9), "a read on seat {seat} (trust {trust:?}) moved");
        }
    }
    Ok(())
}

/// The same hand twice: every strategy and value with the same bits.
fn same(a: &Solver, b: &Solver, what: &str) -> Result<(), String> {
    for (x, y) in a.nodes.iter().zip(&b.nodes) {
        if let (Some(x), Some(y)) = (x.decision(), y.decision()) {
            check!(x.own.strategy == y.own.strategy, "{what}: other strategies");
        }
    }
    for p in 0..a.setup.players() {
        check!(a.ev(p)?.to_bits() == b.ev(p)?.to_bits(), "{what}: other EVs");
    }
    Ok(())
}

/// Everything for one hand.
pub fn all(s: &Spec, seed: u64) -> Result<bool, String> {
    let Some(mut solver) = build(s)? else { return Ok(false) };
    tree(s, &solver)?;
    // A nine-handed three-way tree is slow to iterate and its tree is what matters here.
    if s.n() > 5 && s.max_active == 3 || solver.nodes.len() > 400 {
        return Ok(true);
    }
    let three = solver.nodes.iter().filter(|x| x.end().is_some_and(|e| e.own.states.len() == 13)).count();
    let count = if three > 8 { s.iterations.min(2) } else { s.iterations };
    solver.iterate(count).map_err(|e| format!("iterate: {e}"))?;
    strategies(&solver)?;
    let reference = solver.nodes.len() < 60 && three <= if seed.is_multiple_of(8) { 2 } else { 0 };
    values(s, &solver, reference)?;
    let mut d = Dice(seed);
    match d.below(5) {
        4 => reads(s, &mut solver, &mut d, reference)?,
        0 | 1 => nodelocks(s, &mut solver, &mut d, reference)?,
        2 if count > 0 => {
            let other = theta_preflop::resources::with_threads(4, || -> Result<Solver, String> {
                let mut x = build(s)?.expect("built before");
                x.iterate(count)?;
                Ok(x)
            })?;
            same(&solver, &other, "4 threads")?;
        }
        _ => {
            let mut bunched = build(s)?.expect("built before");
            bunched.set_bunching(theta_preflop::bunching::Bunching::Folded)?;
            bunched.iterate(count.min(3)).map_err(|e| format!("bunching: iterate: {e}"))?;
            strategies(&bunched).map_err(|e| format!("bunching: {e}"))?;
            for p in 0..s.n() {
                let (ev, gain) = (bunched.ev(p).map_err(|e| format!("bunching: {e}"))?, bunched.exploitability(p).map_err(|e| format!("bunching: {e}"))?);
                check!(ev.is_finite() && gain.is_finite(), "bunching: ev {ev} gain {gain}");
            }
        }
    }
    Ok(true)
}

/// The Monte Carlo engine on the same hand: any number of players in a pot, its own ends; then a short run.
pub fn sampled(s: &Spec, seed: u64) -> Result<bool, String> {
    use theta_preflop::mc::{ClassBuckets, McSolver, NodeKind as Mc, Rng, Sampling};
    use theta_preflop::tree::PostflopRules;
    let mut d = Dice(seed ^ 0x3c);
    let active = if d.chance(0.7) { s.n() } else { s.max_active };
    let postflop = if s.n() <= 3 && d.chance(0.3) { PostflopRules::Basic(Default::default()) } else { PostflopRules::Off };
    let sampling = d.pick(&[Sampling::Plain, Sampling::Explore, Sampling::Pruned]);
    let make = || {
        McSolver::with_postflop(
            s.setup.clone(), s.model.clone(), active, &s.rules, &postflop, s.check, Box::new(ClassBuckets), sampling, Rng::for_worker(seed, 0),
        )
    };
    let mut mc = match make() {
        Ok(x) => x,
        Err(e) if e.contains("nobody has a decision") => return Ok(false),
        Err(e) => return Err(format!("mc: refused: {e}")),
    };
    let chips = s.setup.stacks.iter().sum::<i64>() + s.setup.splash;
    let big = scale(s);
    let raked = matches!(&s.model, EquityModel::ChipEv { rake: Some(r) } if r.fraction > 0.0 && r.cap > 0);
    let purse = prizes::purse(&s.model, &s.setup.stacks, s.setup.splash);
    let bar = match &s.model {
        EquityModel::MttIcm { method: theta_preflop::mtt_de::MttMethod::De, .. } => 1e-9,
        EquityModel::MttIcm { .. } => 1e-3,
        EquityModel::Fgs { .. } => 1e-7,
        _ => 1e-9,
    } * big;
    let mut seen = 0;
    for node in &mc.nodes {
        let path = node.path_string();
        if node.path.iter().any(|a| a.street > 0) {
            continue;
        }
        let mut hand = Hand::deal(&s.setup);
        for a in &node.path {
            hand.play(a, s.setup.big_blind).map_err(|e| format!("mc: {path}: {e}"))?;
        }
        let Mc::End(e) = &node.kind else { continue };
        let left = hand.left();
        for &p in &left {
            check!(left.len() == 1 || !hand.owes(p) || hand.top() == 0, "mc: {path}: the betting ends with seat {p} still to act");
        }
        // Outcomes are numbered by how each player fares against the best of those with more chips in (0 behind, 1 level,
        // 2 ahead), the biggest investment first.
        let paid = |p: usize| hand.front[p] + hand.antes[p];
        let mut order = left.clone();
        order.sort_by_key(|&p| (std::cmp::Reverse(paid(p)), p));
        for outcome in 0..e.outcome_count() {
            if raked || (e.outcome_count() > 27 && outcome % 7 != 0) || seen > 20_000 {
                continue;
            }
            seen += 1;
            let mut rank = vec![0i64; s.n()];
            let (mut best, mut digits) = (100i64, outcome);
            let mut how = vec![0; order.len()];
            for k in (1..order.len()).rev() {
                how[k] = digits % 3;
                digits /= 3;
            }
            rank[order[0]] = best;
            for k in 1..order.len() {
                rank[order[k]] = match how[k] {
                    0 => k as i64,
                    1 => best,
                    _ => {
                        best += 1;
                        best
                    }
                };
            }
            let place: Vec<u8> = left.iter().map(|&p| (200 - rank[p]) as u8).collect();
            let (stacks, bust) = hand.settle(&place);
            check!(stacks.iter().sum::<i64>() == chips, "mc: {path}: the reference loses chips");
            let worth = e.equity(outcome);
            if let Some(total) = purse {
                check!((worth.iter().sum::<f64>() - total).abs() <= bar.max(big * 1e-9), "mc: {path} {place:?}: worth {worth:?} and the prizes {total}");
            }
            if let Some(want) = prizes::worth(&s.model, &s.setup.stacks, &stacks, &bust) {
                for p in 0..want.len() {
                    check!((worth[p] - want[p]).abs() <= bar, "mc: {path} {place:?}: worth {worth:?}, by definition {want:?} ({stacks:?})");
                }
            }
        }
    }
    let deals = 300;
    mc.run(deals);
    let ev = mc.ev();
    check!(ev.iter().all(|x| x.is_finite()), "mc: ev {ev:?}");
    if let Some(total) = purse {
        check!((ev.iter().sum::<f64>() - total).abs() <= 1e-6 * big, "mc: EVs {ev:?}, the money is {total}");
    }
    for node in &mc.nodes {
        let Some(d) = node.decision() else { continue };
        for b in 0..d.buckets() {
            let row = d.average(b);
            check!(row.iter().all(|x| (0.0..=1.0 + 1e-9).contains(x)) && (row.iter().sum::<f64>() - 1.0).abs() < 1e-9, "mc: {}: class {b} plays {row:?}", node.path_string());
        }
    }
    let mut again = make()?;
    again.run_parallel(deals, 1, seed);
    let mut third = make()?;
    third.run_parallel(deals, 1, seed);
    check!(again.ev() == third.ev(), "mc: the same run twice gives other EVs");
    Ok(true)
}

/// Solved on, two players left and all-in or fold: what is left to gain, as a share of the money.
pub fn converges(s: &Spec, _: u64) -> Result<bool, String> {
    if s.n() != 2 {
        return Ok(true);
    }
    let Some(mut solver) = build(s)? else { return Ok(false) };
    solver.iterate(1_000).map_err(|e| format!("iterate: {e}"))?;
    let worst = (0..2).map(|p| solver.exploitability(p)).collect::<Result<Vec<_>, _>>()?.into_iter().fold(0.0, f64::max);
    check!(worst < 2e-3 * scale(s), "{worst} left to gain of {}", scale(s));
    Ok(true)
}
