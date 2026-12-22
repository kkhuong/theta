//! CPU fast DCFR vs the portable wgpu subtree kernel (`--features gpu-wgpu`: Vulkan on Linux, DX12 on Windows, Metal
//! on macOS) on gpu_bench's spots: time per iteration (median of REPEATS runs per side) and agreement (exploitability,
//! EV) after the same iterations. The real-GPU measurement plan of results/gpu_xplat_2026-12-19/README.md; run on a
//! rented GPU by scripts/gpu-cloud/bench_gpu.sh.
//!
//! `cargo run --release -p theta-postflop --features gpu-wgpu --example wgpu_bench -- SPOT [iterations] [plain|icm] [f32|li]`
//! Spots (the same games as gpu_bench): river (theta-check's river_srp: Kh7d2c5s9h, BB defend vs BTN open, stack
//! 2000, bets 33 / 75 % + all-in, cap 2), river_polar (KcQd7h4s2c, KK,65s vs QQ, pot 100, stack 100, bet 100 % +
//! all-in), river_big (river_srp's board and ranges, bets 25 / 33 / 50 / 75 / 100 / 150 % + all-in, raises 50 / 100 %
//! + all-in, cap 3), river_wide (river_srp with every hand for both players, 1081 combos each), turn (Kh7d2c5s,
//! river_srp's tree), flop (Kh7d2c, river_srp's ranges, one 75 % bet per street, no raises, cap 1, stack 3500: the
//! small flop of pf_perf and gpu_bench). icm: 50/30/20 with a third stack of 2000 chips. Storage: f32 (DCFR with strategy sums), li
//! (low_memory: f32 regrets, no sums, DCFR+ last iterate).
//! Environment: `REPEATS` (3), `ONLY=cpu|gpu`, `THETA_GPU_SUBTREE_NB=1` (one set of sweep rows instead of two: the
//! A/B), `THETA_WGPU_CHECKED=1` (wgpu's bounds-checked shader: the A/B), `THETA_GPU_ADAPTER`, `WGPU_BACKEND`; rayon's
//! `RAYON_NUM_THREADS` for the CPU side. The GPU side also times `sync_strategy_sums` (median of 5, what the solve loop
//! calls between chunks) and reports the process's peak RSS at the end.
//! Output: a human line, then one `RESULT {json}` line per spot for scripts.
//! No ante: the spots start postflop with the dead money in the pot as given (1000 chips; river_polar 100).

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::gpu_wgpu::{adapter_info, WgpuSolver};
use theta_postflop::range::Range;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const ALL: &str = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

fn game(spot: &str, board: &str, payoff: &str, storage: &str) -> Game {
    let st = |bet: &[f64], raise: &[f64], allin: bool| StreetSizes {
        bet: bet.to_vec(),
        raise: raise.to_vec(),
        reraise: vec![],
        donk: None,
        allin,
    };
    let (sizes, stack, cap, pot, ranges) = match spot {
        "river_polar" => (st(&[100.0], &[], true), 100.0, 2, 100.0, ["KK,65s", "QQ"]),
        "river_big" => (
            st(
                &[25.0, 33.0, 50.0, 75.0, 100.0, 150.0],
                &[50.0, 100.0],
                true,
            ),
            2000.0,
            3,
            1000.0,
            [BB_DEF, BTN_OPEN],
        ),
        "river_wide" => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [ALL, ALL]),
        "flop" => (st(&[75.0], &[], false), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        _ => (
            st(&[33.0, 75.0], &[], true),
            2000.0,
            2,
            1000.0,
            [BB_DEF, BTN_OPEN],
        ),
    };
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot,
        eff_stack: stack,
        cap,
        ..Default::default()
    };
    for p in 0..2 {
        for s in 0..3 {
            cfg.sizes[p][s] = sizes.clone();
        }
    }
    let build = || {
        Game::new(
            cfg.clone(),
            [
                &Range::parse(ranges[0]).unwrap(),
                &Range::parse(ranges[1]).unwrap(),
            ],
        )
        .unwrap()
    };
    let mut g = if storage == "li" {
        theta_postflop::tree::build_without_sums(build)
    } else {
        build()
    };
    if storage == "li" {
        use theta_postflop::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions {
            variant: CfrVariant::DcfrPlus,
            prune: None,
            last_iterate: true,
        });
    }
    if payoff == "icm" {
        g.set_icm([pot + stack, pot + stack], &[2000.0], &[50.0, 30.0, 20.0])
            .unwrap();
    }
    g
}

