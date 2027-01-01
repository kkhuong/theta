//! The CubeCL prototype of the subtree kernel (`gpu_cubecl`) against the CPU kernel and the native Metal
//! kernel (the hand-written WGSL kernel it was also timed against was retired 2026-12-22), same games, same iterations: results/gpu_cubecl_2026-12-20. One path per process (the first build pays the
//! device and the compile), the games of the retired wgpu_vs_metal example (river_srp and friends).
//!
//! `cargo run --release -p theta-postflop --features gpu-cubecl[,gpu-cubecl-cuda,gpu]
//!  --example cubecl_bench -- SPOT ITERS PAYOFF STORAGE PATH`
//! SPOT: river (river_srp Kh7d2c5s9h), river_polar, river_big, river_wide, turn, turn_big, flop (Kh7d2c, the small flop of gpu_bench), flop_real. PAYOFF: plain | icm | exact (exact bunching, gpu_bench's). STORAGE: f32 |
//! li | compact (the compact storage, DCFR+ last iterate) | 16 (the 16-bit storage, DCFR with sums; 2026-12-21). PATH: cpu | metal_sub (native Metal subtree kernel, feature gpu) |
//! cc_min (the solver's own device: SPIR-V on Vulkan) | cc_metal (CubeCL's native Metal runtime, macOS) | cc_cuda. cc_min is not
//! on a Mac (the owner 2026-12-24: native Metal and CubeCL's Metal runtime only).
//! Prints one RESULT line of JSON: build times, first iteration, ms per iteration, the answers, and `bits`: an FNV hash
//! of every regret and strategy sum after the run (equal hashes: bit-identical runs).
//! `LOCKS=1` / `LOCKS=combo`: node locks on the game first (`apply_locks`).
//! `BOARD=9h8h5d`: another board for the spot; `STACK=500`: other chips behind; `ISO=0`: the full tree, no suit reduction and no
//! merged dead-card rivers; `RANGES=narrow`: ranges that leave most low cards out, so that rainbow boards have such rivers (`rows_mb` and `gpu_mb` in the line: the game's rows, all the device holds).
//! `POT=1000.002`: another pot (a copy of the spot a last bit away). `TARGET=0.3`: iterate on after ITERS, ten at a time, to that gain in % of the pot
//! (`target_iterations` and `target_ms`, the iterations' own time, in the line; null: under it before ITERS, or not by 2000).
//! No ante: the spots start postflop with the dead money in the pot (1000 chips; river_polar 100).

use theta_runtime::error::Error;
use theta_runtime::err;
use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::tree::Node;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const ALL: &str = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

