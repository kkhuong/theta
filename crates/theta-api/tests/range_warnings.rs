//! What the range parser ignored comes back as `range_warnings` with every operation that
//! reads a range (`theta_api::call` gathers them from `theta_preflop::range_warn`).

use serde_json::{json, Value};

fn warned(out: &Value) -> Vec<(String, String)> {
    out["range_warnings"]
        .as_array()
        .map(|list| list.iter().map(|w| (w["range"].as_str().unwrap().to_string(), w["warning"].as_str().unwrap().to_string())).collect())
        .unwrap_or_default()
}

#[test]
fn operations_return_range_warnings() {
    let out = theta_api::call("range", &json!({"range": "AA, KQx"})).unwrap();
    assert_eq!(out.json["combos"], 6.0);
    let w = warned(&out.json);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].0, "AA, KQx");
    assert!(w[0].1.contains("\"KQx\" is not a hand or range"));
    assert!(out.text.contains("warning: range \"AA, KQx\""));

    // A clean range has no such key.
    let out = theta_api::call("range", &json!({"range": "AA, KK"})).unwrap();
    assert!(out.json.get("range_warnings").is_none());

    // Each range of the equity tool, with its text.
    let out = theta_api::call("equity", &json!({"hero": "AA, AA", "villain": "KK, Q"})).unwrap();
    let w = warned(&out.json);
    assert!(w.iter().any(|(r, m)| r == "AA, AA" && m.contains("given twice")), "{w:?}");
    assert!(w.iter().any(|(r, m)| r == "KK, Q" && m.contains("\"Q\" is not a hand")), "{w:?}");

    // Locks and the steps of a calculation.
    let out = theta_api::call(
        "nash",
        &json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "iterations": 20,
                "locks": [{"node": "", "action": 0, "range": "22+, J"}],
                "steps": [{"set_strategy": {"node": "", "ranges": ["AA, AA", null]}},
                          {"lock": {"node": "", "action": 1, "range": "KQx"}}]}),
    )
    .unwrap();
    let ranges: Vec<String> = warned(&out.json).into_iter().map(|(r, _)| r).collect();
    assert_eq!(ranges, ["22+, J", "AA, AA", "KQx"]);

    // A saved range that is added.
    let dir = std::env::temp_dir().join(format!("pie-range-warnings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ranges.json");
    let out = theta_api::call(
        "saved_ranges",
        &json!({"file": file.to_str().unwrap(), "add_name": "odd", "add_range": "QQ+, AKs:2"}),
    )
    .unwrap();
    assert!(warned(&out.json).iter().any(|(_, m)| m.contains("AKs:2")));
    let _ = std::fs::remove_dir_all(&dir);
}
