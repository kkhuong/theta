//! Preflop check of the three-player leaf net (results/leafnet3_2026-12-20, step 4): a chip-EV preflop solve with
//! `postflop: leafnet` run twice, three-way ends valued by the kind means (today) and by the three-player net
//! (`leafnet3`, THETA_LEAFNET3); then, at the most frequent three-way ends of the run with the net, each method's
//! table against exact three-way flop solves of the same ranges (theta-postflop `realize3`, the data's tree).
//!
//!   THETA_LEAFNET3=net.tdat cargo run --release -p theta-api --example leafnet3_preflop -- SPOT [DEALS] [ENDS] [FLOPS]
//!
//! SPOT: `3max40` (button, small blind, big blind, 40 bb) or `6max30` (six players, 30 bb, at most three see a
//! flop). Both: BB ante 1 bb posted first, from the stack; blinds 0.5 / 1; flats of opens and limps allowed, the small
//! blind may complete. DEALS per round (2 rounds, then a final sampling; default 2,000,000), ENDS three-way ends
//! checked (3), FLOPS per end (4, systematic draws from the 44 flop classes). Env LEAF3_THREADS (4). Prints JSON.

use theta_postflop::realize::FlopBets;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::{self, flops, Settings, Spot, Tables};
use theta_preflop::tree::{SimpleRules, TreeRules};

fn solve(setup: &HandSetup, three: bool, deals: u64, threads: usize) -> (McSolver, Tables) {
    let rules = TreeRules::Simple(SimpleRules { flats: vec![1, 1, 0, 0, 0], sb_complete: true, ..Default::default() });
    let mut solver = McSolver::new(setup.clone(), EquityModel::ChipEv { rake: None }, 3, &rules, Sampling::Pruned, Rng::new([7, 1, 3, 5])).expect("tree");
    let settings = Settings { leafnet: true, leafnet3: three, ..Default::default() };
    let mut previous = Tables::new();
    let stub = |_: &realize::FlopRequest| -> Result<realize::FlopEvs, theta_runtime::error::Error> { Err(theta_runtime::err!("leaf nets only")) };
    for round in 1..=2 {
        solver.run_parallel(deals, threads, 11 + round as u64);
        let (table, report, tables) = realize::compute(&solver, &settings, round, None, &previous, &stub, &mut |l| eprintln!("{l}")).expect("tables");
        eprintln!("round {round}: {} ends, {} valued", report.ends.len(), report.solved);
        previous = tables;
        solver.set_realization(Some(std::sync::Arc::new(table)));
        for node in &mut solver.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.reset(false);
            }
        }
    }
    solver.run_parallel(deals, threads, 99);
    // The tables the final ranges give (the kind means or the net at the three-way ends).
    let (_, _, tables) = realize::compute(&solver, &settings, 3, None, &previous, &stub, &mut |_| {}).expect("tables");
    (solver, tables)
}

/// Per decision node: its path, actor, and the range-weighted frequency of each action (with the reach of the node).
fn frequencies(solver: &McSolver) -> Vec<(String, f64, Vec<f64>)> {
    let share: Vec<f64> = {
        let t = combos();
        (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect()
    };
    let n = solver.setup.players();
    let mut out = Vec::new();
    let mut stack: Vec<(usize, Vec<Vec<f64>>)> = vec![(0, vec![vec![1.0; NUM_CLASSES]; n])];
    while let Some((index, reach)) = stack.pop() {
        if let NodeKind::Decision(d) = &solver.nodes[index].kind {
            let strategy: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|c| d.average(c)).collect();
            let mass: f64 = (0..NUM_CLASSES).map(|c| reach[d.actor][c] * share[c]).sum();
            let freq: Vec<f64> = (0..d.children.len()).map(|a| (0..NUM_CLASSES).map(|c| reach[d.actor][c] * share[c] * strategy[c][a]).sum::<f64>() / mass.max(1e-300)).collect();
            out.push((solver.nodes[index].path_string(), mass, freq));
            for (a, &child) in d.children.iter().enumerate() {
                let mut r = reach.clone();
                for c in 0..NUM_CLASSES {
                    r[d.actor][c] *= strategy[c][a];
                }
                stack.push((child, r));
            }
        }
    }
    out
}

