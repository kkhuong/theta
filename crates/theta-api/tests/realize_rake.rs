//! Rake after the flop in `nash` with `postflop: realization`: the flop solves are raked as the hand is (a pot that
//! saw the flop is raked, fold or showdown, up to the hand's cap), so the players' postflop values no longer add up
//! to the pot. Until 2026-12-22 the flops were solved without rake and the chip-share step forced their sum to zero.

use serde_json::{json, Value};

fn nash(args: &Value) -> Value {
    theta_api::call("nash", args).unwrap().json
}

/// The measurement for the record (results/realize_rake_2026-12-22): 6-max 100bb cash, `RAKE=fraction,cap` (cap in
/// big blinds), the frequencies of the first decisions with exact flop values. Run by hand:
/// `RAKE=0.05,0.6 cargo test --profile fast-test -p theta-api --test realize_rake -- --ignored --nocapture measure`.
#[test]
#[ignore = "a measurement, minutes"]
fn measure_six_max_raked() {
    let rake: Vec<f64> = std::env::var("RAKE").unwrap_or("0.05,0.6".into()).split(',').map(|x| x.parse().unwrap()).collect();
    let args = json!({
        "stacks": [100, 100, 100, 100, 100, 100], "big_blind": 1, "small_blind": 0.5, "ante": 0,
        "engine": "monte_carlo", "iterations": 3_000_000, "seed": 11, "threads": 0, "cache": false,
        "tree": {"type": "general"},
        "equity": {"model": "chip_ev", "rake": {"fraction": rake[0], "cap": rake[1], "type": "no_flop_no_drop"}},
        "postflop": {"type": "realization", "flops": 4, "rounds": 2, "max_spots": 6, "max_iterations": 40, "cache_dir": ""},
    });
    let out = nash(&args);
    for n in out["nodes"].as_array().unwrap() {
        let depth = n["path"].as_str().unwrap_or("").matches(',').count();
        if n["type"] != "decision" || depth > 2 {
            continue;
        }
        let acts: Vec<String> = n["actions"].as_array().unwrap().iter().map(|a| format!("{}:{:.3}", a["action"].as_str().unwrap_or(""), a["frequency"].as_f64().unwrap_or(0.0))).collect();
        println!("MEASURE {} {} {}", n["seat"].as_str().unwrap_or(""), n["path"], acts.join(" "));
    }
    println!("MEASURE ev {}", out["ev"]);
}

fn heads_up(postflop: Value) -> Value {
    json!({
        "stacks": [25, 25], "big_blind": 1, "small_blind": 0.5, "ante": 0,
        "engine": "monte_carlo", "iterations": 20000, "seed": 3, "threads": 1, "cache": false,
        "tree": {"type": "general"},
        "equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 10, "type": "no_flop_no_drop"}},
        "postflop": postflop,
    })
}

/// The exact flop solves of a raked game are raked: the check-down pays 5 % of the pot, and betting after the flop
/// pays more (bigger pots), so the two players' mean shares of the pot add up to less than the pot, and less after
/// betting than checked down. (Until 2026-12-22 both added up to the whole pot.)
#[test]
fn raked_flop_solves_pay_the_rake() {
    let out = nash(&heads_up(json!({"type": "realization", "flops": 1, "rounds": 1, "max_spots": 1, "max_iterations": 20, "cache_dir": "",
        "bets": {"flop": [75], "turn": [], "river": [], "raise": [], "allin": true, "cap": 1}})));
    let ends = out["realization"]["rounds"][0]["ends"].as_array().unwrap();
    let end = ends.iter().find(|e| e["source"] == "solved").expect("a solved end");
    let sum = |k: &str| end[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>();
    let (down, post) = (sum("checkdown"), sum("postflop"));
    assert!(down < 0.97, "the check-down pays the rake: the shares add up to {down}");
    assert!(post < down - 0.005, "betting after the flop pays more rake: {post} against {down} checked down");
    assert!(out["realization"].get("warning").is_none());
}

/// The leaf nets were trained without rake: a raked game valued by them says so, loudly, and is not refused.
#[test]
fn a_raked_leafnet_solve_warns_that_its_flops_are_unraked() {
    let out = nash(&heads_up(json!({"type": "leafnet", "rounds": 1, "cache_dir": ""})));
    let w = out["realization"]["warning"].as_str().expect("a warning");
    assert!(w.contains("unraked net") && out["realization"]["text"].as_str().unwrap().contains("WARNING"), "{w}");
}
