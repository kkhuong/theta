//! CPU vs GPU timing of the enumerated engine (`preflop.nash`; results/preflop_gpu_2026-12-22).
//!
//! usage: cargo run --release --features gpu --example nash_gpu_bench -- [repeats] [spot,spot,...]
//!
//! Each spot: one cold GPU solve (the thread's first: shader compile and the 92 MB double-float table), then `repeats`
//! (default 3) solves each on the CPU (the Nash workload's threads, every core by default) and with the three-way
//! updates on the GPU, alternating, from the same built tree; medians, the speed-up, the largest gap of every player's
//! EV and exploitability (relative to the largest EV), and the three-way tasks per iteration. One line per spot, as
//! TSV, then a Markdown table. `NASH_GPU_BENCH_ITERATIONS=N` overrides every spot's iterations.
//!
//! Spots (blinds 50/100; BB ante of 1bb posted first, from the stack, as the bench's nash6): `nash6` (6-max 25bb,
//! 2.2bb / all-in tree, 300 iterations, chip EV: `scripts/bench.sh`'s nash6), `nash6_cfr` (the same, CFR+), `pf6`
//! (6-max 12bb push/fold, 300 it), `pf6_cfr` (the same, CFR+), `pf6_icm` (the same, ICM 50/30/20), `pf9` (9-max 12bb push/fold, 300 it), `pf9_icm`
//! (the same, ICM 9-handed 30/20/14/11/9/7/5/4/0), `pf3` (3-handed 10bb push/fold, 2000 it).
//!
//! `NASH_GPU_BENCH_BUNCHING=none|folded` (default `folded`, the default of theta's own mode) sets the bunching effect;
//! the GPU solves use the density threshold `nash_gpu::GPU_MIN_WORK` (plus `GPU_WORK_PER_TASK` per task, in
//! `nash_gpu::flush_ops`; 0: every flush on the GPU) unless `NASH_GPU_BENCH_MIN_WORK` is set. With a list there
//! (`NASH_GPU_BENCH_MIN_WORK=0,3000,10000`), the density sweep instead: per spot the CPU and the GPU at each threshold,
//! `repeats` rounds interleaved; per threshold the median, the speed-up against the CPU, and the flushes on the GPU and
//! on the CPU (results/preflop_gpu_2026-12-23).

use std::time::Instant;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::bunching::Bunching;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::{CheckRules, SimpleRules, Sizings, TreeRules};
use theta_runtime::compat::Compat;

fn spot(name: &str) -> (Solver, usize) {
    let (players, bb_stack, tree, icm, cfr, iterations) = match name {
        "nash6" => (6, 25.0, true, None, false, 300),
        "nash6_cfr" => (6, 25.0, true, None, true, 300),
        "pf6" => (6, 12.0, false, None, false, 300),
        "pf6_icm" => (6, 12.0, false, Some(vec![50.0, 30.0, 20.0]), false, 300),
        "pf6_cfr" => (6, 12.0, false, None, true, 300),
        "pf9" => (9, 12.0, false, None, false, 300),
        "pf9_icm" => (
            9,
            12.0,
            false,
            Some(vec![30.0, 20.0, 14.0, 11.0, 9.0, 7.0, 5.0, 4.0]),
            false,
            300,
        ),
        "pf3" => (3, 10.0, false, None, false, 2000),
        _ => panic!("unknown spot {name}"),
    };
    let mut setup = HandSetup::new(
        vec![(bb_stack * 10_000.0) as i64; players],
        10_000,
        5_000,
        10_000,
    )
    .with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let model = match icm {
        Some(payouts) => EquityModel::Icm {
            payouts,
            bounty: None,
        },
        None => EquityModel::ChipEv { rake: None },
    };
    let algorithm = if cfr {
        AlgorithmKind::CfrPlus { seed: 1 }
    } else {
        AlgorithmKind::FictitiousPlay
    };
    let rules = if tree {
        TreeRules::Simple(SimpleRules {
            sizes: vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None],
            ..SimpleRules::default()
        })
    } else {
        TreeRules::PushFold
    };
    let check = CheckRules::app(false);
    let mut s = Solver::with_rules(setup, model, 3, algorithm, &rules, check).unwrap();
    let bunching = std::env::var("NASH_GPU_BENCH_BUNCHING")
        .ok()
        .map_or(Bunching::Folded, |b| {
            Bunching::parse(&b).expect("NASH_GPU_BENCH_BUNCHING: none or folded")
        });
    s.set_bunching(bunching).unwrap();
    (s, iterations)
}

