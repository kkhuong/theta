//! Suit isomorphism on paired and trips flops (GTOpen 1.50.0 / PR 213's question; theta has had it since its
//! isomorphic build compares the board ranks of two suits): memory and time per iteration of the reduced tree
//! against the full one, and their exploitability after the same iterations.
//!
//! `cargo run --release -p theta-postflop --example iso_bench -- [iterations] [boards...]`
//! Default boards: 7c7dAh (paired rainbow), 7c7d7h (trips), KsKd5h (paired rainbow), Ks7d2c (unpaired rainbow, no
//! symmetry: the control). Tree: BB defend vs BTN open (gpu_bench's ranges), pot 1000, stack 3500, one 75 % bet per
//! street and a 100 % raise, cap 2. No ante: the spot starts on the flop with the pot as given.

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let iters: usize = a.first().and_then(|x| x.parse().ok()).unwrap_or(60);
    let boards: Vec<String> = if a.len() > 1 { a[1..].to_vec() } else { ["7c7dAh", "7c7d7h", "KsKd5h", "Ks7d2c"].map(String::from).to_vec() };
    for board in boards {
        let mut cfg = TreeConfig { board: parse_board(&board).unwrap(), pot: 1000.0, eff_stack: 3500.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for s in 0..3 {
                cfg.sizes[p][s] = StreetSizes { bet: vec![75.0], raise: vec![100.0], reraise: vec![], donk: None, allin: false };
            }
        }
        let ranges = [Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap()];
        let mut line = format!("{board}:");
        let mut expl = vec![];
        for isomorphic in [false, true] {
            let t0 = Instant::now();
            let mut g = Game::with_options(cfg.clone(), [&ranges[0], &ranges[1]], BuildOptions { compressed: false, isomorphic }).unwrap();
            let build = t0.elapsed().as_secs_f64();
            let bytes = g.storage_bytes();
            let t0 = Instant::now();
            for _ in 0..iters {
                g.iterate();
            }
            let t = t0.elapsed().as_secs_f64();
            let e = g.exploitability_fast().0 / cfg.pot * 100.0;
            expl.push(e);
            line.push_str(&format!(
                " {} {:.0} MB, build {:.2} s, {:.1} ms/iteration, exploitability {:.4} % pot;",
                if isomorphic { "reduced" } else { "full" },
                bytes as f64 / 1e6,
                build,
                1e3 * t / iters as f64,
                e
            ));
        }
        println!("{line} difference {:.2e} % pot ({iters} iterations, {} threads)", (expl[0] - expl[1]).abs(), rayon::current_num_threads());
    }
}
