//! 3-player GPU through CubeCL (CUDA on NVIDIA, CubeCL's native Metal on a Mac, wgpu elsewhere) against the CPU per
//! tree class: seconds per iteration on the GPU, on every core and on one thread, the device's memory and (PROFILE=1)
//! the time per kernel kind. The spots are in gpu3_common, so backends compare
//! directly. results/gpu_3way_cubecl_2026-12-21/README.md.
//!
//!     cargo run --release -p theta-postflop --features gpu-cubecl[,gpu-cubecl-cuda] --example gpu3_cubecl_bench -- \
//!         CLASS [GPU_ITERS] [CPU_ITERS]
//!
//! CLASS: river | turn | flop | label (the leaf-net label tree: flop 33 %, turn and river check or all-in, all-in
//! raises, cap 2, 16-bit storage) | label_wide. Env: THETA_CUBECL_RUNTIME=cuda|wgpu, on a Mac metal (default: the solver's
//! order), CPU1=0 skips the one-thread timing, CPU=0 every CPU timing, THETA_GPU3_DF=0 the f32 terminal sums,
//! SOLVE=N whole solves instead: N iterations from a new game with set-up, write-back and the final exploitability
//! check, on the GPU and on every core, with both largest gains (the accuracy reached), TG=term,down,hand cube widths, PROFILE=1 per-kernel times (a sync around every launch: slower), BOARD=... another
//! board, PAYS=icm|pko|mtt a tournament payoff (gpu3_common), HASH=1 a hash of the state after the timed iterations.
//! Chip EV without PAYS, no ante (postflop; the dead money is in the pot).

use gpu3_common::game;
use std::time::Instant;
use theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl;

mod gpu3_common;

/// `n` iterations on each side from a new game to its measured exploitability: wall seconds and the accuracy reached.
fn whole_solves(class: &str, n: u32) {
    let client = || theta_postflop::gpu_cubecl::device().unwrap().0;
    let show = |name: &str, g: &theta_postflop::multiway::solver::Game, solve: f64, t: Instant| {
        let (ev, gain) = g.exploitability();
        let worst = gain.iter().cloned().fold(0.0, f64::max);
        println!("solve {name}: {n} iterations {solve:.2} s, with the CPU's exploitability check {:.2} s; EV {ev:.4?}, largest gain {worst:.4} chips", t.elapsed().as_secs_f64());
    };
    // Kernel compile and first touches, outside the timing (one device per process, its kernels are reused).
    let mut warm = game(class);
    theta_postflop::gpu_multiway_cubecl::solve_to(client(), &mut warm, 1).unwrap();
    drop(warm);
    let mut g = game(class);
    let t = Instant::now();
    let mut s = GpuMultiwayCubecl::new(client(), &g).unwrap();
    let setup = t.elapsed().as_secs_f64();
    s.iterate(n).unwrap();
    let ran = t.elapsed().as_secs_f64();
    s.write_back(&mut g).unwrap();
    let solve = t.elapsed().as_secs_f64();
    println!("solve gpu: set-up {setup:.2} s, iterations {:.2} s, write-back {:.2} s", ran - setup, solve - ran);
    show("gpu", &g, solve, t);
    drop(g);
    let mut c = game(class);
    let t = Instant::now();
    for _ in 0..n {
        c.iterate();
    }
    let cpu = t.elapsed().as_secs_f64();
    show(&format!("cpu ({} threads)", rayon::current_num_threads()), &c, cpu, t);
    println!("solve: gpu {:.2}x", cpu / solve);
}

