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
