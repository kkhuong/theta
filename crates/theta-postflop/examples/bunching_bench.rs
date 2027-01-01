//! Bunching: accuracy, time and memory of the weight models, and the effect on BTN vs BB
//! (results/bunching_2026-12-14.md).
//!
//!   cargo run --release -p theta-postflop --example bunching_bench -- rho [samples]
//!   cargo run --release -p theta-postflop --example bunching_bench -- solve <ranges file> [spot ...]
//!
//! `rho`: the folded players of BTN vs BB at 8-max (default table, 20 and 100bb; U8 U7 LJ HJ CO
//! first in, SB facing the open), the first 2, 3, 4 and all 6 of them, on Kh7d2c: `rho` of 400
//! random 6-card dead sets (both hands, turn, river) from each model against Monte Carlo
//! (rejection sampling of the folded hands, as HRC deals), and the separable model's prediction
//! from 2- and 4-card weights against the 6-card count.
//!
//! `solve`: BTN vs BB single-raised pots at 20 and 100bb (ranges from GTO Wizard's 8-max trees,
//! `btn_bb_ranges.txt` written by theta-library's example bunching_folds), river and turn,
//! bets 33 / 75 % + all-in, solved to 0.05 % of the pot without bunching and with each model.

use theta_runtime::error::Error;
use std::time::Instant;

use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::{parse_board, Card};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn binom(n: u64, k: u64) -> f64 {
    (0..k).map(|i| (n - i) as f64 / (i + 1) as f64).product()
}

/// Monte Carlo `rho` of each dead set: deal every folded player a hand from its range
/// (independently), keep the deal when the hands are disjoint and miss the flop.
fn monte_carlo(folded: &[Range], flop: u64, dead: &[u64], samples: u64) -> (Vec<f64>, f64) {
    use rayon::prelude::*;
    let tables: Vec<(Vec<f64>, Vec<u64>)> = folded
        .iter()
        .map(|r| {
            let mut cum = vec![];
            let mut masks = vec![];
            let mut s = 0.0;
            for a in 0..52u8 {
                for b in 0..a {
                    let m = 1u64 << a | 1 << b;
                    let w = r.0[theta_postflop::cards::combo_index(a, b)] as f64;
                    if w > 0.0 && m & flop == 0 {
                        s += w;
                        cum.push(s);
                        masks.push(m);
                    }
                }
            }
            (cum, masks)
        })
        .collect();
    let threads = rayon::current_num_threads() as u64;
    let per = samples / threads;
    let (hits, kept): (Vec<Vec<u64>>, Vec<u64>) = (0..threads)
        .into_par_iter()
        .map(|t| {
            let mut rng = Rng(0x2545_F491_4F6C_DD1D ^ (t + 7).wrapping_mul(0x94D0_49BB_1331_11EB));
            let mut hits = vec![0u64; dead.len()];
            let mut kept = 0u64;
            'outer: for _ in 0..per {
                let mut used = 0u64;
                for (cum, masks) in &tables {
                    let x = rng.unit() * cum[cum.len() - 1];
                    let i = cum.partition_point(|&c| c <= x).min(cum.len() - 1);
                    if used & masks[i] != 0 {
                        continue 'outer;
                    }
                    used |= masks[i];
                }
                kept += 1;
                for (h, &d) in hits.iter_mut().zip(dead) {
                    if used & d == 0 {
                        *h += 1;
                    }
                }
            }
            (hits, kept)
        })
        .unzip();
    let kept: u64 = kept.iter().sum();
    let k = folded.len() as u64;
    let rho = (0..dead.len())
        .map(|i| {
            let p = hits.iter().map(|h| h[i]).sum::<u64>() as f64 / kept as f64;
            let nd = dead[i].count_ones() as u64;
            p / (binom(49 - nd, 2 * k) / binom(49, 2 * k))
        })
        .collect();
    (rho, kept as f64)
}

