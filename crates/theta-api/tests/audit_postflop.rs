//! The postflop audit of 2026-12-21 (results/postflop_audit_2026-12-21) through the API: the numbers a user reads,
//! what a save keeps, and options in combination. No ante is modelled: the pot is dead money at the root.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

mod alone;
mod cfr_inside;
use alone::alone;

fn call(op: &str, args: Value) -> Value {
    cfr_inside::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn with(mut a: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

/// BTN vs BB at 20bb on a river (ranges as an 8-max tree's, roughly; the pot holds a 1bb BB ante).
fn river(handle: &str) -> Value {
    json!({
        "board": "Kh7d2c5s9h", "pot": 550, "ante": 0, "stack": 1800, "handle": handle,
        "oop_range": "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o",
        "ip_range": "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo",
        "bets": {"river": {"bet": "33,75", "raise": "a"}}, "threads": 2, "accuracy": 0.05, "max_iterations": 2000,
    })
}

fn turn(handle: &str) -> Value {
    json!({"board": "Ks7s2d5s", "pot": 100, "ante": 0, "stack": 150, "handle": handle,
        "oop_range": "AA,KK,AK,KQs,QJs,JTs,T9s,98s,76s", "ip_range": "QQ-88,AQ,KQ,KJs,QJs,JTs",
        "bets": {"turn": {"bet": "50", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
        "threads": 2, "accuracy": 0, "max_iterations": 60, "spike_guard": false})
}

/// The largest gap between two nodes' per-hand strategies.
fn strategy_gap(a: &Value, b: &Value) -> f64 {
    let rows = |n: &Value| -> Vec<(String, Vec<f64>)> { n["hands"].as_array().unwrap().iter().map(|h| (h["hand"].as_str().unwrap().to_string(), h["strategy"].as_array().unwrap().iter().map(f).collect())).collect() };
    let (x, y) = (rows(a), rows(b));
    assert_eq!(x.len(), y.len());
    x.iter().zip(&y).flat_map(|(p, q)| p.1.iter().zip(&q.1).map(|(s, t)| (s - t).abs())).fold(0.0, f64::max)
}

fn node(h: &str, line: &str) -> Value {
    call("postflop_node", json!({"handle": h, "line": line, "hands": true}))
}

fn close(h: &str) {
    call("postflop_close", json!({"handle": h}));
}

/// The EV each player is shown at the root is the game value the solve reports.
fn root_is_game_value(r: &Value, tol: f64) -> Result<(), String> {
    for who in ["oop", "ip"] {
        let (shown, value) = (f(&r["root"]["players"][who]["ev"]), f(&r["game_value"][who]));
        if (shown - value).abs() > tol {
            return Err(format!("{who}: the root shows {shown:.3}, the game value is {value:.3}"));
        }
    }
    Ok(())
}

#[test]
fn the_root_shows_the_game_value() {
    let rake = json!({"rake": {"fraction": 0.05, "cap": 40}});
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [1800, 2500], "other_stacks": [900, 3000]}});
    for (name, extra) in [("chips", json!({})), ("rake", rake), ("icm", icm), ("16bit", json!({"storage": "16bit"})), ("compact", json!({"storage": "compact"}))] {
        let r = call("postflop_solve", with(river("root"), extra));
        root_is_game_value(&r, 0.05).unwrap_or_else(|e| panic!("{name}: {e}"));
        close("root");
    }
}

/// S14.
#[test]
#[ignore = "wrong on main (S14), not fixed"]
fn bunching_the_root_shows_the_game_value() {
    let r = call("postflop_solve", with(river("bunch"), json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20}})));
    let root = root_is_game_value(&r, 0.05);
    close("bunch");
    root.unwrap();
}

/// S12: a .cfr keeps the rake among its settings; the spot loaded back is the raked spot.
#[test]
#[ignore = "wrong on main (S12), not fixed"]
fn a_cfr_of_a_raked_spot_loads_back_raked() {
    let dir = TempDir::new("audit-cfr");
    let file = dir.join("raked.cfr").to_string_lossy().to_string();
    let r = call("postflop_solve", with(river("raked"), json!({"rake": {"fraction": 0.05, "cap": 40}, "save": file})));
    let l = call("postflop_load", json!({"file": file, "handle": "raked-back"}));
    for h in ["raked", "raked-back"] {
        close(h);
    }
    for who in ["oop", "ip"] {
        let (a, b) = (f(&r["game_value"][who]), f(&l["game_value"][who]));
        assert!((a - b).abs() < 0.5, "{who}: {a} solved, {b} loaded");
    }
}

