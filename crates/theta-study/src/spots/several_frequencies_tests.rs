//! Several frequencies set at once against a usual bet (`by_frequency`). The boards are the judge's: on the first As8s folded and 2d2c called, on the
//! second AsAc folded and KdTh called.

use super::*;

const RANGE: &str = "AA-22,AKs-A2s,KQs-K8s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AKo-ATo,KQo-KTo,QJo";

fn solved(handle: &str, board: &str) {
    solve(&json!({"handle": handle, "board": board, "pot": 100, "ante": 0, "stack": 200, "oop_range": RANGE, "ip_range": RANGE,
        "bets": {"river": {"bet": "75", "raise": "100"}}, "cap": 2, "accuracy": 0.05, "max_iterations": 5000, "threads": 1, "device": "cpu", "isomorphic": false}))
    .unwrap();
}

/// Per hand, the mix that a nodelock of these would set, and what each action is worth to it.
fn mixes(handle: &str, line: &str, more: Value) -> Vec<(String, Vec<f64>, Vec<f64>)> {
    let mut args = json!({"handle": handle, "line": line, "preview": true});
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let strategy = lock::lock(&args).unwrap().json["strategy"].clone();
    let numbers = |x: &Value| {
        x.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap_or(f64::NAN))
            .collect::<Vec<_>>()
    };
    let seen = node(&json!({"handle": handle, "line": line, "hands": true}))
        .unwrap()
        .json;
    let hands = seen["hands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|hand| hand["weight"].as_f64().unwrap() > 0.0);
    hands
        .map(|hand| {
            (
                hand["hand"].as_str().unwrap().to_string(),
                numbers(&strategy[hand["hand"].as_str().unwrap()]),
                numbers(&hand["action_ev"]),
            )
        })
        .collect()
}

#[test]
fn the_hands_that_lose_least_fold_whatever_else_is_set() {
    for (board, strong, weak) in [
        ("Tc4cThTdAd", "As8s", "2d2c"),
        ("Ah2c6c5c8h", "AsAc", "KdTh"),
    ] {
        let handle = format!("several-{board}");
        solved(&handle, board);
        let several = mixes(&handle, "bet 75", json!({"frequencies": [0.5, 0.4, 0.1]}));
        let one = mixes(
            &handle,
            "bet 75",
            json!({"frequency": {"action": "fold", "frequency": 0.5}}),
        );
        let open = mixes(&handle, "bet 75", json!({"frequencies": [0.5, null, null]}));
        let fold = |mixes: &[(String, Vec<f64>, Vec<f64>)], name: &str| {
            mixes.iter().find(|hand| hand.0 == name).unwrap().1[0]
        };
        assert!(
            fold(&several, strong) < 1e-6 && fold(&several, weak) > 0.99,
            "{board}: {strong} folds {}, {weak} {}",
            fold(&several, strong),
            fold(&several, weak)
        );
        for ((a, b), c) in several.iter().zip(&one).zip(&open) {
            assert!(
                (a.1[0] - b.1[0]).abs() < 1e-6 && (b.1[0] - c.1[0]).abs() < 1e-9,
                "{board} {}: folds {} among several, {} alone",
                a.0,
                a.1[0],
                b.1[0]
            );
        }
        close(&json!({"handle": handle})).unwrap();
    }
}
