//! referee2: the referee test (BB calls a CO open, 8-max 20bb ChipEV) under trees of increasing richness, solved by
//! postflop-solver (independent engine) or by theta's own engine (theta-postflop, isomorphic + 16-bit), per flop.
//!
//!   referee2 <ranges.json> <flops.json> <octopi|gtow> <tree: a|b|c> <out.jsonl> <flop index> [flop index ...]
//!
//! Env: ENGINE=pf|theta (default pf), TARGET (fraction of the pot, default 0.003), MAX_ITERS (default 2000),
//! DRY=1 (build the tree and print its memory only), THETA_COMPRESS=0|1 (default 1: 16-bit storage).
//!
//! Spot: CO opens to 2bb, BB calls; 0.125bb ante from every player on top of the stack (Octopi's structure); pot 5.5bb
//! (antes 1 + SB 0.5 + 2 + 2), 18bb behind (as the first referee). 1bb = 1000 chips.
//!
//! Trees (sizes in % of the pot; raises "Nx" = N times the bet faced; "a" = all-in; donk = the BB leading the turn or
//! river after the CO bet the previous street):
//!   a  referee: every street bet 33 / 75 / all-in, raises all-in only, donks with the same sizes. No merging.
//!   b  rich: flop 25 / 50 / 100, raises 2.5x / all-in; turn and river 50 / 100 / all-in, raises 2.5x / all-in; donks
//!      allowed on turn and river with the same sizes. Merging 0.1, force all-in at SPR <= 0.15 after a call.
//!   c  GTO Wizard-like SRP: flop CO 33 / 75, BB no lead, BB check-raise 3x / all-in, CO vs raise all-in (or 3x then
//!      all-in when it fits); turn 50 / 100 / 150, raises 3x / all-in; river 50 / 100 / 150 / all-in, raises all-in;
//!      BB donks turn 50 and river 50 / 100. Merging 0.1, force all-in 0.15, add all-in when the stack is <= 1.5x pot.
//! Output: one JSON line per flop (as the referee): per-combo EV (share of the pot, chips), equity, weights for both
//! players, the BB's first-decision frequencies, iterations, exploitability, memory, seconds.
//! Uses postflop-solver (AGPL-3.0): local harness only.

use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;

use postflop_solver as pf;
use serde_json::{json, Value};

const POT: i32 = 5500;
const STACK: i32 = 18000;

fn env_f(k: &str, d: f64) -> f64 {
    std::env::var(k)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(d)
}

fn pf_tree(tree: &str) -> pf::TreeConfig {
    let b = |bet: &str, raise: &str| pf::BetSizeOptions::try_from((bet, raise)).unwrap();
    let d = |s: &str| Some(pf::DonkSizeOptions::try_from(s).unwrap());
    let (flop, turn, river, td, rd, add, force, merge) = match tree {
        "a" => {
            let s = b("33%,75%,a", "a");
            (
                [s.clone(), s.clone()],
                [s.clone(), s.clone()],
                [s.clone(), s],
                None,
                None,
                0.0,
                0.0,
                0.0,
            )
        }
        "b" => {
            let f = b("25%,50%,100%,a", "2.5x,a");
            let t = b("50%,100%,a", "2.5x,a");
            (
                [f.clone(), f],
                [t.clone(), t.clone()],
                [t.clone(), t],
                None,
                None,
                0.0,
                0.15,
                0.1,
            )
        }
        "c" => (
            [b("", "3x,a"), b("33%,75%", "3x,a")],
            [b("50%,100%,150%", "3x,a"), b("50%,100%,150%", "3x,a")],
            [b("50%,100%,150%,a", "a"), b("50%,100%,150%,a", "a")],
            d("50%"),
            d("50%,100%"),
            1.5,
            0.15,
            0.1,
        ),
        _ => panic!("tree a|b|c"),
    };
    pf::TreeConfig {
        initial_state: pf::BoardState::Flop,
        starting_pot: POT,
        effective_stack: STACK,
        rake_rate: 0.0,
        rake_cap: 0.0,
        flop_bet_sizes: flop,
        turn_bet_sizes: turn,
        river_bet_sizes: river,
        turn_donk_sizes: td,
        river_donk_sizes: rd,
        add_allin_threshold: add,
        force_allin_threshold: force,
        merging_threshold: merge,
    }
}

// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
fn solve_pf(
    oop: &str,
    ip: &str,
    board: &str,
    tree: &str,
    target: f64,
    max_iters: u32,
    compress: bool,
    dry: bool,
) -> Option<Value> {
    let card_config = pf::CardConfig {
        range: [oop.parse().unwrap(), ip.parse().unwrap()],
        flop: pf::flop_from_str(board).unwrap(),
        turn: pf::NOT_DEALT,
        river: pf::NOT_DEALT,
    };
    let t0 = Instant::now();
    let at = pf::ActionTree::new(pf_tree(tree)).unwrap();
    let mut g = pf::PostFlopGame::with_config(card_config, at).unwrap();
    let (raw, comp) = g.memory_usage();
    let mem = if compress { comp } else { raw } as f64 / 1e9;
    eprintln!(
        "{board} tree {tree}: {:.2} GB raw, {:.2} GB compressed",
        raw as f64 / 1e9,
        comp as f64 / 1e9
    );
    if dry {
        return None;
    }
    g.allocate_memory(compress);
    let mut it = 0;
    let mut expl = f32::MAX;
    while it < max_iters {
        pf::solve_step(&g, it);
        it += 1;
        if it % 10 == 0 || it == max_iters {
            expl = pf::compute_exploitability(&g);
            if expl as f64 <= target * POT as f64 {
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
    // BB's first decision, range-weighted.
    let acts = g.available_actions();
    let st = g.strategy();
    let n = g.private_cards(0).len();
    let w = g.normalized_weights(0);
    let tw: f64 = w.iter().map(|&x| x as f64).sum();
    let root: Vec<Value> = acts
        .iter()
        .enumerate()
        .map(|(k, a)| {
            json!([
                format!("{a:?}"),
                (0..n)
                    .map(|h| st[k * n + h] as f64 * w[h] as f64)
                    .sum::<f64>()
                    / tw
            ])
        })
        .collect();
    Some(
        json!({ "engine": "postflop-solver", "iters": it, "compressed": compress, "mem_gb": mem,
        "expl_pct_pot": 100.0 * expl as f64 / POT as f64, "secs": t0.elapsed().as_secs_f64(), "bbRoot": root, "bb": players[0], "co": players[1] }),
    )
}

/// theta's engine (fast kernel, isomorphic build, 16-bit storage): tree a only (the referee tree).
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
fn solve_theta(
    oop: &str,
    ip: &str,
    board: &str,
    tree: &str,
    target: f64,
    max_iters: u32,
    compress: bool,
    dry: bool,
) -> Option<Value> {
    use theta_postflop::cards::{card_str, parse_board};
    use theta_postflop::range::Range;
    use theta_postflop::tree::{StreetSizes, TreeConfig};
    use theta_postflop::Game;
    assert_eq!(tree, "a", "theta engine: tree a only");
    let s = StreetSizes {
        bet: vec![33.0, 75.0],
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: POT as f64,
        eff_stack: STACK as f64,
        sizes: [[s.clone(), s.clone(), s.clone()], [s.clone(), s.clone(), s]],
        cap: 3,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    let t0 = Instant::now();
    let (ro, ri) = (Range::parse(oop).unwrap(), Range::parse(ip).unwrap());
    let opts = theta_postflop::solver::BuildOptions {
        compressed: compress,
        isomorphic: true,
    };
    let mut g = Game::with_options(cfg, [&ro, &ri], opts).unwrap();
    let mem = g.storage_bytes() as f64 / 1e9;
    eprintln!("{board} theta tree {tree}: {mem:.2} GB of regrets and strategy sums");
    if dry {
        return None;
    }
    let mut it = 0;
    let mut expl = f64::MAX;
    while it < max_iters {
        g.iterate();
        it += 1;
        if it % 10 == 0 || it == max_iters {
            expl = g.exploitability_fast().0;
            if expl <= target * POT as f64 {
                break;
            }
        }
    }
    g.set_compression(false);
    g.sync_isomorphic();
    g.set_fast_isomorphism(false);
    let mut players = vec![];
    for p in 0..2 {
        let evs = g.hand_evs(p);
        let names: Vec<String> = g.t.hands[p]
            .iter()
            .map(|&(a, b)| card_str(a) + &card_str(b))
            .collect();
        players.push(json!({ "hands": names, "ev": evs.iter().map(|x| (x * 10.0).round() / 10.0).collect::<Vec<_>>(),
            "w": g.t.weights[p].iter().map(|&x| x as f64).collect::<Vec<_>>() }));
    }
    Some(
        json!({ "engine": "theta", "iters": it, "compressed": compress, "mem_gb": mem,
        "expl_pct_pot": 100.0 * expl / POT as f64, "secs": t0.elapsed().as_secs_f64(), "bb": players[0], "co": players[1] }),
    )
}

fn main() {
    theta_runtime::environment::start();
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 7 {
        eprintln!("usage: referee2 <ranges.json> <flops.json> <octopi|gtow> <a|b|c> <out.jsonl> <flop index> [...]");
        std::process::exit(2);
    }
    let ranges: Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let flops: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let sc = &ranges[&a[3]];
    let (oop, ip) = (sc["bb"].as_str().unwrap(), sc["co"].as_str().unwrap());
    let tree = a[4].as_str();
    let engine = std::env::var("ENGINE").unwrap_or_else(|_| "pf".into());
    let target = env_f("TARGET", 0.003);
    let max_iters = env_f("MAX_ITERS", 2000.0) as u32;
    let compress = theta_runtime::environment::COMPRESS.or(true);
    let dry = std::env::var("DRY").is_ok_and(|v| v == "1");
    for i in a[6..].iter().map(|s| s.parse::<usize>().unwrap()) {
        let f = &flops[i];
        let board = f[0].as_str().unwrap();
        let r = if engine == "theta" {
            solve_theta(oop, ip, board, tree, target, max_iters, compress, dry)
        } else {
            solve_pf(oop, ip, board, tree, target, max_iters, compress, dry)
        };
        let Some(mut r) = r else { continue };
        r["scenario"] = json!(a[3]);
        r["tree"] = json!(tree);
        r["i"] = json!(i);
        r["flop"] = json!(board);
        r["flopWeight"] = f[1].clone();
        r["class"] = f[2].clone();
        let mut out = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&a[5])
            .unwrap();
        writeln!(out, "{r}").unwrap();
        eprintln!(
            "{} {} {:2} {} {} iters {:.3}% pot {:.0}s",
            engine,
            a[3],
            i,
            board,
            r["iters"],
            r["expl_pct_pot"].as_f64().unwrap(),
            r["secs"].as_f64().unwrap()
        );
    }
}
