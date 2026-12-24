//! The port's side of `re/harness/run_tools.sh` for the "equity" and "fill"
//! cases: reads the same lines (one JSON object each, see
//! `ToolsHarness.java`) on stdin and prints the same output, which
//! `re/harness/compare_tools.py` compares. Other cases print `{}`.

use std::io::BufRead;

use serde_json::{json, Value};
use theta_preflop::rangetools::{self, RankedFiller};

fn floats(v: &Value) -> [f32; 169] {
    let list = v.as_array().expect("an array");
    assert_eq!(list.len(), 169);
    std::array::from_fn(|i| list[i].as_f64().map_or(f32::NAN, |x| x as f32))
}

fn run(case: &Value) -> Result<Value, String> {
    match case["op"].as_str() {
        Some("equity") => {
            let ranges: Vec<[f32; 169]> = case["ranges"]
                .as_array()
                .unwrap()
                .iter()
                .map(floats)
                .collect();
            let outcomes = match ranges.len() {
                2 => rangetools::two_way(&ranges[0], &ranges[1], theta_preflop::compat::mode())
                    .to_vec(),
                _ => rangetools::three_way(
                    &ranges[0],
                    &ranges[1],
                    &ranges[2],
                    theta_preflop::compat::mode(),
                )?
                .to_vec(),
            };
            let mut out = json!({"outcomes": number_list(&outcomes), "equities": number_list(&rangetools::equities(&outcomes))});
            if let Some(classes) = case["classes"].as_array() {
                let mut per = Vec::new();
                for class in classes {
                    let e = rangetools::class_equity(
                        class.as_u64().unwrap() as usize,
                        &ranges[1],
                        ranges.get(2),
                        theta_preflop::compat::mode(),
                    )?;
                    per.push(e.map_or(Value::Null, |x| json!(x)));
                }
                out["classes"] = Value::Array(per);
            }
            Ok(out)
        }
        Some("fill") => {
            let filler = RankedFiller::new(&floats(&case["values"]));
            let share = case["share"].as_f64().unwrap() as f32;
            let slide = filler.slide(share, &floats(&case["range"]));
            let top = filler
                .top(share, theta_preflop::compat::mode())
                .map_or(json!("ERR"), |r| json!(r.to_vec()));
            Ok(json!({"order": filler.order.to_vec(), "slide": slide.to_vec(), "top": top}))
        }
        _ => Ok(json!({})),
    }
}

/// NaN as Gson writes it with special values allowed.
fn number_list(values: &[f64]) -> Value {
    values
        .iter()
        .map(|x| if x.is_nan() { json!("NaN") } else { json!(x) })
        .collect()
}

fn main() {
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        if line.trim().is_empty() {
            continue;
        }
        let case: Value = serde_json::from_str(&line).expect("a JSON object per line");
        println!(
            "{}",
            run(&case).unwrap_or_else(|message| json!({ "error": message }))
        );
    }
}
