//! The tracker import of a hand without a date or tournament dates (README "HRC bugs fixed"):
//! HRC's import dies on it, and so does HRC mode (an error); otherwise the hand is imported
//! with those fields empty, as a file import does.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use std::path::PathBuf;
use theta_history::tracker::{convert_hem2, convert_pt4, Hem2Row, Pt4Row};
use theta_preflop::compat::{self, Compat};

/// The first hand of the 888 sample with its date taken out of the header (888 writes hands
/// without one), as a tracker keeps it: without the "#Game No" line of the file.
fn undated_888() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/history/samples/888.txt");
    let text = std::fs::read_to_string(path).unwrap();
    let hand = text.split("\n\n\n").next().unwrap().trim();
    let hand = hand.split_once('\n').unwrap().1;
    assert!(hand.contains("*** 12 01 2013 20:50:13"));
    hand.replacen("*** 12 01 2013 20:50:13", "***", 1)
}

#[test]
fn hands_without_date_or_tournament_dates() {
    let hem2 = vec![Hem2Row {
        handhistory: undated_888(),
        pokersite_id: 12,
    }];
    let pt4 = vec![Pt4Row {
        history: undated_888(),
        id_site: 900,
        id_tourney: 7,
        tourney_no: Some("12345678".into()),
        date_start: 1_615_000_000_000,
        date_end: 1_615_003_600_000,
        amt_buyin: 5.0,
        amt_fee: 0.5,
        tourneysize: 4,
    }];

    compat::set(Compat::Hrc);
    // Without an offset HEM2 fails on the tournament's missing dates, with one on the hand's date.
    assert!(convert_hem2(&hem2, 0).unwrap_err().contains("tournament"));
    assert!(convert_hem2(&hem2, 2)
        .unwrap_err()
        .contains("without a date"));
    assert!(convert_pt4(&pt4, 0).unwrap_err().contains("without a date"));

    compat::set(Compat::Fixed);
    for offset in [0, 2] {
        let c = convert_hem2(&hem2, offset).unwrap();
        assert_eq!(c.hands.len(), 1);
        let hand = &c.hands[0];
        assert_eq!(hand.date, None);
        let t = hand.tournament.as_ref().unwrap();
        assert_eq!(
            (t.id.as_deref(), t.first_hand, t.last_hand),
            (Some("12345678"), None, None)
        );

        let c = convert_pt4(&pt4, offset).unwrap();
        assert_eq!(c.hands.len(), 1);
        assert_eq!(c.hands[0].date, None);
        // PT4's tournament comes from the row and keeps its dates.
        assert_eq!(
            c.hands[0].tournament.as_ref().unwrap().first_hand,
            Some(1_615_000_000_000)
        );
    }
}
