//! What a program that calls `theta` once per question needs: the arguments of one operation.

use std::process::{Command, Output};

fn theta(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_theta")).args(args).output().unwrap()
}

#[test]
fn ops_shows_one_operation_or_one_argument() {
    let text = theta(&["ops", "nash"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("stacks (array of number, required)"), "{text}");
    assert!(text.contains("nash.equity"), "{text}");

    let schema = theta(&["--json", "ops", "nash.equity.bounty"]);
    let schema: serde_json::Value = serde_json::from_slice(&schema.stdout).unwrap();
    assert_eq!(schema["name"], "nash.equity.bounty");
    assert!(schema["schema"].is_object());

    let wrong = theta(&["ops", "nash.equty"]);
    assert_eq!(wrong.status.code(), Some(1));
    assert!(String::from_utf8(wrong.stderr).unwrap().contains("equity"));
}
