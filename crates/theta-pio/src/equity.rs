//! Combo equity against one range, in the order `calc_eq` prints (Pio's `calc_eq`, f32 and its flop doubling;
//! moved from theta-cards' `equity` in refactor phase 6: only theta-pio's commands use it).
//!
//! For one river, hands are grouped by `eval` rank. A hand's numerator is
//! `wins + 0.5 * ties` and its denominator is the villain weight that does not
//! share a card with it. Both include the hand's own villain weight in the
//! group, then remove it again through the two card buckets, so a hand is not
//! matched against itself. Turn and flop add every runout. A flop then doubles
//! both buffers: the edge binary does that before the `* 0.5` on the numerator,
//! which leaves the ratio alone and doubles the weight line.

use theta_cards::cards::{all_combos, mask_of, Card, NUM_CARDS, NUM_COMBOS};
use theta_cards::eval::eval;

/// `(numerator, denominator)` for all 1326 combos. `numerator / denominator` is
/// the equity in `[0, 1]`. Dead combos stay zero.
pub fn equity_vs(villain: &[f32], board: &[Card]) -> (Vec<f32>, Vec<f32>) {
    let (num, den) = equity_mass(villain, board);
    let flop = board.len() == 3;
    let num: Vec<f32> = num
        .into_iter()
        .map(|x| {
            let x = x as f32 * 0.5;
            if flop {
                x + x
            } else {
                x
            }
        })
        .collect();
    let den: Vec<f32> = den
        .into_iter()
        .map(|x| {
            let x = x as f32;
            if flop {
                x + x
            } else {
                x
            }
        })
        .collect();
    (num, den)
}

/// Raw sums before the `* 0.5` and the flop doubling. Numerator is `2 * wins + ties`.
fn equity_mass(villain: &[f32], board: &[Card]) -> (Vec<f64>, Vec<f64>) {
    let mut num = vec![0.0f64; NUM_COMBOS];
    let mut den = vec![0.0f64; NUM_COMBOS];
    match board.len() {
        5 => add_river(&mut num, &mut den, villain, board),
        4 => {
            for card in 0..NUM_CARDS as u8 {
                if board.contains(&card) {
                    continue;
                }
                let mut river = board.to_vec();
                river.push(card);
                add_river(&mut num, &mut den, villain, &river);
            }
        }
        3 => {
            for turn in 0..NUM_CARDS as u8 {
                if board.contains(&turn) {
                    continue;
                }
                for river_card in 0..NUM_CARDS as u8 {
                    if river_card == turn || board.contains(&river_card) {
                        continue;
                    }
                    let mut river = board.to_vec();
                    river.push(turn);
                    river.push(river_card);
                    add_river(&mut num, &mut den, villain, &river);
                }
            }
        }
        _ => {}
    }
    (num, den)
}

struct Live {
    idx: usize,
    c1: usize,
    c2: usize,
    w: f64,
    rank: u32,
}

fn add_river(num: &mut [f64], den: &mut [f64], villain: &[f32], board: &[Card]) {
    let blocked = mask_of(board);
    let mut hands = Vec::with_capacity(1081);
    for (idx, &(a, b)) in all_combos().iter().enumerate() {
        if blocked & (1u64 << a | 1u64 << b) != 0 {
            continue;
        }
        let mut cards = Vec::with_capacity(board.len() + 2);
        cards.extend_from_slice(board);
        cards.push(a);
        cards.push(b);
        hands.push(Live {
            idx,
            c1: a as usize,
            c2: b as usize,
            w: villain[idx] as f64,
            rank: eval(&cards),
        });
    }
    hands.sort_by_key(|h| h.rank);

    let mut worse = 0.0f64;
    let mut worse_card = [0.0f64; NUM_CARDS];
    let mut i = 0;
    while i < hands.len() {
        let rank = hands[i].rank;
        let mut j = i + 1;
        while j < hands.len() && hands[j].rank == rank {
            j += 1;
        }
        let mut group_w = 0.0f64;
        let mut group_card = [0.0f64; NUM_CARDS];
        for h in &hands[i..j] {
            group_w += h.w;
            group_card[h.c1] += h.w;
            group_card[h.c2] += h.w;
        }
        for h in &hands[i..j] {
            // `2 * wins + ties`, with this hand's own weight removed by the card buckets.
            let raw = h.w + worse + worse + group_w
                - 2.0 * worse_card[h.c1]
                - 2.0 * worse_card[h.c2]
                - group_card[h.c1]
                - group_card[h.c2];
            num[h.idx] += raw;
        }
        worse += group_w;
        for c in 0..NUM_CARDS {
            worse_card[c] += group_card[c];
        }
        i = j;
    }
    for h in &hands {
        den[h.idx] += h.w + worse - worse_card[h.c1] - worse_card[h.c2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::cards::{combo_index, parse_board, rank};
    use theta_cards::combo_range::ComboRange as Range;

    fn aa_kk(board: &str) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let villain = Range::parse("KK").unwrap();
        let hero = Range::parse("AA").unwrap();
        let board = parse_board(board).unwrap();
        let (num, den) = equity_vs(&villain.0, &board);
        (num, den, hero.0)
    }

    #[test]
    fn river_tie_and_nuts() {
        let (num, den, _) = aa_kk("2c3d4h5s6c");
        let combos = all_combos();
        for (i, &(a, b)) in combos.iter().enumerate() {
            let pair = rank(a) == rank(b);
            let aa = pair && rank(a) == 12;
            let sevens = pair && rank(a) == 5;
            if aa {
                assert_eq!(num[i], 3.0, "{}", theta_cards::cards::combo_str((a, b)));
                assert_eq!(den[i], 6.0);
            } else if sevens {
                // 7-6-5-4-3 beats the board straight. KK does not contain a seven.
                assert_eq!(num[i], 6.0);
                assert_eq!(den[i], 6.0);
            }
        }
        let (num, den, _) = aa_kk("2c2d2h2s3c");
        let ad_ac = combo_index(49, 48);
        assert_eq!(num[ad_ac], 6.0);
        assert_eq!(den[ad_ac], 6.0);
        // KsKh against AA: kings full loses to aces full, and the six aces are all live.
        let ks_kh = combo_index(11 * 4 + 3, 11 * 4 + 2);
        let villain = Range::parse("AA").unwrap();
        let board = parse_board("2c2d2h2s3c").unwrap();
        let (num, den) = equity_vs(&villain.0, &board);
        assert_eq!(num[ks_kh], 0.0);
        assert_eq!(den[ks_kh], 6.0);
    }

    #[test]
    fn flop_doubles_both_buffers() {
        let villain = Range::parse("KK").unwrap();
        let board = parse_board("Kc7h2d").unwrap();
        let (raw_n, raw_d) = equity_mass(&villain.0, &board);
        let (num, den) = equity_vs(&villain.0, &board);
        let i = combo_index(51, 50); // AsAh, live on this flop
        assert!((num[i] as f64 - raw_n[i]).abs() < 1e-3);
        assert!((den[i] as f64 - raw_d[i] * 2.0).abs() < 1e-2);
        assert!(raw_d[i] > 0.0);
    }

    #[test]
    fn turn_does_not_double() {
        let villain = Range::parse("KK").unwrap();
        let board = parse_board("Kc7h2d4s").unwrap();
        let (raw_n, raw_d) = equity_mass(&villain.0, &board);
        let (num, den) = equity_vs(&villain.0, &board);
        let i = combo_index(51, 50);
        assert!((num[i] as f64 - raw_n[i] * 0.5).abs() < 1e-3);
        assert!((den[i] as f64 - raw_d[i]).abs() < 1e-2);
    }
}
