//! Cost and accuracy of the default bunching method by flop type and by stack (results/bunching_default_2026-12-24, review):
//! nine flops and four stacks (every second pair of them; a filter runs all of its row), each solved without bunching and with `marginal` to one target; then both answers are put into
//! the finer game (`separable`, 4 million deals), and what a perfect opponent gains there is read.
//!
//!   cargo run --release -p theta-postflop --example bunching_variety -- [board or stack filter]
//!
//! BTN vs BB, single-raised pot of 5.5bb, chip EV, no ante postflop; folds: theta's 8-max charts (BB ante 1bb), six seats.

use std::time::Instant;
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

// The ranges of `bunching_default_check`: written for ~20bb and ~40bb, used at 10 and 100bb too.
const BTN20: &str = "22+,A2s+,K2s+,Q5s+,J7s+,T7s+,97s+,86s+,76s,65s,54s,A3o+,K8o+,Q9o+,J9o+,T9o";
const BB20: &str = "66-22,A9s-A2s,K9s-K2s,QTs-Q2s,J9s-J4s,T9s-T6s,96s+,85s+,75s+,64s+,53s+,43s,A9o-A2o,KJo-K5o,Q8o+,J8o+,T8o+,97o+,87o";
const BTN40: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const BB40: &str = "99-22,AJs-A2s,KJs-K4s,QJs-Q6s,JTs-J7s,T7s+,96s+,86s+,75s+,64s+,53s+,AJo-A5o,KJo-K9o,QTo+,JTo";

const FLOPS: [(&str, &str); 9] = [
    ("rainbow", "Ah8d3c"),
    ("rainbow", "7h6d4c"),
    ("two-tone", "QhJh7c"),
    ("two-tone", "8h4h2c"),
    ("monotone", "Kh8h4h"),
    ("monotone", "7h6h3h"),
    ("paired", "KhKd5c"),
    ("paired", "9h9d4c"),
    ("trips", "5h5d5c"),
];
const STACKS: [f64; 4] = [10.0, 25.0, 50.0, 100.0];

fn game(board: &str, bb: f64) -> Game {
    let st = |bet: f64| StreetSizes { bet: vec![bet], raise: vec![], reraise: vec![], donk: None, allin: true };
    let player = || [st(33.0), st(75.0), st(75.0)];
    let cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 550.0, eff_stack: (bb - 2.5) * 100.0, sizes: [player(), player()], cap: 3, ..Default::default() };
    let (o, i) = if bb < 40.0 { (BB20, BTN20) } else { (BB40, BTN40) };
    Game::with_options(cfg, [&Range::parse(o).unwrap(), &Range::parse(i).unwrap()], BuildOptions { compressed: false, isomorphic: true }).unwrap()
}

/// The mean gain of the two players' best responses, % of the pot.
fn gain(g: &Game) -> f64 {
    g.exploitability_per_player().iter().sum::<f64>() / 2.0 / 5.5
}

/// Iterations to 0.3 % of the pot (checked every 10) and seconds per iteration.
fn solve(g: &mut Game) -> (u32, f64) {
    let (mut n, mut s) = (0, 0.0);
    loop {
        let t = Instant::now();
        (0..10).for_each(|_| g.iterate());
        s += t.elapsed().as_secs_f64();
        n += 10;
        if n >= 1000 || gain(g) <= 0.3 {
            return (n, s / n as f64);
        }
    }
}

fn main() {
    let only = std::env::args().nth(1).unwrap_or_default();
    println!("flop,type,stack_bb,iterations_none,iterations_marginal,s_per_iteration_none,s_per_iteration_marginal,ratio,count_s,own_gain_none,own_gain_marginal,gain_in_separable_none,gain_in_separable_marginal");
    for (k, bb) in STACKS.into_iter().enumerate() {
        for (i, (kind, flop)) in FLOPS.into_iter().enumerate() {
            // Every second cell: each flop type (two flops) still meets every stack, trips two of them.
            if (only.is_empty() && (i + k) % 2 == 1) || (!only.is_empty() && only != flop && only != bb.to_string()) {
                continue;
            }
            let board = parse_board(flop).unwrap();
            let folded: Vec<Range> = default_folded("8max", &["BTN", "BB"], bb).unwrap().0.into_iter().map(|x| x.1).collect();
            let t = Instant::now();
            let marginal = Bunching::new(&folded, &board, BunchingMethod::Marginal).unwrap();
            let count = t.elapsed().as_secs_f64();
            let judge = Bunching::new(&folded, &board, BunchingMethod::Separable).unwrap();
            let (mut a, mut b) = (game(flop, bb), game(flop, bb));
            b.set_bunching(&marginal).unwrap();
            let (na, sa) = solve(&mut a);
            let (nb, sb) = solve(&mut b);
            let (ga, gb) = (gain(&a), gain(&b));
            a.restore_bunching(&judge).unwrap();
            b.restore_bunching(&judge).unwrap();
            println!("{flop},{kind},{bb},{na},{nb},{sa:.4},{sb:.4},{:.3},{count:.2},{ga:.3},{gb:.3},{:.3},{:.3}", sb / sa, gain(&a), gain(&b));
        }
    }
}
