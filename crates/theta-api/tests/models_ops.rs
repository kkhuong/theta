//! Player models' operations through the API (refactor phase 4: were theta-api unit tests; the models are
//! theta-study's `models` now).

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};
use theta_preflop::hands::{class_weight, NUM_CLASSES as N};

fn tmp(dir: &TempDir) -> String {
    dir.file("models")
}

#[test]
fn create_edit_copy_delete() {
    let td = TempDir::new("models-crud");
    let d = tmp(&td);
    let c = |op: &str, a: Value| theta_api::call(op, &a);
    let list = c("model_list", json!({"dir": d})).unwrap().json;
    assert_eq!(list["models"].as_array().unwrap().len(), 4, "the four presets");
    let profile = json!({"description": "test", "preflop": {"BTN": {"rfi": {"raise": 0.5, "call": {"value": 0.1, "evidence": "measured", "n": 40}}}},
                         "postflop": {"flop": {"cbet": 0.8, "bet_size_pct": 66}}});
    let s = c("model_save", json!({"dir": d, "name": "villain 1", "profile": profile})).unwrap().json;
    assert_eq!(s["profile"]["preflop"]["BTN"]["rfi"]["raise"]["evidence"], "estimated");
    assert_eq!(s["profile"]["preflop"]["BTN"]["rfi"]["call"]["n"], 40);
    assert_eq!(s["evidence"]["measured"], 1);
    assert!(c("model_save", json!({"dir": d, "name": "villain 1", "profile": profile})).is_err(), "no silent overwrite");
    let mut edited = profile.clone();
    edited["postflop"]["flop"]["cbet"] = json!(0.6);
    c("model_save", json!({"dir": d, "name": "villain 1", "profile": edited, "overwrite": true})).unwrap();
    let g = c("model_get", json!({"dir": d, "name": "villain 1"})).unwrap().json;
    assert_eq!(g["profile"]["postflop"]["flop"]["cbet"]["value"], 0.6);
    assert!(g["profile"]["created"].is_string() && g["profile"]["updated"].is_string());
    c("model_copy", json!({"dir": d, "from": "nit", "to": "my nit"})).unwrap();
    let n = c("model_get", json!({"dir": d, "name": "my nit"})).unwrap().json;
    assert_eq!(n["profile"]["kind"], "custom");
    assert_eq!(c("model_list", json!({"dir": d})).unwrap().json["models"].as_array().unwrap().len(), 6);
    assert!(c("model_save", json!({"dir": d, "name": "nit", "profile": profile})).is_err(), "presets are read-only");
    assert!(c("model_delete", json!({"dir": d, "name": "nit"})).is_err());
    c("model_delete", json!({"dir": d, "name": "my nit"})).unwrap();
    assert!(c("model_get", json!({"dir": d, "name": "my nit"})).is_err());
    // Validation
    for bad in [json!({"preflop": {"XX": {"rfi": {"raise": 0.1}}}}), json!({"preflop": {"BTN": {"rfi": {"raise": 0.7, "call": 0.5}}}}),
                json!({"postflop": {"flop": {"cbet": 1.5}}}), json!({"postflop": {"flop": {"cbet": {"value": 0.5, "evidence": "measured"}}}})] {
        assert!(c("model_save", json!({"dir": d, "name": "bad", "profile": bad})).is_err(), "{bad}");
    }
}

// ---- models on preflop seats, preflop trust

