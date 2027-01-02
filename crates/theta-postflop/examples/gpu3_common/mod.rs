//! The 3-player bench spots (river, river_growing, river_big, turn_mid, turn, flop, label, label_wide), shared by the GPU benches so that every backend
//! times the same trees. No ante (postflop; the dead money is in the pot). Chip EV, or with PAYS=icm | pko | mtt a tournament
//! payoff (results/3way_icm_gpu_2026-12-24): icm: payouts 40/25/15/10/6/4 with stacks of 20, 45 and 110 out of the hand; pko:
//! the same with progressive bounties of 12/4/7/5/5/9, half paid out; mtt: ICM of 21 players elsewhere (15 to 210 chips),
//! payouts 250 to 15 for 15 places.

use theta_runtime::error::Error;
use std::sync::Arc;
use theta_postflop::cards::parse_board;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{TreeConfig, UNIT};
use theta_postflop::tree::StreetSizes;

struct ChipEv;
impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

const PAYOUTS: [f64; 6] = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
const OUT: [f64; 3] = [20.0, 45.0, 110.0];
const FIELD: [f64; 21] =
    [15.0, 22.0, 31.0, 34.0, 40.0, 41.0, 47.0, 52.0, 55.0, 60.0, 66.0, 71.0, 75.0, 80.0, 88.0, 95.0, 104.0, 120.0, 131.0, 150.0, 210.0];
const FIELD_PAYOUTS: [f64; 15] = [250.0, 170.0, 120.0, 90.0, 70.0, 55.0, 45.0, 36.0, 30.0, 26.0, 23.0, 20.0, 18.0, 16.0, 15.0];

/// ICM of the table (`pko`: with progressive bounties) or, with a field, of the tournament. `0`: every seat's start stack.
struct Tournament(Vec<i64>, &'static str);
impl EndValue for Tournament {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        if self.1 == "mtt" {
            let left: Vec<f64> = end.stacks.iter().filter(|&&s| s > 0).map(|&s| s as f64 / UNIT as f64).collect();
            let mut eq = theta_payout::mtt_de::equities(&FIELD_PAYOUTS, &left, &FIELD)?.into_iter();
            return Ok(end.stacks.iter().map(|&s| if s > 0 { eq.next().unwrap() } else { 0.0 }).collect());
        }
        let mut v = theta_payout::equity::icm_end(&PAYOUTS, &self.0, &end.stacks, true, false);
        if self.1 == "pko" {
            let b = theta_payout::bounty::Bounty::Progressive { bounties: vec![12.0, 4.0, 7.0, 5.0, 5.0, 9.0], factor: 0.5 };
            let (paid, kept) = b.awards(&end.busted_by);
            v.iter_mut().zip(paid.iter().zip(&kept)).for_each(|(v, (p, k))| *v += p + 0.5 * k);
        }
        Ok(v)
    }
    fn chip_ev(&self) -> bool {
        false
    }
}

fn rnd(seed: u64) -> f32 {
    let mut x = seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x2545f4914f6cdd1d;
    for _ in 0..4 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// `range` with one weight for the suited and one for the offsuit combos of two ranks, so that every suit swap keeps it.
fn symmetric_range(seed: u64, density: f32) -> Vec<f32> {
    let by_class = range(seed, density);
    (0..1326usize)
        .map(|c| {
            let (a, b) = theta_postflop::cards::combo_cards(c);
            by_class[((a / 4).max(b / 4) as usize * 13 + (a / 4).min(b / 4) as usize) * 2 + (a % 4 == b % 4) as usize]
        })
        .collect()
}

/// About `density` of the combos, weights in (0.2, 1].
fn range(seed: u64, density: f32) -> Vec<f32> {
    (0..1326u64).map(|c| if rnd(seed * 7919 + c) < density { 0.2 + 0.8 * rnd(seed * 104729 + c) } else { 0.0 }).collect()
}

fn menu(bet: &[f64], raise: &[f64], allin: bool) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), allin, ..Default::default() }
}

