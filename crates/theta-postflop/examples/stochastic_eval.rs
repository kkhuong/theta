//! Stochastic rounding in theta's 16-bit storage: exploitability (% pot) every 10 iterations with
//! f32 storage, 16-bit with round-to-nearest (`THETA_STOCHASTIC_ROUNDING=0`), 16-bit with reproducible stochastic
//! rounding of everything (`tree::set_stochastic_rounding`, as GTOpen's CPU arenas do) and of the strategy sums only
//! (the default since 2026-12-20, results/sr16_default_2026-12-20).
//!
//!   cargo run --release -p theta-postflop --example stochastic_eval -- SPOT ITERATIONS

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (board, stack, bets): (&str, f64, &[f64]) = match args[0].as_str() {
        "river_srp" => ("Kh7d2c5s9h", 2000.0, &[33.0, 75.0]),
        "turn_srp" => ("Kh7d2c5s", 2000.0, &[33.0, 75.0]),
        "flop_small" => ("Kh7d2c", 3500.0, &[75.0]),
        "flop_mono" => ("Ks7s2s", 3500.0, &[75.0]),
        s => panic!("{s}"),
    };
    let iters: u32 = args[1].parse().unwrap();
    let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: stack,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        ..Default::default()
    };
    let (o, i) = (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap());
    println!("iteration\tf32\ti16_round\ti16_stochastic\ti16_stochastic_strategy_only");
    let mut rows = vec![vec![]; 4];
    for (m, row) in rows.iter_mut().enumerate() {
        theta_postflop::tree::set_stochastic_rounding(m == 2);
        if m == 3 {
            theta_postflop::tree::set_stochastic_rounding_strategy_only(true);
        }
        let mut g = Game::with_options(cfg.clone(), [&o, &i], BuildOptions { compressed: m >= 1, isomorphic: true }).unwrap();
        let t = std::time::Instant::now();
        while g.iteration < iters {
            g.iterate();
            if g.iteration % 10 == 0 {
                row.push(100.0 * g.exploitability_fast().0 / g.cfg.pot);
            }
        }
        eprintln!("mode {m}: {:.1} s", t.elapsed().as_secs_f64());
    }
    for k in 0..rows[0].len() {
        println!("{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}", 10 * (k + 1), rows[0][k], rows[1][k], rows[2][k], rows[3][k]);
    }
}
