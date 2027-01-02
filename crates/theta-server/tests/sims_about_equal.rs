//! The preflop Sims screen says of a hand that its two best actions are about equal: a real answer through the page's own screen
//! (`tests/sims_about_equal.mjs`), not only through its model. Skipped with a notice when node is missing.

use serde_json::json;
use std::process::Command;

#[test]
fn the_preflop_screen_says_which_hands_have_two_equal_actions() {
    let args = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "tree": {"type": "push_fold"}});
    let mut asked = args.clone();
    // (Few enough that some EVs are still nearer than the solve can tell, and enough that others are not.)
    asked["iterations"] = json!(20);
    asked["detail"] = json!(["evs", "reach", "locks", "eq", "table"]);
    asked["nodes"] = json!({"open": ["[]"], "depth": 1});
    let result = theta_api::call("nash", &asked)
        .expect("a small hand is solved")
        .json;

    let dir = theta_runtime::tempdir::TempDir::new("sims-about-equal");
    let file = dir.join("case.json");
    std::fs::write(&file, json!({"args": args, "result": result}).to_string()).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/sims_about_equal.mjs");
    match Command::new("node").arg(script).arg(&file).output() {
        Ok(out) => assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(e) => eprintln!("skipped: node: {e}"),
    }
}
