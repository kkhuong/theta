//! Bunching on a suit-reduced tree: the reported gain against the true one, the same answer written out on the full
//! tree (`results/bunching_suit_twins_2026-12-24/README.md`).
//!
//!   cargo run --release -p theta-api --example bunching_twins -- weights
//!   cargo run --release -p theta-api --example bunching_twins -- hu <iterations> <method> <counting> <folded> <board>...
//!   cargo run --release -p theta-api --example bunching_twins -- three <iterations> <folded> <board>...
//!
//! `weights`: the largest gap between the weights of a dead set and of its suit twins. `hu`: BTN vs BB, 20bb, BB ante 1bb
//! (BTN opens to 2bb, the BB calls: pot 5.5bb, 17bb behind), 1bb = 10 chips; bets 50 % and all-in. `three`: CO, BTN, BB,
//! pot 30, 100 behind, bet 50 % and all-in, no ante modelled. `counting`: `auto`, or a number of deals. `folded`: the
//! first so many of the default 8-max 20bb table's players in the BTN-BB pot (six in all).

use serde_json::json;
use std::time::Instant;
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::{card_str, parse_board, Card};
use theta_postflop::multiway::showdown::{combo_cards_table, combo_table, Kind};
use theta_postflop::multiway::tree::{swap_card, Node as Node3};
use theta_postflop::multiway::Game as Game3;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const RANGES: &str = include_str!("../../../results/bunching_2026-12-14/btn_bb_ranges.txt");
const R1: &str = "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s";
const R2: &str = "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s";
const R3: &str = "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo";

fn seat_range(seat: &str) -> Range {
    let line = RANGES
        .lines()
        .find_map(|l| l.strip_prefix(&format!("20 {seat} ")))
        .expect("the seat's range");
    Range::parse(line).unwrap()
}

fn folded(k: usize) -> Vec<Range> {
    default_folded("8max", &["BTN", "BB"], 20.0)
        .unwrap()
        .0
        .into_iter()
        .take(k)
        .map(|x| x.1)
        .collect()
}

fn counting(s: &str) -> Counting {
    s.parse().map(Counting::Sampled).unwrap_or(Counting::Auto)
}

fn hu(iterations: usize, method: BunchingMethod, count: Counting, k: usize, board: &str) {
    let sizes = StreetSizes {
        bet: vec![50.0],
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 55.0,
        eff_stack: 170.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = sizes.clone();
        }
    }
    let b = Bunching::build(&folded(k), &cfg.board, method, count).unwrap();
    let (oop, ip) = (seat_range("BB"), seat_range("BTN"));
    let mut g = Game::with_options(
        cfg,
        [&oop, &ip],
        BuildOptions {
            compressed: false,
            isomorphic: true,
        },
    )
    .unwrap();
    let reduced = g.is_isomorphic();
    let t = Instant::now();
    g.set_bunching(&b).unwrap();
    let weights = t.elapsed().as_secs_f64();
    let t = Instant::now();
    for _ in 0..iterations {
        g.iterate();
    }
    let secs = t.elapsed().as_secs_f64();
    let (said, ev) = (g.exploitability_fast().0 / 0.55, g.ev_fast()[0]);
    g.expand_isomorphic();
    let (gain, ev2) = (g.exploitability_fast().0 / 0.55, g.ev_fast()[0]);
    println!(
        "hu {board} {method:?} {k} folded, {iterations} iterations, reduced {reduced}: reported {said:.5} % of the pot, true {gain:.5} %, gap {:.6}; BB EV {ev:.5} / {ev2:.5} chips; weights {weights:.2} s, solve {secs:.1} s",
        gain - said
    );
}

/// The reduced 3-way tree's strategies into the full tree; `to[c]` names card `c` of the full tree in the reduced one.
fn write_out(small: &Game3, src: &Node3, dst: &mut Node3, to: &[Card; 52]) {
    match (src, dst) {
        (Node3::Action(s), Node3::Action(d)) => {
            let (cc, ct) = (combo_cards_table(), combo_table());
            let hands = &small.ctx.hands[s.player];
            let perm: Vec<usize> = hands
                .iter()
                .map(|&c| {
                    let (a, b) = cc[c as usize];
                    let t = ct[to[a as usize] as usize][to[b as usize] as usize];
                    hands
                        .iter()
                        .position(|&x| x as usize == t as usize)
                        .expect("a twin in the range")
                })
                .collect();
            for (from, into) in s
                .strat_sum
                .chunks_exact(perm.len())
                .zip(d.strat_sum.chunks_exact_mut(perm.len()))
            {
                for (x, &q) in into.iter_mut().zip(&perm) {
                    *x = from[q];
                }
            }
            for (x, y) in s.children.iter().zip(d.children.iter_mut()) {
                write_out(small, x, y, to);
            }
        }
        (Node3::Chance(s), Node3::Chance(d)) => {
            let d = &mut **d;
            assert!(d.iso.is_empty());
            for (y, &card) in d.children.iter_mut().zip(d.cards.iter()) {
                let x = to[card as usize];
                if let Some(i) = s.cards.iter().position(|&c| c == x) {
                    write_out(small, &s.children[i], y, to);
                } else {
                    let &(_, rep, sw) =
                        s.iso.iter().find(|m| m.0 == x).expect("a twin of the card");
                    write_out(
                        small,
                        &s.children[rep as usize],
                        y,
                        &to.map(|c| swap_card(c, sw as usize)),
                    );
                }
            }
        }
        _ => {}
    }
}

