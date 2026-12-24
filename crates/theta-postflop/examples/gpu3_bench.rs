//! 3-player GPU (Metal) against the CPU per tree class: seconds per iteration on the GPU, on every core and on one
//! thread, the GPU's memory and (PROFILE=1) the GPU time per kernel kind. results/gpu_3way_2026-12-21/README.md.
//!
//!     cargo run --release -p theta-postflop --features gpu --example gpu3_bench -- CLASS [GPU_ITERS] [CPU_ITERS]
//!
//! CLASS: river | river_growing (the second opponent's range the larger) | turn | flop | label (the leaf-net label tree: flop 33 %, turn and river check or all-in, all-in
//! raises, cap 2, 16-bit storage, ~1,000 hands over three players) | label_wide (~1,400 hands). Env: CPU1=0 skips the
//! one-thread timing, CPU=0 every CPU timing, THETA_GPU3_DF=0 the f32 terminal sums, TG=term,down,hand threadgroup
//! widths, PROFILE=1 per-kernel GPU times (a command buffer per dispatch: slower), BOARD=... another board,
//! WHOLE=ITERS:EVERY one whole GPU solve instead (set-up, iterations, a check every EVERY, write-back, the CPU's final
//! evaluation).

mod gpu3_common;

use gpu3_common::game;
use std::time::Instant;
use theta_postflop::gpu_multiway::GpuMultiway;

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
    if let Some(w) = env("WHOLE") {
        let (iters, every) = w.split_once(':').map(|(a, b)| (a.parse::<u32>().unwrap(), b.parse::<u32>().unwrap())).unwrap();
        let mut g = g;
        let t = Instant::now();
        let (backend, mut s) = theta_postflop::gpu_multiway_route::start(&g).unwrap();
        let setup = t.elapsed().as_secs_f64();
        let norm: Vec<Vec<f64>> = (0..3).map(|q| g.norm(q)).collect();
        let mut gain = vec![];
        for _ in 0..iters / every {
            s.iterate(every).unwrap();
            gain = s.exploitability(&g, &norm).unwrap().1;
        }
        s.write_back(&mut g).unwrap();
        drop(s);
        let solved = t.elapsed().as_secs_f64();
        let cpu = g.exploitability().1.iter().cloned().fold(0.0, f64::max);
        let whole = t.elapsed().as_secs_f64();
        println!(
            "whole {class} {backend}: {whole:.3} s ({iters} iterations, a check every {every}, set-up {setup:.3} s, the CPU's final evaluation {:.3} s), largest gain {:.4} chips (CPU {cpu:.4})",
            whole - solved,
            gain.iter().cloned().fold(0.0, f64::max)
        );
        return;
    }
    // GPU.
    let t0 = Instant::now();
    let mut s = GpuMultiway::new(&g).unwrap();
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
    let mut live = [0usize; 4];
    for i in p.term.iter().flat_map(|&(a, b)| a..b) {
        live[g.ctx.folded[p.tpay[i as usize] as usize].iter().filter(|f| !**f).count()] += 1;
    }
    println!("gpu: terminals with 1 / 2 / 3 hands live: {} / {} / {}; {} MB of strength ranks", live[1], live[2], live[3], p.rank.len() >> 19);
    s.iterate(1).unwrap(); // warm-up (shader compile, first touches)
    let t = Instant::now();
    s.iterate(gpu_iters).unwrap();
    let gpu_s = t.elapsed().as_secs_f64() / gpu_iters as f64;
    println!("gpu: {:.6} s per iteration ({gpu_iters} iterations, double-float {})", gpu_s, env("THETA_GPU3_DF").as_deref() != Some("0"));
    if env("PROFILE").as_deref() == Some("1") {
        s.set_profile(true);
        s.iterate(1).unwrap();
        let pr = s.profile().unwrap();
        let tot = pr.rm + pr.down + pr.term + pr.pairs + pr.up;
        println!(
            "gpu profile (1 iteration): rm {:.4} s, down {:.4} s, term {:.4} s, pairs {:.4} s, up {:.4} s; total {:.4} s in {} dispatches",
            pr.rm, pr.down, pr.term, pr.pairs, pr.up, tot, pr.dispatches
        );
    }
    let t = Instant::now();
    let norm: Vec<Vec<f64>> = (0..3).map(|q| g.norm(q)).collect();
    let (_, gain) = s.exploitability(&g, &norm).unwrap();
    println!("gpu: exploitability check {:.3} s (largest gain {:.4} chips)", t.elapsed().as_secs_f64(), gain.iter().cloned().fold(0.0, f64::max));
    if env("CPU").as_deref() == Some("0") {
        return;
    }
    // CPU, every core.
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
