//! The preflop spot form's Small blind field is greyed out (disabled, value kept) while "Dead small blind" is ticked
//! (`web/app/js/tourney.js` `sbFieldState`, applied by `spotform.js`), and the postflop form's averaging choice with its
//! label on the result (`postflopform.js`). Runs `tests/spot_form.mjs` in node; skipped with a notice when node is missing.

use std::path::Path;
use std::process::Command;

#[test]
fn small_blind_is_greyed_out_while_dead_small_blind_is_ticked() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/spot_form.mjs"))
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
        "spot form checks failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
