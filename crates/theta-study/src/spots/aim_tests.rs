//! What a solve again goes to: every operation on an open spot, after saving and opening too (operations only, as a caller sees them).

use super::*;

/// A river two players solve to 0.05 % in an instant.
fn solved(h: &str, more: Value) -> Value {
    let mut a = json!({"board": "Ks7s2c4c9h", "pot": 100, "stack": 250, "oop_range": "TT+,AQs+,AQo+,KQs,A5s,87s", "ip_range": "99+,AJs+,KQs,AKo,87s,QJs", "bunching": "none",
        "bets": {"river": {"bet": "50,100", "raise": "60,a"}}, "device": "cpu", "threads": 1, "ante": 0, "handle": h, "accuracy": 0.05, "max_iterations": 5000});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    solve(&a).unwrap().json
}

fn call(op: &str, h: &str, more: Value) -> Output {
    let mut a = json!({"handle": h});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    match op {
        "postflop_lock" => lock(&a),
        "postflop_play_as_model" => as_model::run(&a),
        "postflop_ladder" => ladder::ladder(&a),
        "postflop_trust" => exploit::trust(&a),
        "postflop_resolve" => exploit::resolve_op(&a),
        other => panic!("{other}"),
    }
    .unwrap_or_else(|e| panic!("{op} {a}: {e}"))
}

fn nodelock() -> Value {
    json!({"line": "check", "strategy": {"all": [0.4, 0.3, 0.2, 0.1]}})
}

/// The run went to `target` and got there, by the largest gain; or it says that it did not.
fn went(what: &str, out: &Output, run: &Value, target: f64) {
    assert_eq!(run["target_exploitability_pct"], json!(target), "{what}: {run}");
    if run["exact_best_response"] == true {
        return;
    }
    let reached = run["converged"] == true;
    assert!(reached || out.text.contains("before the target"), "{what}: {}", out.text);
    assert!(out.text.contains(&format!("solved to {target} %")), "{what}: {}", out.text);
}

fn in_file(h: &str, path: &str) -> Value {
    saving::save_any(crate::parse(&json!({"handle": h, "save": path})).unwrap()).unwrap();
    if path.ends_with(".cfr") {
        return serde_json::from_str::<Value>(&std::fs::read_to_string(sidecar(path)).unwrap()).unwrap()["target"].clone();
    }
    theta_postflop::save::Index::read(&mut std::fs::File::open(path).unwrap()).unwrap().meta["settings"]["target"].clone()
}

#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn every_solve_again_goes_to_the_spots_own_accuracy() {
    let dir = theta_runtime::tempdir::TempDir::new("aim");
    for ending in ["", "theta", "cfr"] {
        let h = &format!("aim{ending}");
        solved(h, json!({}));
        if !ending.is_empty() {
            let path = dir.path().join(format!("a.{ending}")).display().to_string();
            assert_eq!(in_file(h, &path)["accuracy_pct"], 0.05);
            close(&json!({"handle": h})).unwrap();
            let opened = open(&json!({"file": path, "handle": h})).unwrap().json;
            assert_eq!(opened["target"], json!({"accuracy_pct": 0.05, "accuracy_of": "largest gain", "max_iterations": 5000, "from": "the solve's own"}));
            let again = open(&json!({"file": path, "resolve": true, "handle": "aim-again"})).unwrap();
            went(&format!("solve again, {ending}"), &again, &again.json["run"], 0.05);
            assert!(again.json["run"]["converged"] == true, "{}", again.json["run"]);
        }
        let run = |op: &str, more: Value| {
            let out = call(op, h, more);
            went(&format!("{ending} {op}"), &out, &out.json["run"], 0.05);
            assert_eq!(out.json["run"]["target_from"], "the solve's own", "{op}");
        };
        run("postflop_lock", nodelock());
        run("postflop_lock", json!({"undo": true}));
        run("postflop_lock", nodelock());
        run("postflop_resolve", json!({}));
        run("postflop_resolve", json!({"from_start": true}));
        let trusted = call("postflop_trust", h, json!({"trust": 0.5}));
        went("trust", &trusted, &trusted.json["points"][0], 0.05);
        call("postflop_trust", h, json!({}));
        run("postflop_lock", json!({"unlock_all": true}));
        let model = json!({"name": "m", "postflop": {"river": {"fold_to_bet": 0.6}}});
        run("postflop_play_as_model", json!({"model": model, "player": "ip"}));
        run("postflop_play_as_model", json!({"off": true}));
        let ladder = call("postflop_ladder", h, json!({"line": "check, bet 50", "leak": "overfold", "steps": [10], "keep_trees": false}));
        assert_eq!((&ladder.json["accuracy"], &ladder.json["max_iterations"], &ladder.json["accuracy_from"]), (&json!(0.05), &json!(5000), &json!("the solve's own")));
        shut(&[h, "aim-again"]);
    }
}

