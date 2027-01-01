//! Every way a person types an amount, a list of amounts or blinds (`web/app/js/typed.js`). Runs `tests/typed.mjs` in node; skipped with a notice when node is missing.

use std::path::Path;
use std::process::Command;

#[test]
fn what_is_typed_is_read_or_refused_never_guessed() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node").arg(here.join("tests/typed.mjs")).arg(here.join("web/app/js")).output() {
        Ok(o) => assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
        Err(e) => eprintln!("skipped: node is not installed ({e})"),
    }
}
