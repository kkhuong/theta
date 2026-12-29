//! 2-way postflop through the JSON API (`postflop_*`, `upi`): small river and turn spots that
//! solve in well under a second, checked against theta-upi run directly.

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};
use theta_pio::{Outcome, Session};

/// The polar river of tools/upi-harness/scripts/river_polar.upi.
fn river() -> Value {
    json!({
        "board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100,
        "oop_range": "KK,65s", "ip_range": "QQ",
        "bets": {"river": {"bet": "100", "raise": ""}},
        "threads": 1, "accuracy": 0, "max_iterations": 300,
    })
}

mod cfr_inside;

fn call(op: &str, args: Value) -> Value {
    cfr_inside::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// Runs a UPI script in a fresh theta-upi session and returns all replies.
fn upi_direct(script: &str) -> String {
    let mut s = Session::new();
    let mut out = String::new();
    for line in script.lines() {
        if let Outcome::Reply(t) = s.execute(line) {
            out.push_str(&t);
        }
    }
    out
}

fn value_after(text: &str, key: &str) -> f64 {
    text.lines().filter_map(|l| l.strip_prefix(key)).last().unwrap().trim().parse().unwrap()
}

#[test]
fn river_solve_matches_theta_upi() {
    let mut args = river();
    args["handle"] = json!("river-x");
    // Pio's algorithm as theta-upi runs it: the same numbers as the theta-upi program.
    args["algorithm"] = json!("auto");
    let r = call("postflop_solve", args);
    assert_eq!(r["algorithm"], "pio");
    assert_eq!(r["handle"], "river-x");
    assert_eq!(r["iterations"], 300);
    let (oop, ip) = (f(&r["game_value"]["oop"]), f(&r["game_value"]["ip"]));
    assert!((oop + ip - 100.0).abs() < 0.01, "{oop} + {ip}");
    // OOP has nuts or air against a bluff catcher: it wins well over half the pot.
    assert!(oop > 60.0 && oop < 70.0, "{oop}");

    // The same spot, 300 iterations in one go, through theta-upi.
    let direct = upi_direct(
        "set_threads 1\nset_range OOP KK,65s\nset_range IP QQ\nset_board KcQd7h4s2c\nset_pot 0 0 100\nset_eff_stack 100\n\
         set_bet_sizes oop,river,bet,100\nset_bet_sizes oop,river,raise,\nset_bet_sizes ip,river,bet,100\nset_bet_sizes ip,river,raise,\n\
         build_tree\ngo 300 steps\nwait_for_solver\ncalc_results\n",
    );
    assert!((value_after(&direct, "EV OOP:") - oop).abs() < 1e-3, "{direct}");
    assert!((value_after(&direct, "EV IP:") - ip).abs() < 1e-3, "{direct}");
    assert!((value_after(&direct, "Exploitable for:") - f(&r["exploitability"])).abs() < 1e-3, "{direct}");
    // theta's fast kernel (the default) converges to the same game value.
    let fast = call("postflop_solve", json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ",
        "bets": {"river": {"bet": "100", "raise": ""}}, "threads": 1, "accuracy": 0.1, "max_iterations": 3000}));
    assert_eq!(fast["algorithm"], "theta");
    assert!(f(&fast["exploitability_pct"]) <= 0.1, "{fast}");
    assert!((f(&fast["game_value"]["oop"]) - oop).abs() < 0.5 + f(&r["exploitability"]), "{} vs {oop}", fast["game_value"]["oop"]);
    call("postflop_close", json!({"handle": fast["handle"]}));

    // The root: OOP checks or bets; KK always bets for value at equilibrium? It bets mostly.
    let root = &r["root"];
    assert_eq!(root["type"], "decision");
    assert_eq!(root["player"], "OOP");
    let actions = root["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 2);
    let freq: f64 = actions.iter().map(|a| f(&a["frequency"])).sum();
    assert!((freq - 1.0).abs() < 1e-6);
    assert!(root["grid"]["KK"]["strategy"].is_array());
    assert!(root["grid"]["65s"].is_object());
    assert!(root["grid"]["QQ"].is_null());
    // The player's EV at the root, from per-hand EVs, is the game value.
    assert!((f(&root["players"]["oop"]["ev"]) - oop).abs() < 0.01, "{}", root["players"]["oop"]);
    assert!((f(&root["players"]["ip"]["ev"]) - ip).abs() < 0.01, "{}", root["players"]["ip"]);

    // Every combo of the grid adds up: KK 6 combos minus board blockers (Kc): 3.
    assert!((f(&root["grid"]["KK"]["combos"]) - 3.0).abs() < 1e-6);

    // The node after a bet: IP calls or folds QQ (Qd on board: 3 combos).
    let n = call("postflop_node", json!({"handle": "river-x", "line": "bet", "hands": true}));
    assert_eq!(n["path"], "r:0:b100");
    assert_eq!(n["player"], "IP");
    assert_eq!(n["to_call"], 100.0);
    let labels: Vec<&str> = n["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap()).collect();
    assert_eq!(labels, ["fold", "call"]);
    assert_eq!(n["hands"].as_array().unwrap().len(), 3);
    // Line forms: Pio path, all-in word, the size by % of the pot.
    for line in ["r:0:b100", "allin", "bet 100", "b100", "bet 90%"] {
        assert_eq!(call("postflop_node", json!({"handle": "river-x", "line": line}))["path"], "r:0:b100", "{line}");
    }
    let end = call("postflop_node", json!({"handle": "river-x", "line": "check, check"}));
    assert_eq!(end["type"], "end");
    let err = theta_api::call("postflop_node", &json!({"handle": "river-x", "line": "bet, raise"})).unwrap_err();
    assert!(err.contains("choices"), "{err}");
    let err = theta_api::call("postflop_node", &json!({"handle": "nope", "line": ""})).unwrap_err();
    assert!(err.contains("no postflop spot"), "{err}");
    call("postflop_close", json!({"handle": "river-x"}));
}

#[test]
fn hrc_ranges_and_accuracy_stop() {
    let mut args = river();
    args["oop_range"] = json!("KK, 65s:1.0");
    args["ip_range"] = json!("[100]QQ[/100]");
    args["accuracy"] = json!(5.0);
    args["max_iterations"] = json!(5000);
    let r = call("postflop_solve", args);
    assert!(f(&r["exploitability_pct"]) <= 5.0);
    assert!(r["run"]["converged"] == true);
    assert!(f(&r["iterations"]) < 5000.0);
    assert!((f(&r["root"]["players"]["ip"]["combos"]) - 3.0).abs() < 1e-6);
    call("postflop_close", json!({"handle": r["handle"]}));
}

#[test]
fn turn_spot_chance_nodes_and_lock() {
    let args = json!({
        "board": "Kh7d2c5s", "pot": 100, "ante": 0, "stack": 150,
        "oop_range": "AA,KK,AK,KQs,QJs,JTs,T9s,98s,76s", "ip_range": "QQ-88,AQ,KQ,KJs,QJs,JTs",
        "bets": {"turn": {"bet": "50", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
        "threads": 2, "accuracy": 1.0, "max_iterations": 200, "handle": "turn-x",
    });
    let r = call("postflop_solve", args);
    assert!((f(&r["game_value"]["oop"]) + f(&r["game_value"]["ip"]) - 100.0).abs() < 0.05);
    let chance = call("postflop_node", json!({"handle": "turn-x", "line": "check, check"}));
    assert_eq!(chance["type"], "chance");
    assert_eq!(chance["cards"].as_array().unwrap().len(), 48);
    let river = call("postflop_node", json!({"handle": "turn-x", "line": "x, x, Ah"}));
    assert_eq!(river["type"], "decision");
    assert_eq!(river["board"], "Kh7d2c5sAh");
    assert_eq!(river["path"], "r:0:c:c:Ah");
    let facing = call("postflop_node", json!({"handle": "turn-x", "line": "x, x, Ah, bet 75"}));
    assert_eq!(facing["player"], "IP");

    // Lock OOP's turn to check everything: OOP cannot do better than before.
    let before = f(&r["game_value"]["oop"]);
    let acts = r["root"]["actions"].as_array().unwrap();
    let check_at = acts.iter().position(|a| a["action"] == "check").unwrap();
    let all: Vec<f64> = (0..acts.len()).map(|k| if k == check_at { 1.0 } else { 0.0 }).collect();
    let l = call("postflop_lock", json!({"handle": "turn-x", "line": "", "strategy": {"all": all}, "max_iterations": 100}));
    let root = &l["node"];
    assert_eq!(root["locked"], true);
    let actions = root["actions"].as_array().unwrap();
    let check = actions.iter().position(|a| a["action"] == "check").unwrap();
    assert_eq!(check, check_at, "{actions:?}");
    assert!((f(&actions[check]["frequency"]) - 1.0).abs() < 1e-3, "{actions:?}");
    let after = f(&l["after"]["game_value"]["oop"]);
    assert!(after <= before + 0.5, "locking OOP to check gained: {before} -> {after}");
    // A wrong number of frequencies is refused.
    assert!(theta_api::call("postflop_lock", &json!({"handle": "turn-x", "line": "", "strategy": {"AA": [1]}})).is_err());
    call("postflop_close", json!({"handle": "turn-x"}));
}

#[test]
fn save_load_and_upi() {
    let dir = TempDir::new("postflop");
    let file = dir.join("river.cfr");
    let mut args = river();
    args["save"] = json!(file.to_string_lossy());
    args["handle"] = json!("river-save");
    let r = call("postflop_solve", args);
    assert!(file.exists());
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "river-loaded"}));
    assert_eq!(l["board"], "KcQd7h4s2c");
    assert_eq!(l["pot"], 100.0);
    assert_eq!(l["root"]["actions"].as_array().unwrap().len(), 2);
    // Solved again from the settings: by what the file ran its iterations out to (`accuracy` 0), with the same value of the game.
    let again = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "river-again", "resolve": true}));
    let run = &again["run"];
    assert!(run["target_from"] == "what the solve had reached" && run["converged"] == true, "{run}");
    assert!((f(&again["game_value"]["oop"]) - f(&r["game_value"]["oop"])).abs() < 2.0 * (f(&r["exploitability"]) + f(&again["exploitability"])), "{again}");
    // A node of the saved file without a handle.
    let n = call("postflop_node", json!({"file": file.to_string_lossy(), "line": "bet"}));
    assert_eq!(n["player"], "IP");

    // upi: a new session, then commands in an open spot's session.
    let u = call("upi", json!({"commands": "set_range OOP AA\nis_ready\nnot_a_command"}));
    let replies = u["replies"].as_array().unwrap();
    assert_eq!(replies.len(), 3);
    assert!(replies[1]["reply"].as_str().unwrap().starts_with("is_ready ok!"));
    let u = call("upi", json!({"handle": "river-save", "commands": ["show_children r:0", "calc_results"]}));
    assert!(u["replies"][0]["reply"].as_str().unwrap().contains("r:0:b100"));
    assert_eq!(u["errors"], 0);
    // keep: a session built by UPI commands, then read with postflop_node.
    let u = call("upi", json!({"keep": true, "commands": "set_range OOP KK,65s\nset_range IP QQ\nset_board KcQd7h4s2c\nset_pot 0 0 100\nset_eff_stack 100\nset_bet_sizes oop,river,bet,100\nbuild_tree\ngo 50 steps\nwait_for_solver"}));
    let h = u["handle"].as_str().unwrap().to_string();
    let n = call("postflop_node", json!({"handle": h, "line": ""}));
    assert_eq!(n["player"], "OOP");
    assert_eq!(n["board"], "KcQd7h4s2c");
    for h in ["river-save", "river-loaded", "river-again", h.as_str()] {
        call("postflop_close", json!({"handle": h}));
    }
}

