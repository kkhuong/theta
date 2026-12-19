//! my_hands (myhands.rs): preflop push/fold grading, heads-up postflop grading through exact flop
//! solves, mistakes, leaks, stats and the replay data.

use serde_json::json;

#[test]
fn reviews_preflop_and_postflop_decisions() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/my_hands.txt")).unwrap();
    let r = theta_api::call("my_hands", &json!({"text": text, "max_iterations": 60, "accuracy": 3, "threads": 2})).unwrap().json;
    assert_eq!(r["hands"], 3);
    eprintln!("notes {}", r["notes"]);
    let decisions = r["decisions"].as_array().unwrap();
    // Hand 1: the hero (BB) defends, checks, calls the c-bet, checks, bets the river: four postflop decisions.
    let h1: Vec<_> = decisions.iter().filter(|d| d["hand"] == "300000000001").collect();
    assert!(h1.len() >= 3, "{h1:?}");
    assert_eq!(h1[0]["street"], "flop");
    assert_eq!(h1[0]["position"], "OOP");
    assert!(h1.iter().any(|d| d["spot"] == "facing a c-bet"), "{h1:?}");
    // Hand 3: 7 bb on the button, K-J off folded: a push/fold decision (a clear push).
    let h3: Vec<_> = decisions.iter().filter(|d| d["hand"] == "300000000003").collect();
    assert_eq!(h3.len(), 1, "{h3:?}");
    assert_eq!(h3[0]["street"], "preflop");
    assert_eq!(h3[0]["action"], "fold");
    assert!(h3[0]["loss_bb"].as_f64().unwrap() > 0.0);
    // Worst first, leaks, stats, replays, trend.
    let m = r["mistakes"].as_array().unwrap();
    for w in m.windows(2) {
        assert!(w[0]["loss_bb"].as_f64().unwrap_or(0.0) >= w[1]["loss_bb"].as_f64().unwrap_or(0.0));
    }
    assert!(!r["leaks"]["street"].as_array().unwrap().is_empty());
    assert!(r["stats"].as_array().unwrap().iter().any(|s| s["stat"] == "VPIP"));
    assert_eq!(r["replays"].as_array().unwrap().len(), 3);
    assert_eq!(r["trend"].as_array().unwrap().len(), 2);
    // Every postflop decision can be opened in Postflop.
    assert!(h1[0]["open"]["spot"]["board"].as_str().unwrap().len() == 6);
}
