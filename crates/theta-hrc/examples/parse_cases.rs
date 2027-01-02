//! The port's side of `re/harness/compare_parse.py`: reads cases (one JSON
//! object per line) on stdin and prints what the port's parsers make of them,
//! in the form `ExportHarness.java` prints HRC's answers.
//!
//!   {"op":"comborange","text":".."} -> {"range":[[combo, weight],..]} (weights not 0), {"range":null} or {"error":".."}
//!   {"op":"board","text":".."}      -> {"boards":["0","..",..]} (cumulative card sets) or {"boards":null}

use std::io::BufRead;

use serde_json::{json, Value};
use theta_preflop::range::parse_combo_range_checked;

fn run(case: &Value) -> Value {
    let text = case["text"].as_str().unwrap_or("");
    match case["op"].as_str() {
        Some("comborange") => match parse_combo_range_checked(text) {
            Err(error) => json!({ "error": error.to_string() }),
            Ok(None) => json!({ "range": null }),
            Ok(Some(range)) => {
                let listed: Vec<Value> = range
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| **w != 0.0)
                    .map(|(i, w)| json!([i, w]))
                    .collect();
                json!({ "range": listed })
            }
        },
        Some("board") => match theta_hrc::settings::board_of_file(text) {
            None => json!({ "boards": null }),
            Some(board) => {
                json!({ "boards": board.streets.iter().map(|b| b.to_string()).collect::<Vec<_>>() })
            }
        },
        _ => json!({}),
    }
}

fn main() {
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        if line.trim().is_empty() {
            continue;
        }
        let case: Value = serde_json::from_str(&line).expect("a JSON object per line");
        println!("{}", run(&case));
    }
}
