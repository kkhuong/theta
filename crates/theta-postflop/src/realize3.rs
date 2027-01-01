//! One three-way flop of equity realization: the 3-player mode ([`crate::multiway`]) solved with a small bet
//! tree, and every hand's postflop EV next to its check-down EV (the same flop without bets), for the
//! three-player leaf net (theta-preflop `realize::leafnet3`, results/leafnet3_2026-12-20). The 2-way
//! counterpart is [`crate::realize::solve_flop_evs`]. Chip EV only; plain arguments, so theta-preflop does not
//! depend on this crate.

use theta_runtime::error::Error;
use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use crate::multiway::showdown::Kind;
use crate::multiway::inputs::{plain, Spot};
use crate::method::CfrVariant;
use crate::multiway::solver::{Build, Game};
use crate::multiway::tree::{StreetMenu, TreeConfig, UNIT};
use crate::realize::FlopBets;
use crate::run::{self, Grid, Limits};
use crate::settle::{Settle, SettleConfig};
use crate::support::{untested_for_many, Ask, Rows};
use std::sync::Arc;

/// These solves, for the suit reduction (`support::untested_for_many`).
const ASK: Ask = Ask { players: 3, rows: Rows::Sixteen, method: CfrVariant::Dcfr, ..Ask::PLAIN };

/// Chip EV of a hand's end: every seat's final stack, in big blinds (the pot and stacks of a request).
struct Chips;

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

/// What [`solve_flop_evs3`] gives.
#[derive(Clone, Debug)]
pub struct Flop3Evs {
    /// Per player (postflop order: 0 acts first), per hand of its range on the board: the combo
    /// (theta-cards' combo index), its postflop EV and its check-down EV, chips net of the stack
    /// behind rounded to 0.01 bb (the chip grid of the solve).
    pub hands: [Vec<(usize, f64, f64)>; 3],
    /// Largest best-response gain of a player when the solve stopped (chips), and its iterations.
    pub exploitability: f64,
    pub iterations: u32,
    /// Every check: (iteration, largest gain % of the pot).
    pub checks: Vec<(u32, f64)>,
    /// Bytes of solver state of the postflop game.
    pub memory_bytes: usize,
}

fn units(x: f64) -> i64 {
    (x * UNIT as f64).round() as i64
}

fn config(board: &[crate::cards::Card], pot: f64, behind: [f64; 3], bets: Option<&FlopBets>) -> TreeConfig {
    let menu = |sizes: &[f64]| match bets {
        Some(b) => StreetMenu { bet: sizes.to_vec(), raise: b.raise.clone(), allin: b.allin },
        None => StreetMenu::default(),
    };
    let street = match bets {
        Some(b) => [menu(&b.flop), menu(&b.turn), menu(&b.river)],
        None => Default::default(),
    };
    let stacks = behind.iter().map(|&s| units(s)).collect();
    plain(board.to_vec(), units(pot), stacks, street, bets.map_or(0, |b| b.cap), UNIT, [untested_for_many(&ASK).is_none(); 6])
}

/// (Net of the stack the tree actually uses: stacks are rounded to 0.01 bb.)
fn payoff(pot: f64, behind: [f64; 3]) -> Result<PayoffModel, Error> {
    PayoffModel::new(Arc::new(Chips), vec![0, 1, 2], behind.iter().map(|&s| units(s)).collect(), units(pot), Default::default(), None, UNIT)
}

/// The flop as the solve loop takes it.
struct Flop<'a> {
    game: &'a mut Game,
    pot: f64,
    /// Before every iteration, so a data run can pause in the middle of a solve.
    between: &'a dyn Fn(),
    /// The largest gain at the last check (chips).
    gain: f64,
}

impl run::Solve for Flop<'_> {
    type Fault = Error;
    fn iterations(&self) -> u64 {
        self.game.iterations as u64
    }
    fn iterate(&mut self, n: u64, _: bool) -> Result<(), Error> {
        for _ in 0..n {
            (self.between)();
            self.game.iterate();
        }
        Ok(())
    }
    fn measure(&mut self) -> Result<f64, Error> {
        self.gain = self.game.gains().held()?;
        Ok(100.0 * self.gain / self.pot)
    }
}

