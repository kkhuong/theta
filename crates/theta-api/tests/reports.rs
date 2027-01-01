//! Stream W28 "reports" (GTOpen-style features): preflop sizes that follow the action, lines the
//! solution never plays, and the memory check before a preflop build, through the public API.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// The edges of the decision reached by `path` in `tree_preview` lines ("<path>|<actor>|<e1>;<e2>").
fn edges(lines: &[Value], path: &str) -> Vec<String> {
    let line = lines.iter().filter_map(Value::as_str).find(|l| l.split('|').next() == Some(path)).unwrap_or_else(|| panic!("no decision {path}"));
    line.split('|').nth(2).unwrap().split(';').map(|e| e.trim_start_matches('[').trim_end_matches(']').to_string()).collect()
}

fn six_max(caller_extra: f64) -> Value {
    // Deep stacks (1000 bb) so that no size reaches the all-in threshold: the trees compare node for node.
    json!({"stacks": [1000, 1000, 1000, 1000, 1000, 1000], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo",
           "tree": {"type": "general", "sizes_open_others": "3bb", "sizes_open_bu": "3bb", "sizes_open_sb": "3bb", "sizes_open_bb": "3bb",
                    "sizes_3bet_ip": "3x", "sizes_3bet_oop": "4x", "sizes_3bet_bb_vs_sb": null, "sizes_3bet_bb_vs_other": null,
                    "sizes_3bet_sb_vs_bb": null, "sizes_3bet_sb_vs_other": null, "sizes_4bet_ip": "2.2x", "sizes_4bet_oop": "2.5x",
                    "sizes_5bet_ip": "all-in", "sizes_5bet_oop": "all-in", "preflop_add_allin_spr": 0,
                    "allowed_flats_per_raise": [0, 2, 1, 0, 0], "allow_sb_complete": false, "caller_extra": caller_extra}})
}

#[test]
fn raise_sizes_follow_the_action_in_the_tree() {
    let on = call("tree_preview", json!({"nash": six_max(1.0), "lines": true}));
    let off = call("tree_preview", json!({"nash": six_max(0.0), "lines": true}));
    let (lon, loff) = (on["lines"].as_array().unwrap(), off["lines"].as_array().unwrap());
    // 3x an open of 3 is 9 ...
    assert!(edges(lon, "[R3, F, F]").contains(&"R9".to_string()), "{:?}", edges(lon, "[R3, F, F]"));
    // ... over two callers 15 (9 + 3 + 3), and the small blind's 4x out of position 18 (12 + 6).
    assert!(edges(lon, "[R3, C3, C3]").contains(&"R15".to_string()), "{:?}", edges(lon, "[R3, C3, C3]"));
    assert!(edges(lon, "[R3, C3, C3, F]").contains(&"R18".to_string()), "{:?}", edges(lon, "[R3, C3, C3, F]"));
    // Off: HRC's tree, 9 and 12 whoever called.
    assert!(edges(loff, "[R3, C3, C3]").contains(&"R9".to_string()));
    assert!(edges(loff, "[R3, C3, C3, F]").contains(&"R12".to_string()));
    // Every spot keeps its number of sizes: the same tree, node for node, line for line.
    assert_eq!(on["counts"], off["counts"], "the tree does not grow");
    assert_eq!(lon.len(), loff.len());
    for (a, b) in lon.iter().zip(loff) {
        let n = |l: &Value| l.as_str().unwrap().split('|').nth(2).unwrap().split(';').count();
        assert_eq!(n(a), n(b), "{a} / {b}");
    }
    // A seat's own sizes: the CO (seat 2) opens 2.5, the SB (seat 4) 3-bets 5x over two callers.
    let mut own = six_max(1.0);
    own["tree"]["seat_sizes"] = json!([{"seat": 2, "open": "2.5bb"}, {"seat": 4, "threebet": "5x"}]);
    let o = call("tree_preview", json!({"nash": own, "lines": true}));
    let lo = o["lines"].as_array().unwrap();
    assert!(edges(lo, "[F, F]").contains(&"R2.5".to_string()), "{:?}", edges(lo, "[F, F]"));
    assert!(edges(lo, "[R3, C3, C3, F]").contains(&"R21".to_string()), "{:?}", edges(lo, "[R3, C3, C3, F]"));
    assert!(theta_api::call("tree_preview", &json!({"nash": {"stacks": [100, 100], "big_blind": 1, "small_blind": 0.5, "ante": 0, "tree": {"type": "general", "caller_extra": -1}}})).is_err());
}

#[test]
fn lines_the_solution_never_plays() {
    // Heads-up push or fold, 10 bb; the small blind locked to push AA a tenth of the time: the big
    // blind's decision is reached 6 x 0.1 / 1326 = 0.045 % of the time.
    let args = json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 50,
                      "locks": [{"node": 0, "action": 1, "range": "AA:0.1"}]});
    let r = call("nash", args);
    let nodes = r["nodes"].as_array().unwrap();
    let root = &nodes[0];
    assert_eq!(root["reached"], 1.0);
    assert!(root.get("mark").is_none());
    let bb = nodes.iter().find(|n| n["type"] == "decision" && n["player"] == 1 && n["path"].as_str().unwrap().starts_with("[R")).expect("the big blind faces the push");
    assert!((bb["reached"].as_f64().unwrap() - 0.6 / 1326.0).abs() < 1e-9, "{bb}");
    assert_eq!(bb["reached_text"], "<0.1%");
    // (The enumerated engine counts every deal: solved, against a range that hardly ever comes.)
    assert_eq!(bb["mark"], "rare_line");
    assert_eq!(bb["led_off"]["seat"], "SB");
    assert_eq!(bb["led_off"]["player"], 0);
    assert_eq!(bb["study"]["hook"]["flow"], "player_model");
    assert_eq!(bb["study"]["hook"]["seat"], 0);
    // Unlocked, the big blind faces a push about half the time: a strategy.
    let free = call("nash", json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 50}));
    let bb = free["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "decision" && n["player"] == 1 && n["path"].as_str().unwrap().starts_with("[R")).unwrap().clone();
    assert!(bb["reached"].as_f64().unwrap() > 0.3, "{bb}");
    assert!(bb.get("mark").is_none());
}

#[test]
fn memory_check_before_a_preflop_build() {
    let pf = call("preflop_memory", json!({"nash": {"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0}}));
    assert_eq!(pf["solve_on"], "cpu");
    assert_eq!(pf["gpu"]["used"], false);
    assert_eq!(pf["gpu"]["large_game_mode"], false);
    assert!(pf["why_cpu"].as_str().unwrap().contains("CPU"));
    let need = pf["ram"]["needed_bytes"].as_u64().unwrap();
    assert!(need > pf["ram"]["tables_bytes"].as_u64().unwrap(), "{pf}");
    // A Monte Carlo game: the tree is counted as estimate_only counts it.
    let mc = json!({"stacks": [100, 100], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "3x", "all-in"]}});
    let m = call("preflop_memory", json!({"nash": mc.clone()}));
    let mut est = mc;
    est["estimate_only"] = json!(true);
    let e = call("nash", est);
    assert_eq!(m["ram"]["tree_bytes"], e["memory"]["own"]["bytes"]);
    assert_eq!(m["ram"]["fits"], true);
}
