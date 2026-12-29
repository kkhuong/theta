//! Every way to a spot from a file gives the spot a plain opening gives: compared field by field.

use super::*;

/// What a spot has beside its numbers.
fn fields(h: &str) -> Value {
    let list = locks_list(h);
    let spot = get(h).unwrap();
    let mut s = spot.lock().unwrap();
    if s.spilled.is_some() {
        s.reload().unwrap();
    }
    // (All that is kept, by itself; without the reader's machine, and where the last solve arrived: a solve again arrives elsewhere.)
    let mut kept = s.kept.clone();
    kept.typed.iter_mut().for_each(|a| a.without_machine());
    kept.target.aim.reached = None;
    let mut kept = json!(kept);
    ["iterations"].iter().for_each(|k| drop(kept.as_object_mut().unwrap().shift_remove(*k)));
    let mut notes = s.file_notes.clone();
    notes.sort();
    let mut locks = s.engine.locked_paths().unwrap();
    locks.sort();
    json!({
        "locks": locks.iter().map(|p| json!([p, format!("{:?}", s.engine.lock_at(p).unwrap())])).collect::<Vec<_>>(), "incentives": s.nodelocks.incentives,
        "chip": list["model"], "trust": s.engine.trust().unwrap().map(|t| format!("{t:?}")), "edits": list["edits"], "guessed": s.nodelocks.guessed, "notes": notes,
        "pot": s.pot, "stack": s.stack, "tree_stack": s.tree_stack, "board": s.board, "general": s.general, "fast": s.fast, "built": s.built, "study": s.study_of, "kept": kept,
    })
}

fn locks_list(h: &str) -> Value {
    lock::locks(&json!({"handle": h})).unwrap().json
}

fn differ(what: &str, a: &Value, b: &Value, but: &[&str]) -> Vec<String> {
    let keys = a.as_object().unwrap().keys().filter(|k| !but.contains(&k.as_str()) && a[*k] != b[*k]);
    keys.map(|k| format!("{what}, {k}:\n  opened {}\n  here   {}", a[k], b[k])).collect()
}

