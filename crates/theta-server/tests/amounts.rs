//! The answers a page shows in big blinds (`web/app/js/answerunit.js`): the same spot asked in big blinds and at 2 / 4 chips, solved, and the second one's
//! answers divided as the page divides them: every number is the first one's. Runs `tests/amounts.mjs` in node; skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// [operation, arguments, answer] of a session at `x` chips a big blind.
fn session(x: f64, d: &TempDir, payouts: bool) -> Vec<Value> {
    let mut out = vec![];
    let mut ask = |op: &str, args: Value| {
        let r = call(op, &args);
        out.push(json!([op, args, r]));
        r
    };
    let h = format!("amounts-{x}-{payouts}");
    let mut spot = json!({"handle": h, "board": "Ks7d2c", "pot": 6.0 * x, "stack": 14.0 * x, "chip_unit": 0.01 * x, "small_blind": 0.5 * x, "big_blind": x, "ante": 0, "oop_range": "AA,KQs,A5s", "ip_range": "KK,AKs,99",
        "bets": {"flop": {"bet": "50", "raise": "60"}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "", "raise": ""}}, "max_iterations": 40, "accuracy": 0, "threads": 1, "device": "cpu", "bunching": "none"});
    if payouts {
        spot["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        spot["table"] = json!({"stacks": [14.0 * x, 14.0 * x], "other_stacks": [20.0 * x]});
    }
    ask("postflop_solve", spot);
    let node = ask("postflop_node", json!({"handle": h, "line": "r:0", "hands": true}));
    let bet = node["actions"].as_array().unwrap().iter().filter_map(|a| a["token"].as_str()).find(|t| t.starts_with('b')).unwrap().to_string();
    ask("postflop_node", json!({"handle": h, "line": format!("r:0:{bet}"), "hands": true}));
    ask("postflop_node", json!({"handle": h, "line": "r:0:c:c"}));
    ask("postflop_turn_cards", json!({"handle": h, "line": "r:0:c:c"}));
    ask("postflop_exploit", json!({"handle": h, "line": "r:0"}));
    ask("postflop_why", json!({"handle": h, "line": "r:0", "base": "c", "target": bet}));
    ask("postflop_accuracy_at", json!({"handle": h, "line": "r:0:c:c:4h"}));
    ask("postflop_other_sizes", json!({"handle": h, "line": "r:0:c:c:4h", "sizes": [150]}));
    ask("postflop_solve_on", json!({"handle": h, "line": "r:0:c:c:4h"}));
    let file = d.join(format!("{h}.theta")).to_string_lossy().into_owned();
    call("postflop_save", &json!({"handle": h, "save": file}));
    ask("postflop_load", json!({"file": file, "device": "cpu"}));
    ask("postflop_play_as_model", json!({"handle": h, "model": json!({"name": "station", "postflop": {"any": {"stab": 0.9, "cbet": 0.9, "lead": 0.9, "fold_to_bet": 0.02, "raise_vs_bet": 0.0}}}), "player": "ip", "max_iterations": 40, "accuracy": 0}));
    ask("postflop_trust", json!({"handle": h, "sweep": [1, 0.5], "max_iterations": 40, "accuracy": 0}));
    if !payouts {
        let players = json!([{"name": "SB", "stack": 10.0 * x, "range": "KK,QQ"}, {"name": "BB", "stack": 8.0 * x, "range": "AA,KJ"}, {"name": "CO", "stack": 9.0 * x, "range": "TT,22"}]);
        let file = d.join(format!("{h}-3.theta")).to_string_lossy().into_owned();
        ask("postflop_solve_multiway", json!({"board": "Kc Qd 7h 4s 2c", "pot": 6.0 * x, "round_to": 0.01 * x, "small_blind": 0.5 * x, "big_blind": x, "ante": 0, "players": players, "bets": {"bet": [50, "a"], "raise": []}, "iterations": 40, "threads": 1,
            "device": "cpu", "hand_evs": true, "save": file}));
        ask("postflop_load_multiway", json!({"file": file, "threads": 1, "hand_evs": true, "lines": ["x"]}));
    }
    out
}

#[test]
fn answers_in_chips_are_shown_in_big_blinds() {
    std::env::set_var("THETA_CACHE", "off");
    let d = TempDir::new("amounts");
    let file = d.join("asked.json");
    let all = [false, true].map(|p| json!({"payouts": p, "bb": session(1.0, &d, p), "chips": session(4.0, &d, p)}));
    std::fs::write(&file, json!(all).to_string()).unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node").arg(here.join("tests/amounts.mjs")).arg(here.join("web/app/js")).arg(&file).output() {
        Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
        Err(e) => eprintln!("skipped: node is not installed ({e})"),
    }
}
