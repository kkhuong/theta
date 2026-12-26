//! FGS in 2-way and 3-way postflop spots against a second calculation that shares no code with it: the players sit on chairs, the
//! button and the blinds move by the rules of play, and the next hand is solved by `nash` (push or fold under ICM, whole
//! ranges) instead of by FGS's own thresholds. Depth 1, so that one hand is all that is played. In theta's own mode, as users
//! get it (`cargo test` sets HRC mode, .cargo/config.toml).
//! Blinds 100/50, ante as said, payouts 50/30/20.

use serde_json::{json, Value};
use std::collections::HashMap;
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::tree::{EndKey, UNIT};
use theta_preflop::compat::{self, Compat};
use theta_study::spots::blinds::Blinds;
use theta_study::spots::icm::{Payoffs, TableArgs};

const BLINDS: Blinds = Blinds { small: 50.0, big: 100.0, named: true };

const PAYOUTS: [f64; 3] = [50.0, 30.0, 20.0];
const POT: f64 = 300.0;

/// The next hand: the players in preflop order (the big blind last), and whether nobody posts the small blind.
///
/// `chips`: by chair, clockwise; the last chair has the big blind now, the one before it the small blind and the one
/// before that the button (two players: the small blind is the button).
fn next_hand(chips: &[f64], moving: bool) -> (Vec<usize>, bool) {
    let n = chips.len();
    let live = |c: usize| chips[c] > 0.0;
    let after = |c: usize| (1..=n).map(|k| (c + k) % n).find(|&c| live(c)).unwrap();
    let bb_now = n - 1;
    let players = (0..n).filter(|&c| live(c)).count();
    let (big, dead) = if players == 2 {
        // The next player after the big blind posts it; with a moving button the button goes to the next player first,
        // and gives way only when the same player would have the big blind again.
        let big = if moving && n > 2 {
            let button = after(n - 3);
            let other = after(button);
            if other == bb_now {
                button
            } else {
                other
            }
        } else {
            after(bb_now)
        };
        (big, false)
    } else if moving {
        (after(after(after(n - 3))), false)
    } else {
        // Dead button: the big blind moves one player on, the small blind one chair, to where the big blind was.
        (after(bb_now), !live(bb_now))
    };
    let mut order = Vec::new();
    let mut c = big;
    for _ in 0..players {
        c = after(c);
        order.push(c);
    }
    (order, dead)
}