#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn every_way_to_a_spot_from_a_file_gives_the_same_spot() {
    let dir = theta_runtime::tempdir::TempDir::new("ways-in");
    let mut bad = vec![];
    for trust in [false, true] {
        let file = dir.path().join(format!("a{trust}.theta")).display().to_string();
        let on = |more: Value| {
            let mut a = json!({"handle": "ways"});
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            a
        };
        solve(&on(json!({"board": "Ks7s2c4c9h", "pot": 100, "stack": 250, "ante": 0, "oop_range": "TT+,AQs+,87s", "ip_range": "99+,AJs+,KQs", "bunching": "none", "device": "cpu", "threads": 1,
            "bets": {"river": {"bet": "50", "raise": "60"}}, "accuracy": 0.2, "max_iterations": 3000, "accuracy_of": "mean gain", "check_every": 20})))
        .unwrap();
        lock(&on(json!({"line": "bet 50", "strategy": {"all": [0.4, 0.4, 0.1, 0.1]}}))).unwrap_or_else(|_| lock(&on(json!({"line": "bet 50", "strategy": {"all": [0.4, 0.4, 0.2]}}))).unwrap());
        ladder::call("postflop_ladder", &on(json!({"line": "check, bet 50", "leak": "overfold", "steps": [10], "keep_trees": false}))).unwrap().unwrap();
        as_model::run(&on(json!({"model": {"name": "my villain", "postflop": {"river": {"fold_to_bet": 0.6}}}, "player": "oop", "fit": "scale"}))).unwrap();
        if trust {
            exploit::call("postflop_trust", &on(json!({"trust": 0.6, "hero": "ip"}))).unwrap().unwrap();
        }
        save(&json!({"handle": "ways", "save": file})).unwrap();
        load(&json!({"file": file, "handle": "ways-plain"})).unwrap();
        let plain = fields("ways-plain");
        assert!(plain["chip"]["model"] == "my villain" && plain["kept"]["ladders"].as_array().unwrap().len() == 1 && (plain["trust"].is_null() != trust), "{plain}");

        // Solved again: with "off" it knows whose nodelocks to take away, and its own file names the model.
        load(&json!({"file": file, "handle": "ways-again", "resolve": true})).unwrap();
        bad.extend(differ("resolve", &plain, &fields("ways-again"), &[]));
        let second = dir.path().join("second.theta").display().to_string();
        save(&json!({"handle": "ways-again", "save": second})).unwrap();
        load(&json!({"file": second, "handle": "ways-second"})).unwrap();
        bad.extend(differ("the file of a spot solved again", &plain, &fields("ways-second"), &[]));
        if !trust {
            assert!(as_model::run(&json!({"handle": "ways-again", "off": true})).unwrap().json["removed"].as_u64() > Some(0));
        }
        // An answer of the solve cache; a file named in place of a handle.
        load_cached(&json!({"file": file, "handle": "ways-cached"})).unwrap();
        bad.extend(differ("the solve cache", &plain, &fields("ways-cached"), &[]));
        let (key, _) = spot_for(&None, &Some(file.clone())).unwrap();
        bad.extend(differ("a file in place of a handle", &plain, &fields(&key), &[]));
        // Set aside and read back: as it was, its undo too. A ladder's copy (its notes are the first opening's).
        let before = fields("ways");
        get("ways").unwrap().lock().unwrap().spill().unwrap();
        bad.extend(differ("set aside", &before, &fields("ways"), &[]));
        let (copy, _, _) = ladder::private_copy(&mut get("ways-plain").unwrap().lock().unwrap()).unwrap();
        register(Some("ways-copy".into()), copy);
        bad.extend(differ("a private copy", &plain, &fields("ways-copy"), &["chip"]));
        for h in ["ways", "ways-plain", "ways-again", "ways-second", "ways-cached", "ways-copy", &key] {
            close(&json!({"handle": h})).unwrap();
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every field a spot keeps, set to something else than a new spot's, is the same by every way back. A new field of `Kept` that is not set here fails.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn every_kept_field_comes_back() {
    let dir = theta_runtime::tempdir::TempDir::new("kept");
    let file = dir.path().join("kept.theta").display().to_string();
    let on = |more: Value| {
        let mut a = json!({"handle": "kept"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let call = json!({"board": "Ks7s2c4c9h", "pot": 100, "stack": 250, "ante": 3, "ante_type": "bb_ante_first", "big_blind": 20, "small_blind": 10, "oop_range": "TT+,AQs+,87s", "ip_range": "99+,AJs+,KQs", "bunching": "none",
        "device": "cpu", "threads": 1, "bets": {"river": {"bet": "50", "raise": "60"}}, "accuracy": 0.3, "max_iterations": 2100, "time_limit": 600, "accuracy_of": "mean gain", "check_every": 20, "check_timing": "fixed",
        "spike_guard": true, "spike_grace": 0.4});
    solve(&on(call)).unwrap();
    ladder::call("postflop_ladder", &on(json!({"line": "check, bet 50", "leak": "overfold", "steps": [10], "keep_trees": false}))).unwrap().unwrap();
    as_model::run(&on(json!({"model": {"name": "my villain", "postflop": {"river": {"fold_to_bet": 0.6}}}, "player": "ip", "fit": "scale", "max_iterations": 0}))).unwrap();
    lock(&on(json!({"line": "check, bet 50", "strategy": {"all": [0.4, 0.3, 0.3]}, "earlier": "line", "max_iterations": 0}))).unwrap();
    let words = |s: &Spot| {
        let mut kept = s.kept.clone();
        kept.typed.iter_mut().for_each(|a| a.without_machine());
        json!(kept)
    };
    let spot = get("kept").unwrap();
    // (No operation's time limit outlives its solve: a nodelock's solve has none.)
    spot.lock().unwrap().kept.target.aim.time_limit = Some(600.0);
    let was = words(&spot.lock().unwrap());
    let target = Target { aim: aim::Aim::none("Ks7s2c4c9h"), rule: Rule::default(), pace: pace::Pace::of(&RunLimits::default(), None, false).unwrap() };
    let new = json!(Kept::nothing(target));
    for (at, a, b) in [("", &was, &new), ("target", &was["target"], &new["target"])] {
        let as_new: Vec<&String> = a.as_object().unwrap().iter().filter(|(k, v)| **v == b[*k]).map(|x| x.0).collect();
        assert!(as_new.is_empty(), "{at} {as_new:?}: as in a new spot, so nothing is said of them here");
    }
    drop(spot);
    save(&json!({"handle": "kept", "save": file})).unwrap();
    let mut bad = vec![];
    let mut same = |how: &str, h: &str, but: &[&str]| {
        let now = words(&get(h).unwrap().lock().unwrap());
        for at in ["", "/target"] {
            bad.extend(differ(&format!("{how}{at}"), was.pointer(at).unwrap(), now.pointer(at).unwrap(), but));
        }
        if h != "kept" {
            close(&json!({"handle": h})).unwrap();
        }
    };
    let opened = load(&json!({"file": file, "handle": "k"})).unwrap().json;
    // (A name the writer has and `file_notes::PARTS` has not.)
    assert!(opened["file_info"].get("not_known_here").is_none(), "{}", opened["file_info"]);
    same("opened", "k", &[]);
    load(&json!({"file": file, "handle": "k", "contents": "strategy"})).unwrap();
    same("to study", "k", &[]);
    load_cached(&json!({"file": file, "handle": "k"})).unwrap();
    same("the solve cache", "k", &[]);
    let (key, _) = spot_for(&None, &Some(file.clone())).unwrap();
    same("a file in place of a handle", &key, &[]);
    let (copy, _, _) = ladder::private_copy(&mut get("kept").unwrap().lock().unwrap()).unwrap();
    register(Some("k".into()), copy);
    same("a private copy", "k", &[]);
    get("kept").unwrap().lock().unwrap().spill().unwrap();
    same("set aside", "kept", &[]);
    // Solved again: it is solved now, by its own iterations and to where they got; no clock stopped them.
    load(&json!({"file": file, "handle": "k", "resolve": true})).unwrap();
    same("solved again", "k", &["iterations", "stale", "reached_pct", "time_limit_s", "target"]);
    close(&json!({"handle": "kept"})).unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
