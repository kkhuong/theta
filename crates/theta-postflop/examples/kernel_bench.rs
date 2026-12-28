//! Time and iterations to 0.5 % and 0.3 % of the pot (others: `THETA_KB_TARGETS=a,b`) for the fast kernel's options
//! (CFR variants, pruning) on theta-check's spots. Iteration counts are deterministic; times are medians of the
//! interleaved repeats (iterating only: the exploitability checks, every 5 iterations, are not counted).
//!
//!   cargo run --release -p theta-postflop --example kernel_bench -- SPOT CONFIGS [REPEATS]
//!
//! SPOT: river_srp, turn_srp, flop_small, flop_twotone, flop_mono, or KIND:BOARD on any board: flop (one 75 % bet, 3.5
//! pots behind), short (the same, one pot behind), full (33 and 75 % bets), turn and river (33 and 75 %, 2 pots behind),
//! e.g. `flop:9h6d2c`. CONFIGS: comma-separated
//! `variant[/prune[:rN][:tX][:wN][:u0]]` (u0: unreached hands count), e.g. `dcfr,dcfr/prune,pcfr+,dcfr/prune:r20:t0.5`.
//! `THETA_KB_COMPRESS=1`: 16-bit storage.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions, Pruning};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn spot(name: &str) -> (TreeConfig, u32) {
    let (board, stack, bets, max): (&str, f64, &[f64], u32) = match name {
        "river_srp" => ("Kh7d2c5s9h", 2000.0, &[33.0, 75.0], 1000),
        "river_polar" => ("KcQd7h4s2c", 100.0, &[100.0], 4000),
        "turn_srp" => ("Kh7d2c5s", 2000.0, &[33.0, 75.0], 1000),
        "flop_srp20" => ("Kh7d2c", 3500.0, &[33.0, 75.0], 600),
        "flop_small" => ("Kh7d2c", 3500.0, &[75.0], 600),
        "flop_twotone" => ("Ks7s2h", 3500.0, &[75.0], 600),
        "flop_mono" => ("Ks7s2s", 3500.0, &[75.0], 600),
        _ => match name.split_once(':') {
            Some(("flop", b)) => (b, 3500.0, &[75.0], 600),
            Some(("short", b)) => (b, 1000.0, &[75.0], 600),
            Some(("full", b)) => (b, 3500.0, &[33.0, 75.0], 600),
            Some(("turn" | "river", b)) => (b, 2000.0, &[33.0, 75.0], 1000),
            _ => panic!("unknown spot {name}"),
        },
    };
    let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: if name == "river_polar" { 100.0 } else { 1000.0 },
        eff_stack: stack,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    (cfg, max)
}

fn parse(c: &str) -> KernelOptions {
    let mut parts = c.split('/');
    let variant = CfrVariant::parse(parts.next().unwrap()).unwrap();
    let prune = parts.next().map(|p| {
        let mut pr = Pruning::default();
        for o in p.split(':').skip(1) {
            let (k, v) = o.split_at(1);
            match k {
                "r" => pr.revisit = v.parse().unwrap(),
                "t" => pr.threshold = v.parse().unwrap(),
                "w" => pr.warmup = v.parse().unwrap(),
                "u" => pr.unreached = v == "1",
                _ => panic!("prune option {o}"),
            }
        }
        pr
    });
    KernelOptions { variant, prune, last_iterate: false }
}

/// (iterations, iterate seconds) at the first check at or below each of `targets()`, pruned share.
fn run(name: &str, opts: KernelOptions) -> ([(u32, f64); 2], f64, f64, f64) {
    let (cfg, max) = spot(name);
    let (o, i) = if name == "river_polar" {
        (Range::parse("KK,65s").unwrap(), Range::parse("QQ").unwrap())
    } else {
        (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap())
    };
    let compressed = std::env::var("THETA_KB_COMPRESS").is_ok_and(|v| v == "1");
    let mut g = Game::with_options(cfg, [&o, &i], BuildOptions { compressed, isomorphic: true }).unwrap();
    g.set_kernel_options(opts);
    // (`linear/prune` too, which a solve does not run: `KernelOptions::as_run`.)
    if let Some(p) = opts.prune {
        g.prune_all_the_same(p);
    }
    let mut secs = 0.0;
    let mut hit = [(0u32, f64::NAN); 2];
    let (mut dec, mut pr, mut term) = (0u64, 0u64, 0u64);
    let mut e = f64::MAX;
    while g.iteration < max {
        let t0 = Instant::now();
        for _ in 0..5 {
            g.iterate();
        }
        secs += t0.elapsed().as_secs_f64();
        let s = g.kernel_stats();
        dec += s.decisions;
        pr += s.pruned;
        term += s.terminals;
        e = 100.0 * g.exploitability_fast().0 / g.cfg.pot;
        for (j, target) in targets().into_iter().enumerate() {
            if e <= target && hit[j].0 == 0 {
                hit[j] = (g.iteration, secs);
            }
        }
        if hit[1].0 > 0 {
            break;
        }
    }
    (hit, e, if dec > 0 { pr as f64 / dec as f64 } else { 0.0 }, term as f64 / g.iteration as f64)
}

/// `THETA_KB_TARGETS=a,b` (% pot), default 0.5,0.3.
fn targets() -> [f64; 2] {
    let v: Vec<f64> = std::env::var("THETA_KB_TARGETS").map_or(vec![0.5, 0.3], |s| s.split(',').map(|x| x.parse().unwrap()).collect());
    [v[0], v[1]]
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = &args[0];
    let configs: Vec<&str> = args[1].split(',').collect();
    let reps: usize = args.get(2).map_or(1, |r| r.parse().unwrap());
    let mut times = vec![[vec![], vec![]]; configs.len()];
    let mut iters = vec![[0u32; 2]; configs.len()];
    let mut share = vec![0.0; configs.len()];
    let mut terms = vec![0.0; configs.len()];
    let load = || std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    eprintln!("load at start {}", load());
    // Warm-up (page cache, thread pool, allocator), not counted.
    let _ = run(name, parse(configs[0]));
    for rep in 0..reps {
        // Rotate the order every repeat.
        for k in 0..configs.len() {
            let ci = (k + rep) % configs.len();
            let c = &configs[ci];
            let (hit, e, sh, tpi) = run(name, parse(c));
            terms[ci] = tpi;
            for j in 0..2 {
                iters[ci][j] = hit[j].0;
                times[ci][j].push(hit[j].1);
            }
            share[ci] = sh;
            let [a, b] = targets();
            eprintln!("{name} {c}: {a}% at {} it {:.2}s, {b}% at {} it {:.2}s (last {e:.3}%), pruned {:.1}% of traverser actions, {tpi:.0} terminal sweeps per iteration", hit[0].0, hit[0].1, hit[1].0, hit[1].1, 100.0 * sh);
        }
    }
    eprintln!("load at end {}", load());
    let [a, b] = targets();
    println!("spot\tconfig\tit_{a}\ts_{a}\tit_{b}\ts_{b}\tpruned_share\tterminals_per_it\treps");
    for (ci, c) in configs.iter().enumerate() {
        let m: Vec<f64> = (0..2).map(|j| median(&mut times[ci][j].clone())).collect();
        println!("{name}\t{c}\t{}\t{:.4}\t{}\t{:.4}\t{:.3}\t{:.0}\t{reps}", iters[ci][0], m[0], iters[ci][1], m[1], share[ci], terms[ci]);
    }
}
