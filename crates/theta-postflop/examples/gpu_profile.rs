//! Where a 2-way CubeCL solve spends its time (results/gpu_speed_2026-12-24): one spot per process.
//!
//! `cargo run --release -p theta-postflop --features gpu-cubecl[,gpu-cubecl-cuda] --example gpu_profile -- SPOT MODE...`
//! SPOT: river_polar | river | river_big | river_wide | river_huge | turn_tiny | turn_small | turn | turn_big | flop | flop_real. MODE, any of:
//! - `cut`: the host plan alone, for devices of 16 to 256 multiprocessors (no GPU work);
//! - `setup`: the game's build, the host plan, the solver's set-up, the kernel compile (the first launch), the copy back;
//! - `parts`: ablated kernels (`gpu_cubecl::probe`), all from one warmed state, so each part of an iteration is a
//!   difference of two medians;
//! - `chunks`: ms per iteration of steps of 1, 10, 25 and many iterations (what each `iterate` call adds);
//! - `variants`: the kernel's variants and unit targets (`UNITS=8,64,...`), rotated, with the bits of the state after
//!   `BITS` iterations (20);
//! - `trace`: exploitability every 25 iterations on the device and the CPU, with and without a last-bit nudge of the ranges;
//! - `solve`: a whole solve to `TARGET` % of the pot (0.3), a check every 25 iterations: set-up, iterations, copies, checks.
//!
//! `REPS` (5) runs per figure, medians and ranges printed. The runtime is the solver's (`THETA_CUBECL_RUNTIME`). JSON lines.
//! No ante: every spot starts postflop with the dead money in the pot (1000 chips; river_polar 100).

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::gpu_cubecl::{device, probe, CubeclSolver, Variant};
use theta_postflop::range::Range;
use theta_postflop::tree::Node;
use theta_postflop::{subtree_plan, Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const ALL: &str = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

/// cubecl_bench's spots, and two of a real menu: turn_big (four bets, a raise) and flop_real (33 / 75 %, a raise).
fn game(spot: &str) -> Game {
    let board = match spot {
        "river_polar" => "KcQd7h4s2c",
        "turn" | "turn_big" | "turn_small" | "turn_tiny" => "Kh7d2c5s",
        "flop" | "flop_real" => "Kh7d2c",
        "river" | "river_big" | "river_wide" | "river_huge" => "Kh7d2c5s9h",
        _ => panic!("spot {spot}"),
    };
    let st = |bet: &[f64], raise: &[f64], allin: bool| StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin };
    let (sizes, stack, cap, pot, ranges) = match spot {
        "river_polar" => (st(&[100.0], &[], true), 100.0, 2, 100.0, ["KK,65s", "QQ"]),
        "river_big" => (st(&[25.0, 33.0, 50.0, 75.0, 100.0, 150.0], &[50.0, 100.0], true), 2000.0, 3, 1000.0, [BB_DEF, BTN_OPEN]),
        "river_wide" => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [ALL, ALL]),
        "river_huge" => (st(&[25.0, 33.0, 50.0, 75.0, 100.0, 150.0], &[50.0, 75.0, 100.0], true), 6000.0, 4, 1000.0, [BB_DEF, BTN_OPEN]),
        "turn_small" => (st(&[75.0], &[], true), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        "turn_tiny" => (st(&[75.0], &[], false), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        "turn_big" => (st(&[33.0, 50.0, 75.0, 125.0], &[60.0], true), 4000.0, 3, 1000.0, [BB_DEF, BTN_OPEN]),
        "flop" => (st(&[75.0], &[], false), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        "flop_real" => (st(&[33.0, 75.0], &[60.0], false), 3500.0, 2, 1000.0, [BB_DEF, BTN_OPEN]),
        _ => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [BB_DEF, BTN_OPEN]),
    };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, cap, ..Default::default() };
    for p in 0..2 {
        for s in 0..3 {
            cfg.sizes[p][s] = sizes.clone();
        }
    }
    let build = || Game::new(cfg.clone(), [&Range::parse(ranges[0]).unwrap(), &Range::parse(ranges[1]).unwrap()]).unwrap();
    // `STORAGE`: f32 (DCFR with sums), li (low_memory: DCFR+, the last iterate), compact (8-bit rivers), 16 (16-bit).
    let storage = std::env::var("STORAGE").unwrap_or_default();
    let mut g = match storage.as_str() {
        "li" => theta_postflop::tree::build_without_sums(build),
        "compact" => theta_postflop::tree::build_compact_with(theta_postflop::tree::CompactLevers::ON, build),
        _ => build(),
    };
    if storage == "li" || storage == "compact" {
        use theta_postflop::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
    }
    if storage == "16" {
        g.set_compression(true);
    }
    // `PAYOFF=exact`: exact bunching with cubecl_bench's two folded ranges.
    if std::env::var("PAYOFF").is_ok_and(|v| v == "exact") {
        use theta_postflop::bunching::{Bunching, BunchingMethod};
        let folds = ["22+,A2s+,K8s+,Q9s+,J9s+,T9s,98s,87s,76s,65s,A8o+,KTo+,QJo", "22+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,A9o+,KJo+"].map(|r| Range::parse(r).unwrap());
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
    }
    g
}

