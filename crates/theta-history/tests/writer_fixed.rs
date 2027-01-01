//! The hand-history writer with HRC's bugs fixed (`compat::Fixed`), on hands made up for each
//! bug, next to what HRC writes for them. The tests take turns ([`mode`]) because the setting is
//! process-wide. Every written hand is read back with the port's own PokerStars reader.

use std::sync::{Mutex, MutexGuard};
use theta_history::writer::{Format, PlayedHand, Writer};
use theta_history::{self as history, Event};
use theta_preflop::betting::{Action, ActionKind, HandSetup};
use theta_preflop::cards::parse_cards;
use theta_preflop::compat::{self, Compat};
use theta_preflop::hands::combos;
use theta_preflop::nash::Bounty;

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn combo(cards: &str) -> usize {
    let set = parse_cards(cards).unwrap();
    combos().cards.iter().position(|&c| c == set).unwrap()
}

fn boards(cards: &str) -> [u64; 4] {
    let all: Vec<u64> = (0..5)
        .map(|i| parse_cards(&cards[2 * i..2 * i + 2]).unwrap())
        .collect();
    let flop = all[0] | all[1] | all[2];
    [0, flop, flop | all[3], flop | all[3] | all[4]]
}

fn act(street: u8, player: u8, kind: ActionKind, amount: i64, all_in: bool) -> Action {
    Action { street, player, kind, amount, all_in, grain: Default::default() }
}

fn writer(bounty: Option<Bounty>) -> Writer {
    Writer {
        format: Format::Tournament,
        next_hand: 1,
        created: 1_700_000_000_000,
        prefix: None,
        postfix: None,
        date: "2026/01/02 03:04:05 UTC".into(),
        bounty,
        rake: None,
        grain: Default::default(),
    }
}

/// The text a mode writes, with the error if the writer refuses the hand.
fn write(
    m: Compat,
    setup: &HandSetup,
    hands: &[&str],
    board: &str,
    actions: &[Action],
    bounty: Option<Bounty>,
) -> (String, Result<(), String>) {
    let _guard = mode(m);
    let hands: Vec<usize> = hands.iter().map(|h| combo(h)).collect();
    let boards = boards(board);
    let mut out = String::new();
    let result = writer(bounty).write_hand(
        &mut out,
        &PlayedHand {
            setup,
            hands: &hands,
            boards: &boards,
            actions,
        },
        1,
    );
    (out, result)
}

fn check(result: Result<(), String>, text: &str) {
    if let Err(e) = result {
        panic!("{e}\n{text}");
    }
}

/// Reads a written hand back (fixed mode) and checks the stacks, blinds and actions.
fn read_back(text: &str, setup: &HandSetup, actions: &[(usize, ActionKind, i64, bool)]) {
    let _guard = mode(Compat::Fixed);
    let import = history::import(text).unwrap();
    assert_eq!(import.hands.len(), 1, "{text}");
    let hand = &import.hands[0];
    assert_eq!(hand.stacks(), setup.stacks, "{text}");
    let ante = setup.ante as f64 / 100.0;
    assert_eq!(hand.ante_type, (setup.ante > 0).then_some(setup.ante_type), "{text}");
    assert_eq!(
        hand.blind_chips,
        [
            setup.big_blind as f64 / 100.0,
            setup.small_blind as f64 / 100.0,
            ante
        ]
    );
    let got: Vec<(usize, ActionKind, i64, bool)> = hand
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Action(a) => Some((a.player, a.kind, a.amount, a.all_in)),
            _ => None,
        })
        .collect();
    assert_eq!(got, actions, "{text}");
}

/// What each player collects, from the "collected" lines.
fn collected(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            l.split_once(" collected ")
                .map(|(who, rest)| (who.to_string(), rest.to_string()))
        })
        .collect()
}