fn min_works() -> Option<Vec<u64>> {
    let v = std::env::var("NASH_GPU_BENCH_MIN_WORK").ok()?;
    Some(
        v.split(',')
            .map(|x| x.trim().parse().expect("NASH_GPU_BENCH_MIN_WORK: numbers"))
            .collect(),
    )
}

fn solve(base: &Solver, iterations: usize, gpu: bool) -> (f64, Solver) {
    solve_at(
        base,
        iterations,
        gpu.then(|| min_works().map_or(theta_preflop::nash_gpu::GPU_MIN_WORK, |v| v[0])),
    )
}

/// One solve: the CPU (None) or the GPU with flushes under `min_work` on the CPU.
fn solve_at(base: &Solver, iterations: usize, min_work: Option<u64>) -> (f64, Solver) {
    let mut s = base.clone();
    if let Some(m) = min_work {
        s.use_gpu(true).unwrap();
        s.set_gpu_min_work(m);
    }
    let t = Instant::now();
    s.iterate(iterations).unwrap();
    (t.elapsed().as_secs_f64(), s)
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn gap(a: &Solver, b: &Solver) -> f64 {
    let n = a.setup.players();
    let mut scale = 1e-12f64;
    let mut worst = 0.0f64;
    for p in 0..n {
        let (ea, eb) = (a.ev(p).unwrap(), b.ev(p).unwrap());
        scale = scale.max(ea.abs());
        worst = worst
            .max((ea - eb).abs())
            .max((a.exploitability(p).unwrap() - b.exploitability(p).unwrap()).abs());
    }
    worst / scale
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let reps: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(3);
    let names: Vec<String> = args.get(2).map_or_else(
        || {
            [
                "pf3",
                "pf6",
                "pf6_icm",
                "nash6",
                "nash6_cfr",
                "pf9",
                "pf9_icm",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect()
        },
        |s| s.split(',').map(str::to_string).collect(),
    );
    if let Err(e) = theta_preflop::nash_gpu::ready() {
        eprintln!("no GPU: {e}");
        std::process::exit(1);
    }
    if let Some(thresholds) = min_works().filter(|v| v.len() > 1) {
        sweep(&names, reps, &thresholds);
        return;
    }
    println!("spot\tplayers\titerations\tgpu_cold_s\tcpu_s\tgpu_s\tspeedup\tmax_ev_gap\ttasks_per_iteration\tdensity\tcpu_runs\tgpu_runs");
    let mut md = vec!["| spot | players | iterations | CPU s (median) | GPU s (median) | GPU / CPU speed-up | GPU cold s | max EV gap | tasks / iteration | density |".to_string(), "|---|---|---|---|---|---|---|---|---|---|".to_string()];
    for name in &names {
        let (base, iterations) = spot(name);
        if let Some(why) = base.gpu_refusal() {
            eprintln!("{name}: skipped, the GPU refuses it: {why}");
            continue;
        }
        let iterations = std::env::var("NASH_GPU_BENCH_ITERATIONS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(iterations);
        let (cold, _) = solve(&base, iterations, true);
        let _ = solve(&base, iterations, false);
        let (mut c, mut g) = (Vec::new(), Vec::new());
        let mut answers = (None, None);
        for rep in 0..reps {
            for k in 0..2 {
                let on_gpu = (k + rep) % 2 == 1;
                let (t, s) = solve(&base, iterations, on_gpu);
                if on_gpu {
                    g.push(t);
                    answers.1.get_or_insert(s);
                } else {
                    c.push(t);
                    answers.0.get_or_insert(s);
                }
            }
        }
        let e = gap(answers.0.as_ref().unwrap(), answers.1.as_ref().unwrap());
        let st = answers.1.as_ref().unwrap().gpu().unwrap().clone();
        let per_it = st.tasks as f64 / st.batches.max(1) as f64;
        let density = st.pairs as f64 / st.tasks.max(1) as f64 / (169.0 * 169.0);
        let (cm, gm) = (median(&mut c.clone()), median(&mut g.clone()));
        let f = |v: &[f64]| {
            v.iter()
                .map(|x| format!("{x:.3}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        println!("{name}\t{}\t{iterations}\t{cold:.3}\t{cm:.3}\t{gm:.3}\t{:.2}\t{e:.1e}\t{per_it:.1}\t{density:.3}\t{}\t{}", base.setup.players(), cm / gm, f(&c), f(&g));
        md.push(format!("| {name} | {} | {iterations} | {cm:.3} | {gm:.3} | {:.2}x | {cold:.3} | {e:.1e} | {per_it:.1} | {density:.3} |", base.setup.players(), cm / gm));
    }
    println!();
    for l in md {
        println!("{l}");
    }
}

/// The density sweep: per spot, `reps` rounds of the CPU and the GPU at every threshold (in a rotating order).
fn sweep(names: &[String], reps: usize, thresholds: &[u64]) {
    println!("spot\tplayers\titerations\tmin_work\tmedian_s\tspeedup_vs_cpu\tgpu_flushes\tcpu_flushes\tpairs_per_gpu_flush\tmax_ev_gap\truns");
    for name in names {
        let (base, iterations) = spot(name);
        if let Some(why) = base.gpu_refusal() {
            eprintln!("{name}: skipped, the GPU refuses it: {why}");
            continue;
        }
        let iterations = std::env::var("NASH_GPU_BENCH_ITERATIONS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(iterations);
        // Warm-up: the GPU context of this thread, the CPU's tables.
        let _ = solve_at(&base, iterations.min(20), Some(0));
        let _ = solve_at(&base, iterations.min(20), None);
        let modes: Vec<Option<u64>> = std::iter::once(None)
            .chain(thresholds.iter().map(|&m| Some(m)))
            .collect();
        let mut times = vec![Vec::new(); modes.len()];
        let mut answers: Vec<Option<Solver>> = vec![None; modes.len()];
        for rep in 0..reps {
            for k in 0..modes.len() {
                let i = (k + rep) % modes.len();
                let (t, s) = solve_at(&base, iterations, modes[i]);
                times[i].push(t);
                answers[i].get_or_insert(s);
            }
        }
        let cpu = median(&mut times[0].clone());
        for i in 0..modes.len() {
            let m = median(&mut times[i].clone());
            let s = answers[i].as_ref().unwrap();
            let (label, gf, cf, ppf) = match (modes[i], s.gpu()) {
                (Some(t), Some(g)) => (
                    t.to_string(),
                    g.batches,
                    g.cpu_flushes,
                    g.pairs as f64 / g.batches.max(1) as f64,
                ),
                _ => ("cpu".to_string(), 0, 0, 0.0),
            };
            let e = gap(answers[0].as_ref().unwrap(), s);
            let runs = times[i]
                .iter()
                .map(|x| format!("{x:.3}"))
                .collect::<Vec<_>>()
                .join(",");
            println!("{name}\t{}\t{iterations}\t{label}\t{m:.3}\t{:.2}\t{gf}\t{cf}\t{ppf:.0}\t{e:.1e}\t{runs}", base.setup.players(), cpu / m);
        }
    }
}
