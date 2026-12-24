//! Who sits where in the hand after this one, seen through FGS: after each kind of bust-out, with the dead and the
//! moving button, the value of a hand's end is the prizes won in it plus the value of the next hand with the seats the
//! rules of play give (written out here by hand); nobody posts the big blind twice in a row; and players the blinds or
//! the ante put all-in. Blinds 100/50, ante as each test says (from every stack), payouts 50/30/20.

use theta_preflop::betting::{all_in_state, end_states_of, AnteType, Compat, EndState, HandSetup};
use theta_preflop::equity::bustout_payouts;
use theta_preflop::fgs::Calculator;
use theta_preflop::nash::{Bounty, EquityModel, Valuation};

const PAYOUTS: [f64; 3] = [50.0, 30.0, 20.0];

fn setup(stacks: &[i64], ante: i64, moving: bool, compat: Compat) -> HandSetup {
    let mut s = HandSetup::new(
        stacks.iter().map(|s| s * 100).collect(),
        10_000,
        5_000,
        ante * 100,
    )
    .with_compat(compat);
    s.moving_button = moving;
    s
}

fn fgs(depth: usize, bounty: Option<Bounty>) -> EquityModel {
    EquityModel::Fgs {
        payouts: PAYOUTS.to_vec(),
        bounty,
        depth,
        depth_3way: 3,
        next_level: None,
    }
}

/// The end of a hand in which `stacks` are left; whoever has none was busted by `winner`.
fn ended(stacks: &[i64], winner: usize) -> EndState {
    EndState {
        stacks: stacks.iter().map(|s| s * 100).collect(),
        split: false,
        busted_by: stacks
            .iter()
            .map(|&s| (s == 0).then(|| vec![winner]))
            .collect(),
        contestants: 2,
    }
}

