//! The portable wgpu kernel (WGSL through wgpu's Metal backend) against theta's native Metal kernels on the same Mac,
//! the same games and the same iterations: results/gpu_wgpu_vs_metal_2026-12-20. One solver path per process, so
//! `/usr/bin/time -l` gives that path's peak memory and the first solve pays the device and shader compile.
//!
//! `cargo run --release -p theta-postflop --features gpu,gpu-wgpu --example wgpu_vs_metal -- SPOT ITERS PAYOFF STORAGE PATH`
//! SPOT: gpu_bench's river (river_srp), river_polar, river_big, river_wide, turn, flop (Kh7d2c, one 75 % bet per
//! street, no raises, cap 1: pf_perf's flop_small tree). PAYOFF: plain | icm | exact (exact bunching of two folded
//! players). STORAGE: f32 (DCFR with sums) | li (low_memory: DCFR+ last iterate, no sums) | compact (li with 8-bit
//! river rows). PATH: cpu (fast DCFR, rayon) | metal_sub (`gpu_subtree::SubtreeSolver`, shared buffers) | metal_bf
//! (`gpu::GpuSolver`, breadth-first) | wgpu (`gpu_wgpu::WgpuSolver`).
//! GPU paths: the solver is built twice (cold: device, compile, upload; warm: the compiled kernel cached), the first
//! iteration is timed alone, then ITERS - 1 iterations, then `sync_strategy_sums` (what the solve loop does after
//! every chunk of 10-50 iterations) five times, then `finish`. `BUILDS=1` builds once (for peak memory).
//! No ante: the spots start postflop with the dead money in the pot (1000 chips; river_polar 100).

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const ALL: &str = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

fn game(spot: &str, payoff: &str, storage: &str) -> Game {
    let board = match spot {
        "river_polar" => "KcQd7h4s2c",
        "turn" => "Kh7d2c5s",
        "flop" => "Kh7d2c",
        _ => "Kh7d2c5s9h",
    };
    let st = |bet: &[f64], raise: &[f64], allin: bool| StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin };
    let (sizes, stack, cap, pot, ranges) = match spot {
        "flop" => (st(&[75.0], &[], false), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        "river_polar" => (st(&[100.0], &[], true), 100.0, 2, 100.0, ["KK,65s", "QQ"]),
        "river_big" => (st(&[25.0, 33.0, 50.0, 75.0, 100.0, 150.0], &[50.0, 100.0], true), 2000.0, 3, 1000.0, [BB_DEF, BTN_OPEN]),
        "river_wide" => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [ALL, ALL]),
        _ => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [BB_DEF, BTN_OPEN]),
    };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, cap, ..Default::default() };
    for p in 0..2 {
        for s in 0..3 {
            cfg.sizes[p][s] = sizes.clone();
        }
    }
    let build = || Game::new(cfg.clone(), [&Range::parse(ranges[0]).unwrap(), &Range::parse(ranges[1]).unwrap()]).unwrap();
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
        "icm" => g.set_icm([pot + stack, pot + stack], &[2000.0], &[50.0, 30.0, 20.0]).unwrap(),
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

/// The GPU paths behind one interface.
enum Solver {
    Sub(theta_postflop::gpu_subtree::SubtreeSolver),
    Bf(theta_postflop::gpu::GpuSolver),
    Wgpu(theta_postflop::gpu_wgpu::WgpuSolver),
}

impl Solver {
    fn new(path: &str, g: &mut Game) -> Result<Solver, String> {
        Ok(match path {
            "metal_sub" => Solver::Sub(theta_postflop::gpu_subtree::SubtreeSolver::new(g)?),
            "metal_bf" => Solver::Bf(theta_postflop::gpu::GpuSolver::new(g)?),
            "wgpu" => Solver::Wgpu(theta_postflop::gpu_wgpu::WgpuSolver::new(g)?),
            _ => panic!("path: cpu, metal_sub, metal_bf or wgpu"),
        })
    }
    fn iterate(&mut self, n: u32) {
        match self {
            Solver::Sub(s) => s.iterate(n).unwrap(),
            Solver::Bf(s) => s.iterate(n).unwrap(),
            Solver::Wgpu(s) => s.iterate(n).unwrap(),
        }
    }
    fn sync(&self, g: &mut Game) {
        match self {
            Solver::Sub(s) => s.sync_strategy_sums(g),
            Solver::Bf(s) => s.sync_strategy_sums(g),
            Solver::Wgpu(s) => s.sync_strategy_sums(g).unwrap(),
        }
    }
    fn finish(self, g: &mut Game) {
        match self {
            Solver::Sub(s) => s.finish(g),
            Solver::Bf(s) => s.finish(g).unwrap(),
            Solver::Wgpu(s) => s.finish(g).unwrap(),
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Solver::Sub(s) => s.bytes(),
            Solver::Bf(s) => s.bytes(),
            Solver::Wgpu(s) => s.bytes(),
        }
    }
    fn units(&self) -> usize {
        match self {
            Solver::Sub(s) => s.units(),
            Solver::Bf(_) => 0,
            Solver::Wgpu(s) => s.units(),
        }
    }
}

