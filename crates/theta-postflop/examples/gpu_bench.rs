//! CPU fast DCFR vs the Metal paths (`--features gpu`, macOS) on the theta-check river and turn spots: time per
//! iteration and agreement (exploitability, EV) after the same iterations.
//!
//! `cargo run --release -p theta-postflop --features gpu --example gpu_bench -- [SPOT|both] [iterations] [plain|icm|exact] [f32|li|compact|16]`
//! Spots: river (theta-check's river_srp: Kh7d2c5s9h, BB defend vs BTN open, stack 2000, bets 33 / 75 % + all-in, cap
//! 2), river_polar (theta-check's: KcQd7h4s2c, KK,65s vs QQ, pot 100, stack 100, bet 100 % + all-in), river_big
//! (river_srp's board and ranges, bets 25 / 33 / 50 / 75 / 100 / 150 % + all-in, raises 50 / 100 % + all-in, cap 3),
//! river_wide (river_srp with every hand for both players, 1081 combos each), turn (Kh7d2c5s, river_srp's tree), flop
//! (Kh7d2c, one 75 % bet per street, no raises, cap 1); both = river and turn. icm: 50/30/20 with a third stack of
//! 2000 chips; exact: exact bunching of two folded players (U8 and U7 opens of an 8-max 20bb table, roughly). Storage:
//! f32 (DCFR with strategy sums, the default), li (low_memory: f32 regrets, no sums, DCFR+ last iterate), compact (li
//! with 8-bit river regrets), 16 (16-bit, subtree kernel only). `ONLY=cpu` or `ONLY=gpu` runs one side (for /usr/bin/time -l's peak memory).
//! `GPU_COPY=1`: the GPU gets copies of the regrets and sums instead of the game's own arenas. `GPU_SUBTREE=1`: the
//! subtree-major kernel (`gpu_subtree`) instead of the breadth-first one (`GPU_SUBTREE_UNITS` its unit target, else the best cut).
//! `GPU_SPLIT=SHARE` (0-1) or `GPU_SPLIT=auto`: the CPU and the GPU together (`gpu_split`, device "both"): the GPU's
//! share of the units' work, or calibrated in iterations 2-8 (then excluded from the timing); the CPU side uses rayon's
//! threads.
//! `GPU_PS=0`: the breadth-first kernel's terminals with the kernel before the prefix-sum one (`term_tg`; A/B of
//! GTOpen 1.55.3's idea). `GPU_BUILDS=N`: before the run, put a fresh game on the GPU N times and print each set-up's
//! time (GTOpen 1.55.1's question: what keeping the GPU set-up between flops would save; results/gtopen_port_2026-12-20).
//! Spots flop_paired (7c7dAh), flop_trips (7c7d7h): the flop's tree; turn_twotone (Kh9h5d2d): the turn's. `ISO=1`
//! builds the suit-isomorphic (reduced) tree, which the GPU kernels solve as it is (2026-12-20; storage 16 since 2026-12-25); without it the full
//! tree (what postflop_solve built for the GPU before).
//! `BOARD=AhKh2h7c`: the spot's tree and ranges on that board; `STACK=500`: other chips behind; `MENU=big`: river_big's bet menu on any spot;
//! `RANGES=wide`: every hand for both players (the spread of results/gpu_speed_2026-12-20).
//! `GPU_TGW=N`: the breadth-first kernel's threadgroup width along the hands (default 64); `GPU_PROFILE=1`: its GPU
//! time per phase (reaches, terminals, values), each phase in a command buffer of its own. `GPU_FUSE=1`: regret
//! matching fused into its values pass (`set_fused_regret_matching`).
//! `LOCKS=1` / `LOCKS=combo`: node locks on the game first (`apply_locks`; both sides solve the locked game).
//! `TARGET=0.3`: instead, whole solves to that mean gain (% of the pot), a check every 25 iterations on the CPU, on the CPU
//! and on both Metal kernels in turn, `REPS` times (3): set-up, copies and checks in the time, the tree's building not.
//! No ante: the spots start postflop with the pot as given (1000 chips; river_polar 100).

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::gpu::GpuSolver;
use theta_postflop::gpu_split::SplitRun;
use theta_postflop::gpu_subtree::SubtreeSolver;
use theta_postflop::range::Range;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const ALL: &str = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