#[test]
fn cash_presets_equity_models_and_satellites() {
    // A cash preset fills rake and limits; a max bet above the stack does not bind.
    let mut args = river();
    args["cash"] = json!("wa-1-3");
    let r = call("postflop_solve", args);
    // 10% rake up to 5 takes from the winner: the two game values add up to less than the pot.
    let total = f(&r["game_value"]["oop"]) + f(&r["game_value"]["ip"]);
    assert!(total < 99.0 && total > 94.0, "{total}");
    call("postflop_close", json!({"handle": r["handle"]}));
    // The same rake as nash's chip_ev rake.
    let mut args = river();
    args["equity"] = json!({"model": "chip_ev", "rake": {"fraction": 0.1, "cap": 5}});
    let r2 = call("postflop_solve", args);
    assert!((f(&r2["game_value"]["oop"]) - f(&r["game_value"]["oop"])).abs() < 1e-9);
    call("postflop_close", json!({"handle": r2["handle"]}));
    // A live cap: the 100 bet becomes a 50 bet.
    let mut args = river();
    args["caps"] = json!({"max_bet": 50});
    let capped = call("postflop_solve", args);
    let tokens: Vec<&str> = capped["root"]["actions"].as_array().unwrap().iter().map(|a| a["token"].as_str().unwrap()).collect();
    assert!(tokens.contains(&"b50") && !tokens.contains(&"b100"), "{tokens:?}");
    call("postflop_close", json!({"handle": capped["handle"]}));
    let mut args = river();
    args["equity"] = json!({"model": "satellite", "seats": 1, "seat_value": 100, "milestone": {"target": 5000}});
    // Milestone satellites value the river like any payout model (a stack at the target wins a seat).
    let m = call("postflop_solve", args);
    assert_eq!(m["units"], "payouts");
    call("postflop_close", json!({"handle": m["handle"]}));
}