fn game(spot: &str, payoff: &str, storage: &str) -> Game {
    let board = match spot {
        "river_polar" => "KcQd7h4s2c",
        "turn" | "turn_big" => "Kh7d2c5s",
        "flop" | "flop_real" => "Kh7d2c",
        _ => "Kh7d2c5s9h",
    };
    let st = |bet: &[f64], raise: &[f64], allin: bool| StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin };
    let (sizes, stack, cap, pot, ranges) = match spot {
        "river_polar" => (st(&[100.0], &[], true), 100.0, 2, 100.0, ["KK,65s", "QQ"]),
        "river_big" => (st(&[25.0, 33.0, 50.0, 75.0, 100.0, 150.0], &[50.0, 100.0], true), 2000.0, 3, 1000.0, [BB_DEF, BTN_OPEN]),
        "river_wide" => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [ALL, ALL]),
        // gpu_bench's small flop (pf_perf, gpu_bench): one 75 % bet per street, no raises, cap 1, stack 3500.
        // gpu_profile's real menus: four bets and a raise on a turn, 33 / 75 % and a raise on a flop.
        "turn_big" => (st(&[33.0, 50.0, 75.0, 125.0], &[60.0], true), 4000.0, 3, 1000.0, [BB_DEF, BTN_OPEN]),
        "flop_real" => (st(&[33.0, 75.0], &[60.0], false), 3500.0, 2, 1000.0, [BB_DEF, BTN_OPEN]),
        "flop" => (st(&[75.0], &[], false), 3500.0, 1, 1000.0, [BB_DEF, BTN_OPEN]),
        _ => (st(&[33.0, 75.0], &[], true), 2000.0, 2, 1000.0, [BB_DEF, BTN_OPEN]),
    };
    // BOARD / STACK: the spot's tree and ranges on another board, with other chips behind.
    let board_env = std::env::var("BOARD").ok();
    let board = board_env.as_deref().unwrap_or(board);
    let stack = std::env::var("STACK").ok().map_or(stack, |v| v.parse().expect("STACK: chips"));
    let pot = std::env::var("POT").ok().map_or(pot, |v| v.parse().expect("POT: chips"));
    let ranges = if std::env::var("RANGES").is_ok_and(|v| v == "narrow") { ["99+,AJs+,KQs,AQo+", "TT+,AQs+,AKo,A5s,A4s"] } else { ranges };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, cap, ..Default::default() };
    for p in 0..2 {
        for s in 0..3 {
            cfg.sizes[p][s] = sizes.clone();
        }
    }
    let opts = theta_postflop::solver::BuildOptions { compressed: false, isomorphic: std::env::var("ISO").map_or(true, |v| v != "0") };
    let build = || Game::with_options(cfg.clone(), [&Range::parse(ranges[0]).unwrap(), &Range::parse(ranges[1]).unwrap()], opts).unwrap();
    let mut g = match storage {
        "li" => theta_postflop::tree::build_without_sums(build),
        "compact" => theta_postflop::tree::build_compact_with(theta_postflop::tree::CompactLevers::ON, build),
        _ => build(),
    };
    if storage == "li" || storage == "compact" {
        use theta_postflop::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
    }
    if payoff == "icm" {
        g.set_icm([pot + stack, pot + stack], &[2000.0], &[50.0, 30.0, 20.0]).unwrap();
    }
    if payoff == "exact" {
        // gpu_bench's exact bunching: two folded players (U8 and U7 opens of an 8-max 20bb table, roughly).
        use theta_postflop::bunching::{Bunching, BunchingMethod};
        let folds: Vec<Range> = ["22+,A2s+,K8s+,Q9s+,J9s+,T9s,98s,87s,76s,65s,A8o+,KTo+,QJo", "22+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,A9o+,KJo+"]
            .iter()
            .map(|r| Range::parse(r).unwrap())
            .collect();
        let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
        g.set_bunching(&b).unwrap();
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

/// FNV-1a over every regret and strategy sum's bits, in pre-order.
fn bits(g: &Game) -> u64 {
    fn walk(n: &Node, h: &mut u64) {
        match n {
            Node::Action(a) => {
                for x in a.regrets.iter().chain(a.strat_sum.iter()) {
                    for b in x.to_bits().to_le_bytes() {
                        *h = (*h ^ b as u64).wrapping_mul(0x100000001b3);
                    }
                }
                if let Some((r, s, rs, ss)) = a.packed_words() {
                    let words = r.iter().map(|&w| w as u16).chain(s.iter().copied());
                    for b in words.flat_map(u16::to_le_bytes).chain(rs.to_bits().to_le_bytes()).chain(ss.to_bits().to_le_bytes()) {
                        *h = (*h ^ b as u64).wrapping_mul(0x100000001b3);
                    }
                }
                a.children.iter().for_each(|c| walk(c, h));
            }
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| walk(x, h))),
            _ => {}
        }
    }
    let mut h = 0xcbf29ce484222325u64;
    walk(&g.root, &mut h);
    h
}

trait Path {
    fn bytes(&self) -> usize;
    fn iterate(&mut self, n: u32);
    fn sync(&self, g: &mut Game);
    fn finish(self: Box<Self>, g: &mut Game);
    fn units(&self) -> usize;
}

impl Path for theta_postflop::gpu_cubecl::CubeclSolver {
    fn bytes(&self) -> usize {
        theta_postflop::gpu_cubecl::CubeclSolver::bytes(self)
    }
    fn iterate(&mut self, n: u32) {
        theta_postflop::gpu_cubecl::CubeclSolver::iterate(self, n).unwrap()
    }
    fn sync(&self, g: &mut Game) {
        self.sync_strategy_sums(g).unwrap()
    }
    fn finish(self: Box<Self>, g: &mut Game) {
        theta_postflop::gpu_cubecl::CubeclSolver::finish(*self, g).unwrap()
    }
    fn units(&self) -> usize {
        theta_postflop::gpu_cubecl::CubeclSolver::units(self)
    }
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
impl Path for theta_postflop::gpu_subtree::SubtreeSolver {
    fn bytes(&self) -> usize {
        theta_postflop::gpu_subtree::SubtreeSolver::bytes(self)
    }
    fn iterate(&mut self, n: u32) {
        theta_postflop::gpu_commands::in_commands(n, |n| theta_postflop::gpu_subtree::SubtreeSolver::iterate(self, n)).unwrap()
    }
    fn sync(&self, g: &mut Game) {
        self.sync_strategy_sums(g)
    }
    fn finish(self: Box<Self>, g: &mut Game) {
        theta_postflop::gpu_subtree::SubtreeSolver::finish(*self, g)
    }
    fn units(&self) -> usize {
        theta_postflop::gpu_subtree::SubtreeSolver::units(self)
    }
}

fn solver(path: &str, g: &mut Game) -> Result<Box<dyn Path>, Error> {
    #[cfg(any(target_os = "macos", feature = "gpu-cubecl-cuda"))]
    use theta_postflop::gpu_cubecl::client;
    use theta_postflop::gpu_cubecl::CubeclSolver;
    Ok(match path {
        #[cfg(not(target_os = "macos"))]
        "cc_min" => Box::new(CubeclSolver::new(theta_postflop::gpu_cubecl::wgpu_client_minimal()?, g)?),
        #[cfg(target_os = "macos")]
        "cc_metal" => Box::new(CubeclSolver::new(client::<cubecl::metal::MetalRuntime>(), g)?),
        #[cfg(feature = "gpu-cubecl-cuda")]
        "cc_cuda" => Box::new(CubeclSolver::new(client::<cubecl::cuda::CudaRuntime>(), g)?),
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        "metal_sub" => Box::new(theta_postflop::gpu_subtree::SubtreeSolver::new(g)?),
        #[cfg(target_os = "macos")]
        "cc_min" => return Err(err!("path {path:?}: {}", theta_runtime::device::NO_WGPU_ON_MACOS)),
        _ => return Err(err!("path {path:?} is not in this build")),
    })
}

fn js(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.6}")
    } else {
        "null".into()
    }
}

