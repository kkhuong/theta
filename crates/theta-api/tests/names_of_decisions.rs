//! A decision goes by one name everywhere: its path with or without brackets, and an all-in by what can be called or by the whole stack. Each
//! operation that takes a decision is asked by every name and has to give one answer.

use serde_json::{json, Value};
use theta_api::call;
use theta_runtime::tempdir::TempDir;

/// After R700 the second player's all-in is R900, what the third has; his whole stack is 1,100.
const NAMES: [&str; 4] = ["[R700, R900]", "R700, R900", "[R700, R1100]", "R700,R1100"];

fn with(base: &Value, more: Value) -> Value {
    let mut all = base.clone();
    all.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    all
}

fn hand(engine: &str) -> Value {
    json!({
        "stacks": [700, 1100, 900, 800], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": engine, "threads": 1, "iterations": 20,
        "rng_state": [1, 2, 3, 4],
    })
}

/// The answer without what differs from run to run, or the refusal.
fn answer(operation: &str, args: &Value) -> Result<Value, String> {
    call(operation, args).map(|out| {
        let mut json = out.json;
        for varies in [
            "seconds",
            "elapsed_ms",
            "timing",
            "speed",
            "samples_per_second",
        ] {
            json.as_object_mut().unwrap().remove(varies);
        }
        json
    })
}

/// The one answer to all names; `args` puts a name in its place.
fn same_by_every_name(operation: &str, what: &str, args: impl Fn(&str) -> Value) -> Value {
    let first =
        answer(operation, &args(NAMES[0])).unwrap_or_else(|e| panic!("{operation} {what}: {e}"));
    for name in &NAMES[1..] {
        let other = answer(operation, &args(name))
            .unwrap_or_else(|e| panic!("{operation} {what}, {name}: {e}"));
        assert!(
            other == first,
            "{operation} {what}: {name} gives another answer"
        );
    }
    let wrong = answer(operation, &args("R700, R850"));
    assert!(
        wrong.as_ref().map_or(true, |w| *w != first),
        "{operation} {what}: R850 is no action there"
    );
    first
}

#[test]
fn every_part_of_nash() {
    for engine in ["enumerated", "monte_carlo"] {
        let hand = hand(engine);
        let part = |what: &str, more: &dyn Fn(&str) -> Value| {
            same_by_every_name("nash", &format!("{what} ({engine})"), |name| {
                with(&hand, more(name))
            })
        };
        part(
            "locks",
            &|node| json!({"locks": [{"node": node, "action": 1, "range": "AA,KK"}]}),
        );
        part(
            "nodes.open",
            &|node| json!({"nodes": {"open": [node], "depth": 0}}),
        );
        part(
            "nodes.selected",
            &|node| json!({"nodes": {"selected": node, "depth": 0}}),
        );
        let range = part(
            "export",
            &|node| json!({"export": {"node": node, "format": "csv", "action": 1}}),
        );
        assert!(
            range["export"].is_object() || range["export"].is_string(),
            "{engine}"
        );
    }
    let hand = hand("monte_carlo");
    let part = |what: &str, more: &dyn Fn(&str) -> Value| {
        same_by_every_name("nash", what, |name| with(&hand, more(name)))
    };
    part(
        "frequency_locks",
        &|node| json!({"frequency_locks": [{"node": node, "targets": [0.5, -1]}]}),
    );
    part(
        "solve_branch",
        &|node| json!({"solve_branch": {"node": node, "iterations": 50}}),
    );
    let plot = |node: &str| json!({"plots": [{"type": "hot_cold", "node": node, "action": 1}]});
    same_by_every_name("nash", "plots", |name| {
        with(&self::hand("enumerated"), plot(name))
    });
}

#[test]
fn every_operation_on_a_file() {
    let dir = TempDir::new("names-of-decisions");
    let (whole, viewer) = (dir.file("hand.hrcz"), dir.file("hand.hrcv"));
    call(
        "nash",
        &with(
            &hand("monte_carlo"),
            json!({"save": whole, "save_viewer": viewer}),
        ),
    )
    .unwrap();
    for path in [&whole, &viewer] {
        let export = |node: &str| json!({"node": node, "format": "csv", "action": 1});
        same_by_every_name(
            "load",
            "export",
            |node| json!({"path": path, "export": export(node)}),
        );
        same_by_every_name(
            "bunching",
            "node",
            |node| json!({"path": path, "node": node, "samples": 200}),
        );
        same_by_every_name(
            "json_export",
            "node",
            |node| json!({"path": path, "scope": "through", "node": node}),
        );
        same_by_every_name(
            "json_export",
            "nodes",
            |node| json!({"path": path, "scope": "selected", "nodes": [node]}),
        );
    }
    same_by_every_name(
        "load",
        "lazy export",
        |node| json!({"path": viewer, "lazy": true, "nodes": {"open": [], "depth": 0}, "export": {"node": node, "format": "csv", "action": 1}}),
    );
    same_by_every_name(
        "load",
        "lazy nodes",
        |node| json!({"path": viewer, "lazy": true, "nodes": {"open": [node], "depth": 0}}),
    );
    same_by_every_name(
        "line_stats",
        "node",
        |node| json!({"path": whole, "node": node, "hands": 50, "rng_state": [1, 2, 3, 4]}),
    );
    same_by_every_name(
        "hand_histories",
        "from",
        |node| json!({"path": whole, "from": node, "hands": 5, "rng_state": [1, 2, 3, 4], "first_hand": 1, "tournament": 1, "date": "2026/01/02 03:04:05 UTC"}),
    );
}

/// Two players: the export for Pio finds any node. It has nothing to export after an all-in (no chips are left to bet), and says so by every name.
#[test]
fn the_export_for_pio() {
    let dir = TempDir::new("names-for-pio");
    let path = dir.file("hand.hrcz");
    let hand = json!({"stacks": [1500, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 20});
    call("nash", &with(&hand, json!({"save": path}))).unwrap();
    let refused =
        |node: &str| call("pio_export", &json!({"path": path, "node": node})).unwrap_err();
    for name in ["R900, C800", "[R900, C800]", "[R1500, C800]", "r1200,c800"] {
        assert!(
            refused(name).contains("can not be exported"),
            "{name}: {}",
            refused(name)
        );
    }
    assert!(refused("R850, C750").contains("no node"));
}

/// The first decision of a postflop calculation has a path of its own: another line of the same length is not it.
#[test]
fn the_start_of_a_postflop_calculation_is_part_of_the_name() {
    let calculation = json!({
        "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 50,
        "postflop": {"type": "basic"}, "abstraction": "strict",
        "subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["KsAh, QQ", "AdQd, 99"]},
    });
    let asked = |name: &str| {
        call(
            "nash",
            &with(&calculation, json!({"nodes": {"open": [name], "depth": 0}})),
        )
        .unwrap()
        .json["selection"]
            .clone()
    };
    let root = asked("R1")["root"].as_str().unwrap().to_string();
    assert_eq!(asked(&root)["missing"], json!([]));
    for other in ["R300, C200, X", "R250, C150, R100", "R250, C150", "F, X, X"] {
        assert_eq!(asked(other)["missing"], json!([other]));
    }
}
