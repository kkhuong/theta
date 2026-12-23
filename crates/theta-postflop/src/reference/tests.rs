use super::*;
use crate::cards::parse_board;
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::TreeConfig;
use crate::Game;

fn river_spot(board: &str, r0: &str, r1: &str) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 3, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0, 100.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let (a, b) = (Range::parse(r0).unwrap(), Range::parse(r1).unwrap());
    Game::with_options(cfg, [&a, &b], BuildOptions { compressed: false, isomorphic: false }).unwrap()
}

#[test]
fn zero_sum_and_uniform_baseline() {
    let g = river_spot("Kh 7d 2c 4s 9h", "AA,KQs,QJs,JTs,87s,A5s", "KK,QQ,AKs,T9s,66");
    let rg = RefGame::from_game(&g).unwrap();
    let u = Profile::uniform(&rg);
    let e = ev(&rg, &u);
    assert!((e[0] + e[1] - 100.0).abs() < 1e-9, "{e:?}");
    let (x, _) = exploitability(&rg, &u);
    assert!(x > 1.0, "uniform play is very exploitable: {x}");
}

#[test]
fn the_reference_converges_and_the_engine_agrees_on_its_strategy() {
    let g = river_spot("Kh 7d 2c 4s 9h", "AA,KQs,QJs,JTs,87s,A5s", "KK,QQ,AKs,T9s,66");
    let rg = RefGame::from_game(&g).unwrap();
    let mut s = Solver::new(&rg, Variant::PlusLinear);
    s.run(600);
    let x = s.exploitability();
    eprintln!("reference river exploitability {x}");
    assert!(x < 0.5, "{x}");
    // The engine's own exploitability of the profile the reference solved: write it into a copy via locks is
    // not needed; compare on the engine's solve instead.
    let mut g2 = river_spot("Kh 7d 2c 4s 9h", "AA,KQs,QJs,JTs,87s,A5s", "KK,QQ,AKs,T9s,66");
    for _ in 0..600 {
        g2.iterate();
    }
    let rg2 = RefGame::from_game(&g2).unwrap();
    let prof = Profile::from_game(&rg2, &g2).unwrap();
    let (mine, _) = exploitability(&rg2, &prof);
    let (theirs, _) = g2.exploitability();
    eprintln!("engine solve: reference BR {mine}, engine {theirs}");
    assert!((mine - theirs).abs() < 1e-3 * 100.0, "{mine} vs {theirs}");
}

use super::checks::*;

#[test]
fn random_river_spots_agree_on_the_fast_walk() {
    for seed in 1..=6u64 {
        let spot = Spot::random(seed, Street::River, Lock::None);
        let o = run_walk(&spot, Walk::FastDcfr, 0.0005, 1200);
        eprintln!("seed {seed}: ref {:.6} eng {:.6} fast {:.6} iters {} pot {}", o.reference, o.engine, o.engine_fast, o.iterations, o.pot);
        o.verdict(0.0005).unwrap();
    }
}

fn all_walks() -> Vec<Walk> {
    vec![
        Walk::FastDcfr,
        Walk::F64Reference,
        Walk::Isomorphic,
        Walk::Variant(CfrVariant::Linear),
        Walk::Variant(CfrVariant::DcfrPlus),
        Walk::Variant(CfrVariant::PcfrPlus),
    ]
}
use crate::kernel::CfrVariant;

