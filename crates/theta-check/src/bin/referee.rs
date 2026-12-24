//! referee: exact heads-up postflop solves of the BB calling a CO open, for each solver's ranges, over a flop set.
//!
//!   referee <ranges.json> <flops.json> <scenario: octopi|gtow> <out.jsonl> [first flop index] [last flop index]
//!
//! Spot (8-max 20bb ChipEV, 0.125bb ante from each player on top of the stack, as Octopi): CO opens to 2bb, BB calls;
//! pot 5.5bb (antes 1 + SB 0.5 + 2 + 2), 18bb behind. Units: 1bb = 1000 chips. Tree on every street: bets of 33% and 75%
//! of the pot or all-in, raises all-in only (a 3x raise was tested on AcTc6d: BB pot share 15.1 -> 15.4%, 5x slower), donk bets allowed. Solved to 0.5% of the pot (max 1000 iterations).
//! One JSON line per flop: per-combo EV (chips, postflop-solver's convention: share of pot won, so a call is worth
//! ev - 1000 against folding) for both players, combo weights, iterations, exploitability, seconds.
//! Uses postflop-solver (AGPL-3.0): local harness only.

use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;

use postflop_solver as pf;
use serde_json::{json, Value};

const POT: i32 = 5500;
const STACK: i32 = 18000;
const TARGET: f32 = 0.005;
const MAX_ITERS: u32 = 1000;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 5 {
        eprintln!(
            "usage: referee <ranges.json> <flops.json> <octopi|gtow> <out.jsonl> [from] [to]"
        );
        std::process::exit(2);
    }
    let ranges: Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let flops: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let sc = &ranges[&a[3]];
    let (oop, ip) = (sc["bb"].as_str().unwrap(), sc["co"].as_str().unwrap());
    let from: usize = a.get(5).map(|s| s.parse().unwrap()).unwrap_or(0);
    let to: usize = a
        .get(6)
        .map(|s| s.parse().unwrap())
        .unwrap_or(flops.len() - 1);
    let sizes = pf::BetSizeOptions::try_from(("33%,75%,a", "a")).unwrap();
    let mut out = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&a[4])
        .unwrap();
    for (i, f) in flops
        .iter()
        .enumerate()
        .filter(|(i, _)| *i >= from && *i <= to)
    {
        let board = f[0].as_str().unwrap();
        let t0 = Instant::now();
        let card_config = pf::CardConfig {
            range: [oop.parse().unwrap(), ip.parse().unwrap()],
            flop: pf::flop_from_str(board).unwrap(),
            turn: pf::NOT_DEALT,
            river: pf::NOT_DEALT,
        };
        let tree_config = pf::TreeConfig {
            initial_state: pf::BoardState::Flop,
            starting_pot: POT,
            effective_stack: STACK,
            rake_rate: 0.0,
            rake_cap: 0.0,
            flop_bet_sizes: [sizes.clone(), sizes.clone()],
            turn_bet_sizes: [sizes.clone(), sizes.clone()],
            river_bet_sizes: [sizes.clone(), sizes.clone()],
            turn_donk_sizes: None,
            river_donk_sizes: None,
            add_allin_threshold: 0.0,
            force_allin_threshold: 0.0,
            merging_threshold: 0.0,
        };
        let tree = pf::ActionTree::new(tree_config).unwrap();
        let mut g = pf::PostFlopGame::with_config(card_config, tree).unwrap();
        // Memory: 16-bit compression when the full-precision game would not fit in this process's share of RAM
        // (THETA_MEM_GB, default 10; scripts/referee_par.sh sets it per job). 9 GB uncompressed per flop pushed an 18 GB
        // Mac 12 GB into swap; compressed is about half the size and only slightly less precise.
        let (raw, comp) = g.memory_usage();
        let budget = std::env::var("THETA_MEM_GB")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(10.0)
            * 1e9;
        let compress = std::env::var("THETA_COMPRESS")
            .map(|v| v == "1")
            .unwrap_or(raw as f64 > budget);
        if (if compress { comp } else { raw }) as f64 > budget {
            eprintln!(
                "warning: {board} needs {:.1} GB, over the {:.1} GB budget",
                (if compress { comp } else { raw }) as f64 / 1e9,
                budget / 1e9
            );
        }
        g.allocate_memory(compress);
        let mut it = 0;
        let mut expl = f32::MAX;
        while it < MAX_ITERS {
            pf::solve_step(&g, it);
            it += 1;
            if it % 20 == 0 || it == MAX_ITERS {
                expl = pf::compute_exploitability(&g);
                if expl <= TARGET * POT as f32 {
                    break;
                }
            }
        }
        pf::finalize(&mut g);
        g.back_to_root();
        g.cache_normalized_weights();
        let mut players = vec![];
        for p in 0..2 {
            let names = pf::holes_to_strings(g.private_cards(p)).unwrap();
            let ev = g.expected_values(p);
            let eq = g.equity(p);
            let w = g.weights(p);
            players.push(json!({ "hands": names, "ev": ev.iter().map(|x| (*x as f64 * 10.0).round() / 10.0).collect::<Vec<_>>(),
                "equity": eq.iter().map(|x| (*x as f64 * 10000.0).round() / 10000.0).collect::<Vec<_>>(), "w": w }));
        }
        let line = json!({ "scenario": a[3], "i": i, "flop": board, "flopWeight": f[1], "class": f[2], "iters": it, "compressed": compress, "mem_gb": (if compress { comp } else { raw }) as f64 / 1e9,
            "expl_pct_pot": 100.0 * expl as f64 / POT as f64, "secs": t0.elapsed().as_secs_f64(), "bb": players[0], "co": players[1] });
        writeln!(out, "{}", line).unwrap();
        eprintln!(
            "{} {:2} {} {} iters {:.2}% pot {:.0}s",
            a[3],
            i,
            board,
            it,
            100.0 * expl / POT as f32,
            t0.elapsed().as_secs_f64()
        );
    }
}