fn game(spot: &str, board: &str, payoff: &str, storage: &str) -> Game {
    let st = |bet: &[f64], raise: &[f64], allin: bool| StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin };
    let (sizes, stack, cap, pot, ranges) = match spot {
        f if f.starts_with("flop") => (st(&[75.0], &[], false), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        "river_polar" => (st(&[100.0], &[], true), 100.0, 2, 100.0, ["KK,65s", "QQ"]),
        "river_big" => (st(&[25.0, 33.0, 50.0, 75.0, 100.0, 150.0], &[50.0, 100.0], true), 2000.0, 3, 1000.0, [BB_DEF, BTN_OPEN]),
        "river_wide" => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [ALL, ALL]),
        _ => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [BB_DEF, BTN_OPEN]),
    };
    // MENU=big: river_big's bet menu on any spot; RANGES=wide: every hand for both (1081-1326 combos).
    let (sizes, cap) = match std::env::var("MENU").as_deref() {
        Ok("big") => (st(&[25.0, 33.0, 50.0, 75.0, 100.0, 150.0], &[50.0, 100.0], true), 3),
        _ => (sizes, cap),
    };
    let ranges = if std::env::var("RANGES").is_ok_and(|v| v == "wide") { [ALL, ALL] } else { ranges };
    let stack = std::env::var("STACK").ok().map_or(stack, |v| v.parse().expect("STACK: chips"));
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, cap, ..Default::default() };
    for p in 0..2 {
        for s in 0..3 {
            cfg.sizes[p][s] = sizes.clone();
        }
    }
    // ISO=1: the suit-isomorphic (reduced) build, as postflop_solve builds it.
    let iso = std::env::var("ISO").is_ok_and(|v| v == "1");
    let build = || {
        let r = [Range::parse(ranges[0]).unwrap(), Range::parse(ranges[1]).unwrap()];
        theta_postflop::Game::with_options(cfg.clone(), [&r[0], &r[1]], theta_postflop::solver::BuildOptions { compressed: false, isomorphic: iso }).unwrap()
    };
    let mut g = match storage {
        "li" => theta_postflop::tree::build_without_sums(build),
        "compact" => theta_postflop::tree::build_compact(build),
        _ => build(),
    };
    if storage != "f32" && storage != "16" {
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
    apply_locks(&mut g);
    if storage == "16" {
        g.set_compression(true);
    }
    g
}

/// `LOCKS=1`: node locks as `postflop_lock` sets them (results/gpu_parity_2026-12-21): OOP's first decision checks 30 %
/// (every hand, the rest spread evenly over the other actions) and IP's decision after the check bets nothing (every
/// hand checks), the same rows for every hand (a suit-symmetric lock keeps a reduced tree reduced). `LOCKS=combo`:
/// OOP's root locked for every other hand only (per combo: the tree is expanded where it was reduced).
fn apply_locks(g: &mut Game) {
    let Ok(mode) = std::env::var("LOCKS") else { return };
    if mode.is_empty() || mode == "0" {
        return;
    }
    let row = |g: &Game, path: &str, first: f32| -> (usize, Vec<f32>) {
        let Ok(theta_postflop::tree::Node::Action(a)) = theta_postflop::tree::find(&g.root, path) else { panic!("{path}: not a decision") };
        let (na, n) = (a.actions.len(), g.t.hands[a.player].len());
        let rest = (1.0 - first) / (na - 1).max(1) as f32;
        (n, (0..na * n).map(|e| if e / n == 0 { first } else { rest }).collect())
    };
    let (n, st) = row(g, "r:0", 0.3);
    let mask: Option<Vec<bool>> = (mode == "combo").then(|| (0..n).map(|h| h % 2 == 0).collect());
    g.lock_strategy("r:0", &st, mask.as_deref()).unwrap();
    let (_, st) = row(g, "r:0:c", 1.0);
    g.lock_strategy("r:0:c", &st, None).unwrap();
}

