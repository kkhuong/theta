//! The hand-history readers with HRC's bugs fixed (`compat::Fixed`). Every expectation is
//! read off the hand histories' own text in `tests/data/history/samples/`; what HRC makes of
//! the same hands is in `tests/data/history/hrc/` and checked by `history_fixtures.rs`, which
//! runs in HRC mode. Each test also shows HRC's output on the same input: the tests of this
//! file take turns ([`mode`]), since the setting is process-wide.

use theta_preflop::betting::ActionKind;
use theta_preflop::compat::{self, Compat};
use theta_history::{self as history, Event, Hand, PlayerAction};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

fn sample(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/history/samples").join(name);
    String::from_utf8(std::fs::read(path).unwrap()).unwrap()
}

static MODE: Mutex<()> = Mutex::new(());

/// Sets the mode for the rest of the test, which holds the guard.
fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn import(text: &str, m: Compat) -> history::Import {
    let _guard = mode(m);
    history::import(text).unwrap()
}

fn import_hands(name: &str, m: Compat) -> Vec<Hand> {
    import(&sample(name), m).hands
}

fn hand<'a>(hands: &'a [Hand], id: &str) -> &'a Hand {
    hands.iter().find(|h| h.id.as_deref() == Some(id)).unwrap_or_else(|| panic!("no hand {id}"))
}

