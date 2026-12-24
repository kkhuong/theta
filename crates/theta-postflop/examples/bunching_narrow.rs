//! Where the marginal bunching method can be trusted: theta-cards' `misdealt_share` against what the method gets wrong
//! (results/bunching_everywhere_2026-12-24).
//!
//! Random spots, wide and narrow ranges and folds, are solved with `marginal`; the answer is put into the `exact` game (a weight for
//! every pair of hands), and read there: the EVs and what perfect opponents gain, against what the solve said. % of the pot (chip EV).
//!
//!   cargo run --release -p theta-postflop --example bunching_narrow -- SECONDS SEED [icm] > spots.csv
//!
//! `icm`: rivers under tournament ICM (four or five left, three paid, random stacks); % of what the pot is worth to the player.

use std::time::{Duration, Instant};
use theta_postflop::bunching::{
    default_folded, misdealt_share, Bunching, BunchingMethod, Counting, SEATS_8MAX,
};
use theta_postflop::cards::{card_str, Card};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Spots per set of folds.
const EACH: usize = 40;

const RANKS: &[u8] = b"23456789TJQKA";

fn class(r: &mut Rng, hot: &[usize], heat: f64) -> String {
    let mut pick = |r: &mut Rng| {
        if r.unit() < heat {
            hot[r.below(hot.len())]
        } else {
            r.below(13)
        }
    };
    let (a, b) = (pick(r), pick(r));
    let t = format!("{}{}", RANKS[a.max(b)] as char, RANKS[a.min(b)] as char);
    if a == b {
        t
    } else {
        format!("{t}{}", ["", "s", "o"][r.below(3)])
    }
}

/// `n` random hand classes, most of their ranks among `hot`.
fn range(r: &mut Rng, hot: &[usize], heat: f64, n: usize) -> Range {
    let text: Vec<String> = (0..n).map(|_| class(r, hot, heat)).collect();
    Range::parse(&text.join(",")).unwrap()
}

