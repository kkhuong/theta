//! FGS in the Postflop form (`web/app/js/postflopform.js`): who sits where, from a preflop line, a saved spot and the
//! form's positions to the request it sends. Runs `tests/postflop_form.mjs` in node; skipped with a notice when node is
//! missing.

use std::path::Path;
use std::process::Command;

#[test]
fn fgs_goes_through_the_form_with_its_seating() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/postflop_form.mjs"))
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
        "postflop form checks failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