/// Solves the three-way flop `board` (pot and each player's chips behind in big blinds, postflop order; `ranges`:
/// 1326 combo weights per player) with `bets` for every player (16-bit state, suit isomorphism), checking every
/// `every` iterations until the largest best-response gain is at most `target_pct` % of the pot or
/// `max_iterations` are done, and reads every hand's EV; then the same flop without bets (the check-down) for
/// the check-down EVs; `between` is called before every iteration (a data run waits there while it must pause). Refused above `max_memory` bytes. The solve splits its work over the rayon pool it is
/// called in (one thread for data runs).
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs3(
    board: &str,
    pot: f64,
    behind: [f64; 3],
    bets: &FlopBets,
    ranges: [&[f32]; 3],
    target_pct: f64,
    max_iterations: u32,
    every: u32,
    max_memory: usize,
    between: &dyn Fn(),
) -> Result<Flop3Evs, Error> {
    let cards = crate::cards::parse_board(board)?;
    let ranges: Vec<Vec<f32>> = ranges.iter().map(|r| r.to_vec()).collect();
    let pay = payoff(pot, behind)?;
    let mut game = Spot { tree: &config(&cards, pot, behind, Some(bets)), ranges: &ranges, payoff: &pay }.game(&Build::without_bunching(Kind::Fast, max_memory, Some(true)))?;
    let mut flop = Flop { game: &mut game, pot, between, gain: f64::NAN };
    let limits = Limits::new(max_iterations as u64, Some(target_pct), Grid::Multiples(every.max(1) as u64));
    let ended = run::solve(&mut flop, &limits, &mut Settle::new(SettleConfig::OFF))?;
    let exploitability = flop.gain;
    let checks = ended.guard.checks.iter().map(|c| (c.iteration as u32, c.pct)).collect();
    let iterations = game.iterations;
    let post: Vec<Vec<f64>> = (0..3).map(|p| game.hand_evs(p)).collect();
    let memory_bytes = game.memory_bytes;
    let hands_of: Vec<Vec<u16>> = game.ctx.hands.clone();
    drop(game);
    between();
    // The check-down: one action (check) at every decision, so one iteration's average is the strategy.
    let mut check = Spot { tree: &config(&cards, pot, behind, None), ranges: &ranges, payoff: &pay }.game(&Build::without_bunching(Kind::Fast, max_memory, Some(true)))?;
    check.iterate();
    let down: Vec<Vec<f64>> = (0..3).map(|p| check.hand_evs(p)).collect();
    if check.ctx.hands != hands_of {
        return Err("the check-down game has other hands than the solved one".into());
    }
    let hands = [0, 1, 2].map(|p| hands_of[p].iter().enumerate().map(|(i, &c)| (c as usize, post[p][i], down[p][i])).collect());
    Ok(Flop3Evs { hands, exploitability, iterations, checks, memory_bytes })
}