#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_named_accuracy_wins_and_is_the_spots_from_then_on() {
    let dir = theta_runtime::tempdir::TempDir::new("aim-named");
    let path = dir.path().join("a.theta").display().to_string();
    solved("aim-n", json!({}));
    let mut args = nodelock();
    (args["accuracy"], args["accuracy_of"]) = (json!(0.4), json!("mean gain"));
    let out = call("postflop_lock", "aim-n", args);
    assert_eq!((&out.json["run"]["target_exploitability_pct"], &out.json["run"]["target_from"]), (&json!(0.4), &json!("the call's")));
    let target = in_file("aim-n", &path);
    assert_eq!((&target["accuracy_pct"], &target["accuracy_of"], &target["max_iterations"], &target["time_limit_s"]), (&json!(0.4), &json!("mean gain"), &json!(5000), &Value::Null), "the last solve's");
    // Without a solve the strategies, and so the target, are the last solve's still.
    call("postflop_lock", "aim-n", json!({"line": "", "unlock": true, "accuracy": 0.01, "max_iterations": 0}));
    assert_eq!(in_file("aim-n", &path)["accuracy_pct"], 0.4);
    let on = call("postflop_resolve", "aim-n", json!({}));
    assert_eq!((&on.json["run"]["target_exploitability_pct"], &on.json["run"]["accuracy_of"]), (&json!(0.4), &json!("mean gain")));
    // The cap in the way: said.
    let short = call("postflop_resolve", "aim-n", json!({"accuracy": 1e-9, "max_iterations": 20}));
    assert!(short.text.contains("iteration limit reached before the target"), "{}", short.text);
    close(&json!({"handle": "aim-n"})).unwrap();
}

/// A spot that ran its iterations out goes to what it had reached, also from its file; one never solved to a new solve's default.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_spot_solved_by_iterations_goes_to_what_it_had_reached() {
    let dir = theta_runtime::tempdir::TempDir::new("aim-reached");
    let path = dir.path().join("a.theta").display().to_string();
    let first = solved("aim-r", json!({"accuracy": 0, "max_iterations": 200}));
    let reached = first["worst_gain"]["gain_pct"].as_f64().unwrap();
    let near = |x: &Value| (x.as_f64().unwrap() - reached).abs() < 1e-3;
    let said = in_file("aim-r", &path);
    assert!(said["accuracy_pct"] == 0.0 && near(&said["reached_pct"]), "{said}");
    let again = open(&json!({"file": path, "resolve": true, "handle": "aim-r2"})).unwrap().json;
    let run = call("postflop_lock", "aim-r", nodelock()).json["run"].clone();
    for run in [&run, &again["run"]] {
        assert!(near(&run["target_exploitability_pct"]) && run["target_from"] == "what the solve had reached", "{run}");
    }
    solved("aim-r", json!({"max_iterations": 0, "accuracy": 0}));
    let run = call("postflop_resolve", "aim-r", json!({})).json["run"].clone();
    assert_eq!(run["target_exploitability_pct"], json!(crate::mode::default_accuracy_pct(5)), "{run}");
    shut(&["aim-r", "aim-r2"]);
}

/// A file that does not say to what, by which rule or how far its solve went is refused, by the name of what is missing.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_file_without_its_target_is_refused() {
    let dir = theta_runtime::tempdir::TempDir::new("aim-missing");
    let path = dir.path().join("a.cfr").display().to_string();
    solved("aim-m", json!({}));
    in_file("aim-m", &path);
    let whole: Value = serde_json::from_str(&std::fs::read_to_string(sidecar(&path)).unwrap()).unwrap();
    for k in ["accuracy_of", "accuracy_pct", "max_iterations"] {
        let mut meta = whole.clone();
        meta["target"].as_object_mut().unwrap().remove(k);
        std::fs::write(sidecar(&path), meta.to_string()).unwrap();
        for resolve in [false, true] {
            let e = open(&json!({"file": path, "resolve": resolve})).err().unwrap();
            assert!(e.contains("does not say") && e.contains(k), "{e}");
        }
    }
    close(&json!({"handle": "aim-m"})).unwrap();
}