/// (what, stacks at the start, at the end, who won, the next hand's seats with a dead button and its dead small blind,
/// with a moving button). Seats are this hand's, the big blind last.
type Case = (
    &'static str,
    &'static [i64],
    &'static [i64],
    usize,
    (&'static [usize], bool),
    &'static [usize],
);
const CASES: &[Case] = &[
    // [CO, BU, SB, BB] and one more in front for the hands both blinds bust in.
    (
        "nobody busts",
        &[500, 600, 700, 800],
        &[450, 600, 650, 900],
        3,
        (&[1, 2, 3, 0], false),
        &[1, 2, 3, 0],
    ),
    (
        "the big blind busts",
        &[500, 600, 700, 800],
        &[1300, 600, 700, 0],
        0,
        (&[1, 2, 0], true),
        &[2, 0, 1],
    ),
    (
        "the small blind busts",
        &[500, 600, 700, 800],
        &[1200, 600, 0, 800],
        0,
        (&[1, 3, 0], false),
        &[3, 0, 1],
    ),
    (
        "both blinds bust",
        &[900, 500, 600, 700, 800],
        &[2400, 500, 600, 0, 0],
        0,
        (&[1, 2, 0], true),
        &[0, 1, 2],
    ),
    (
        "the button busts",
        &[500, 600, 700, 800],
        &[1100, 0, 700, 800],
        0,
        (&[2, 3, 0], false),
        &[2, 3, 0],
    ),
    (
        "the first to act busts",
        &[500, 600, 700, 800],
        &[0, 600, 700, 1300],
        3,
        (&[2, 3, 1], false),
        &[2, 3, 1],
    ),
    // Three to two, [BU, SB, BB]: the big blind of this hand is the button and small blind of the next, unless he busted.
    (
        "3 to 2, the big blind busts",
        &[500, 600, 700],
        &[1200, 600, 0],
        0,
        (&[1, 0], false),
        &[1, 0],
    ),
    (
        "3 to 2, the small blind busts",
        &[500, 600, 700],
        &[1100, 0, 700],
        0,
        (&[2, 0], false),
        &[2, 0],
    ),
    (
        "3 to 2, the button busts",
        &[500, 600, 700],
        &[0, 600, 1200],
        2,
        (&[2, 1], false),
        &[2, 1],
    ),
    // Four to two.
    (
        "4 to 2, both blinds bust",
        &[900, 500, 600, 700],
        &[2200, 500, 0, 0],
        0,
        (&[1, 0], false),
        &[0, 1],
    ),
    (
        "4 to 2, only the blinds are left",
        &[500, 600, 700, 800],
        &[0, 0, 700, 1900],
        3,
        (&[3, 2], false),
        &[3, 2],
    ),
    (
        "heads-up",
        &[700, 800],
        &[600, 900],
        1,
        (&[1, 0], false),
        &[1, 0],
    ),
];

#[test]
fn the_next_hand_is_seated_by_the_rules() {
    for &(what, start, end, winner, (dead, skip), moving) in CASES {
        for depth in [1, 2] {
            for (moves, seats, skip) in [(false, dead, skip), (true, moving, false)] {
                for bounty in [
                    None,
                    Some(Bounty::Progressive {
                        bounties: (1..=start.len()).map(|x| x as f64).collect(),
                        factor: 0.5,
                    }),
                ] {
                    let at = format!("{what}, moving button {moves}, depth {depth}, {bounty:?}");
                    let setup = setup(start, 10, moves, Compat::Fixed);
                    let end = ended(end, winner);
                    let got = Valuation::new(fgs(depth, bounty.clone()), &setup)
                        .unwrap()
                        .end(&setup, &end)
                        .unwrap();

                    // By hand: the prizes and bounties of the bust-outs, and the next hand valued as seated here.
                    let mut want = bustout_payouts(&PAYOUTS, &setup.stacks, &end.stacks);
                    let mut heads: Option<Vec<f64>> = bounty
                        .as_ref()
                        .map(|_| (1..=start.len()).map(|x| x as f64).collect());
                    if let Some(heads) = &mut heads {
                        for i in (0..start.len()).filter(|&i| end.stacks[i] == 0) {
                            want[winner] += heads[i] / 2.0;
                            heads[winner] += heads[i] / 2.0;
                        }
                    }
                    let next: Vec<i64> = seats.iter().map(|&s| end.stacks[s]).collect();
                    let next_bounty = heads.as_ref().map(|h| Bounty::Progressive {
                        bounties: seats.iter().map(|&s| h[s]).collect(),
                        factor: 0.5,
                    });
                    let calculator =
                        Calculator::new(&setup, PAYOUTS.to_vec(), depth, 3, None).unwrap();
                    let values = calculator
                        .value(&next, skip, 1, next_bounty.as_ref())
                        .unwrap();
                    for (&s, v) in seats.iter().zip(&values) {
                        want[s] += v;
                    }
                    for (g, w) in got.iter().zip(&want) {
                        assert!((g - w).abs() < 1e-9, "{at}: {got:?}, by the rules {want:?}");
                    }
                    let pool = PAYOUTS[..start.len().min(3)].iter().sum::<f64>()
                        + bounty.as_ref().map_or(0.0, |b| b.pool(start.len()));
                    assert!(
                        (got.iter().sum::<f64>() - pool).abs() < 1e-6,
                        "{at}: {got:?} do not add up to {pool}"
                    );
                }
            }
        }
    }
}

/// The test above can fail: any other seating of the same players is worth something else to somebody.
#[test]
fn other_seats_are_other_values() {
    let setup = setup(&[500, 600, 700, 800], 10, false, Compat::Fixed);
    let calculator = Calculator::new(&setup, PAYOUTS.to_vec(), 1, 1, None).unwrap();
    let value = |seats: [usize; 3], skip: bool| {
        let stacks = [130_000, 60_000, 70_000];
        let v = calculator
            .value(&seats.map(|s| stacks[s]), skip, 1, None)
            .unwrap();
        [0, 1, 2].map(|p| v[seats.iter().position(|&s| s == p).unwrap()])
    };
    let right = value([1, 2, 0], true);
    for (seats, skip) in [([1, 2, 0], false), ([2, 0, 1], true), ([0, 1, 2], true)] {
        let other = value(seats, skip);
        assert!(
            right.iter().zip(&other).any(|(a, b)| (a - b).abs() > 0.1),
            "{seats:?} {skip}: {other:?} as {right:?}"
        );
    }
}

/// HRC seats two players left by a moving button from the two blinds as they were: the big blind posts again. HRC mode
/// keeps that, the default does not (docs/reference/hrc-differences.md).
#[test]
fn hrc_mode_keeps_hrcs_heads_up_seats() {
    let end = ended(&[0, 600, 1200], 2);
    let value = |compat: Compat, moving: bool| {
        let setup = setup(&[500, 600, 700], 0, moving, compat);
        let next = Calculator::new(&setup, PAYOUTS.to_vec(), 1, 1, None).unwrap();
        let v = Valuation::new(fgs(1, None), &setup)
            .unwrap()
            .end(&setup, &end)
            .unwrap();
        (
            v,
            next.value(&[60_000, 120_000], false, 1, None).unwrap(),
            next.value(&[120_000, 60_000], false, 1, None).unwrap(),
        )
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let (hrc, again, _) = value(Compat::Hrc, true);
    assert!(
        near(hrc[1], again[0]) && near(hrc[2], again[1]),
        "{hrc:?} {again:?}"
    );
    for (compat, moving) in [
        (Compat::Fixed, true),
        (Compat::Fixed, false),
        (Compat::Hrc, false),
    ] {
        let (v, again, swapped) = value(compat, moving);
        assert!(
            near(v[1], swapped[1]) && near(v[2], swapped[0]),
            "{compat:?} {moving}: {v:?} {swapped:?}"
        );
        assert!(
            (v[2] - again[1]).abs() > 0.05,
            "the seats make no difference here: {v:?} {again:?}"
        );
    }
}

/// Stacks shorter than the blind or the ante, in every seat and several at once, any ante type, dead and moving button,
/// a dead small blind: every value is a number of at least 0 and they add up to the prizes.
#[test]
fn short_stacks_share_out_the_prizes() {
    let tables: &[&[i64]] = &[
        &[30, 900],           // heads-up: the small blind short of his blind
        &[900, 60],           // the big blind short of his
        &[8, 900],            // short of the ante
        &[900, 10],           // the ante exactly
        &[500, 700, 30],      // big blind short of the small blind
        &[500, 40, 900],      // small blind short
        &[500, 12, 12],       // both all-in in the blinds
        &[500, 8, 9],         // both all-in from the ante
        &[9, 500, 700],       // the button all-in from the ante
        &[600, 9, 500, 700],  // the button, four-handed
        &[9, 8, 500, 700],    // two players all-in from the ante
        &[9, 8, 7, 700],      // three, the small blind among them
        &[9, 8, 7, 6],        // everybody
        &[600, 9, 8, 7, 700], // four players in a pot: one more than are modelled
        &[600, 9, 8, 30, 60],
    ];
    for stacks in tables {
        for (ante, kind) in [
            (10, AnteType::Regular),
            (100, AnteType::BigBlindBlindFirst),
            (100, AnteType::BigBlindAnteFirst),
        ] {
            for moving in [false, true] {
                for skip in [false, true] {
                    let mut setup = setup(stacks, ante, moving, Compat::Fixed);
                    setup.ante_type = kind;
                    let depth = if stacks.len() < 5 { 2 } else { 1 };
                    let calculator =
                        Calculator::new(&setup, PAYOUTS.to_vec(), depth, 2, None).unwrap();
                    let v = calculator.value(&setup.stacks, skip, 1, None).unwrap();
                    let pool: f64 = PAYOUTS[..stacks.len().min(3)].iter().sum();
                    let at = format!(
                        "{stacks:?}, {kind:?}, moving {moving}, dead small blind {skip}: {v:?}"
                    );
                    assert!(v.iter().all(|x| x.is_finite() && *x >= 0.0), "{at}");
                    assert!((v.iter().sum::<f64>() - pool).abs() < 1e-6, "{at}");
                }
            }
        }
    }
}

/// An end state in which the winner takes everything, found among the ends the engine makes itself: busts of the blinds
/// after a real all-in go the same way as the ends written out above.
#[test]
fn ends_made_by_the_engine_add_up() {
    for moving in [false, true] {
        let setup = setup(&[1500, 400, 60, 90], 10, moving, Compat::Fixed);
        let valuation = Valuation::new(fgs(2, None), &setup).unwrap();
        let mut busts = std::collections::BTreeSet::new();
        for set in [
            vec![0, 1],
            vec![0, 2],
            vec![0, 3],
            vec![1, 3],
            vec![0, 1, 2],
            vec![0, 2, 3],
            vec![1, 2, 3],
        ] {
            for end in end_states_of(&all_in_state(&setup, &set), None, &[]) {
                busts.insert(end.stacks.iter().map(|&s| s == 0).collect::<Vec<_>>());
                let v = valuation.end(&setup, &end).unwrap();
                assert!(
                    (v.iter().sum::<f64>() - 100.0).abs() < 1e-6,
                    "{set:?} {:?}: {v:?}",
                    end.stacks
                );
            }
        }
        assert!(busts.len() >= 5, "few kinds of bust-out: {busts:?}");
    }
}