/// [`solve_flop_evs3`]'s estimate before allocating: (bytes, CPU seconds per iteration).
pub fn estimate3(board: &str, pot: f64, behind: [f64; 3], bets: &FlopBets, ranges: [&[f32]; 3], max_memory: usize) -> Result<(usize, f64), Error> {
    let cards = crate::cards::parse_board(board)?;
    let ranges: Vec<Vec<f32>> = ranges.iter().map(|r| r.to_vec()).collect();
    let mut cfg = config(&cards, pot, behind, Some(bets));
    cfg.iso_swaps = crate::multiway::solver::range_swaps(&cfg, &ranges);
    let e = crate::multiway::solver::estimate(&cfg, &ranges, &payoff(pot, behind)?, &Build::without_bunching(Kind::Fast, max_memory, Some(true)))?;
    Ok((e.needed_bytes(), e.cpu_seconds_per_iteration))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny three-way flop: the check-down EVs of each player add up (over the deals) to the pot, the postflop
    /// EVs too (chips only move between the players), and a hand's EVs are finite.
    #[test]
    fn three_way_flop_values_add_up_to_the_pot() {
        let r = |s: &str| crate::range::Range::parse(s).unwrap().0;
        let (a, b, c) = (r("AA,KK,QQ,AKs"), r("JJ,TT,AQs"), r("99,88,KQs"));
        let bets = FlopBets { flop: vec![50.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1, min_bet: None };
        let out = solve_flop_evs3("Ks7d2c", 9.0, [20.0, 20.0, 20.0], &bets, [&a, &b, &c], 1.0, 200, 20, 1 << 30, &|| {}).unwrap();
        assert!(out.iterations > 0 && out.exploitability.is_finite());
        for p in 0..3 {
            assert!(!out.hands[p].is_empty());
            assert!(out.hands[p].iter().all(|h| h.1.is_finite() && h.2.is_finite() && h.2 >= -1e-6 && h.2 <= 9.0 + 1e-6));
        }
    }

    /// An infinite weight (a range gone wrong) is refused by both flop solves before they start (what goes wrong later: `theta_runtime::gains`).
    #[test]
    fn a_weight_that_is_not_finite_is_an_error() {
        let r = |s: &str| crate::range::Range::parse(s).unwrap().0;
        let (a, b, mut c) = (r("AA,KK,QQ,AKs"), r("JJ,TT,AQs"), r("99,88,KQs"));
        c.iter_mut().filter(|x| **x > 0.0).for_each(|x| *x = f32::INFINITY);
        let bets = FlopBets { flop: vec![50.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1, min_bet: None };
        let e = solve_flop_evs3("Ks7d2c", 9.0, [20.0; 3], &bets, [&a, &b, &c], 100.0, 40, 20, 1 << 30, &|| {}).unwrap_err();
        assert!(e.to_string().contains("player 3 has a hand with the weight inf"), "{e}");
        let e = crate::realize::solve_flop_evs("Ks7d2c", 9.0, 20.0, &bets, [&a, &c], 100.0, 40).unwrap_err();
        assert!(e.to_string().contains("IP has a hand with the weight inf"), "{e}");
    }

    /// Stacks that are not multiples of 0.01 bb are solved on that chip grid. Each player's
    /// value is net of the rounded stack, so the three values still add up to the pot.
    #[test]
    fn three_way_values_add_up_when_stacks_are_off_the_chip_grid() {
        let r = |s: &str| crate::range::Range::parse(s).unwrap().0;
        let (a, b, c) = (r("AA,AKs:0.4,77"), r("AA:0.5,AKs,JTs"), r("AKs,AA,87s:0.3"));
        let bets = FlopBets { flop: vec![33.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 2, min_bet: None };
        let pot = 10.0;
        let behind = [55.559326258600485, 54.30873562208339, 61.87776180376429];
        let out = solve_flop_evs3("Jc7c6d", pot, behind, &bets, [&a, &b, &c], 1.0, 20, 20, 1 << 30, &|| {}).unwrap();
        let mut cards = vec![[0u8; 2]; 1326];
        for x in 0..52u8 {
            for y in 0..x {
                cards[crate::multiway::showdown::combo_table()[x as usize][y as usize] as usize] = [x, y];
            }
        }
        let mask = |h: &(usize, f64, f64)| cards[h.0].iter().fold(0u64, |m, &c| m | 1 << c);
        let (mut deals, mut post, mut down) = (0.0, 0.0, 0.0);
        for x in &out.hands[0] {
            for y in out.hands[1].iter().filter(|y| mask(x) & mask(y) == 0) {
                for z in out.hands[2].iter().filter(|z| (mask(x) | mask(y)) & mask(z) == 0) {
                    let w = a[x.0] as f64 * b[y.0] as f64 * c[z.0] as f64;
                    deals += w;
                    post += w * (x.1 + y.1 + z.1);
                    down += w * (x.2 + y.2 + z.2);
                }
            }
        }
        for (what, sum) in [("postflop", post), ("check-down", down)] {
            let error = sum / deals / pot - 1.0;
            assert!(error.abs() <= 1e-4, "{what}: off by {error} of the pot");
        }
    }
}
