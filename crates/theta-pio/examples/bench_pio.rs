//! Time per iteration of the Pio walks (`v4`, `v4l`, `pio`: pio_cfr, `orig`: original_pio) against the fast DCFR on one tree,
//! and a checksum of the Pio walk's state (to confirm a speed change keeps the bits).
//!
//! `cargo run --release -p theta-pio --example bench_pio -- <board> <v4|v4l|pio|orig|fast> [iterations]`
//! Tree: theta-check's flop ranges, pot 1000, stack 3500, 75 % + all-in, cap 2 (a turn board: stack 2000).

use std::time::Instant;
use theta_pio::game::PioGame;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::{Game, Node, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn checksum(n: &Node, acc: &mut (f64, u64)) {
    match n {
        Node::Action(a) => {
            let st = theta_postflop::solver::average(
                &a.strat_sum,
                a.actions.len(),
                a.regrets.len() / a.actions.len().max(1),
            );
            for (i, x) in st.iter().enumerate() {
                acc.0 += *x as f64 * ((i % 7) as f64 + 1.0);
                acc.1 = acc.1.wrapping_mul(31).wrapping_add(x.to_bits() as u64);
            }
            for (i, x) in a.regrets.iter().enumerate() {
                acc.1 = acc
                    .1
                    .wrapping_mul(31)
                    .wrapping_add(x.to_bits() as u64 ^ i as u64);
            }
            a.children.iter().for_each(|c| checksum(c, acc));
        }
        Node::Chance(c) => c.children().iter().for_each(|x| checksum(x, acc)),
        _ => {}
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let board = a.first().map(String::as_str).unwrap_or("Kh7d2c5s");
    let mode = a.get(1).map(String::as_str).unwrap_or("v4");
    let iters: u32 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(10);
    let sizes = StreetSizes {
        bet: vec![75.0],
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let stack = if board.len() > 6 { 2000.0 } else { 3500.0 };
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: stack,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = sizes.clone();
        }
    }
    let mut g = PioGame::new(
        Game::new(
            cfg,
            [
                &Range::parse(BB_DEF).unwrap(),
                &Range::parse(BTN_OPEN).unwrap(),
            ],
        )
        .unwrap(),
    );
    let t0 = Instant::now();
    for _ in 0..iters {
        match mode {
            "v4" => g.iterate_v4_small(),
            "v4l" => g.iterate_v4_large(),
            "pio" => g.iterate_pio_cfr(),
            "orig" => g.iterate_original_pio(),
            _ => g.iterate(),
        }
    }
    let per = t0.elapsed().as_secs_f64() / iters as f64;
    let mut acc = (0.0, 17u64);
    checksum(&g.root, &mut acc);
    println!(
        "{board} {mode}: {per:.4} s/iteration over {iters}; checksum {:.9} {:016x}",
        acc.0, acc.1
    );
}