/// The spot of a tree class; the env var BOARD puts it on another board.
pub fn game(class: &str) -> Game {
    let board_env = std::env::var("BOARD").ok();
    let (board, pot, stacks, menus, cap, dens, compress): (&str, f64, [f64; 3], [StreetSizes; 3], u32, [f32; 3], bool) = match class {
        "river" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)], 2, [0.35, 0.25, 0.2], false),
        // The river with the ranges growing in seat order: every second opponent has the larger range.
        "river_growing" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)], 2, [0.2, 0.25, 0.35], false),
        // Between the river and the turn, to place `auto`'s smallest tree (theta_runtime::device::MULTIWAY_SIZES).
        "river_big" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[33.0, 75.0, 150.0], &[60.0, 100.0], true)], 3, [0.35, 0.25, 0.2], false),
        "turn_mid" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[66.0], &[], false), menu(&[75.0], &[], false)], 1, [0.3, 0.2, 0.15], false),
        "turn" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[66.0], &[], true), menu(&[75.0], &[], true)], 2, [0.3, 0.2, 0.15], false),
        // Sizes between the river and the turn (results/gpu_crossover_2026-12-24), the turn's board and pot, by menu.
        "river_jam" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[], &[], true)], 1, [0.35, 0.25, 0.2], false),
        "river_mid" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[33.0, 75.0], &[100.0], true)], 2, [0.35, 0.25, 0.2], false),
        "turn_check" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[], &[], true)], 1, [0.3, 0.2, 0.15], false),
        "turn_river" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[75.0], &[], true)], 1, [0.3, 0.2, 0.15], false),
        "turn_jam" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[], &[], true), menu(&[], &[], true)], 1, [0.3, 0.2, 0.15], false),
        // The narrow and wide ends of the ranges.
        "river_narrow" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)], 2, [0.08, 0.06, 0.05], false),
        "turn_narrow" => ("Qh 9c 5d 2s", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[66.0], &[], false), menu(&[75.0], &[], false)], 1, [0.08, 0.06, 0.05], false),
        "river_wide" => ("Ks 8d 4c 7h 2s", 9.0, [97.5, 60.0, 80.0], [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)], 2, [0.8, 0.6, 0.5], false),
        "flop" => ("Jc 7c 6d", 10.0, [50.0, 50.0, 50.0], [menu(&[50.0], &[], true), menu(&[75.0], &[], true), menu(&[], &[], true)], 1, [0.12, 0.1, 0.08], false),
        // Clubs and spades are interchangeable: the only class with suit twins (`tie`; the others' ranges are random by combo).
        "turn_iso" => ("Qh 9h 5d 2d", 12.0, [60.0, 60.0, 60.0], [menu(&[], &[], false), menu(&[66.0], &[], true), menu(&[75.0], &[], true)], 2, [0.3, 0.2, 0.15], true),
        "label" => ("Jc 7c 6d", 10.0, [50.0, 50.0, 90.0], [menu(&[33.0], &[], true), menu(&[], &[], true), menu(&[], &[], true)], 2, [0.40, 0.25, 0.12], true),
        "label_wide" => ("Kd 8s 3h", 10.0, [60.0, 60.0, 60.0], [menu(&[33.0], &[], true), menu(&[], &[], true), menu(&[], &[], true)], 2, [0.5, 0.35, 0.2], true),
        _ => panic!("class: river | river_growing | river_big | turn_mid | turn | turn_iso | flop | label | label_wide"),
    };
    let board = board_env.as_deref().unwrap_or(board);
    let u = |x: f64| (x * UNIT as f64).round() as i64;
    let st: Vec<i64> = stacks.iter().map(|&s| u(s)).collect();
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: u(pot),
        stacks: st.clone(),
        menus: vec![menus.clone(); 3],
        cap,
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: Default::default(),
        round_to: UNIT,
        chip: theta_postflop::multiway::tree::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [true; 6],
    };
    let ranges: Vec<Vec<f32>> = (0..3).map(|p| if class == "turn_iso" { symmetric_range(p as u64 + 1, dens[p]) } else { range(p as u64 + 1, dens[p]) }).collect();
    let pays = std::env::var("PAYS").unwrap_or_default();
    let (value, behind): (Arc<dyn EndValue>, Vec<i64>) = match pays.as_str() {
        "" | "chips" => (Arc::new(ChipEv), st),
        "icm" | "pko" | "mtt" => {
            let mut all = st;
            if pays != "mtt" {
                all.extend(OUT.iter().map(|&s| u(s)));
            }
            let kind = if pays == "icm" { "icm" } else if pays == "pko" { "pko" } else { "mtt" };
            (Arc::new(Tournament(all.clone(), kind)), all)
        }
        _ => panic!("PAYS: chips | icm | pko | mtt"),
    };
    // As every solve's: counted from losing the pot.
    let payoff = PayoffModel::new(value, vec![0, 1, 2], behind, u(pot), Default::default(), None, UNIT).unwrap();
    Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 12 << 30, Some(compress)).unwrap()
}