fn median(mut v: Vec<f64>) -> f64 {
    v.retain(|x| x.is_finite());
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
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
    let name = a.first().map(String::as_str).unwrap_or("river");
    let iters: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(100).max(2);
    let payoff = a.get(2).map(String::as_str).unwrap_or("plain");
    let storage = a.get(3).map(String::as_str).unwrap_or("f32");
    assert!(["plain", "icm"].contains(&payoff), "payoff: plain or icm");
    assert!(["f32", "li"].contains(&storage), "storage: f32 or li");
    let board = match name {
        "river_polar" => "KcQd7h4s2c",
        "turn" => "Kh7d2c5s",
        "flop" => "Kh7d2c",
        "river" | "river_srp" | "river_big" | "river_wide" => "Kh7d2c5s9h",
        _ => panic!("spot: river, river_polar, river_big, river_wide, turn or flop"),
    };
    let repeats: usize = std::env::var("REPEATS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(3)
        .max(1);
    let only = std::env::var("ONLY").unwrap_or_default();
    let info = adapter_info();
    if let Some(i) = &info {
        eprintln!(
            "adapter: {} ({:?}, {:?}), driver {} {}",
            i.name, i.backend, i.device_type, i.driver, i.driver_info
        );
    }
    // Mean gain in % of the pot.
    let gain =
        |g: &Game| g.exploitability_per_player().iter().sum::<f64>() / 2.0 / g.cfg.pot * 100.0;
    let (mut tc, mut tg, mut tb) = (vec![], vec![], vec![]);
    let (mut ec, mut vc, mut eg, mut vg) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let (mut units, mut threads, mut sets, mut bytes) = (0, 0, 0, 0);
    let (mut ts, mut checked) = (vec![], false);
    let mut err = String::new();
    for _ in 0..repeats {
        if only != "gpu" {
            let mut cpu = game(name, board, payoff, storage);
            let t0 = Instant::now();
            for _ in 0..iters {
                cpu.iterate();
            }
            tc.push(1e3 * t0.elapsed().as_secs_f64() / iters as f64);
            (ec, vc) = (gain(&cpu), cpu.ev_fast()[0]);
        }
        if only != "cpu" {
            let mut g = game(name, board, payoff, storage);
            let t0 = Instant::now();
            match WgpuSolver::new(&mut g) {
                Ok(mut gpu) => {
                    tb.push(1e3 * t0.elapsed().as_secs_f64());
                    gpu.iterate(1).unwrap(); // warm-up (pipeline, first touches)
                    let t0 = Instant::now();
                    gpu.iterate(iters - 1).unwrap();
                    tg.push(1e3 * t0.elapsed().as_secs_f64() / (iters - 1) as f64);
                    for _ in 0..5 {
                        let t0 = Instant::now();
                        gpu.sync_strategy_sums(&mut g).unwrap();
                        ts.push(1e3 * t0.elapsed().as_secs_f64());
                    }
                    (units, threads, sets, bytes) =
                        (gpu.units(), gpu.threads(), gpu.sweep_sets(), gpu.bytes());
                    checked = gpu.bounds_checked();
                    gpu.finish(&mut g).unwrap();
                    (eg, vg) = (gain(&g), g.ev_fast()[0]);
                }
                Err(e) => {
                    err = e;
                    break;
                }
            }
        }
    }
    let (mc, mg, mb, msync) = (median(tc.clone()), median(tg.clone()), median(tb.clone()), median(ts.clone()));
    let peak_mb = theta_runtime::os::peak_rss_bytes().map_or(f64::NAN, |b| b as f64 / 1048576.0);
    let speedup = mc / mg;
    println!(
        "{name} {payoff} {storage}: {iters} iterations x {repeats}; CPU {mc:.4} ms/iteration ({} threads); wgpu {mg:.4} ms/iteration \
         (build {mb:.0} ms, {} KB, {units} units, {threads} threads, {sets} sweep sets); CPU/GPU {speedup:.2}x; mean gain CPU {ec:.4} % pot, \
         GPU {eg:.4} %; OOP EV CPU {vc:.4}, GPU {vg:.4}{}",
        rayon::current_num_threads(),
        bytes >> 10,
        if err.is_empty() { String::new() } else { format!("; GPU refused: {err}") }
    );
    let list = |v: &[f64]| {
        v.iter()
            .map(|x| format!("{x:.6}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    println!(
        "RESULT {{\"spot\":\"{name}\",\"payoff\":\"{payoff}\",\"storage\":\"{storage}\",\"iterations\":{iters},\"repeats\":{repeats},\
         \"cpu_threads\":{},\"cpu_ms_per_iter\":{},\"gpu_ms_per_iter\":{},\"gpu_build_ms\":{},\"cpu_over_gpu\":{},\
         \"cpu_samples\":[{}],\"gpu_samples\":[{}],\"units\":{units},\"threads\":{threads},\"sweep_sets\":{sets},\"gpu_kb\":{},\"gpu_sync_ms\":{},\"bounds_checked\":{checked},\"peak_rss_mb\":{},\
         \"gain_cpu_pct\":{},\"gain_gpu_pct\":{},\"oop_ev_cpu\":{},\"oop_ev_gpu\":{},\"adapter\":\"{}\",\"error\":\"{}\"}}",
        rayon::current_num_threads(),
        js(mc),
        js(mg),
        js(mb),
        js(speedup),
        list(&tc),
        list(&tg),
        bytes >> 10,
        js(msync),
        js(peak_mb),
        js(ec),
        js(eg),
        js(vc),
        js(vg),
        info.as_ref().map(|i| i.name.replace('"', "'")).unwrap_or_default(),
        err.replace('"', "'").replace('\n', " ")
    );
}
