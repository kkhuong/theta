//! The true gain of a 2-player tournament answer solved with suits reduced: the answer written out on the full tree
//! (`Game::expand_isomorphic`) and measured there. A reduced tree reads a left-out card's values off its twin with the suits
//! swapped, which is right only while suit twins play alike; 3-way solves lost that to the f32 rounding of whole equities
//! (results/3way_icm_gpu_2026-12-24). Here the same equities are paid with a constant added, so that losing the pot leaves
//! `far` times what the pot is worth: the strategy may not depend on it.
use theta_postflop::cards::parse_board;
use theta_postflop::payoff::{icm_equity, FAR};
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Game};
use theta_postflop::tree::TreeConfig;

const OOP: &str = "AA,AK,AQ,KQ,QJ,JT,99,T9s,65s,A5s,77";
const IP: &str = "KQ,QJ,JT,T9,77,AJ,AK,88,66,QT,A8s,54s,KJ";

/// Pot 10, 50 and 60 behind, six left, no ante (the dead money is the pot).
fn game(board: &str, bits: u32, reduced: bool, far: f64) -> Game {
    let board = parse_board(board).unwrap();
    let flop = board.len() == 3;
    let mut cfg = TreeConfig { board, pot: 10.0, eff_stack: 50.0, cap: if flop { 1 } else { 3 }, ..Default::default() };
    for sizes in cfg.sizes.iter_mut().flatten() {
        sizes.bet = if flop { vec![75.0] } else { vec![33.0, 100.0] };
        sizes.raise = vec![100.0];
    }
    let (o, i) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
    let mut g = Game::with_options(cfg, [&o, &i], BuildOptions { compressed: bits == 16, isomorphic: reduced }).unwrap();
    let equity = |s: [f64; 2]| icm_equity(&[s[0], s[1], 20.0, 45.0, 110.0, 35.0], &[40.0, 25.0, 15.0, 10.0, 6.0, 4.0]);
    let shift = [0, 1].map(|p| {
        let end = |winner: usize| equity(if winner == 0 { [60.0, 60.0] } else { [50.0, 70.0] })[p];
        let (win, lose) = (end(p), end(1 - p));
        far * (win - lose) - lose
    });
    g.set_utility([50.0, 60.0], move |p, s| equity(s)[p] + shift[p]).unwrap();
    g
}

/// The larger of the players' gains, % of what the pot is worth to them.
fn gain(g: &Game) -> f64 {
    let (t, x) = (g.payoff.clone().unwrap(), g.exploitability_per_player());
    (0..2).map(|p| 100.0 * x[p] / t.swing(p)).fold(0.0, f64::max)
}

/// (reported, true) gain after `iterations`, and whether the table counts from losing the pot.
fn measure(board: &str, bits: u32, reduced: bool, far: f64, iterations: u32) -> (f64, f64, bool) {
    let mut g = game(board, bits, reduced, far);
    for _ in 0..iterations {
        g.iterate();
    }
    let shifted = g.payoff.as_ref().unwrap().zero(0) != 0.0;
    let said = gain(&g);
    g.expand_isomorphic();
    (said, gain(&g), shifted)
}

/// A measuring run: BOARDS, BITS, FARS, AT.
#[test]
#[ignore = "a measuring run"]
fn sweep() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    for board in env("BOARDS", "Ks8s4d7d").split(',') {
        for bits in env("BITS", "32,16").split(',') {
            for far in env("FARS", "0,2,10,50,99,101,1000").split(',') {
                for at in env("AT", "300").split(',') {
                    let (said, truly, shifted) = measure(board, bits.parse().unwrap(), true, far.parse().unwrap(), at.parse().unwrap());
                    println!("| {board} | {bits} | {far} | {at} | {said:.4} | {truly:.4} | {} |", if shifted { "shifted" } else { "whole" });
                }
            }
        }
    }
}

#[test]
fn a_reduced_tournament_answer_is_as_good_on_the_full_tree() {
    for board in ["Ks8s4d7d", "Ks8s4s7s"] {
        for bits in [32, 16] {
            for far in [0.0, 0.99 * FAR, 1.01 * FAR] {
                let (said, truly, shifted) = measure(board, bits, true, far, 200);
                assert_eq!(shifted, far > FAR);
                assert!(truly < 0.3 && (truly - said).abs() < 0.05, "{board}, {bits} bits, {far} times the pot: reported {said} %, true {truly} %");
            }
        }
    }
}
