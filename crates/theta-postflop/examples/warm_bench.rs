//! Warm start from a coarse solve against a cold solve (results/warm_start_2026-12-18): the engine alone, with the
//! GTO Wizard 40bb BTN vs BB flop ranges (MTTGeneral 40.125: 8-max, ante 0.125bb from every player, taken from the
//! stack; BTN opens 2.3bb, BB calls; results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json) on GTO Wizard-style
//! menus. Prints one JSON line per solve.
//!
//!   cargo run --release -p theta-postflop --example warm_bench -- SPOT [options]
//!
//! SPOT: `turn_gtow` (Ks7d2c 4h after a checked flop, GTO Wizard's turn and river menus of that line), `flop_gtow_light`
//! (Ks7d2c, GTO Wizard's flop menus, one turn and one river size per player plus all-in), `flop_mono` (Qs8s3s, the
//! compact accuracy sweep's monotone flop with two more sizes), `river_small` (a small river for quick checks).
//! Options: `--target PCT` (0.3), `--coarse-target PCT` (2 x target), `--storage f32|16bit|li|compact`, `--only
//! cold|warm`, `--every N` (exploitability every N iterations, 10), `--estimate` (tree sizes only), `--threads N`,
//! `--board CARDS` (the spot's tree on another board). The warm start (default: `WarmOptions::default()`): `--method
//! regrets|strategy` (regrets), `--weight W` (0.3), `--sums` (copy the strategy sums), `--split`, `--equivalent T` (2;
//! strategy), `--keep K` (sizes per menu of the coarse tree, 1), `--coarse same` (the fine tree itself: a plain continuation), `--drop SIZE` (the fine tree without one
//! size: a size added to a solved tree). `--clock N`: a cold solve whose DCFR clock starts at N (a control).
//! results/warm_start_2026-12-18/README.md has the command lines used.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetCaps, StreetSizes, TreeConfig};
use theta_postflop::warm::{coarse_config, transfer, Method, WarmOptions};
use theta_postflop::Game;

fn sizes(bet: &[f64], raise: &[&[f64]], donk: Option<&[f64]>, allin: bool) -> StreetSizes {
    StreetSizes {
        bet: bet.to_vec(),
        raise: raise.first().map(|r| r.to_vec()).unwrap_or_default(),
        reraise: raise.iter().skip(1).map(|r| r.to_vec()).collect(),
        donk: donk.map(|d| d.to_vec()),
        allin,
    }
}

fn ranges() -> (Range, Range) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("ranges file")).unwrap();
    let get = |k: &str| Range(v[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect());
    (get("oop_bb"), get("ip_btn"))
}

fn spot(name: &str) -> TreeConfig {
    let none = StreetSizes::default();
    let mut cfg = TreeConfig { cap: 4, caps: StreetCaps { min_bet: Some(1.0), ..Default::default() }, ..Default::default() };
    match name {
        "turn_gtow" => {
            cfg.board = parse_board("Ks7d2c4h").unwrap();
            cfg.pot = 850.0;
            cfg.eff_stack = 3650.0;
            cfg.allin_commit = [0.65, 0.65, 0.0];
            let oop_turn = sizes(&[20.0, 50.0], &[&[33.19, 55.04], &[33.08, 55.05], &[]], Some(&[20.0, 50.0]), true);
            let oop_river = sizes(&[20.0], &[&[32.75], &[75.08], &[]], Some(&[20.0]), true);
            let ip_turn = sizes(&[20.0, 32.94, 55.29, 82.94, 124.71, 200.0], &[&[33.19, 55.04], &[33.0, 55.0], &[]], None, true);
            let ip_river = sizes(&[50.59], &[&[74.79], &[74.91], &[]], None, true);
            cfg.sizes = [[none.clone(), oop_turn, oop_river], [none, ip_turn, ip_river]];
        }
        "flop_gtow_light" => {
            cfg.board = parse_board("Ks7d2c").unwrap();
            cfg.pot = 610.0;
            cfg.eff_stack = 3770.0;
            cfg.allin_commit = [0.65, 0.65, 0.0];
            let oop_flop = sizes(&[32.79], &[&[32.94, 55.29]], Some(&[32.79]), true);
            let ip_flop = sizes(&[19.67, 32.79, 54.92, 82.79, 124.59], &[&[]], None, true);
            let oop_turn = sizes(&[50.0], &[&[55.04], &[]], Some(&[50.0]), true);
            let ip_turn = sizes(&[55.29], &[&[55.04], &[]], None, true);
            let river = sizes(&[50.59], &[&[74.79], &[]], None, true);
            cfg.sizes = [[oop_flop, oop_turn, river.clone()], [ip_flop, ip_turn, river]];
        }
        "flop_mono" => {
            cfg.board = parse_board("Qs8s3s").unwrap();
            cfg.pot = 610.0;
            cfg.eff_stack = 3770.0;
            cfg.cap = 3;
            cfg.caps = StreetCaps::default();
            let oop_flop = sizes(&[33.0], &[&[]], Some(&[33.0]), true);
            let ip_flop = sizes(&[20.0, 33.0, 75.0, 125.0], &[&[]], None, true);
            let turn = sizes(&[33.0, 66.0, 125.0], &[&[]], Some(&[]), true);
            let river = sizes(&[33.0, 75.0, 150.0], &[&[]], Some(&[]), true);
            cfg.sizes = [[oop_flop, turn.clone(), river.clone()], [ip_flop, turn, river]];
        }
        "river_small" => {
            cfg.board = parse_board("Ks7d2c4h9s").unwrap();
            cfg.pot = 850.0;
            cfg.eff_stack = 1000.0;
            let r = sizes(&[25.0, 50.0, 75.0, 125.0], &[&[50.0, 100.0]], None, true);
            cfg.sizes = [[none.clone(), none.clone(), r.clone()], [none.clone(), none, r]];
        }
        _ => panic!("unknown spot {name}"),
    }
    cfg
}

