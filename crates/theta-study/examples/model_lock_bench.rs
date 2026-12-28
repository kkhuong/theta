//! Play as model's locking (`models::postflop::lock_model`, theta-postflop `Game::lock_player_with`) on a flop: the
//! time to fit and lock a preset model onto every decision of one player, on all of rayon's threads and on one (the
//! serial walk's time). results/model_lock_parallel_2026-12-22.
//!
//!   cargo run --release -p theta-study --example model_lock_bench -- [--repeats N] [--iterations N] [--model NAME]
//!
//! The spot: Ks7d2c, pot 610, stacks 3770 (GTO Wizard's 40bb BTN vs BB single-raised pot scaled to 100 = 1bb;
//! MTTGeneral 40.125: 8-max, ante 0.125bb from every player, taken from the stack; BTN opens 2.3bb, BB calls), ranges
//! results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json, GTO Wizard-style menus (flop 33 % OOP / 20-125 % IP,
//! turn 50 / 55 %, river 50 %, raises, all-in), suit-isomorphic tree. Solved `--iterations` (100) first; then IP plays
//! `--model` (station), aggressor IP. One JSON line per repeat and thread count.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetCaps, StreetSizes, TreeConfig};
use theta_postflop::Game;
use theta_study::models::postflop::{lock_model, unlock_model, Fit};

fn sizes(bet: &[f64], raise: &[&[f64]], donk: Option<&[f64]>, allin: bool) -> StreetSizes {
    StreetSizes {
        bet: bet.to_vec(),
        raise: raise.first().map(|r| r.to_vec()).unwrap_or_default(),
        reraise: raise.iter().skip(1).map(|r| r.to_vec()).collect(),
        donk: donk.map(|d| d.to_vec()),
        allin,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .map(|i| args[i + 1].clone())
    };
    let repeats: usize = arg("--repeats").map_or(5, |x| x.parse().unwrap());
    let iterations: usize = arg("--iterations").map_or(100, |x| x.parse().unwrap());
    let model = arg("--model").unwrap_or_else(|| "station".into());
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json"
    );
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("ranges file")).unwrap();
    let get = |k: &str| {
        Range(
            v[k].as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap() as f32)
                .collect(),
        )
    };
    let (oop, ip) = (get("oop_bb"), get("ip_btn"));
    let mut cfg = TreeConfig {
        cap: 4,
        caps: StreetCaps {
            min_bet: Some(1.0),
            ..Default::default()
        },
        ..Default::default()
    };
    cfg.board = parse_board("Ks7d2c").unwrap();
    cfg.pot = 610.0;
    cfg.eff_stack = 3770.0;
    cfg.allin_commit = [0.65, 0.65, 0.0];
    let oop_flop = sizes(&[32.79], &[&[32.94, 55.29]], Some(&[32.79]), true);
    let ip_flop = sizes(&[19.67, 32.79, 54.92, 82.79, 124.59], &[&[]], None, true);
    let oop_turn = sizes(&[50.0], &[&[55.04], &[]], Some(&[50.0]), true);
    let ip_turn = sizes(&[55.29], &[&[55.04], &[]], None, true);
    let river = sizes(&[50.59], &[&[74.79], &[]], None, true);
    cfg.sizes = [
        [oop_flop, oop_turn, river.clone()],
        [ip_flop, ip_turn, river],
    ];
    let mut g = Game::with_options(
        cfg,
        [&oop, &ip],
        BuildOptions {
            compressed: false,
            isomorphic: true,
        },
    )
    .unwrap();
    let t0 = Instant::now();
    for _ in 0..iterations {
        g.iterate();
    }
    eprintln!(
        "solved {iterations} iterations in {:.1} s",
        t0.elapsed().as_secs_f64()
    );
    let profile = theta_study::models::preset(&model).expect("a preset model");
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    for threads in [cores, 1] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        for (r, fit) in (0..repeats).flat_map(|r| [(r, Fit::Scale), (r, Fit::Folds), (r, Fit::Ev)]) {
            unlock_model(&mut g, 1, &|_| false);
            let t = Instant::now();
            let info = pool
                .install(|| lock_model(&mut g, 1, &profile, Some(1), None, 3, &|_| false, fit))
                .unwrap();
            let s = t.elapsed().as_secs_f64();
            println!(
                "{}",
                serde_json::json!({"threads": threads, "repeat": r, "fit": fit.name(), "seconds": s, "decisions": info["decisions"], "free": info["free"]})
            );
        }
    }
}
