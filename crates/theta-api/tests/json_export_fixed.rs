//! "Export to JSON" with HRC's bugs fixed (`compat::Fixed`), next to what HRC mode writes for
//! the same hand. The tests take turns ([`mode`]) because the setting is process-wide.

use theta_runtime::tempdir::TempDir;
use theta_preflop::compat::{self, Compat};
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard};

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn temp(dir: &TempDir, name: &str) -> String {
    dir.file(&format!("{name}.hrcz"))
}

fn export(m: Compat, args: Value) -> Result<serde_json::Map<String, Value>, String> {
    let _guard = mode(m);
    theta_api::call("json_export", &args).map(|out| out.json["files"].as_object().unwrap().clone())
}

/// A three-handed ICM hand with a fourth prize nobody at the table can win (so percent of the
/// table's equity and of the regular prizes differ), sampled so briefly that some hand classes
/// never get to the decisions deep in the tree.
fn short_icm_hand(dir: &TempDir, name: &str) -> String {
    let path = temp(dir, name);
    let hand = json!({
        "engine": "monte_carlo", "threads": 1, "stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50,
        "ante": 10, "ante_type": "regular", "equity": {"model": "icm", "payouts": [40, 30, 20, 10]}, "iterations": 3000,
        "rng_state": [1, 2, 3, 4], "save": path,
    });
    let _guard = mode(Compat::Fixed);
    theta_api::call("nash", &hand).unwrap();
    path
}

#[test]
fn hands_never_dealt_have_no_ev() {
    let dir = TempDir::new("json-fixed");
    let path = short_icm_hand(&dir, "never_dealt");
    let args = json!({"path": path, "threshold": 0});
    let fixed = export(Compat::Fixed, args.clone()).unwrap();
    let hrc = export(Compat::Hrc, args).unwrap();
    let (mut nulls, mut checked) = (0, 0);
    for (name, text) in &fixed {
        if !name.starts_with("nodes/") {
            continue;
        }
        let ours: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
        let theirs: Value = serde_json::from_str(hrc[name].as_str().unwrap()).unwrap();
        for (class, h) in ours["hands"].as_object().unwrap() {
            let evs = h["evs"].as_array().unwrap();
            let old = theirs["hands"][class]["evs"].as_array().unwrap();
            for (e, o) in evs.iter().zip(old) {
                if e.is_null() {
                    // HRC: `Math.round(NaN)`, written as 0 like an EV that is really 0.
                    assert_eq!(o.as_f64(), Some(0.0), "{name} {class}");
                    nulls += 1;
                } else {
                    assert_eq!(e, o, "{name} {class}");
                    checked += 1;
                }
            }
        }
    }
    assert!(nulls > 0 && checked > 0, "{nulls} nulls, {checked} EVs");
}

#[test]
fn evs_in_the_display_asked_for() {
    let dir = TempDir::new("json-fixed");
    let path = short_icm_hand(&dir, "display");
    let doc = |files: &serde_json::Map<String, Value>, name: &str| -> Value {
        serde_json::from_str(files[name].as_str().unwrap()).unwrap()
    };
    let table = export(Compat::Fixed, json!({"path": path, "display": "table_equity"})).unwrap();
    let prizes = export(Compat::Fixed, json!({"path": path, "display": "regular_prizes"})).unwrap();
    let hrc = export(Compat::Hrc, json!({"path": path, "display": "regular_prizes"})).unwrap();
    assert_eq!(doc(&table, "equity.json")["equityUnit"], "TABLE_EQUITY_PERCENT");
    assert_eq!(doc(&prizes, "equity.json")["equityUnit"], "REGULAR_PRIZE_PERCENT");
    // HRC writes table equity whatever is asked.
    assert_eq!(doc(&hrc, "equity.json")["equityUnit"], "TABLE_EQUITY_PERCENT");
    assert_eq!(hrc["nodes/0.json"], table["nodes/0.json"]);
    // The table holds 90 of the 100 in prizes: the players' equities add up to 100% of the
    // table's equity and to 90% of the regular prizes.
    let sum = |files: &serde_json::Map<String, Value>| -> f64 {
        doc(files, "equity.json")["preHandEquity"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum()
    };
    assert!((sum(&table) - 100.0).abs() < 1e-3, "{}", sum(&table));
    assert!((sum(&prizes) - 90.0).abs() < 1e-3, "{}", sum(&prizes));
    // EVs scale the same way.
    let ev = |files: &serde_json::Map<String, Value>| doc(files, "nodes/0.json")["hands"]["AA"]["evs"][1].as_f64().unwrap();
    assert!((ev(&prizes) - 0.9 * ev(&table)).abs() < 1e-4, "{} {}", ev(&prizes), ev(&table));
    assert!(export(Compat::Fixed, json!({"path": path, "display": "dollars"})).is_err());
}

#[test]
fn decision_after_the_flop_needs_its_board() {
    let dir = TempDir::new("json-fixed");
    let path = temp(&dir, "postflop");
    let hand = json!({
        "engine": "monte_carlo", "threads": 1, "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50, "ante": 0,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb"], "allowed_flats_per_raise": [1, 1]},
        "postflop": {"type": "basic"}, "abstraction": "classes", "iterations": 2000, "save": path,
    });
    let nodes = {
        let _guard = mode(Compat::Fixed);
        theta_api::call("nash", &hand).unwrap().json["nodes"].clone()
    };
    let decisions: Vec<&Value> = nodes.as_array().unwrap().iter().filter(|n| n["type"] == "decision").collect();
    let flop = decisions.iter().position(|n| n["street"] == 1).unwrap().to_string();
    let args = json!({"path": path, "scope": "selected", "nodes": [flop]});
    // HRC: a file that holds `null`.
    assert_eq!(export(Compat::Hrc, args.clone()).unwrap()["nodes/0.json"], "null");
    let err = export(Compat::Fixed, args).unwrap_err();
    assert!(err.contains("flop") && err.contains("board"), "{err}");
    // With the board it is exported in both modes.
    let with_board = json!({"path": path, "scope": "selected", "nodes": [flop], "board": "As9c7h"});
    assert!(export(Compat::Fixed, with_board).unwrap()["nodes/0.json"].as_str().unwrap().starts_with('{'));
}