fn hu() -> Value {
    // Heads-up, 20 bb, 1 bb ante paid by the big blind from his stack (bb_ante_first), chip EV,
    // a simple tree (2.5 bb opens, all-in re-raises, flats allowed).
    json!({"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
           "equity": {"model": "chip_ev"}, "iterations": 300,
           "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}})
}

fn strategies(r: &Value) -> Vec<Value> {
    r["nodes"].as_array().unwrap().iter().map(|n| n["actions"].clone()).collect()
}

#[test]
fn models_lock_the_seat_and_hit_the_numbers() {
    let mut a = hu();
    a["models"] = json!({"seats": {"SB": {"preflop": {"SB": {"rfi": {"raise": 0.3, "call": 0.2}}}}}});
    let r = theta_api::call("nash", &a).unwrap().json;
    let m = &r["models"];
    assert_eq!(m["seats"]["SB"]["model"], "inline");
    let rfi = m["nodes"].as_array().unwrap().iter().find(|n| n["spot"] == "rfi").unwrap();
    // The model's numbers as the seat's range takes them (the rest folds).
    assert!((rfi["frequencies"]["raise"].as_f64().unwrap() - 0.3).abs() < 1e-3, "{rfi}");
    assert!((rfi["frequencies"]["call"].as_f64().unwrap() - 0.2).abs() < 1e-3, "{rfi}");
    assert!((rfi["frequencies"]["fold"].as_f64().unwrap() - 0.5).abs() < 1e-3, "{rfi}");
    assert_eq!(rfi["targets"]["fold"]["evidence"], "estimated");
    // Decisions the model has nothing for play the equilibrium.
    assert!(m["nodes"].as_array().unwrap().iter().any(|n| n["evidence"] == "equilibrium"));
    // The node's strategy in the result is the model's.
    let first = &r["nodes"][0];
    assert_eq!(first["seat"], "SB");
}

#[test]
fn trust_one_is_the_locked_solve_and_zero_the_unlocked() {
    let model = json!({"preflop": {"any": {"rfi": {"raise": 0.15, "call": 0.0}, "limp_vs_raise": {"fold": 0.8}, "vs_3bet": {"fold": 0.7}}}});
    let mut locked = hu();
    locked["models"] = json!({"seats": {"SB": model}, "hero": "BB"});
    let locked_r = theta_api::call("nash", &locked).unwrap().json;
    let mut one = locked.clone();
    one["models"]["trust"] = json!(1.0);
    let one_r = theta_api::call("nash", &one).unwrap().json;
    assert_eq!(strategies(&locked_r), strategies(&one_r), "trust 1 = the locked solve");
    assert_eq!(locked_r["ev"], one_r["ev"]);

    let plain = theta_api::call("nash", &hu()).unwrap().json;
    let mut zero = locked.clone();
    zero["models"]["trust"] = json!(0.0);
    let zero_r = theta_api::call("nash", &zero).unwrap().json;
    assert_eq!(strategies(&plain), strategies(&zero_r), "trust 0 = the unlocked solve");
    assert_eq!(plain["ev"], zero_r["ev"]);

    let ro = &one_r["models"]["trust_readout"];
    let rz = &zero_r["models"]["trust_readout"];
    assert!(ro["ev_vs_read"].as_f64().unwrap() > rz["ev_vs_read"].as_f64().unwrap(), "the exploit earns more against the read: {ro} {rz}");
    assert!(rz["worst_case"].as_f64().unwrap() >= ro["worst_case"].as_f64().unwrap() - 1e-9, "and risks more: {ro} {rz}");
}

/// Models without raise corrections play exactly as before corrections existed: the results of
/// the build before them (commit 8849f60, `results/models_raise_2026-12-15/golden.py`), presets,
/// a VAULT model of version 1, locked and with trust, every class's strategy to the last bit. (The numbers are
/// of 2027-01-01, by Theta's own rules: the first ones were made by HRC's.)
#[test]
fn models_without_corrections_are_bit_identical() {
    let text = include_str!("data/models_v1.json");
    let cases: Value = serde_json::from_str(text).unwrap();
    for (name, case) in cases.as_object().unwrap() {
        let mut case = case.clone();
        seat_names::rename(&mut case, &["BU".to_string()], &["BTN".to_string()]);
        let mut r = theta_api::call_uncached("nash", &case["args"]).unwrap().json;
        // (How good it is was not said then.)
        r["nodes"].as_array_mut().unwrap().iter_mut().for_each(|n| drop(n.as_object_mut().unwrap().remove("quality")));
        // Both sides through the same parser (the fixture was written by Python's shortest repr).
        let now: Value = serde_json::from_str(&serde_json::to_string(&json!({"nodes": r["nodes"], "ev": r["ev"], "models": r["models"]})).unwrap()).unwrap();
        assert_eq!(now["ev"], case["ev"], "{name}: ev");
        assert_eq!(now["nodes"], case["nodes"], "{name}: strategies");
        assert_eq!(now["models"], case["models"], "{name}: models block");
    }
}

/// A BB model facing the SB's 2.5bb open, 20bb deep (raise to 2.5bb = 12.5 % of 20bb: size
/// 10-20 %, stack 20-35bb), with a correction table of one cell.
fn corrected_model(cell: Value, hands: Option<Value>) -> Value {
    let n = |x: f64, n: u64| json!({"value": x, "evidence": "measured", "n": n});
    let mut table = json!({"base": {"fold": n(0.5, 400), "call": n(0.3, 400), "raise": n(0.0, 400), "allin": n(0.2, 400)}, "cells": [cell]});
    if let Some(h) = hands {
        table["hands"] = h;
        table["hands_base"] = json!({"fold": n(0.5, 300), "call": n(0.3, 300), "raise": n(0.0, 300), "allin": n(0.2, 300)});
    }
    json!({"version": 2, "preflop": {"BB": {"vs_open": {"fold": n(0.5, 400), "call": n(0.3, 400), "raise": n(0.0, 400), "allin": n(0.2, 400)}}},
           "corrections": {"BB": {"vs_open": table}}})
}

/// The BB's decision facing the 2.5bb open (`full`: every class's strategy).
fn bb_vs_open(model: &Value) -> (Value, Value) {
    let mut a = hu();
    a["models"] = json!({"seats": {"BB": model}});
    a["full"] = json!(true);
    let r = theta_api::call("nash", &a).unwrap().json;
    let info = r["models"]["nodes"].as_array().unwrap().iter().find(|n| n["spot"] == "vs_open" && n["path"].as_str().unwrap().contains("R2.5")).unwrap().clone();
    let node = r["nodes"].as_array().unwrap().iter().find(|x| x["seat"] == "BB" && x["path"].as_str().unwrap_or("") == info["path"].as_str().unwrap()).unwrap().clone();
    (info, node)
}

#[test]
fn corrections_move_the_answer_the_measured_way() {
    let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 60});
    let f = |x: &Value, a: &str| x["frequencies"][a].as_f64().unwrap();
    let (plain, _) = bb_vs_open(&corrected_model(json!({"stack": "<12bb", "fold": n(0.9), "call": n(0.1)}), None));
    assert_eq!(plain["correction"]["applied"], false, "{plain}");
    assert_eq!(plain["correction"]["evidence"], "fallback");
    assert!((f(&plain, "fold") - 0.5).abs() < 1e-3, "{plain}");
    // Facing this raise at this depth the player folds more, calls less and jams less.
    let cell = json!({"stack": "20-35bb", "fold": n(0.7), "call": n(0.22), "raise": n(0.0), "allin": n(0.08)});
    let (corr, _) = bb_vs_open(&corrected_model(cell, None));
    let c = &corr["correction"];
    assert_eq!(c["applied"], true, "{corr}");
    assert_eq!(c["note"], "Corrected for this raise");
    assert_eq!(c["situation"]["raiser"], "SB");
    assert_eq!(c["situation"]["size"], "10-20%");
    assert_eq!(c["situation"]["stack"], "20-35bb");
    assert_eq!(c["evidence"], "measured");
    assert_eq!(c["n"], 60);
    assert!((f(&corr, "fold") - 0.7).abs() < 1e-3 && f(&corr, "fold") > f(&plain, "fold"), "fold up: {corr}");
    assert!((f(&corr, "call") - 0.22).abs() < 1e-3 && f(&corr, "call") < f(&plain, "call"), "call down: {corr}");
    assert!((f(&corr, "allin") - 0.08).abs() < 1e-3 && f(&corr, "allin") < f(&plain, "allin"), "jam down: {corr}");
    assert_eq!(corr["targets"]["fold"]["uncorrected"], 0.5);
    // The other way: this raiser at this size, more defence and more jams.
    let cell = json!({"raiser": "SB", "size": "10-20%", "fold": n(0.3), "call": n(0.4), "raise": n(0.0), "allin": n(0.3)});
    let (up, _) = bb_vs_open(&corrected_model(cell, None));
    assert_eq!(up["correction"]["cell"]["raiser"], "SB");
    assert!(f(&up, "fold") < f(&plain, "fold") && f(&up, "call") > f(&plain, "call") && f(&up, "allin") > f(&plain, "allin"), "{up}");
    // An edited model (estimated numbers) is corrected on top of the edit, the same way.
    let mut edited = corrected_model(json!({"stack": "20-35bb", "fold": n(0.7), "call": n(0.22), "raise": n(0.0), "allin": n(0.08)}), None);
    edited["preflop"]["BB"]["vs_open"] = json!({"fold": 0.4, "call": 0.4, "allin": 0.2});
    let (e, _) = bb_vs_open(&edited);
    assert!(f(&e, "fold") > 0.4 && f(&e, "call") < 0.4 && f(&e, "allin") < 0.2, "{e}");
}