/// `RACE=N`: N iterations from a new game, REPS times on each device in turn, as JSON: the first GPU solve of the process
/// (kernels compiled), then the medians with everything warm. Set-up and write-back are in the GPU's time.
fn race(class: &str, n: u32) {
    let client = || theta_postflop::gpu_cubecl::device().unwrap().0;
    let reps: usize = std::env::var("REPS").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    let gpu = || {
        let mut g = game(class);
        let t = Instant::now();
        let mut s = GpuMultiwayCubecl::new(client(), &g).unwrap();
        s.iterate(n).unwrap();
        s.write_back(&mut g).unwrap();
        (t.elapsed().as_secs_f64() * 1e3, g)
    };
    let first = gpu().0;
    let (mut a, mut b) = (vec![], vec![]);
    let mut last = None;
    for _ in 0..reps {
        let (ms, g) = gpu();
        a.push(ms);
        let mut c = game(class);
        let t = Instant::now();
        for _ in 0..n {
            c.iterate();
        }
        b.push(t.elapsed().as_secs_f64() * 1e3);
        last = Some((g, c));
    }
    let (g, c) = last.unwrap();
    let gain = |g: &theta_postflop::multiway::solver::Game| g.exploitability().1.iter().cloned().fold(0.0, f64::max);
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    let hands: Vec<usize> = g.ctx.hands.iter().map(|h| h.len()).collect();
    println!(
        "RACE {{\"class\":\"{class}\",\"hands\":{hands:?},\"decisions\":{},\"terminals\":{},\"iterations\":{n},\"threads\":{},\"gpu_first_ms\":{first:.2},\"gpu_ms\":[{:.3},{:.3},{:.3}],\"cpu_ms\":[{:.3},{:.3},{:.3}],\"speedup\":{:.3},\"gain_gpu\":{:.4},\"gain_cpu\":{:.4}}}",
        g.action_nodes, g.terminals, rayon::current_num_threads(), a[0], a[reps / 2], a[reps - 1], b[0], b[reps / 2], b[reps - 1], b[reps / 2] / a[reps / 2], gain(&g), gain(&c)
    );
}

/// The device's regrets and strategy sums, bit for bit (chip EV must not change with the tournament payoffs built).
fn state_hash(s: &mut GpuMultiwayCubecl, class: &str) -> u64 {
    use theta_postflop::gpu_multiway_plan as plan;
    let mut g = game(class);
    s.write_back(&mut g).unwrap();
    let p = plan::build(&g).unwrap();
    let mut r = vec![0f32; p.state_len as usize];
    let mut q = r.clone();
    plan::gather_state(&g, &p, &mut r, &mut q);
    r.iter().chain(&q).fold(0xcbf2_9ce4_8422_2325, |h, x| (h ^ x.to_bits() as u64).wrapping_mul(0x100_0000_01b3))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let class = args.get(1).map(String::as_str).unwrap_or("turn");
    let gpu_iters: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
    let cpu_iters: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3);
    let env = |k: &str| std::env::var(k).ok();
    if let Some(n) = env("RACE").and_then(|s| s.parse::<u32>().ok()) {
        return race(class, n);
    }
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
    if let Some(n) = env("SOLVE").and_then(|s| s.parse::<u32>().ok()) {
        return whole_solves(class, n);
    }
    let t0 = Instant::now();
    let mut s = GpuMultiwayCubecl::new(client, &g).unwrap();
    let setup = t0.elapsed().as_secs_f64();
    s.set_split(env("SPLIT").as_deref() != Some("0"));
    if env("WIDE").as_deref() == Some("0") {
        s.set_threadgroups(256, 128, 64);
    }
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
    println!("gpu: {:.6} s per iteration ({gpu_iters} iterations, double-float {})", gpu_s, s.is_df());
    // One iteration a call, as the solve loop steps (`gpu_multiway_plan::run`): what each call's wait and read add.
    let t = Instant::now();
    for _ in 0..gpu_iters {
        s.iterate(1).unwrap();
    }
    println!("gpu: {:.6} s per iteration, one iteration a call", t.elapsed().as_secs_f64() / gpu_iters as f64);
    if env("HASH").as_deref() == Some("1") {
        println!("state hash after {} iterations: {:016x}", 2 * gpu_iters + 1, state_hash(&mut s, class));
    }
    if env("PROFILE").as_deref() == Some("1") {
        let t = Instant::now();
        theta_postflop::gpu_multiway_plan::build(&g).unwrap();
        println!("set-up: {:.2} s of it the shared host plan", t.elapsed().as_secs_f64());
        s.set_profile(true);
        s.iterate(1).unwrap();
        let pr = s.profile().unwrap();
        let tot = pr.rm + pr.down + pr.term + pr.pairs + pr.up;
        println!(
            "gpu profile (1 iteration): rm {:.6} s, down {:.6} s, term {:.6} s, pairs {:.6} s, up {:.6} s; total {:.6} s in {} launches",
            pr.rm, pr.down, pr.term, pr.pairs, pr.up, tot, pr.dispatches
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