/// Waits while another job times (`~/Code/.bench_lock` or a `~/Code/.bench_want_*` file), checked before every iteration.
fn bench_wait() {
    let dir = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Code");
    let busy = || dir.join(".bench_lock").exists() || std::fs::read_dir(&dir).map(|r| r.flatten().any(|e| e.file_name().to_string_lossy().starts_with(".bench_want_"))).unwrap_or(false);
    while busy() {
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().map(String::as_str).unwrap_or("3max40");
    let deals: u64 = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(2_000_000);
    let ends: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(3);
    let n_flops: usize = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(4);
    let threads: usize = std::env::var("LEAF3_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let bb = 10_000i64;
    let (players, stack) = match name {
        "3max40" => (3, 40),
        "6max30" => (6, 30),
        _ => panic!("SPOT: 3max40 or 6max30"),
    };
    let mut setup = HandSetup::new(vec![stack * bb; players], bb, bb / 2, bb);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let t0 = std::time::Instant::now();
    let (off, _) = solve(&setup, false, deals, threads);
    let (on, on_tables) = solve(&setup, true, deals, threads);
    eprintln!("both solves {:.0} s", t0.elapsed().as_secs_f64());
    // Strategy changes: the decisions whose action frequencies moved most.
    let (fa, fb) = (frequencies(&off), frequencies(&on));
    let mut moved: Vec<serde_json::Value> = Vec::new();
    for ((p, m, a), (_, _, b)) in fa.iter().zip(&fb) {
        let d = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
        if *m > 0.01 && d > 0.01 {
            moved.push(serde_json::json!({"path": p, "reach": m, "kind_means": a, "net": b, "max_change": d}));
        }
    }
    moved.sort_by(|x, y| y["max_change"].as_f64().unwrap().total_cmp(&x["max_change"].as_f64().unwrap()));
    moved.truncate(12);
    // Three-way flop frequency in each run.
    let flop3 = |s: &McSolver| realize::spots(s).unwrap().iter().filter(|e| e.players.len() == 3).map(|e| e.frequency).sum::<f64>();
    // The most frequent three-way ends of the run with the net: kind means, net and check-down against exact solves.
    let mut three: Vec<Spot> = realize::spots(&on).unwrap().into_iter().filter(|s| s.players.len() == 3).collect();
    three.sort_by(|a, b| b.frequency.total_cmp(&a.frequency));
    three.truncate(ends);
    // The kind means the net run's own 2-way ends give at its three-way ends (what it would use without the net).
    let stub = |_: &realize::FlopRequest| -> Result<realize::FlopEvs, theta_runtime::error::Error> { Err(theta_runtime::err!("leaf nets only")) };
    let kind_settings = Settings { leafnet: true, ..Default::default() };
    let (_, _, kind_tables) = realize::compute(&on, &kind_settings, 3, None, &Tables::new(), &stub, &mut |_| {}).expect("kind means");
    let t = combos();
    let mut class_of = vec![0usize; 1326];
    for c in 0..1326 {
        class_of[theta_preflop::cards::combo_index(t.high[c], t.low[c])] = t.class[c] as usize;
    }
    let share: Vec<f64> = (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect();
    let bets = FlopBets { flop: vec![33.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 2, min_bet: None };
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    let mut checked = Vec::new();
    for spot in &three {
        let o = &spot.order;
        let ranges: Vec<Vec<f32>> = o.iter().map(|&i| class_of.iter().map(|&c| spot.reach[i][c].min(1.0) as f32).collect()).collect();
        let behind = [spot.behind[o[0]], spot.behind[o[1]], spot.behind[o[2]]];
        let (mut num, mut den) = (vec![vec![0.0; NUM_CLASSES]; 3], vec![vec![0.0; NUM_CLASSES]; 3]);
        let ts = std::time::Instant::now();
        let mut expl = Vec::new();
        for (flop, fw) in flops(n_flops) {
            let r = pool.install(|| theta_postflop::realize3::solve_flop_evs3(&flop, spot.pot, behind, &bets, [&ranges[0], &ranges[1], &ranges[2]], 3.0, 40, 10, 6 << 30, &bench_wait));
            let r = match r {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{} {flop}: {e}", spot.path);
                    continue;
                }
            };
            expl.push(r.exploitability / spot.pot * 100.0);
            for k in 0..3 {
                for &(combo, x, y) in &r.hands[k] {
                    let (c, w) = (class_of[combo], ranges[k][combo] as f64 * fw);
                    num[k][c] += w * (x - y) / spot.pot;
                    den[k][c] += w;
                }
            }
        }
        if expl.is_empty() {
            continue;
        }
        // Errors per player (in `players` order), weighted by the class's reach x combos: RMS per class and the
        // error of the range's mean, % of the pot.
        let kind = &kind_tables.get(&spot.path);
        let net = &on_tables.get(&spot.path);
        let mut per = Vec::new();
        for (k, &i) in o.iter().enumerate() {
            let exact: Vec<f64> = (0..NUM_CLASSES).map(|c| if den[k][c] > 0.0 { num[k][c] / den[k][c] } else { 0.0 }).collect();
            let w: Vec<f64> = (0..NUM_CLASSES).map(|c| spot.reach[i][c] * share[c]).collect();
            let sw: f64 = w.iter().sum();
            let err = |table: Option<&Vec<f64>>| -> (f64, f64) {
                let v = |c: usize| table.map_or(0.0, |t| t[c]);
                let rms = ((0..NUM_CLASSES).map(|c| w[c] * (v(c) - exact[c]).powi(2)).sum::<f64>() / sw).sqrt();
                let mean = ((0..NUM_CLASSES).map(|c| w[c] * (v(c) - exact[c])).sum::<f64>() / sw).abs();
                (100.0 * rms, 100.0 * mean)
            };
            let exact_mean = 100.0 * (0..NUM_CLASSES).map(|c| w[c] * exact[c]).sum::<f64>() / sw;
            per.push(serde_json::json!({
                "seat": spot.players[i], "position": k, "exact_range_delta_pct": exact_mean,
                "checkdown": err(None), "kind_mean": err(kind.map(|t| &t[i])), "net": err(net.map(|t| &t[i])),
            }));
        }
        checked.push(serde_json::json!({"path": spot.path, "frequency": spot.frequency, "pot": spot.pot, "behind": behind,
            "flops": n_flops, "exploitability_pct": expl, "seconds": ts.elapsed().as_secs_f64(),
            "players": per, "columns": "(class RMS, |range mean|) error vs exact, % of the pot"}));
        eprintln!("{}", serde_json::to_string(checked.last().unwrap()).unwrap());
    }
    let out = serde_json::json!({
        "spot": name, "ante": "BB ante 1bb posted first, from the stack; blinds 0.5/1", "stacks_bb": stack, "players": players,
        "deals_per_round": deals, "rounds": 2, "net": std::env::var("THETA_LEAFNET3").unwrap_or_default(),
        "three_way_flop_share": {"kind_means": flop3(&off), "net": flop3(&on)},
        "moved_decisions": moved, "three_way_ends": checked,
        "exact_tree": "flop 33 %, turn and river check or all-in, raises all-in only, cap 2; 3 % pot or 40 iterations",
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
