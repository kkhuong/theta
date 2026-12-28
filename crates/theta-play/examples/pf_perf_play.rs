//! Play vs theta re-solve latency (stream W29, results/pf_perf_2026-12-15): the exact street solve
//! Play runs when the turn or the river starts (`theta_play::exact::ExactGame`, Play's bet menus, cap 3,
//! 0.5 % of the pot, no deadline so the work is fixed). 100bb, no ante, blinds 1/2 bb... in Play's
//! chips (big blind 200); BTN opens to 2.5bb, BB calls, then checks to the street.
//!
//!   cargo run --release -p theta-play --example pf_perf_play -- turn|river
//!
//! Ranges: theta-check's BTN open vs BB defend (uniform weights). Prints one JSON line.

use std::time::Instant;

use theta_play::exact::ExactGame;
use theta_play::rules::{AnteType, Move, Structure, Table};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn main() {
    let street = std::env::args().nth(1).unwrap_or_else(|| "turn".into());
    let structure = Structure {
        stack: 20000,
        small_blind: 100,
        big_blind: 200,
        ante: 0,
        ante_type: AnteType::None,
    };
    let b = parse_board("Kh7d2c5s9h").unwrap();
    let h = parse_board("AsAdQcQd").unwrap();
    let mut t = Table::new(
        structure,
        0,
        [[h[0], h[1]], [h[2], h[3]]],
        [b[0], b[1], b[2], b[3], b[4]],
    );
    // Button (seat 0) opens to 2.5bb, the big blind calls; checks through to the street.
    let mut moves = vec![Move::RaiseTo(500), Move::Call, Move::Check, Move::Check];
    if street == "river" {
        moves.extend([Move::Check, Move::Check]);
    }
    for m in moves {
        t.apply(m).unwrap();
    }
    let ranges = [
        Range::parse(BTN_OPEN).unwrap().0,
        Range::parse(BB_DEF).unwrap().0,
    ];
    let t0 = Instant::now();
    let mut e = ExactGame::build(&t, [&ranges[0], &ranges[1]], &[], false).unwrap();
    let build_s = t0.elapsed().as_secs_f64();
    let ex = e.solve(0.5, 2000, None).unwrap().average;
    let total_s = t0.elapsed().as_secs_f64();
    println!(
        "{{\"street\":\"{street}\",\"build_s\":{build_s:.4},\"total_s\":{total_s:.4},\"iterations\":{},\"exploitability_pct\":{ex:.5},\"memory_mb\":{}}}",
        e.game.iteration,
        e.game.memory_bytes() >> 20
    );
}
