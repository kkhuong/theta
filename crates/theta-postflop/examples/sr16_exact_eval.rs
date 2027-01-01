//! BUGS.md rows 7 and 8 (results/sr16_exact_2026-12-22): the 16-bit storage's stochastic rounding with the dither
//! added in f32 (the default) against the exact rounding (`THETA_EXACT_DITHER`, `tree::sr16_exact`), 2-way and
//! 3-way; and the 3-way rows rounded to nearest (the default) against stochastically (`THETA_MULTIWAY_STOCHASTIC`).
//!
//!   cargo run --release -p theta-postflop --example sr16_exact_eval -- hu SPOT ITERATIONS     (turn_srp, flop_mono)
//!   cargo run --release -p theta-postflop --example sr16_exact_eval -- 3way river|turn MODE ITERATIONS
//!   cargo run --release -p theta-postflop --example sr16_exact_eval -- store
//!
//! hu: exploitability % of the pot every 10 iterations, f32 / 16-bit nearest / default (stochastic sums) / exact (BB vs BTN SRP, pot 1000,
//! no ante: the pot is all dead money; the ranges and trees of examples/stochastic_eval.rs). 3way MODE: f32,
//! nearest (the default), stochastic (sums, f32 dither), exact (sums, exact dither); the largest best-response gain
//! % of the pot at doubling iteration counts (chip EV, pot 10, 30 behind each, no rake, no antes or blinds; THREADS
//! solver threads, default 3). store: the rounding alone, ns per entry, default against exact.

