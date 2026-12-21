//! 3-player GPU through CubeCL (CUDA on NVIDIA, wgpu elsewhere, CubeCL's native Metal on a Mac) against the CPU per
//! tree class: seconds per iteration on the GPU, on every core and on one thread, the device's memory and (PROFILE=1)
//! the time per kernel kind. The classes and spots are the Metal bench's (examples/gpu3_bench.rs), so the two compare
//! directly. results/gpu_3way_cubecl_2026-12-21/README.md.
//!
//!     cargo run --release -p theta-postflop --features gpu-cubecl[,gpu-cubecl-cuda] --example gpu3_cubecl_bench -- \
//!         CLASS [GPU_ITERS] [CPU_ITERS]
//!
//! CLASS: river | turn | flop | label (the leaf-net label tree: flop 33 %, turn and river check or all-in, all-in
//! raises, cap 2, 16-bit storage) | label_wide. Env: THETA_CUBECL_RUNTIME=cuda|wgpu|metal (default: the solver's
//! order), CPU1=0 skips the one-thread timing, CPU=0 every CPU timing, THETA_GPU3_DF=0 the f32 terminal sums,
//! TG=term,down,hand cube widths, PROFILE=1 per-kernel times (a sync around every launch: slower), BOARD=... another
//! board. Chip EV, no ante (postflop; the dead money is in the pot).

use std::sync::Arc;
use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{StreetMenu, TreeConfig, UNIT};

struct ChipEv;
impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn rnd(seed: u64) -> f32 {
    let mut x = seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x2545f4914f6cdd1d;
    for _ in 0..4 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// About `density` of the combos, weights in (0.2, 1].
fn range(seed: u64, density: f32) -> Vec<f32> {
    (0..1326u64).map(|c| if rnd(seed * 7919 + c) < density { 0.2 + 0.8 * rnd(seed * 104729 + c) } else { 0.0 }).collect()
}

fn menu(bet: &[f64], raise: &[f64], allin: bool) -> StreetMenu {
    StreetMenu { bet: bet.to_vec(), raise: raise.to_vec(), allin }
}

fn game(class: &str) -> Game {
    let board_env = std::env::var("BOARD").ok();
    let (board, pot, stacks, menus, cap, dens, compress): (&str, f64, [f64; 3], [StreetMenu; 3], u32, [f32; 3], bool) = match class {
        "river" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)], 2, [0.35, 0.25, 0.2], false),
        "turn" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[66.0], &[], true), menu(&[75.0], &[], true)], 2, [0.3, 0.2, 0.15], false),
        "flop" => ("Jc 7c 6d", 10.0, [50.0, 50.0, 50.0], [menu(&[50.0], &[], true), menu(&[75.0], &[], true), menu(&[], &[], true)], 1, [0.12, 0.1, 0.08], false),
        "label" => ("Jc 7c 6d", 10.0, [50.0, 50.0, 90.0], [menu(&[33.0], &[], true), menu(&[], &[], true), menu(&[], &[], true)], 2, [0.40, 0.25, 0.12], true),
        "label_wide" => ("Kd 8s 3h", 10.0, [60.0, 60.0, 60.0], [menu(&[33.0], &[], true), menu(&[], &[], true), menu(&[], &[], true)], 2, [0.5, 0.35, 0.2], true),
        _ => panic!("class: river | turn | flop | label | label_wide"),
    };
    let board = board_env.as_deref().unwrap_or(board);
    let u = |x: f64| (x * UNIT as f64).round() as i64;
    let st: Vec<i64> = stacks.iter().map(|&s| u(s)).collect();
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: u(pot),
        stacks: st.clone(),
        menus: vec![menus.clone(); 3],
        cap,
        allin_threshold: 0.0,
        caps: Default::default(),
        round_to: UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [true; 6],
    };
    let ranges: Vec<Vec<f32>> = (0..3).map(|p| range(p as u64 + 1, dens[p])).collect();
    let payoff = PayoffModel { value: Arc::new(ChipEv), seat: vec![0, 1, 2], behind: st, pot: u(pot), rake: None, baseline: stacks.to_vec() };
    Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 12 << 30, Some(compress)).unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let class = args.get(1).map(String::as_str).unwrap_or("turn");
    let gpu_iters: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
    let cpu_iters: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3);
    let env = |k: &str| std::env::var(k).ok();
    let g = game(class);
    let hands: Vec<usize> = g.ctx.hands.iter().map(|h| h.len()).collect();
    println!(
        "class {class}: hands {hands:?}, {} decisions, {} terminals, CPU state {} MB ({})",
        g.action_nodes,
        g.terminals,
        g.memory_bytes >> 20,
        if g.packed { "16-bit" } else { "f32" }
    );
    let (client, info) = theta_postflop::gpu_cubecl::device().expect("a CubeCL device");
    println!("device: {}", info.text());
    let t0 = Instant::now();
    let mut s = GpuMultiwayCubecl::new(client, &g).unwrap();
    let setup = t0.elapsed().as_secs_f64();
    if let Some(tg) = env("TG") {
        let v: Vec<usize> = tg.split(',').map(|x| x.parse().unwrap()).collect();
        s.set_threadgroups(v[0], v[1], v[2]);
    }
    let p = s.plan();
    println!(
        "gpu: set-up {setup:.2} s, {} MB of buffers ({} nodes, {} depths, {} terminal tables in flight)",
        s.bytes() >> 20,
        p.nodes,
        p.levels.len(),
        s.slots()
    );
    s.iterate(1).unwrap(); // warm-up (kernel compile, first touches)
    let t = Instant::now();
    s.iterate(gpu_iters).unwrap();
    let gpu_s = t.elapsed().as_secs_f64() / gpu_iters as f64;
    println!("gpu: {:.4} s per iteration ({gpu_iters} iterations, double-float {})", gpu_s, s.is_df());
    if env("PROFILE").as_deref() == Some("1") {
        s.set_profile(true);
        s.iterate(1).unwrap();
        let pr = s.profile().unwrap();
        let tot = pr.rm + pr.down + pr.term + pr.up;
        println!(
            "gpu profile (1 iteration): rm {:.4} s, down {:.4} s, term {:.4} s, up {:.4} s; total {:.4} s in {} launches",
            pr.rm, pr.down, pr.term, pr.up, tot, pr.dispatches
        );
        s.set_profile(false);
    }
    let t = Instant::now();
    let norm: Vec<Vec<f64>> = (0..3).map(|q| g.norm(q)).collect();
    let (_, gain) = s.exploitability(&g, &norm).unwrap();
    println!("gpu: exploitability check {:.3} s (largest gain {:.4} chips)", t.elapsed().as_secs_f64(), gain.iter().cloned().fold(0.0, f64::max));
    if env("CPU").as_deref() == Some("0") {
        return;
    }
    let mut c = game(class);
    let t = Instant::now();
    for _ in 0..cpu_iters {
        c.iterate();
    }
    let all_s = t.elapsed().as_secs_f64() / cpu_iters as f64;
    println!("cpu ({} threads): {:.4} s per iteration; gpu {:.2}x", rayon::current_num_threads(), all_s, all_s / gpu_s);
    if env("CPU1").as_deref() == Some("0") {
        return;
    }
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let mut c1 = game(class);
    let it1 = cpu_iters.clamp(1, 2);
    let one_s = pool.install(|| {
        let t = Instant::now();
        for _ in 0..it1 {
            c1.iterate();
        }
        t.elapsed().as_secs_f64() / it1 as f64
    });
    println!("cpu (1 thread): {:.4} s per iteration; gpu {:.2}x", one_s, one_s / gpu_s);
}