fn rho_mode(samples: u64) {
    let flop = parse_board("Kh7d2c").unwrap();
    let flop_mask = flop.iter().fold(0u64, |m, &c| m | 1 << c);
    let mut rng = Rng(12345);
    // 400 random 6-card dead sets: (h, g, turn, river) = cards 0-1, 2-3, 4, 5.
    let mut sets: Vec<[Card; 6]> = vec![];
    while sets.len() < 400 {
        let mut c = [0u8; 6];
        let mut m = flop_mask;
        for x in c.iter_mut() {
            loop {
                let v = (rng.next() % 52) as u8;
                if m & 1 << v == 0 {
                    m |= 1 << v;
                    *x = v;
                    break;
                }
            }
        }
        sets.push(c);
    }
    let masks: Vec<u64> = sets.iter().map(|c| c.iter().fold(0u64, |m, &x| m | 1 << x)).collect();
    for depth in [20.0, 100.0] {
        let (folded, d) = default_folded("8max", &["BTN", "BB"], depth).unwrap();
        println!("## {d}bb, BTN vs BB, folded {:?}, flop Kh7d2c, {} random 6-card dead sets", folded.iter().map(|f| f.0.clone()).collect::<Vec<_>>(), sets.len());
        println!("| folded | model | mean abs(rho - MC) | max | mean abs(rho - 1) (effect) | build s | tables MB |");
        println!("|---|---|---|---|---|---|---|");
        for k in [2usize, 3, 4, 6] {
            let ranges: Vec<Range> = folded[..k].iter().map(|f| f.1.clone()).collect();
            let t0 = Instant::now();
            let (mc, kept) = monte_carlo(&ranges, flop_mask, &masks, samples);
            let mc_secs = t0.elapsed().as_secs_f64();
            let se = (1.0 / kept).sqrt() * 2.0; // ~relative SE for p ~ 0.2
            let row = |name: &str, got: &[f64], secs: f64, mb: f64| {
                let err: Vec<f64> = got.iter().zip(&mc).map(|(a, b)| (a - b).abs()).collect();
                let eff: f64 = mc.iter().map(|x| (x - 1.0).abs()).sum::<f64>() / mc.len() as f64;
                println!(
                    "| {k} | {name} | {:.4} | {:.4} | {:.4} | {:.2} | {:.0} |",
                    err.iter().sum::<f64>() / err.len() as f64,
                    err.iter().cloned().fold(0.0, f64::max),
                    eff,
                    secs,
                    mb
                );
            };
            row(&format!("no bunching (rho = 1); MC {:.1e} kept deals, SE ~{se:.4}, {mc_secs:.1}s", kept), &vec![1.0; mc.len()], 0.0, 0.0);
            for g in [3usize, 2, 1] {
                if g > k && g != 3 {
                    continue;
                }
                let t0 = Instant::now();
                let b = Bunching::with_groups(&ranges, &flop, BunchingMethod::Exact, g).unwrap();
                let secs = t0.elapsed().as_secs_f64();
                let got: Vec<f64> = masks.iter().map(|&m| b.rho_mask(m)).collect();
                let name = if b.is_exact_count() { "exact count".to_string() } else { format!("groups {:?}", b.groups()) };
                row(&format!("{name} (6-card table)"), &got, secs, b.memory_bytes() as f64 / 1e6);
                if g == 3 {
                  for counting in [Counting::Groups(3), Counting::Sampled(2_000_000), Counting::Sampled(8_000_000)] {
                    // The separable model from <= 4-card weights.
                    let t0 = Instant::now();
                    let s = Bunching::build(&ranges, &flop, BunchingMethod::Separable, counting).unwrap();
                    let secs = t0.elapsed().as_secs_f64();
                    let got: Vec<f64> = sets
                        .iter()
                        .map(|c| {
                            let bm = 1u64 << c[4] | 1 << c[5];
                            let rb = s.rho_mask(bm);
                            let one = |x: Card| s.rho_mask(bm | 1 << x) / rb;
                            let two = |x: Card, y: Card| s.rho_mask(bm | 1 << x | 1 << y) / rb;
                            let kxy = |x: Card, y: Card| two(x, y) / (one(x) * one(y)) - 1.0;
                            let cross: f64 = [c[0], c[1]].iter().flat_map(|&x| [c[2], c[3]].map(move |y| (x, y))).map(|(x, y)| kxy(x, y)).sum();
                            rb * two(c[0], c[1]) * two(c[2], c[3]) * (1.0 + cross)
                        })
                        .collect();
                    let how = match s.counting() {
                        Counting::Sampled(n) => format!("sampled {n:.1e} deals"),
                        _ if s.is_exact_count() => "exact count".to_string(),
                        _ => format!("groups {:?}", s.groups()),
                    };
                    row(&format!("separable model, {how}"), &got, secs, s.memory_bytes() as f64 / 1e6);
                    if counting == Counting::Groups(3) {
                        let got: Vec<f64> = sets
                            .iter()
                            .map(|c| {
                                let bm = 1u64 << c[4] | 1 << c[5];
                                let rb = s.rho_mask(bm);
                                let two = |x: Card, y: Card| s.rho_mask(bm | 1 << x | 1 << y) / rb;
                                rb * two(c[0], c[1]) * two(c[2], c[3])
                            })
                            .collect();
                        row(&format!("marginal model (K = 0), {how}"), &got, secs, s.memory_bytes() as f64 / 1e6);
                    }
                  }
                }
            }
        }
        println!();
    }
}

