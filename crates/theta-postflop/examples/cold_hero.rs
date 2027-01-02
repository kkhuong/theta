//! A partly locked villain solved again from the equilibrium: warm (every regret kept, the averages and the DCFR clock
//! restarted at 10: `restart_averaging(10)`, what a lock change did before) against GTOpen's cold-hero restart
//! (`Game::restart_cold_hero`: the hero's regrets from nothing, clock 0). results/cold_hero_2026-12-22.
//!
//!   cargo run --release -p theta-postflop --example cold_hero -- [SPOT ...] [--target PCT] [--every N]
//!       [--ref-target PCT] [--ref-max N]
//!
//! SPOT: `river`, `turn`, `flop` (default all three), with the GTO Wizard 40bb BTN vs BB flop ranges (MTTGeneral
//! 40.125: 8-max, ante 0.125bb from every player, taken from the stack; BTN opens 2.3bb, BB calls;
//! results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json). Each spot is solved to 0.3 % of the pot first; then
//! IP (the villain) plays a model: a third of every bet, raise and call moved to the check or fold, on every decision
//! except those facing a raise (left free: a model without raise numbers), once alone (`partial`) and once at trust
//! 0.7 (`trust`: Restricted Nash Response, the model on every decision; `trust_after_br`: the same after the hero's
//! exact best response to the model, as the reports' `villain_model` runs it). OOP (the hero) is solved again to `--target`
//! (0.5 % of the pot, play as model's default), from the same equilibrium, warm and cold. A reference solve (cold, to
//! `--ref-target` % (0.05) or `--ref-max` iterations (6000)) gives the hero's EV the two are measured against. One JSON line per run.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::decisions::{Answer, SolvedDecision};
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetCaps, StreetSizes, TreeConfig};
use theta_postflop::{Action, Game};

fn sizes(bet: &[f64], raise: &[f64], allin: bool) -> StreetSizes {
    StreetSizes {
        bet: bet.to_vec(),
        raise: raise.to_vec(),
        reraise: vec![],
        donk: None,
        allin,
    }
}

fn ranges() -> (Range, Range) {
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
    (get("oop_bb"), get("ip_btn"))
}

fn spot(name: &str) -> TreeConfig {
    let none = StreetSizes::default();
    let mut cfg = TreeConfig {
        cap: 3,
        caps: StreetCaps::default(),
        ..Default::default()
    };
    match name {
        "river" => {
            cfg.board = parse_board("Ks7d2c4h9s").unwrap();
            cfg.pot = 850.0;
            cfg.eff_stack = 1000.0;
            let r = sizes(&[33.0, 75.0, 125.0], &[60.0], true);
            cfg.sizes = [
                [none.clone(), none.clone(), r.clone()],
                [none.clone(), none, r],
            ];
        }
        "turn" => {
            cfg.board = parse_board("Ks7d2c4h").unwrap();
            cfg.pot = 850.0;
            cfg.eff_stack = 3650.0;
            let t = sizes(&[50.0, 100.0], &[60.0], true);
            let r = sizes(&[33.0, 75.0], &[60.0], true);
            cfg.sizes = [[none.clone(), t.clone(), r.clone()], [none, t, r]];
        }
        "flop" => {
            cfg.board = parse_board("Ks7d2c").unwrap();
            cfg.pot = 610.0;
            cfg.eff_stack = 3770.0;
            let f = sizes(&[33.0], &[60.0], true);
            let t = sizes(&[66.0], &[60.0], true);
            let r = sizes(&[75.0], &[60.0], true);
            cfg.sizes = [[f.clone(), t.clone(), r.clone()], [f, t, r]];
        }
        _ => panic!("unknown spot {name}"),
    }
    cfg
}

/// The model: a third of every bet, raise and call to the first action; free where the decision faces a raise
/// (`free`), as a model without raise numbers leaves it.
fn model(free: bool) -> impl Fn(&SolvedDecision) -> Answer<()> + Sync {
    move |d| {
        let bets = d
            .line
            .iter()
            .filter(|x| x.board_len == d.board.len() && matches!(x.action, Action::Bet(_)))
            .count();
        if free && bets >= 2 {
            return (None, ());
        }
        let k = d.actions.len();
        let nh = d.reach.len();
        let mut st = d.strategy.to_vec();
        for h in 0..nh {
            for i in 1..k {
                let x = st[i * nh + h] / 3.0;
                st[i * nh + h] -= x;
                st[h] += x;
            }
        }
        (Some(st), ())
    }
}

