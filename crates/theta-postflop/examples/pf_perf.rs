//! Postflop engine benchmark of stream W29 ("pf-perf", results/pf_perf_2026-12-15): solves one of
//! theta-check's spots exactly as theta-check's theta side does (isomorphic build, f32 storage,
//! DCFR, exploitability every 10 iterations, stop at 0.3 % of the pot), prints one JSON line, and
//! writes a fingerprint (root strategy, both players' per-hand EVs) for agreement checks between
//! engine versions.
//!
//!   cargo run --release -p theta-postflop --example pf_perf -- SPOT [FINGERPRINT_FILE]
//!   cargo run --release -p theta-postflop --example pf_perf -- save SPOT FILE   # save + load timing
//!
//! SPOT: flop_srp20 (the K72r benchmark), turn_srp, river_srp, river_polar, flop_small.
//! `PF_PERF_ITERS=N` runs exactly N iterations instead (no early stop); `PF_PERF_COMPRESS=1`
//! 16-bit storage; `PF_PERF_STORAGE=li` DCFR+ last iterate without strategy sums (`low_memory`), `compact` the same
//! with 8-bit river regrets (`tree::build_compact`; results/speed_pass_2026-12-17), its memory levers with
//! `PF_PERF_LEVERS=trim|share|on` (results/compact_river_2026-12-19).

use std::io::Write;
use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::{average, BuildOptions};
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn spot(name: &str) -> (TreeConfig, Range, Range) {
    let (board, pot, stack, bets): (&str, f64, f64, &[f64]) = match name {
        "river_srp" => ("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0]),
        "river_polar" => ("KcQd7h4s2c", 100.0, 100.0, &[100.0]),
        "turn_srp" => ("Kh7d2c5s", 1000.0, 2000.0, &[33.0, 75.0]),
        "flop_srp20" => ("Kh7d2c", 1000.0, 3500.0, &[33.0, 75.0]),
        "flop_small" => ("Kh7d2c", 1000.0, 3500.0, &[75.0]),
        _ => panic!("unknown spot {name}"),
    };
    let allin = name != "river_polar";
    let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot,
        eff_stack: stack,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        runout: Default::default(),
    };
    let (o, i) = if name == "river_polar" { ("KK,65s", "QQ") } else { (BB_DEF, BTN_OPEN) };
    (cfg, Range::parse(o).unwrap(), Range::parse(i).unwrap())
}

fn build(name: &str) -> Game {
    let (cfg, o, i) = spot(name);
    let compressed = std::env::var("PF_PERF_COMPRESS").is_ok_and(|v| v == "1");
    let make = || Game::with_options(cfg, [&o, &i], BuildOptions { compressed, isomorphic: true }).unwrap();
    let li = theta_postflop::kernel::KernelOptions { variant: theta_postflop::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };
    match std::env::var("PF_PERF_STORAGE").as_deref() {
        Ok("li") => {
            let mut g = theta_postflop::tree::build_without_sums(make);
            g.set_kernel_options(li);
            g
        }
        Ok("compact") => {
            // PF_PERF_LEVERS: the compact storage's memory levers (off, trim, share, on; default off).
            let levers = std::env::var("PF_PERF_LEVERS").ok().and_then(|v| theta_postflop::tree::CompactLevers::parse(&v)).unwrap_or_default();
            let mut g = theta_postflop::tree::build_compact_with(levers, make);
            g.set_kernel_options(li);
            g
        }
        _ => make(),
    }
}

