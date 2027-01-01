//! The judge of the four-player showdowns: every deal counted one by one (`Terminal::brute_values`), against the kernel
//! that `route` picks. Random ends of a hand (who folded, who is all-in for less), pots down to a few units so that odd
//! chips weigh, rake, boards that tie many hands, ranges that block each other, folded players' cards.

use super::hardly_dealt::{Extra, FEW_STEPS};
use super::tests::rng;
use super::*;
use crate::multiway::payoff::{Before, EndValue, HandEnd, PayoffModel, RakeRule};
use crate::multiway::tree::EndKey;
use std::sync::Arc;
use theta_runtime::error::Error;

const PLAYERS: usize = 4;
/// How far a value may be from the count, in parts of what the deals beside the hand weigh times the largest payoff. (Not of all triples of
/// hands: next to those, the error on a hand that can hardly be dealt does not show.)
const WITHIN: f64 = 1e-7;

struct Chips;
impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn pick<T: Copy>(s: &mut u64, of: &[T]) -> T {
    of[(rng(s) >> 20) as usize % of.len()]
}

/// A random end of a hand and its payoffs.
fn end(s: &mut u64, value: Arc<dyn EndValue>) -> (Vec<f32>, Vec<bool>) {
    let size = pick(s, &[3, 40, 1_000, 700_000]);
    let mut amount = |from: i64| from + (rng(s) >> 20) as i64 % size;
    let pot = amount(1);
    let behind: Vec<i64> = (0..PLAYERS).map(|_| amount(0)).collect();
    let bet = amount(0);
    let fee = amount(0);
    let mut folded: Vec<bool> = (0..PLAYERS).map(|_| rng(s) >> 20 & 3 == 0).collect();
    folded[(rng(s) >> 20) as usize % PLAYERS] = false;
    // Who stays calls the bet with all he has or less; who folded has put in some of it.
    let invested = (0..PLAYERS)
        .map(|p| {
            if folded[p] {
                bet.min(behind[p]) / 2
            } else {
                bet.min(behind[p])
            }
        })
        .collect();
    let rake = (rng(s) >> 20 & 1 == 0).then_some(RakeRule {
        fraction: 0.05,
        cap: 1 + fee / 4,
    });
    let model = PayoffModel::new(
        value,
        (0..PLAYERS).collect(),
        behind,
        pot,
        Before::default(),
        rake,
        1,
    )
    .unwrap();
    (
        model
            .table(
                &EndKey {
                    invested,
                    folded: folded.clone(),
                },
                &mut Default::default(),
            )
            .unwrap(),
        folded,
    )
}

