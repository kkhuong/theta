//! The operations around a solved Monte Carlo hand: a postflop calculation
//! created from one of its decisions, viewer saves, sampling below a node,
//! new branches, and the convergence indicator. HRC's side of the fixtures
//! comes from `re/harness` (see `compare_branch.py`).

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// `subtree_hu_river.hrcz` is a postflop calculation saved by HRC. HRC's own
/// classes (`ReachRanges`, `RangeFormatter`, as `PostflopSetupWizard` uses
/// them) computed the ranges that reach its fifth decision, rounded to three
/// decimals; the port must copy exactly those into the new calculation.
#[test]
fn postflop_calculation_from_a_decision() {
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(fixture("subtree_hu_river_reach.json")).unwrap()).unwrap();
    let reach = &expected["input"]["reach"];
    let out = theta_api::call(
        "subtree_from",
        &json!({
            "path": fixture("subtree_hu_river.hrcz"), "node": reach["node"], "board": reach["board"], "round": reach["round"],
            "postflop": {"type": "basic"}, "iterations": 500, "threads": 1, "full": true,
        }),
    )
    .unwrap();
    assert_eq!(out.json["ranges"], expected["reach"]);
    assert_eq!(format!("[{}]", out.json["start"].as_str().unwrap()), expected["reach_start"].as_str().unwrap());
    // The new calculation starts on the river with those ranges and has been sampled.
    assert_eq!(out.json["settings"]["subtree"]["street"], 3);
    assert_eq!(out.json["settings"]["subtree"]["players"]["0"]["range"], expected["reach"][0]);
    assert_eq!(out.json["iterations"], 500);

    // A board that does not continue the file's, and one of the wrong street.
    let bad = |board: &str| {
        theta_api::call(
            "subtree_from",
            &json!({"path": fixture("subtree_hu_river.hrcz"), "node": 4, "board": board, "postflop": {"type": "basic"}, "iterations": 0}),
        )
    };
    assert!(bad("Qh7d2c9s3s").unwrap_err().contains("continue the board"));
    assert!(bad("Qh7d2c").unwrap_err().contains("5 cards"));
}

