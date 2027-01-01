//! The tracker import on rows made up from the sample files, where HRC's own fails or misreads
//! (docs/reference/hrc-differences.md, "Tracker import").

use std::path::PathBuf;
use theta_history::tracker::{convert_hem2, convert_pt4, Converted, Hem2Row, Pt4Row};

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
    let read = convert_hem2(&rows, 0).unwrap();
    assert_eq!(read.hands.len(), 1);
    // Only the hand nobody read, once.
    assert_eq!(failures(&read), 1);
    assert!(!read.log.contains("Full Tilt"));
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
    let shifted = convert_pt4(std::slice::from_ref(&row), offset).unwrap();
    let plain = convert_pt4(std::slice::from_ref(&row), 0).unwrap();
    let t = shifted.hands[0].tournament.as_ref().unwrap();
    assert_eq!(
        (t.first_hand, t.last_hand),
        (Some(start), Some(start + 3_600_000))
    );
    // The hand's own date comes from its text, not from the query: shifted here.
    let date = plain.hands[0].date.unwrap();
    assert_eq!(shifted.hands[0].date, Some(date + shift));
}

/// Who posts the ante is read from a tracker's hands as from a file's: every player's, or the big blind's alone.
#[test]
fn a_trackers_hands_say_who_posts_the_ante() {
    use theta_preflop::betting::AnteType;
    let every = first_hand("pokerstars.txt");
    assert!(every.matches("posts the ante").count() > 2);
    let blind = every
        .lines()
        .find(|l| l.contains("posts big blind"))
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .to_string();
    let one: String = every
        .lines()
        .filter(|l| !l.contains("posts the ante") || l.starts_with(&format!("{blind}:")))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(one.matches("posts the ante").count(), 1);
    for (text, of_the_blind) in [(&every, false), (&one, true)] {
        let hem2 = convert_hem2(
            &[Hem2Row {
                handhistory: text.clone(),
                pokersite_id: 1,
            }],
            0,
        )
        .unwrap();
        let row = Pt4Row {
            history: text.clone(),
            id_site: 100,
            id_tourney: 7,
            tourney_no: Some("3000000001".into()),
            date_start: 1_615_000_000_000,
            date_end: 1_615_003_600_000,
            amt_buyin: 10.0,
            amt_fee: 1.0,
            tourneysize: 9,
        };
        let pt4 = convert_pt4(&[row], 0).unwrap();
        for h in [&hem2.hands[0], &pt4.hands[0]] {
            assert!(!h.ante_unsaid());
            assert_eq!(
                h.ante_type.unwrap() != AnteType::Regular,
                of_the_blind,
                "{:?}",
                h.ante_type
            );
        }
    }
}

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

/// Imported with those fields empty, as a file import does.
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