#[test]
fn nash_satellite_is_icm_with_flat_seats() {
    let base = json!({"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20});
    let mut a = base.clone();
    a["equity"] = json!({"model": "satellite", "seats": 2, "seat_value": 100, "extra": [10]});
    let mut b = base;
    b["equity"] = json!({"model": "icm", "payouts": [100, 100, 10]});
    let (a, b) = (call("nash", a), call("nash", b));
    assert!(!a["ev"].is_null(), "{a}");
    assert_eq!(a["ev"], b["ev"]);
}

#[test]
fn gtow_ranges() {
    let g = call("gtow_range", json!({"range": {"text": "KK,65s:0.5,AsKd"}}));
    assert!((f(&g["combos"]) - 9.0).abs() < 1e-9, "{}", g["combos"]);
    assert_eq!(g["weights"].as_array().unwrap().len(), 1326);
    assert!(theta_api::call("gtow_range", &json!({"range": {}})).is_err());
    // The same spot with the ranges as GTO Wizard sources and as text.
    let mut a = river();
    a["oop_range"] = json!({"gtow": {"text": "KK,65s"}});
    a["ip_range"] = json!({"combos": call("gtow_range", json!({"range": {"text": "QQ"}}))["weights"]});
    let (x, y) = (call("postflop_solve", a), call("postflop_solve", river()));
    assert!((f(&x["game_value"]["oop"]) - f(&y["game_value"]["oop"])).abs() < 1e-9);
    for h in [&x["handle"], &y["handle"]] {
        call("postflop_close", json!({"handle": h}));
    }
}

#[test]
fn lock_forms_compare_and_list() {
    let mut args = river();
    args["handle"] = json!("lock-forms");
    let r = call("postflop_solve", args);
    let acts = r["root"]["actions"].as_array().unwrap().clone();
    let bet = acts.iter().position(|a| a["action"] == "bet").unwrap();
    let freq = |n: &Value, k: usize| f(&n["actions"][k]["frequency"]);
    // Overall frequency, filled by EV: OOP bets 30% of its range.
    let l = call("postflop_lock", json!({"handle": "lock-forms", "line": "", "frequency": {"action": "bet", "frequency": 0.3}, "max_iterations": 50}));
    assert!((freq(&l["node"], bet) - 0.3).abs() < 0.01, "{}", l["node"]["actions"]);
    assert!(l["compare"]["actions"][bet]["frequency"]["change"].is_number());
    assert!(l["compare"]["game_value"]["ip"]["change"].is_number());
    assert_eq!(call("postflop_locks", json!({"handle": "lock-forms"}))["locked"], json!(["r:0"]));
    // A range per action: KK bets, 65s checks.
    let l = call("postflop_lock", json!({"handle": "lock-forms", "line": "", "ranges": {"bet 100": "KK", "check": "65s"}, "max_iterations": 50}));
    assert!((f(&l["node"]["grid"]["KK"]["strategy"][bet]) - 1.0).abs() < 1e-3);
    assert!(f(&l["node"]["grid"]["65s"]["strategy"][bet]) < 1e-3);
    // Unlock, then a partial lock: KK always checks, 65s free.
    let u = call("postflop_lock", json!({"handle": "lock-forms", "line": "", "unlock": true, "max_iterations": 50}));
    assert_eq!(u["locked"], json!([]));
    let mut check_only = vec![0.0; acts.len()];
    check_only[1 - bet] = 1.0;
    let p = call("postflop_lock", json!({"handle": "lock-forms", "line": "", "strategy": {"KK": check_only}, "partial": true, "max_iterations": 100}));
    assert_eq!(p["lock"], "partial");
    assert!(f(&p["node"]["grid"]["KK"]["strategy"][bet]) < 1e-3, "{}", p["node"]["grid"]);
    assert!(theta_api::call("postflop_lock", &json!({"handle": "lock-forms", "line": "", "frequency": {"action": "fold", "frequency": 0.5}})).is_err());
    call("postflop_close", json!({"handle": "lock-forms"}));
}

#[test]
fn estimate_first() {
    let mut args = river();
    args["estimate_only"] = json!(true);
    let e = call("postflop_solve", args);
    assert_eq!(e["estimate_only"], true);
    let est = &e["estimate"];
    for k in ["memory_bytes", "est_seconds", "est_iterations", "threads", "method"] {
        assert!(!est[k].is_null(), "{k}: {est}");
    }
    assert_eq!(est["fits_in_memory"], true);
    assert!(f(&est["est_seconds_range"][1]) >= f(&est["est_seconds_range"][0]));
    // A memory limit below the tree is refused before solving.
    let mut args = river();
    args["memory_mb"] = json!(0.0);
    let mut big = args.clone();
    big["board"] = json!("Kh7d2c5s");
    big["oop_range"] = json!("AA-22,AK-A2");
    big["ip_range"] = json!("AA-22,AK-A2");
    assert!(theta_api::call("postflop_solve", &big).unwrap_err().contains("memory limit"));
    // A solve under a control reports the estimate in its progress and in run.estimate.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let s2 = seen.clone();
    let control = theta_api::control::Control {
        progress: Some(std::sync::Arc::new(move |p: &Value| s2.lock().unwrap().push(p.clone()))),
        ..Default::default()
    };
    let r = theta_api::control::call_with("postflop_solve", &river(), control).unwrap().json;
    assert!(r["run"]["estimate"]["est_seconds"].is_number(), "{}", r["run"]);
    assert!(seen.lock().unwrap().iter().any(|p| p["estimate"]["memory_bytes"].is_number()));
    call("postflop_close", json!({"handle": r["handle"]}));
}

#[test]
fn multiway_through_the_api() {
    let spot = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 40, "range": "KK,QQ,AK,65s"},
            {"name": "B", "stack": 100, "range": "AA,KK,AK,KQ"},
            {"name": "C", "stack": 70, "range": "QQ,TT,AQ,KJ"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true}, "iterations": 100, "threads": 1,
    });
    let mut est = spot.clone();
    est["estimate_only"] = json!(true);
    let e = call("postflop_solve_multiway", est);
    assert!(e["est_seconds"].is_number() && e["fits_in_memory"] == true, "{e}");
    let r = call("postflop_solve_multiway", spot);
    let players = r["players"].as_array().unwrap();
    assert_eq!(players.len(), 3);
    // Chip EV: net chips over the players add up to the pot.
    let total: f64 = players.iter().map(|p| f(&p["ev"])).sum();
    assert!((total - 30.0).abs() < 0.5, "{total}");
    assert!(theta_api::call("postflop_solve_multiway", &json!({})).unwrap_err().contains("missing field"));
}