fn main() {
    let arg = |k: usize, d: u64| {
        std::env::args()
            .nth(k)
            .and_then(|x| x.parse().ok())
            .unwrap_or(d)
    };
    let (seconds, seed) = (arg(1, 60), arg(2, 1));
    let icm = std::env::args().nth(3).is_some_and(|x| x == "icm");
    let mut r = Rng(seed);
    let start = Instant::now();
    println!("kind,board,folded,folded_combos,live_oop,live_ip,behind_pots,misdealt,ev_off,gain_shown,gain_true,gain_hidden");
    while start.elapsed() < Duration::from_secs(seconds) {
        let mut deck: Vec<Card> = vec![];
        while deck.len() < 3 {
            let c = r.below(52) as Card;
            if !deck.contains(&c) {
                deck.push(c);
            }
        }
        // Ranks the ranges like: some of the flop's, some others.
        let hot: Vec<usize> = (0..4)
            .map(|i| {
                if i < 2 {
                    deck[r.below(3)] as usize / 4
                } else {
                    r.below(13)
                }
            })
            .collect();
        let kind = [0, 0, 0, 0, 1, 1, 1, 2, 2, 3][r.below(10)];
        let (name, folds): (&str, Vec<Range>) = match kind {
            // A few classes around the board; many classes; Theta's charts.
            0 => (
                "narrow",
                (0..1 + r.below(2))
                    .map(|_| {
                        let k = 1 + r.below(6);
                        range(&mut r, &hot, 0.7, k)
                    })
                    .collect(),
            ),
            1 => (
                "middle",
                (0..1 + r.below(2))
                    .map(|_| {
                        let k = 8 + r.below(40);
                        range(&mut r, &hot, 0.4, k)
                    })
                    .collect(),
            ),
            2 => (
                "wide",
                (0..1 + r.below(2))
                    .map(|_| {
                        let k = 80 + r.below(200);
                        range(&mut r, &hot, 0.1, k)
                    })
                    .collect(),
            ),
            _ => {
                let opener = r.below(7);
                let depth = [10.0, 20.0, 40.0, 100.0][r.below(4)];
                let f = default_folded("8max", &[SEATS_8MAX[opener], "BB"], depth)
                    .unwrap()
                    .0;
                let from = r.below(f.len());
                (
                    "charts",
                    f.into_iter()
                        .map(|x| x.1)
                        .cycle()
                        .skip(from)
                        .take(2)
                        .collect(),
                )
            }
        };
        let (Ok(cheap), Ok(exact)) = (
            Bunching::build(&folds, &deck, BunchingMethod::Marginal, Counting::Auto),
            Bunching::build(&folds, &deck, BunchingMethod::Exact, Counting::Auto),
        ) else {
            continue;
        };
        // The counts are the flop's: many runouts and live ranges for one set of folds.
        for _ in 0..EACH {
            let turn = !icm && r.unit() < 0.2;
            let n = if turn { 4 } else { 5 };
            let mut board = deck.clone();
            while board.len() < n {
                let c = r.below(52) as Card;
                if !board.contains(&c) {
                    board.push(c);
                }
            }
            let behind = [0.5, 1.5, 4.0, 8.0][r.below(4)];
            let most = if turn { 12 } else { 40 };
            let heat = r.unit();
            let live: Vec<Range> = (0..2)
                .map(|_| {
                    let k = 1 + r.below(most);
                    range(&mut r, &hot, heat, k)
                })
                .collect();
            let st = StreetSizes {
                bet: vec![75.0],
                raise: vec![],
                reraise: vec![],
                donk: None,
                allin: true,
            };
            let player = || [st.clone(), st.clone(), st.clone()];
            let cfg = TreeConfig {
                board: board.clone(),
                pot: 100.0,
                eff_stack: 100.0 * behind,
                sizes: [player(), player()],
                cap: 2,
                ..Default::default()
            };
            let Ok(mut g) = Game::with_options(
                cfg,
                [&live[0], &live[1]],
                BuildOptions {
                    compressed: false,
                    isomorphic: false,
                },
            ) else {
                continue;
            };
            // What a player's units are a percentage of: the pot's 100 chips, or what winning it is worth over losing it.
            let mut worth = [100.0; 2];
            if icm {
                let start = [100.0 * behind * (1.0 + r.unit()), 100.0 * behind];
                let others: Vec<f64> = (0..2 + r.below(2))
                    .map(|_| 100.0 * (0.3 + 6.0 * r.unit()))
                    .collect();
                let value = move |p: usize, s: [f64; 2]| {
                    let mut all = vec![s[0], s[1]];
                    all.extend(&others);
                    theta_postflop::payoff::icm_equity(&all, &[50.0, 30.0, 20.0])[p]
                };
                worth = [0, 1].map(|p| {
                    let (mut won, mut lost) = (start, start);
                    won[p] += 100.0;
                    lost[1 - p] += 100.0;
                    (value(p, won) - value(p, lost))
                });
                g.set_utility(start, value).unwrap();
            }
            if g.set_bunching(&cheap).is_err() {
                continue;
            }
            let hands: Vec<Vec<((Card, Card), f32)>> = (0..2)
                .map(|p| {
                    g.t.hands[p]
                        .iter()
                        .copied()
                        .zip(g.t.weights[p].iter().copied())
                        .collect()
                })
                .collect();
            let share = misdealt_share(&cheap, &board, &[&hands[0], &hands[1]]);
            for _ in 0..200 {
                g.iterate();
            }
            let (ev, gains) = (g.ev_fast(), g.exploitability_per_player());
            // (Refused where no two live hands can come with these folds.)
            if g.restore_bunching(&exact).is_err() {
                continue;
            }
            let (true_ev, true_gains) = (g.ev_fast(), g.exploitability_per_player());
            let off = (0..2)
                .map(|p| (ev[p] - true_ev[p]).abs() / worth[p] * 100.0)
                .fold(0.0, f64::max);
            let max = |x: [f64; 2]| (x[0] / worth[0]).max(x[1] / worth[1]) * 100.0;
            let hidden = (0..2)
                .map(|p| (true_gains[p] - gains[p]) / worth[p] * 100.0)
                .fold(0.0, f64::max);
            if !(off.is_finite() && max(true_gains).is_finite()) {
                continue;
            }
            let combos: f64 =
                folds.iter().map(|f| f.combos() as f64).sum::<f64>() / folds.len() as f64;
            let text: String = board.iter().map(|&c| card_str(c)).collect();
            println!("{name},{text},{},{combos:.0},{},{},{behind},{share:.5},{off:.4},{:.4},{:.4},{hidden:.4}", folds.len(), hands[0].len(), hands[1].len(), max(gains), max(true_gains));
        }
    }
}