/// `TARGET`: one line a solve, kernel, iterations, gain reached, milliseconds.
fn whole_solves(name: &str, board: &str, payoff: &str, storage: &str, target: f64) {
    let gain = |g: &Game| g.exploitability_per_player().iter().sum::<f64>() / 2.0 / g.cfg.pot * 100.0;
    let reps: usize = std::env::var("REPS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let only = std::env::var("ONLY").unwrap_or_default();
    // Repeat 0 is not to be counted: it compiles the shaders.
    for rep in 0..=reps {
        for kernel in ["cpu", "levels", "subtree"] {
            if !only.is_empty() && (only == "cpu") != (kernel == "cpu") {
                continue;
            }
            let mut g = game(name, board, payoff, storage);
            let t0 = Instant::now();
            let mut reached = f64::MAX;
            match kernel {
                "cpu" => {
                    while reached > target && g.iteration < 2000 {
                        (0..25).for_each(|_| g.iterate());
                        reached = gain(&g);
                    }
                }
                "levels" => {
                    let mut s = GpuSolver::new(&mut g).unwrap();
                    while reached > target && g.iteration < 2000 {
                        s.iterate(25).unwrap();
                        s.sync_strategy_sums(&mut g);
                        reached = gain(&g);
                    }
                    s.finish(&mut g).unwrap();
                }
                _ => {
                    let mut s = SubtreeSolver::new(&mut g).unwrap();
                    while reached > target && g.iteration < 2000 {
                        s.iterate(25).unwrap();
                        s.sync_strategy_sums(&mut g);
                        reached = gain(&g);
                    }
                    s.finish(&mut g);
                }
            }
            let ms = 1e3 * t0.elapsed().as_secs_f64();
            println!("SOLVE {name} {board} stack {} {storage} {kernel} rep {rep}: {} iterations, {reached:.4} %, {ms:.1} ms ({} threads)", g.cfg.eff_stack, g.iteration, rayon::current_num_threads());
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let which = a.first().map(String::as_str).unwrap_or("both");
    let iters: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(100);
    let payoff = a.get(2).map(String::as_str).unwrap_or("plain");
    let storage = a.get(3).map(String::as_str).unwrap_or("f32");
    assert!(["f32", "li", "compact", "16"].contains(&storage), "storage: f32, li, compact or 16");
    let only = std::env::var("ONLY").unwrap_or_default();
    let subtree = std::env::var("GPU_SUBTREE").is_ok_and(|v| v == "1");
    let spots = [
        ("river", "Kh7d2c5s9h"),
        ("river_polar", "KcQd7h4s2c"),
        ("river_big", "Kh7d2c5s9h"),
        ("river_wide", "Kh7d2c5s9h"),
        ("turn", "Kh7d2c5s"),
        ("flop", "Kh7d2c"),
        ("flop_paired", "7c7dAh"),
        ("flop_trips", "7c7d7h"),
        ("turn_twotone", "Kh9h5d2d"),
    ];
    // BOARD=...: the spot's tree and ranges on another board (the spread of results/gpu_speed_2026-12-20).
    let board_env = std::env::var("BOARD").ok();
    for (name, board) in spots {
        if !(which == name || which == "both" && (name == "river" || name == "turn")) {
            continue;
        }
        let board = board_env.as_deref().unwrap_or(board);
        if let Some(target) = std::env::var("TARGET").ok().and_then(|v| v.parse().ok()) {
            whole_solves(name, board, payoff, storage, target);
            continue;
        }
        // Mean gain in % of the pot.
        let gain = |g: &Game| g.exploitability_per_player().iter().sum::<f64>() / 2.0 / g.cfg.pot * 100.0;
        let (mut tc, mut ec, mut vc) = (f64::NAN, f64::NAN, [f64::NAN; 2]);
        if only != "gpu" {
            let mut cpu = game(name, board, payoff, storage);
            let t0 = Instant::now();
            for _ in 0..iters {
                cpu.iterate();
            }
            tc = t0.elapsed().as_secs_f64();
            // The CPU game's results, then free it before the GPU run (memory).
            (ec, vc) = (gain(&cpu), cpu.ev_fast());
        }
        let builds: usize = std::env::var("GPU_BUILDS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut set_up = Vec::new();
        for _ in 0..builds {
            let mut g = game(name, board, payoff, storage);
            let t0 = Instant::now();
            if subtree {
                drop(SubtreeSolver::new(&mut g).unwrap());
            } else {
                drop(GpuSolver::new(&mut g).unwrap());
            }
            set_up.push(format!("{:.1}", 1e3 * t0.elapsed().as_secs_f64()));
        }
        if builds > 0 {
            println!("{name} set-up ms ({}): {}", if subtree { "subtree" } else { "levels" }, set_up.join(" "));
        }
        let (mut tg, mut tb, mut eg, mut vg, mut bytes, mut units) = (f64::NAN, f64::NAN, f64::NAN, [f64::NAN; 2], 0, 0);
        if only != "cpu" {
            let mut g = game(name, board, payoff, storage);
            let copy = std::env::var("GPU_COPY").is_ok_and(|v| v == "1");
            let t0 = Instant::now();
            if let Ok(sp) = std::env::var("GPU_SPLIT") {
                let share = sp.parse::<f32>().ok();
                let mut both = SplitRun::new(&mut g, share, 0).unwrap();
                tb = t0.elapsed().as_secs_f64();
                // Warm-up (pipeline, first touches), and when auto the calibration (iterations 2-8): only the share kept is
                // timed.
                both.iterate(&mut g, if share.is_none() { 8 } else { 1 }).unwrap();
                let t0 = Instant::now();
                both.iterate(&mut g, iters - 1).unwrap();
                tg = t0.elapsed().as_secs_f64();
                bytes = both.bytes();
                units = both.units().1;
                let ph = both.phase_ms();
                eprintln!(
                    "split: share {:.3}, GPU units {} of {}; per pass CPU units {:.3} ms, GPU wait {:.3}, top walk {:.3}{}",
                    both.share(),
                    both.units().0,
                    units,
                    ph[0],
                    ph[1],
                    ph[2],
                    both.note().map(|n| format!("; {n}")).unwrap_or_default()
                );
                both.finish(&mut g).unwrap();
            } else if subtree {
                let mut gpu = SubtreeSolver::with_options(&mut g, !copy, std::env::var("GPU_SUBTREE_UNITS").ok().and_then(|u| u.parse().ok())).unwrap();
                tb = t0.elapsed().as_secs_f64();
                gpu.iterate(1).unwrap(); // warm-up (pipeline, first touches)
                let t0 = Instant::now();
                theta_postflop::gpu_commands::in_commands(iters - 1, |n| gpu.iterate(n)).unwrap();
                tg = t0.elapsed().as_secs_f64();
                bytes = gpu.bytes();
                units = gpu.units(); eprintln!("cut {:?}, {} threads", gpu.cut(), gpu.threads());
                gpu.finish(&mut g);
            } else {
                let mut gpu = if copy { GpuSolver::new_with_copies(&mut g).unwrap() } else { GpuSolver::new(&mut g).unwrap() };
                gpu.set_direct_terminals(std::env::var("GPU_DIRECT").is_ok_and(|v| v == "1"));
                gpu.set_threadgroup_terminals(std::env::var("GPU_SWEEP8").map_or(true, |v| v != "1"));
                gpu.set_prefix_terminals(std::env::var("GPU_PS").map_or(true, |v| v != "0"));
                if let Some(w) = std::env::var("GPU_TGW").ok().and_then(|v| v.parse().ok()) {
                    gpu.set_threadgroup_width(w);
                }
                gpu.set_fused_regret_matching(std::env::var("GPU_FUSE").is_ok_and(|v| v == "1"));
                let profile = std::env::var("GPU_PROFILE").is_ok_and(|v| v == "1");
                gpu.set_profile(profile);
                tb = t0.elapsed().as_secs_f64();
                gpu.iterate(1).unwrap(); // warm-up (shader pipelines, first touches)
                let t0 = Instant::now();
                theta_postflop::gpu_commands::in_commands(iters - 1, |n| gpu.iterate(n)).unwrap();
                tg = t0.elapsed().as_secs_f64();
                bytes = gpu.bytes();
                eprintln!("prefix-sum layouts {} KB", gpu.layout_bytes() >> 10);
                if let Some(p) = gpu.profile() {
                    let n = iters as f64;
                    println!("{name} profile ms/iteration: reach {:.4}, terminals {:.4}, values {:.4} (each phase its own command buffer)", 1e3 * p[0] / n, 1e3 * p[1] / n, 1e3 * p[2] / n);
                }
                gpu.finish(&mut g).unwrap();
            }
            (eg, vg) = (gain(&g), g.ev_fast());
        }
        println!(
            "{name} {payoff} {storage} {}: {iters} iterations; CPU {:.4} ms/iteration ({} threads); GPU {:.4} ms/iteration (build {:.0} ms, {} KB, \
             {units} units); mean gain CPU {ec:.4} % pot, GPU {eg:.4} %; OOP EV CPU {:.4}, GPU {:.4}; board {board}",
            if std::env::var("GPU_SPLIT").is_ok() { "both" } else if subtree { "subtree" } else { "levels" },
            1e3 * tc / iters as f64,
            rayon::current_num_threads(),
            1e3 * tg / (iters - 1) as f64,
            1e3 * tb,
            bytes >> 10,
            vc[0],
            vg[0]
        );
    }
}