/// The river polar spot with three players left (the third has 150) and two prizes: ICM makes
/// the caller of an all-in tighter than chip EV; a knockout bounty of 0 is ICM; a bounty on the
/// short stack makes the covering player call wider.
#[test]
fn tournament_payoffs() {
    let spot = |equity: Value| {
        let mut a = river();
        a["accuracy"] = json!(0.2);
        a["max_iterations"] = json!(3000);
        a["equity"] = equity;
        a["table"] = json!({"stacks": [100, 100], "other_stacks": [150]});
        call("postflop_solve", a)
    };
    let call_freq = |r: &Value| {
        let n = call("postflop_node", json!({"handle": r["handle"], "line": "bet"}));
        let k = n["actions"].as_array().unwrap().iter().position(|a| a["action"] == "call").unwrap();
        f(&n["actions"][k]["frequency"])
    };
    let chips = spot(json!({"model": "chip_ev"}));
    let icm = spot(json!({"model": "icm", "payouts": [50, 50]}));
    assert_eq!(icm["units"], "payouts");
    let ko0 = spot(json!({"model": "icm", "payouts": [50, 50], "bounty": {"type": "knockout", "amount": 0}}));
    let ko = spot(json!({"model": "icm", "payouts": [50, 50], "bounty": {"type": "knockout", "amount": 40}}));
    let (c, i, z, k) = (call_freq(&chips), call_freq(&icm), call_freq(&ko0), call_freq(&ko));
    assert!(i < c - 0.05, "ICM calls less than chip EV: {i} vs {c}");
    assert!((z - i).abs() < 0.02, "KO 0 is ICM: {z} vs {i}");
    assert!(k > i + 0.05, "a bounty makes IP call wider: {k} vs {i}");
    // Values are in payout units: the two players' equities with the third player's share make 100.
    let total = f(&icm["game_value"]["oop"]) + f(&icm["game_value"]["ip"]);
    assert!(total > 50.0 && total < 100.0, "{total}");
    for r in [&chips, &icm, &ko0, &ko] {
        call("postflop_close", json!({"handle": r["handle"]}));
    }
    // The satellite shorthand is ICM with flat seats.
    let sat = spot(json!({"model": "satellite", "seats": 2, "seat_value": 50}));
    assert!((call_freq(&sat) - i).abs() < 0.02);
    call("postflop_close", json!({"handle": sat["handle"]}));
}