/// theta-check's loop: (iterations, exploitability in chips).
fn solve(g: &mut Game) -> (u32, f64) {
    let fixed: Option<u32> = std::env::var("PF_PERF_ITERS").ok().map(|v| v.parse().unwrap());
    let target = 0.003 * g.cfg.pot;
    let mut it = 0;
    let mut expl;
    loop {
        g.iterate();
        it += 1;
        match fixed {
            Some(n) => {
                if it >= n {
                    expl = g.exploitability_fast().0;
                    break;
                }
            }
            None => {
                if it % 10 == 0 || it == 3000 {
                    expl = g.exploitability_fast().0;
                    if expl <= target || it >= 3000 {
                        break;
                    }
                }
            }
        }
    }
    (it, expl)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("save") {
        return save_bench(&args[1], &args[2]);
    }
    let name = args.first().expect("spot").clone();
    let t0 = Instant::now();
    let mut g = build(&name);
    let build_s = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    let (it, expl) = solve(&mut g);
    let solve_s = t1.elapsed().as_secs_f64();
    let total_s = t0.elapsed().as_secs_f64();
    let ev = g.ev_fast();
    let pot = g.cfg.pot;
    // 16-bit storage: read back as f32 (the compact storage's readers decode in place: `ActionNode::sums`).
    if !g.is_compact() {
        g.set_compression(false);
    }
    let mut root = vec![];
    let mut root_strat = vec![];
    if let Node::Action(a) = &g.root {
        let sums = a.sums().into_owned();
        let n = g.t.hands[a.player].len();
        root_strat = average(&sums, a.actions.len(), n);
        let w = &g.t.weights[a.player];
        let tw: f64 = w.iter().map(|&x| x as f64).sum();
        for k in 0..a.actions.len() {
            root.push((0..n).map(|h| root_strat[k * n + h] as f64 * w[h] as f64).sum::<f64>() / tw);
        }
    }
    let hev = [g.hand_evs_fast(0), g.hand_evs_fast(1)];
    if let Some(path) = args.get(1) {
        let mut f = std::fs::File::create(path).unwrap();
        writeln!(f, "spot {name} iterations {it} exploitability {expl:.9e} ev {:.9e} {:.9e}", ev[0], ev[1]).unwrap();
        writeln!(f, "root_strategy {}", root_strat.iter().map(|x| format!("{x:.9e}")).collect::<Vec<_>>().join(" ")).unwrap();
        for p in 0..2 {
            writeln!(f, "hand_ev{p} {}", hev[p].iter().map(|x| format!("{x:.9e}")).collect::<Vec<_>>().join(" ")).unwrap();
        }
    }
    println!(
        "{{\"spot\":\"{name}\",\"build_s\":{build_s:.3},\"solve_s\":{solve_s:.3},\"total_s\":{total_s:.3},\"iterations\":{it},\"exploitability_pct\":{:.5},\"oop_ev_pct\":{:.5},\"storage_mb\":{},\"root\":{:?}}}",
        100.0 * expl / pot,
        100.0 * ev[0] / pot,
        g.storage_bytes() >> 20,
        root.iter().map(|x| (x * 1e4).round() / 1e4).collect::<Vec<_>>()
    );
}

/// Solve SPOT for a fixed 100 iterations, then time `save::save` to FILE and `save::install` into a
/// fresh game, and check the loaded game's values.
fn save_bench(name: &str, file: &str) {
    let mut g = build(name);
    for _ in 0..100 {
        g.iterate();
    }
    let before = g.exploitability_fast().0;
    let settings = format!("{{\"bench\":\"{name}\"}}");
    let t0 = Instant::now();
    let f = std::fs::File::create(file).unwrap();
    theta_postflop::save::save(&g, &settings, std::io::BufWriter::new(f), Default::default()).unwrap();
    let save_s = t0.elapsed().as_secs_f64();
    let bytes = std::fs::metadata(file).unwrap().len();
    drop(g);
    let t1 = Instant::now();
    let mut h = build(name);
    let build_s = t1.elapsed().as_secs_f64();
    let t2 = Instant::now();
    let mut r = std::io::BufReader::new(std::fs::File::open(file).unwrap());
    theta_postflop::save::install(&mut h, &mut r).unwrap();
    let load_s = t2.elapsed().as_secs_f64();
    let after = h.exploitability_fast().0;
    assert_eq!(before.to_bits(), after.to_bits(), "a loaded game must give the same exploitability");
    println!(
        "{{\"spot\":\"{name}\",\"save_s\":{save_s:.3},\"bytes\":{bytes},\"build_s\":{build_s:.3},\"load_s\":{load_s:.3},\"exploitability\":{after:.6}}}"
    );
}
