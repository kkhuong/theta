//! The ante, the raised level and the payout model of the postflop forms, drawn in every state of the ante
//! (`web/app/js/payoutform.js`, `amountswitch.js`). Runs `tests/ante_form.mjs` in node; skipped with a notice when node
//! is missing, but not in public CI: its runners have it, and every node test here would be skipped with this one.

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
            // (Its FreeBSD machine has none.)
            assert!(
                std::env::var_os("GITHUB_ACTIONS").is_none() || cfg!(target_os = "freebsd"),
                "node is not installed: {e}"
            );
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