#[test]
fn nash_monte_carlo_estimate_has_time() {
    let e = call("nash", json!({"stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
        "iterations": 2_000_000, "threads": 1, "estimate_only": true,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0]},
        "postflop": {"type": "basic"}}));
    let est = &e["estimate"];
    assert!(f(&est["est_seconds"]) > 1.0 && f(&est["memory_bytes"]) > 0.0, "{est}");
    assert_eq!(est["fits_in_memory"], true);
}

/// Under ICM the stop rule and the reported % use the $ value of the pot, node EVs are in $, and
/// sizes that whole chips would move are played exactly.
#[test]
fn icm_units_and_rounding() {
    let r = call("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20,
        "oop_range": "QQ+,AK,KQ,K7,77,22,55,T8s,86s", "ip_range": "TT+,AK,KJ,KT,A9s+,QJs,JTs",
        "bets": {"river": {"bet": "75", "raise": "a"}}, "equity": {"model": "icm", "payouts": [50, 30, 20]},
        "table": {"stacks": [30, 30], "other_stacks": [40]}, "accuracy": 0.5, "max_iterations": 2000, "threads": 1}));
    assert_eq!(r["units"], "payouts");
    let pv = f(&r["pot_value"]);
    assert!(pv > 1.0 && pv < 20.0, "{pv}");
    assert!((f(&r["exploitability_pct"]) - f(&r["exploitability"]) / pv * 100.0).abs() < 1e-9);
    assert!(f(&r["exploitability_pct"]) <= 0.5 || r["iterations"] == 2000, "{r}");
    // 75% of a 10-chip pot is played exactly (the tree is built in hundredths of a chip).
    let tokens: Vec<&str> = r["root"]["actions"].as_array().unwrap().iter().map(|a| a["token"].as_str().unwrap()).collect();
    assert!(tokens.contains(&"b7.50"), "{tokens:?}");
    // Node and action EVs are in the game's units under ICM.
    assert_eq!(r["root"]["ev_units"], "payout");
    let root_ev = f(&r["root"]["players"]["oop"]["ev"]);
    assert!((root_ev - f(&r["game_value"]["oop"])).abs() < 0.05, "{root_ev} vs {}", r["game_value"]);
    call("postflop_close", json!({"handle": r["handle"]}));
}

// ------------------------------------------------------------ suit-isomorphic trees

/// The same spot solved on the suit-isomorphic tree (the default) and on the full tree.
fn iso_and_full(spot: Value, iso: &str, full: &str) -> (Value, Value) {
    let mut a = spot.clone();
    a["handle"] = json!(iso);
    let ri = call("postflop_solve", a);
    let mut b = spot;
    b["handle"] = json!(full);
    b["isomorphic"] = json!(false);
    let rf = call("postflop_solve", b);
    (ri, rf)
}

