//! Files with raises made by HRC's rule for short all-ins, which HRC writes and Theta (the TDA rules) does not offer: they open, go on and
//! give the EVs they have; and a line somebody played is solved with the pot it made. Blinds 0.5/1, no ante, chip EV.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

#[test]
fn what_hrcs_rule_made_still_opens() {
    let dir = theta_runtime::tempdir::TempDir::new("tda-files");
    // (The sizings up to the bet count `until`, and later. A raise against 0.7bb more; the least raise over an all-in of 1.5bb, to 2bb.)
    for (name, stacks, until, first, later, raise, evs) in [
        ("reopened", json!([50, 2.5, 50, 3.2]), 2, "ctx.sizingsPreflop('2bb')", "ctx.sizingsPreflop('all-in')", "[R2, R2.5, C2, R3.2, C1.2, R50]", vec![48.82466666666666, 2.6216666666666666, 51.12383333333335, 3.1298333333333446]),
        ("least", json!([1.5, 50, 50]), 3, "[ctx.sizingMinimum(), ctx.sizingAllIn()]", "[ctx.sizingAllIn()]", "[R1.5, C1, R2]", vec![1.8216666666666668, 50.78333333333333, 48.895]),
    ] {
        let source = format!(
            "function getSizingsPreflop(ctx) {{ return ctx.getBetCount() < {until} ? {first} : {later}; }} function canFlatCallPreflop(ctx) {{ return ctx.getBetCount() > 1; }}
             function hasNextStreetBetting(ctx) {{ return false; }} function getSizingsPostflop(ctx) {{ return []; }}"
        );
        let hand = json!({"stacks": stacks, "big_blind": 1, "small_blind": 0.5, "ante": 0, "max_active": 4, "tree": {"type": "script", "source": source}});
        let lines = call("tree_preview", json!({"nash": hand, "lines": true}))["lines"].to_string();
        assert!(lines.contains(raise.rsplit_once(", ").unwrap().0) && !lines.contains(&format!("{raise}|")), "{name}: Theta offers that raise too");

        // (Written by HRC's rules, 300 iterations.)
        let hrcs = format!("{}/tests/data/hrc_rules/{name}.hrcz", env!("CARGO_MANIFEST_DIR"));
        let again = dir.file(&format!("{name}.theta"));
        call("convert", json!({"input": hrcs, "output": again}));
        for file in [hrcs, again] {
            let back = call("load", json!({"path": file, "full": true}));
            assert!(back["nodes"].as_array().unwrap().iter().any(|n| n["path"] == raise), "{file}");
            for (a, b) in back["ev"].as_array().unwrap().iter().zip(&evs) {
                assert!((a.as_f64().unwrap() - b).abs() < 1e-6, "{file}: {} for {evs:?}", back["ev"]);
            }
            call("load", json!({"path": file, "iterations": 500, "seed": 2, "threads": 1}));
            call("line_stats", json!({"path": file, "node": "", "hands": 200, "seed": 1, "threads": 1}));
        }
    }
}

#[test]
fn a_flop_after_a_short_all_in_has_the_pot_that_was_played() {
    for (stacks, line, path) in [
        (json!([50, 2.5, 50, 3.2, 50]), "R2, R2.5, C, R3.2, F, C, R8, C", "[R2, R2.5, C2.5, R3.2, F, C1.2, R8, C4.8]"),
        (json!([1.5, 50, 50, 50]), "R1.5, R2, F, C", "[R1.5, R2, F, C1]"),
    ] {
        let ranges = vec!["22+,A2+"; stacks.as_array().unwrap().len()];
        let out = call("nash", json!({"stacks": stacks, "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 200, "seed": 1, "threads": 1,
            "subtree": {"board": "Ks8d4c", "start": line, "ranges": ranges}, "postflop": {"type": "basic"}, "nodes": {"depth": 0}}));
        assert!(out["nodes"][0]["path"].as_str().unwrap().starts_with(path.trim_end_matches(']')), "{line}: {}", out["nodes"][0]["path"]);
    }
}
