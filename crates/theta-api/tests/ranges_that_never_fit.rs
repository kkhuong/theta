//! Dealing below a decision whose ranges (nearly) never fit together. Until 2026-12-30 every hand was drawn
//! again until no two players shared a card, without a limit and without looking at a stop: with three players on
//! practically only AA a `solve_branch` ran for more than two and a half hours and could not be stopped.
//! `line_stats` and `hand_histories` deal with the same function (`McSolver::deal_branch_hands`).
//!
//! The spot is the one that hung: an 8-player satellite, all-in or fold, six players all-in before the small
//! blind. The ranges are locked as that solve had them, the traces of other hands included: because of those a
//! deal exists, and since 2026-12-31 it is dealt (`theta-preflop/src/mc/lookahead.rs`). Without them there is none.

use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use theta_api::control::{call_with, Control};
use theta_runtime::tempdir::TempDir;

const LINE: [(&str, &str); 6] = [
    ("R1242.5", "22+, A2s+, K9s+, A7o+, KTo+"),
    ("C987.5", "QQ+"),
    ("C1237.5", "AA, AKs:0.00001"),
    ("C354.5", "AA, 65s:0.00001"),
    ("C914.5", "AA, ATs:0.5, A8o:0.1"),
    ("C150.5", "AA, 94s:0.00001"),
];

/// A range of [`LINE`] without the traces: what is left never fits together.
fn without_traces(i: usize) -> &'static str {
    LINE[i].1.split_once(":0.00001").map_or(LINE[i].1, |_| "AA")
}

/// The hand with the first `steps` actions of the line locked to `ranges`.
fn hand(steps: usize, ranges: &dyn Fn(usize) -> &'static str) -> Value {
    let path = |n: usize| LINE[..n].iter().map(|s| s.0).collect::<Vec<_>>().join(", ");
    let locks: Vec<Value> = (0..steps).map(|i| json!({"node": if i == 0 { json!(0) } else { json!(path(i)) }, "action": 1, "range": ranges(i)})).collect();
    json!({
        "stacks": [4550, 1000, 1250, 367, 927, 163, 1255, 740], "small_blind": 50, "big_blind": 100, "ante": 12.5, "ante_type": "regular",
        "equity": {"model": "icm", "payouts": [250, 250, 250, 250]}, "tree": {"type": "push_fold"}, "engine": "monte_carlo",
        "iterations": 1000, "seed": 1, "threads": 2, "cache": false, "device": "cpu", "locks": locks,
    })
}

fn line(steps: usize) -> String {
    LINE[..steps].iter().map(|s| s.0).collect::<Vec<_>>().join(", ")
}

fn with(mut args: Value, more: Value) -> Value {
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    args
}

/// Two players on AA hold every ace, and all of CO's hands have one: the smallest group that cannot be dealt.
/// The refusal names the players whose ranges collide, with their hands, and nobody else.
fn assert_refused(what: &str, out: Result<theta_api::Output, String>, seats: [&str; 3]) {
    let error = out.err().unwrap_or_else(|| panic!("{what}: hands were dealt"));
    assert!(error.contains("never fit together"), "{what}: {error}");
    for seat in seats {
        assert!(error.contains(&format!("{seat} (AA ")), "{what}, {seat}: {error}");
    }
    for seat in ["UTG", "BU", "SB", "BB"] {
        assert!(!error.contains(seat), "{what} names {seat}: {error}");
    }
}

#[test]
fn ranges_that_never_fit_are_refused_by_all_three() {
    let dir = TempDir::new("never-fits");
    let file = dir.file("hand.theta");
    let hand = hand(6, &without_traces);
    let begun = Instant::now();
    for threads in [1, 3] {
        let args = with(hand.clone(), json!({"solve_branch": {"node": line(6), "iterations": 1000}, "threads": threads}));
        assert_refused("solve_branch", theta_api::call("nash", &args), ["LJ", "HJ", "CO"]);
    }
    theta_api::call("nash", &with(hand, json!({"save": file}))).unwrap();
    assert_refused("line_stats", theta_api::call("line_stats", &json!({"path": file, "node": line(6), "hands": 1000, "threads": 2})), ["LJ", "HJ", "CO"]);
    // An archive that was there is kept when no new one comes.
    let archive = dir.file("hands.zip");
    std::fs::write(&archive, "an older one").unwrap();
    let histories = json!({"path": file, "from": line(6), "hands": 10, "output": archive, "overwrite": true});
    assert_refused("hand_histories", theta_api::call("hand_histories", &histories), ["LJ", "HJ", "CO"]);
    assert_eq!(std::fs::read_to_string(&archive).unwrap(), "an older one");
    assert!(begun.elapsed() < Duration::from_secs(60), "{:?}", begun.elapsed());
}