const HERO: usize = 0;

/// The game's exploitability (the trust game's with trust on) and the hero's EV (against the read with trust on).
fn measure(g: &Game) -> (f64, f64) {
    match g.trust_readout() {
        Some(r) => (r.exploitability, r.ev_vs_read),
        None => (g.exploitability_fast().0, g.ev_fast()[HERO]),
    }
}

/// Iterate until the exploitability is at most `pct` % of the pot (checked every `every`) or `max` iterations: the
/// iterations, the seconds, the checks (iteration, % of the pot, hero EV).
fn solve(g: &mut Game, pct: f64, every: u32, max: u32) -> (u32, f64, Vec<(u32, f64, f64)>) {
    let target = pct / 100.0 * g.cfg.pot;
    let t0 = Instant::now();
    let mut checks = vec![];
    let mut it = 0;
    loop {
        for _ in 0..every {
            g.iterate();
        }
        it += every;
        let (e, ev) = measure(g);
        checks.push((it, e / g.cfg.pot * 100.0, ev));
        if e <= target || it >= max {
            return (it, t0.elapsed().as_secs_f64(), checks);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut spots = vec![];
    let (mut target, mut every) = (0.5, 10u32);
    let (mut ref_target, mut ref_max) = (0.05, 6000u32);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" => {
                target = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--every" => {
                every = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--ref-target" => {
                ref_target = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--ref-max" => {
                ref_max = args[i + 1].parse().unwrap();
                i += 1;
            }
            s => spots.push(s.to_string()),
        }
        i += 1;
    }
    if spots.is_empty() {
        spots = vec!["river".into(), "turn".into(), "flop".into()];
    }
    let r = ranges();
    for name in &spots {
        let cfg = spot(name);
        let build = || {
            Game::with_options(
                cfg.clone(),
                [&r.0, &r.1],
                BuildOptions {
                    compressed: false,
                    isomorphic: true,
                },
            )
            .unwrap()
        };
        // The equilibrium: iterations to 0.3 %, then the same count for every copy (the solve is deterministic).
        let (eq_iters, eq_s, _) = solve(&mut build(), 0.3, every, 5000);
        let equilibrium = || {
            let mut g = build();
            for _ in 0..eq_iters {
                g.iterate();
            }
            g
        };
        for case in ["partial", "trust", "trust_after_br"] {
            let prepare = || {
                let mut g = equilibrium();
                let m = model(case == "partial");
                g.lock_decisions(1 - HERO, &|_| false, &m).unwrap();
                if case == "trust_after_br" {
                    // As the reports' villain_model does: the hero's exact best response to the model first.
                    g.install_best_response(HERO).unwrap();
                }
                if case != "partial" {
                    g.set_trust(HERO, 0.7).unwrap();
                }
                g
            };
            // The reference: cold, to `--ref-target` % of the pot.
            let mut reference = prepare();
            reference.restart_cold_hero(HERO).unwrap();
            let (ref_iters, _, ref_checks) = solve(&mut reference, ref_target, 50, ref_max);
            let (ref_pct, ref_ev) = ref_checks.last().map(|c| (c.1, c.2)).unwrap();
            for mode in ["warm", "cold"] {
                let mut g = prepare();
                let t0 = Instant::now();
                if mode == "cold" {
                    g.restart_cold_hero(HERO).unwrap();
                }
                let restart_s = t0.elapsed().as_secs_f64();
                let (iters, secs, checks) = solve(&mut g, target, every, 6000);
                let last = checks.last().unwrap();
                let at = |n: u32| checks.iter().find(|c| c.0 >= n).map(|c| c.1);
                println!(
                    "{}",
                    serde_json::json!({
                        "spot": name, "case": case, "mode": mode, "pot": cfg.pot, "equilibrium_iterations": eq_iters, "equilibrium_s": eq_s,
                        "target_pct": target, "iterations": iters, "seconds": secs + restart_s, "restart_s": restart_s,
                        "exploitability_pct": last.1, "hero_ev": last.2,
                        "hero_ev_error_pct_pot": (last.2 - ref_ev).abs() / cfg.pot * 100.0,
                        "at_50": at(50), "at_100": at(100), "at_200": at(200), "at_400": at(400),
                        "reference": {"iterations": ref_iters, "exploitability_pct": ref_pct, "hero_ev": ref_ev},
                    })
                );
            }
        }
    }
}
