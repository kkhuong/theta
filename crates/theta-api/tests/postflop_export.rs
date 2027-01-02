//! The range export of a decision after the flop (`export` of `nash` and
//! `load` with a board): the port's own layout, as HRC's export is broken
//! there. There is no file of HRC's to compare with, so the numbers are
//! checked against the JSON export of the same decision, which is compared
//! with HRC's bit for bit (`re/harness/compare_json_export.py`): the same
//! combos, each with the weight it arrives with, its strategy and its EV.

mod csv_table;

use csv_table::below_the_quality;
use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};
use std::collections::HashMap;

struct Row {
    hand: String,
    class: String,
    reach: f64,
    /// None, and no EV: a combo whose bucket learnt nothing there.
    strategy: Option<f64>,
    played: Option<f64>,
    ev: Option<f64>,
}

impl Row {
    /// How often the combo comes and takes the action; a combo without a strategy has no part in it.
    fn taken(&self) -> f64 {
        self.reach * self.strategy.unwrap_or(0.0)
    }
}

fn rows(csv: &str) -> Vec<Row> {
    let mut lines = below_the_quality(csv).lines();
    assert_eq!(lines.next(), Some("Hand,Class,Reach,Strategy,Played,EV"));
    lines
        .map(|line| {
            let f: Vec<&str> = line.split(',').collect();
            assert_eq!(f.len(), 6, "{line}");
            let number = |text: &str| text.parse::<f64>().unwrap_or_else(|_| panic!("{line}"));
            let or_none = |text: &str| (text != "n/a").then(|| number(text));
            Row {
                hand: f[0].to_string(),
                class: f[1].to_string(),
                reach: number(f[2]),
                strategy: or_none(f[3]),
                played: or_none(f[4]),
                ev: or_none(f[5]),
            }
        })
        .collect()
}

/// `Hand,Played,EV` per hand class.
fn class_rows(csv: &str) -> HashMap<String, (f64, f64)> {
    let mut lines = below_the_quality(csv).lines();
    assert_eq!(lines.next(), Some("Hand,Played,EV"));
    let out: HashMap<String, (f64, f64)> = lines
        .map(|line| {
            let f: Vec<&str> = line.split(',').collect();
            (f[0].to_string(), (f[1].parse().unwrap_or(f64::NAN), f[2].parse().unwrap_or(f64::NAN)))
        })
        .collect();
    assert_eq!(out.len(), 169);
    out
}

/// Three decimals in the CSV against four or five in the JSON export.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.00056
}

/// Compares the export of every action of a decision of a saved hand with
/// the JSON export's document for it. Returns the rows compared and how
/// many of them have an EV.
fn check(path: &str, decision: usize, board: Option<&str>) -> (usize, usize) {
    let mut selected = json!({"path": path, "scope": "selected", "nodes": [decision.to_string()]});
    if let Some(board) = board {
        selected["board"] = json!(board);
    }
    let files = theta_api::call("json_export", &selected).unwrap().json["files"].clone();
    let node: Value = serde_json::from_str(files["nodes/0.json"].as_str().unwrap()).unwrap();
    let hands = node["hands"].as_object().unwrap();
    let actions = node["children"].as_u64().unwrap() as usize;
    assert!(node["street"].as_u64().unwrap() > 0 && actions > 1 && !hands.is_empty());
    let export = |action: usize, detail: &str, format: &str| {
        let mut e = json!({"format": format, "node": decision.to_string(), "action": action, "detail": detail});
        if let Some(board) = board {
            e["board"] = json!(board);
        }
        theta_api::call("load", &json!({"path": path, "export": e})).unwrap().json["export"].clone()
    };
    let (mut compared, mut with_ev) = (0, 0);
    for action in 0..actions {
        let out = export(action, "combo", "csv");
        assert_eq!(out["layout"], "combos");
        assert_eq!(out["board"].as_str().unwrap().replace(' ', ""), node["board"].as_str().unwrap().replace(' ', ""));
        let rows = rows(out["content"].as_str().unwrap());
        // The same combos as the JSON export: those the board leaves that have a bucket.
        assert_eq!(rows.len(), hands.len());
        for row in &rows {
            let theirs = hands.get(&row.hand).unwrap_or_else(|| panic!("{} is not in the JSON export", row.hand));
            assert!(close(row.reach, theirs["weight"].as_f64().unwrap()), "reach of {}", row.hand);
            let (strategy, played) = (theirs["played"][action].as_f64(), row.played);
            assert!(row.strategy.is_none() == strategy.is_none() && played.is_none() == strategy.is_none(), "{}", row.hand);
            assert!(close(row.strategy.unwrap_or(0.0), strategy.unwrap_or(0.0)), "strategy of {}", row.hand);
            assert!((played.unwrap_or(0.0) - row.taken()).abs() <= 0.0011, "played of {}", row.hand);
            match (row.ev, theirs.get("evs")) {
                (Some(ev), Some(evs)) => {
                    assert!(close(ev, evs[action].as_f64().unwrap()), "EV of {}: {ev} and {}", row.hand, evs[action]);
                    with_ev += 1;
                }
                // (A bucket never dealt at the node.)
                (None, Some(evs)) => assert!(evs[action].is_null(), "EV of {}", row.hand),
                (None, None) => {}
                (Some(_), None) => panic!("{} has an EV the node does not keep", row.hand),
            }
            compared += 1;
        }
        // The summary per hand class, from the rows: frequencies in the sense of HRC's CSV (reach times
        // strategy, averaged over the class's combos on the board), EVs weighted by reach.
        let classes = class_rows(export(action, "class", "csv")["content"].as_str().unwrap());
        let mut by_class: HashMap<&str, Vec<&Row>> = HashMap::new();
        for row in &rows {
            by_class.entry(&row.class).or_default().push(row);
        }
        for (class, (played, ev)) in &classes {
            let Some(members) = by_class.get(class.as_str()) else {
                assert!(*played == 0.0 && ev.is_nan(), "{class} has no combo on this board");
                continue;
            };
            if members.iter().all(|r| r.strategy.is_none()) {
                assert!(played.is_nan() && ev.is_nan(), "{class} learnt nothing here");
                continue;
            }
            let mean = members.iter().map(|r| r.taken()).sum::<f64>() / members.len() as f64;
            assert!((played - mean).abs() <= 0.002, "{class}: {played} and {mean}");
            let weight: f64 = members.iter().filter(|r| r.ev.is_some()).map(|r| r.reach).sum();
            if weight > 0.05 {
                let weighted = members.iter().filter_map(|r| Some(r.reach * r.ev?)).sum::<f64>() / weight;
                assert!((ev - weighted).abs() <= 0.02 + 0.02 * weighted.abs(), "{class}: EV {ev} and {weighted}");
            } else if weight == 0.0 && members.iter().all(|r| r.reach == 0.0 || r.ev.is_none()) {
                // Rounded to three decimals a reach may read 0 and still weigh in.
                assert!(ev.is_nan() || members.iter().any(|r| r.ev.is_some()), "{class}: EV {ev} without a combo that has one");
            }
        }
        if theta_library::export::template().is_ok() {
            // The page: HRC's 13x13 table, the frequency being the strategy of the class given that the player holds it.
            let page = export(action, "combo", "html");
            assert_eq!(page["layout"], "classes_weighted_by_reach");
            let page = page["content"].as_str().unwrap();
            assert_eq!(page.matches("<td class=").count(), 169);
            for (class, members) in &by_class {
                let reach: f64 = members.iter().map(|r| r.reach).sum();
                if reach < 0.5 || members.iter().all(|r| r.strategy.is_none()) {
                    continue;
                }
                let share = members.iter().map(|r| r.taken()).sum::<f64>() / reach;
                let shown: f64 = {
                    let at = page.find(&format!("</pl><br/>{class}<br/>")).unwrap_or_else(|| panic!("{class} is not on the page"));
                    let cell = &page[..at];
                    cell[cell.rfind("<pl>").unwrap() + 4..].trim_end_matches('%').parse().unwrap()
                };
                assert!((shown - 100.0 * share).abs() <= 1.0, "{class}: {shown}% on the page, {share}");
            }
        }
    }
    (compared, with_ev)
}

