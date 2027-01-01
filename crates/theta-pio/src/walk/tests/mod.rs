//! Tests of the Pio walks (moved from theta-postflop's solver in refactor phase 3).

use super::*;
use crate::river_order::river_strength_pos;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::Game;
use theta_postflop::tree::TreeConfig;

/// Lowest-index argmax in `byte`. The two words are the other actions, in order.
pub(super) fn encode3(p: [f32; 3]) -> (u16, u16, u8) {
    let mut words = [0u16; 2];
    let byte = encode_wide(&p, &mut words);
    (words[0], words[1], byte)
}

mod original_pio;
mod pio_cfr;
mod v4_large;
mod v4_small;

pub(super) fn decode3(w0: u16, w1: u16, byte: u8) -> [f32; 3] {
    let mut w = [0.0; 3];
    decode_wide(&[w0, w1], byte, &mut w);
    w
}

/// A `PioGame` with its decisions' slots made (`PioGame::parts`), for tests that store Pio state directly.
pub(super) fn pio_game(game: Game) -> PioGame {
    let mut g = PioGame::new(game);
    g.parts();
    g
}

/// The `v4_small` row of decision `id`, copied.
pub(super) fn v4_of(nodes: &PioNodes, id: u32) -> Option<V4Small> {
    nodes
        .get(id)
        .as_ref()
        .and_then(|p| p.v4.as_deref().cloned())
}

/// The `v4_large` planes of decision `id`, copied.
pub(super) fn v4l_of(nodes: &PioNodes, id: u32) -> Option<V4Large> {
    nodes
        .get(id)
        .as_ref()
        .and_then(|p| p.v4_large.as_deref().cloned())
}

pub(super) fn mean_row(strat: &[f32], action: usize, n_act: usize) -> f32 {
    let n = strat.len() / n_act;
    let row = &strat[action * n..(action + 1) * n];
    row.iter().sum::<f32>() / n as f32
}

pub(super) fn dirty_v4l(n: usize, n_act: usize) -> V4Large {
    let mut planes = vec![0.4f32; (3 * n_act - 2) * n];
    for h in 0..n {
        for k in 0..n_act - 1 {
            planes[k * n + h] = 0.9;
            planes[(2 * n_act - 1 + k) * n + h] = 0.7;
        }
    }
    V4Large { planes }
}

pub(super) fn assert_hand_filled(
    planes: &[f32],
    strat: &[f32],
    n_act: usize,
    n: usize,
    h: usize,
    share: f32,
) {
    for k in 0..n_act - 1 {
        assert_eq!(planes[k * n + h].to_bits(), share.to_bits());
        assert_eq!(
            planes[(2 * n_act - 1 + k) * n + h].to_bits(),
            share.to_bits()
        );
    }
    for k in 0..n_act {
        assert_eq!(planes[(n_act - 1 + k) * n + h].to_bits(), 0);
        assert_eq!(strat[k * n + h].to_bits(), share.to_bits());
    }
}

pub(super) fn flop_game(bets: &[f64]) -> PioGame {
    let board = parse_board("Kc Qd 7h").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 400.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = bets.to_vec();
    cfg.sizes[1][0].bet = bets.to_vec();
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    pio_game(Game::new(cfg, [&oop, &ip]).unwrap())
}

/// The turn spot of theta-postflop's kernel tests (`fast.rs`).
pub(super) fn turn_game() -> PioGame {
    let mut cfg = TreeConfig {
        board: parse_board("Kh 7d 2c 5s").unwrap(),
        pot: 1000.0,
        eff_stack: 2000.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 1..3 {
            cfg.sizes[p][st].bet = vec![33.0, 75.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let oop = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
    let ip = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo")
        .unwrap();
    pio_game(Game::new(cfg, [&oop, &ip]).unwrap())
}

/// A hand's lane and its combo lock, on every street: the combo's index, on the river the place by strength. A byte that is not 0 holds it; a lane
/// past the lock's bytes, or no lane, is free. Every reader of a lock asks this.
#[test]
fn a_combo_lock_holds_the_lanes_whose_byte_is_set() {
    for name in ["KcQd7h", "KcQd7h4s", "KcQd7h4s2c"] {
        let board = parse_board(name).unwrap();
        let (lanes, place) = (Lanes::on(&board), (board.len() == 5).then(|| river_strength_pos(&board)));
        let hands: Vec<(Card, Card)> = (1..52u8).flat_map(|hi| (0..hi).map(move |lo| (hi, lo))).collect();
        let bytes: Vec<u8> = (0..1000).map(|lane| u8::from(lane % 3 == 0) * (lane % 255 + 1) as u8).collect();
        let mask = combo_lock_mask(&board, &hands, &bytes);
        let slot: PioSlot = Some(Box::new(PioNode { combo_lock: Some(bytes.clone()), ..Default::default() }));
        let (held, none) = (HeldLanes::of(&slot), HeldLanes::of(&None));
        for (h, &(hi, lo)) in hands.iter().enumerate() {
            let combo = combo_index(hi, lo);
            let at = place.as_ref().map_or(combo, |p| p[combo] as usize);
            let lane = (at < hand_width(&board) as usize).then_some(at);
            assert_eq!(lanes.of((hi, lo)), lane, "{name} {combo}");
            assert_eq!(lane.is_none(), board.len() == 5 && (board.contains(&hi) || board.contains(&lo)), "{name} {combo}");
            let holds = lane.is_some_and(|lane| lane < 1000 && lane % 3 == 0);
            assert_eq!((mask[h], lane.is_some_and(|lane| held.holds(lane)), lane.is_some_and(|lane| none.holds(lane))), (holds, holds, false), "{name} {combo}");
        }
    }
}

/// A turn walked on one core and on four, past the iteration from which the average is written out (on all cores): the same strategy to the bit.
#[test]
fn a_v4_turn_is_the_same_on_any_number_of_cores() {
    let solved = |large: bool, threads: usize| {
        let mut cfg = TreeConfig { board: parse_board("KcQd7h4s").unwrap(), pot: 100.0, eff_stack: 300.0, ..Default::default() };
        for player in 0..2 {
            for street in 1..3 {
                cfg.sizes[player][street].bet = vec![50.0, 100.0];
                cfg.sizes[player][street].raise = vec![60.0];
            }
        }
        let ranges = ["AA,KQs,QJs,98s,A7s,55", "KK,QQ,AKs,JTs,87s,44"].map(|r| Range::parse(r).unwrap());
        let mut g = pio_game(Game::new(cfg, [&ranges[0], &ranges[1]]).unwrap());
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| (0..V4_ANCHOR_FROM + 3).for_each(|_| if large { g.iterate_v4_large() } else { g.iterate_v4_small() }));
        let mut rows = Vec::new();
        let (game, nodes) = g.parts();
        each_decision(&mut game.root, nodes, &mut |a, _| rows.push((a.id, a.strat_sum.iter().map(|x| x.to_bits()).collect::<Vec<_>>())));
        rows
    };
    for large in [false, true] {
        let (one, four) = (solved(large, 1), solved(large, 4));
        assert!(one.len() > 1000 && one.iter().any(|(_, row)| row.iter().any(|&x| x != row[0])), "{} decisions", one.len());
        assert!(one == four, "large: {large}");
    }
}