#[test]
fn pots_are_named_as_pokerstars_names_them() {
    // BU all-in for 300, SB all-in for 600, BB calls: a main pot of 900 that BU wins with aces
    // and a side pot of 600 that SB wins with kings.
    let setup = HandSetup::new(vec![30_000, 60_000, 100_000], 10_000, 5_000, 0)
        .with_compat(theta_preflop::compat::mode());
    let actions = [
        act(0, 0, ActionKind::Raise, 30_000, true),
        act(0, 1, ActionKind::Raise, 60_000, true),
        act(0, 2, ActionKind::Call, 50_000, false),
    ];
    let hands = ["AsAh", "KsKh", "7c2d"];
    let (fixed, ok) = write(Compat::Fixed, &setup, &hands, "3c4d8hTs9c", &actions, None);
    check(ok, &fixed);
    assert_eq!(
        collected(&fixed),
        [
            ("SB".into(), "600 from side pot-1".into()),
            ("BTN".into(), "900 from main pot".into())
        ]
    );
    assert!(
        fixed.contains("Total pot 1500 Main pot 900. Side pot-1 600. | Rake 0\n"),
        "{fixed}"
    );
    // HRC: the main pot of the showdown is the side pot of the summary.
    let (hrc, ok) = write(Compat::Hrc, &setup, &hands, "3c4d8hTs9c", &actions, None);
    check(ok, &hrc);
    assert_eq!(
        collected(&hrc),
        [
            ("BU".into(), "900 from main pot".into()),
            ("SB".into(), "600 from side pot-1".into())
        ]
    );
    assert!(
        hrc.contains("Total pot 1500 Main pot 600. Side pot-1 900. | Rake 0\n"),
        "{hrc}"
    );
    read_back(
        &fixed,
        &setup,
        &[
            (0, ActionKind::Raise, 30_000, true),
            (1, ActionKind::Raise, 60_000, true),
            (2, ActionKind::Call, 50_000, false),
        ],
    );
}

#[test]
fn odd_chip_goes_where_the_stacks_put_it() {
    // An ante of 0.01 makes the pot 200.03; SB and BB split it with the board's royal flush.
    // The stacks give the odd chip to the tied player in the worst position: SB.
    let setup = HandSetup::new(vec![100_000, 100_000, 100_000], 10_000, 5_000, 1)
        .with_compat(theta_preflop::compat::mode());
    let mut actions = vec![
        act(0, 0, ActionKind::Fold, 0, false),
        act(0, 1, ActionKind::Call, 5_000, false),
        act(0, 2, ActionKind::Check, 0, false),
    ];
    for street in 1..=3 {
        actions.push(act(street, 1, ActionKind::Check, 0, false));
        actions.push(act(street, 2, ActionKind::Check, 0, false));
    }
    let hands = ["4h5h", "2c3d", "2d3c"];
    let (fixed, ok) = write(Compat::Fixed, &setup, &hands, "AsKsQsJsTs", &actions, None);
    check(ok, &fixed);
    assert_eq!(
        collected(&fixed),
        [
            ("SB".into(), "100.02 from pot".into()),
            ("BB".into(), "100.01 from pot".into())
        ]
    );
    assert!(
        fixed.contains("Seat 3: BB (big blind) showed [3c 2d] and won (100.01)"),
        "{fixed}"
    );
    let (hrc, _) = write(Compat::Hrc, &setup, &hands, "AsKsQsJsTs", &actions, None);
    assert_eq!(
        collected(&hrc),
        [
            ("SB".into(), "100.02 from pot".into()),
            ("BB".into(), "100.01 from pot".into())
        ]
    );
    let mut expected = vec![
        (0, ActionKind::Fold, 0, false),
        (1, ActionKind::Call, 5_000, false),
        (2, ActionKind::Check, 0, false),
    ];
    for _ in 1..=3 {
        expected.push((1, ActionKind::Check, 0, false));
        expected.push((2, ActionKind::Check, 0, false));
    }
    read_back(&fixed, &setup, &expected);
}