#[test]
fn hand_rows_pick_which_hands_take_each_action() {
    let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 40});
    let cell = json!({"stack": "20-35bb", "fold": n(0.5), "call": n(0.3), "raise": n(0.0), "allin": n(0.2)});
    // Measured: offsuit trash jams far more than the base, pairs always call.
    let hands = json!([{"hand": "offsuit_other", "fold": n(0.3), "call": n(0.0), "raise": n(0.0), "allin": n(0.7)},
                       {"hand": "pair", "fold": n(0.0), "call": n(1.0), "raise": n(0.0), "allin": n(0.0)}]);
    let (without, plain) = bb_vs_open(&corrected_model(cell.clone(), None));
    let (with, node) = bb_vs_open(&corrected_model(cell, Some(hands)));
    for a in ["fold", "call", "allin"] {
        assert!((with["frequencies"][a].as_f64().unwrap() - without["frequencies"][a].as_f64().unwrap()).abs() < 2e-3, "totals kept, {a}: {with}");
    }
    assert_eq!(with["correction"]["hands"]["groups"].as_array().unwrap().len(), 2);
    let share = |node: &Value, start: &str, class: &str| -> f64 {
        node["actions"].as_array().unwrap().iter().filter(|x| x["action"].as_str().unwrap_or("").starts_with(start))
            .map(|x| x["strategy"][theta_preflop::hands::class_index(class).unwrap()].as_f64().unwrap_or(0.0)).sum()
    };
    // The group's share (all combos; the read reaches every hand here): offsuit trash jams far
    // more, its best hands first (least EV loss inside the group); every pair calls.
    let group = |node: &Value, start: &str, g: &str| -> f64 {
        let (mut s, mut w) = (0.0, 0.0);
        for c in (0..N).filter(|&c| theta_study::models::corrections::class_group(c) == g) {
            let name = theta_preflop::hands::class_name(c);
            s += class_weight(c) as f64 * share(node, start, &name);
            w += class_weight(c) as f64;
        }
        s / w
    };
    assert!(group(&node, "R", "offsuit_other") > group(&plain, "R", "offsuit_other") + 0.3, "offsuit trash jams: {node}");
    assert!(share(&node, "R", "K9o") >= share(&node, "R", "72o"), "the best of the group first");
    assert!(group(&node, "C", "pair") > 0.99, "pairs call: {node}");
}

