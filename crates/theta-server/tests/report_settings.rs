//! The flop report's Advanced settings, Best size and Patterns (`web/app/js/reportsettings.js`, `patternsmodel.js`): the
//! data alone (`tests/report_settings.mjs` in node), then what the dialogs send solved by the server on a small spot.
//! Skipped with a notice when node is missing.

use theta_runtime::error::Error;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

fn node(args: &[&str]) -> Option<(String, String, bool)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node").arg(here.join("tests/report_settings.mjs")).arg(here.join("web/app/js")).args(args).output() {
        Ok(o) => Some((String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), o.status.success())),
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

fn cases() -> Option<&'static Value> {
    static CASES: OnceLock<Option<Value>> = OnceLock::new();
    CASES
        .get_or_init(|| {
            // As the app runs (a test process starts in HRC mode).
            theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
            let (out, err, ok) = node(&["--cases"])?;
            assert!(ok, "{err}");
            Some(serde_json::from_str(&out).unwrap())
        })
        .as_ref()
}

fn call(op: &str, args: &Value) -> Result<Value, Error> {
    let mut a = args.clone();
    a["cache"] = json!(false);
    Ok(theta_api::call(op, &a).map(|o| o.json)?)
}

/// What a report says of its flops: OOP's first actions and IP's after a check.
fn mix(r: &Value) -> Value {
    json!(r["flops"].as_array().unwrap().iter().map(|f| json!([f["oop"]["actions"], f["ip"]["actions_after_check"], f["oop"]["ev"]])).collect::<Vec<_>>())
}

#[test]
fn the_settings_send_read_back_and_refuse() {
    if let Some((_, err, ok)) = node(&[]) {
        assert!(ok, "report settings checks failed:\n{err}");
    }
}

#[test]
fn every_report_setting_is_solved_and_counts() {
    let Some(all) = cases() else { return };
    let plain = mix(&call("postflop_report", &all["plain"]).unwrap());
    let deep = mix(&call("postflop_report", &all["deep"]).unwrap());
    let mut nit = Value::Null;
    for c in all["report"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let r = call("postflop_report", &c["args"]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let m = mix(&r);
        match name {
            // The same answer another way.
            "device" | "saved" => assert_eq!(m, plain, "{name}"),
            "villain" => {
                assert_eq!(r["villain_model"]["model"], "nit");
                assert_ne!(m, plain, "{name} changes nothing");
                nit = m;
            }
            // The model's c-bets and stabs may be the same number; who plays it and the trust are not.
            "villainAggressor" => {}
            _ if name.starts_with("villain") => assert_ne!(m, nit, "{name} changes nothing"),
            _ => assert_ne!(m, deep, "{name} changes nothing"),
        }
    }
}

#[test]
fn best_size_and_patterns_take_what_the_dialogs_send() {
    let Some(all) = cases() else { return };
    let best = all["best"].as_array().unwrap();
    let (a, b) = (theta_api::call("postflop_best_size", &best[0]).unwrap().json, theta_api::call("postflop_best_size", &best[1]).unwrap().json);
    assert_eq!(a["sizes"], json!([25.0, 33.0, 50.0, 75.0, 125.0]));
    assert_eq!(b["player"], "ip");
    // With the sizes halfway to the best one's neighbours.
    assert!(b["flops"][0]["sizes"].as_array().unwrap().len() > 2, "{}", b["flops"][0]);
    for p in all["patterns"].as_array().unwrap() {
        let r = call("postflop_patterns", p).unwrap_or_else(|e| panic!("{}: {e}", p["level"]));
        assert_eq!(r["level"], p["level"]);
        assert!(!r["classes"].as_array().unwrap().is_empty());
    }
}
