//! Every answer that holds a strategy or an EV says how good it is, in one form (docs/design/answer_quality_2027-01.md). An operation added later has to be
//! put on one of the two lists here.

use serde_json::{json, Value};
use theta_api::{call, operations};
use theta_runtime::quality::{Quality, Verdict, What};
use theta_runtime::tempdir::TempDir;

/// Operations without a strategy or an EV of a solve of ours in their answers, and why.
const WITHOUT: &[(&str, &[&str])] = &[
    ("cards, ranges, equities and prizes are counted, not solved", &["range", "equity", "icm", "eval", "filter_by_edge", "ev_graph", "bunching", "bubble_factors", "hand_categories", "saved_ranges", "structures", "structure", "mtt_stacks", "payout_ladder"]),
    ("they read, write or list", &["convert", "subtree_from", "import_hands", "tracker_import", "file_kind", "spot_fingerprint", "postflop_save", "postflop_close", "postflop_locks", "postflop_report_save", "postflop_report_load", "report_queue",
        "line_stats_control", "rename_hand", "duplicate_hand", "library_edit", "library_mark", "model_list", "model_get", "model_save", "model_copy", "model_delete", "model_from_vault", "postflop_ladders", "practice_score"]),
    ("settings and trees, nothing solved yet", &["hand_config", "add_postflop_data", "change_abstraction", "fgs_depth", "tree_preview", "sizing_notation", "preflop_memory", "reference", "tune", "play_new", "play_act", "play_state", "play_end", "play_structures"]),
    ("another program's numbers and words", &["gtow_range", "upi", "bubble_export"]),
];

fn quality(name: &str, answer: &Value) -> Quality {
    serde_json::from_value(answer["quality"].clone()).unwrap_or_else(|e| panic!("{name}: {e}: {}", answer["quality"]))
}

/// Calls `name`; its answer with its quality, after what holds for every one of them.
fn asked(name: &str, args: Value) -> (Value, Quality) {
    let out = call(name, &args).unwrap_or_else(|e| panic!("{name}: {e}"));
    let q = quality(name, &out.json);
    assert!(q.text.starts_with("quality"), "{name}: {}", q.text);
    assert_eq!(q.gain.is_none() && q.verdict == Verdict::Good, false, "{name}: nothing measured is not good");
    (out.json, q)
}

fn spot(handle: &str, accuracy: f64, iterations: u64) -> Value {
    json!({"board": "QsJd6c3h", "oop_range": "QQ,AKs,87s,KTs,A5s", "ip_range": "AA,KJs,JJ,T9s,A4s", "pot": 20, "stack": 50, "bets": {"turn": "50", "river": "75"},
           "small_blind": 1, "big_blind": 2, "ante": 0, "accuracy": accuracy, "max_iterations": iterations, "handle": handle, "cache": false})
}

fn hand(more: Value) -> Value {
    let mut h = json!({"stacks": [1500, 1500, 1500], "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_ante_first"});
    h.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    h
}

#[test]
fn every_operation_is_on_a_list() {
    let with = ["fast_pack", "nash", "load", "add_branch", "review_hands", "hand_histories", "pio_export", "line_stats", "json_export", "postflop_solve", "postflop_node", "postflop_lock", "postflop_incentives", "postflop_load", "postflop_solve_multiway",
        "postflop_load_multiway", "library_spots", "library_spot", "postflop_study", "postflop_quiz", "postflop_report", "my_hands", "practice_round", "practice_grade", "postflop_best_size", "postflop_auto_sizing", "postflop_patterns",
        "postflop_turn_cards", "postflop_exploit", "postflop_trust", "postflop_resolve", "postflop_why", "postflop_ladder", "postflop_accuracy_at", "postflop_solve_on", "postflop_other_sizes", "play_review", "preflop_trust", "postflop_play_as_model"];
    let without: Vec<&str> = WITHOUT.iter().flat_map(|(_, names)| names.iter().copied()).collect();
    let missing: Vec<&str> = operations().iter().map(|o| o.name).filter(|n| !with.contains(n) && !without.contains(n)).collect();
    assert!(missing.is_empty(), "say how good their answers are (theta_runtime::quality), or why they need not: {missing:?}");
}

#[test]
fn an_open_spot_says_it_wherever_it_is_shown() {
    let (_, q) = asked("postflop_solve", spot("q-good", 0.2, 3000));
    assert_eq!((q.verdict, q.to_do.is_none()), (Verdict::Good, true), "{q:?}");
    for (name, more) in [
        ("postflop_node", json!({"line": "check"})),
        ("postflop_study", json!({"line": ""})),
        ("postflop_quiz", json!({"line": ""})),
        ("postflop_why", json!({"line": ""})),
        ("postflop_exploit", json!({"line": ""})),
        ("postflop_other_sizes", json!({"line": "check, check, 2c", "sizes": [33]})),
        ("postflop_accuracy_at", json!({"line": "check"})),
        ("postflop_solve_on", json!({"line": "check, check, 2c"})),
    ] {
        let mut args = more;
        args["handle"] = json!("q-good");
        asked(name, args);
    }
}