/// S13: a save opened where the memory limit picks another storage.
#[test]
fn a_save_opened_under_a_lower_memory_limit_shows_the_same_strategies() {
    if !alone("a_save_opened_under_a_lower_memory_limit_shows_the_same_strategies", |_| ()) {
        return;
    }
    let dir = TempDir::new("audit-storage");
    let file = dir.join("t.theta").to_string_lossy().to_string();
    let est = |x: Value| f(&call("postflop_solve", with(turn("e"), with(json!({"estimate_only": true}), x)))["estimate"]["memory_bytes"]) / 1e6;
    let (full, b16, compact) = (est(json!({"storage": "f32"})), est(json!({"storage": "16bit"})), est(json!({"storage": "compact"})));
    call("postflop_solve", with(turn("a"), json!({"save": file})));
    let before = node("a", "");
    let mut wrong = vec![];
    for (name, mb) in [("16bit", (full + b16) / 2.0), ("compact", (b16 + compact) / 2.0)] {
        std::env::set_var("THETA_MEMORY_MB", format!("{mb}"));
        let l = theta_api::call("postflop_load", &json!({"file": file, "handle": "b"}));
        std::env::remove_var("THETA_MEMORY_MB");
        match l {
            Err(e) => println!("{name}: refused: {e}"),
            Ok(_) => {
                let gap = strategy_gap(&before, &node("b", ""));
                println!("{name}: gap {gap}");
                if gap > 0.005 {
                    wrong.push(format!("{name}: a root frequency off by {gap}"));
                }
                close("b");
            }
        }
    }
    close("a");
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// S10: a nodelock set without solving, saved, loaded and solved on is the nodelock solved on.
#[test]
#[ignore = "S10, the test itself reads a missing field"]
fn a_nodelock_saved_before_its_solve_restarts_the_averages_like_the_open_spot() {
    let dir = TempDir::new("audit-pending");
    let file = dir.join("p.theta").to_string_lossy().to_string();
    call("postflop_solve", with(turn("a"), json!({"max_iterations": 200})));
    call("postflop_lock", json!({"handle": "a", "line": "check", "strategy": {"all": [1, 0, 0]}, "max_iterations": 0}));
    call("postflop_save", json!({"handle": "a", "save": file}));
    call("postflop_load", json!({"file": file, "handle": "b"}));
    for h in ["a", "b"] {
        call("postflop_resolve", json!({"handle": h, "max_iterations": 30, "accuracy": 0}));
    }
    let gap = strategy_gap(&node("a", ""), &node("b", ""));
    let e = ["a", "b"].map(|h| f(&call("postflop_resolve", json!({"handle": h, "max_iterations": 0}))["after"]["exploitability"]));
    close("a");
    close("b");
    assert!(gap < 1e-3, "a root frequency off by {gap}; exploitability {e:?}");
}

const MODEL: &str = r#"{"name": "always calls", "postflop": {"any": {"stab": 0.9, "cbet": 0.9, "lead": 0.9, "fold_to_bet": 0.02, "raise_vs_bet": 0.0}}}"#;

/// S11b: Fast solve, play as model, then the Default solve of the plain question under the same handle.
#[test]
fn default_after_a_model_solves_the_plain_question() {
    let plain = call("postflop_solve", with(river("plain"), json!({"mode": "default"})));
    call("postflop_solve", with(river("m"), json!({"mode": "fast", "accuracy": 1.5})));
    let model: Value = serde_json::from_str(MODEL).unwrap();
    call("postflop_play_as_model", json!({"handle": "m", "model": model, "player": "ip", "max_iterations": 0}));
    let again = call("postflop_solve", with(river("m"), json!({"mode": "default"})));
    for h in ["plain", "m"] {
        close(h);
    }
    let (a, b) = (f(&plain["game_value"]["oop"]), f(&again["game_value"]["oop"]));
    assert!((a - b).abs() < 1.0, "OOP's EV {a} plain, {b} after the model (continued from {})", again["run"]["continued_from"]);
}

/// S11b with every other change a spot can take: whatever happened to the Fast solve, the Default solve under the same
/// handle is the plain question's.
#[test]
fn default_after_any_change_solves_the_plain_question() {
    let plain = call("postflop_solve", with(river("plain2"), json!({"mode": "default"})));
    close("plain2");
    let lock = json!({"handle": "c2", "line": "check", "strategy": {"all": [1, 0, 0, 0]}, "max_iterations": 0});
    let changes: Vec<(&str, Vec<(&str, Value)>)> = vec![
        ("nodelock", vec![("postflop_lock", lock.clone())]),
        ("nodelock, solved", vec![("postflop_lock", with(lock.clone(), json!({"max_iterations": 40, "accuracy": 0})))]),
        ("nodelock removed again", vec![("postflop_lock", with(lock.clone(), json!({"max_iterations": 30, "accuracy": 0}))), ("postflop_lock", json!({"handle": "c2", "line": "check", "unlock": true, "max_iterations": 0}))]),
        ("trust", vec![("postflop_lock", lock), ("postflop_trust", json!({"handle": "c2", "trust": 0.5, "max_iterations": 40, "accuracy": 0}))]),
    ];
    for (name, calls) in changes {
        call("postflop_solve", with(river("c2"), json!({"mode": "fast", "accuracy": 1.5})));
        for (op, args) in calls {
            call(op, args);
        }
        let again = call("postflop_solve", with(river("c2"), json!({"mode": "default"})));
        close("c2");
        assert!(again["run"]["continued_from"].is_null(), "{name}: continued a changed game");
        for who in ["oop", "ip"] {
            let (a, b) = (f(&plain["game_value"][who]), f(&again["game_value"][who]));
            assert!((a - b).abs() < 1.0, "{name}: {who}'s EV {a} plain, {b} after it");
        }
    }
}

/// S11: WHY of a size the solve never uses runs a private solve; it must be against the same villain.
#[test]
fn why_aside_keeps_the_player_model() {
    call("postflop_solve", with(river("w"), json!({"bets": {"river": {"bet": "10,200", "raise": "a"}}, "accuracy": 0.2})));
    let model: Value = serde_json::from_str(MODEL).unwrap();
    call("postflop_play_as_model", json!({"handle": "w", "model": model, "player": "ip", "max_iterations": 800, "accuracy": 0.2}));
    let n = node("w", "");
    let rare = n["actions"].as_array().unwrap().iter().find(|a| a["action"] == "bet" && f(&a["frequency"]) < 0.05).expect("a size the solve hardly uses")["token"].clone();
    let w = call("postflop_why", json!({"handle": "w", "line": "", "target": rare}));
    close("w");
    assert_eq!(w["aside"], true);
    // He folds 2 % of the time, so no kind of hand can gain more from his folds than 2 % of the pot and the call.
    for l in w["lines"].as_array().unwrap() {
        let folds = f(&l["parts"]["denial"]) + f(&l["parts"]["bluff"]);
        assert!(folds < 60.0, "{}: {folds:.0} chips from folds against a player who never folds", l["kind"]);
    }
}

/// What is left of a handle's old spot when a new one takes its name: no player model.
#[test]
fn a_new_solve_under_the_handle_has_no_model() {
    call("postflop_solve", with(river("again"), json!({"max_iterations": 20})));
    let model: Value = serde_json::from_str(MODEL).unwrap();
    call("postflop_play_as_model", json!({"handle": "again", "model": model, "player": "ip", "max_iterations": 0}));
    assert!(call("postflop_locks", json!({"handle": "again"}))["model"].is_object());
    call("postflop_solve", with(river("again"), json!({"max_iterations": 20})));
    let left = call("postflop_locks", json!({"handle": "again"}));
    close("again");
    assert!(left["model"].is_null(), "{left}");
}

/// S15: the promised 3 % on every size, on a later street too.
#[test]
#[ignore = "wrong on main (S15), not fixed"]
fn small_pots_keep_every_size_within_three_percent() {
    let r = call("postflop_solve", json!({"board": "Kh7d2c5s", "pot": 4, "ante": 0, "stack": 40, "handle": "small",
        "oop_range": "AA,KK,AK,QJs,76s", "ip_range": "QQ,JJ,AQ,KQ,T9s", "threads": 2, "accuracy": 1, "max_iterations": 20,
        "bets": {"turn": {"bet": "50", "raise": ""}, "river": {"bet": "33", "raise": ""}}}));
    assert!(r["root"]["actions"].is_array());
    let mut wrong = vec![];
    for (line, pct) in [("", 50.0), ("check, check, 9h", 33.0), ("bet 50, call, 9h", 33.0)] {
        let n = call("postflop_node", json!({"handle": "small", "line": line}));
        let got = n["actions"].as_array().unwrap().iter().find(|a| a["action"] == "bet").map(|a| f(&a["pct_pot"])).unwrap();
        if (got / pct - 1.0).abs() > 0.03 {
            wrong.push(format!("after \"{line}\": {got:.1} % asked {pct} %"));
        }
    }
    close("small");
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// S5: trust on a low-memory solve is the f32 answer, or refused.
#[test]
#[ignore = "panics on main (S5), fix not merged"]
fn trust_on_a_low_memory_solve() {
    let run = |low: bool| -> Result<Value, String> {
        call("postflop_solve", with(turn("t"), json!({"low_memory": low, "max_iterations": 200})));
        call("postflop_lock", json!({"handle": "t", "line": "check", "strategy": {"all": [1, 0, 0]}, "max_iterations": 0}));
        let t = theta_api::call("postflop_trust", &json!({"handle": "t", "trust": 0.5, "accuracy": 0.2, "max_iterations": 1500}));
        let n = node("t", "");
        close("t");
        t.map(|t| json!({"trust": t.json, "root": n}))
    };
    let plain = run(false).unwrap();
    match run(true) {
        Err(e) => println!("refused: {e}"),
        Ok(low) => {
            println!("f32 {}\nlow {}", plain["trust"], low["trust"]);
            let ev = |v: &Value| f(&v["root"]["players"]["oop"]["ev"]);
            assert!((ev(&plain) - ev(&low)).abs() < 1.0, "{} vs {}", ev(&plain), ev(&low));
        }
    }
}

/// S16: the acting player's EV shown for the range is the mix of the EVs shown for the actions.
#[test]
#[ignore = "display weighting (S16), the owner decides"]
fn action_evs_add_up_to_the_node_ev() {
    call("postflop_solve", river("sum"));
    let mut wrong = vec![];
    for (line, who) in [("", "oop"), ("check", "ip"), ("bet 33", "ip")] {
        let n = node("sum", line);
        let mix: f64 = n["actions"].as_array().unwrap().iter().map(|a| f(&a["frequency"]) * a["ev"].as_f64().unwrap_or(0.0)).sum();
        let ev = f(&n["players"][who]["ev"]);
        println!("{line:?}: {mix:.3} vs {ev:.3}");
        if (mix - ev).abs() > 0.05 {
            wrong.push(format!("\"{line}\": the actions give {mix:.3}, the range {ev:.3}"));
        }
    }
    close("sum");
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// S18: a report against a saved player model names the model, not its numbers: after the model is edited, the same
/// call is another question.
#[test]
fn a_report_against_an_edited_model_is_solved_again() {
    let td = TempDir::new("audit-model");
    let dir = td.file("models");
    let save = |stab: f64| {
        let any = json!({"stab": stab, "cbet": stab, "lead": stab});
        call("model_save", json!({"dir": dir, "name": "villain", "profile": {"postflop": {"any": any}}, "overwrite": true}));
    };
    let report = || -> (f64, bool) {
        let spot = json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK",
                          "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
                          "accuracy": 5, "max_iterations": 40, "threads": 2, "settle": false});
        let r = call("postflop_report", json!({"spot": spot, "flops": ["Kh7d2c"], "villain_model": {"model": "villain", "player": "ip", "dir": dir}}));
        let checks = r["flops"][0]["ip"]["actions_after_check"].as_array().unwrap().iter().find(|a| a["key"] == "check").map_or(0.0, |a| f(&a["frequency"]));
        (1.0 - checks, r["cached"] == true)
    };
    save(1.0);
    let always = report();
    save(0.2);
    let seldom = report();
    assert!((always.0 - 1.0).abs() < 1e-3, "{always:?}");
    assert!((seldom.0 - 0.2).abs() < 0.05, "the edited model bets 20 % of the time after a check, the report shows {seldom:?} (cached)");
}

/// S18 on disk: a call that names a file (runout_bets, a preflop save for bunching) is a new question once the
/// file's content changes.
#[test]
#[ignore = "wrong on main (S18), fixed on theta-repeat-runs"]
fn a_changed_rules_file_is_not_answered_from_the_solve_cache() {
    let td = TempDir::new("audit-cache");
    let file = td.file("rules.json");
    let cache = theta_api::cache::Cache { dir: td.join("cache"), limit_bytes: 1 << 30, version: "t".into(), build: "t".into() };
    let bet = |pct: &str| -> Value {
        std::fs::write(&file, json!([{"street": "river", "oop": {"bet": pct}}]).to_string()).unwrap();
        let args = with(turn("c"), json!({"runout_bets": {"file": file}, "max_iterations": 10}));
        let mut out = cache.through("postflop_solve", &args, |a| theta_api::call("postflop_solve", a)).unwrap().json;
        let n = call("postflop_node", json!({"handle": "c", "line": "check, check, 9h"}));
        close("c");
        json!({"cached": out["cached"].take(), "size": n["actions"].as_array().unwrap().iter().find(|a| a["action"] == "bet").unwrap()["pct_pot"]})
    };
    let (first, second) = (bet("50"), bet("100"));
    assert!((f(&first["size"]) - 50.0).abs() < 1.0, "{first}");
    assert!((f(&second["size"]) - 100.0).abs() < 1.0, "the file says 100 %, the spot has {second}");
}

/// S20, three players: a turn that pairs the flop makes two suits alike on the board, not in the players' ranges.
#[test]
fn multiway_flop_isomorphism_same_values() {
    let run = |iso: bool| {
        theta_api::postflop::multiway::solve(json!({
            "board": "Ks 7h 2d", "pot": 30, "ante": 0,
            "players": [
                {"name": "A", "stack": 60, "range": "KQs,QJs,77"},
                {"name": "B", "stack": 60, "range": "JTs,A5s"},
                {"name": "C", "stack": 60, "range": "AKs,T9s"},
            ],
            "bets": {"flop": {"bet": [75]}, "turn": {"bet": []}, "river": {"bet": [75]}}, "cap": 1,
            "iterations": 30, "check_every": 30, "threads": 3, "compress": false, "isomorphism": iso,
        }))
        .unwrap()
    };
    let (on, off) = (run(true), run(false));
    let mut wrong = vec![];
    for p in 0..3 {
        for key in ["ev", "best_response_gain"] {
            let (x, y) = (f(&on["players"][p][key]), f(&off["players"][p][key]));
            println!("player {p} {key}: {x:.6} with isomorphism, {y:.6} without");
            if (x - y).abs() > 1e-3 {
                wrong.push(format!("player {p} {key}: {x:.5} with isomorphism, {y:.5} without"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// S20, 3-way: a turn that pairs the flop (2c on Ks7h2d) makes no twins there either. Unlike 2-way, the ranges are
/// compared with the board's cards still in them, so ranges with 22 and A2s took the shortcut too.
#[test]
fn three_way_turns_that_pair_the_flop_keep_both_suits() {
    use theta_postflop::multiway::{showdown::Kind, solver::Game, tree::Node};
    fn chance(n: &Node) -> Option<&theta_postflop::multiway::tree::ChanceNode> {
        match n {
            Node::Chance(c) => Some(c),
            Node::Action(a) => a.children.iter().find_map(chance),
            Node::Terminal(_) => None,
        }
    }
    let run = |iso: bool| {
        let p = theta_api::postflop::multiway::parse(&json!({
            "board": "Ks 7h 2d", "pot": 30, "ante": 0, "isomorphism": iso,
            "players": [
                {"name": "A", "stack": 40, "range": "77,22,A2s,QJs"},
                {"name": "B", "stack": 40, "range": "AA,AKs,KQs,22"},
                {"name": "C", "stack": 40, "range": "QQ,AQs,A2s,JTs"},
            ],
            "bets": {"flop": {"bet": [75], "raise": []}, "turn": {"bet": [], "raise": []}, "river": {"bet": [75], "raise": []}},
        }))
        .unwrap();
        let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 4 << 30).unwrap();
        for _ in 0..60 {
            g.iterate();
        }
        g
    };
    let (reduced, full) = (run(true), run(false));
    let rivers = |g: &Game| chance(&g.root).unwrap().children.iter().map(|t| chance(t).unwrap().cards.len()).sum::<usize>();
    let (a, b) = (reduced.exploitability(), full.exploitability());
    println!("3-way Ks7h2d: {} of {} runouts; EV and gain {a:?} against {b:?}", rivers(&reduced), rivers(&full));
    assert_eq!(rivers(&reduced), rivers(&full), "a rainbow flop has no twins");
    for p in 0..3 {
        assert!((a.0[p] - b.0[p]).abs() < 1e-3 && (a.1[p] - b.1[p]).abs() < 1e-3, "player {p}: {a:?} against {b:?}");
    }
}
