//! 3-player GPU through CubeCL (CUDA on NVIDIA, wgpu elsewhere, CubeCL's native Metal on a Mac) against the CPU per
//! tree class: seconds per iteration on the GPU, on every core and on one thread, the device's memory and (PROFILE=1)
//! the time per kernel kind. The spots are in gpu3_common, so backends compare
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

use gpu3_common::game;
use std::time::Instant;
use theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl;

mod gpu3_common;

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
        let t = Instant::now();
        theta_postflop::gpu_multiway_plan::build(&g).unwrap();
        println!("set-up: {:.2} s of it the shared host plan", t.elapsed().as_secs_f64());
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
