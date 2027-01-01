//! theta-check: solve the same 2-way spot in hiros and in postflop-solver and compare.
//!
//! Tree (both engines): on every street each player may bet the listed % of the pot or (if `allin`) go all-in;
//! facing a bet the only raise is all-in. No donk restriction. Chips are integers (postflop-solver's unit), so pots
//! are scaled to 1000-ish to keep sizes exact.
//!
//! Compared: game value (OOP's EV share of the pot), exploitability, combo-weighted mean |per-hand EV difference|
//! (% of the pot), and OOP's first-decision frequencies.
//!
//!   cargo run --release -p theta-check [--reference DIR] [spot name ...]   (no names = all spots)
//!
//! `--reference DIR`: postflop-solver's answer to a spot is taken from DIR where an earlier run left it, else solved and left there. It is the same
//! as long as this file, its pinned version and the compiler are: who keeps DIR keeps it under those (CI's cache key). theta always solves.
//!
//! theta builds the suit-isomorphic tree (`BuildOptions::default()`); `THETA_CHECK_FULL=1` builds the full tree and
//! skips isomorphic cards while walking, `THETA_CHECK_COMPRESS=1` stores both engines in 16 bits, and with
//! `--features gpu` (macOS) `THETA_CHECK_GPU=1` solves theta's side on the Metal prototype (river and turn spots).
//! Kernel options (theta-postflop `kernel`): `THETA_CHECK_VARIANT=dcfr|dcfr-g3|dcfr-g4|dcfr-pf|linear|dcfr+|pcfr+|pdcfr+` and
//! `THETA_CHECK_PRUNE=1` (regret-based pruning; exploitability is still measured without it).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::range::Range;
use theta_postflop::solver::average;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;
use postflop_solver as pf;

#[derive(Debug)]
struct Spot {
    name: &'static str,
    board: &'static str,
    oop: &'static str,
    ip: &'static str,
    pot: i32,
    stack: i32,
    bets: &'static [f64],
    allin: bool,
}

// High-to-low ranges (postflop-solver refuses "K7o-K9o").
const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

const SPOTS: &[Spot] = &[
    // Toy with a known answer: OOP KK (nuts) + 65s (air) vs IP's QQ bluff-catcher, one pot-size bet.
    Spot { name: "river_polar", board: "KcQd7h4s2c", oop: "KK,65s", ip: "QQ", pot: 100, stack: 100, bets: &[100.0], allin: false },
    Spot { name: "river_srp", board: "Kh7d2c5s9h", oop: BB_DEF, ip: BTN_OPEN, pot: 1000, stack: 2000, bets: &[33.0, 75.0], allin: true },
    Spot { name: "turn_srp", board: "Kh7d2c5s", oop: BB_DEF, ip: BTN_OPEN, pot: 1000, stack: 2000, bets: &[33.0, 75.0], allin: true },
    // 20bb SRP after a 2bb open (pot ~5.5bb, ~18bb behind): SPR 3.5.
    Spot { name: "flop_srp20", board: "Kh7d2c", oop: BB_DEF, ip: BTN_OPEN, pot: 1000, stack: 3500, bets: &[33.0, 75.0], allin: true },
    // Two-tone flop (clubs and diamonds interchangeable: both engines skip isomorphic runouts), one bet size: ~1.2 GB.
    Spot { name: "flop_twotone", board: "Ks7s2h", oop: BB_DEF, ip: BTN_OPEN, pot: 1000, stack: 3500, bets: &[75.0], allin: true },
    // Monotone flop (three suits interchangeable), one bet size.
    Spot { name: "flop_mono", board: "Ks7s2s", oop: BB_DEF, ip: BTN_OPEN, pot: 1000, stack: 3500, bets: &[75.0], allin: true },
];

/// `THETA_CHECK_COMPRESS=1`: both engines store regrets and strategies in 16 bits (half the memory).
fn compress() -> bool {
    theta_runtime::environment::CHECK_COMPRESS.on()
}

const TARGET: f64 = 0.003; // stop at 0.3% of the pot
const MAX_ITERS: u32 = 3000;