/// `check(terminal, whether its payoff is one by class, kernel's values, counted values, by hand what the deals beside it
/// weigh times the largest payoff)` on random ends under `value`.
fn judge(
    cases: usize,
    value: Arc<dyn EndValue>,
    mut check: impl FnMut(&Terminal, bool, &[f64], &[f64], &[f64]),
) {
    let cards = combo_cards_table();
    let mut s = 0x2027_0101_u64;
    for case in 0..cases {
        let board: Vec<u8> = match case % 4 {
            // The board plays for most hands; two pair on it; any.
            0 => vec![47, 43, 39, 35, 30],
            1 => vec![28, 29, 12, 13, 3],
            _ => {
                let mut deck: Vec<u8> = (0..52).collect();
                (0..5)
                    .map(|_| deck.swap_remove((rng(&mut s) >> 20) as usize % deck.len()))
                    .collect()
            }
        };
        let mask = board.iter().fold(0u64, |m, &c| m | 1 << c);
        let (strength, n_strength) = crate::multiway::solver::river_strengths(&board);
        // Hands from a few cards block each other often: some have no deal at all.
        let deck = pick(&mut s, &[10, 14, 30, 52]);
        let among = rng(&mut s) | rng(&mut s) << 32;
        let free: Vec<u8> = (0..52).filter(|c| mask >> c & 1 == 0).collect();
        let used: Vec<u8> = (0..deck.min(free.len()))
            .map(|i| free[(i + among as usize % free.len()) % free.len()])
            .collect();
        let combos: Vec<u16> = (0..1326)
            .filter(|&c| used.contains(&cards[c as usize].0) && used.contains(&cards[c as usize].1))
            .collect();
        let hands: Vec<Vec<u16>> = (0..PLAYERS)
            .map(|_| {
                let n = pick(&mut s, &[1, 6, 14]);
                let mut of: Vec<u16> = (0..n).map(|_| pick(&mut s, &combos)).collect();
                of.sort_unstable();
                of.dedup();
                of
            })
            .collect();
        // Ranges with every hand about as likely, and with a few likely ones that may block all the rest.
        let small: &[f32] = pick(
            &mut s,
            &[
                &[0.0, 1.0, 0.5, 1e-6, 0.3][..],
                &[1.0, 1e-3, 1e-3, 1e-3, 1e-3],
                &[1.0, 1e-6, 1e-6, 1e-6, 1e-6, 1e-6, 1e-9],
            ],
        );
        let reach: Vec<Vec<f32>> = hands
            .iter()
            .map(|h| {
                h.iter()
                    .map(|_| pick(&mut s, small) * ((rng(&mut s) >> 40) as f32 / (1 << 24) as f32))
                    .collect()
            })
            .collect();
        let reach: Vec<&[f32]> = reach.iter().map(|r| &r[..]).collect();
        let (table, folded) = end(&mut s, value.clone());
        let showdown = folded.iter().filter(|f| !**f).count() > 1;
        let (strength, n_strength) = if showdown {
            (strength, n_strength)
        } else {
            (vec![0; 1326], 1)
        };
        for trav in 0..PLAYERS {
            let t = Terminal {
                trav,
                hands: &hands,
                strength: &strength,
                n_strength,
                reach: &reach,
                table: &table,
                folded: &folded,
                board: mask,
                order: None,
            };
            let (mut got, mut want) = (vec![0.0; hands[trav].len()], vec![0.0; hands[trav].len()]);
            t.brute_values(|h, v| want[h] = v);
            let size = table.iter().fold(0f64, |m, x| m.max(x.abs() as f64));
            let (ones, mut scale) = (vec![1.0; table.len()], vec![0.0; hands[trav].len()]);
            Terminal {
                table: &ones,
                hands: &hands,
                strength: &strength,
                reach: &reach,
                folded: &folded,
                ..t
            }
            .brute_values(|h, v| scale[h] = v * size);
            match t.route(Kind::Fast) {
                Route::Four { u } => {
                    // Both ways, whatever the number of hands; each with the likely hands taken out even where few steps would do.
                    for few_hands in [usize::MAX, 0] {
                        for few_steps in [0, FEW_STEPS] {
                            t.count_exactly(
                                &|t, values, left| t.count_by_class(&u, few_hands, values, left),
                                few_steps,
                                |h, v| got[h] = v,
                            );
                            check(&t, true, &got, &want, &scale);
                        }
                    }
                }
                Route::Ordered { u } => {
                    // As the solver does it, and by pairs however few the deals.
                    for few_steps in [0, FEW_STEPS] {
                        t.any_four_by_pairs(&u, few_steps, |h, v| got[h] = v);
                        check(&t, false, &got, &want, &scale);
                    }
                    t.any_four(&u, |h, v| got[h] = v);
                    check(&t, false, &got, &want, &scale);
                }
                other => panic!("four players went to {other:?}"),
            }
        }
    }
}

/// Prizes as under a tournament model: a stack is worth less than in proportion, and it matters who else has the rest of the
/// chips; whoever busts a player gets a bounty.
struct Prizes;
impl EndValue for Prizes {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        let weight = |s: i64| (s as f64).sqrt();
        let all = end.stacks.iter().map(|&s| weight(s)).sum::<f64>();
        let mut value: Vec<f64> = end
            .stacks
            .iter()
            .map(|&s| 100.0 * weight(s) / all)
            .collect();
        for by in end.busted_by.iter().flatten() {
            by.iter().for_each(|&p| value[p] += 7.0 / by.len() as f64);
        }
        Ok(value)
    }
    fn chip_ev(&self) -> bool {
        false
    }
}

