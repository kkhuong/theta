//! Low-bit river storage, emulated: exploitability (% pot) every 10 iterations of DCFR+ last iterate (no strategy
//! sums) with the river decisions' regrets re-stored after every iteration in a narrower format, with reproducible
//! stochastic rounding (unbiased). The kernel updates each decision's regrets once per iteration (on its player's
//! traversal), so re-storing after each iteration is what a stored format of that width does. Speed-pass item 1
//! (results/speed_pass_2026-12-17): which format the GTO Wizard-exact flop tree (99.4 % of its entries on the river)
//! could be stored in.
//!
//!   cargo run --release -p theta-postflop --example mem_eval -- SPOT ITERATIONS FORMAT[,FORMAT...] [STREETS]
//!
//! FORMAT: dcfr (f32, average strategy: the reference), f32 (DCFR+ last iterate), q16 / q12 / q8 (linear, a scale per
//! row), log8 (8-bit logarithmic code, a scale per row: 1/16 octave steps), bfp8 (8 bits per entry and a power-of-two
//! scale per hand). STREETS: `river` (default) or `turn,river`.

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

#[inline]
fn dither(seed: u64, i: usize) -> f32 {
    let z = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xD1B5_4A32_D192_ED03);
    let z = z ^ (z >> 29);
    let z = z.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (z >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
}

/// Round `x / step` stochastically to an integer (unbiased), clamped to `max`.
#[inline]
fn sr(x: f32, step: f32, u: f32, max: f32) -> f32 {
    ((x / step + u).floor()).clamp(0.0, max) * step
}

fn quantise(fmt: &str, row: &mut [f32], n: usize, seed: u64) {
    match fmt {
        "q16" | "q12" | "q8" => {
            let levels = match fmt {
                "q16" => 65535.0,
                "q12" => 4095.0,
                _ => 255.0,
            };
            let m = row.iter().fold(0.0f32, |a, &x| a.max(x));
            if m == 0.0 {
                return;
            }
            let step = m / levels;
            for (i, x) in row.iter_mut().enumerate() {
                *x = sr(*x, step, dither(seed, i), levels);
            }
        }
        "log8" => {
            // code 0 = 0, code k (1..=255) = m * 2^(-(255 - k) / 16); between two codes: stochastic (unbiased).
            let m = row.iter().fold(0.0f32, |a, &x| a.max(x));
            if m == 0.0 {
                return;
            }
            let lo = m * (-(254.0f32) / 16.0).exp2();
            for (i, x) in row.iter_mut().enumerate() {
                let v = *x;
                if v <= 0.0 {
                    *x = 0.0;
                    continue;
                }
                let u = dither(seed, i);
                if v < lo {
                    *x = if u < v / lo { lo } else { 0.0 };
                    continue;
                }
                let k = ((v / m).log2() * 16.0).floor(); // <= 0
                let a = m * (k / 16.0).exp2();
                let b = m * ((k + 1.0) / 16.0).exp2();
                let b = b.min(m);
                *x = if b <= a { a } else if u < (v - a) / (b - a) { b } else { a };
            }
        }
        "bfp8" => {
            // Per hand: scale 2^e >= the hand's largest regret over the actions; 8-bit linear mantissas.
            let acts = row.len() / n;
            for h in 0..n {
                let m = (0..acts).fold(0.0f32, |a, k| a.max(row[k * n + h]));
                if m == 0.0 {
                    continue;
                }
                let s = m.log2().ceil().exp2();
                let step = s / 255.0;
                for k in 0..acts {
                    let i = k * n + h;
                    row[i] = sr(row[i], step, dither(seed, i), 255.0);
                }
            }
        }
        "fp8" => {
            let mut c = vec![0u8; row.len()];
            let sc = theta_postflop::fp8::encode(row, n, &mut c);
            theta_postflop::fp8::decode(&c, sc, row);
        }
        _ => panic!("format {fmt}"),
    }
}

fn walk(node: &mut Node, fmt: &str, streets: &[usize], it: u32, hands: [usize; 2]) {
    match node {
        Node::Action(a) => {
            if streets.contains(&a.board.len()) && !a.regrets.is_empty() {
                let seed = (a.id as u64) << 32 ^ it as u64 ^ 0x5DEE_CE66_D1CE_4E5B;
                let seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let n = hands[a.player];
                quantise(fmt, &mut a.regrets, n, seed);
            }
            a.children.iter_mut().for_each(|c| walk(c, fmt, streets, it, hands));
        }
        Node::Chance(c) => c.children_mut().iter_mut().for_each(|c| walk(c, fmt, streets, it, hands)),
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (board, stack, bets): (&str, f64, &[f64]) = match args[0].as_str() {
        "river_srp" => ("Kh7d2c5s9h", 2000.0, &[33.0, 75.0]),
        "turn_srp" => ("Kh7d2c5s", 2000.0, &[33.0, 75.0]),
        "flop_small" => ("Kh7d2c", 3500.0, &[75.0]),
        s => panic!("{s}"),
    };
    let iters: u32 = args[1].parse().unwrap();
    let fmts: Vec<&str> = args[2].split(',').collect();
    let streets: Vec<usize> = match args.get(3).map(|s| s.as_str()).unwrap_or("river") {
        "river" => vec![5],
        "turn,river" => vec![4, 5],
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
    let mut rows = vec![vec![]; fmts.len()];
    for (m, row) in rows.iter_mut().enumerate() {
        let fmt = fmts[m];
        let build = || Game::with_options(cfg.clone(), [&o, &i], BuildOptions { compressed: false, isomorphic: true }).unwrap();
        let mut g = if fmt == "compact" { theta_postflop::tree::build_compact(build) } else { build() };
        if fmt != "dcfr" {
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        }
        let hands = [g.t.hands[0].len(), g.t.hands[1].len()];
        let t = std::time::Instant::now();
        while g.iteration < iters {
            g.iterate();
            if !matches!(fmt, "dcfr" | "f32" | "compact") {
                let it = g.iteration;
                walk(&mut g.root, fmt, &streets, it, hands);
            }
            if g.iteration % 10 == 0 {
                row.push(100.0 * g.exploitability_fast().0 / g.cfg.pot);
            }
        }
        eprintln!("{fmt}: {:.1} s", t.elapsed().as_secs_f64());
    }
    println!("iteration\t{}", fmts.join("\t"));
    for k in 0..rows[0].len() {
        let cols: Vec<String> = rows.iter().map(|r| format!("{:.4}", r[k])).collect();
        println!("{}\t{}", 10 * (k + 1), cols.join("\t"));
    }
}
