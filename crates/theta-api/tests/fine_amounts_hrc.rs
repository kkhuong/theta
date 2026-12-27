//! HRC mode keeps hundredths of a chip, as HRC does: an ante of 0.125 is played as 0.13, with a warning
//! (`results/fine_amounts_2026-12-24`). A file of its own: the mode is the process's.

use serde_json::{json, Value};

#[test]
fn hrc_mode_rounds_as_hrc_does() {
    std::env::set_var("THETA_COMPAT", "hrc");
    let solve = |ante: f64| -> Value {
        let hand = json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": ante, "ante_type": "regular", "iterations": 10, "full": true, "cache": false,
            "tree": {"type": "general", "sizes_open_bu": "2.125bb"}});
        theta_api::call("nash", &hand).unwrap().json
    };
    let (given, rounded) = (solve(0.125), solve(0.13));
    assert_eq!(given["nodes"], rounded["nodes"]);
    assert_eq!(given["ev"], rounded["ev"]);
    assert!(given["nodes"].to_string().contains("R2.13"), "sizes too");
    let message = given["warnings"][0]["message"].as_str().unwrap();
    assert!(message.starts_with("ante: 0.125 was played as 0.13. HRC mode"), "{message}");
    assert_eq!(rounded["warnings"], Value::Null);
}