use theta_runtime::error::Error;
use std::sync::Arc;
use theta_postflop::cards::parse_board;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::tree::{Caps, TreeConfig as Tree3, UNIT};
use theta_postflop::tree::StreetSizes;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{set_exact_dither, sr16_exact, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn hu(spot: &str, iters: u32) {
    let (board, stack, bets): (&str, f64, &[f64]) = match spot {
        "turn_srp" => ("Kh7d2c5s", 2000.0, &[33.0, 75.0]),
        "flop_mono" => ("Ks7s2s", 3500.0, &[75.0]),
        s => panic!("{s}"),
    };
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
    let names = ["f32", "i16_nearest", "i16_default", "i16_exact"];
    let mut rows = vec![vec![]; 4];
    for (m, row) in rows.iter_mut().enumerate() {
        theta_postflop::tree::set_stochastic_rounding_strategy_only(m != 1);
        set_exact_dither(m == 3);
        let mut g = Game::with_options(cfg.clone(), [&o, &i], BuildOptions { compressed: m >= 1, isomorphic: true }).unwrap();
        let (mut solve, mut t) = (0.0, std::time::Instant::now());
        while g.iteration < iters {
            g.iterate();
            if g.iteration.is_multiple_of(10) {
                solve += t.elapsed().as_secs_f64();
                row.push(100.0 * g.exploitability_fast().0 / g.cfg.pot);
                t = std::time::Instant::now();
            }
        }
        eprintln!("{spot} {}: {:.2} s iterating ({:.2} ms per iteration)", names[m], solve, 1000.0 * solve / iters as f64);
    }
    println!("iteration\t{}", names.join("\t"));
    for (k, first) in rows[0].iter().enumerate() {
        println!("{}\t{:.5}\t{:.5}\t{:.5}\t{:.5}", 10 * (k + 1), first, rows[1][k], rows[2][k], rows[3][k]);
    }
}

struct Chips;

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

const RANGES3: [&str; 3] = [
    "88-22,A9s-A2s,K9s+,Q9s+,J8s+,T8s+,97s+,86s+,76s,65s,54s,ATo-A8o,KTo+,QTo+,JTo",
    "77+,A8s+,A5s,A4s,KTs+,QTs+,JTs,T9s,ATo+,KJo+",
    "TT-55,AQs-ATs,KJs+,QJs,JTs,T9s,98s,AQo,AJo",
];

fn three(name: &str, mode: &str, most: u32) {
    let (pot, behind) = (10.0, 30.0);
    let board = match name {
        "river" => "Ks7d2c9h4s",
        "turn" => "Ks7d2c9h",
        _ => panic!("river or turn"),
    };
    let compress = mode != "f32";
    theta_postflop::multiway::tree::set_stochastic_rounding(mode == "stochastic" || mode == "exact");
    set_exact_dither(mode == "exact");
    assert!(["f32", "nearest", "stochastic", "exact"].contains(&mode), "f32|nearest|stochastic|exact");
    let threads = std::env::var("THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().expect("pool");
    let ranges: Vec<Vec<f32>> = RANGES3.iter().map(|r| Range::parse(r).unwrap().0.to_vec()).collect();
    let b = (behind * UNIT as f64) as i64;
    let pay = PayoffModel { value: Arc::new(Chips), seat: vec![0, 1, 2], behind: vec![b; 3], pot: (pot * UNIT as f64) as i64, before: Default::default(), rake: None, baseline: vec![behind; 3] };
    let menu = StreetSizes { bet: vec![33.0, 75.0], raise: vec![60.0], allin: true, ..Default::default() };
    let config = Tree3 {
        board: parse_board(board).unwrap(),
        pot: pay.pot,
        stacks: pay.behind.clone(),
        menus: vec![[menu.clone(), menu.clone(), menu]; 3],
        cap: 3,
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: Caps::default(),
        round_to: 1,
        chip: theta_postflop::multiway::tree::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [true; 6],
    };
    pool.install(|| {
        let mut game = theta_postflop::multiway::solver::Game::new_with(config, &ranges, &pay, Kind::Fast, 3 << 30, Some(compress)).expect("game");
        eprintln!("{name} {board} {mode}: {:.0} MB", game.memory_bytes as f64 / 1048576.0);
        let (mut solve, mut t) = (0.0, std::time::Instant::now());
        let mut next = 50.min(most);
        while game.iterations < most {
            game.iterate();
            if game.iterations == next {
                solve += t.elapsed().as_secs_f64();
                let gain = game.exploitability().1.into_iter().fold(0.0, f64::max);
                println!("{name}\t{mode}\t{next}\t{:.5}\t{:.2}", 100.0 * gain / pot, solve);
                next = (next * 2).min(most);
                t = std::time::Instant::now();
            }
        }
    });
}

/// tree.rs's `dither` (crate-private), copied for the timing: the same multiply and shift.
#[inline]
fn dither(seed: u64, i: usize) -> f32 {
    let z = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xD1B5_4A32_D192_ED03);
    (z >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
}

fn store() {
    // The two rounding loops of `Packed::store_strat` (tree.rs `sr_fill_u16`) on 4096 rows of 1081 entries (a
    // turn decision's hands), each row 50 times: ns per entry, default (f32 sum) against exact (`sr16_exact`).
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let rows: Vec<Vec<f32>> = (0..4096)
        .map(|_| {
            (0..1081)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    (x >> 40) as f32
                })
                .collect()
        })
        .collect();
    let mut dst = vec![0u16; 1081];
    for exact in [false, true, false, true] {
        let t = std::time::Instant::now();
        for rep in 0..50u64 {
            for r in &rows {
                let r = std::hint::black_box(r);
                let scale = r.iter().fold(0.0f32, |m, &v| m.max(v));
                let enc = u16::MAX as f32 / scale;
                let seed = rep.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ scale.to_bits() as u64;
                if exact {
                    for (i, (d, &v)) in dst.iter_mut().zip(r).enumerate() {
                        *d = sr16_exact(v, enc, dither(seed, i)).clamp(0.0, 65535.0) as u16;
                    }
                } else {
                    for (i, (d, &v)) in dst.iter_mut().zip(r).enumerate() {
                        *d = (v * enc + dither(seed, i)).floor().clamp(0.0, 65535.0) as u16;
                    }
                }
                std::hint::black_box(&dst);
            }
        }
        let ns = t.elapsed().as_secs_f64() * 1e9 / (50.0 * 4096.0 * 1081.0);
        println!("store_strat\t{}\t{ns:.3} ns per entry", if exact { "exact" } else { "default" });
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "hu" => hu(&a[1], a[2].parse().unwrap()),
        "3way" => three(&a[1], &a[2], a[3].parse().unwrap()),
        "store" => store(),
        s => panic!("hu|3way|store, not {s}"),
    }
}
