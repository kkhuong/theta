//! A 2-way spot with one menu on every street: the bets given, a raise of 60 % and the all-in, two bets a street.

use theta_postflop::cards::parse_board;
use theta_postflop::tree::{StreetSizes, TreeConfig};

pub const POT: f64 = 100.0;

pub fn config(board: &str, stack: f64, bets: &[f64]) -> TreeConfig {
    let board = parse_board(board).unwrap();
    let mut cfg = TreeConfig { pot: POT, eff_stack: stack, cap: 2, ..Default::default() };
    for sizes in &mut cfg.sizes {
        for street in &mut sizes[board.len() - 3..] {
            *street = StreetSizes { bet: bets.to_vec(), raise: vec![60.0], allin: true, ..Default::default() };
        }
    }
    cfg.board = board;
    cfg
}
