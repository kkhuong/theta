//! The ante, the raised level and the payout model of the postflop forms, drawn in every state of the ante
//! (`web/app/js/payoutform.js`, `amountswitch.js`). Runs `tests/ante_form.mjs` in node; skipped with a notice when node
//! is missing.

use std::path::Path;
use std::process::Command;

#[test]
fn the_forms_draw_in_every_state_of_the_ante() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/ante_form.mjs"))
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
        "ante form checks failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
