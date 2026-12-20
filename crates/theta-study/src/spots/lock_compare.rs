//! Before and after a lock (`postflop_lock`'s `compare`): moved out of spots.rs (the 3,000-line rule) with the exploit
//! ladders, unchanged.

use serde_json::{json, Value};

/// Before and after a lock: game values, and at the node each action's frequency and EV, and
/// each player's EV there.
pub(super) fn compare_nodes(nb: &Value, na: &Value, rb: &Value, ra: &Value) -> Value {
    let d = |x: &Value, y: &Value| match (x.as_f64(), y.as_f64()) {
        (Some(x), Some(y)) => json!(y - x),
        _ => Value::Null,
    };
    let actions: Vec<Value> = na["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(nb["actions"].as_array().into_iter().flatten())
        .map(|(a, b)| {
            json!({"label": a["label"], "frequency": {"before": b["frequency"], "after": a["frequency"], "change": d(&b["frequency"], &a["frequency"])},
                   "ev": {"before": b["ev"], "after": a["ev"], "change": d(&b["ev"], &a["ev"])}})
        })
        .collect();
    json!({
        "game_value": {
            "oop": {"before": rb["game_value"]["oop"], "after": ra["game_value"]["oop"], "change": d(&rb["game_value"]["oop"], &ra["game_value"]["oop"])},
            "ip": {"before": rb["game_value"]["ip"], "after": ra["game_value"]["ip"], "change": d(&rb["game_value"]["ip"], &ra["game_value"]["ip"])},
        },
        "node_ev": {
            "oop": {"before": nb["players"]["oop"]["ev"], "after": na["players"]["oop"]["ev"]},
            "ip": {"before": nb["players"]["ip"]["ev"], "after": na["players"]["ip"]["ev"]},
        },
        "actions": actions,
    })
}
