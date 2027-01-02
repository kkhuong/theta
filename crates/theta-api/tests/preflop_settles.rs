//! A sampled solve before the flop that is given no number of hands stops by itself once its hand has settled (theta-preflop's `mc::settled`). One that is
//! given a number deals exactly that many.

use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use theta_api::call;
use theta_api::control::{call_with, Control};
use theta_preflop::mc::settled::{MIN_DEALS, SETTLED_GAIN_BB};
use theta_runtime::quality::{Quality, StopRule};
use theta_runtime::tempdir::TempDir;

/// The first look.
const FIRST_LOOK: u64 = MIN_DEALS;

fn too_few() -> String {
    format!("fewer than {} million hands", MIN_DEALS / 1_000_000)
}

/// Two players all-in or fold with 10bb, on one thread: the cheapest hand there is, and a repeatable one.
fn hand(more: Value) -> Value {
    let mut h = json!({"stacks": [1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 0, "engine": "monte_carlo", "threads": 1, "cache": false});
    h.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    h
}

fn settled(answer: &Value) -> StopRule {
    let q: Quality = serde_json::from_value(answer["quality"].clone()).unwrap();
    q.settled.unwrap_or_else(|| panic!("{}", answer["quality"]))
}

/// Without a number it stops at the first look, and the answer is that of a solve asked for as many hands: who stops it makes no difference. Out of its file
/// it has settled already, and nothing is dealt.
#[test]
fn it_stops_by_itself_with_the_answer_of_as_many_hands() {
    let dir = TempDir::new("settles");
    let file = dir.path().join("hand.theta");
    let asked = std::thread::spawn(|| {
        call("nash", &hand(json!({"iterations": FIRST_LOOK})))
            .unwrap()
            .json
    });
    let by_itself = call("nash", &hand(json!({"save": file}))).unwrap().json;
    let asked = asked.join().unwrap();
    assert_eq!(by_itself["iterations"], FIRST_LOOK);
    assert!(settled(&by_itself).settled && settled(&by_itself).missing.is_empty());
    assert!(settled(&by_itself).still.is_some(), "it says which part of the rule let it stop");
    for part in ["nodes", "ev", "quality"] {
        assert_eq!(by_itself[part], asked[part], "{part}");
    }
    let again = call("load", &json!({"path": file, "until_settled": true}))
        .unwrap()
        .json;
    assert_eq!(
        (&again["iterations"], settled(&again)),
        (&json!(0), settled(&by_itself))
    );
}

/// A number that is no doubling: the hand that had settled at the first look has not settled here, and the answer says when its hands last doubled. Opened
/// again it is dealt until they have doubled since.
#[test]
fn between_two_looks_nothing_is_settled() {
    let dir = TempDir::new("settles-between");
    let file = dir.path().join("hand.theta");
    let between = 2 * FIRST_LOOK - 1_000_000;
    let out = call("nash", &hand(json!({"iterations": between, "save": file}))).unwrap().json;
    let rule = settled(&out);
    assert!(!rule.settled && rule.still.is_some(), "{rule:?}");
    assert_eq!(rule.missing, [format!("how far the play moves is known only up to {} million hands, where they last doubled", FIRST_LOOK / 1_000_000)]);
    let on = call("load", &json!({"path": file, "until_settled": true, "threads": 1})).unwrap().json;
    assert_eq!(on["iterations"], between);
    assert!(settled(&on).settled && settled(&on).deals == 2 * between);
}

/// A number is a number, Fast mode has its own, and a target of the call's own ends at its most.
#[test]
fn a_number_is_dealt_exactly() {
    for (more, deals) in [
        (json!({"iterations": 12_345}), 12_345),
        (json!({"mode": "fast"}), 250_000),
        (
            json!({"target_ci": 1e-9, "ci_interval": 500_000}),
            1_000_000,
        ),
    ] {
        let out = call("nash", &hand(more)).unwrap();
        assert_eq!(out.json["iterations"], deals);
        let s = settled(&out.json);
        assert!(!s.settled && s.missing[0] == too_few(), "{s:?}");
        assert!(
            out.text
                .contains(&format!("not settled yet: {}", too_few())),
            "{}",
            out.text
        );
    }
}

/// It can be stopped at any time. Who watches reads how far it is; the answer says what is not settled.
#[test]
fn stopped_it_says_what_is_missing() {
    let control = Control::default();
    let (cancel, seen) = (
        control.cancel.clone(),
        Arc::new(Mutex::new(Vec::<Value>::new())),
    );
    let sink = seen.clone();
    let progress = move |p: &Value| {
        cancel.store(p["deals"].as_u64().unwrap() >= 100_000, Ordering::Relaxed);
        sink.lock().unwrap().push(p.clone());
    };
    let out = call_with(
        "nash",
        &hand(json!({"tree": {"type": "general"}})),
        Control {
            progress: Some(Arc::new(progress)),
            ..control
        },
    )
    .unwrap();
    assert_eq!(
        (&out.json["iterations"], &out.json["cancelled"]),
        (&json!(100_000), &json!(true))
    );
    let s = settled(&out.json);
    assert!(!s.settled && s.gain_at_most_bb > SETTLED_GAIN_BB, "{s:?}");
    assert!(
        s.missing.len() == 3
            && s.missing[1].starts_with("all seats together can still gain ")
            && s.missing[2].contains(" points, worth ") && s.missing[2].ends_with("bb there") && s.still.is_none(),
        "{s:?}"
    );
    let seen = seen.lock().unwrap();
    let told: Vec<&Value> = seen
        .iter()
        .filter(|p| p.get("until_settled").is_some())
        .collect();
    assert_eq!(
        (&told[0]["total"], &told[0]["ci"]),
        (&json!(FIRST_LOOK), &Value::Null)
    );
    let status = |p: &Value| p["status"].as_str().unwrap().to_string();
    assert!(
        status(told[0]).starts_with("25000 hands. At least "),
        "{}",
        status(told[0])
    );
    assert!(
        status(told.last().unwrap()).ends_with("Stopped before it had settled"),
        "{}",
        status(told.last().unwrap())
    );
}

#[test]
fn until_settled_goes_with_no_other_end() {
    let dir = TempDir::new("settles-refused");
    let (sampled, counted) = (
        dir.path().join("sampled.theta"),
        dir.path().join("counted.theta"),
    );
    call("nash", &hand(json!({"iterations": 1000, "save": sampled}))).unwrap();
    call("nash", &json!({"stacks": [1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 0, "iterations": 10, "save": counted})).unwrap();
    let refused = |args: Value| call("load", &args).unwrap_err().to_string();
    assert!(
        refused(json!({"path": sampled, "until_settled": true, "iterations": 5}))
            .contains("leave iterations and target_ci out")
    );
    assert!(refused(json!({"path": counted, "until_settled": true}))
        .contains("for hands of the monte_carlo engine"));
}
