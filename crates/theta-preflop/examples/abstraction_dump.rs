//! Prints what `re/harness/run_abstraction.sh` prints, from the Rust port:
//! bucket counts and bucket indices for the cases of a JSON file.
//! `re/harness/compare_abstraction.py` compares the two.
//!
//! usage: cargo run --release -p theta-preflop --example abstraction_dump -- <cases.json>

#[path = "../tests/common/abstraction_dump.rs"]
mod abstraction_dump;

use theta_preflop::abstraction::Registry;
use std::io::Write;

fn main() {
    let path = std::env::args().nth(1).expect("usage: abstraction_dump <cases.json>");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let cases: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    for case in cases.as_array().expect("an array of cases") {
        for line in abstraction_dump::dump_case(case, Registry::global()) {
            writeln!(out, "{line}").unwrap();
        }
        out.flush().unwrap();
    }
}
