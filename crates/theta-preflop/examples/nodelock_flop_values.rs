//! What the rounds before the final sampling of a `nash` solve with the leaf net do to its answer
//! (results/preflop_audit_2026-12-21). The rounds are run here as theta-api's `nash/realize.rs` runs them. One line per
//! run on stdout (JSON).
//!
//!   cargo run --profile fast-test -p theta-preflop --example nodelock_flop_values -- SPOT CASE MODES SEEDS THREADS
//!
//! SPOT: hu60 (2 players, 60bb) | three20 (3 players, 20bb) | six25 (6-max, 25bb); SB 0.5, BB ante 1bb (blind first),
//! chip EV, general tree, at most 3 players in a pot.
//! CASE: none | wide_btn | overfold_bb | tight_3bet (nodelocks, against or of the button's smallest open).
//! MODES, comma-separated:
//! - today: two rounds without the nodelock, then the nodelock and the final deals;
//! - in_force: the nodelock from the first deal on, so that the rounds' ranges have it;
//! - unsampled: rounds without deals (what a repeated run did until 2026-12-21);
//! - fresh: as in_force, and the regrets too are forgotten before the final deals.
//!
//! `ev`: the final deals only; `ev_all`: every deal, as `nash` reported until 2026-12-21. `nodes`: action frequencies of
//! every decision reached in 1 % of the deals or more. Env ROUND_DEALS (5,000,000), FINAL_DEALS (20,000,000).

use std::sync::Arc;
use theta_preflop::betting::{format_path, ActionKind, AnteType, Compat, HandSetup};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::range::parse_range;
use theta_preflop::realize::{compute, FlopEvs, FlopRequest, Settings, Tables};
use theta_preflop::tree::TreeRules;

fn share() -> Vec<f64> {
    (0..NUM_CLASSES).map(|c| combos().class_combos[c].len() as f64 / 1326.0).collect()
}

fn part(r: &[f64]) -> f64 {
    r.iter().zip(share()).map(|(x, s)| x * s).sum()
}

fn range(text: &str) -> Vec<f64> {
    let v: Vec<f64> = parse_range(text, Compat::Fixed).unwrap_or_else(|| panic!("range {text}")).iter().map(|&x| f64::from(x)).collect();
    eprintln!("range {text}: {:.1} % of hands", 100.0 * part(&v));
    v
}

/// The actions of decision `node` of `kind`, the smallest amount first: (action, child).
fn of_kind(s: &McSolver, node: usize, kind: ActionKind) -> Vec<(usize, usize)> {
    let mut found: Vec<(i64, usize, usize)> = s.nodes[node]
        .decision()
        .unwrap()
        .children
        .iter()
        .enumerate()
        .filter(|&(_, &c)| s.nodes[c].edge[0].kind == kind)
        .map(|(i, &c)| (s.nodes[c].edge[0].amount, i, c))
        .collect();
    found.sort();
    found.into_iter().map(|(_, a, c)| (a, c)).collect()
}

fn lock(s: &mut McSolver, node: usize, action: usize, played: &[f64]) {
    let NodeKind::Decision(d) = &mut s.nodes[node].kind else { panic!() };
    d.lock(action, played).unwrap();
}

fn nodelock(s: &mut McSolver, case: &str) {
    if case == "none" {
        return;
    }
    // Folded to the button; the smallest raise; the small blind folds; the big blind.
    let mut btn = 0;
    for _ in 0..s.setup.button() {
        btn = of_kind(s, btn, ActionKind::Fold)[0].1;
    }
    let (open, sb) = of_kind(s, btn, ActionKind::Raise)[0];
    let bb = of_kind(s, sb, ActionKind::Fold)[0].1;
    let none = vec![0.0; NUM_CLASSES];
    match case {
        // The button raises 80 % of hands small and folds the rest.
        "wide_btn" => {
            let r = range("80%");
            for a in 0..s.nodes[btn].decision().unwrap().children.len() {
                lock(s, btn, a, &none);
            }
            lock(s, btn, open, &r);
            let fold = of_kind(s, btn, ActionKind::Fold)[0].0;
            lock(s, btn, fold, &r.iter().map(|x| 1.0 - x).collect::<Vec<_>>());
        }
        // The big blind folds all but 35 % of hands.
        "overfold_bb" => {
            let fold = of_kind(s, bb, ActionKind::Fold)[0].0;
            lock(s, bb, fold, &range("35%").iter().map(|x| 1.0 - x).collect::<Vec<_>>());
        }
        // The big blind reraises QQ+ and AK (always, the smallest raise) and nothing else.
        "tight_3bet" => {
            for (k, (a, _)) in of_kind(s, bb, ActionKind::Raise).into_iter().enumerate() {
                lock(s, bb, a, &if k == 0 { range("QQ+,AKs,AKo") } else { none.clone() });
            }
        }
        _ => panic!("case {case}"),
    }
}

