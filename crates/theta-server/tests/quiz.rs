//! The quiz from hand to hand with the keys alone (`web/app/js/trainer.js`; `tests/quiz.mjs` in node). Skipped with a notice when node is missing.

use std::path::Path;
use std::process::Command;

#[test]
fn the_keys_work_from_hand_to_hand() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node")
        .arg(here.join("tests/quiz.mjs"))
        .arg(here.join("web/app/js"))
        .output()
    {
        Ok(ran) => assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        ),
        Err(why) => eprintln!("skipped: node is not installed ({why})"),
    }
}
