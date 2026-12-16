//! A tracker hand without a date or tournament dates (README "HRC bugs fixed"): HRC mode fails
//! as HRC's import does; otherwise the hand comes through `tracker_import` with those fields
//! empty, and the review and the hand's own data take it.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::compat::{self, Compat};
use serde_json::{json, Value};

fn undated_888() -> String {
    let path = format!("{}/../theta-preflop/tests/data/history/samples/888.txt", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    let hand = text.split("\n\n\n").next().unwrap().trim();
    let hand = hand.split_once('\n').unwrap().1;
    hand.replacen("*** 12 01 2013 20:50:13", "***", 1)
}

#[test]
fn blank_date_and_tournament_dates() {
    let args = json!({"tracker": "hem2", "rows": [{"handhistory": undated_888(), "pokersite_id": 12}],
                      "time_offset": 2, "include_text": true, "now": 1_700_000_000_000i64});
    compat::set(Compat::Hrc);
    assert!(theta_api::call("tracker_import", &args).unwrap_err().contains("without a date"));

    compat::set(Compat::Fixed);
    let out = theta_api::call("tracker_import", &args).unwrap();
    let hand = &out.json["hands"][0];
    assert_eq!(hand["date"], Value::Null);
    assert_eq!(hand["tournament"]["id"], "12345678");
    assert_eq!(hand["tournament"]["first_hand"], Value::Null);
    assert!(hand["nash"]["stacks"].as_array().is_some_and(|s| !s.is_empty()));
    assert_eq!(out.json["dates"][0]["date"], Value::Null);

    // The review takes the hand's text as the import tab sends it.
    let review = theta_api::call("review_hands", &json!({"text": hand["text"], "payouts": [50, 30, 20]})).unwrap();
    assert!(!review.json["hands"].as_array().unwrap().is_empty());
    assert_eq!(review.json["failed"], 0, "{}", review.text);
}