struct Opts {
    target: f64,
    coarse_target: f64,
    weight: f64,
    sums: bool,
    split: bool,
    method: Method,
    equivalent: u32,
    storage: String,
    every: u32,
}

fn build(cfg: &TreeConfig, r: &(Range, Range), storage: &str) -> Game {
    let compressed = storage == "16bit";
    let make = || Game::with_options(cfg.clone(), [&r.0, &r.1], BuildOptions { compressed, isomorphic: true }).unwrap();
    let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
    match storage {
        "li" => {
            let mut g = theta_postflop::tree::build_without_sums(make);
            g.set_kernel_options(li);
            g
        }
        "compact" => {
            let mut g = theta_postflop::tree::build_compact(make);
            g.set_kernel_options(li);
            g
        }
        _ => make(),
    }
}

/// Iterate until the exploitability is at most `pct` % of the pot (checked every `every`), at most 5000.
fn solve(g: &mut Game, pct: f64, every: u32) -> (u32, f64, Vec<(u32, f64)>) {
    let target = pct / 100.0 * g.cfg.pot;
    let mut it = 0;
    let mut checks = vec![];
    loop {
        for _ in 0..every {
            g.iterate();
        }
        it += every;
        let e = g.exploitability_fast().0;
        checks.push((it, e / g.cfg.pot * 100.0));
        if e <= target || it >= 5000 {
            return (it, e / g.cfg.pot * 100.0, checks);
        }
    }
}

/// The checks as a JSON array of [iteration, exploitability % of the pot].
fn checks_json(c: &[(u32, f64)]) -> String {
    format!("[{}]", c.iter().map(|(i, e)| format!("[{i},{e:.5}]")).collect::<Vec<_>>().join(","))
}

