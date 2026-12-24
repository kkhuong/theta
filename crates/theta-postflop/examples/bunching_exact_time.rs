//! Time per iteration of `exact` and `marginal` bunching against none, by hands and street: what `estimate_game` is fitted to
//! (results/bunching_everywhere_2026-12-24). CPU, all threads.
//!
//!   cargo run --release -p theta-postflop --example bunching_exact_time

use std::time::Instant;
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const RANGES: [(&str, &str); 4] = [
    ("99+,AJs+,KQs,AQo+", "TT-22,AJs-ATs,KQs,QJs"),
    ("22+,A9s+,KTs+,QTs+,JTs,ATo+,KQo", "JJ-22,AQs-A2s,KTs+,QTs+,JTs,T9s,98s,AQo-ATo"),
    ("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,87s,A7o+,KTo+,QTo+", "JJ-22,AQs-A2s,K5s+,Q7s+,J8s+,T8s+,97s+,87s,A5o-AQo,KTo+,QTo+,JTo"),
    ("22+,A2+,K2+,Q5+,J7+,T7+,97+,86+,75+,65", "22+,A2+,K2+,Q4+,J6+,T6+,96+,85+,75+,64+,54"),
];

fn main() {
    println!("board,sizes,hands_oop,hands_ip,none_ms,marginal,exact,exact_mb,exact_build_s");
    let folds: Vec<Range> = default_folded("8max", &["BTN", "BB"], 40.0).unwrap().0.into_iter().map(|x| x.1).collect();
    for board in ["Kh7d2c5s9h", "Kh7d2c5s", "Kh7d2c"] {
        let cards = parse_board(board).unwrap();
        for bets in [vec![75.0], vec![33.0, 75.0]] {
            for (a, b) in RANGES.iter().take(if board.len() == 6 { 2 } else { 4 }) {
                let game = || {
                    let st = StreetSizes { bet: bets.clone(), raise: vec![100.0], reraise: vec![], donk: None, allin: true };
                    let player = || [st.clone(), st.clone(), st.clone()];
                    let cfg = TreeConfig { board: cards.clone(), pot: 550.0, eff_stack: 1800.0, sizes: [player(), player()], cap: 2, ..Default::default() };
                    Game::with_options(cfg, [&Range::parse(a).unwrap(), &Range::parse(b).unwrap()], BuildOptions { compressed: false, isomorphic: true }).unwrap()
                };
                // Seconds per iteration: the best of three rounds after a warm-up.
                let time = |g: &mut Game| {
                    g.iterate();
                    let t = Instant::now();
                    g.iterate();
                    let n = ((0.4 / t.elapsed().as_secs_f64()) as u32).clamp(1, 2000);
                    (0..3)
                        .map(|_| {
                            let t = Instant::now();
                            (0..n).for_each(|_| g.iterate());
                            t.elapsed().as_secs_f64() / n as f64
                        })
                        .fold(f64::INFINITY, f64::min)
                };
                let mut g = game();
                let hands = [g.t.hands[0].len(), g.t.hands[1].len()];
                let none = time(&mut g);
                let mut with = |m| {
                    let mut g = game();
                    let t = Instant::now();
                    let e = g.set_bunching(&Bunching::new(&folds, &cards, m).unwrap());
                    let build = t.elapsed().as_secs_f64();
                    e.ok().map(|_| (time(&mut g), g.bunching().map_or(0, |b| b.memory_bytes()), build))
                };
                let cheap = with(BunchingMethod::Marginal).unwrap().0 / none;
                let exact = with(BunchingMethod::Exact).map_or("refused,,".into(), |x| format!("{:.1},{:.1},{:.1}", x.0 / none, x.1 as f64 / 1e6, x.2));
                println!("{board},{},{},{},{:.3},{cheap:.2},{exact}", bets.len(), hands[0], hands[1], none * 1e3);
            }
        }
    }
}