fn close_to(a: &Value, b: &Value, tol: f64, what: &str) {
    match (a, b) {
        (Value::Number(_), Value::Number(_)) => {
            assert!((f(a) - f(b)).abs() <= tol * (1.0 + f(a).abs().max(f(b).abs())), "{what}: {a} vs {b}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{what}: lengths");
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                close_to(p, q, tol, &format!("{what}[{i}]"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, p) in x {
                if k == "handle" || k == "results" {
                    continue;
                }
                close_to(p, &y[k], tol, &format!("{what}.{k}"));
            }
        }
        _ => assert_eq!(a, b, "{what}"),
    }
}

/// Every reader of a node agrees between the two builds: actions, frequencies, EVs, equities,
/// ranges and per-hand rows (`hands`). `tol` is relative (1 + |value|).
fn same_node(iso: &str, full: &str, line: &str, tol: f64) -> Value {
    let a = call("postflop_node", json!({"handle": iso, "line": line, "hands": true}));
    let b = call("postflop_node", json!({"handle": full, "line": line, "hands": true}));
    close_to(&a, &b, tol, line);
    a
}

/// The readers on the reduced tree against the same solve expanded to the full tree
/// (`expand_isomorphic` copies every left-out runout from its twin; a UPI command that walks
/// nodes expands): the same numbers up to summation order.
fn readers_match_the_expanded_tree(handle: &str, lines: &[&str]) {
    let node = |line: &str| call("postflop_node", json!({"handle": handle, "line": line, "hands": true}));
    let reduced: Vec<Value> = lines.iter().map(|l| node(l)).collect();
    assert_eq!(reduced[0]["results"]["isomorphic"], true);
    let u = call("upi", json!({"handle": handle, "commands": ["show_strategy r:0"]}));
    assert_eq!(u["errors"], 0);
    let expanded: Vec<Value> = lines.iter().map(|l| node(l)).collect();
    assert_eq!(expanded[0]["results"]["isomorphic"], false, "a UPI node command expands the tree");
    for ((a, b), line) in reduced.iter().zip(&expanded).zip(lines) {
        close_to(a, b, 1e-6, line);
    }
}

#[test]
fn isomorphic_monotone_flop_matches_the_full_tree() {
    let spot = json!({
        "board": "Ks7s2s", "pot": 100, "ante": 0, "stack": 150,
        "oop_range": "AA,KK,77,AK,KQ,AQs,QJs,JTs,T9s,65s", "ip_range": "QQ-88,AK,KQ,KJs,AJs,QJs,JTs",
        "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}},
        "cap": 1, "threads": 2, "accuracy": 0, "max_iterations": 60,
    });
    let (ri, rf) = iso_and_full(spot.clone(), "mono-iso", "mono-full");
    assert_eq!(ri["isomorphic"], true);
    assert_eq!(rf["isomorphic"], false);
    assert!(f(&ri["tree"]["memory_mb"]) * 2.5 < f(&rf["tree"]["memory_mb"]), "{} vs {}", ri["tree"], rf["tree"]);
    for k in ["game_value", "best_response", "exploitability"] {
        close_to(&ri[k], &rf[k], 1e-3, k);
    }
    close_to(&ri["root"], &rf["root"], 1e-3, "root");

    // A deal lists every card; every turn card reads the same, the ones left out of the tree
    // (their twins answer) included; down to a river decision through two left-out cards.
    let deal = same_node("mono-iso", "mono-full", "check, check", 1e-3);
    assert_eq!(deal["cards"].as_array().unwrap().len(), 49);
    for card in ["Ah", "Ad", "Ac", "As", "9h", "9c"] {
        same_node("mono-iso", "mono-full", &format!("check, check, {card}"), 1e-3);
    }
    same_node("mono-iso", "mono-full", "bet, call, Qd, check", 1e-3);
    same_node("mono-iso", "mono-full", "bet, call, Qd, check, bet", 1e-3);
    same_node("mono-iso", "mono-full", "check, check, 3c, check, check, 4d", 1e-3);
    same_node("mono-iso", "mono-full", "check, check, 3c, check, check, 4d, bet", 1e-3);
    let end = same_node("mono-iso", "mono-full", "bet, f", 1e-3);
    assert_eq!(end["type"], "end");
    let still = call("postflop_node", json!({"handle": "mono-iso", "line": ""}));
    assert_eq!(still["results"]["isomorphic"], true, "queries keep the reduced tree");
    // The same solve read before and after expanding it: the readers themselves are exact.
    let mut x = spot.clone();
    x["handle"] = json!("mono-x");
    call("postflop_solve", x);
    readers_match_the_expanded_tree(
        "mono-x",
        &["", "check", "check, check", "check, check, Ah", "check, check, Ad", "check, check, Ac", "bet, call, Qd, check, bet",
          "check, check, 3c, check, check, 4d", "check, check, 3c, check, check, 4h, bet", "check, check, 3h, bet, call, 4c"],
    );
    call("postflop_close", json!({"handle": "mono-x"}));

    // A suit-symmetric lock (every hand checks at the root) keeps the reduced tree.
    let acts = ri["root"]["actions"].as_array().unwrap();
    let check_at = acts.iter().position(|a| a["action"] == "check").unwrap();
    let all: Vec<f64> = (0..acts.len()).map(|k| if k == check_at { 1.0 } else { 0.0 }).collect();
    let lock = json!({"line": "", "strategy": {"all": all, "AA": [0.5, 0.5]}, "accuracy": 0, "max_iterations": 40});
    let mut li = lock.clone();
    li["handle"] = json!("mono-iso");
    let mut lf = lock;
    lf["handle"] = json!("mono-full");
    let (a, b) = (call("postflop_lock", li), call("postflop_lock", lf));
    assert_eq!(a["after"]["isomorphic"], true, "a symmetric lock keeps the reduced tree");
    close_to(&a["after"]["game_value"], &b["after"]["game_value"], 1e-3, "after symmetric lock");
    close_to(&a["node"], &b["node"], 1e-3, "locked root");
    same_node("mono-iso", "mono-full", "check, check, Ad", 1e-3);

    // A lock on one turn card (a card the tree left out): the full tree is built, same results.
    let line = "check, check, Ad";
    let n = call("postflop_node", json!({"handle": "mono-full", "line": line}));
    let k = n["actions"].as_array().unwrap().len();
    let lock = json!({"line": line, "strategy": {"all": (0..k).map(|i| if i == 0 { 1.0 } else { 0.0 }).collect::<Vec<f64>>()}, "accuracy": 0, "max_iterations": 40});
    let mut li = lock.clone();
    li["handle"] = json!("mono-iso");
    let mut lf = lock;
    lf["handle"] = json!("mono-full");
    let (a, b) = (call("postflop_lock", li), call("postflop_lock", lf));
    assert_eq!(a["after"]["isomorphic"], false, "a lock on one runout builds the full tree");
    close_to(&a["after"]["game_value"], &b["after"]["game_value"], 1e-3, "after runout lock");
    close_to(&a["node"], &b["node"], 1e-3, "locked turn node");
    same_node("mono-iso", "mono-full", "check, check, Ah", 1e-3);
    let unlocked = call("postflop_lock", json!({"handle": "mono-iso", "line": line, "unlock": true, "max_iterations": 0}));
    assert_eq!(unlocked["locked"].as_array().unwrap().len(), 1);
    for h in ["mono-iso", "mono-full"] {
        call("postflop_close", json!({"handle": h}));
    }
}

#[test]
fn isomorphic_two_tone_turn_matches_the_full_tree_and_saves() {
    let spot = json!({
        "board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 200,
        "oop_range": "AA,KK,77,55,AK,KQ,AQs,QJs,JTs,65s,64s", "ip_range": "QQ-88,AK,KQ,KJs,AJs,QJs,JTs,A5s",
        "bets": {"turn": {"bet": "50", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
        "threads": 2, "accuracy": 0, "max_iterations": 80,
    });
    let (ri, rf) = iso_and_full(spot, "tt-iso", "tt-full");
    assert_eq!(ri["isomorphic"], true);
    assert!(f(&ri["tree"]["memory_mb"]) < f(&rf["tree"]["memory_mb"]));
    for k in ["game_value", "best_response", "exploitability"] {
        close_to(&ri[k], &rf[k], 1e-3, k);
    }
    // Diamonds and clubs are interchangeable: one of each pair of river cards is left out.
    for card in ["Ad", "Ac", "3d", "3c", "Ah", "As"] {
        same_node("tt-iso", "tt-full", &format!("check, check, {card}"), 1e-3);
        same_node("tt-iso", "tt-full", &format!("bet 50, call, {card}, bet 75"), 1e-3);
    }
    readers_match_the_expanded_tree(
        "tt-iso",
        &["", "check, check", "check, check, Ad", "check, check, Ac", "bet 50, call, 3c", "bet 50, call, 3c, bet 75", "bet 50, call, 3d, bet 75", "bet 50, allin"],
    );
    // The estimate is the reduced tree's, and a solve that needs only it fits a limit the full
    // tree would not.
    let est = |iso: bool| {
        let r = call("postflop_solve", json!({"board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "AA,KK,AK", "ip_range": "QQ,AQ",
            "isomorphic": iso, "estimate_only": true}));
        r["estimate"].clone()
    };
    let (ei, ef) = (est(true), est(false));
    assert_eq!(ei["isomorphic"], true);
    assert!(f(&ei["memory_bytes"]) < f(&ef["memory_bytes"]), "{ei} vs {ef}");
    assert_eq!(ei["memory_bytes_full_tree"], ef["memory_bytes"]);

    // Save writes the full tree (expanded first) and it loads back with the same results.
    let dir = TempDir::new("iso");
    let file = dir.join("turn.cfr");
    let s = call("postflop_save", json!({"handle": "tt-iso", "save": file.to_string_lossy()}));
    assert_eq!(s["file"], file.to_string_lossy().as_ref());
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "tt-loaded"}));
    assert_eq!(l["board"], "Ks7s2h5h");
    // The same file as saving the full-tree solve: the runouts read the same. (A loaded .cfr
    // gives the solved strategies within its 16-bit precision since the fix of 2026-12-14,
    // tests/native_saves.rs; theta's own .theta save is exact.)
    let file_full = dir.join("turn_full.cfr");
    call("postflop_save", json!({"handle": "tt-full", "save": file_full.to_string_lossy()}));
    call("postflop_load", json!({"file": file_full.to_string_lossy(), "handle": "tt-loaded-full"}));
    for line in ["check, check", "check, check, Ac", "check, check, Ad", "bet 50", "bet 50, call, 3c"] {
        same_node("tt-loaded", "tt-loaded-full", line, 1e-3);
    }
    let n = call("postflop_node", json!({"handle": "tt-loaded", "line": "check, check, Ac"}));
    assert_eq!(n["type"], "decision");
    // upi in the spot's session sees the full tree.
    let u = call("upi", json!({"handle": "tt-iso", "commands": ["show_children r:0:c:c", "calc_results"]}));
    assert_eq!(u["errors"], 0);
    assert_eq!(u["replies"][0]["reply"].as_str().unwrap().lines().filter(|l| !l.trim().is_empty()).count(), 48);
    for h in ["tt-iso", "tt-full", "tt-loaded", "tt-loaded-full"] {
        call("postflop_close", json!({"handle": h}));
    }
}

