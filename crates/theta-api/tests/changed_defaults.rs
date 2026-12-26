//! A file holds what its solve used: a program whose every default is another (`theta_study::defaults::OTHERS`) opens it, reads the same from it and
//! solves on with the same numbers. Each spot leaves out what the program fills in. A program of its own: the defaults are the whole program's.

use serde_json::{json, Value};
use theta_study::defaults::use_others;

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

/// Spots by name: what each leaves to the program.
fn two_players() -> Vec<(&'static str, Value)> {
    let sized = json!({"bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}});
    let with = |more: Value| {
        let mut a = sized.clone();
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let pay = json!([50, 30, 20]);
    let seated = json!({"table_stacks": [400, 200, 900], "seats": [1, 2]});
    vec![
        ("bets, raises and the cap", json!({})),
        ("raises", with(json!({"stack": 900}))),
        ("the fine chip unit", with(json!({"pot": 5.5, "stack": 11.25}))),
        ("rake on folds", with(json!({"rake": {"fraction": 0.05}}))),
        ("the blinds and depth of FGS", with(json!({"equity": {"model": "fgs", "payouts": pay}, "table": seated}))),
        ("the small blind of FGS", with(json!({"equity": {"model": "fgs", "payouts": pay, "depth": 1}, "table": {"table_stacks": [400, 200, 900], "seats": [1, 2], "big_blind": 20}}))),
        ("the ICM method", with(json!({"equity": {"model": "mtt_icm", "payouts": pay, "other_stacks": vec![300; 120]}, "table": {"other_stacks": [400]}}))),
        ("the bounty's factor", with(json!({"equity": {"model": "icm", "payouts": pay, "bounty": {"type": "progressive", "bounties": [10, 20, 15]}}, "table": {"stacks": [200, 900], "other_stacks": [400]}}))),
        ("the steps of the continuation model", with(json!({"equity": {"model": "continuation", "payouts": [60, 40]}}))),
        ("folding charts and the deals counted", with(json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20}}))),
    ]
}

#[test]
fn a_file_opens_the_same_whatever_the_defaults_are() {
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("changed-defaults");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let mut wrong = vec![];
    for (i, (what, more)) in two_players().into_iter().enumerate() {
        let file = at(&format!("{i}.theta"));
        let mut a = json!({"board": "Kh9h5d2d", "pot": 100, "stack": 200, "oop_range": "QQ+,AKs,A5s", "ip_range": "QQ+,AKs", "max_iterations": 10, "accuracy": 0, "threads": 1, "device": "cpu", "save": file});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        use_others(false);
        call("postflop_solve", &a).unwrap_or_else(|e| panic!("{what}: {e}"));
        // What is read from it, and after ten more iterations.
        let read = || -> Result<Value, String> {
            let opened = call("postflop_load", &json!({"file": file, "handle": "x", "device": "cpu"}))?;
            let on = call("postflop_resolve", &json!({"handle": "x", "max_iterations": 10, "accuracy": 0}))?;
            Ok(json!([opened["game_value"], opened["exploitability"], opened["root"], on["results"]["game_value"], on["results"]["exploitability"]]))
        };
        let same = read().unwrap_or_else(|e| panic!("{what}: {e}"));
        if !use_others(true) {
            return; // (No debug assertions: nothing to change.)
        }
        match read() {
            Ok(v) if v == same => {}
            Ok(v) => wrong.push(format!("{what}: other numbers, and no word: {} for {}", v[0], same[0])),
            Err(e) => wrong.push(format!("{what}: {}", e.chars().take(160).collect::<String>())),
        }
        use_others(false);
        // The change is one: solved with the others the spot is another.
        use_others(true);
        a["save"] = json!(at("others.theta"));
        let others = call("postflop_solve", &a).unwrap_or_else(|e| panic!("{what}, the others: {e}"));
        use_others(false);
        assert_ne!((&others["game_value"], &others["exploitability"]), (&same[0], &same[1]), "{what}: the spot does not depend on it");
    }
    assert!(wrong.is_empty(), "{} of {} files depend on the defaults of the day:\n{}", wrong.len(), two_players().len(), wrong.join("\n"));
}