#[test]
fn sweep_trades_exploit_for_safety() {
    let model = json!({"preflop": {"any": {"rfi": {"raise": 0.15, "call": 0.0}, "vs_3bet": {"fold": 0.8}}}});
    let mut hand = hu();
    hand["models"] = json!({"seats": {"SB": model}, "hero": "BB"});
    let r = theta_api::call("preflop_trust", &json!({"hand": hand, "sweep": [1.0, 0.5, 0.0]})).unwrap().json;
    let pts = r["points"].as_array().unwrap();
    assert_eq!(pts.len(), 3);
    let read: Vec<f64> = pts.iter().map(|p| p["ev_vs_read"].as_f64().unwrap()).collect();
    let worst: Vec<f64> = pts.iter().map(|p| p["worst_case"].as_f64().unwrap()).collect();
    assert!(read[0] >= read[1] - 1e-6 && read[1] >= read[2] - 1e-6, "{read:?}");
    assert!(worst[2] >= worst[1] - 1e-6 && worst[1] >= worst[0] - 1e-6, "{worst:?}");
    assert!(r["result"]["nodes"].is_array());
}

// ---- play as model postflop

#[test]
fn report_against_a_player_model() {
    let spot = json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK",
                      "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
                      "accuracy": 5, "max_iterations": 60, "threads": 2});
    let model = json!({"name": "always bets", "postflop": {"any": {"stab": 1.0, "cbet": 1.0, "lead": 1.0}}});
    let plain = theta_api::call("postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c"]})).unwrap().json;
    let r = theta_api::call("postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c"], "villain_model": {"model": model, "player": "ip"}})).unwrap().json;
    let row = &r["flops"][0];
    assert_eq!(row["villain_model"]["model"]["player"], "IP");
    let bet = |row: &Value| row["ip"]["actions_after_check"].as_array().unwrap().iter().filter(|a| a["key"].as_str().unwrap().starts_with("bet") || a["key"] == "allin").map(|a| a["frequency"].as_f64().unwrap()).sum::<f64>();
    assert!((bet(row) - 1.0).abs() < 1e-3, "IP bets always after a check: {}", row["ip"]);
    assert!(bet(&plain["flops"][0]) < 0.999, "the plain report is not the model");
    assert_eq!(r["villain_model"]["player"], "ip");
}

