//! How far the EV shown for each action of a `nash` solve with the leaf net is from what the action makes against the
//! final strategies at the final flop values (results/preflop_audit_2026-12-21). One JSON line per run.
//!
//!   cargo run --profile fast-test -p theta-preflop --example action_evs -- hu60|three20 SEEDS
//!
//! Each run is one solve (two rounds, then the final deals; one thread, so that both readings see the same strategies),
//! its EVs read two ways: `all`, over every deal (as shown until 2026-12-21), and `final`, over the final deals
//! ([`McSolver::count_from_here`]). The measure is the same tree with every action held at its average frequency and
//! the EVs learnt anew; `noise` compares two such measures. Errors in big blinds, weighted by how often a hand gets
//! there, over the actions the hand takes 1 % of the time or more. Env ROUND_DEALS, FINAL_DEALS, TRUTH_DEALS.

use theta_runtime::err;
use theta_runtime::error::Error;
use std::collections::HashMap;
use std::sync::Arc;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::mc::{Decision, McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::{compute, FlopEvs, FlopRequest, Settings, Tables};
use theta_preflop::tree::TreeRules;

/// Per decision (its node), per hand class, a number per action.
type Rows = Vec<(usize, Vec<Vec<f64>>)>;

fn solve(stacks: &[i64], seed: u64, apart: bool, round_deals: u64, final_deals: u64) -> McSolver {
    let mut setup = HandSetup::new(stacks.to_vec(), 10_000, 5_000, 10_000);
    setup.ante_type = AnteType::BigBlindBlindFirst;
    let rules = TreeRules::General(Default::default());
    let mut s = McSolver::new(setup, EquityModel::ChipEv { rake: None }, stacks.len(), &rules, Sampling::Pruned, Rng::for_worker(seed, 0)).unwrap();
    s.set_runouts(8);
    let settings = Settings { leafnet: true, ..Default::default() };
    let mut tables = Tables::new();
    let none = |_: &FlopRequest| -> Result<FlopEvs, Error> { Err(err!("the leaf net solves no flop")) };
    for round in 1..=2 {
        s.run(round_deals);
        let (table, _, t) = compute(&s, &settings, round, None, &tables, &none, &mut |_| {}).unwrap();
        tables = t;
        s.set_realization(Some(Arc::new(table)));
        for node in &mut s.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.reset(false);
            }
        }
    }
    if apart {
        s.count_from_here();
    } else {
        s.restart_count();
    }
    s.run(final_deals);
    s
}

fn rows(s: &McSolver, of: impl Fn(&Decision, usize) -> Vec<f64>) -> Rows {
    let nodes = s.nodes.iter().enumerate().filter_map(|(i, n)| n.decision().map(|d| (i, d)));
    nodes.map(|(i, d)| (i, (0..NUM_CLASSES).map(|c| of(d, c)).collect())).collect()
}

fn evs(s: &McSolver) -> Rows {
    rows(s, |d, c| d.action_values(c).unwrap())
}

/// The EVs of the actions with every strategy held at its average.
fn truth(s: &mut McSolver, average: &Rows, seed: u64, deals: u64) -> Rows {
    for (i, f) in average {
        let NodeKind::Decision(d) = &mut s.nodes[*i].kind else { panic!() };
        for a in 0..d.children.len() {
            d.lock(a, &f.iter().map(|x| x[a]).collect::<Vec<_>>()).unwrap();
        }
        d.reset(true);
    }
    s.set_rng(Rng::for_worker(seed, 0));
    s.run(deals);
    evs(s)
}