/// A viewer save written by HRC: shown, not solved.
#[test]
fn viewer_save() {
    let path = fixture("mc_hu_postflop_viewer.hrcv");
    let out = theta_api::call("load", &json!({"path": path})).unwrap();
    assert_eq!(out.json["viewer"], true);
    let nodes = out.json["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 53);
    assert_eq!(nodes.iter().filter(|n| n["cut"] == true).count(), 15);
    // The preflop decisions have ranges, the flop's only their actions.
    assert!(nodes[0]["actions"][0]["range"].is_string());
    assert!(nodes.iter().any(|n| n["street"] == 1 && n["actions"][0].get("frequency").is_none()));
    assert!(theta_api::call("load", &json!({"path": path, "iterations": 10})).unwrap_err().contains("viewer save"));
    // A postflop calculation can start at the first decision of the flop, as in HRC's viewer; the
    // ranges of a later one would need the flop's strategies (`tests/viewer.rs` compares with HRC).
    let from = |node: usize| json!({"path": path, "node": node, "board": "As9c7h", "postflop": {"type": "basic"}, "iterations": 0, "threads": 1});
    assert_eq!(theta_api::call("subtree_from", &from(2)).unwrap().json["start"], "C50, X");
    assert!(theta_api::call("subtree_from", &from(3)).unwrap_err().contains("no strategies"));
    // One node through the index.
    let raw = theta_api::call("load", &json!({"path": path, "raw": true})).unwrap();
    let one = theta_api::call("load", &json!({"path": path, "node": 3})).unwrap();
    for (key, value) in raw.json["nodes"][3].as_object().unwrap() {
        assert_eq!(&one.json[key], value, "{key}");
    }
}

/// The options of `nash`: a new branch, sampling below a node, a target for
/// the indicator, a viewer save. (That they do what HRC does is checked in
/// `theta-preflop/tests/mc_fixtures.rs`.)
#[test]
fn branch_options() {
    let dir = TempDir::new("branch");
    let viewer = dir.join("hand.hrcv");
    let hand = json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "tree": {
            "type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0],
            "allow_sb_complete": true,
        },
    });
    let with = |more: Value| {
        let mut args = hand.clone();
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call("nash", &args)
    };
    let plain = with(json!({"iterations": 2000})).unwrap();
    let count = plain.json["nodes"].as_array().unwrap().len();

    // A 3.5 bb open next to the 2.5 bb one, with the hand's own rules below it.
    let out = with(json!({"iterations": 2000, "add_branch": {"node": 0, "action": "R350", "iterations": 2000}})).unwrap();
    let nodes = out.json["nodes"].as_array().unwrap();
    assert!(nodes.len() > count);
    let root: Vec<&str> = nodes[0]["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap()).collect();
    assert!(root.contains(&"R250") && root.contains(&"R350"), "{root:?}");
    assert_eq!(nodes[0]["visits"], 4000, "the decision goes on");
    // Replacing what is below the existing open by a push-or-fold tree: the big blind can no longer call.
    let actions_after_open = |out: &theta_api::Output| -> Vec<String> {
        let node = out.json["nodes"].as_array().unwrap().iter().find(|n| n["path"] == "[R250]").unwrap().clone();
        node["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(actions_after_open(&plain), ["F", "C150", "R2000"]);
    let out = with(json!({"iterations": 500, "add_branch": {"node": 0, "action": "R250", "tree": {"type": "push_fold"}}})).unwrap();
    assert_eq!(actions_after_open(&out), ["F", "R2000"]);
    for (part, list) in [("tree", json!(["push_fold"])), ("postflop", json!(["off"]))] {
        let mut branch = json!({"node": 0, "action": "R250"});
        branch[part] = list;
        assert!(with(json!({"iterations": 10, "add_branch": branch})).unwrap_err().contains("an object with names is needed"), "{part}");
    }
    assert!(with(json!({"iterations": 10, "add_branch": {"node": 0, "action": "X"}})).unwrap_err().contains("cannot check"));

    // Sampling below the big blind's decision after a limp touches nothing above it.
    let more = json!({"iterations": 2000, "solve_branch": {"node": "C50", "iterations": 3000}, "save_viewer": viewer.to_str().unwrap()});
    let out = with(more).unwrap();
    let nodes = out.json["nodes"].as_array().unwrap();
    // (How good the whole hand is changes with what was solved below.)
    let play = |node: &Value| {
        let mut node = node.clone();
        node.as_object_mut().unwrap().remove("quality");
        node
    };
    assert_eq!(play(&nodes[0]), play(&plain.json["nodes"][0]));
    let below = nodes.iter().find(|n| n["path"] == "[C50]").unwrap();
    let before = plain.json["nodes"].as_array().unwrap().iter().find(|n| n["path"] == "[C50]").unwrap();
    // Not every deal updates the node: the small blind's turn does not, and pruned sampling skips some.
    let added = below["visits"].as_u64().unwrap() - before["visits"].as_u64().unwrap();
    assert!((1000..=3000).contains(&added), "{added}");
    assert_eq!(out.json["ev"], plain.json["ev"], "the sampled equities are those of the run over the whole tree");
    assert!(with(json!({"iterations": 10, "solve_branch": {"node": 0, "iterations": 10}})).unwrap_err().contains("root"));
    assert_eq!(theta_api::call("load", &json!({"path": viewer.to_str().unwrap()})).unwrap().json["viewer"], true);

    // A target that is reached at once, and one that never is.
    let out = with(json!({"iterations": 50000, "target_ci": 1.0e9, "ci_interval": 1000})).unwrap();
    assert_eq!(out.json["iterations"], 1000);
    assert!(out.json["ci"].as_f64().unwrap() > 0.0 && out.text.lines().any(|l| l.starts_with("CI: ")));
    let out = with(json!({"iterations": 3000, "target_ci": 1.0e-9, "ci_interval": 1000})).unwrap();
    assert_eq!(out.json["iterations"], 3000);
    assert!(with(json!({"iterations": 10, "target_ci": 0.0})).is_err());
    assert!(with(json!({"engine": "enumerated", "target_ci": 5.0})).is_err());
}

/// A viewer save keeps the records of its first street, so `load` shows there what it shows of
/// the complete save: per-hand EVs, reach, lock markers, the display unit, and the range export.
/// (That this is what HRC's viewer shows is checked by `re/harness/compare_viewer.py`.)
#[test]
fn viewer_save_views() {
    let dir = TempDir::new("viewer-views");
    let (whole, viewer) = (dir.join("hand.hrcz"), dir.join("hand.hrcv"));
    let (whole, viewer) = (whole.to_str().unwrap(), viewer.to_str().unwrap());
    let hand = json!({
        "stacks": [1500, 2500, 1800], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "iterations": 4000, "seed": 3, "equity": {"model": "icm", "payouts": [50, 30, 20]},
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb"], "allowed_flats_per_raise": [1, 1]},
        "locks": [{"node": 0, "action": 1, "range": "22+, A2s+"}],
        "save": whole, "save_viewer": viewer,
    });
    theta_api::call("nash", &hand).unwrap();
    for display in ["table_equity", "regular_prizes"] {
        let view = |path: &str| theta_api::call("load", &json!({"path": path, "detail": ["evs", "reach", "locks"], "display": display})).unwrap().json;
        let (a, b) = (view(whole), view(viewer));
        assert_eq!(a["unit"], b["unit"]);
        assert_eq!(a["stack_info"], b["stack_info"]);
        assert_eq!(a["start_equity"], b["start_equity"]);
        let (a, b) = (a["nodes"].as_array().unwrap(), b["nodes"].as_array().unwrap());
        assert_eq!(a.len(), b.len());
        assert_eq!(b[0]["actions"][1]["locked"], true);
        for (x, y) in a.iter().zip(b) {
            assert_eq!(x["path"], y["path"]);
            assert_eq!(x["reach"], y["reach"], "{}", x["path"]);
            for (p, q) in x["actions"].as_array().unwrap().iter().zip(y["actions"].as_array().unwrap()) {
                for key in ["ev", "ev_vs_best", "locked", "combos", "range_reached", "frequency_reached", "range_text"] {
                    assert_eq!(p[key], q[key], "{} {key}", x["path"]);
                    assert!(!p[key].is_null(), "{key}");
                }
            }
        }
        for format in ["html", "csv"] {
            let export = json!({"format": format, "node": "1", "action": 1, "display": display, "title": "t"});
            // (How good the numbers are is on a line of its own over a page: a viewer save has too little of the hand to measure it.)
            let of = |path: &str| {
                let mut out = theta_api::call("load", &json!({"path": path, "export": export})).unwrap().json["export"].clone();
                let content = out["content"].as_str().unwrap();
                let table: Vec<&str> = content.lines().filter(|l| !l.contains("quality: ")).collect();
                assert_eq!(table.len() + usize::from(format == "html"), content.lines().count());
                out["content"] = json!(table.join("\n"));
                out
            };
            assert_eq!(of(whole), of(viewer), "{format}");
        }
    }
    // Read-only, as HRC's viewer.
    let steps = json!({"path": viewer, "steps": [{"reset": "sums"}]});
    assert!(theta_api::call("load", &steps).unwrap_err().contains("viewer save"));
}

/// An all-in may be named by the whole stack, as programs and files from before 2027-01-01 do, or by what can be called: one action.
#[test]
fn an_all_in_by_its_old_name() {
    let call = |engine: &str, more: Value| {
        let mut args = json!({"stacks": [700, 1100, 900, 800], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": engine, "threads": 1, "iterations": 200, "detail": ["locks"]});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call("nash", &args)
    };
    let lock = |name: &str| json!({"locks": [{"node": "R700", "action": name, "range": "AA,KK"}]});
    for engine in ["enumerated", "monte_carlo"] {
        let (new, old) = (call(engine, lock("R900")).unwrap(), call(engine, lock("R1100")).unwrap());
        assert_eq!(new.json["nodes"], old.json["nodes"], "{engine}");
        assert_ne!(new.json["nodes"], call(engine, json!({})).unwrap().json["nodes"], "{engine}: the lock does something");
        assert!(call(engine, lock("R850")).unwrap_err().contains("no action \"R850\""), "{engine}");
        let shown = |name: &str| call(engine, json!({"nodes": {"open": [format!("R700, {name}")], "depth": 0}})).unwrap().json["nodes"].clone();
        assert_eq!(shown("R900"), shown("R1100"), "{engine}");
        assert_eq!((shown("R900").as_array().unwrap().len(), shown("R850").as_array().unwrap().len()), (2, 1), "{engine}");
    }
}