struct Res {
    value: f64,
    expl: f64,
    iters: u32,
    secs: f64,
    prep: f64,
    mb: f64,
    oop: Vec<(String, f64)>,
    ip: Vec<(String, f64)>,
}

fn freqs(g: &Game, path: &str) -> Vec<(String, f64)> {
    // Average strategy at `path` (works on 16-bit storage and isomorphic trees).
    let Ok((p, st)) = g.strategy_at(path) else { return vec![] };
    let Ok(Node::Action(a)) = theta_postflop::tree::find(&g.root, path) else { return vec![] };
    let n = g.t.hands[p].len();
    let w = &g.t.weights[p];
    let tw: f64 = w.iter().map(|&x| x as f64).sum();
    a.actions
        .iter()
        .enumerate()
        .map(|(k, act)| (act.token(), (0..n).map(|h| st[k * n + h] as f64 * w[h] as f64).sum::<f64>() / tw))
        .collect()
}

fn solve(board: &str, pot: f64, stack: f64, oop: &Range, ip: &Range, bun: Option<(&[Range], BunchingMethod, Counting)>, target: f64) -> Result<Res, Error> {
    // Flop: one size (75 %) + all-in and 16-bit storage, to stay under ~1 GB.
    let flop = board.len() == 6;
    let bets = if flop { vec![75.0] } else { vec![33.0, 75.0] };
    let sizes = StreetSizes { bet: bets, raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot,
        eff_stack: stack,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 0.01,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    let mut g = Game::with_options(cfg, [oop, ip], BuildOptions { compressed: flop, isomorphic: true })?;
    let t0 = Instant::now();
    let mut mb = 0.0;
    if let Some((f, m, groups)) = bun {
        let b = Bunching::build(f, &g.cfg.board, m, groups)?;
        g.set_bunching(&b)?;
        mb = (b.memory_bytes() + g.bunching().unwrap().memory_bytes()) as f64 / 1e6;
    }
    let prep = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    let mut it = 0;
    let mut expl = f64::MAX;
    while it < 3000 {
        g.iterate();
        it += 1;
        if it % 10 == 0 {
            expl = g.exploitability_fast().0;
            if expl <= target * pot {
                break;
            }
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let value = g.ev_fast()[0];
    let oopf = freqs(&g, "r:0");
    let ipf = freqs(&g, "r:0:c");
    Ok(Res { value, expl: 100.0 * expl / pot, iters: it, secs, prep, mb, oop: oopf, ip: ipf })
}

fn solve_mode(ranges_file: &str, want: &[String]) {
    let text = std::fs::read_to_string(ranges_file).unwrap();
    let get = |d: &str, who: &str| -> Range {
        let line = text.lines().find(|l| l.starts_with(&format!("{d} {who} "))).unwrap();
        Range::parse(&line[d.len() + who.len() + 2..]).unwrap()
    };
    // (name, depth, board, pot bb, behind bb): BTN opens to 2bb (20bb) / 2.5bb (100bb), BB
    // calls; BB ante 1bb in the pot (8-max, GTO Wizard's trees).
    let spots = [
        ("20bb river", "20", "Kh7d2c5s9h", 5.5, 18.0),
        ("20bb turn", "20", "Kh7d2c5s", 5.5, 18.0),
        ("100bb river", "100", "Kh7d2c5s9h", 6.5, 97.5),
        ("100bb turn", "100", "Kh7d2c5s", 6.5, 97.5),
        ("20bb river A-high", "20", "Ah8d4c6s2h", 5.5, 18.0),
        ("100bb turn low", "100", "8h6d3c2s", 6.5, 97.5),
        ("20bb flop", "20", "Kh7d2c", 5.5, 18.0),
        ("20bb flop A-high", "20", "Ah8d4c", 5.5, 18.0),
    ];
    for (name, d, board, pot, stack) in spots {
        if !want.is_empty() && !want.iter().any(|w| name.contains(w.as_str())) {
            continue;
        }
        let flop = board.len() == 6;
        if flop && want.is_empty() {
            continue;
        }
        let (oop, ip) = (get(d, "BB"), get(d, "BTN"));
        let (folded, _) = default_folded("8max", &["BTN", "BB"], d.parse().unwrap()).unwrap();
        let f: Vec<Range> = folded.iter().map(|x| x.1.clone()).collect();
        println!("## {name} {board}: BB (OOP) vs BTN, pot {pot}bb, behind {stack}bb, bets {} + all-in{}, 6 folded (U8 U7 LJ HJ CO, SB)", if flop { "75%" } else { "33/75%" }, if flop { ", 16-bit storage, to 0.2% of the pot" } else { ", to 0.05% of the pot" });
        println!("| model | OOP EV bb | change | expl % pot | iters | prep s | solve s | s/iter | bunching MB | BB root | BTN vs check |");
        println!("|---|---|---|---|---|---|---|---|---|---|---|");
        let base = solve(board, pot, stack, &oop, &ip, None, if flop { 0.002 } else { 0.0005 }).unwrap();
        let fmt = |v: &[(String, f64)]| v.iter().map(|(a, f)| format!("{a} {:.1}", 100.0 * f)).collect::<Vec<_>>().join(" ");
        let row = |nm: &str, r: &Res| {
            println!(
                "| {nm} | {:.4} | {:+.4} | {:.3} | {} | {:.2} | {:.2} | {:.4} | {:.0} | {} | {} |",
                r.value,
                r.value - base.value,
                r.expl,
                r.iters,
                r.prep,
                r.secs,
                r.secs / r.iters as f64,
                r.mb,
                fmt(&r.oop),
                fmt(&r.ip)
            )
        };
        row("none", &base);
        for (nm, m, g) in [
            ("separable, sampled 4e6 (default)", BunchingMethod::Separable, Counting::Auto),
            ("separable, groups 3+3", BunchingMethod::Separable, Counting::Groups(3)),
            ("separable, groups 1 x 6", BunchingMethod::Separable, Counting::Groups(1)),
            ("marginal, sampled 4e6", BunchingMethod::Marginal, Counting::Auto),
            ("exact weights, groups 3+3", BunchingMethod::Exact, Counting::Groups(3)),
        ] {
            if flop && (m == BunchingMethod::Exact || g == Counting::Groups(1)) {
                let e = theta_postflop::bunching::estimate_game(6, m, [oop.0.iter().filter(|&&x| x > 0.0).count(), ip.0.iter().filter(|&&x| x > 0.0).count()], 3);
                println!("| {nm} | skipped on the flop: {} |", e.refused.unwrap_or_else(|| "not run (memory and time)".into()));
                continue;
            }
            match solve(board, pot, stack, &oop, &ip, Some((&f, m, g)), if flop { 0.002 } else { 0.0005 }) {
                Ok(r) => row(nm, &r),
                Err(e) => println!("| {nm} | refused: {e} |"),
            }
        }
        // Exact count needs at most three folded players: the three latest (LJ.. no: HJ CO SB).
        let three: Vec<Range> = f[3..].to_vec();
        if flop {
            println!();
            continue;
        }
        for (nm, m) in [("3 folded (HJ CO SB) separable", BunchingMethod::Separable), ("3 folded (HJ CO SB) exact", BunchingMethod::Exact)] {
            match solve(board, pot, stack, &oop, &ip, Some((&three, m, Counting::Auto)), 0.0005) {
                Ok(r) => row(nm, &r),
                Err(e) => println!("| {nm} | refused: {e} |"),
            }
        }
        println!();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("rho") => rho_mode(args.get(1).map(|s| s.parse().unwrap()).unwrap_or(40_000_000)),
        Some("solve") => solve_mode(&args[1], &args[2..]),
        _ => eprintln!("usage: bunching_bench rho [samples] | solve <ranges file> [spot ...]"),
    }
}