mod cfr_inside;
mod seat_names;

/// A report against a model: saved, loaded, saved and loaded again, its request runs the same report.
#[test]
fn a_saved_report_runs_again_against_the_same_model() {
    let call = |op: &str, a: Value| cfr_inside::call(op, &a).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    let d = theta_runtime::tempdir::TempDir::new("report-model-again");
    let spot = json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK", "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "50", "raise": ""}, "river": {"bet": "", "raise": ""}},
                      "accuracy": 5, "max_iterations": 40, "threads": 2, "settle": false});
    let model = json!({"name": "vault Bob", "kind": "vault", "postflop": {"any": {"stab": {"value": 0.33, "evidence": "measured", "n": 41}, "fold_to_bet": 0.6}}});
    let mut request = json!({"spot": spot, "flops": ["Kh7d2c", "9s8s4d"], "villain_model": {"model": model, "player": "ip"}});
    let first = call("postflop_report", request.clone());
    let decisions = |r: &Value| r["flops"].as_array().unwrap().iter().map(|f| f["villain_model"]["model"]["decisions"].as_u64().unwrap()).collect::<Vec<_>>();
    assert!(decisions(&first).iter().all(|&n| n > 0));
    let file = d.join("r.theta").to_string_lossy().into_owned();
    let mut flop = first.clone();
    for _ in 0..2 {
        call("postflop_report_save", json!({"path": file, "flop": flop, "request": request, "overwrite": true}));
        let loaded = call("postflop_report_load", json!({"path": file}));
        (flop, request) = (loaded["flop"].clone(), loaded["request"].clone());
        assert_eq!(decisions(&flop), decisions(&first));
    }
    request["refresh"] = json!(true);
    request["spot"]["threads"] = json!(2);
    let again = call("postflop_report", request.clone());
    assert_eq!(decisions(&again), decisions(&first));
    for (a, b) in again["flops"].as_array().unwrap().iter().zip(first["flops"].as_array().unwrap()) {
        for k in ["flop", "oop", "ip", "exploitability_pct", "iterations"] {
            assert_eq!(a[k], b[k], "{k}");
        }
    }
    // A model without a number is no model.
    request["villain_model"]["model"] = json!({"postflop": {}});
    let e = theta_api::call("postflop_report", &request).map(|_| ()).unwrap_err();
    assert!(e.contains("no postflop number"), "{e}");
}

fn river_spot(handle: &str) {
    theta_api::call("postflop_solve", &json!({
        "handle": handle, "board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40,
        "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9,98", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s",
        "bets": {"river": {"bet": "50,100", "raise": "100"}}, "cap": 2, "accuracy": 0.2, "max_iterations": 400,
    })).unwrap();
}