/// Every value within `WITHIN` of the count, and exactly 0 where the count is; at least `by_pairs` of them by `ordered.rs`.
fn counted_deal_by_deal(cases: usize, value: Arc<dyn EndValue>, by_pairs: usize) {
    let (mut worst, mut blocked, mut seen) = (0f64, 0, [0; 2]);
    judge(
        if cfg!(miri) { 4 } else { cases },
        value,
        |t, by_class, got, want, scale| {
            for (h, ((&g, &w), &scale)) in got.iter().zip(want).zip(scale).enumerate() {
                assert!((g - w).abs() <= WITHIN * scale, "hand {h}, folded {:?}, traverser {}, by class {by_class}: {g} against {w}, scale {scale}", t.folded, t.trav);
                worst = worst.max((g - w).abs() / scale.max(f64::MIN_POSITIVE));
                if w == 0.0 {
                    assert_eq!(
                        g, 0.0,
                        "a hand without a deal, or that wins nothing, is worth exactly 0"
                    );
                    blocked += 1;
                }
                seen[by_class as usize] += 1;
            }
        },
    );
    println!("values by pairs and by class {seen:?}, {blocked} exactly 0, worst {worst:.1e} of what is left beside the hand");
    assert!(cfg!(miri) || blocked > 100 && seen[0] > by_pairs && seen[1] > 1_000);
}

#[test]
fn four_players_for_chips() {
    counted_deal_by_deal(1_500, Arc::new(Chips), 30);
}

#[test]
fn four_players_for_prizes_and_bounties() {
    counted_deal_by_deal(1_500, Arc::new(Prizes), 20_000);
}

/// Cards that players who folded before the board are likely to hold (bunching): the weights reach both kernels as they
/// reach the count, for chips and for prizes.
#[test]
fn four_players_with_bunching_weights() {
    use crate::multiway::bunching::{eval, BoardWeights, Weights};
    for value in [Arc::new(Chips) as Arc<dyn EndValue>, Arc::new(Prizes)] {
        let mut s = 0xb04c_u64;
        judge(
            if cfg!(miri) { 2 } else { 100 },
            value,
            |t, _, _, _, scale| {
                let q = t
                    .hands
                    .iter()
                    .map(|h| {
                        h.iter()
                            .map(|_| (rng(&mut s) >> 40) as f32 / (1 << 23) as f32)
                            .collect()
                    })
                    .collect();
                let weights = Weights {
                    boards: [(t.board, BoardWeights { rb: 0.5, q })].into(),
                    folded: 2,
                };
                let (mut got, mut want) = (
                    vec![0f32; t.hands[t.trav].len()],
                    vec![0f32; t.hands[t.trav].len()],
                );
                eval(Some(&weights), t, Kind::Fast, &mut got);
                eval(Some(&weights), t, Kind::Brute, &mut want);
                for ((g, w), scale) in got.iter().zip(&want).zip(scale) {
                    // (f32 results; the weights are at most 2 a player: 8 for three, 2 for the hand, times `rb`.)
                    assert!(
                        (g - w).abs() as f64 <= 8e-6 * scale + 1e-6 * w.abs() as f64,
                        "{g} against {w}"
                    );
                }
            },
        );
    }
}

