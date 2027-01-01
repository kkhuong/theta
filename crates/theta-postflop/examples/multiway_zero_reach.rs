//! Exploitability of the 3-way CPU solver along a solve, for results/multiway_zero_reach_2026-12-23 (decisions below
//! lines an opponent no longer reaches). Run the same binary on the old and the fixed walk to compare.
//!
//! `multiway_zero_reach <spot> <iterations> [every]`, spot `river` (the unit test's river, free) or `flop` (a 3-way
//! single-raised flop with narrow ranges). Prints each player's best-response gain (chips) and their sum in % of the
//! pot every `every` iterations, and the solve's seconds per iteration (the checks excluded).

use theta_runtime::error::Error;
use std::sync::Arc;
use std::time::Instant;
use theta_cards::combo_range::ComboRange;
use theta_postflop::cards::parse_board;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{Caps, TreeConfig, UNIT};
use theta_postflop::tree::StreetSizes;

struct ChipEv;
impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn menu(bet: &[f64], raise: &[f64]) -> StreetSizes {
    StreetSizes {
        bet: bet.to_vec(),
        raise: raise.to_vec(),
        allin: true,
        ..Default::default()
    }
}

fn game(spot: &str) -> (Game, f64) {
    let u = |x: f64| (x * UNIT as f64).round() as i64;
    let (board, pot, stack, menus, cap, texts, iso): (
        &str,
        f64,
        f64,
        [StreetSizes; 3],
        u32,
        [&str; 3],
        bool,
    ) = match spot {
        "river" => (
            "Ks7d2c9h4s",
            10.0,
            40.0,
            [menu(&[75.0], &[]), menu(&[75.0], &[]), menu(&[75.0], &[])],
            1,
            [
                "KQs,KJs,K9s,A7s,77,99,QJs,JTs,T8s,65s,A5s,QTo",
                "AK,KT,98s,97s,88,TT,JJ,Q9s,A2s,76s",
                "AA,K8s,KJo,A9s,T9s,22,44,QQ,J9s,53s",
            ],
            false,
        ),
        // Single-raised pot, BTN opens, SB and BB call (narrow ranges); 100bb deep (pot 6bb, 97bb behind; no ante,
        // chip EV, 1 chip = 1bb). Action order SB, BB, BTN. Each street one bet size (flop 50 %, turn 66 %, river 75 %)
        // or all-in, cap 1 (a bet is called or folded to).
        "flop" => (
            "Ts8c4d",
            6.0,
            97.0,
            [menu(&[50.0], &[]), menu(&[66.0], &[]), menu(&[75.0], &[])],
            1,
            [
                "TT-77,AQs-AJs,KQs,QJs,JTs,T9s,AQo",
                "88-55,A5s-A2s,KTs,QTs,J9s,T9s,98s,87s,76s,KQo,AJo",
                "JJ-99,AKs,AQs,KJs,QJs,JTs,AKo",
            ],
            true,
        ),
        _ => panic!("spot: river | flop"),
    };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: u(pot),
        stacks: vec![u(stack); 3],
        menus: vec![menus; 3],
        cap,
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: Caps::default(),
        round_to: UNIT,
        chip: theta_postflop::multiway::tree::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [iso; 6],
    };
    let ranges: Vec<Vec<f32>> = texts
        .iter()
        .map(|t| ComboRange::parse(t).unwrap().0)
        .collect();
    let pay = PayoffModel {
        value: Arc::new(ChipEv),
        seat: vec![0, 1, 2],
        behind: vec![u(stack); 3],
        pot: u(pot),
        before: Default::default(),
        rake: None,
        baseline: vec![stack; 3],
    };
    (
        Game::new_with(cfg, &ranges, &pay, Kind::Fast, 6 << 30, Some(false)).unwrap(),
        pot,
    )
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let spot = a.get(1).map(String::as_str).unwrap_or("river");
    let iters: u32 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(200);
    let every: u32 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(50);
    let (mut g, pot) = game(spot);
    println!(
        "{spot}: {} decisions, {} terminals, {:.2} GB",
        g.action_nodes,
        g.terminals,
        g.memory_bytes as f64 / 1e9
    );
    let mut secs = 0.0;
    for it in 1..=iters {
        let t = Instant::now();
        g.iterate();
        secs += t.elapsed().as_secs_f64();
        if it % every == 0 || it == iters {
            let (_, gain) = g.exploitability();
            let total: f64 = gain.iter().sum();
            println!(
                "it {it}: gains {:.4} {:.4} {:.4} chips, sum {:.3} % of the pot; {:.4} s per iteration",
                gain[0],
                gain[1],
                gain[2],
                total * 100.0 / pot,
                secs / it as f64
            );
        }
    }
}
