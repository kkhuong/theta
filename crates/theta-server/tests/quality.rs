//! How good an answer is, in the app's everyday words: `tests/quality.mjs` holds them to what the server says (`theta_runtime::quality`). Skipped with a
//! notice when node is missing.

use std::process::Command;

#[test]
fn the_app_says_how_good_an_answer_is() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/quality.mjs");
    match Command::new("node").arg(script).output() {
        Ok(out) => assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(e) => eprintln!("skipped: node: {e}"),
    }
}