fn actions(h: &Hand) -> Vec<&PlayerAction> {
    h.events
        .iter()
        .filter_map(|e| match e {
            Event::Action(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn names(h: &Hand) -> Vec<&str> {
    h.seats.iter().map(|s| s.name.as_str()).collect()
}

/// Amounts are in hundredths of a chip.
fn amounts(h: &Hand) -> Vec<(usize, ActionKind, i64)> {
    actions(h).iter().map(|a| (a.player, a.kind, a.amount)).collect()
}

#[test]
fn ipoker_xml_amounts_are_chips() {
    for (m, scale) in [(Compat::Fixed, 1), (Compat::Hrc, 100)] {
        let hands = import_hands("ipoker.xml", m);
        let h = &hands[0];
        // alpha folds, Hero raises to 150, bravo 430, Charlie B calls 380, Hero calls 280
        // (amounts in hundredths of a chip); HRC multiplies them by 100 once more.
        let seat = |name: &str| h.seats.iter().position(|s| s.name == name).unwrap();
        let (alpha, hero, bravo, charlie) = (seat("alpha"), seat("Hero"), seat("bravo"), seat("Charlie B"));
        assert_eq!(
            amounts(h)[..5],
            [
                (alpha, ActionKind::Fold, 0),
                (hero, ActionKind::Raise, 15_000 * scale),
                (bravo, ActionKind::Raise, 43_000 * scale),
                (charlie, ActionKind::Call, 38_000 * scale),
                (hero, ActionKind::Call, 28_000 * scale),
            ],
            "{m:?}"
        );
    }
}

#[test]
fn merge_amounts_are_chips() {
    for (m, scale) in [(Compat::Fixed, 1), (Compat::Hrc, 100)] {
        let hands = import_hands("merge.xml", m);
        let h = hand(&hands, "12345678-1");
        let seat = |name: &str| h.seats.iter().position(|s| s.name == name).unwrap();
        let (hero, charlie) = (seat("Hero"), seat("Charlie B"));
        let got = amounts(h);
        // "RAISE .. amount=150" by Hero, "CALL .. amount=380" by Charlie B, "BET .. amount=800".
        assert!(got.contains(&(hero, ActionKind::Raise, 15_000 * scale)), "{m:?} {got:?}");
        assert!(got.contains(&(charlie, ActionKind::Call, 38_000 * scale)), "{m:?} {got:?}");
        assert!(got.contains(&(hero, ActionKind::Raise, 80_000 * scale)), "{m:?} {got:?}");
    }
}

#[test]
fn full_tilt_antes_and_all_in() {
    let all_in = |hands: &[Hand], id: &str| -> Vec<(i64, bool)> {
        actions(hand(hands, id)).iter().filter(|a| a.amount > 0).map(|a| (a.amount, a.all_in)).collect()
    };
    let fixed = import_hands("fulltilt.txt", Compat::Fixed);
    let hrc = import_hands("fulltilt.txt", Compat::Hrc);
    // "Hero antes 75": HRC reads the last digit.
    assert_eq!(hand(&fixed, "23386075400").blind_chips, [600.0, 300.0, 75.0]);
    assert_eq!(hand(&hrc, "23386075400").blind_chips, [600.0, 300.0, 5.0]);
    // "shorty raises to 835, and is all in" then "Hero calls 835", which is not all in;
    // for HRC every action with an amount is.
    assert_eq!(all_in(&fixed, "23386075318"), [(83_500, true), (83_500, false)]);
    assert_eq!(all_in(&hrc, "23386075318"), [(83_500, true), (83_500, true)]);
    // "BigStack_99 raises to 5,570, and is all in", "Hero calls 640, and is all in".
    assert_eq!(all_in(&fixed, "23386075400"), [(557_000, true), (64_000, true)]);
}

#[test]
fn ipoker_text_noon_is_noon() {
    // "2014-01-05 12:21:31": 1388924491000 ms; HRC reads 00:21:31.
    let fixed = import_hands("ipoker.txt", Compat::Fixed);
    assert_eq!(hand(&fixed, "3513216519").date, Some(1_388_924_491_000));
    let hrc = import_hands("ipoker.txt", Compat::Hrc);
    assert_eq!(hand(&hrc, "3513216519").date, Some(1_388_924_491_000 - 12 * 3600 * 1000));
}

#[test]
fn pokerstars_dead_small_blind() {
    let fixed = import_hands("pokerstars.txt", Compat::Fixed);
    let hrc = import_hands("pokerstars.txt", Compat::Hrc);
    // Only "alpha: posts big blind 200"; Hero acts first, then delta, then alpha.
    let h = hand(&fixed, "200000000003");
    assert!(h.skip_sb);
    assert_eq!(names(h), ["Hero", "delta", "alpha"]);
    assert_eq!(h.hero, Some(0));
    // HRC: no dead small blind, and alpha (the big blind) on the button.
    let h = hand(&hrc, "200000000003");
    assert!(!h.skip_sb);
    assert_eq!(names(h), ["alpha", "Hero", "delta"]);
    // Hands with a small blind are as before.
    for id in ["200000000001", "200000000002", "200000000004"] {
        assert_eq!(hand(&fixed, id), hand(&hrc, id), "{id}");
    }

    // "Hero: posts big blind 50" only: Charlie B, alpha, Hero act in that order.
    let h = hand(&import_hands("stars_format.txt", Compat::Fixed), "5550002").clone();
    assert!(h.skip_sb);
    assert_eq!(names(&h), ["Charlie B", "alpha", "Hero"]);
    assert!(!hand(&import_hands("stars_format.txt", Compat::Hrc), "5550002").skip_sb);
}

#[test]
fn chat_line_is_ignored() {
    let text = sample("pokerstars.txt");
    let chat = text.replacen("Dealt to Hero [Ah Kd]\n", "Dealt to Hero [Ah Kd]\nrailbird: folds\n", 1);
    assert_ne!(chat, text);
    let rejected = |i: &history::Import| -> Vec<bool> {
        i.chunks.iter().flat_map(|c| c.rejected.iter().map(Option::is_some)).collect()
    };
    let plain = import(&text, Compat::Fixed);
    let fixed = import(&chat, Compat::Fixed);
    assert_eq!(rejected(&fixed), rejected(&plain));
    assert_eq!(fixed.hands.len(), plain.hands.len());
    for (a, b) in fixed.hands.iter().zip(&plain.hands) {
        assert_eq!((&a.seats, &a.events), (&b.seats, &b.events));
    }
    // HRC rejects the hand: "Player 'railbird'not found."
    let hrc = import(&chat, Compat::Hrc);
    assert_eq!(hrc.hands.len(), plain.hands.len() - 1);
    assert_eq!(hrc.chunks[0].rejected, [Some("Player 'railbird'not found.".to_string())]);
}

#[test]
fn unexpected_ipoker_xml_hand_is_skipped() {
    // The second <game> has a big blind by "somebody else", who is not seated: HRC's import
    // of the whole file fails; here that hand is rejected with the reason and the first is read.
    let result = import(&sample("ipoker_abort.xml"), Compat::Fixed);
    assert_eq!(result.hands.len(), 1);
    assert_eq!(result.hands[0].id.as_deref(), Some("7654322001"));
    let rejected: Vec<&Option<String>> = result.chunks.iter().flat_map(|c| &c.rejected).collect();
    assert_eq!(rejected.len(), 2);
    assert!(rejected[1].as_deref().unwrap().contains("unknown player"), "{rejected:?}");
    let _guard = mode(Compat::Hrc);
    assert!(history::import(&sample("ipoker_abort.xml")).is_err());
}
