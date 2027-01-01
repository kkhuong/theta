//! Replays HRC's "Line EV Sampling": `re/harness/fixtures/linestats_*.json` hold the text of
//! HRC's panel for every player and scope, sampled by HRC's own classes from a fixed generator
//! state (`re/harness/compare_linestats.py --save`); the `line_stats` operation must give the
//! same text.

use serde_json::{json, Value};
use std::path::PathBuf;
use theta_runtime::recordings::Cases;

/// What HRC calls the button in its text.
const HRCS_BUTTON: &str = "BU";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

fn replay(file: &str, recorded: &str, display: &str) -> usize {
    let recorded = fixture(recorded);
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(&recorded).unwrap()).unwrap();
    let mut args = json!({
        "path": fixture(file).to_str().unwrap(), "node": expected["node"].to_string(),
        "rng_state": expected["seed"], "hands": expected["hands"], "display": display,
    });
    if !expected["board"].is_null() {
        args["board"] = expected["board"].clone();
    }
    let answers = Cases::among(recorded, "texts").check(|case, _| {
        let mut one = args.clone();
        one["player"] = case["player"].clone();
        if case["scope"].as_i64().unwrap() >= 0 {
            one["scope"] = case["scope"].clone();
        }
        theta_api::call("line_stats", &one).unwrap().json["text"].as_str().unwrap().replace("BTN", HRCS_BUTTON).into()
    });
    answers.len()
}

#[test]
fn a_river_decision_of_a_postflop_calculation_saved_by_hrc() {
    assert_eq!(replay("subtree_hu_river.hrcz", "linestats_subtree_hu_river.json", "table_equity"), 8);
}

#[test]
fn a_preflop_decision_on_a_fixed_flop() {
    assert_eq!(replay("selfplay_3way_pko.hrcz", "linestats_3way_pko_board.json", "regular_prizes"), 9);
}

#[test]
fn numbers_and_refusals() {
    let path = fixture("subtree_hu_river.hrcz");
    let out = theta_api::call("line_stats", &json!({"path": path.to_str().unwrap(), "hands": 500, "rng_state": [1, 2, 3, 4]})).unwrap();
    let actions = out.json["actions"].as_array().unwrap();
    let total: u64 = actions.iter().map(|a| a["hands"].as_u64().unwrap()).sum();
    assert_eq!(total, 500);
    assert_eq!(out.json["results"][0]["n"], 500);
    // Every statistic is a share or null.
    for s in out.json["stats"].as_array().unwrap() {
        for key in ["cbet", "fold_to_cbet", "check_raise", "donk", "probe", "afq"] {
            assert_eq!(s[key].as_array().unwrap().len(), 4);
        }
    }
    // A decision after the flop of a whole hand needs a board.
    let whole = fixture("selfplay_hu_raked_postflop.hrcz");
    let bad = theta_api::call("line_stats", &json!({"path": whole.to_str().unwrap(), "board": "AsKs"}));
    assert!(bad.unwrap_err().contains("board"));
}

