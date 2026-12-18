//! CPU fast DCFR vs the Metal prototype (`--features gpu`, macOS) on the theta-check river and
//! turn spots: time per iteration and agreement (exploitability, EV) after the same iterations.
//!
//! `cargo run --release -p theta-postflop --features gpu --example gpu_bench -- [river|turn|both|flop] [iterations] [plain|icm|exact] [f32|li|compact]`
//! (flop: Kh7d2c, one 75 % bet per street, no raises, cap 1; icm: 50/30/20 with a third stack of
//! 2000 chips; exact: exact bunching of two folded players (U8 and U7 opens of an 8-max 20bb table,
//! roughly). Storage: f32 (DCFR with strategy sums, the default), li (low_memory: f32 regrets, no sums, DCFR+ last
//! iterate), compact (li with 8-bit river regrets). `ONLY=cpu` or `ONLY=gpu` runs one side (for /usr/bin/time -l's
//! peak memory). `GPU_COPY=1`: the GPU gets copies of the regrets and sums instead of the game's own arenas.
//! No ante: the spots start postflop with the pot as given (1000 chips).

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::gpu::GpuSolver;
use theta_postflop::range::Range;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn game(board: &str, payoff: &str, storage: &str) -> Game {
    // River and turn: theta-check's river_srp / turn_srp. Flop: one 75 % bet per street, no raises
    // (small enough for the prototype's memory).
    let flop = board.len() == 6;
    let sizes = if flop {
        StreetSizes { bet: vec![75.0], raise: vec![], reraise: vec![], donk: None, allin: false }
    } else {
        StreetSizes { bet: vec![33.0, 75.0], raise: vec![], reraise: vec![], donk: None, allin: true }
    };
    let (stack, cap) = if flop { (3500.0, 1) } else { (2000.0, 2) };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: stack, cap, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = sizes.clone();
        }
    }
    let build = || Game::new(cfg.clone(), [&Range::parse(BB_DEF).unwrap(), &Range::parse(BTN_OPEN).unwrap()]).unwrap();
    let mut g = match storage {
        "li" => theta_postflop::tree::build_without_sums(build),
        "compact" => theta_postflop::tree::build_compact(build),
        _ => build(),
    };
    if storage != "f32" {
        use theta_postflop::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
    }
    match payoff {
        "icm" => g.set_icm([1000.0 + stack, 1000.0 + stack], &[2000.0], &[50.0, 30.0, 20.0]).unwrap(),
        "exact" => {
            use theta_postflop::bunching::{Bunching, BunchingMethod};
            let folds: Vec<Range> = ["22+,A2s+,K8s+,Q9s+,J9s+,T9s,98s,87s,76s,65s,A8o+,KTo+,QJo", "22+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,A9o+,KJo+"]
                .iter()
                .map(|r| Range::parse(r).unwrap())
                .collect();
            let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
            g.set_bunching(&b).unwrap();
        }
        _ => {}
    }
    g
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let which = a.first().map(String::as_str).unwrap_or("both");
    let iters: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(100);
    let payoff = a.get(2).map(String::as_str).unwrap_or("plain");
    let storage = a.get(3).map(String::as_str).unwrap_or("f32");
    assert!(["f32", "li", "compact"].contains(&storage), "storage: f32, li or compact");
    let only = std::env::var("ONLY").unwrap_or_default();
    for (name, board) in [("river", "Kh7d2c5s9h"), ("turn", "Kh7d2c5s"), ("flop", "Kh7d2c")] {
        if !(which == name || which == "both" && name != "flop") {
            continue;
        }
        let (mut tc, mut ec, mut vc) = (f64::NAN, f64::NAN, [f64::NAN; 2]);
        if only != "gpu" {
            let mut cpu = game(board, payoff, storage);
            let t0 = Instant::now();
            for _ in 0..iters {
                cpu.iterate();
            }
            tc = t0.elapsed().as_secs_f64();
            // The CPU game's results, then free it before the GPU run (memory).
            (ec, vc) = (cpu.exploitability_per_player().iter().sum::<f64>() / 2.0 / 10.0, cpu.ev_fast());
        }
        let (mut tg, mut tb, mut eg, mut vg, mut bytes) = (f64::NAN, f64::NAN, f64::NAN, [f64::NAN; 2], 0);
        if only != "cpu" {
            let mut g = game(board, payoff, storage);
            let t0 = Instant::now();
            let mut gpu = if std::env::var("GPU_COPY").is_ok_and(|v| v == "1") {
                GpuSolver::new_with_copies(&mut g).unwrap()
            } else {
                GpuSolver::new(&mut g).unwrap()
            };
            gpu.set_direct_terminals(std::env::var("GPU_DIRECT").is_ok_and(|v| v == "1"));
            gpu.set_threadgroup_terminals(std::env::var("GPU_SWEEP8").map_or(true, |v| v != "1"));
            tb = t0.elapsed().as_secs_f64();
            gpu.iterate(1); // warm-up (shader pipelines, first touches)
            let t0 = Instant::now();
            gpu.iterate(iters - 1);
            tg = t0.elapsed().as_secs_f64();
            bytes = gpu.bytes();
            gpu.finish(&mut g);
            (eg, vg) = (g.exploitability_per_player().iter().sum::<f64>() / 2.0 / 10.0, g.ev_fast());
        }
        println!(
            "{name} {payoff} {storage}: {iters} iterations; CPU {:.2} ms/iteration ({} threads); GPU {:.2} ms/iteration (build {:.0} ms, {} MB); \
             mean gain CPU {ec:.4} % pot, GPU {eg:.4} %; OOP EV CPU {:.4}, GPU {:.4}",
            1e3 * tc / iters as f64,
            rayon::current_num_threads(),
            1e3 * tg / (iters - 1) as f64,
            1e3 * tb,
            bytes >> 20,
            vc[0],
            vg[0]
        );
    }
}