/// Kings nearly always, and no two opponents can have them at once: every hand of the traverser is hardly dealt. Then not every hand may
/// be counted with care, which takes the third power of the ranges: a few quick counts must do.
#[test]
fn likely_hands_that_block_each_other_take_a_few_quick_counts() {
    let card = |text: &str| crate::cards::parse_board(text).unwrap()[0];
    let combo = |a: &str, b: &str| combo_table()[card(a) as usize][card(b) as usize];
    let board = crate::cards::parse_board("Ks9d4c2h8d").unwrap();
    let mask = board.iter().fold(0u64, |m, &c| m | 1 << c);
    let (strength, n_strength) = crate::multiway::solver::river_strengths(&board);
    let cards = combo_cards_table();
    let kings = [
        ["KhKc", "KhKd"],
        ["KhKc", "KcKd"],
        ["KdKc", "KhKd"],
        ["KdKc", "KhKc"],
    ]
    .map(|two| two.map(|hand| combo(&hand[..2], &hand[2..])));
    let mut s = 0x4b4b_u64;
    for (rare_hands, weight) in [
        (24, 1e-7),
        (95, 1e-7),
        (55, 1e-5),
        (if cfg!(miri) { 24 } else { 450 }, 1e-7),
    ] {
        let others: Vec<u16> = (0..1326u16)
            .filter(|&c| {
                let (low, high) = cards[c as usize];
                mask & (1 << low | 1 << high) == 0 && !kings.iter().flatten().any(|k| *k == c)
            })
            .collect();
        let hands: Vec<Vec<u16>> = kings
            .iter()
            .map(|two| {
                let rare = (0..rare_hands).map(|_| pick(&mut s, &others));
                let mut hands: Vec<u16> = two.iter().copied().chain(rare).collect();
                hands.sort_unstable();
                hands.dedup();
                hands
            })
            .collect();
        let reach: Vec<Vec<f32>> = hands
            .iter()
            .zip(&kings)
            .map(|(hands, two)| {
                hands
                    .iter()
                    .map(|c| if two.contains(c) { 1.0 } else { weight })
                    .collect()
            })
            .collect();
        let reach: Vec<&[f32]> = reach.iter().map(|r| &r[..]).collect();
        for value in [Arc::new(Chips) as Arc<dyn EndValue>, Arc::new(Prizes)] {
            let model = PayoffModel::new(
                value,
                (0..PLAYERS).collect(),
                vec![60; PLAYERS],
                40,
                Before::default(),
                None,
                1,
            )
            .unwrap();
            let folded = vec![false; PLAYERS];
            let end = EndKey {
                invested: vec![20; PLAYERS],
                folded: folded.clone(),
            };
            let table = model.table(&end, &mut Default::default()).unwrap();
            for trav in 0..PLAYERS {
                let t = Terminal {
                    trav,
                    hands: &hands,
                    strength: &strength,
                    n_strength,
                    reach: &reach,
                    table: &table,
                    folded: &folded,
                    board: mask,
                    order: None,
                };
                let mut got = vec![0.0; hands[trav].len()];
                // At most two of his hands are left to count with care.
                let most_hands = hands.iter().map(Vec::len).max().unwrap();
                let two_hands = 2 * most_hands * most_hands;
                let extra: Extra = match t.route(Kind::Fast) {
                    Route::Four { u } => t.count_exactly(
                        &|t, values, left| t.count_by_class(&u, four::FEW_HANDS, values, left),
                        FEW_STEPS,
                        |h, v| got[h] = v,
                    ),
                    Route::Ordered { u } => t.any_four_by_pairs(&u, FEW_STEPS, |h, v| got[h] = v),
                    other => panic!("four players went to {other:?}"),
                };
                assert!(
                    extra.steps <= two_hands && extra.quick_counts <= 16,
                    "{rare_hands} rare hands: {extra:?}"
                );
                // (Every hand with care: 450 hands a player would take minutes.)
                if rare_hands < 100 {
                    let (mut want, mut left) = (vec![0.0; got.len()], vec![0.0; got.len()]);
                    t.count_with_care(|_| true, &mut want);
                    let ones = vec![1.0; table.len()];
                    Terminal { table: &ones, ..t }.count_with_care(|_| true, &mut left);
                    let largest = table.iter().fold(0f64, |m, x| m.max(x.abs() as f64));
                    for ((g, w), left) in got.iter().zip(&want).zip(&left) {
                        assert!((g - w).abs() <= WITHIN * largest * left, "{g} against {w}");
                    }
                }
            }
        }
    }
}
