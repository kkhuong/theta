//! Memory and speed of the full tree vs the suit-isomorphic build on one flop.
//!
//! `cargo run --release -p theta-postflop --example bench_iso -- <board> <full|skip|iso> [compressed] [iterations]`
//! (`full`: `Game::new`, every card walked; `skip`: `Game::new` + `set_fast_isomorphism`, the
//! pre-2026-12-14 scheme; `iso`: `Game::with_options`, isomorphic build). Ranges and tree: the
//! theta-check flop spots (BB defend vs BTN open, pot 1000, stack 3500, 75 % + all-in, cap 2).
//! Run under `/usr/bin/time -l` for the peak resident size.

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::{Game, StreetSizes, TreeConfig};

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let board = a.first().map(String::as_str).unwrap_or("Ks7s2h");
    let mode = a.get(1).map(String::as_str).unwrap_or("iso");
    let compressed = a.get(2).is_some_and(|x| x == "compressed" || x == "1");
    let iters: u32 = a.get(3).and_then(|x| x.parse().ok()).unwrap_or(20);
    let sizes = StreetSizes { bet: vec![75.0], raise: vec![], reraise: vec![], donk: None, allin: true };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: 3500.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = sizes.clone();
        }
    }
    let (o, i) = (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap());
    let est = theta_postflop::estimate::estimate(&cfg, [&o, &i], 0, 0.3).unwrap();
    let t0 = Instant::now();
    let mut g = Game::with_options(cfg, [&o, &i], BuildOptions { compressed, isomorphic: mode == "iso" }).unwrap();
    g.set_fast_isomorphism(mode == "skip");
    let build = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    for _ in 0..iters {
        g.iterate();
    }
    let per = t0.elapsed().as_secs_f64() / iters as f64;
    let (e, _) = g.exploitability_fast();
    let ev = g.ev_fast();
    println!(
        "{board} {mode} compressed={compressed}: storage {} MB, estimate {} MB (isomorphic {} MB), build {build:.2} s, {per:.3} s/iteration, \
         exploitability {:.4} % pot after {iters}, OOP EV {:.4}",
        g.storage_bytes() >> 20,
        (if compressed { est.bytes_compressed } else { est.bytes_uncompressed }) >> 20,
        (if compressed { est.bytes_isomorphic_compressed } else { est.bytes_isomorphic }) >> 20,
        100.0 * e / 1000.0,
        ev[0]
    );
}