/// FNV-1a over every regret and strategy sum's bits, in pre-order (equal: bit-identical states).
fn bits(g: &Game) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut st = vec![&g.root];
    while let Some(n) = st.pop() {
        match n {
            Node::Action(a) => {
                for x in a.regrets.iter().chain(a.strat_sum.iter()) {
                    h = (h ^ x.to_bits() as u64).wrapping_mul(0x100000001b3);
                }
                if let Some((r, w, rs, ws)) = a.packed_words() {
                    for x in r.iter().map(|&x| x as u16 as u32).chain(w.iter().map(|&x| x as u32)).chain([rs.to_bits(), ws.to_bits()]) {
                        h = (h ^ x as u64).wrapping_mul(0x100000001b3);
                    }
                }
                st.extend(a.children.iter().rev());
            }
            Node::Chance(c) => st.extend(c.built_children().iter().rev()),
            _ => {}
        }
    }
    h
}

fn ms(t: Instant) -> f64 {
    1e3 * t.elapsed().as_secs_f64()
}

fn env<T: std::str::FromStr>(k: &str, d: T) -> T {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

/// (median, least, most).
fn stats(mut v: Vec<f64>) -> (f64, f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[0], v[v.len() - 1])
}

/// Every named kernel timed `reps` times from the state of `g`, the order rotated each round: ms per iteration.
fn rotated(g: &mut Game, spot: &str, mode: &str, kernels: &[(String, Option<usize>, Variant)], nbits: u32) {
    let reps: usize = env("REPS", 5);
    let budget: f64 = env("MS", 150.0);
    let mut times: Vec<Vec<f64>> = vec![vec![]; kernels.len()];
    let mut info: Vec<String> = vec![String::new(); kernels.len()];
    for rep in 0..reps {
        for i in 0..kernels.len() {
            let k = (i + rep) % kernels.len();
            let (_, units, v) = &kernels[k];
            let mut s = match CubeclSolver::with_variant(device().unwrap().0, g, *units, *v) {
                Ok(s) => s,
                Err(e) => {
                    info[k] = format!("\"error\":\"{}\"", e.to_string().replace('"', "'"));
                    continue;
                }
            };
            // The compile and the first touches, then the length that fills `budget`.
            s.iterate(1).unwrap();
            let t = Instant::now();
            s.iterate(4).unwrap();
            let n = (budget / (ms(t) / 4.0)).clamp(4.0, 20000.0) as u32;
            let t = Instant::now();
            s.iterate(n).unwrap();
            times[k].push(ms(t) / n as f64);
            if rep == 0 {
                let (c, sh) = (s.cut().clone(), s.shape());
                info[k] = format!("\"units\":{},\"walks\":{:?},\"top\":{},\"largest\":{},\"terminals\":{},\"nodes\":{},\"tg\":{},\"hpt\":{},\"split\":{},\"unchecked\":{},\"iters\":{n}", c.units, c.walks, c.top, c.largest, c.terminals, c.nodes, sh.tg, sh.hpt, s.split_sums(), s.is_unchecked());
                if nbits > 0 && v.probe == 0 {
                    drop(s);
                    let mut h = game(spot);
                    let mut s = CubeclSolver::with_variant(device().unwrap().0, &mut h, *units, *v).unwrap();
                    s.iterate(nbits).unwrap();
                    s.finish(&mut h).unwrap();
                    info[k] += &format!(",\"bits\":\"{:016x}\"", bits(&h));
                }
            }
        }
    }
    for (k, (name, ..)) in kernels.iter().enumerate() {
        if times[k].is_empty() {
            println!("{{\"spot\":\"{spot}\",\"mode\":\"{mode}\",\"kernel\":\"{name}\",{}}}", info[k]);
            continue;
        }
        let (m, a, b) = stats(times[k].clone());
        println!("{{\"spot\":\"{spot}\",\"mode\":\"{mode}\",\"kernel\":\"{name}\",\"ms\":{m:.5},\"min\":{a:.5},\"max\":{b:.5},\"reps\":{reps},{}}}", info[k]);
    }
}