fn sweep(street: Street, lock: Lock, seeds: std::ops::RangeInclusive<u64>, target: f64, max_iters: u32) {
    let mut failures = vec![];
    for seed in seeds {
        let spot = Spot::random(seed, street, lock);
        for w in all_walks() {
            let t = std::time::Instant::now();
            let o = run_walk(&spot, w, target, max_iters);
            eprintln!(
                "{street:?} {lock:?} seed {seed} {:<28} iters {:>4} ref {:.6} eng {:.6} f32 {:.6} ({:.2}s)",
                w.name(), o.iterations, o.reference, o.engine, o.engine_fast, t.elapsed().as_secs_f64()
            );
            if let Err(e) = o.verdict(target) {
                failures.push(format!("seed {seed}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_walk_on_random_river_spots() {
    sweep(Street::River, Lock::None, 11..=14, 0.002, 1200);
}

#[test]
fn every_walk_on_river_spots_with_a_range_that_empties_on_a_line() {
    sweep(Street::River, Lock::FoldAtStart, 21..=24, 0.002, 1200);
    sweep(Street::River, Lock::FoldMidSolve, 31..=33, 0.002, 1200);
}

#[test]
fn every_walk_on_turn_spots_including_emptied_lines() {
    sweep(Street::Turn, Lock::None, 41..=41, 0.005, 600);
    sweep(Street::Turn, Lock::FoldAtStart, 51..=52, 0.005, 600);
    sweep(Street::Turn, Lock::FoldMidSolve, 61..=61, 0.005, 600);
}

#[test]
fn game_values_agree_within_the_exploitabilities() {
    for seed in [71u64, 72, 73] {
        let spot = Spot::random(seed, Street::River, Lock::None);
        let s = value_agreement(&spot, 0.001).unwrap();
        eprintln!("seed {seed}: {s}");
    }
}

#[test]
fn every_walk_with_a_locked_big_bet_nobody_calls() {
    sweep(Street::Turn, Lock::BigBetAtStart, 81..=84, 0.005, 800);
    sweep(Street::Turn, Lock::BigBetMidSolve, 91..=94, 0.005, 800);
    sweep(Street::River, Lock::BigBetMidSolve, 101..=104, 0.002, 1200);
}

#[test]
fn the_nodelock_repro_reaches_its_target_on_every_walk_that_honours_locks() {
    let spot = Spot::repro(Lock::ReproRow);
    for w in all_walks().into_iter().filter(|w| *w != Walk::F64Reference) {
        let o = run_walk(&spot, w, 0.001, 800);
        eprintln!("repro {:<28} iters {:>4} ref {:.4} eng {:.4} ({:.4} % of the pot)", w.name(), o.iterations, o.reference, o.engine, o.reference / o.pot * 100.0);
        o.verdict(0.001).unwrap();
    }
}

#[test]
fn narrow_low_spr_turns_with_a_locked_first_decision() {
    let mut failures = vec![];
    for seed in [8u64, 11] {
        let spot = Spot::random_narrow(seed, Lock::ReproRow);
        for w in all_walks().into_iter().filter(|w| *w != Walk::F64Reference) {
            let o = run_walk(&spot, w, 0.002, 600);
            eprintln!("narrow {seed} {:<28} iters {:>4} ref {:.4} eng {:.4} ({:.4} % of the pot)", w.name(), o.iterations, o.reference, o.engine, o.reference / o.pot * 100.0);
            if let Err(e) = o.verdict(0.002) {
                failures.push(e);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Step agreement (check c): the engine's DCFR (`fast::walk` and the f64 walk) against the reference's DCFR, iteration
/// by iteration from the same start, regrets and average strategies. f32 rounding grows with the iterations (a regret
/// match flips on tiny positive parts), so the bars loosen with n: measured worst over seeds 1-6 at n = 1, 5, 30 was
/// regret 3.6e-6, 7.2e-5, 4.3e-3 (relative to 1 + |regret|) and strategy 2e-8, 3.6e-7, 6e-5.
#[test]
fn step_agreement_with_the_engines_dcfr_walks() {
    let bars = [(1u32, 2e-5, 1e-6), (5, 5e-4, 1e-5), (30, 2e-2, 5e-4)];
    let mut failures = vec![];
    for seed in 1..=6u64 {
        let spot = Spot::random(seed, Street::River, Lock::None);
        for f64_walk in [false, true] {
            for &(n, rbar, sbar) in &bars {
                let (dr, ds) = step_agreement(&spot, n, f64_walk);
                if dr > rbar || ds > sbar {
                    failures.push(format!("seed {seed} f64 walk {f64_walk} n {n}: regret diff {dr:.2e} (bar {rbar:.0e}), strategy diff {ds:.2e} (bar {sbar:.0e})"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
