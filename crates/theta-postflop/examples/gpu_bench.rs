//! CPU fast DCFR vs the Metal prototype (`--features gpu`, macOS) on the theta-check river and
//! turn spots: time per iteration and agreement (exploitability, EV) after the same iterations.
//!
//! `cargo run --release -p theta-postflop --features gpu --example gpu_bench -- [river|turn|both|flop] [iterations]`
//! (flop: Kh7d2c, one 75 % bet per street, no raises, cap 1)

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::gpu::GpuSolver;
use theta_postflop::range::Range;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn game(board: &str) -> Game {
    // River and turn: theta-check's river_srp / turn_srp. Flop: one 75 % bet per street, no raises
    // (small enough for the prototype's memory).
    let flop = board.len() == 6;
    let sizes = if flop {
        StreetSizes { bet: vec![75.0], raise: vec![], donk: None, allin: false }
    } else {
        StreetSizes { bet: vec![33.0, 75.0], raise: vec![], donk: None, allin: true }
    };
    let (stack, cap) = if flop { (3500.0, 1) } else { (2000.0, 2) };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: stack, cap, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = sizes.clone();
        }
    }
    Game::new(cfg, [&Range::parse(BB_DEF).unwrap(), &Range::parse(BTN_OPEN).unwrap()]).unwrap()
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let which = a.first().map(String::as_str).unwrap_or("both");
    let iters: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(100);
    for (name, board) in [("river", "Kh7d2c5s9h"), ("turn", "Kh7d2c5s"), ("flop", "Kh7d2c")] {
        if !(which == name || which == "both" && name != "flop") {
            continue;
        }
        let mut cpu = game(board);
        let t0 = Instant::now();
        for _ in 0..iters {
            cpu.iterate();
        }
        let tc = t0.elapsed().as_secs_f64();
        // The CPU game's results, then free it before the GPU run (memory).
        let (ec, vc) = (cpu.exploitability_fast().0 / 10.0, cpu.ev_fast());
        drop(cpu);
        let mut g = game(board);
        let t0 = Instant::now();
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        gpu.set_direct_terminals(std::env::var("GPU_DIRECT").is_ok_and(|v| v == "1"));
        gpu.set_threadgroup_terminals(std::env::var("GPU_SWEEP8").map_or(true, |v| v != "1"));
        let tb = t0.elapsed().as_secs_f64();
        gpu.iterate(1); // warm-up (shader pipelines, first touches)
        let t0 = Instant::now();
        gpu.iterate(iters - 1);
        let tg = t0.elapsed().as_secs_f64();
        gpu.write_back(&mut g);
        let bytes = gpu.bytes();
        drop(gpu);
        let (eg, vg) = (g.exploitability_fast().0 / 10.0, g.ev_fast());
        println!(
            "{name}: {iters} iterations; CPU {:.2} ms/iteration ({} threads); GPU {:.2} ms/iteration (build {:.0} ms, {} MB); \
             exploitability CPU {ec:.4} % pot, GPU {eg:.4} %; OOP EV CPU {:.3}, GPU {:.3}",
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
