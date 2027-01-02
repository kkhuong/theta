//! The app's own readers of a csv export take its first line as the columns' names (`tests/csv_readers.mjs`, in node; skipped with a notice without it):
//! nothing may stand over it.

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// The export of a river decision of a saved hand.
fn export(of: Value) -> String {
    let hand = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/subtree_hu_river.hrcz");
    let args = json!({"path": hand.to_string_lossy(), "export": of});
    let answer = theta_api::call("load", &args).unwrap().json;
    assert!(answer["quality"]["text"].is_string(), "{answer}");
    answer["export"]["content"].as_str().unwrap().to_string()
}

#[test]
fn the_app_reads_the_exports() {
    let classes = export(json!({"format": "csv", "action": 1, "detail": "class"}));
    let combos = export(json!({"format": "csv", "action": 1}));
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let node = Command::new("node")
        .arg(here.join("tests/csv_readers.mjs"))
        .arg(here.join("web/app/js"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let Ok(mut node) = node else {
        eprintln!("skipped: node is not installed");
        return;
    };
    let given = json!({"classes": classes, "combos": combos}).to_string();
    let mut stdin = node.stdin.take().unwrap();
    stdin.write_all(given.as_bytes()).unwrap();
    drop(stdin);
    let out = node.wait_with_output().unwrap();
    assert!(out.status.success(), "node failed");
    let read: Value = serde_json::from_slice(&out.stdout).unwrap();
    let copied = read["copied"].as_str().unwrap();
    assert!(copied.starts_with("Hand,All-in,EV\n22,"), "{copied}");
    let hands = read["board"].as_array().unwrap();
    assert_eq!(hands.len(), combos.lines().count() - 1);
    assert!(
        hands.iter().all(|h| h.as_str().unwrap().len() == 4),
        "{hands:?}"
    );
}