fn canon(s: &str) -> String {
    let (a, b) = (&s[0..2], &s[2..4]);
    if a < b { format!("{a}{b}") } else { format!("{b}{a}") }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Out {
    secs: f64,
    iters: u32,
    expl: f64,      // % of pot
    value: f64,     // OOP EV as % of pot
    hand_ev: [HashMap<String, (f64, f64)>; 2], // combo -> (ev, weight)
    root: Vec<(String, f64)>,
}

fn run_hiros(s: &Spot) -> Out {
    let sizes = StreetSizes { bet: s.bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: s.allin };
    let cfg = TreeConfig {
        board: parse_board(s.board).unwrap(),
        pot: s.pot as f64,
        eff_stack: s.stack as f64,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    let (ro, ri) = (Range::parse(s.oop).unwrap(), Range::parse(s.ip).unwrap());
    let t0 = Instant::now();
    // Suit isomorphism, as postflop-solver does (nothing to skip on a rainbow flop): the
    // isomorphic build by default (cards of an isomorphic class built once), or with
    // THETA_CHECK_FULL=1 the full tree with the walk skipping them (`set_fast_isomorphism`).
    let full = theta_runtime::environment::CHECK_FULL.on();
    let opts = theta_postflop::solver::BuildOptions { compressed: compress(), isomorphic: !full };
    let mut g = Game::with_options(cfg, [&ro, &ri], opts).unwrap();
    g.set_fast_isomorphism(full);
    println!("  theta tree: {} MB of regrets and strategy sums{}", g.storage_bytes() >> 20, if g.is_isomorphic() { " (isomorphic build)" } else { "" });
    let mut it = 0;
    let mut expl = f64::MAX;
    #[allow(unused_mut)]
    let mut done = false;
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if theta_runtime::environment::CHECK_GPU.on() {
        done = true;
        // The `device: "gpu"` kernel (subtree-major, else breadth-first; theta_postflop::gpu_kernel): 10 iterations
        // per command buffer, state written back for the check.
        let mut gpu = theta_postflop::gpu_kernel::GpuRun::start(&mut g).unwrap();
        println!(
            "  theta on the GPU ({} kernel{}, {} MB; the {} tree, {} MB of rows)",
            gpu.kernel().name(),
            gpu.note().map(|n| format!(": {n}")).unwrap_or_default(),
            gpu.bytes() >> 20,
            if g.is_isomorphic() { "reduced" } else { "full" },
            g.storage_bytes() >> 20
        );
        while it < MAX_ITERS {
            gpu.iterate(10).unwrap();
            it += 10;
            gpu.write_back(&mut g).unwrap();
            expl = g.exploitability_fast().0;
            if expl <= TARGET * s.pot as f64 {
                break;
            }
        }
        it = MAX_ITERS.min(it);
    }
    let opts = theta_postflop::kernel::KernelOptions {
        variant: theta_runtime::environment::CHECK_VARIANT.get().map_or(Default::default(), |v| theta_postflop::kernel::CfrVariant::parse(&v).unwrap()),
        prune: theta_runtime::environment::CHECK_PRUNE.on().then(Default::default),
        last_iterate: theta_runtime::environment::CHECK_LAST_ITERATE.on(),
    }
    .as_run();
    if opts != Default::default() {
        println!("  theta kernel: {} {}", opts.variant.name(), if opts.prune.is_some() { "with pruning" } else { "" });
    }
    let mut kernel = theta_postflop::kernel::Kernel::new(opts);
    while !done && it < MAX_ITERS {
        g.iterate_with(&mut kernel);
        it += 1;
        if it % 10 == 0 || it == MAX_ITERS {
            expl = g.exploitability_fast().0;
            if expl <= TARGET * s.pot as f64 { break; }
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    g.set_compression(false);
    g.sync_isomorphic();
    g.set_fast_isomorphism(false);
    let ev = g.ev();
    let mut hand_ev: [HashMap<String, (f64, f64)>; 2] = [HashMap::new(), HashMap::new()];
    for p in 0..2 {
        let evs = g.hand_evs(p);
        for (i, &(a, b)) in g.t.hands[p].iter().enumerate() {
            hand_ev[p].insert(canon(&(card_str(a) + &card_str(b))), (evs[i], g.t.weights[p][i] as f64));
        }
    }
    let mut root = vec![];
    if let Node::Action(a) = &g.root {
        let n = g.t.hands[a.player].len();
        let st = average(&a.strat_sum, a.actions.len(), n);
        let w = &g.t.weights[a.player];
        let tw: f64 = w.iter().map(|&x| x as f64).sum();
        for (k, act) in a.actions.iter().enumerate() {
            let f: f64 = (0..n).map(|h| st[k * n + h] as f64 * w[h] as f64).sum::<f64>() / tw;
            root.push((format!("{act:?}"), f));
        }
    }
    Out { secs, iters: it, expl: 100.0 * expl / s.pot as f64, value: 100.0 * ev[0] / s.pot as f64, hand_ev, root }
}

fn run_pf(s: &Spot) -> Out {
    let bet = s.bets.iter().map(|b| format!("{b}%")).chain(s.allin.then(|| "a".to_string())).collect::<Vec<_>>().join(",");
    let raise = if s.allin { "a" } else { "" };
    let sizes = pf::BetSizeOptions::try_from((bet.as_str(), raise)).unwrap();
    let board: Vec<&str> = (0..s.board.len() / 2).map(|i| &s.board[2 * i..2 * i + 2]).collect();
    let (state, turn, river) = match board.len() {
        3 => (pf::BoardState::Flop, pf::NOT_DEALT, pf::NOT_DEALT),
        4 => (pf::BoardState::Turn, pf::card_from_str(board[3]).unwrap(), pf::NOT_DEALT),
        _ => (pf::BoardState::River, pf::card_from_str(board[3]).unwrap(), pf::card_from_str(board[4]).unwrap()),
    };
    let card_config = pf::CardConfig {
        range: [s.oop.parse().unwrap(), s.ip.parse().unwrap()],
        flop: pf::flop_from_str(&board[..3].concat()).unwrap(),
        turn,
        river,
    };
    let tree_config = pf::TreeConfig {
        initial_state: state,
        starting_pot: s.pot,
        effective_stack: s.stack,
        rake_rate: 0.0,
        rake_cap: 0.0,
        flop_bet_sizes: [sizes.clone(), sizes.clone()],
        turn_bet_sizes: [sizes.clone(), sizes.clone()],
        river_bet_sizes: [sizes.clone(), sizes],
        turn_donk_sizes: None,
        river_donk_sizes: None,
        add_allin_threshold: 0.0,
        force_allin_threshold: 0.0,
        merging_threshold: 0.0,
    };
    let t0 = Instant::now();
    let tree = pf::ActionTree::new(tree_config).unwrap();
    let mut g = pf::PostFlopGame::with_config(card_config, tree).unwrap();
    g.allocate_memory(compress());
    let mut it = 0;
    let mut expl = f32::MAX;
    while it < MAX_ITERS {
        pf::solve_step(&g, it);
        it += 1;
        if it % 10 == 0 || it == MAX_ITERS {
            expl = pf::compute_exploitability(&g);
            if (expl as f64) <= TARGET * s.pot as f64 { break; }
        }
    }
    pf::finalize(&mut g);
    let secs = t0.elapsed().as_secs_f64();
    g.back_to_root();
    g.cache_normalized_weights();
    let mut hand_ev: [HashMap<String, (f64, f64)>; 2] = [HashMap::new(), HashMap::new()];
    let mut value = 0.0;
    for p in 0..2 {
        let ev = g.expected_values(p);
        let w = g.normalized_weights(p);
        let names = pf::holes_to_strings(g.private_cards(p)).unwrap();
        if p == 0 { value = pf::compute_average(&ev, w) as f64; }
        let raw = g.weights(p);
        for (i, nm) in names.iter().enumerate() {
            hand_ev[p].insert(canon(nm), (ev[i] as f64, raw[i] as f64));
        }
    }
    let acts = g.available_actions();
    let st = g.strategy();
    let n = g.private_cards(0).len();
    let w = g.normalized_weights(0);
    let tw: f64 = w.iter().map(|&x| x as f64).sum();
    let root = acts.iter().enumerate().map(|(k, a)| (format!("{a:?}"), (0..n).map(|h| st[k * n + h] as f64 * w[h] as f64).sum::<f64>() / tw)).collect();
    Out { secs, iters: it as u32, expl: 100.0 * expl as f64 / s.pot as f64, value: 100.0 * value / s.pot as f64, hand_ev, root }
}

/// postflop-solver's answer: the one kept in `dir` for exactly this question, else solved now and kept.
fn reference(s: &Spot, dir: Option<&Path>) -> Out {
    let Some(dir) = dir else { return run_pf(s) };
    let (file, question) = (dir.join(format!("{}.json", s.name)), format!("{s:?} to {TARGET} in {MAX_ITERS}, 16 bits: {}", compress()));
    let kept = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<(String, Out)>(&b).ok());
    if let Some((_, out)) = kept.filter(|(q, _)| *q == question) {
        println!("  postflop-solver's answer is an earlier run's ({})", file.display());
        return out;
    }
    let kept = (question, run_pf(s));
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();
    kept.1
}

fn main() {
    theta_runtime::environment::start();
    let mut want: Vec<String> = std::env::args().skip(1).collect();
    let dir = want.iter().position(|a| a == "--reference").map(|i| {
        assert!(i + 1 < want.len(), "--reference DIR");
        want.remove(i);
        PathBuf::from(want.remove(i))
    });
    // (A name that is no spot would check nothing and pass.)
    if let Some(w) = want.iter().find(|w| SPOTS.iter().all(|s| s.name != *w)) {
        eprintln!("no spot {w}");
        std::process::exit(2);
    }
    let mut ok = true;
    for s in SPOTS.iter().filter(|s| want.is_empty() || want.iter().any(|w| w == s.name)) {
        println!("== {} · {} · pot {} · stack {} · bets {:?}{}", s.name, s.board, s.pot, s.stack, s.bets, if s.allin { " + all-in" } else { "" });
        let h = run_hiros(s);
        let p = reference(s, dir.as_deref());
        for (nm, o) in [("theta", &h), ("postflop-solver", &p)] {
            println!("  {nm:16} {:4} iters {:7.1}s  exploitability {:.3}% pot  OOP value {:.3}% pot  root: {}", o.iters, o.secs, o.expl, o.value,
                o.root.iter().map(|(a, f)| format!("{a} {:.1}%", 100.0 * f)).collect::<Vec<_>>().join(", "));
        }
        let mut worst = 0.0f64;
        // Both solvers must list the same combos: one missing on either side is a card or range mapping bug that the
        // game value alone can hide (it used to be printed and passed).
        let mut combos_match = true;
        for pl in 0..2 {
            let (mut num, mut den, mut missing) = (0.0, 0.0, 0);
            for (k, &(ev_h, w)) in &h.hand_ev[pl] {
                match p.hand_ev[pl].get(k) {
                    Some(&(ev_p, _)) => { num += w * (ev_h - ev_p).abs(); den += w; }
                    None => missing += 1,
                }
            }
            let extra = p.hand_ev[pl].keys().filter(|k| !h.hand_ev[pl].contains_key(*k)).count();
            if missing > 0 || extra > 0 {
                combos_match = false;
                println!("  {}: {missing} combos missing in postflop-solver, {extra} missing in theta -> FAIL", ["OOP", "IP"][pl]);
            }
            let d = 100.0 * num / den / s.pot as f64;
            worst = worst.max(d);
            println!("  {}: per-hand EV mean |diff| {:.3}% pot over {} combos{}", ["OOP", "IP"][pl], d, h.hand_ev[pl].len(), if missing > 0 { format!(", {missing} missing in postflop-solver") } else { String::new() });
        }
        let dv = (h.value - p.value).abs();
        let tol = h.expl + p.expl + 0.1;
        // Per-hand EVs: the weighted mean |difference| of the worse player. Two eps-equilibria can price single
        // hands differently, so the allowance is wider than the value's: twice both exploitabilities + 0.5 % pot.
        // A combo mapped to the wrong cards moves its EV by far more.
        let hand_tol = 2.0 * (h.expl + p.expl) + 0.5;
        let hands_pass = worst <= hand_tol;
        println!("  per-hand EV mean |diff| {:.3}% pot (allowed {:.3}) -> {}", worst, hand_tol, if hands_pass { "PASS" } else { "FAIL" });
        let pass = dv <= tol && combos_match && hands_pass;
        ok &= pass;
        println!("  value diff {:.3}% pot (allowed {:.3}: both exploitabilities + 0.1) -> {}", dv, tol, if pass { "PASS" } else { "FAIL" });
    }
    if !ok { std::process::exit(1); }
}