/// HRC's panel samples until "Pause Sampling", keeps what it has and goes on with "Resume
/// Sampling": `hands: 0` with a session, steered by `line_stats_control`.
#[test]
fn sampling_until_stopped_can_be_paused_and_resumed() {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let path = fixture("selfplay_3way_pko.hrcz").to_str().unwrap().to_string();
    // Without a way to stop it, sampling without end is refused.
    let endless = theta_api::call("line_stats", &json!({"path": path, "hands": 0}));
    assert!(endless.unwrap_err().contains("needs a session"));
    let unknown = theta_api::call("line_stats_control", &json!({"session": "nobody", "action": "pause"}));
    assert!(unknown.unwrap_err().contains("no line_stats with the session"));

    let steer = |action: &str| theta_api::call("line_stats_control", &json!({"session": "test-pause", "action": action}));
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let reports = seen.clone();
    let control = theta_api::control::Control {
        progress: Some(Arc::new(move |p: &Value| reports.lock().unwrap().push(p.clone()))),
        ..Default::default()
    };
    let args = json!({"path": path, "hands": 0, "threads": 2, "session": "test-pause"});
    let job = std::thread::spawn(move || theta_api::control::call_with("line_stats", &args, control));
    let last = || seen.lock().unwrap().last().cloned();
    let wait_for = |what: &dyn Fn(&Value) -> bool| {
        let started = Instant::now();
        loop {
            if let Some(p) = last().filter(|p| what(p)) {
                return p;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "no such progress report: {:?}", last());
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // It samples: a report without an end in sight, with the result so far.
    let running = wait_for(&|p| p["deals"].as_u64() > Some(0));
    assert_eq!((&running["paused"], &running["total"], &running["fraction"]), (&json!(false), &json!(0), &Value::Null));
    assert_eq!(running["partial"]["hands"], running["deals"]);
    // A second sampling cannot take the same name.
    let twice = theta_api::call("line_stats", &json!({"path": path, "hands": 10, "session": "test-pause"}));
    assert!(twice.unwrap_err().contains("already running"));

    // Paused: the result so far is reported and stays as it is.
    assert_eq!(steer("pause").unwrap().json["state"], "paused");
    let paused = wait_for(&|p| p["paused"] == true);
    assert_eq!(paused["partial"]["hands"], paused["deals"]);
    assert!(paused["status"].as_str().unwrap().starts_with("Paused at "));
    // windows: nothing may happen: a slow machine only makes the check weaker
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(last().unwrap(), paused, "nothing is sampled while paused");

    // Resumed: hands are added to those there.
    assert_eq!(steer("resume").unwrap().json["state"], "running");
    let before = paused["deals"].as_u64().unwrap();
    let resumed = wait_for(&|p| p["paused"] == false && p["deals"].as_u64() > Some(before));
    // The hands before the pause are still in the counts: every action has at least as many.
    for (then, now) in paused["partial"]["actions"].as_array().unwrap().iter().zip(resumed["partial"]["actions"].as_array().unwrap()) {
        assert!(now["hands"].as_u64() >= then["hands"].as_u64());
    }

    // Stopped while paused: the sampling ends with everything it has.
    steer("pause").unwrap();
    let paused = wait_for(&|p| p["paused"] == true);
    assert_eq!(steer("stop").unwrap().json["state"], "stopping");
    let result = job.join().unwrap().unwrap().json;
    assert_eq!(result["cancelled"], true);
    assert_eq!(result["hands"], paused["deals"]);
    assert!(result["hands"].as_u64() > Some(before));
    assert_eq!(result["threads"], 2);
    // The session is gone with the sampling.
    assert!(steer("pause").is_err());

    // The hands of a paused and resumed run are those of an uninterrupted one.
    let hands = result["hands"].as_u64().unwrap();
    let straight = theta_api::call("line_stats", &json!({"path": path, "hands": hands, "threads": 2})).unwrap().json;
    let mut result = result;
    result.as_object_mut().unwrap().remove("cancelled");
    assert_eq!(result, straight);
}

/// A board with commas in it, or with a card twice, is no board for any operation that takes one.
#[test]
fn no_operation_takes_a_board_with_commas_or_a_card_twice() {
    let hand = fixture("selfplay_3way_pko.hrcz");
    let hand = hand.to_str().unwrap();
    let out = theta_runtime::tempdir::TempDir::new("no_board");
    let to = out.join("out.zip");
    for board in ["Ks,9c,7h", "Ks, 9c, 7h", "AsAs7h", "As7hAs"] {
        for (op, args) in [
            ("line_stats", json!({"path": hand, "board": board})),
            ("hand_histories", json!({"path": hand, "hands": 1, "board": board})),
            ("json_export", json!({"path": hand, "board": board, "output": to.to_str().unwrap()})),
            ("load", json!({"path": hand, "board": board})),
            ("postflop_solve", json!({"board": board, "pot": 10, "stack": 10, "ante": 0, "oop_range": "AA", "ip_range": "KK"})),
        ] {
            let e = theta_api::call(op, &args).map(|_| ()).unwrap_err();
            assert!(e.contains("board"), "{op} {board}: {e}");
        }
    }
    assert!(!to.exists());
}