fn js(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.6}")
    } else {
        "null".into()
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let spot = a.first().map(String::as_str).unwrap_or("river");
    let iters: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(100).max(2);
    let payoff = a.get(2).map(String::as_str).unwrap_or("plain");
    let storage = a.get(3).map(String::as_str).unwrap_or("f32");
    let path = a.get(4).map(String::as_str).unwrap_or("cpu");
    let gain = |g: &Game| g.exploitability_per_player().iter().sum::<f64>() / 2.0 / g.cfg.pot * 100.0;
    let t0 = Instant::now();
    let mut g = game(spot, payoff, storage);
    let tree_ms = 1e3 * t0.elapsed().as_secs_f64();
    let (mut cold, mut warm, mut first, mut per, mut sync, mut fin) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let (mut bytes, mut units) = (0usize, 0usize);
    let mut err = String::new();
    if path == "cpu" {
        let t0 = Instant::now();
        g.iterate();
        first = 1e3 * t0.elapsed().as_secs_f64();
        let t0 = Instant::now();
        for _ in 1..iters {
            g.iterate();
        }
        per = 1e3 * t0.elapsed().as_secs_f64() / (iters - 1) as f64;
    } else {
        let t0 = Instant::now();
        match Solver::new(path, &mut g) {
            Err(e) => err = e,
            Ok(s) => {
                cold = 1e3 * t0.elapsed().as_secs_f64();
                // `BUILDS=1`: one build only (the peak-memory runs: no dropped first solver's buffers in the peak).
                let mut s = if std::env::var("BUILDS").is_ok_and(|v| v == "1") {
                    s
                } else {
                    drop(s);
                    let t0 = Instant::now();
                    let s = Solver::new(path, &mut g).unwrap();
                    warm = 1e3 * t0.elapsed().as_secs_f64();
                    s
                };
                let t0 = Instant::now();
                s.iterate(1);
                first = 1e3 * t0.elapsed().as_secs_f64();
                let t0 = Instant::now();
                s.iterate(iters - 1);
                per = 1e3 * t0.elapsed().as_secs_f64() / (iters - 1) as f64;
                let mut v = vec![];
                for _ in 0..5 {
                    let t0 = Instant::now();
                    s.sync(&mut g);
                    v.push(1e3 * t0.elapsed().as_secs_f64());
                }
                v.sort_by(f64::total_cmp);
                sync = v[2];
                (bytes, units) = (s.bytes(), s.units());
                let t0 = Instant::now();
                s.finish(&mut g);
                fin = 1e3 * t0.elapsed().as_secs_f64();
            }
        }
    }
    let (e, v) = if err.is_empty() { (gain(&g), g.ev_fast()) } else { (f64::NAN, [f64::NAN; 2]) };
    println!(
        "RESULT {{\"spot\":\"{spot}\",\"payoff\":\"{payoff}\",\"storage\":\"{storage}\",\"path\":\"{path}\",\"iterations\":{iters},\
         \"threads\":{},\"tree_ms\":{},\"build_cold_ms\":{},\"build_warm_ms\":{},\"first_iter_ms\":{},\"ms_per_iter\":{},\
         \"sync_ms\":{},\"finish_ms\":{},\"gpu_kb\":{},\"units\":{units},\"gain_pct\":{},\"ev_oop\":{},\"ev_ip\":{},\"error\":\"{}\"}}",
        rayon::current_num_threads(),
        js(tree_ms),
        js(cold),
        js(warm),
        js(first),
        js(per),
        js(sync),
        js(fin),
        bytes >> 10,
        js(e),
        js(v[0]),
        js(v[1]),
        err.replace('"', "'").replace('\n', " ")
    );
}