/// `n` GPU iterations into `g` (a warmed state: reaches and strategies of a real solve, not the uniform start).
fn warm(g: &mut Game, n: u32) {
    let mut s = CubeclSolver::new(device().unwrap().0, g).unwrap();
    s.iterate(n).unwrap();
    s.finish(g).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let spot = a.first().expect("a spot").as_str();
    let modes = &a[1..];
    let has = |m: &str| modes.iter().any(|x| x == m);
    let (_, dev) = device().unwrap();
    let t = Instant::now();
    let mut g = game(spot);
    let built = ms(t);
    println!("{{\"spot\":\"{spot}\",\"mode\":\"info\",\"device\":\"{}\",\"threads\":{},\"hands\":[{},{}],\"game_mb\":{},\"build_ms\":{built:.1}}}", dev.text(), rayon::current_num_threads(), g.t.hands[0].len(), g.t.hands[1].len(), g.memory_bytes() >> 20);
    if has("cut") {
        for par in [16, 64, 128, 256] {
            let order = subtree_plan::preorder(&g);
            let t = Instant::now();
            let p = subtree_plan::Plan::build(&g, &order, subtree_plan::PlanOptions { units: None, cap: usize::MAX, arena_offsets: false, li: false, rows8: true, fp8_arena_offsets: false, rows16: true, parallel: Some(par), tier: None, row: 0 }).unwrap();
            println!("{{\"spot\":\"{spot}\",\"mode\":\"cut\",\"parallel\":{par},\"plan_ms\":{:.2},\"cut\":\"{:?}\",\"slots\":{},\"upper_records\":{}}}", ms(t), p.cut, p.slots, p.topt.len());
        }
    }
    if has("setup") {
        let t = Instant::now();
        let mut s = CubeclSolver::new(device().unwrap().0, &mut g).unwrap();
        let cold = ms(t);
        let t = Instant::now();
        s.iterate(1).unwrap();
        let first = ms(t);
        let t = Instant::now();
        s.iterate(1).unwrap();
        let second = ms(t);
        drop(s);
        let (mut plan, mut solver, mut sync, mut back) = (vec![], vec![], vec![], vec![]);
        for _ in 0..env("REPS", 5) {
            let t = Instant::now();
            let order = subtree_plan::preorder(&g);
            let p = subtree_plan::Plan::build(&g, &order, subtree_plan::PlanOptions { units: None, cap: usize::MAX, arena_offsets: false, li: false, rows8: true, fp8_arena_offsets: false, rows16: true, parallel: Some(128), tier: None, row: 0 }).unwrap();
            plan.push(ms(t));
            drop(p);
            let t = Instant::now();
            let mut s = CubeclSolver::new(device().unwrap().0, &mut g).unwrap();
            solver.push(ms(t));
            s.iterate(1).unwrap();
            let t = Instant::now();
            s.sync_strategy_sums(&mut g).unwrap();
            sync.push(ms(t));
            let t = Instant::now();
            s.finish(&mut g).unwrap();
            back.push(ms(t));
        }
        let m = |v: Vec<f64>| stats(v).0;
        println!("{{\"spot\":\"{spot}\",\"mode\":\"setup\",\"cold_ms\":{cold:.2},\"first_iter_ms\":{first:.2},\"second_iter_ms\":{second:.3},\"plan_ms\":{:.3},\"solver_ms\":{:.3},\"sync_sums_ms\":{:.3},\"finish_ms\":{:.3}}}", m(plan), m(solver), m(sync), m(back));
        g = game(spot);
    }
    if has("solve") {
        let target: f64 = env("TARGET", 0.3);
        for rep in 0..env("SOLVES", 2) {
            let mut h = game(spot);
            let t0 = Instant::now();
            let mut s = CubeclSolver::new(device().unwrap().0, &mut h).unwrap();
            let set = ms(t0);
            let (mut it, mut sy, mut ch, mut e) = (0.0, 0.0, 0.0, f64::MAX);
            while e > target && h.iteration < 2000 {
                let t = Instant::now();
                s.iterate(25).unwrap();
                it += ms(t);
                let t = Instant::now();
                s.sync_strategy_sums(&mut h).unwrap();
                sy += ms(t);
                let t = Instant::now();
                e = h.exploitability_fast().0 / h.cfg.pot * 100.0;
                ch += ms(t);
            }
            let t = Instant::now();
            s.finish(&mut h).unwrap();
            println!("{{\"spot\":\"{spot}\",\"mode\":\"solve\",\"rep\":{rep},\"iterations\":{},\"exploitability_pct\":{e:.5},\"setup_ms\":{set:.2},\"iterate_ms\":{it:.2},\"sync_ms\":{sy:.2},\"check_ms\":{ch:.2},\"finish_ms\":{:.2},\"total_ms\":{:.2}}}", h.iteration, ms(t), ms(t0));
        }
    }
    if has("cpusolve") {
        // The CPU's whole solve to the same target, with the same checks.
        let target: f64 = env("TARGET", 0.3);
        for rep in 0..env("SOLVES", 2) {
            let mut h = game(spot);
            let t0 = Instant::now();
            let (mut ch, mut e) = (0.0, f64::MAX);
            while e > target && h.iteration < 2000 {
                (0..25).for_each(|_| h.iterate());
                let t = Instant::now();
                e = h.exploitability_fast().0 / h.cfg.pot * 100.0;
                ch += ms(t);
            }
            println!("{{\"spot\":\"{spot}\",\"mode\":\"cpusolve\",\"rep\":{rep},\"threads\":{},\"iterations\":{},\"exploitability_pct\":{e:.5},\"check_ms\":{ch:.2},\"total_ms\":{:.2}}}", rayon::current_num_threads(), h.iteration, ms(t0));
        }
    }
    if has("trace") {
        // Exploitability every 25 iterations to `MAXIT` (300), on the device and on the CPU, each as it is and with the root
        // weights of every other hand one f32 step up (`NUDGE` of them, 3): how far rounding alone moves it.
        let nudged = |k: usize| {
            let mut h = game(spot);
            for p in 0..2 {
                h.t.weights[p].iter_mut().enumerate().filter(|(i, _)| k > 0 && i % (k + 1) == 0).for_each(|(_, w)| *w = f32::from_bits(w.to_bits() + 1));
            }
            h
        };
        for on_cpu in [false, true] {
            for k in 0..=env("NUDGE", 3) {
                let mut h = nudged(k);
                let mut s = (!on_cpu).then(|| CubeclSolver::new(device().unwrap().0, &mut h).unwrap());
                let mut e = vec![];
                while h.iteration < env("MAXIT", 300) {
                    match &mut s {
                        Some(s) => {
                            s.iterate(25).unwrap();
                            s.sync_strategy_sums(&mut h).unwrap();
                        }
                        None => (0..25).for_each(|_| h.iterate()),
                    }
                    e.push(format!("{:.4}", h.exploitability_fast().0 / h.cfg.pot * 100.0));
                }
                println!("{{\"spot\":\"{spot}\",\"mode\":\"trace\",\"on\":\"{}\",\"nudge\":{k},\"pct\":\"{}\"}}", if on_cpu { "cpu" } else { "gpu" }, e.join(" "));
            }
        }
    }
    if has("cpu") {
        let mut h = game(spot);
        h.iterate();
        let (t, mut n) = (Instant::now(), 0);
        while n < 2 || (ms(t) < 1500.0 && n < 3000) {
            h.iterate();
            n += 1;
        }
        println!("{{\"spot\":\"{spot}\",\"mode\":\"cpu\",\"threads\":{},\"iters\":{n},\"ms\":{:.5}}}", rayon::current_num_threads(), ms(t) / n as f64);
    }
    if !(has("parts") || has("chunks") || has("variants")) {
        return;
    }
    warm(&mut g, env("WARM", 60));
    if has("chunks") {
        for n in [1u32, 10, 25, 400] {
            let mut s = CubeclSolver::new(device().unwrap().0, &mut g).unwrap();
            s.iterate(2).unwrap();
            let calls = (400 / n).clamp(1, 60);
            let t = Instant::now();
            for _ in 0..calls {
                s.iterate(n).unwrap();
            }
            println!("{{\"spot\":\"{spot}\",\"mode\":\"chunks\",\"step\":{n},\"ms\":{:.5}}}", ms(t) / (calls * n) as f64);
        }
    }
    let base = Variant::default();
    if has("parts") {
        use probe::*;
        let ks: Vec<(String, Option<usize>, Variant)> = [
            ("full", 0),
            ("no_update", NO_UPDATE),
            ("no_update_no_sweep", NO_UPDATE | NO_SWEEP),
            ("nodes_only", NO_UPDATE | NO_SWEEP | NO_REGRETS),
            ("empty", EMPTY),
            ("units_no_update", NO_UPDATE | UNITS_ONLY),
            ("top_no_update", NO_UPDATE | TOP_ONLY),
            ("units_empty", EMPTY | UNITS_ONLY),
        ]
        .iter()
        .map(|&(n, p)| (n.to_string(), None, Variant { probe: p, ..base }))
        .collect();
        rotated(&mut g, spot, "parts", &ks, 0);
    }
    if has("variants") {
        let mut ks: Vec<(String, Option<usize>, Variant)> = vec![("default".into(), None, base)];
        let mut add = |n: &str, v: Variant| ks.push((n.into(), None, v));
        add("visit_full", Variant { flat: Some(false), threads: Some(1024), ..base });
        add("flat_full", Variant { flat: Some(true), threads: Some(1024), ..base });
        add("plane", Variant { plane: Some(true), ..base });
        add("cache", Variant { cache: Some(true), ..base });
        add("plane_cache", Variant { plane: Some(true), cache: Some(true), ..base });
        add("f32", Variant { f32_sums: true, ..base });
        add("f32_unchecked", Variant { f32_sums: true, unchecked: Some(true), ..base });
        add("f32_plane_cache", Variant { f32_sums: true, plane: Some(true), cache: Some(true), ..base });
        add("flat", Variant { flat: Some(true), ..base });
        add("flat_plane", Variant { flat: Some(true), plane: Some(true), ..base });
        for (n, tg) in [("tg256", 256), ("tg128", 128)] {
            add(&format!("flat_{n}"), Variant { threads: Some(tg), flat: Some(true), ..base });
            add(n, Variant { threads: Some(tg), ..base });
            add(&format!("plane_{n}"), Variant { threads: Some(tg), plane: Some(true), ..base });
        }
        // `TIERS=T:F,...`: forced sizes of the units and the upper walks.
        for (t, f) in std::env::var("TIERS").unwrap_or_default().split(',').filter_map(|x| x.split_once(':').and_then(|(t, f)| Some((t.parse().ok()?, f.parse().ok()?)))) {
            add(&format!("tier{t}:{f}"), Variant { tier: Some((t, f)), ..base });
        }
        for u in std::env::var("UNITS").unwrap_or_default().split(',').filter_map(|x| x.parse::<usize>().ok()) {
            ks.push((format!("units{u}"), Some(u), base));
        }
        // `ONLY=a,b`: these kernels alone.
        if let Ok(only) = std::env::var("ONLY") {
            ks.retain(|k| only.split(',').any(|o| k.0 == o || (o.ends_with('*') && k.0.starts_with(o.trim_end_matches('*')))));
        }
        rotated(&mut g, spot, "variants", &ks, env("BITS", 20));
    }
}