/// How often each hand class of the player to act gets to each decision.
fn reach(s: &McSolver, average: &Rows) -> HashMap<usize, Vec<f64>> {
    let by: HashMap<usize, &Vec<Vec<f64>>> = average.iter().map(|(i, a)| (*i, a)).collect();
    let share: Vec<f64> = (0..NUM_CLASSES).map(|c| combos().class_combos[c].len() as f64 / 1326.0).collect();
    let mut out = HashMap::new();
    let mut stack = vec![(0usize, vec![share; s.setup.players()])];
    while let Some((i, r)) = stack.pop() {
        let Some(d) = s.nodes[i].decision() else { continue };
        let others: f64 = (0..r.len()).filter(|&p| p != d.actor).map(|p| r[p].iter().sum::<f64>()).product();
        out.insert(i, r[d.actor].iter().map(|x| x * others).collect());
        for (a, &child) in d.children.iter().enumerate() {
            let mut next = r.clone();
            (0..NUM_CLASSES).for_each(|c| next[d.actor][c] *= by[&i][c][a]);
            stack.push((child, next));
        }
    }
    out
}

/// Root mean square and largest error of the EVs in big blinds, over decisions reached `min` of the time, and the share
/// of hands whose best action as shown costs more than 0.02bb.
fn compare(shown: &Rows, truth: &Rows, average: &Rows, reach: &HashMap<usize, Vec<f64>>, min: f64) -> serde_json::Value {
    let (mut sum, mut weight, mut largest, mut wrong) = (0.0, 0.0, 0.0f64, 0.0);
    for (((i, x), (_, y)), (_, f)) in shown.iter().zip(truth).zip(average) {
        if reach[i].iter().sum::<f64>() < min {
            continue;
        }
        for c in 0..NUM_CLASSES {
            let w = reach[i][c];
            let taken: Vec<usize> = (0..x[c].len()).filter(|&a| f[c][a] >= 0.01).collect();
            if w <= 1e-6 || taken.len() < 2 || taken.iter().any(|&a| !x[c][a].is_finite() || !y[c][a].is_finite()) {
                continue;
            }
            // Against the mean of the actions taken: the first action is only a reference.
            let mean = |v: &[f64]| taken.iter().map(|&a| v[a]).sum::<f64>() / taken.len() as f64;
            let (mx, my) = (mean(&x[c]), mean(&y[c]));
            for &a in &taken {
                let e = ((x[c][a] - mx) - (y[c][a] - my)) / 10_000.0;
                sum += w * e * e / taken.len() as f64;
                largest = largest.max(e.abs());
            }
            let best = |v: &[f64]| *taken.iter().max_by(|&&a, &&b| v[a].total_cmp(&v[b])).unwrap();
            if (y[c][best(&y[c])] - y[c][best(&x[c])]) / 10_000.0 > 0.02 {
                wrong += w;
            }
            weight += w;
        }
    }
    serde_json::json!({"rms_bb": (sum / weight).sqrt(), "largest_bb": largest, "best_action_off": wrong / weight})
}

fn main() {
    let arg = |i: usize, d: &str| std::env::args().nth(i).unwrap_or(d.into());
    let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (spot, seeds) = (arg(1, "hu60"), arg(2, "2").parse::<u64>().unwrap());
    let stacks = if spot == "hu60" { vec![600_000; 2] } else { vec![200_000; 3] };
    let (rounds, last, long) = (env("ROUND_DEALS", 3_000_000), env("FINAL_DEALS", 3_000_000), env("TRUTH_DEALS", 10_000_000));
    for seed in 1..=seeds {
        let all = evs(&solve(&stacks, seed, false, rounds, last));
        let mut s = solve(&stacks, seed, true, rounds, last);
        let (apart, average) = (evs(&s), rows(&s, |d, c| d.average(c)));
        let reach = reach(&s, &average);
        let one = truth(&mut s, &average, 1000 + seed, long);
        let two = truth(&mut s, &average, 2000 + seed, long);
        for min in [0.05, 0.005] {
            let versus = |x: &Rows| compare(x, &one, &average, &reach, min);
            println!("{}", serde_json::json!({"spot": spot, "seed": seed, "reached": min, "round_deals": rounds, "final_deals": last,
                "truth_deals": long, "all": versus(&all), "final": versus(&apart), "noise": versus(&two)}));
        }
    }
}