/// `postflop_load`, `.cfr` files too (parked for callers, `cfr_parked`).
fn open(args: &Value) -> Result<Output, String> {
    opening::load_any(crate::parse(args)?)
}

fn shut(handles: &[&str]) {
    handles.iter().for_each(|h| drop(close(&json!({"handle": h}))));
}

/// Around a lock of Pio's commands the gains count what the locked hands could win: a solve without a target there is not "reached" at 20 %.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_lock_of_pios_commands_leaves_no_accuracy_to_go_to() {
    solved("aim-p", json!({}));
    upi(&json!({"handle": "aim-p", "commands": ["lock_node r:0"]})).unwrap();
    let on = |more: Value| call("postflop_resolve", "aim-p", more).json["run"].clone();
    on(json!({"accuracy": 0, "max_iterations": 100}));
    let run = on(json!({}));
    assert_eq!((&run["target_exploitability_pct"], &run["target_from"]), (&json!(crate::mode::default_accuracy_pct(5)), &json!("a new solve's")), "{run}");
    shut(&["aim-p"]);
}

/// Trust the read says its target and every level that stopped before it, and so does switching it off with a solve.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn trust_says_every_level_that_stopped_before_its_target() {
    solved("aim-t", json!({}));
    call("postflop_lock", "aim-t", nodelock());
    let sweep = call("postflop_trust", "aim-t", json!({"sweep": [0.3, 0.6, 1], "accuracy": 1e-7, "max_iterations": 20}));
    for (level, point) in ["trust 30 %", "trust 60 %", "trust 100 %"].iter().zip(sweep.json["points"].as_array().unwrap()) {
        assert_eq!(point["converged"], false);
        assert!(sweep.text.contains(&format!("{level}: iteration limit reached before the target")), "{}", sweep.text);
    }
    assert_eq!(sweep.text.matches("solved to 0.0000001 %").count(), 1, "{}", sweep.text);
    let off = call("postflop_trust", "aim-t", json!({"accuracy": 1e-6, "max_iterations": 30}));
    assert!(off.json["run"]["converged"] == false && off.text.contains("solved to 0.000001 %") && off.text.contains("iteration limit reached before"), "{}", off.text);
    // Off without a solve has no target to say.
    assert_eq!(call("postflop_trust", "aim-t", json!({})).text, "trust the read: off");
    shut(&["aim-t"]);
}

/// A model that fixes all its player does is answered exactly: 0 % is not what the spot is solved to from then on.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn an_exact_answer_sets_no_target() {
    let r = solved("aim-e", json!({}));
    assert_eq!(r["run"]["target_exploitability_pct"], 0.05);
    let station = |more: Value| {
        let mut a = json!({"model": "station", "player": "ip"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call("postflop_play_as_model", "aim-e", a)
    };
    let exact = station(json!({"accuracy": 0}));
    assert_eq!((&exact.json["run"]["exact_best_response"], &exact.json["run"]["target_stays_pct"]), (&json!(true), &json!(0.05)), "{}", exact.json["run"]);
    assert!(exact.text.contains("the spot is solved again to 0.05 %"), "{}", exact.text);
    let off = call("postflop_play_as_model", "aim-e", json!({"off": true}));
    went("off", &off, &off.json["run"], 0.05);
    // A number the call names is the spot's, exact or not.
    station(json!({"accuracy": 0.2}));
    let off = call("postflop_play_as_model", "aim-e", json!({"off": true}));
    went("off", &off, &off.json["run"], 0.2);
    // A solve that ran its iterations out at 0 or beside it: the floor, said.
    let aim = Aim { accuracy: 0.0, max: 100, time_limit: None, reached: Some(3.5e-5) };
    assert_eq!(aim.goal(None, None, "Ks7s2c4c9h"), Goal { accuracy: FLOOR_PCT, max: 1200, from: LEAST });
    shut(&["aim-e"]);
}
