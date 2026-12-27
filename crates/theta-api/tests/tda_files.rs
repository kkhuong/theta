//! Files with raises made by HRC's rule for short all-ins, which HRC writes and theta's own mode (the TDA rules) does not offer: they
//! open, go on and give the EVs they have, and a line somebody played is solved with the pot it made. Blinds 0.5/1, no ante, chip EV.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// The modes belong to the process, so this is one test.
#[test]
fn what_hrcs_rule_made_still_opens() {
    let script = |until: u8, first: &str, later: &str| {
        format!(
            "function getSizingsPreflop(ctx) {{ return ctx.getBetCount() < {until} ? {first} : {later}; }} function canFlatCallPreflop(ctx) {{ return true; }}
             function hasNextStreetBetting(ctx) {{ return false; }} function getSizingsPostflop(ctx) {{ return []; }}"
        )
    };
    let dir = theta_runtime::tempdir::TempDir::new("tda-files");
    // BTN re-raises against 0.7bb; and the least raise over an all-in of 1.5bb, to 2bb.
    for (name, stacks, tree, raise) in [
        ("reopened", json!([50, 2.5, 50, 3.2, 50]), script(2, "ctx.sizingsPreflop('2bb, all-in')", "ctx.sizingsPreflop('all-in')"), "R2, R2.5, C2.5, R3.2, F, C1.2, R50"),
        ("least", json!([1.5, 50, 50, 50]), script(3, "[ctx.sizingMinimum(), ctx.sizingAllIn()]", "[ctx.sizingAllIn()]"), "R1.5, F, F, C0.5, R2"),
    ] {
        let hand = json!({"stacks": stacks, "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 3000, "seed": 1, "threads": 1, "max_active": 4,
            "tree": {"type": "script", "source": tree}});
        let lines = || {
            let out = call("tree_preview", json!({"nash": hand, "lines": true}));
            out["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        for ext in ["hrcz", "theta"] {
            let file = dir.file(&format!("{name}.{ext}"));
            compat::set(Compat::Hrc);
            let mut solve = hand.clone();
            solve["save"] = json!(file);
            let solved = call("nash", solve);
            let hrc = lines();
            compat::set(Compat::Fixed);
            if name == "reopened" {
                let has = |all: &[String]| all.iter().any(|l| l.starts_with(&format!("[{raise}]|")));
                assert!(has(&hrc) && !has(&lines()), "{name}: the tree does not meet the rule");
            } else {
                assert_ne!(hrc, lines(), "{name}: the tree does not meet the rule");
            }
            let back = call("load", json!({"path": file}));
            for (a, b) in back["ev"].as_array().unwrap().iter().zip(solved["ev"].as_array().unwrap()) {
                assert!((a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-6, "{name}.{ext}: {} for {}", back["ev"], solved["ev"]);
            }
            call("load", json!({"path": file, "iterations": 500, "seed": 2, "threads": 1}));
            call("line_stats", json!({"path": file, "node": "", "hands": 200, "seed": 1, "threads": 1}));
        }
    }
    // The other way round: the TDA's least raise over 2 / 2.5 / 3.2bb (to 4.2bb; HRC's is to 4.4bb), saved in theta's own mode and opened in
    // HRC mode.
    let source = "function getSizingsPreflop(ctx) { return ctx.getBetCount() < 2 ? ctx.sizingsPreflop('2bb, all-in') : ctx.getBetCount() == 4 ?
        [ctx.sizingMinimum(), ctx.sizingAllIn()] : [ctx.sizingAllIn()]; } function canFlatCallPreflop(ctx) { return true; }
        function hasNextStreetBetting(ctx) { return false; } function getSizingsPostflop(ctx) { return []; }";
    let file = dir.file("own.theta");
    let solved = call("nash", json!({"stacks": [50, 2.5, 50, 3.2, 50], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 1000, "seed": 1, "threads": 1,
        "max_active": 4, "tree": {"type": "script", "source": source}, "save": file}));
    compat::set(Compat::Hrc);
    assert_eq!(call("load", json!({"path": file}))["ev"], solved["ev"]);
    compat::set(Compat::Fixed);
    // A flop after such a line: the pot is the one played.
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
