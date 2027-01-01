//! The judge of the four-player showdowns: every deal counted one by one (`Terminal::brute_values`), against the kernel
//! that `route` picks. Random ends of a hand (who folded, who is all-in for less), pots down to a few units so that odd
//! chips weigh, rake, boards that tie many hands, ranges that block each other, folded players' cards.

use super::exact::{Payoff, FEW_STEPS, MOST_ROUNDS};
use super::four::Counting;
use super::hardly_dealt::RangeSizes;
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

/// Each way to count.
const WAYS: [Counting; 3] = [
    Counting::AtOnce {
        few_hands: usize::MAX,
    },
    Counting::AtOnce { few_hands: 0 },
    Counting::HandByHand,
];

/// How far the EV of a hand left over may be off, in parts of the largest payoff (`exact.rs`).
const LEFT_OVER_WITHIN: f64 = 1e-6;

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
                    // Every way, whatever the number of hands.
                    for first in WAYS {
                        t.count_exactly(&u, first, Payoff::ByClass, |h, v| got[h] = v);
                        check(&t, true, &got, &want, &scale);
                    }
                }
                Route::Ordered { u } => {
                    // By pairs however few the deals, and as the solver does it.
                    for first in WAYS {
                        t.count_exactly(&u, first, Payoff::AnyOrder, |h, v| got[h] = v);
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

/// Ranges whose likely hands block each other, in every way the table below names: nearly every hand of the traverser can hardly be dealt. However the
/// ranges look, that may cost no more than going through one opponent's hands a few times, and the values must be as good as with care.
#[test]
fn likely_hands_that_block_each_other_stay_within_bounds() {
    // The weight of every other hand, and how far a value may be off. (With one in a thousand millions the rounding of going hand by hand shows; the results
    // are f32, right to 6e-8.)
    const RARE: [(f32, f64); 3] = [(1e-5, WITHIN), (1e-7, WITHIN), (1e-9, 10.0 * WITHIN)];
    // The likely hands, by player: pairs of cards; a card alone stands for every hand with it and a card from K to 8.
    let shapes: [(&str, [&str; PLAYERS]); 7] = [
        // (None: every hand with a weight of its own, from 1 down to a thousand millionth.)
        ("Ks9d4c2h8d", [""; PLAYERS]),
        (
            "Ks9d4c2h8d",
            ["KhKc KhKd", "KhKc KcKd", "KdKc KhKd", "KdKc KhKc"],
        ),
        (
            "Ks9d4c2h8d",
            [
                "KhKc KhKd KcKd AhKh",
                "KhKc KhKd KcKd KhQh",
                "KhKc KhKd KcKd AdKd",
                "KhKc KhKd KcKd KcQc",
            ],
        ),
        ("AsAh7c4d2s", ["Ad Ac", "Ad Ac", "Ad Ac", "Ad Ac"]),
        ("Ks9d4c2h8d", ["AsQs AsJs AsTs", "AsAh", "AsAd", "AsAc"]),
        ("Ks9d4c2h8d", ["7h6h", "AsAh", "AsAd", "AhAd"]),
        ("QsJs2c2d7h", ["As Ks", "As Ks", "As Ks", "Ah Kh"]),
    ];
    let cards = combo_cards_table();
    let card = |text: &str| crate::cards::parse_board(text).unwrap()[0];
    let combo = |a: u8, b: u8| combo_table()[a as usize][b as usize];
    let mut s = 0x4b4b_u64;
    let (mut left_over, mut largest_error, mut most_rounds) = (0, 0f64, 0);
    for (case, (board, likely)) in shapes
        .iter()
        .cycle()
        .take(if cfg!(miri) {
            1
        } else {
            shapes.len() * RARE.len()
        })
        .enumerate()
    {
        let board = crate::cards::parse_board(board).unwrap();
        let mask = board.iter().fold(0u64, |m, &c| m | 1 << c);
        let free = |c: u16| {
            let (low, high) = cards[c as usize];
            low != high && mask & (1 << low | 1 << high) == 0
        };
        let all: Vec<u16> = (0..1326u16).filter(|&c| free(c)).collect();
        let (strength, n_strength) = crate::multiway::solver::river_strengths(&board);
        let (rare, within) = RARE[case / shapes.len() % RARE.len()];
        let rare_hands = pick(&mut s, &[20, 50, 90]);
        let ranges = likely.map(|hands| {
            let likely: Vec<u16> = hands
                .split_whitespace()
                .flat_map(|hand| {
                    let first = card(&hand[..2]);
                    let seconds: Vec<u8> = if hand.len() == 4 {
                        vec![card(&hand[2..])]
                    } else {
                        ["K", "Q", "J", "T", "9", "8"]
                            .iter()
                            .flat_map(|r| {
                                ["c", "d", "h", "s"].map(|suit| card(&format!("{r}{suit}")))
                            })
                            .collect()
                    };
                    seconds
                        .into_iter()
                        .filter(move |&c| c != first)
                        .map(move |c| combo(first, c))
                        .collect::<Vec<_>>()
                })
                .filter(|&c| free(c))
                .collect();
            let mut range: Vec<(u16, f32)> = likely.iter().map(|&c| (c, 1.0)).collect();
            for _ in 0..rare_hands {
                let weight = if hands.is_empty() {
                    10f32.powf(-9.0 * ((rng(&mut s) >> 40) as f32 / (1 << 24) as f32))
                } else {
                    rare
                };
                range.push((pick(&mut s, &all), weight));
            }
            range.sort_by(|x, y| (x.0, -x.1).partial_cmp(&(y.0, -y.1)).unwrap());
            range.dedup_by_key(|hand| hand.0);
            range
        });
        let hands: Vec<Vec<u16>> = ranges
            .iter()
            .map(|r| r.iter().map(|hand| hand.0).collect())
            .collect();
        let reach: Vec<Vec<f32>> = ranges
            .iter()
            .map(|r| r.iter().map(|hand| hand.1).collect())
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
            let ones = vec![1.0; table.len()];
            let largest = table.iter().fold(0f64, |m, x| m.max(x.abs() as f64));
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
                let n = hands[trav].len();
                let (u, payoff) = match t.route(Kind::Fast) {
                    Route::Four { u } => (u, Payoff::ByClass),
                    Route::Ordered { u } => (u, Payoff::AnyOrder),
                    other => panic!("four players went to {other:?}"),
                };
                let (mut got, mut want, mut left) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
                let first = Counting::AtOnce {
                    few_hands: FEW_HANDS,
                };
                let extra = t.count_exactly(&u, first, payoff, |h, v| got[h] = v);
                let once = RangeSizes::of(&t).hand_by_hand().max(FEW_STEPS);
                // (The worst hand is always counted with care, and takes at most the two shorter ranges' pairs.)
                let mut lengths = [0, 1, 2, 3].map(|p| {
                    if p == trav {
                        usize::MAX
                    } else {
                        hands[p].len()
                    }
                });
                lengths.sort_unstable();
                let one_hand = lengths[0] * lengths[1];
                assert!(
                    extra.hand_by_hand <= MOST_ROUNDS && extra.steps <= once.max(one_hand),
                    "{likely:?}, {rare}: {extra:?}, once {once}"
                );
                let all: Vec<usize> = (0..n).collect();
                t.count_with_care(&all, &mut want);
                Terminal { table: &ones, ..t }.count_with_care(&all, &mut left);
                most_rounds = most_rounds.max(extra.hand_by_hand);
                left_over += extra.left_over.len();
                for &h in extra.left_over.iter().filter(|&&h| left[h] != 0.0) {
                    largest_error =
                        largest_error.max((got[h] - want[h]).abs() / (largest * left[h]));
                }
                for h in 0..n {
                    let scale = largest * left[h];
                    assert!((got[h] - want[h]).abs() <= within * scale, "{likely:?}, rare {rare}, {} hands, player {trav}, hand {:?}: {} against {}, scale {scale}, {extra:?}", n, cards[hands[trav][h] as usize], got[h], want[h]);
                }
            }
        }
    }
    println!("{left_over} hands left over, EV off by at most {largest_error:.1e} of the largest payoff; at most {most_rounds} rounds");
    assert!(largest_error < LEFT_OVER_WITHIN);
}
