//! How many deals the marginal bunching weights need (results/bunching_default_2026-12-24): six folded players counted with
//! few and many sampled deals; each spot solved with the few, then its strategy measured in the game with the most.
//!
//!   cargo run --release -p theta-postflop --example bunching_samples
//!
//! Per spot and count: seconds to count, the largest and mean error of a hand's weight, the exploitability of the solved
//! strategy in its own game and in the reference game (16 M deals), % of the pot. BTN vs BB, 20bb, 8-max charts (GTO Wizard
//! ChipEV, BB ante 1bb), pot 5.5bb.

use std::time::Instant;

use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: &str = "66-22,A9s-A2s,K9s-K2s,QTs-Q2s,J9s-J4s,T9s-T6s,96s+,85s+,75s+,64s+,53s+,43s,A9o-A2o,KJo-K5o,Q8o+,J8o+,T8o+,97o+,87o";
const BTN: &str = "22+,A2s+,K2s+,Q5s+,J7s+,T7s+,97s+,86s+,76s,65s,54s,A3o+,K8o+,Q9o+,J9o+,T9o";

fn main() {
    let folded: Vec<Range> = default_folded("8max", &["BTN", "BB"], 20.0).unwrap().0.into_iter().map(|f| f.1).collect();
    let r = [Range::parse(BB).unwrap(), Range::parse(BTN).unwrap()];
    println!("board,deals,seconds,weight_error_max,weight_error_mean,exploitability_own_pct,exploitability_reference_pct");
    for text in ["Kh7d2c5s9h", "Th9h6c2d3s", "Kh7d2c5s", "Ah8d4cTs"] {
        let board = parse_board(text).unwrap();
        let count = |n: u64| {
            let t = Instant::now();
            (Bunching::build(&folded, &board, BunchingMethod::Marginal, Counting::Sampled(n)).unwrap(), t.elapsed().as_secs_f64())
        };
        let (reference, _) = count(16_000_000);
        let root = board.iter().fold(0u64, |m, &c| m | 1 << c);
        for n in [250_000, 500_000, 1_000_000, 4_000_000] {
            let (b, secs) = count(n);
            let q = |b: &Bunching, h: u64| b.rho_mask(root | h) / b.rho_mask(root);
            let (mut worst, mut sum, mut hands) = (0.0f64, 0.0, 0);
            for x in 0..52 {
                for y in 0..x {
                    let h = 1u64 << x | 1 << y;
                    if h & root == 0 {
                        let e = (q(&b, h) - q(&reference, h)).abs();
                        worst = worst.max(e);
                        sum += e;
                        hands += 1;
                    }
                }
            }
            let s = |bet: f64| StreetSizes { bet: vec![bet], raise: vec![], reraise: vec![], donk: None, allin: true };
            let menu = [s(33.0), s(66.0), s(75.0)];
            let cfg = TreeConfig { board: board.clone(), pot: 550.0, eff_stack: 1750.0, sizes: [menu.clone(), menu], cap: 2, ..Default::default() };
            let mut g = Game::with_options(cfg, [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap();
            g.set_bunching(&b).unwrap();
            for _ in 0..if board.len() == 5 { 1500 } else { 400 } {
                g.iterate();
            }
            let own = g.exploitability_fast().0 / 5.5;
            g.restore_bunching(&reference).unwrap();
            println!("{text},{n},{secs:.3},{worst:.5},{:.5},{own:.4},{:.4}", sum / hands as f64, g.exploitability_fast().0 / 5.5);
        }
    }
}