fn forget(s: &mut McSolver, regrets: bool) {
    for node in &mut s.nodes {
        if let NodeKind::Decision(d) = &mut node.kind {
            d.reset(regrets, Compat::Fixed);
        }
    }
}

fn no_flop_solver(_: &FlopRequest) -> Result<FlopEvs, String> {
    Err("the leaf net solves no flop".into())
}

fn main() {
    let arg = |i: usize, d: &str| std::env::args().nth(i).unwrap_or(d.into());
    let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (spot, case, modes) = (arg(1, "six25"), arg(2, "none"), arg(3, "today"));
    let (seeds, threads) = (arg(4, "1").parse::<u64>().unwrap(), arg(5, "3").parse::<usize>().unwrap());
    let (round_deals, final_deals) = (env("ROUND_DEALS", 5_000_000), env("FINAL_DEALS", 20_000_000));
    let stacks = match spot.as_str() {
        "hu60" => vec![600_000; 2],
        "three20" => vec![200_000; 3],
        "six25" => vec![250_000; 6],
        _ => panic!("spot {spot}"),
    };
    let n = stacks.len();
    for seed in 1..=seeds {
        for mode in modes.split(',') {
            let started = std::time::Instant::now();
            let mut setup = HandSetup::new(stacks.clone(), 10_000, 5_000, 10_000);
            setup.ante_type = AnteType::BigBlindBlindFirst;
            let rules = TreeRules::General(Default::default());
            let mut s = McSolver::new(setup, EquityModel::ChipEv { rake: None }, n.min(3), &rules, Sampling::Pruned, Rng::for_worker(seed, 0)).unwrap();
            s.set_runouts(8);
            let late = matches!(mode, "today" | "unsampled");
            if !late {
                nodelock(&mut s, &case);
            }
            let settings = Settings { leafnet: true, ..Default::default() };
            let mut tables = Tables::new();
            for round in 1..=2u64 {
                if mode != "unsampled" {
                    s.run_parallel(round_deals, threads, seed.wrapping_add(round * 0x9e37_79b9));
                }
                let (table, _, t) = compute(&s, &settings, round as usize, None, &tables, &no_flop_solver, &mut |_| {}).unwrap();
                tables = t;
                s.set_realization(Some(Arc::new(table)));
                forget(&mut s, mode == "fresh" && round == 2);
            }
            if late {
                nodelock(&mut s, &case);
            }
            let (sum, deals) = (s.ev_sum().to_vec(), s.iterations);
            s.run_parallel(final_deals, threads, seed);
            let bb = s.setup.big_blind as f64;
            let ev: Vec<f64> = s.ev_sum().iter().zip(&sum).map(|(a, b)| (a - b) / (s.iterations - deals) as f64 / bb).collect();
            let ev_all: Vec<f64> = s.ev().iter().map(|v| v / bb).collect();
            let mut nodes = serde_json::Map::new();
            let mut stack = vec![(0usize, vec![vec![1.0f64; NUM_CLASSES]; n])];
            while let Some((i, reach)) = stack.pop() {
                let Some(d) = s.nodes[i].decision() else { continue };
                let reached: f64 = reach.iter().map(|r| part(r)).product();
                if reached < 0.01 {
                    continue;
                }
                let average: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|c| d.average(c)).collect();
                let mut actions = Vec::new();
                for (a, &child) in d.children.iter().enumerate() {
                    let mut r = reach.clone();
                    (0..NUM_CLASSES).for_each(|c| r[d.actor][c] *= average[c][a]);
                    actions.push(serde_json::json!([format_path(&s.nodes[child].edge), part(&r[d.actor]) / part(&reach[d.actor])]));
                    stack.push((child, r));
                }
                nodes.insert(s.nodes[i].path_string(), serde_json::json!({"seat": d.actor, "reached": reached, "actions": actions}));
            }
            let line = serde_json::json!({"spot": spot, "case": case, "mode": mode, "seed": seed, "ev": ev, "ev_all": ev_all, "nodes": nodes,
                                          "round_deals": round_deals, "final_deals": final_deals});
            println!("{line}");
            eprintln!("{spot} {case} {mode} seed {seed}: {} nodes, {:.0} s", s.nodes.len(), started.elapsed().as_secs_f64());
        }
    }
}
