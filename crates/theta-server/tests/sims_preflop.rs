//! The preflop Sims screen's web model (`web/app/js/simspremodel.js`) and the tournament setup's helpers
//! (`web/app/js/tourney.js`): preflop labels in bb, the server's class order, chip EV and CSTE units, a preflop decision
//! as the Sims screen's node (actor by position, pot, stacks behind, the order and colours of the actions, cells,
//! the players still to act), the end of a line (a win, the flop, an all-in), the strip, the ICM pressure matrix, the
//! blinds in one field (100/200(200), 100(25)/200(25), 100/200, 2M/4M(4M)) both ways, the stage buttons, pay jumps,
//! ladder bands and the players-left slider. Runs the model in node (`tests/sims_preflop.mjs`); skipped with a notice
//! when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

#[test]
fn the_preflop_sims_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/sims_preflop.mjs"))
        .arg(here.join("web/app/js"))
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from sims_preflop.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 60, "the model's checks ran");
    let failed: Vec<String> = checks
        .iter()
        .filter(|c| c["ok"] != true)
        .map(|c| {
            format!(
                "{}: got {}, want {}",
                c["name"].as_str().unwrap_or(""),
                c["got"],
                c["want"]
            )
        })
        .collect();
    assert!(
        failed.is_empty(),
        "model checks failed:\n{}",
        failed.join("\n")
    );
}

/// The pages' average EV of an action, heads-up, is the average over the deals. The solve is a real one and its arrays the server's: the
/// page's own test had them in the page's wrong order of the 169 classes. The count here goes by cards and by the classes' names.
#[test]
fn the_average_ev_of_an_action_is_counted_over_the_deals() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: node is not installed");
        return;
    }
    let call = |op: &str, args: Value| theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    let mut args = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 12});
    let page = args.clone();
    for (k, v) in json!({
        "iterations": 1000, "detail": ["evs", "reach"], "nodes": {"open": ["[]"], "depth": 6},
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb, all-in", "all-in"], "allowed_flats_per_raise": [0, 0, 1, 1]},
    })
    .as_object()
    .unwrap()
    {
        args[k] = v.clone();
    }
    let result = call("nash", args);
    let nodes = result["nodes"].as_array().unwrap();

    const RANKS: &[u8] = b"23456789TJQKA";
    let name = |hi: usize, lo: usize, suited: bool| {
        let (h, l) = (RANKS[hi] as char, RANKS[lo] as char);
        if hi == lo { format!("{h}{l}") } else { format!("{h}{l}{}", if suited { 's' } else { 'o' }) }
    };
    // The order of the server's arrays (docs/operations.md, `detail`): 22 first, a suited hand at 13 * high + low.
    let names: Vec<String> = (0..169)
        .map(|k| (k / 13, k % 13))
        .map(|(a, b)| name(a.max(b), a.min(b), a > b))
        .collect();
    let mut combos = Vec::new();
    for x in 0..52usize {
        for y in 0..x {
            let n = name(x / 4, y / 4, x % 4 == y % 4);
            combos.push((x, y, names.iter().position(|m| *m == n).unwrap()));
        }
    }
    let average = |ev: &Value, mine: &[f64], other: &[f64]| {
        let (mut sum, mut weight) = (0.0, 0.0);
        for &(x, y, k) in combos.iter().filter(|c| mine[c.2] > 0.0) {
            let Some(e) = ev[k].as_f64() else { continue };
            let against: f64 = combos.iter().filter(|(u, v, _)| u != &x && u != &y && v != &x && v != &y).map(|c| other[c.2]).sum();
            sum += mine[k] * against * e;
            weight += mine[k] * against;
        }
        (weight > 0.0).then(|| sum / weight)
    };
    let mut counted = Vec::new();
    let mut open = vec![("[]".to_string(), [vec![1.0; 169], vec![1.0; 169]])];
    while let Some((path, ranges)) = open.pop() {
        let Some(node) = nodes.iter().find(|n| n["path"] == json!(path)) else { continue };
        let who = node["player"].as_u64().unwrap() as usize;
        for action in node["actions"].as_array().unwrap() {
            let label = action["action"].as_str().unwrap();
            let hands = call("range", json!({"range": action["range"]}))["hands"].clone();
            let mine: Vec<f64> = (0..169).map(|k| ranges[who][k] * hands[&names[k]].as_f64().unwrap_or(0.0)).collect();
            counted.push(json!([path, label, average(&action["ev"], &mine, &ranges[1 - who])]));
            let mut next = ranges.clone();
            next[who] = mine;
            let below = if path == "[]" { format!("[{label}]") } else { format!("{}, {label}]", &path[..path.len() - 1]) };
            open.push((below, next));
        }
    }
    assert!(counted.len() >= 10, "all-in, a raise, an all-in over it, the calls: {counted:?}");

    let dir = theta_runtime::tempdir::TempDir::new("preflop-averages");
    let file = dir.join("case.json");
    std::fs::write(&file, json!({"args": page, "result": result, "counted": counted}).to_string()).unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("node").arg(here.join("tests/preflop_averages.mjs")).arg(here.join("web/app/js")).arg(&file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
