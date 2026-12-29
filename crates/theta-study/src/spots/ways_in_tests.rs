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
    let mut spec = s.spec.clone();
    without_machine(&mut spec);
    let mut notes = s.file_notes.clone();
    notes.sort();
    let mut locks = s.engine.locked_paths().unwrap();
    locks.sort();
    json!({
        "locked": s.locked, "held": s.nodelocks.held, "locks": locks.iter().map(|p| json!([p, format!("{:?}", s.engine.lock_at(p).unwrap())])).collect::<Vec<_>>(), "incentives": s.nodelocks.incentives,
        "model": s.nodelocks.model, "chip": list["model"], "trust": s.engine.trust().unwrap().map(|t| format!("{t:?}")), "stale": s.nodelocks.stale, "edits": list["edits"], "guessed": s.nodelocks.guessed,
        "ladders": s.ladders, "aim": [json!(s.aim.accuracy), json!(s.aim.max), json!(s.aim.time_limit)], "rule": s.rule, "pace": s.pace.as_ref().map(|p| json!(p)), "spec": spec, "notes": notes,
        "inputs": json!(*s.inputs.clone().unwrap()), "pot": s.pot, "stack": s.stack, "tree_stack": s.tree_stack, "board": s.board, "general": s.general, "fast": s.fast, "built": s.built, "study": s.study_of,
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
        assert!(plain["chip"]["model"] == "my villain" && plain["ladders"].as_array().unwrap().len() == 1 && (plain["trust"].is_null() != trust), "{plain}");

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
