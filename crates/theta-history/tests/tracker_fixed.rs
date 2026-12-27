//! The tracker import with HRC's bugs fixed (`compat::Fixed`), next to HRC mode on the same
//! rows. The tests take turns ([`mode`]) because the setting is process-wide.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use theta_history::tracker::{convert_hem2, convert_pt4, Converted, Hem2Row, Pt4Row};
use theta_preflop::compat::{self, Compat};

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

/// The first hand of a sample file.
fn first_hand(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/history/samples")
        .join(name);
    let text = std::fs::read_to_string(path).unwrap();
    text.split("\n\n\n").next().unwrap().trim().to_string()
}

fn failures(c: &Converted) -> usize {
    c.log.matches("Failed to parse hand").count()
}

#[test]
fn hem2_logs_a_hand_once() {
    let rows = vec![
        // Site 1 is tried with the PokerStars parser, then Full Tilt's, which reads the hand.
        Hem2Row {
            handhistory: first_hand("fulltilt.txt"),
            pokersite_id: 1,
        },
        // Site 24 has three parsers, none of which reads this.
        Hem2Row {
            handhistory: "not a hand history at all".into(),
            pokersite_id: 24,
        },
    ];
    let fixed = {
        let _guard = mode(Compat::Fixed);
        convert_hem2(&rows, 0).unwrap()
    };
    let hrc = {
        let _guard = mode(Compat::Hrc);
        convert_hem2(&rows, 0).unwrap()
    };
    assert_eq!(fixed.hands.len(), 1);
    assert_eq!(hrc.hands.len(), 1);
    // Fixed: only the hand nobody read, once. HRC: once per parser that failed, the hand that
    // was read included (1 + 3).
    assert_eq!(failures(&fixed), 1);
    assert!(!fixed.log.contains("Full Tilt"));
    assert_eq!(failures(&hrc), 4);
}

#[test]
fn pt4_time_offset_once() {
    let start = 1_615_000_000_000i64;
    let row = Pt4Row {
        history: first_hand("pokerstars.txt"),
        id_site: 100,
        id_tourney: 7,
        tourney_no: Some("3000000001".into()),
        // As the query returns them: already shifted by the offset.
        date_start: start,
        date_end: start + 3_600_000,
        amt_buyin: 10.0,
        amt_fee: 1.0,
        tourneysize: 9,
    };
    let offset = 2;
    let shift = 2 * 3_600_000;
    let (fixed, hrc, plain) = {
        let _guard = mode(Compat::Fixed);
        let fixed = convert_pt4(std::slice::from_ref(&row), offset).unwrap();
        let plain = convert_pt4(std::slice::from_ref(&row), 0).unwrap();
        drop(_guard);
        let _guard = mode(Compat::Hrc);
        (
            fixed,
            convert_pt4(std::slice::from_ref(&row), offset).unwrap(),
            plain,
        )
    };
    let t = fixed.hands[0].tournament.as_ref().unwrap();
    assert_eq!(
        (t.first_hand, t.last_hand),
        (Some(start), Some(start + 3_600_000))
    );
    let t = hrc.hands[0].tournament.as_ref().unwrap();
    assert_eq!(
        (t.first_hand, t.last_hand),
        (Some(start + shift), Some(start + 3_600_000 + shift))
    );
    // The hand's own date comes from its text, not from the query: shifted once in both modes.
    let date = plain.hands[0].date.unwrap();
    assert_eq!(fixed.hands[0].date, Some(date + shift));
    assert_eq!(hrc.hands[0].date, Some(date + shift));
}

/// Who posts the ante is read from a tracker's hands as from a file's, in both modes: every player's, or the big blind's alone.
#[test]
fn a_trackers_hands_say_who_posts_the_ante() {
    use theta_preflop::betting::AnteType;
    let every = first_hand("pokerstars.txt");
    assert!(every.matches("posts the ante").count() > 2);
    let blind = every.lines().find(|l| l.contains("posts big blind")).unwrap().split(':').next().unwrap().to_string();
    let one: String = every.lines().filter(|l| !l.contains("posts the ante") || l.starts_with(&format!("{blind}:"))).map(|l| format!("{l}\n")).collect();
    assert_eq!(one.matches("posts the ante").count(), 1);
    for m in [Compat::Fixed, Compat::Hrc] {
        let _guard = mode(m);
        for (text, of_the_blind) in [(&every, false), (&one, true)] {
            let hem2 = convert_hem2(&[Hem2Row { handhistory: text.clone(), pokersite_id: 1 }], 0).unwrap();
            let row = Pt4Row {
                history: text.clone(), id_site: 100, id_tourney: 7, tourney_no: Some("3000000001".into()), date_start: 1_615_000_000_000, date_end: 1_615_003_600_000,
                amt_buyin: 10.0, amt_fee: 1.0, tourneysize: 9,
            };
            let pt4 = convert_pt4(&[row], 0).unwrap();
            for h in [&hem2.hands[0], &pt4.hands[0]] {
                assert!(!h.ante_unsaid(), "{m:?}");
                assert_eq!(h.ante_type.unwrap() != AnteType::Regular, of_the_blind, "{m:?}: {:?}", h.ante_type);
            }
        }
    }
}
