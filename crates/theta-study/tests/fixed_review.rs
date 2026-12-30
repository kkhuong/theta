//! Three bugs of HRC's review of imported hands (README "HRC bugs fixed"), fixed unless HRC
//! mode is on:
//! - the value of folding to a push (or to a push and a call) is read from the wrong place when
//!   the pusher is not first to act: HRC skips as many seats as the caller's seat number;
//! - a hand in which a player before the hero acts again after him makes HRC's review die;
//! - a bounty game is reviewed with a moving button whatever the hand history says.
//!
//! The hands are those of `tests/data/review`, whose results under HRC mode are checked
//! against HRC's own by `review_fixtures.rs`. The mode is process-wide, so the whole check runs
//! in one test that sets it itself.

use theta_preflop::compat::{self, Compat};
use theta_preflop::fgs::review::{Outcome, Review, Settings};
use theta_study::review::review;
use theta_history::{self as history, Hand};
use std::path::PathBuf;

fn hands(name: &str) -> Vec<Hand> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/review");
    let text = history::decode(&std::fs::read(dir.join(name)).unwrap());
    history::import(&text).unwrap().hands
}

fn icm() -> Settings {
    Settings { payouts: vec![50.0, 30.0, 20.0], ..Settings::default() }
}

fn knockout() -> Settings {
    Settings {
        payouts: vec![65.0, 35.0],
        bounty: 7.5,
        strict: false,
        normalize: false,
        max_effective_bb: 12.0,
        warning: 0.02,
        mistake: -0.05,
    }
}

fn reviewed(outcome: &Result<Outcome, String>) -> Option<&Review> {
    match outcome {
        Ok(Outcome::Reviewed(r)) => Some(r),
        _ => None,
    }
}

fn run(hands: &[Hand], settings: &Settings, mode: Compat) -> Vec<Result<Outcome, String>> {
    compat::set(mode);
    hands.iter().map(|h| review(h, settings)).collect()
}

#[test]
fn review_of_imported_hands() {
    if theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_err() {
        eprintln!("3wh.dat not available; skipping");
        return;
    }
    let random = hands("random_7.txt");
    let (mut same, mut changed) = (0, 0);
    for settings in [icm(), knockout()] {
        let hrc = run(&random, &settings, Compat::Hrc);
        let fixed = run(&random, &settings, Compat::Fixed);
        for (i, (old, new)) in hrc.iter().zip(&fixed).enumerate() {
            let (Some(old), Some(new)) = (reviewed(old), reviewed(new)) else {
                assert_eq!(format!("{old:?}"), format!("{new:?}"), "hand {i}");
                continue;
            };
            assert_eq!(old.seats, new.seats, "hand {i}");
            let n = random[i].seats.len();
            // HRC values the fold from seat `i + j + 1` (a call of `i`'s push) or `j + k + 1`
            // (an overcall), the port from the seat after the hero: the same seat when the
            // pusher is first to act, and no seat at all when nobody sits behind either.
            let affected = match old.seats[..] {
                [i, j] => i > 0 && j + 1 < n,
                [_, _, k] => k + 1 < n,
                _ => false,
            };
            if !affected {
                // (But for the odd units of split pots, which HRC gives to one player: far under a hundred-thousandth.)
                assert!((old.eq_diff - new.eq_diff).abs() < 1e-5 || old.eq_diff.to_bits() == new.eq_diff.to_bits(), "hand {i} {:?}: {} {}", old.seats, old.eq_diff, new.eq_diff);
                same += 1;
            } else if old.eq_diff.is_finite() && old.eq_diff != new.eq_diff {
                changed += 1;
            }
        }
    }
    assert!(same > 0 && changed > 0, "{same} {changed}");

    // A player before the hero acts again after him.
    let second = hands("second_round.txt");
    let hrc = run(&second, &knockout(), Compat::Hrc);
    let fixed = run(&second, &knockout(), Compat::Fixed);
    let mut rescued = 0;
    for (old, new) in hrc.iter().zip(&fixed) {
        if old.is_err() {
            let review = reviewed(new).unwrap_or_else(|| panic!("not reviewed: {new:?}"));
            eprintln!("{review:?}");
            rescued += 1;
        }
    }
    assert_eq!(rescued, 1);
}