/// What everybody has after a hand that began with `start` and left `chips`, when one more hand is played: by chair.
fn by_hand(
    start: &[f64],
    chips: &[f64],
    moving: bool,
    blinds: &Value,
    solved: &mut HashMap<String, Vec<f64>>,
) -> Vec<f64> {
    let (order, dead) = next_hand(chips, moving);
    let mut args = json!({"stacks": order.iter().map(|&c| chips[c]).collect::<Vec<_>>(), "skip_sb": dead, "iterations": 60,
        "equity": {"model": "icm", "payouts": PAYOUTS}});
    args.as_object_mut()
        .unwrap()
        .extend(blinds.as_object().unwrap().clone());
    let ev = solved.entry(args.to_string()).or_insert_with(|| {
        let r = theta_api::call("nash", &args)
            .unwrap_or_else(|e| panic!("{args}: {e}"))
            .json;
        r["ev"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect()
    });
    // Who busts takes the places below the players left, the bigger stack before the hand the higher one.
    let place = |c: usize| {
        order.len()
            + (0..chips.len())
                .filter(|&d| chips[d] <= 0.0 && start[d] > start[c])
                .count()
    };
    let mut out: Vec<f64> = (0..chips.len())
        .map(|c| PAYOUTS.get(place(c)).copied().unwrap_or(0.0))
        .collect();
    for (&c, v) in order.iter().zip(ev) {
        out[c] = *v;
    }
    out
}

#[test]
fn postflop_ends_are_worth_the_next_hand_from_the_chairs() {
    compat::set(Compat::Fixed);
    let mut solved = HashMap::new();
    // Behind, by chair, the big blind last: short, middle and deep, unequal; the button the shortest and the longest of three;
    // a big blind of the next hand who cannot pay it and the ante (what the two kinds of big blind ante are about).
    let tables: [&[f64]; 7] = [
        &[1400.0, 900.0],
        &[2500.0, 600.0, 1100.0],
        &[500.0, 1600.0, 900.0],
        &[130.0, 900.0, 700.0],
        &[700.0, 1900.0, 450.0, 1200.0],
        &[4000.0, 800.0, 2600.0, 1500.0],
        &[900.0, 2100.0, 350.0, 1300.0, 650.0],
    ];
    let mut worst = (0.0, String::new());
    let mut checked = 0;
    for behind in tables {
        let n = behind.len();
        for (ante, kind) in [
            (12.0, "regular"),
            (100.0, "bb_blind_first"),
            (100.0, "bb_ante_first"),
        ] {
            if n > 3 && kind != "regular" {
                continue;
            }
            let blinds =
                json!({"big_blind": 100, "small_blind": 50, "ante": ante, "ante_type": kind});
            for moving in [false, true] {
                // Enough of each: every pair of seats with every button rule and ante kind is minutes of nash.
                if moving && (n == 5 || kind != "regular") {
                    continue;
                }
                // After the flop the seats from the small blind on act in turn (two players: the big blind first).
                let turn: Vec<usize> = if n == 2 {
                    vec![1, 0]
                } else {
                    (0..n).map(|k| (n - 2 + k) % n).collect()
                };
                for a in 0..n {
                    for b in a + 1..n {
                        let [oop, ip] = [turn[a], turn[b]];
                        let table = TableArgs {
                            table_stacks: Some(behind.to_vec()),
                            seats: Some([oop, ip]),
                            ante: Some(ante),
                            ante_type: Some(serde_json::from_value(json!(kind)).unwrap()),
                            moving_button: Some(moving),
                            ..Default::default()
                        };
                        let stack = behind[oop].min(behind[ip]);
                        let payoffs = Payoffs::new(
                            &json!({"model": "fgs", "payouts": PAYOUTS, "depth": 1}),
                            &table,
                            BLINDS,
                            POT,
                            stack,
                            None,
                        )
                        .unwrap();
                        // OOP wins the pot, IP does, and all-in with the shorter of the two losing.
                        let mut ends = vec![
                            ([behind[oop] + POT, behind[ip]], false),
                            ([behind[oop], behind[ip] + POT], false),
                        ];
                        ends.push(if behind[oop] < behind[ip] {
                            ([0.0, behind[oop] + behind[ip] + POT], true)
                        } else {
                            ([behind[oop] + behind[ip] + POT, 0.0], true)
                        });
                        for (fin, showdown) in ends {
                            let got = payoffs.final_stacks(fin, false, showdown).unwrap();
                            let mut chips = behind.to_vec();
                            (chips[oop], chips[ip]) = (fin[0], fin[1]);
                            if chips.iter().filter(|c| **c > 0.0).count() < 2 {
                                continue;
                            }
                            let want = by_hand(behind, &chips, moving, &blinds, &mut solved);
                            for (p, seat) in [oop, ip].into_iter().enumerate() {
                                let gap = (got[p] - want[seat]).abs();
                                let at = format!("{behind:?}, seats [{oop}, {ip}], {kind}, moving {moving}, left {fin:?}: {got:?} for {want:?}");
                                if std::env::var("SHOW").is_ok() {
                                    println!("{gap:.3} {at}");
                                }
                                checked += 1;
                                if gap > worst.0 {
                                    worst = (gap, at);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "{checked} values, {} hands solved; largest gap {:.3}: {}",
        solved.len(),
        worst.0,
        worst.1
    );
    assert!(worst.0 < 0.1, "{:.3}: {}", worst.0, worst.1);
}

/// The same for 3-way pots: everybody all-in, each of the three the winner, so up to two players bust at once.
#[test]
fn three_way_ends_are_worth_the_next_hand_from_the_chairs() {
    compat::set(Compat::Fixed);
    let mut solved = HashMap::new();
    let tables: [(&[f64], [usize; 3]); 4] = [
        (&[500.0, 1600.0, 900.0], [1, 2, 0]),
        (&[600.0, 400.0, 1500.0, 1100.0], [3, 0, 1]),
        (&[2600.0, 1900.0, 450.0, 1200.0], [2, 3, 1]),
        (&[900.0, 2100.0, 350.0, 1300.0, 650.0], [3, 4, 2]),
    ];
    let (mut worst, mut two_bust) = ((0.0, String::new()), 0);
    for (behind, seats) in tables {
        for moving in [false, true] {
            let players: Vec<Value> = seats.iter().map(|&s| json!({"name": format!("s{s}"), "stack": behind[s], "range": "AA", "seat": s})).collect();
            let blinds =
                json!({"big_blind": 100, "small_blind": 50, "ante": 12.0, "ante_type": "regular"});
            let p = parse(&json!({"board": "Kc Qd 7h 4s 2c", "pot": POT, "players": players, "table_stacks": behind, "big_blind": blinds["big_blind"], "small_blind": blinds["small_blind"], "ante": blinds["ante"], "ante_type": blinds["ante_type"], "moving_button": moving,
                "bets": {"bet": [50], "raise": [], "allin": true}, "equity": {"model": "fgs", "payouts": PAYOUTS, "depth": 1}}))
            .unwrap();
            for winner in 0..3 {
                let key = EndKey {
                    invested: seats
                        .iter()
                        .map(|&s| (behind[s] * UNIT as f64) as i64)
                        .collect(),
                    folded: vec![false; 3],
                };
                let strength: Vec<Option<u32>> = (0..3)
                    .map(|q| Some(if q == winner { 9 } else { q as u32 }))
                    .collect();
                let (end, _) = p.payoff.end_state(&key, &strength);
                let chips: Vec<f64> = end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect();
                let left = chips.iter().filter(|c| **c > 0.0).count();
                if left < 2 {
                    continue;
                }
                two_bust += usize::from(left + 2 == behind.len());
                let got = p.payoff.value.value(&end).unwrap();
                let want = by_hand(behind, &chips, moving, &blinds, &mut solved);
                for (g, w) in got.iter().zip(&want) {
                    if (g - w).abs() > worst.0 {
                        worst = ((g - w).abs(), format!("{behind:?}, seats {seats:?}, moving {moving}, left {chips:?}: {got:?} for {want:?}"));
                    }
                }
            }
        }
    }
    println!(
        "{} hands solved, {two_bust} with two busts; largest gap {:.3}: {}",
        solved.len(),
        worst.0,
        worst.1
    );
    assert!(two_bust >= 4, "{two_bust} hands in which two players bust");
    assert!(worst.0 < 0.1, "{:.3}: {}", worst.0, worst.1);
}

/// The continuation model in 2-way pots, who sits where: the end of a hand is worth the next hand from the chairs, solved
/// by `nash` with the ends of that hand paid by the same model. Without a seating two players sit right by themselves.
/// Its grid of stacks is coarse here (40 steps for two players, 45 for three; at 15 three-handed ends are 0.33 off, at 45 0.07), so the bar is wider than FGS's; with the seats
/// it took before 2026-12-24, OOP, IP and then the others, the ends are further off.
#[test]
fn the_continuation_model_is_worth_the_next_hand_from_the_chairs() {
    compat::set(Compat::Fixed);
    let tables: [(&[f64], usize); 5] = [
        (&[900.0, 300.0], 40),
        (&[300.0, 900.0], 40),
        (&[1500.0, 2500.0], 40),
        (&[6000.0, 4000.0], 40),
        (&[1200.0, 700.0, 2100.0], 45),
    ];
    for (behind, steps) in tables {
        let n = behind.len();
        let payouts = if n == 2 {
            vec![60.0, 40.0]
        } else {
            PAYOUTS.to_vec()
        };
        let equity = json!({"model": "continuation", "payouts": payouts, "steps": steps});
        let turn: Vec<usize> = if n == 2 {
            vec![1, 0]
        } else {
            (0..n).map(|k| (n - 2 + k) % n).collect()
        };
        let (mut right, mut wrong) = (0.0f64, 0.0f64);
        for a in 0..n {
            for b in a + 1..n {
                let [oop, ip] = [turn[a], turn[b]];
                let antes = TableArgs {
                    ante: Some(12.0),
                    ..Default::default()
                };
                let seated = TableArgs {
                    table_stacks: Some(behind.to_vec()),
                    seats: Some([oop, ip]),
                    ..antes.clone()
                };
                let stack = behind[oop].min(behind[ip]);
                let payoffs = Payoffs::new(&equity, &seated, BLINDS, POT, stack, None).unwrap();
                let others: Vec<f64> = (0..n)
                    .filter(|c| *c != oop && *c != ip)
                    .map(|c| behind[c])
                    .collect();
                let loose = Payoffs::new(
                    &equity,
                    &TableArgs {
                        stacks: Some([behind[oop], behind[ip]]),
                        other_stacks: others,
                        ..antes
                    },
                    BLINDS,
                    POT,
                    stack,
                    None,
                );
                assert_eq!(
                    loose.is_ok(),
                    n == 2,
                    "{behind:?}: a seating is needed for three players, and only then"
                );
                for fin in [
                    [behind[oop] + POT, behind[ip]],
                    [behind[oop], behind[ip] + POT],
                ] {
                    let got = payoffs.final_stacks(fin, false, true).unwrap();
                    if let Ok(loose) = &loose {
                        assert_eq!(loose.final_stacks(fin, false, true).unwrap(), got);
                    }
                    let mut chips = behind.to_vec();
                    (chips[oop], chips[ip]) = (fin[0], fin[1]);
                    let next = |order: &[usize]| {
                        let r = theta_api::call(
                            "nash",
                            &json!({"stacks": order.iter().map(|&c| chips[c]).collect::<Vec<_>>(), "big_blind": 100, "small_blind": 50, "ante": 12, "iterations": 60, "equity": equity}),
                        )
                        .unwrap()
                        .json;
                        [oop, ip].map(|c| {
                            r["ev"][order.iter().position(|&o| o == c).unwrap()]
                                .as_f64()
                                .unwrap()
                        })
                    };
                    let gap = |v: [f64; 2]| (v[0] - got[0]).abs().max((v[1] - got[1]).abs());
                    right = right.max(gap(next(&next_hand(&chips, false).0)));
                    // OOP, IP, others as this hand's preflop order, moved on by one.
                    let mut old: Vec<usize> = [oop, ip]
                        .into_iter()
                        .chain((0..n).filter(|c| *c != oop && *c != ip))
                        .collect();
                    old.rotate_left(1);
                    wrong = wrong.max(gap(next(&old)));
                }
            }
        }
        println!("{behind:?}: gap {right:.3}, with the old seats {wrong:.3}");
        assert!(
            right < 0.1 && wrong > 1.5 * right,
            "{behind:?}: {right:.3}, with the old seats {wrong:.3}"
        );
    }
}

/// The big blind busts with three players left: the next hand has no small blind. The continuation model values it as that hand
/// (until 2026-12-24: as one in which somebody posted). `nash` solves it with `skip_sb`, its ends paid by the same model.
#[test]
fn the_continuation_model_plays_a_dead_small_blind() {
    compat::set(Compat::Fixed);
    // [CO, BTN, SB, BB]: the BB, out of position and the shorter stack, loses all-in to the BTN or the CO.
    let behind = [900.0, 1400.0, 1100.0, 500.0];
    let equity = json!({"model": "continuation", "payouts": PAYOUTS, "steps": 45});
    let (mut right, mut posted) = (0.0f64, 0.0f64);
    for ip in [0, 1] {
        let table = TableArgs {
            table_stacks: Some(behind.to_vec()),
            seats: Some([3, ip]),
            ante: Some(12.0),
            ..Default::default()
        };
        let payoffs = Payoffs::new(&equity, &table, BLINDS, POT, 500.0, None).unwrap();
        let mut chips = behind.to_vec();
        (chips[ip], chips[3]) = (behind[ip] + 500.0 + POT, 0.0);
        let got = payoffs.final_stacks([0.0, chips[ip]], false, true).unwrap();
        assert_eq!(got[0], 0.0, "fourth place pays nothing");
        let (order, dead) = next_hand(&chips, false);
        assert!(dead);
        let value = |dead: bool| {
            let args = json!({"stacks": order.iter().map(|&c| chips[c]).collect::<Vec<_>>(), "big_blind": 100, "small_blind": 50, "ante": 12,
                "skip_sb": dead, "iterations": 100, "equity": equity});
            theta_api::call("nash", &args).unwrap().json["ev"]
                [order.iter().position(|&o| o == ip).unwrap()]
            .as_f64()
            .unwrap()
        };
        println!(
            "IP in seat {ip}: {:.3}, nash {:.3}, with a posted small blind {:.3}",
            got[1],
            value(true),
            value(false)
        );
        right = right.max((got[1] - value(true)).abs());
        posted = posted.max((got[1] - value(false)).abs());
    }
    assert!(
        right < 0.1 && posted > 1.5 * right,
        "{right:.3}, against a posted small blind {posted:.3}"
    );
}
