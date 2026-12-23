//! The preflop Monte Carlo GPU path against the CPU engine: accuracy (the GPU's gap to the CPU runs against the CPU's own
//! run-to-run spread) and speed (CPU one thread, all threads, the device), on the 3-, 6- and 9-handed spots of
//! `mc_gpu::accuracy` (chip EV and ICM, BB ante 1 bb and regular 0.125 bb, from the stack and on top).
//!
//!     cargo run --release -p theta-preflop --features gpu-cubecl --example mc_gpu_bench -- [--spots small|all]
//!         [--seeds 6] [--time-deals 1000000] [--no-accuracy] [--no-timing] [--twin] [--runouts 8] [--only NAME]
//!
//! The device is `mc_gpu::backend()` (Metal on a Mac with `--features gpu`, else CubeCL); `--twin` runs the safe Rust twin
//! instead (a CPU run of the same algorithm: what the kernels are checked against). Output: markdown tables.

use std::time::Instant;
use theta_preflop::mc::McSolver;
use theta_preflop::mc_gpu::accuracy::{self, gap, spread};
use theta_preflop::mc_gpu::{reference::Reference, Backend};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let small = value("--spots").is_none_or(|s| s == "small");
    let seeds: u64 = value("--seeds").and_then(|s| s.parse().ok()).unwrap_or(6);
    let time_deals: u64 = value("--time-deals").and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
    let runouts: u32 = value("--runouts").and_then(|s| s.parse().ok()).unwrap_or(8);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut backend: Box<dyn Backend> = if flag("--twin") { Box::new(Reference) } else { theta_preflop::mc_gpu::backend().unwrap_or_else(|e| panic!("{e}")) };
    println!("device: {}; CPU threads: {threads}; runouts {runouts}; spots: {}\n", backend.name(), if small { "small" } else { "all" });
    let only = value("--only");
    let spots: Vec<_> = accuracy::spots(small).into_iter().filter(|s| only.as_deref().is_none_or(|o| s.name.contains(o))).collect();

    if !flag("--no-accuracy") {
        println!("### Accuracy: the device's gap to {seeds} CPU runs against the CPU's run-to-run spread\n");
        println!("EV gap: largest seat difference relative to the largest EV; strategy gap: busiest decisions, class-weighted total variation (max over decisions).\n");
        println!("| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |");
        println!("|---|---|---|---|---|---|---|---|");
        for spot in &spots {
            let mut cpu: Vec<McSolver> = (0..seeds).map(|i| spot.solver(100 + i, runouts)).collect();
            for (i, s) in cpu.iter_mut().enumerate() {
                s.run_parallel(spot.deals, threads, 1000 + i as u64);
            }
            let mut gpu = spot.solver(1, runouts);
            let plan = gpu.gpu_plan().unwrap_or_else(|e| panic!("{}: {e}", spot.name));
            gpu.run_gpu(backend.as_mut(), &plan, spot.deals, 77).unwrap_or_else(|e| panic!("{}: {e}", spot.name));
            let (worst, mean_pair) = spread(&cpu);
            let gaps: Vec<_> = cpu.iter().map(|c| gap(&gpu, c)).collect();
            let m = |f: fn(&accuracy::Gap) -> f64| gaps.iter().map(f).sum::<f64>() / gaps.len() as f64;
            let (gev, gst) = (m(|g| g.ev), m(|g| g.strategy));
            let ok = gev <= worst.ev && gst <= worst.strategy;
            println!(
                "| {} | {} | {} | {:.2e} | {:.2e} / {:.2e} | {:.3} | {:.3} / {:.3} | {} |",
                spot.name,
                accuracy::ante_text(&spot.setup, spot.name.ends_with("_top")),
                spot.deals,
                gev,
                mean_pair.ev,
                worst.ev,
                gst,
                mean_pair.strategy,
                worst.strategy,
                if ok { "yes" } else { "NO" }
            );
        }
        println!();
    }

    if !flag("--no-timing") {
        println!("### Speed: {time_deals} deals per run (first run of the device compiles the kernel and is not timed)\n");
        println!("| spot | nodes | decisions | CPU 1 thread | CPU {threads} threads | device | device vs 1 thread | device vs {threads} threads | batches (entries) | seconds: snapshot / device / apply |");
        println!("|---|---|---|---|---|---|---|---|---|---|");
        for spot in &spots {
            let rate = |secs: f64| time_deals as f64 / secs / 1e6;
            let mut one = spot.solver(1, runouts);
            let t = Instant::now();
            one.run_parallel(time_deals, 1, 5);
            let cpu1 = t.elapsed().as_secs_f64();
            let mut all = spot.solver(1, runouts);
            let t = Instant::now();
            all.run_parallel(time_deals, threads, 5);
            let cpun = t.elapsed().as_secs_f64();
            let mut warm = spot.solver(1, runouts);
            let plan = warm.gpu_plan().unwrap_or_else(|e| panic!("{}: {e}", spot.name));
            warm.run_gpu(backend.as_mut(), &plan, 4096, 1).unwrap();
            let mut gpu = spot.solver(1, runouts);
            let t = Instant::now();
            let run = gpu.run_gpu(backend.as_mut(), &plan, time_deals, 5).unwrap();
            let dev = t.elapsed().as_secs_f64();
            println!(
                "| {} | {} | {} | {:.3} Mdeals/s | {:.3} Mdeals/s | {:.3} Mdeals/s | {:.2}x | {:.2}x | {} ({}) | {:.2} / {:.2} / {:.2} |",
                spot.name,
                plan.node_count(),
                plan.decisions(),
                rate(cpu1),
                rate(cpun),
                rate(dev),
                cpu1 / dev,
                cpun / dev,
                run.batches,
                run.entries,
                run.snapshot_s,
                run.device_s,
                run.apply_s
            );
        }
    }
}
