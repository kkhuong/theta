//! What the suit reduction leaves out and what it costs: per flop, the runouts built, the rows' bytes, the time of an
//! iteration, and the solved numbers against the full tree (`iso_rule [iterations]`). No ante is modelled: the pot is
//! dead money at the root.

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, TreeConfig};
use theta_postflop::Game;

fn deals(n: &Node, out: &mut [usize; 2], depth: usize) {
    match n {
        // The first line to every deal is enough: each line deals the same cards.
        Node::Action(a) => {
            if let Some(c) = a.children.iter().find(|c| !matches!(c, Node::Fold { .. } | Node::Showdown { .. })) {
                deals(c, out, depth);
            }
        }
        Node::Chance(c) => {
            out[depth] += c.cards.len();
            if depth == 0 {
                c.children().iter().for_each(|x| deals(x, out, 1));
            }
        }
        _ => {}
    }
}

/// FNV-1a over the bits of every regret and strategy sum, depth-first.
fn bits(n: &Node, h: &mut u64) {
    match n {
        Node::Action(a) => {
            for x in a.regrets.iter().chain(a.strat_sum.iter()) {
                *h = (*h ^ u64::from(x.to_bits())).wrapping_mul(0x100000001b3);
            }
            a.children.iter().for_each(|c| bits(c, h));
        }
        Node::Chance(c) => c.children().iter().for_each(|x| bits(x, h)),
        _ => {}
    }
}

fn main() {
    let iterations: usize = std::env::args().nth(1).and_then(|x| x.parse().ok()).unwrap_or(200);
    let boards = std::env::args().nth(2).unwrap_or("Ks7h2d,Ks7s2d,9c9d2h,Ks7h2d2c,Ks7s2d5s".into());
    let extra = std::env::args().nth(3).unwrap_or_default();
    // No deuces: a turn deuce on a flop with one leaves two suits alike on the board and in the ranges, not in play.
    let oop = Range::parse(&format!("99-33,ATs-A3s,K9s-K5s,Q9s,QJs,JTs,T9s,98s,87s,76s,65s,54s,AJo,KTo+,QJo{extra}")).unwrap();
    let ip = Range::parse("AA-77,A9s+,A5s-A3s,KTs+,QTs+,JTs,T9s,98s,AJo+,KQo").unwrap();
    for board in boards.split(',') {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 350.0, cap: 1, ..Default::default() };
        for p in 0..2 {
            for (st, pct) in [33.0, 75.0, 75.0].into_iter().enumerate() {
                cfg.sizes[p][st].bet = vec![pct];
                cfg.sizes[p][st].allin = false;
            }
        }
        let run = |iso: bool| {
            let mut g = Game::with_options(cfg.clone(), [&oop, &ip], BuildOptions { compressed: false, isomorphic: iso }).unwrap();
            let (mut d, mb) = ([0; 2], g.storage_bytes() as f64 / 1e6);
            deals(&g.root, &mut d, usize::from(cfg.board.len() == 4));
            let t = Instant::now();
            for _ in 0..iterations {
                g.iterate();
            }
            let ms = t.elapsed().as_secs_f64() * 1e3 / iterations as f64;
            let mut h = 0xcbf29ce484222325;
            bits(&g.root, &mut h);
            println!(
                "{board} {:7} turns {:2} rivers {:4} rows {mb:6.1} MB, {:6.1} ms per iteration, EV {:.5?}, exploitability {:.5}, bits {:016x}",
                if iso { "reduced" } else { "full" }, d[0], d[1], ms, g.ev_fast(), g.exploitability_fast().0, h
            );
            g
        };
        let (mut r, f) = (run(true), run(false));
        let gap = |r: &Game| r.strategy_at("r:0").unwrap().1.iter().zip(&f.strategy_at("r:0").unwrap().1).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        let g0 = gap(&r);
        r.expand_isomorphic();
        println!("{board} reduced solve on every card: EV {:.5?}, exploitability {:.5}; largest root frequency gap to the full tree {g0:.5}", r.ev_fast(), r.exploitability_fast().0);
    }
}