#[test]
fn short_ante_is_all_the_player_posts() {
    // SB has 0.50 for an ante of 1: all-in from the ante, he posts no blind. The tree gives
    // him a call of nothing, which is not written.
    let setup = HandSetup::new(vec![100_000, 50, 100_000], 10_000, 5_000, 100)
        .with_compat(theta_preflop::compat::mode());
    let actions = [
        act(0, 0, ActionKind::Call, 10_000, false),
        act(0, 1, ActionKind::Call, 0, true),
        act(0, 2, ActionKind::Check, 0, false),
    ]
    .into_iter()
    .chain((1..=3).flat_map(|s| {
        [
            act(s, 2, ActionKind::Check, 0, false),
            act(s, 0, ActionKind::Check, 0, false),
        ]
    }))
    .collect::<Vec<_>>();
    let hands = ["AsAh", "KsKh", "7c2d"];
    let (fixed, ok) = write(Compat::Fixed, &setup, &hands, "3c4d8hTs9c", &actions, None);
    check(ok, &fixed);
    assert!(fixed.contains("SB: posts the ante 0.50 and is all-in\nBB: posts the ante 1\nBB: posts big blind 100\n"), "{fixed}");
    assert!(!fixed.contains("posts small blind"), "{fixed}");
    assert!(fixed.contains("BTN: calls 100\nBB: checks\n"), "{fixed}");
    assert!(
        fixed.contains("Seat 2: SB (small blind) showed [Ks Kh] and lost"),
        "{fixed}"
    );
    // HRC charges the whole ante and prints the blind as a negative amount.
    let (hrc, ok) = write(Compat::Hrc, &setup, &hands, "3c4d8hTs9c", &actions, None);
    check(ok, &hrc);
    assert!(
        hrc.contains(
            "SB: posts the ante 0.50\nBB: posts the ante 1\nSB: posts small blind -0.50\n"
        ),
        "{hrc}"
    );
    assert!(hrc.contains("SB: calls 0 and is all-in\n"), "{hrc}");
    let mut expected = vec![
        (0, ActionKind::Call, 10_000, false),
        (2, ActionKind::Check, 0, false),
    ];
    for _ in 1..=3 {
        expected.push((2, ActionKind::Check, 0, false));
        expected.push((0, ActionKind::Check, 0, false));
    }
    read_back(&fixed, &setup, &expected);
}

#[test]
fn all_in_raise_follows_the_stacks() {
    // Heads-up, BU has 1000 and BB 500: the tree's all-in is a raise to 500, what BB can call.
    let setup = HandSetup::new(vec![100_000, 50_000], 10_000, 5_000, 0)
        .with_compat(theta_preflop::compat::mode());
    let actions = [
        act(0, 0, ActionKind::Raise, 50_000, true),
        act(0, 1, ActionKind::Call, 40_000, true),
    ];
    let hands = ["AsAh", "KsKh"];
    let (fixed, ok) = write(Compat::Fixed, &setup, &hands, "3c4d8hTs9c", &actions, None);
    check(ok, &fixed);
    assert!(fixed.contains("SB: raises 900 to 1000 and is all-in\nBB: calls 400 and is all-in\nUncalled bet (500) returned to SB\n"), "{fixed}");
    let (hrc, ok) = write(Compat::Hrc, &setup, &hands, "3c4d8hTs9c", &actions, None);
    check(ok, &hrc);
    assert!(
        hrc.contains("SB: raises 400 to 500\nBB: calls 400 and is all-in\n"),
        "{hrc}"
    );
    read_back(
        &fixed,
        &setup,
        &[
            (0, ActionKind::Raise, 100_000, true),
            (1, ActionKind::Call, 40_000, true),
        ],
    );
}

#[test]
fn bounty_after_an_elimination() {
    // BU busts BB at a showdown: written in both modes.
    let setup = HandSetup::new(vec![100_000, 100_000, 50_000], 10_000, 5_000, 0)
        .with_compat(theta_preflop::compat::mode());
    let actions = [
        act(0, 0, ActionKind::Raise, 50_000, true),
        act(0, 1, ActionKind::Fold, 0, false),
        act(0, 2, ActionKind::Call, 40_000, true),
    ];
    let hands = ["AsAh", "7c2d", "KsKh"];
    for m in [Compat::Fixed, Compat::Hrc] {
        let (text, ok) = write(
            m,
            &setup,
            &hands,
            "3c4d8hTs9c",
            &actions,
            Some(Bounty::Knockout(7.5)),
        );
        check(ok, &text);
        // (HRC's name of the button in HRC's mode, ours otherwise.)
        let button = if m == Compat::Hrc { "BU" } else { "BTN" };
        assert!(
            text.contains(&format!("{button} wins $7.50 for the elimination of BB\n")),
            "{text}"
        );
    }
}