/// The model's name goes with the file and is shown when it is opened; where it came from does not; a file saved again keeps it.
#[test]
fn a_file_knows_the_model_by_its_name() {
    let td = TempDir::new("model-names");
    river_spot("named");
    let call = |op: &str, a: Value| theta_api::call(op, &a).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    for (i, (name, shown)) in [(json!("Hero's\u{7} pool"), json!("Hero's pool")), (Value::Null, Value::Null)].into_iter().enumerate() {
        let mut profile = json!({"source": {"path": "a source"}, "postflop": {"any": {"fold_to_bet": 0.4}}});
        if !name.is_null() {
            profile["name"] = name;
        }
        call("postflop_play_as_model", json!({"handle": "named", "model": profile, "player": "ip", "max_iterations": 20}));
        let (one, two) = (td.file(&format!("{i}a.theta")), td.file(&format!("{i}b.theta")));
        call("postflop_save", json!({"handle": "named", "save": one}));
        let mut from = one;
        for next in [Some(two), None] {
            let opened = call("postflop_load", json!({"file": from, "handle": "opened"}));
            let model = call("postflop_locks", json!({"handle": "opened"}))["model"].clone();
            assert_eq!((&model["model"], &model["from_file"], &model["player"]), (&shown, &json!(true), &json!("IP")), "{model}");
            let said = opened.to_string();
            assert!(said.contains(if shown.is_null() { "plays as a player model here" } else { "Hero's pool" }) && !said.contains("a source"), "{said}");
            if let Some(next) = next {
                call("postflop_save", json!({"handle": "opened", "save": next}));
                from = next;
            }
        }
    }
}

#[test]
fn play_as_model_locks_and_trust_reads_it() {
    let h = "model-test-river";
    river_spot(h);
    let profile = json!({"postflop": {"any": {"stab": 0.9, "cbet": 0.9, "lead": 0.9, "fold_to_bet": 0.2, "raise_vs_bet": 0.0, "bet_size_pct": 100}}});
    let r = theta_api::call("postflop_play_as_model", &json!({"handle": h, "model": profile, "player": "ip", "max_iterations": 400, "accuracy": 0.2})).unwrap().json;
    assert!(r["model"]["decisions"].as_u64().unwrap() >= 2, "{r}");
    // IP's decision after a check: bets 90 % of his range, all on the pot-size bet.
    let n = theta_api::call("postflop_node", &json!({"handle": h, "line": "c"})).unwrap().json;
    let freq = |label: &str| n["actions"].as_array().unwrap().iter().find(|a| a["label"].as_str().unwrap().starts_with(label)).map(|a| a["frequency"].as_f64().unwrap()).unwrap_or(0.0);
    assert!((freq("Bet 20") - 0.9).abs() < 0.01, "{n}");
    assert!(freq("Bet 10") < 1e-6);
    // The locks list carries the model; trust the read takes it as the read.
    let l = theta_api::call("postflop_locks", &json!({"handle": h})).unwrap().json;
    assert_eq!(l["model"]["player"], "IP");
    let locked_ev = r["results"]["game_value"]["oop"].as_f64().unwrap();
    let t1 = theta_api::call("postflop_trust", &json!({"handle": h, "trust": 1.0, "max_iterations": 400, "accuracy": 0.2})).unwrap().json;
    assert_eq!(t1["hero"], "OOP");
    let p1 = &t1["points"][0];
    assert!((p1["ev_vs_read"].as_f64().unwrap() - locked_ev).abs() < 0.05, "trust 1 = the locked solve: {p1} vs {locked_ev}");
    // Off: the spot is free again.
    theta_api::call("postflop_play_as_model", &json!({"handle": h, "off": true, "max_iterations": 0})).unwrap();
    assert!(theta_api::call("postflop_locks", &json!({"handle": h})).unwrap().json["model"].is_null());
    theta_api::call("postflop_close", &json!({"handle": h})).unwrap();
}

/// A trust in quotes was full trust, without a word.
#[test]
fn a_trust_of_another_kind_is_refused() {
    let hand = |trust: Value| json!({"stacks": [10, 10], "models": {"hero": "BB", "trust": trust}});
    for (call, says) in [
        (json!({"hand": hand(json!(1)), "trust": "0.5"}), "trust must be a number, not the text \"0.5\": write 0.5"),
        (json!({"hand": hand(json!(1)), "sweeps": true}), "unknown field `sweeps`"),
        (json!({"hand": hand(json!(1)), "sweep": "all"}), "sweep must be true or false or a list"),
        (json!({"hand": hand(json!("0.5"))}), "hand.models.trust must be a number"),
    ] {
        let e = theta_api::call("preflop_trust", &call).unwrap_err();
        assert!(e.contains(says), "{call}: {e}");
    }
}
