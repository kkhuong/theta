//! What the app shows while a feature is paused (`web/app/js/paused.js`), and that turning its switch back brings all of it
//! back. Runs `tests/paused_features.mjs` in node, once for each state; skipped with a notice when node is missing
//! (`tests/ante_form.rs` fails for that in public CI).

use std::path::Path;
use std::process::Command;

fn check(state: &str) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("node")
        .arg(here.join("tests/paused_features.mjs"))
        .arg(here.join("web/app/js"))
        .arg(state)
        .output();
    match out {
        Ok(out) => assert!(
            out.status.success(),
            "with the features {state}:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(why) => eprintln!("skipped: node is not installed ({why})"),
    }
}

#[test]
fn a_paused_feature_is_nowhere_on_offer() {
    check("paused");
}

#[test]
fn its_switch_brings_all_of_it_back() {
    check("back");
}