/// A whole hand with play after the flop: the board is given with the
/// export, and the nodes after the flop keep no EVs (HRC's views show none).
#[test]
fn whole_hand_with_a_board() {
    let dir = TempDir::new("postflop-export");
    let path = dir.file("hand.hrcz");
    let path = path.as_str();
    let hand = json!({
        "engine": "monte_carlo", "threads": 1, "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50, "ante": 0,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb"], "allowed_flats_per_raise": [1, 1]},
        "postflop": {"type": "basic"}, "abstraction": "classes", "iterations": 4000, "save": path,
    });
    let nodes = theta_api::call("nash", &hand).unwrap().json["nodes"].clone();
    let decisions: Vec<&Value> = nodes.as_array().unwrap().iter().filter(|n| n["type"] == "decision").collect();
    let on = |street: u64| decisions.iter().position(|n| n["street"] == street).unwrap();
    let (flop, turn, river) = (on(1), on(2), on(3));
    let mut compared = 0;
    for (decision, board) in [(flop, "As9c7h"), (flop, "As9c7h2d"), (turn, "As9c7h2d"), (river, "KdKs4c4h9s")] {
        let (rows, with_ev) = check(path, decision, Some(board));
        assert_eq!(with_ev, 0);
        compared += rows;
    }
    assert!(compared > 4000, "{compared}");
    // A board is needed, and it must reach the decision's street.
    let export = |e: Value| theta_api::call("load", &json!({"path": path, "export": e}));
    assert!(export(json!({"format": "csv", "node": flop.to_string(), "action": 1})).unwrap_err().contains("board"));
    assert!(export(json!({"format": "csv", "node": turn.to_string(), "action": 1, "board": "As9c7h"})).unwrap_err().contains("4 cards"));
    assert!(export(json!({"format": "csv", "node": flop.to_string(), "action": 9, "board": "As9c7h"})).is_err());
    // A decision before the flop is exported as before, with or without a board.
    let before = export(json!({"format": "csv", "node": "0", "action": 1, "board": "As9c7h"})).unwrap();
    assert!(below_the_quality(before.json["export"]["content"].as_str().unwrap()).starts_with("Hand,Played,EV\n22,"));
    assert!(before.json["export"].get("layout").is_none());
}

/// A postflop calculation saved by HRC: its own board, ranges per combo and EVs at every node.
#[test]
fn postflop_calculation() {
    let path = format!("{}/../../fixtures/subtree_hu_river.hrcz", env!("CARGO_MANIFEST_DIR"));
    let (mut compared, mut with_ev) = (0, 0);
    for decision in 0..4 {
        let (rows, evs) = check(&path, decision, None);
        compared += rows;
        with_ev += evs;
    }
    assert!(compared > 90 && with_ev > compared / 2, "{compared} rows, {with_ev} with an EV");
    // The board may not contradict the calculation's own.
    let other = json!({"path": path, "export": {"format": "csv", "node": "0", "action": 1, "board": "As9c7h"}});
    assert!(theta_api::call("load", &other).unwrap_err().contains("board of the calculation"));
}
