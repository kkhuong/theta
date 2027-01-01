//! Practice (theta-study practice.rs) on a real my_hands review of the made-up sample hands (tests/data/my_hands.txt):
//! every graded decision can be dealt, the leaks add up to the review's loss, grading the action played at the table
//! gives My Hands' own loss, choices come most aggressive first in Theta's names, the table as faced matches ODDS,
//! and the score counts first answers.

use serde_json::{json, Value};

fn review() -> Value {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/my_hands.txt")).unwrap();
    // Narrow ranges: every decision's WHY takes minutes with wide ones.
    theta_api::call("my_hands", &json!({"text": text, "max_iterations": 10, "accuracy": 3, "threads": 2, "ranges": {"open_early": 0.08, "open_middle": 0.08, "open_late": 0.08, "open_sb": 0.08, "call_open": 0.08, "defend_bb": 0.08, "limp": 0.08}})).unwrap().json
}

fn rank(kind: &str) -> u8 {
    match kind {
        "allin" => 0,
        "raise" | "bet" => 1,
        "call" | "check" => 3,
        _ => 4,
    }
}

#[test]
fn practice_replays_my_hands_decisions_as_graded() {
    let r = review();
    let decisions = r["decisions"].as_array().unwrap();
    let round = theta_api::call("practice_round", &json!({"review": r, "hands": 200, "mix_right": true})).unwrap().json;
    assert_eq!(round["drillable"].as_u64().unwrap() + round["skipped"].as_u64().unwrap(), decisions.len() as u64);
    assert_eq!(round["skipped"], 0, "every sample decision has a mix: {round}");

    // The leaks add up to the review's loss.
    let leak_sum: f64 = round["leaks"].as_array().unwrap().iter().map(|l| l["loss_bb"].as_f64().unwrap()).sum();
    let review_sum: f64 = decisions.iter().filter_map(|d| d["loss_bb"].as_f64()).sum();
    assert!((leak_sum - review_sum).abs() < 0.01, "leaks {leak_sum} vs review {review_sum}");
    let misses: u64 = round["leaks"].as_array().unwrap().iter().map(|l| l["misses"].as_u64().unwrap()).sum();
    assert_eq!(misses as usize, r["mistakes"].as_array().unwrap().len());

    // All decisions dealt (200 asked, mix_right: misses then right ones).
    let items = round["items"].as_array().unwrap();
    assert_eq!(items.len(), decisions.len());
    let mut answers = Vec::new();
    for it in items {
        let choices = it["choices"].as_array().unwrap();
        assert!(choices.len() >= 2, "{it}");
        for w in choices.windows(2) {
            assert!(rank(w[0]["kind"].as_str().unwrap()) <= rank(w[1]["kind"].as_str().unwrap()), "most aggressive first: {choices:?}");
        }
        for c in choices {
            let n = c["name"].as_str().unwrap();
            let ok = n == "Fold" || n == "Check" || n.starts_with("Call") || n.starts_with("All-in") || n.starts_with('b') || n.starts_with('r');
            assert!(ok, "Theta's names: {n}");
            if n.starts_with('b') || n.starts_with('r') {
                assert!(n.ends_with("bb)") && n.contains(" ("), "bNN (Xbb): {n}");
            }
        }
        // The table as faced: what ODDS saw.
        if let Some(c) = it.get("answer").and_then(|a| a.get("pot_odds")).and_then(|x| x.as_f64()) {
            let (pot, call) = (it["pot_bb"].as_f64().unwrap(), it["to_call_bb"].as_f64().unwrap());
            assert!(call > 0.0);
            assert!((c - call / (pot + call)).abs() < 2e-3, "pot odds {c} vs {pot} / {call}: {it}");
        }
        if it["street"] != "preflop" {
            assert!(it["board"].as_str().unwrap().len() >= 6, "{it}");
            assert!(it["behind_bb"].as_f64().unwrap() >= 0.0);
        }
        // Grading the action played at the table gives My Hands' own loss.
        let g = theta_api::call("practice_grade", &json!({"item": it, "choice": it["table"]["action"]})).unwrap().json;
        let want = it["table"]["loss_bb"].as_f64().unwrap_or(0.0);
        let got = g["loss_bb"].as_f64().unwrap_or(0.0);
        assert!((got - want).abs() < 2e-3, "{}: practice {got} vs My Hands {want}: {g}", it["id"]);
        assert_eq!(g["as_theta"], json!(want <= 0.0), "{g}");
        // Theta's best action costs nothing; the mix's EV is the frequencies times the EVs.
        let best = &g["mix"][g["best"].as_u64().unwrap() as usize];
        if best["ev_bb"].is_number() {
            assert_eq!(best["cost_bb"], 0.0);
            let ev: f64 = g["mix"].as_array().unwrap().iter().map(|m| m["frequency"].as_f64().unwrap() * m["ev_bb"].as_f64().unwrap()).sum();
            assert!((ev - g["ev_bb"].as_f64().unwrap()).abs() < 0.01, "{g}");
        }
        answers.push(g);
    }
    // The score: the first answer of each hand, the table's loss beside practice's.
    let mut again = answers.clone();
    again.push(answers[0].clone());
    let sc = theta_api::call("practice_score", &json!({"answers": again})).unwrap().json;
    assert_eq!(sc["done"].as_u64().unwrap() as usize, items.len());
    assert!((sc["loss_bb"].as_f64().unwrap() - review_sum).abs() < 0.01, "{sc}");
    assert!((sc["table_loss_bb"].as_f64().unwrap() - review_sum).abs() < 0.01, "{sc}");
    assert_eq!(sc["misses"].as_u64().unwrap(), misses);

    // Repeat my misses deals exactly those.
    let ids = sc["miss_ids"].clone();
    let rep = theta_api::call("practice_round", &json!({"review": r, "only": ids})).unwrap().json;
    let mut got: Vec<String> = rep["items"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    let mut want: Vec<String> = ids.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    got.sort();
    want.sort();
    assert_eq!(got, want);
}