fn three(iterations: usize, k: usize, board: &str) {
    let b = Bunching::new(
        &folded(k),
        &parse_board(board).unwrap(),
        BunchingMethod::Marginal,
    )
    .unwrap();
    let make = |iso: bool| {
        let args = json!({
            "board": board, "pot": 30, "isomorphism": iso,
            "players": [{"name": "A", "stack": 100, "range": R1}, {"name": "B", "stack": 100, "range": R2}, {"name": "C", "stack": 100, "range": R3}],
            "bets": {"bet": [50], "raise": [], "allin": true},
        });
        let p = theta_api::postflop::multiway::parse(&args).unwrap();
        let mut g = Game3::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 12 << 30).unwrap();
        g.set_bunching(k, &|m| b.rho_mask(m)).unwrap();
        g
    };
    let mut small = make(true);
    let reduced = small.ctx.cfg.iso_swaps.iter().any(|&s| s);
    let t = Instant::now();
    for _ in 0..iterations {
        small.iterate();
    }
    let secs = t.elapsed().as_secs_f64();
    let mut full = make(false);
    let same: [Card; 52] = std::array::from_fn(|c| c as Card);
    write_out(&small, &small.root, &mut full.root, &same);
    let pct = |g: &[f64]| {
        g.iter()
            .map(|x| format!("{:.5}", x / 0.3))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ((e0, g0), (e1, g1)) = (small.exploitability(), full.exploitability());
    println!(
        "three {board} {k} folded, {iterations} iterations, reduced {reduced}: gains reported {} % of the pot, true {} %; EVs {e0:.5?} / {e1:.5?} chips; solve {secs:.1} s",
        pct(&g0),
        pct(&g1)
    );
}

/// Every suit renaming that keeps the flop with the dead cards, on random dead sets.
fn weights() {
    for board in ["Qs7s2h", "Qh7h5h", "KsKd5h", "Kh7d2c", "7s7d7h"] {
        let cards = parse_board(board).unwrap();
        let flop = cards.iter().fold(0u64, |m, &c| m | 1 << c);
        for (k, method) in [
            (1, BunchingMethod::Marginal),
            (3, BunchingMethod::Marginal),
            (3, BunchingMethod::Exact),
            (4, BunchingMethod::Marginal),
            (5, BunchingMethod::Marginal),
            (6, BunchingMethod::Marginal),
            (6, BunchingMethod::Exact),
        ] {
            let b = Bunching::new(&folded(k), &cards, method).unwrap();
            let most = if method == BunchingMethod::Exact {
                6
            } else {
                4
            };
            let mut rng = 7u64;
            let (mut worst, mut pairs, mut at) = (0.0f64, 0u64, String::new());
            let mut other_bits = 0u64;
            for i in 0..40_000 {
                let mut dead = 0u64;
                while dead.count_ones() < 1 + i % most {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    dead |= (1u64 << (rng % 52)) & !flop;
                }
                let all = dead | flop;
                for p in 0..256usize {
                    let to = [p & 3, p >> 2 & 3, p >> 4 & 3, p >> 6];
                    if to.iter().fold(0, |m, &s| m | 1 << s) != 15 {
                        continue;
                    }
                    let other = (0..52)
                        .filter(|c| all >> c & 1 == 1)
                        .fold(0u64, |m, c| m | 1 << (c / 4 * 4 + to[c % 4]));
                    if other & flop != flop || other == all {
                        continue;
                    }
                    let (x, y) = (b.rho_mask(dead), b.rho_mask(other & !flop));
                    pairs += 1;
                    other_bits += (x.to_bits() != y.to_bits()) as u64;
                    if (x / y - 1.0).abs() > worst {
                        worst = (x / y - 1.0).abs();
                        at = (0..52)
                            .filter(|c| dead >> c & 1 == 1)
                            .map(|c| card_str(c as Card))
                            .collect();
                    }
                }
            }
            println!("weights {board} {k} folded {method:?}: {pairs} twins, {other_bits} with other bits, largest gap {:.4} % ({at})", worst * 100.0);
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("weights") => weights(),
        Some("hu") => a[5..].iter().for_each(|x| hu(a[1].parse().unwrap(), BunchingMethod::parse(&a[2]).unwrap(), counting(&a[3]), a[4].parse().unwrap(), x)),
        Some("three") => a[3..].iter().for_each(|x| three(a[1].parse().unwrap(), a[2].parse().unwrap(), x)),
        _ => eprintln!("weights | hu <iterations> <method> <counting> <folded> <board>... | three <iterations> <folded> <board>..."),
    }
}
