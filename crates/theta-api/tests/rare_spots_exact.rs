//! Whether rare spots are solved, by the engine that counts every deal (`results/rare_spots_2026-12-31`, "Together"; the whole measurement
//! is `tools/judge.mjs` there). The visits of a spot, and its own numbers, look just as good when a spot learnt alone and the player before it
//! loses 5 big blinds a hand to what it learnt: only the exact engine shows it.

use serde_json::{json, Value};
use theta_preflop::hands::class_weight;
use theta_preflop::realize::class_names;

mod rare_hand;
use rare_hand::{decisions, with};

/// Three players, ChipEV, with raises: BTN's answer to a re-raise depends on how the other answers an all-in.
fn table(more: Value) -> Value {
    let hand = json!({
        "stacks": [2500, 2000, 1800], "small_blind": 50, "big_blind": 100, "ante": 12.5, "ante_type": "regular", "equity": {"model": "chip_ev"},
        "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "2.5x", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0]},
        "cache": false, "device": "cpu", "full": true,
    });
    with(hand, more)
}

fn nash(args: Value) -> Value {
    theta_api::call("nash", &args).unwrap().json
}

/// How often each hand takes each action; a hand without a strategy takes them equally often.
fn played(decision: &Value) -> Vec<Vec<f64>> {
    let actions = decision["actions"].as_array().unwrap();
    let even = 1.0 / actions.len() as f64;
    actions
        .iter()
        .map(|a| {
            a["strategy"]
                .as_array()
                .unwrap()
                .iter()
                .map(|share| share.as_f64().unwrap_or(even))
                .collect()
        })
        .collect()
}

/// The range that takes an action so often, as a lock has it. ("AA:0": nobody.)
fn range(shares: &[f64]) -> String {
    let names = class_names();
    let hands: Vec<String> = shares
        .iter()
        .enumerate()
        .filter(|(_, &share)| share > 0.0)
        .map(|(hand, share)| format!("{}:{share:.15}", names[hand]))
        .collect();
    if hands.is_empty() {
        "AA:0".into()
    } else {
        hands.join(",")
    }
}

/// What the player to act at each rare decision of a sampled answer loses a hand, in big blinds, against the best play while everybody plays as the
/// answer says: the mean over the decisions.
fn rare_spots_lose(answer: &Value) -> f64 {
    let locks: Vec<Value> = decisions(answer)
        .flat_map(|d| {
            let node = d["path"].as_str().unwrap().trim_matches(['[', ']']).to_string();
            played(d).into_iter().enumerate().map(move |(action, shares)| json!({"node": node, "action": action, "range": range(&shares)}))
        })
        .collect();
    let exact = nash(table(
        json!({"engine": "enumerated", "bunching": "none", "detail": ["evs", "reach"], "iterations": 1, "locks": locks}),
    ));
    let losses: Vec<f64> = decisions(answer)
        .filter(|d| !d["mark"].is_null())
        .map(|d| {
            let (shares, truth) = (
                played(d),
                decisions(&exact).find(|e| e["path"] == d["path"]).unwrap(),
            );
            let evs: Vec<&Value> = truth["actions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| &a["ev"])
                .collect();
            let (mut lost, mut hands) = (0.0, 0.0);
            for hand in 0..169 {
                let weight = f64::from(class_weight(hand)) * truth["reach"][hand].as_f64().unwrap();
                let ev = |action: usize| evs[action][hand].as_f64().unwrap_or(0.0);
                let best = (0..evs.len()).map(ev).fold(f64::NEG_INFINITY, f64::max);
                lost += weight
                    * (best
                        - (0..evs.len())
                            .map(|action| shares[action][hand] * ev(action))
                            .sum::<f64>());
                hands += weight;
            }
            lost / hands / 100.0
        })
        .collect();
    assert!(losses.len() > 10, "{} rare spots", losses.len());
    losses.iter().sum::<f64>() / losses.len() as f64
}

/// One seed of `judge.mjs`. Before decisions learnt together (2027-01-01) the pass left 0.11 to 0.13 big blinds a spot, by seed; since then 0.035 to 0.04.
#[test]
fn after_the_pass_rare_spots_are_solved_by_the_exact_engine_too() {
    let passed = nash(table(
        json!({"engine": "monte_carlo", "iterations": 1_000_000, "seed": 1, "threads": 1, "rare_spots": "all"}),
    ));
    let lost = rare_spots_lose(&passed);
    assert!(
        lost < 0.06,
        "the rare spots lose {lost:.3} big blinds a hand on average"
    );
}
