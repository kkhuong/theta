//! Answers the cases of `re/harness/.../LibHarness.java` with this crate:
//! one JSON object per line on stdin, one per line on stdout. With `--full`
//! exported pages include HRC's template. `re/harness/compare_lib.py` runs
//! this next to HRC.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::{BufRead, Write};

fn main() {
    let full = std::env::args().any(|a| a == "--full");
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("stdin");
        if line.trim().is_empty() {
            continue;
        }
        let case: serde_json::Value = serde_json::from_str(&line).expect("a JSON case");
        writeln!(out, "{}", common::run_case(&case, full)).expect("stdout");
    }
}