/// Stopped early: every answer about the spot says so, first in its text, and what helps.
#[test]
fn a_rough_solve_is_said_first() {
    let out = call("postflop_solve", &spot("q-rough", 0.2, 10)).unwrap();
    let q = quality("postflop_solve", &out.json);
    assert_eq!(q.verdict, Verdict::NotConverged, "{q:?}");
    assert!(out.text.starts_with("quality: not converged"), "{}", out.text);
    assert!(q.not_good.iter().any(|n| n.what == What::Stopped) && q.to_do.is_some() && q.gain.unwrap().target_pct == Some(0.2), "{q:?}");
    let node = call("postflop_node", &json!({"handle": "q-rough", "line": "check"})).unwrap();
    assert!(node.text.starts_with("quality: ") && quality("postflop_node", &node.json).verdict > Verdict::Good, "{}", node.text);
}

/// A nodelock without a solve after it: the strategies are not the spot's any more.
#[test]
fn a_stale_spot_is_never_good() {
    asked("postflop_solve", spot("q-stale", 0.2, 3000));
    asked("postflop_lock", json!({"handle": "q-stale", "line": "", "frequency": {"action": "check", "frequency": 0.5}, "max_iterations": 0}));
    let (_, q) = asked("postflop_node", json!({"handle": "q-stale", "line": ""}));
    assert!(q.verdict >= Verdict::NotMeasured && q.not_good.iter().any(|n| n.what == What::Stale), "{q:?}");
}

#[test]
fn three_players_say_it() {
    let (_, q) = asked("postflop_solve_multiway", json!({"board": "QsJd6c3h2s", "pot": 20, "ante": 0, "iterations": 300, "target_exploitability": 0.3, "small_blind": 1, "big_blind": 2,
        "players": [{"name": "SB", "stack": 30, "range": "QQ,AKs"}, {"name": "BB", "stack": 30, "range": "JJ,98s"}, {"name": "BTN", "stack": 30, "range": "AA,KTs"}]}));
    assert_eq!(q.verdict, Verdict::Good, "{q:?}");
}

#[test]
fn a_hand_before_the_flop_says_it() {
    let (json, q) = asked("nash", hand(json!({"iterations": 300})));
    assert_eq!(q.verdict, Verdict::Good, "{q:?}");
    for n in json["nodes"].as_array().unwrap() {
        quality("nash, a decision", n);
    }
    assert_eq!(asked("nash", hand(json!({"iterations": 3}))).1.verdict, Verdict::NotConverged);
}

/// Few deals, then many: not converged, then good; out of the file the same, and what is played out of it says it too.
#[test]
fn a_sampled_hand_says_it_and_its_file_keeps_it() {
    let dir = TempDir::new("quality");
    let path = dir.path().join("hand.theta");
    let few = asked("nash", hand(json!({"engine": "monte_carlo", "iterations": 3000}))).1;
    assert!(few.verdict > Verdict::Rough && few.to_do.is_some(), "{few:?}");
    let (json, q) = asked("nash", hand(json!({"engine": "monte_carlo", "iterations": 4_000_000, "threads": 4, "save": path})));
    assert!(q.verdict <= Verdict::Rough && q.moved.is_some() && q.gain.unwrap().error_pct.is_some() && q.about_equal_ev.is_some(), "{q:?}");
    let node = |json: &Value| quality("a decision", json["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "decision").unwrap());
    for how in [json!({"path": path}), json!({"path": path, "lazy": true, "nodes": {"open": ["[]"], "depth": 0}})] {
        let (loaded, again) = asked("load", how);
        assert_eq!((again.verdict, again.moved, again.gain), (q.verdict, q.moved.clone(), q.gain));
        assert_eq!(node(&loaded), node(&json));
    }
    for (name, args) in [("line_stats", json!({"path": path, "node": "", "hands": 2000})), ("hand_histories", json!({"path": path, "hands": 5})), ("json_export", json!({"path": path})), ("pio_export", json!({"path": path, "all": true}))] {
        assert_eq!(asked(name, args).1.verdict, q.verdict, "{name}");
    }
}

/// A locked player is not asked to play better than his lock: what he could win by leaving it is no fault of the solve.
#[test]
fn a_lock_before_the_flop_is_no_fault() {
    let lock = json!({"node": "", "action": "R1500", "range": "22+, A2+, K2+, Q2+, J2+, T2+, 92+, 82+, 72+, 62+, 52+, 42+, 32"});
    let locked = |more: Value| {
        let mut h = json!({"stacks": [1500, 1500], "small_blind": 50, "big_blind": 100, "ante": 0, "locks": [lock]});
        h.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        asked("nash", h).1
    };
    assert_eq!(locked(json!({"iterations": 300})).verdict, Verdict::Good);
    assert!(locked(json!({"engine": "monte_carlo", "iterations": 3_000_000, "threads": 4})).verdict <= Verdict::Rough);
}
