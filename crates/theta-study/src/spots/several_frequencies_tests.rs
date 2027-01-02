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
fn a_strong_hand_does_not_fold_whatever_else_is_set() {
    for (board, strong, weak) in [
        ("Tc4cThTdAd", "As8s", "2d2c"),
        ("Ah2c6c5c8h", "AsAc", "KdTh"),
    ] {
        let handle = format!("several-{board}");
        solved(&handle, board);
        let several = mixes(&handle, "bet 75", json!({"frequencies": [0.5, 0.4, 0.1]}));
        let fold = |mixes: &[(String, Vec<f64>, Vec<f64>)], name: &str| {
            mixes.iter().find(|hand| hand.0 == name).unwrap().1[0]
        };
        assert!(
            fold(&several, strong) < 1e-6 && fold(&several, weak) > 0.99,
            "{board}: {strong} folds {}, {weak} {}",
            fold(&several, strong),
            fold(&several, weak)
        );
        // By the solve's own EVs no two hands could swap what they do and lose less, whatever the mix: also where a raise is set to nothing.
        for shares in [[0.5, 0.4, 0.1], [0.5, 0.5, 0.0], [0.6, 0.35, 0.05]] {
            let hands = mixes(&handle, "bet 75", json!({"frequencies": shares}));
            let cheapest = |from: usize, to: usize| {
                let who = hands.iter().filter(|(_, mix, worth)| {
                    mix[from] > 1e-3 && worth.iter().all(|x| x.is_finite())
                });
                who.map(|(_, _, worth)| worth[from] - worth[to])
                    .fold(f64::INFINITY, f64::min)
            };
            for (x, y) in [(0, 1), (0, 2), (1, 2)] {
                assert!(
                    cheapest(x, y) + cheapest(y, x) > -0.01,
                    "{board} {shares:?}: actions {x} and {y}, {}",
                    cheapest(x, y) + cheapest(y, x)
                );
            }
        }
        close(&json!({"handle": handle})).unwrap();
    }
}
