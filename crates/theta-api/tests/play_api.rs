//! Play vs theta through the API: the play_* operations end to end (a stored session read back by
//! import_hands, a stateless one) and their argument errors. Play itself is tested in theta-play
//! (`crates/theta-play/tests/play.rs`).

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};
use theta_play::session::Session;

// THETA_PLAY_DIR is process-wide: the tests take turns, each with its own folder (removed when it ends).
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn dir() -> (std::sync::MutexGuard<'static, ()>, TempDir) {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let d = TempDir::new("play-api");
    std::env::set_var("THETA_PLAY_DIR", &*d);
    (turn, d)
}

#[test]
fn operations_round_trip_and_history_reads_back() {
    let _dir = dir();
    let out = theta_api::call("play_new", &json!({"stack_bb": 30, "seed": 7, "iterations": 30, "ante": "live"})).unwrap();
    assert_eq!(out.json["hand"]["start_pot_bb"], 2.5, "live: 0.5 + 1 + a 1bb BB ante");
    let id = out.json["session"].as_str().unwrap().to_string();
    let mut hands = 0;
    for _ in 0..400 {
        let st = theta_api::call("play_state", &json!({"session": id})).unwrap().json;
        let h = &st["hand"];
        if h["finished"].as_bool() == Some(true) {
            hands += 1;
            if hands == 6 {
                break;
            }
            theta_api::call("play_act", &json!({"session": id, "action": "deal"})).unwrap();
            continue;
        }
        theta_api::call("play_act", &json!({"session": id, "auto": "theta"})).unwrap();
    }
    assert_eq!(hands, 6);
    let r = theta_api::call("play_review", &json!({"session": id})).unwrap().json;
    assert_eq!(r["stats"]["hands"], 6);
    let text = r["history"].as_str().unwrap();
    let imported = theta_api::call("import_hands", &json!({"text": text})).unwrap().json;
    let n = imported["hands"].as_array().map_or(0, |a| a.len());
    assert_eq!(n, 6, "import_hands reads every played hand back: {}", &text[..text.len().min(3000)]);
    let one = theta_api::call("play_review", &json!({"session": id, "hand": 1})).unwrap().json;
    let hh = one["history"].as_str().unwrap();
    assert!(hh.contains("PokerStars Hand #") && hh.contains("posts the ante 200") && hh.contains("Ante setting: live ante"));
    assert!(one["ante"].as_str().unwrap().starts_with("live ante"));
    let end = theta_api::call("play_end", &json!({"session": id, "delete": true})).unwrap().json;
    assert_eq!(end["ended"], true);
}

#[test]
fn stateless_state_round_trips() {
    let _dir = dir();
    let out = theta_api::call("play_new", &json!({"stack_bb": 20, "ante": "none", "seed": 3, "iterations": 20, "stateless": true})).unwrap();
    let mut state = out.json["state"].clone();
    for _ in 0..30 {
        let h: Value = theta_api::call("play_state", &json!({"state": state})).unwrap().json["hand"].clone();
        let args = if h["finished"].as_bool() == Some(true) {
            json!({"state": state, "action": "deal"})
        } else {
            json!({"state": state, "auto": "call"})
        };
        state = theta_api::call("play_act", &args).unwrap().json["state"].clone();
    }
    let s: Session = serde_json::from_value(state).unwrap();
    assert!(!s.hands.is_empty());
}

#[test]
fn play_operations_without_arguments_name_the_missing_field() {
    // The convention of lib.rs's every_operation_is_callable_and_described, for the play_* ones.
    // play_structures takes no arguments (the presets).
    for op in theta_api::operations().iter().filter(|o| o.name.starts_with("play_") && o.name != "play_structures") {
        let err = theta_api::call(op.name, &json!({})).unwrap_err();
        assert!(err.contains("missing field"), "{}: {err}", op.name);
    }
}

/// A misspelled name or a value of another kind was the default without a word: a bet without its size, the summary for the hand asked for.
#[test]
fn a_misspelled_argument_is_refused() {
    let state = theta_api::call("play_new", &json!({"stack_bb": 20, "ante": "none", "seed": 3, "iterations": 20, "stateless": true})).unwrap().json["state"].clone();
    for (operation, name, value) in [("play_act", "actoin", json!("call")), ("play_act", "to_bb", json!("3")), ("play_review", "hands", json!(1)), ("play_review", "hand", json!("1")), ("play_end", "delete", json!("yes"))] {
        let mut call = json!({"state": state});
        call[name] = value;
        let e = theta_api::call(operation, &call).unwrap_err();
        assert!(e.contains(name), "{operation} {name}: {e}");
    }
    for (name, value) in [("seed", json!("7")), ("stateless", json!("yes")), ("iteration", json!(20))] {
        let mut call = json!({"stack_bb": 20, "ante": "none"});
        call[name] = value;
        let e = theta_api::call("play_new", &call).unwrap_err();
        assert!(e.contains(name), "play_new {name}: {e}");
    }
}

/// A game handed back with a stack that is none is refused as `play_new` refuses it. It ended the call in a panic, and every later call with that game,
/// the right one too, in a "PoisonError".
#[test]
fn a_game_handed_back_with_an_impossible_stack_is_refused() {
    let state = theta_api::call("play_new", &serde_json::json!({"stack_bb": 20, "ante": "none", "iterations": 20, "stateless": true, "seed": 3})).unwrap().json["state"].clone();
    for stack in [0.0, -5.0, 1e9] {
        let mut wrong = state.clone();
        wrong["settings"]["stack_bb"] = serde_json::json!(stack);
        let e = theta_api::call("play_act", &serde_json::json!({"state": wrong, "action": "allin"})).unwrap_err();
        assert!(e.contains("stack_bb must be 10 to 200"), "{e}");
    }
    let after = theta_api::call("play_state", &serde_json::json!({"state": state}));
    assert!(after.is_ok(), "{after:?}");
}
