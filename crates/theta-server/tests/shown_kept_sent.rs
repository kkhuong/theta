//! What a setting of the Postflop or the 3-way page shows is what is kept and what is sent: every one, each choice, at three big
//! blinds. Runs `tests/shown_kept_sent.mjs` in node; skipped with a notice when node is missing.

use std::path::Path;
use std::process::Command;

#[test]
fn every_setting_is_shown_kept_and_sent_as_one() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/shown_kept_sent.mjs"))
        .arg(here.join("web/app/js"))
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "a setting is shown, kept or sent as another value:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
