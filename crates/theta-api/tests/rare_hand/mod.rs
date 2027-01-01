//! The satellite of `docs/design/finish_rare_spots_2026-12-29.md`, for the tests of its rare spots: 8 players, all in or fold, four equal seats.

use serde_json::{json, Value};

/// A `nash` call for it with few deals: the common spots are solved, the rare ones have hands no deal has reached. `more` adds to it or changes it.
#[allow(dead_code)] // (Nor does every one solve this hand.)
pub fn hand(more: Value) -> Value {
    with(
        json!({
            "stacks": [4550, 1000, 1250, 367, 927, 163, 1255, 740], "small_blind": 50, "big_blind": 100, "ante": 12.5, "ante_type": "regular",
            "equity": {"model": "icm", "payouts": [250, 250, 250, 250]}, "tree": {"type": "push_fold"}, "engine": "monte_carlo",
            "iterations": 20_000, "seed": 1, "threads": 1, "cache": false, "device": "cpu",
        }),
        more,
    )
}

pub fn with(mut args: Value, more: Value) -> Value {
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    args
}

#[allow(dead_code)] // (Not every test that has this module reads an answer.)
pub fn decisions(answer: &Value) -> impl Iterator<Item = &Value> {
    answer["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "decision")
}