/// `cfr_variant` and `prune` reach theta's kernel: every variant solves the polar river to the
/// same game value; Pio's algorithms refuse them.
#[test]
fn kernel_options_solve_the_same_spot() {
    let base = |extra: Value| {
        let mut a = json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ",
            "bets": {"river": {"bet": "100", "raise": ""}}, "threads": 2, "accuracy": 0.3, "max_iterations": 3000});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        let r = call("postflop_solve", a);
        call("postflop_close", json!({"handle": r["handle"]}));
        r
    };
    let reference = base(json!({}));
    for v in ["dcfr-g3", "dcfr-g4", "dcfr-pf", "linear", "dcfr+", "pcfr+", "pdcfr+"] {
        for prune in [false, true] {
            let r = base(json!({"cfr_variant": v, "prune": prune}));
            assert!(f(&r["exploitability_pct"]) <= 0.3, "{v}: {r}");
            let d = (f(&r["game_value"]["oop"]) - f(&reference["game_value"]["oop"])).abs();
            assert!(d < 0.6, "{v} prune {prune}: value differs by {d}");
        }
    }
    // auto is what no choice runs, and the run says which that was; without sums it is dcfr+.
    let auto = base(json!({"cfr_variant": "auto"}));
    assert_eq!((&auto["run"]["cfr_variant"], &auto["game_value"]), (&json!("dcfr"), &reference["game_value"]));
    assert_eq!(base(json!({"cfr_variant": "auto", "low_memory": true}))["run"]["cfr_variant"], "dcfr+");
    // The other averaging weights: the same value; a save opens with its own weight and storage without sums refuses them.
    for v in ["dcfr-g3", "dcfr-g4"] {
        let r = base(json!({"cfr_variant": v}));
        assert_eq!(r["run"]["cfr_variant"], v);
        assert!(f(&r["exploitability_pct"]) <= 0.3 && (f(&r["game_value"]["oop"]) - f(&reference["game_value"]["oop"])).abs() < 0.6, "{v}: {r}");
        for low in [json!({"low_memory": true}), json!({"storage": "compact"})] {
            let mut a = json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ", "cfr_variant": v});
            a.as_object_mut().unwrap().extend(low.as_object().unwrap().clone());
            assert!(theta_api::call("postflop_solve", &a).is_err(), "{a}");
        }
    }
    let bad = theta_api::call("postflop_solve", &json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ",
        "bets": {"river": {"bet": "100", "raise": ""}}, "algorithm": "auto", "prune": true}));
    assert!(bad.is_err());
    assert!(theta_api::call("postflop_solve", &json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ",
        "cfr_variant": "vanilla"})).is_err());
}