/// The spot that hung, traces and all: every one of the three deals it, on one thread and on several, and the small
/// blind learns every hand it can hold (100 000 deals).
#[test]
fn the_spot_that_hung_is_dealt() {
    let dir = TempDir::new("hung");
    let file = dir.file("hand.theta");
    let hand = hand(6, &|i| LINE[i].1);
    let begun = Instant::now();
    for threads in [1, 3] {
        let args = with(hand.clone(), json!({"solve_branch": {"node": line(6), "iterations": 100_000}, "threads": threads, "full": true}));
        let out = theta_api::call("nash", &args).unwrap().json;
        let nodes = out["nodes"].as_array().unwrap();
        let node = nodes.iter().find(|n| n["type"] == "decision" && n["path"].as_str().is_some_and(|p| p.trim_matches(['[', ']']) == line(6))).unwrap();
        assert!(node["visits"].as_u64().unwrap() >= 100_000, "{}", node["visits"]);
        let strategy = node["actions"][1]["strategy"].as_array().unwrap();
        let unlearned: Vec<usize> = (0..strategy.len()).filter(|&hand| strategy[hand].as_f64() == Some(0.5)).collect();
        // The players all-in hold every ace: two pairs of them, or one and a hand with an ace each.
        assert_eq!(unlearned, [theta_preflop::hands::class_index("AA").unwrap()], "{threads} threads");
    }
    theta_api::call("nash", &with(hand, json!({"save": file}))).unwrap();
    let stats = theta_api::call("line_stats", &json!({"path": file, "node": line(6), "hands": 10_000, "threads": 2})).unwrap().json;
    assert_eq!(stats["hands"], 10_000);
    theta_api::call("hand_histories", &json!({"path": file, "from": line(6), "hands": 1000, "output": dir.join("hands.zip")})).unwrap();
    assert!(begun.elapsed() < Duration::from_secs(60), "{:?}", begun.elapsed());
}

/// Six tight ranges, one more than are dealt looking ahead: a deal in about twenty thousand tries. Dealt, slowly, and a
/// stop is seen in the middle of a chunk (25 000 deals of `solve_branch` would take minutes).
#[test]
fn a_stop_is_seen_while_a_deal_is_looked_for() {
    let dir = TempDir::new("seldom-fits");
    let file = dir.file("hand.theta");
    let hand = hand(6, &|i| match i {
        0 => "AA, KK, AKs, 94s:0.0002",
        1 => "QQ",
        _ => "AA, KK",
    });
    theta_api::call("nash", &with(hand.clone(), json!({"save": file}))).unwrap();
    let stopped = |operation: &'static str, args: Value| {
        let control = Control::default();
        let cancel = control.cancel.clone();
        let job = std::thread::spawn(move || (call_with(operation, &args, control).map(|o| o.json), Instant::now()));
        // windows: nothing has to have happened by then: a stop is right at any moment, this only lets the dealing begin.
        std::thread::sleep(Duration::from_secs(3));
        assert!(!job.is_finished(), "{operation} was over before it was stopped: {:?}", job.join().unwrap().0.map(|_| ()));
        let asked = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        let (out, ended) = job.join().unwrap();
        assert!(ended - asked < Duration::from_secs(10), "{operation} ran on for {:?}", ended - asked);
        out
    };
    for threads in [1, 3] {
        // The last chunk too: what was cut short must not look finished.
        for deals in [20_000, 1_000_000] {
            let args = with(hand.clone(), json!({"solve_branch": {"node": line(6), "iterations": deals}, "threads": threads}));
            assert_eq!(stopped("nash", args).unwrap()["cancelled"], true, "{threads} threads, {deals} deals");
        }
        let stats = stopped("line_stats", json!({"path": file, "node": line(6), "hands": 1_000_000, "threads": threads})).unwrap();
        assert_eq!(stats["cancelled"], true);
        assert!(stats["hands"].as_u64().unwrap() < 1_000_000);
    }
    let histories = stopped("hand_histories", json!({"path": file, "from": line(6), "hands": 100_000}));
    assert!(histories.unwrap_err().contains("stopped"));
}