fn rss_mb() -> f64 {
    theta_runtime::os::peak_rss_bytes().unwrap_or(0) as f64 / 1e6
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().expect("spot").clone();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let target: f64 = get("--target").map_or(0.3, |x| x.parse().unwrap());
    let o = Opts {
        target,
        coarse_target: get("--coarse-target").map_or(2.0 * target, |x| x.parse().unwrap()),
        weight: get("--weight").map_or(WarmOptions::default().weight, |x| x.parse().unwrap()),
        sums: args.iter().any(|a| a == "--sums"),
        split: args.iter().any(|a| a == "--split"),
        method: if get("--method").as_deref() == Some("strategy") { Method::Strategy } else { Method::Regrets },
        equivalent: get("--equivalent").map_or(WarmOptions::default().equivalent, |x| x.parse().unwrap()),
        storage: get("--storage").unwrap_or_else(|| "f32".into()),
        every: get("--every").map_or(10, |x| x.parse().unwrap()),
    };
    if let Some(t) = get("--threads") {
        rayon::ThreadPoolBuilder::new().num_threads(t.parse().unwrap()).build_global().unwrap();
    }
    let only = get("--only");
    let mut cfg = spot(&name);
    // `--board CARDS`: the spot's tree on another board (same street).
    if let Some(b) = get("--board") {
        cfg.board = parse_board(&b).unwrap();
    }
    // `--coarse same`: the fine tree itself (a plain continuation, the best any mapping can do).
    let mut coarse = if get("--coarse").as_deref() == Some("same") { cfg.clone() } else { coarse_config(&cfg, get("--keep").map_or(1, |k| k.parse().unwrap())) };
    // `--drop SIZE`: the coarse tree is the fine one without that size wherever it is offered (a size added to a solved
    // tree, solved again: the "edit the tree" case of docs/ROADMAP.md).
    if let Some(x) = get("--drop") {
        let x: f64 = x.parse().unwrap();
        coarse = cfg.clone();
        for p in 0..2 {
            for st in 0..3 {
                let s = &mut coarse.sizes[p][st];
                s.bet.retain(|&y| y != x);
                s.raise.retain(|&y| y != x);
                s.reraise.iter_mut().for_each(|l| l.retain(|&y| y != x));
                if let Some(d) = s.donk.as_mut() {
                    d.retain(|&y| y != x);
                }
            }
        }
    }
    let r = ranges();
    if args.iter().any(|a| a == "--estimate") {
        for (what, c) in [("fine", &cfg), ("coarse", &coarse)] {
            let e = theta_postflop::estimate::estimate(c, [&r.0, &r.1], 0, target).unwrap();
            println!(
                "{{\"spot\":\"{name}\",\"tree\":\"{what}\",\"nodes\":{},\"entries\":{},\"bytes_iso_f32\":{},\"bytes_iso_16bit\":{},\"bytes_iso_compact\":{},\"s_per_iter\":{:.4}}}",
                e.count_isomorphic.nodes(), e.count_isomorphic.entries, e.bytes_isomorphic, e.bytes_isomorphic_compressed, e.bytes_isomorphic_compact, e.seconds_per_iteration_isomorphic
            );
        }
        return;
    }
    if only.as_deref() != Some("warm") {
        let t0 = Instant::now();
        let mut g = build(&cfg, &r, &o.storage);
        // `--clock N`: a cold solve whose DCFR clock starts at N (the control for the warm start's clock).
        if let Some(c) = get("--clock") {
            g.iteration = c.parse().unwrap();
        }
        let build_s = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let (it, e, checks) = solve(&mut g, o.target, o.every);
        let solve_s = t1.elapsed().as_secs_f64();
        let ev = g.ev_fast();
        println!(
            "{{\"spot\":\"{name}\",\"mode\":\"cold\",\"storage\":\"{}\",\"target\":{},\"iterations\":{it},\"exploitability_pct\":{e:.4},\"build_s\":{build_s:.3},\"solve_s\":{solve_s:.3},\"total_s\":{:.3},\"ev\":[{:.4},{:.4}],\"peak_rss_mb\":{:.0},\"checks\":{}}}",
            o.storage, o.target, build_s + solve_s, ev[0], ev[1], rss_mb(), checks_json(&checks)
        );
    }
    if only.as_deref() != Some("cold") {
        let t0 = Instant::now();
        let mut c = build(&coarse, &r, &o.storage);
        let (cit, ce, _) = solve(&mut c, o.coarse_target, o.every);
        let coarse_s = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let mut g = build(&cfg, &r, &o.storage);
        let build_s = t1.elapsed().as_secs_f64();
        let t2 = Instant::now();
        let rep = transfer(&mut c, &mut g, &WarmOptions { method: o.method, weight: o.weight, sums: o.sums, split: o.split, equivalent: o.equivalent }).unwrap();
        drop(c);
        let map_s = t2.elapsed().as_secs_f64();
        let t3 = Instant::now();
        let start = g.exploitability_fast().0 / g.cfg.pot * 100.0;
        let (it, e, checks) = solve(&mut g, o.target, o.every);
        let solve_s = t3.elapsed().as_secs_f64();
        let ev = g.ev_fast();
        println!(
            "{{\"spot\":\"{name}\",\"mode\":\"warm\",\"storage\":\"{}\",\"target\":{},\"coarse_target\":{},\"method\":\"{:?}\",\"equivalent\":{},\"weight\":{},\"sums\":{},\"coarse_iterations\":{cit},\"coarse_exploitability_pct\":{ce:.4},\"coarse_s\":{coarse_s:.3},\"map_s\":{map_s:.3},\"start_exploitability_pct\":{start:.4},\"iterations\":{it},\"exploitability_pct\":{e:.4},\"build_s\":{build_s:.3},\"solve_s\":{solve_s:.3},\"total_s\":{:.3},\"ev\":[{:.4},{:.4}],\"peak_rss_mb\":{:.0},\"report\":\"{:?}\",\"checks\":{}}}",
            o.storage, o.target, o.coarse_target, o.method, o.equivalent, o.weight, o.sums, coarse_s + build_s + map_s + solve_s, ev[0], ev[1], rss_mb(), rep, checks_json(&checks)
        );
    }
}
