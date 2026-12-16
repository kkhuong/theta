//! Replays HRC's answers for card abstractions, recorded by
//! `re/harness/compare_abstraction.py --save`: bucket counts, the bucket of
//! each player on sampled deals and digests of per-combo tables. Every
//! integer must match.

#[path = "common/abstraction_dump.rs"]
mod abstraction_dump;

use theta_preflop::abstraction::Registry;
use serde_json::Value;

/// Compares one fixture file; `needs_data` marks files whose cases use the
/// precomputed abstractions, which are skipped when the files are absent.
fn check(name: &str, needs_data: bool) {
    let registry = Registry::global();
    if needs_data && registry.is_empty() {
        eprintln!("no abstraction files (see the README, \"Card abstractions\"); skipping {name}");
        return;
    }
    let path = format!("{}/../../fixtures/abstraction/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap();
    let mut expected = fixture["expected"].as_array().unwrap().iter().map(|l| l.as_str().unwrap());
    let mut compared = 0;
    for case in fixture["cases"].as_array().unwrap() {
        for line in abstraction_dump::dump_case(case, registry) {
            assert_eq!(Some(line.as_str()), expected.next(), "{name}: case {}", case["name"]);
            compared += 1;
        }
    }
    assert_eq!(expected.next(), None, "{name}: HRC printed more lines");
    assert!(compared > 0);
}

#[test]
fn subtree_from_the_flop() {
    check("subtree1", false);
}

#[test]
fn subtree_from_the_turn() {
    check("subtree2", false);
}

#[test]
fn subtree_from_the_river() {
    check("subtree3", false);
}

#[test]
fn rejected_configurations() {
    // `err_unknown_id` and the others fail the same way without the files.
    check("errors", false);
}

#[test]
fn precomputed() {
    check("precomputed", true);
}

#[test]
fn subtree_with_ir_abstractions() {
    check("subtree_ir", true);
}