/// Iterates on from `done` iterations, ten at a time, until `measure` says `TARGET` or less: the iterations then, and the milliseconds spent since.
fn to_target(done: u32, g: &mut Game, iterate: &mut dyn FnMut(&mut Game), measure: &mut dyn FnMut(&mut Game) -> f64) -> Option<(u32, f64)> {
    let target: f64 = std::env::var("TARGET").ok()?.parse().expect("TARGET: % of the pot");
    let (mut n, mut ms) = (done, 0.0);
    if measure(g) <= target {
        return None;
    }
    while n < 2000 {
        let t0 = Instant::now();
        iterate(g);
        ms += 1e3 * t0.elapsed().as_secs_f64();
        n += 10;
        if measure(g) <= target {
            return Some((n, ms));
        }
    }
    None
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let spot = a.first().map(String::as_str).unwrap_or("river");
    let iters: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(100).max(2);
    let payoff = a.get(2).map(String::as_str).unwrap_or("plain");
    let storage = a.get(3).map(String::as_str).unwrap_or("f32");
    let path = a.get(4).map(String::as_str).unwrap_or("cpu");
    let gain = |g: &Game| g.exploitability_per_player().iter().sum::<f64>() / 2.0 / g.cfg.pot * 100.0;
    let mut g = game(spot, payoff, storage);
    let (mut cold, mut warm, mut first, mut per, mut sync) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let (mut units, mut on_gpu, rows) = (0usize, 0usize, g.storage_bytes());
    let (mut err, mut at_iters, mut target) = (String::new(), None, None);
    if path == "cpu" {
        let t0 = Instant::now();
        g.iterate();
        first = 1e3 * t0.elapsed().as_secs_f64();
        let t0 = Instant::now();
        for _ in 1..iters {
            g.iterate();
        }
        per = 1e3 * t0.elapsed().as_secs_f64() / (iters - 1) as f64;
        target = to_target(iters, &mut g, &mut |g| (0..10).for_each(|_| g.iterate()), &mut |g| {
            let e = gain(g);
            at_iters.get_or_insert(e);
            e
        });
    } else {
        let t0 = Instant::now();
        match solver(path, &mut g) {
            Err(e) => err = e.to_string(),
            Ok(s) => {
                cold = 1e3 * t0.elapsed().as_secs_f64();
                drop(s);
                let t0 = Instant::now();
                let mut s = solver(path, &mut g).unwrap();
                warm = 1e3 * t0.elapsed().as_secs_f64();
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
                let s2 = std::cell::RefCell::new(s);
                target = to_target(iters, &mut g, &mut |_| s2.borrow_mut().iterate(10), &mut |g| {
                    s2.borrow().sync(g);
                    let e = gain(g);
                    at_iters.get_or_insert(e);
                    e
                });
                let s = s2.into_inner();
                units = s.units();
                on_gpu = s.bytes();
                s.finish(&mut g);
            }
        }
    }
    let h = if err.is_empty() { bits(&g) } else { 0 };
    if g.is_compressed() {
        g.set_compression(false);
    }
    let (e, v) = if err.is_empty() { (gain(&g), g.ev_fast()) } else { (f64::NAN, [f64::NAN; 2]) };
    // (With TARGET the game is further on: the gain is the one at ITERS.)
    let e = at_iters.unwrap_or(e);
    let (target_n, target_ms) = target.map_or(("null".into(), f64::NAN), |(n, ms): (u32, f64)| (n.to_string(), first + per * (iters - 1) as f64 + ms));
    println!(
        "RESULT {{\"spot\":\"{spot}\",\"payoff\":\"{payoff}\",\"storage\":\"{storage}\",\"path\":\"{path}\",\"iterations\":{iters},\
         \"build_cold_ms\":{},\"build_warm_ms\":{},\"first_iter_ms\":{},\"ms_per_iter\":{},\"sync_ms\":{},\"units\":{units},\"rows_mb\":{:.2},\"gpu_mb\":{:.2},\
         \"gain_pct\":{},\"target_iterations\":{target_n},\"target_ms\":{},\"ev_oop\":{},\"ev_ip\":{},\"bits\":\"{h:016x}\",\"error\":\"{}\"}}",
        js(cold),
        js(warm),
        js(first),
        js(per),
        js(sync),
        rows as f64 / 1e6,
        on_gpu as f64 / 1e6,
        js(e),
        js(target_ms),
        js(v[0]),
        js(v[1]),
        err.replace('"', "'").replace('\n', " ")
    );
}