/// Experiment E2 / E3 options: the new CFR variants and low-memory solving (no strategy sums,
/// the last iterate) solve the same spot; node reads, a lock and a native save work in low memory.
#[test]
fn e2_variants_and_low_memory_solve_the_same_spot() {
    let args = |extra: Value| {
        let mut a = json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s,AQ", "ip_range": "QQ,AK,JTs",
            "bets": {"river": {"bet": "100", "raise": ""}}, "threads": 2, "accuracy": 0.2, "max_iterations": 3000});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    let reference = call("postflop_solve", args(json!({"handle": "e3-ref"})));
    let value = f(&reference["game_value"]["oop"]);
    for v in ["sapcfr+", "apcfr+", "apdcfr+", "sapdcfr+", "iro-prm+"] {
        let r = call("postflop_solve", args(json!({"cfr_variant": v})));
        assert!(f(&r["exploitability_pct"]) <= 0.2, "{v}: {r}");
        assert!((f(&r["game_value"]["oop"]) - value).abs() < 0.6, "{v}: {r}");
        call("postflop_close", json!({"handle": r["handle"]}));
    }
    let low = call("postflop_solve", args(json!({"low_memory": true, "handle": "e3-low"})));
    assert!(f(&low["exploitability_pct"]) <= 0.2, "{low}");
    assert_eq!(low["run"]["estimate"]["low_memory"], true, "{low}");
    assert!((f(&low["game_value"]["oop"]) - value).abs() < 0.6, "{low}");
    // The node readers see the last iterate, close to DCFR's average strategy.
    let a = call("postflop_node", json!({"handle": "e3-low", "line": ""}));
    let b = call("postflop_node", json!({"handle": "e3-ref", "line": ""}));
    assert_eq!(a["actions"].as_array().unwrap().len(), b["actions"].as_array().unwrap().len());
    // A native save and load of a low-memory spot.
    let dir = TempDir::new("e3");
    let file = dir.join("low.theta");
    call("postflop_save", json!({"handle": "e3-low", "save": file.to_string_lossy()}));
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "e3-loaded"}));
    assert_eq!(l["board"], "KcQd7h4s2c");
    // Non-clipping variants are refused with low memory.
    assert!(theta_api::call("postflop_solve", &args(json!({"low_memory": true, "cfr_variant": "dcfr"}))).is_err());
    assert!(theta_api::call("postflop_solve", &args(json!({"low_memory": true, "cfr_variant": "dcfr-g4"}))).is_err());
    for h in ["e3-ref", "e3-low", "e3-loaded"] {
        call("postflop_close", json!({"handle": h}));
    }
}

/// `storage: "compact"` (speed pass 2026-12-17: 8-bit river regrets, no sums): solves a turn spot to the same
/// accuracy as f32 storage with about the same value, reads nodes on the turn and the river, reports its estimate,
/// saves and loads natively, and is refused with a non-clipping variant.
#[test]
fn compact_storage_solves_reads_and_saves() {
    let args = |extra: Value| {
        let mut a = json!({"board": "Kh7d2c5s", "pot": 100, "ante": 0, "stack": 150,
            "oop_range": "AA,KK,AK,KQs,QJs,JTs,T9s,98s,76s", "ip_range": "QQ-88,AQ,KQ,KJs,QJs,JTs",
            "bets": {"turn": {"bet": "50", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
            "threads": 2, "accuracy": 0.3, "max_iterations": 2000});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    let reference = call("postflop_solve", args(json!({"handle": "cmp-ref"})));
    let c = call("postflop_solve", args(json!({"storage": "compact", "handle": "cmp-c"})));
    assert!(f(&c["exploitability_pct"]) <= 0.3, "{c}");
    assert_eq!(c["run"]["estimate"]["storage"], "compact", "{c}");
    assert!(f(&c["run"]["estimate"]["memory_bytes"]) < f(&reference["run"]["estimate"]["memory_bytes"]), "{c}");
    // Both within 0.3 % of the pot of the equilibrium: their values within 0.6 % of each other.
    assert!((f(&c["game_value"]["oop"]) - f(&reference["game_value"]["oop"])).abs() < 0.6, "{c} vs {reference}");
    for line in ["", "x, x, Ah", "x, x, Ah, bet 75"] {
        let a = call("postflop_node", json!({"handle": "cmp-c", "line": line}));
        let b = call("postflop_node", json!({"handle": "cmp-ref", "line": line}));
        assert_eq!(a["actions"].as_array().unwrap().len(), b["actions"].as_array().unwrap().len(), "{line}");
    }
    let dir = TempDir::new("compact");
    let file = dir.join("c.theta");
    call("postflop_save", json!({"handle": "cmp-c", "save": file.to_string_lossy()}));
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "cmp-loaded"}));
    assert_eq!(l["board"], "Kh7d2c5s");
    assert!(theta_api::call("postflop_solve", &args(json!({"storage": "compact", "cfr_variant": "dcfr"}))).is_err());
    assert!(theta_api::call("postflop_solve", &args(json!({"storage": "compact", "cfr_variant": "dcfr-g4"}))).is_err());
    assert!(theta_api::call("postflop_solve", &args(json!({"storage": "f16"}))).is_err());
    for h in ["cmp-ref", "cmp-c", "cmp-loaded"] {
        call("postflop_close", json!({"handle": h}));
    }
}

/// Both players can only hold the last two kings, so no hand is ever dealt and every EV is 0 / 0: refused, on the
/// reduced and on the full tree (theta-pio itself still builds such a tree, as PioSOLVER does).
#[test]
fn ranges_without_a_deal_are_refused() {
    for isomorphic in [true, false] {
        let mut a = river();
        a["board"] = json!("Kc Kd 7h 4s 2c");
        a["oop_range"] = json!("KK");
        a["ip_range"] = json!("KK");
        a["isomorphic"] = json!(isomorphic);
        let e = theta_api::call("postflop_solve", &a).expect_err("an error");
        assert!(e.to_string().contains("can be dealt"), "{e}");
    }
}
