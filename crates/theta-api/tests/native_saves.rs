//! theta's native save files through the API: a Monte Carlo hand saved as `.theta` (nash `save`,
//! `convert`) and a postflop spot saved as `.theta` (`postflop_save`) load back exactly; a `.cfr`
//! loads back with the solved strategies (within its 16-bit precision).

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};

mod cfr_inside;

fn call(op: &str, args: Value) -> Value {
    cfr_inside::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn dir(name: &str) -> TempDir {
    TempDir::new(&format!("native-api-{name}"))
}

#[test]
fn monte_carlo_hand_as_theta() {
    let d = dir("mc");
    let (hrcz, theta, back) = (d.join("hand.hrcz"), d.join("hand.theta"), d.join("back.hrcz"));
    let hand = json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "iterations": 2000,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true},
    });
    let mut args = hand.clone();
    args["save"] = json!(hrcz.to_string_lossy());
    call("nash", args);
    let c = call("convert", json!({"input": hrcz.to_string_lossy(), "output": theta.to_string_lossy()}));
    assert_eq!(c["format"], "theta");
    assert!(f(&c["output_bytes"]) < f(&c["input_bytes"]), "{c}");
    call("convert", json!({"input": theta.to_string_lossy(), "output": back.to_string_lossy()}));
    assert_eq!(std::fs::read(&back).unwrap(), std::fs::read(&hrcz).unwrap(), ".hrcz -> .theta -> .hrcz is the same file");
    // load shows the same hand from either file.
    let a = call("load", json!({"path": hrcz.to_string_lossy()}));
    let b = call("load", json!({"path": theta.to_string_lossy()}));
    assert_eq!(a["nodes"], b["nodes"]);
    // nash writes .theta itself, and load samples on from it.
    let own = d.join("own.theta");
    let mut args = hand.clone();
    args["save"] = json!(own.to_string_lossy());
    call("nash", args);
    assert!(theta_save::native::is_theta_file(&own));
    let more = call("load", json!({"path": own.to_string_lossy(), "iterations": 500, "threads": 1}));
    assert!(more["nodes"].as_array().is_some_and(|n| !n.is_empty()));
}

fn turn() -> Value {
    json!({"board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
           "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}, "max_iterations": 80, "accuracy": 0, "threads": 2})
}

fn root_frequencies(handle: &str) -> Vec<f64> {
    let n = call("postflop_node", json!({"handle": handle, "line": ""}));
    n["actions"].as_array().unwrap().iter().map(|a| f(&a["frequency"])).collect()
}

#[test]
fn postflop_spot_as_theta_and_cfr() {
    let d = dir("pf");
    let mut args = turn();
    args["handle"] = json!("nat-solved");
    let solved = call("postflop_solve", args);
    let want = root_frequencies("nat-solved");
    let value = f(&solved["game_value"]["oop"]);

    // .theta: exact.
    let file = d.join("turn.theta");
    let s = call("postflop_save", json!({"handle": "nat-solved", "save": file.to_string_lossy()}));
    assert_eq!(s["format"], "theta");
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "nat-loaded"}));
    assert_eq!(l["board"], "Ks7s2h5h");
    assert_eq!(root_frequencies("nat-loaded"), want);
    assert!((f(&l["game_value"]["oop"]) - value).abs() < 1e-9, "{} vs {value}", l["game_value"]);
    for line in ["check", "bet 50", "check, check, Ac", "bet 50, call, 3d"] {
        let a = call("postflop_node", json!({"handle": "nat-solved", "line": line, "hands": true}));
        let b = call("postflop_node", json!({"handle": "nat-loaded", "line": line, "hands": true}));
        assert_eq!(a["actions"], b["actions"], "{line}");
    }
    // 16-bit strategies: smaller, the same within the quantum.
    let small = d.join("turn16.theta");
    let s16 = call("postflop_save", json!({"handle": "nat-solved", "save": small.to_string_lossy(), "precision": "strategy16"}));
    assert!(f(&s16["bytes"]) < f(&s["bytes"]), "{s16} vs {s}");
    call("postflop_load", json!({"file": small.to_string_lossy(), "handle": "nat-small"}));
    for (a, b) in root_frequencies("nat-small").iter().zip(&want) {
        assert!((a - b).abs() < 1e-3, "{a} vs {b}");
    }

    // .cfr: the solved strategies within its 16-bit precision, game value close.
    let cfr = d.join("turn.cfr");
    call("postflop_save", json!({"handle": "nat-solved", "save": cfr.to_string_lossy()}));
    let c = call("postflop_load", json!({"file": cfr.to_string_lossy(), "handle": "nat-cfr"}));
    for (a, b) in root_frequencies("nat-cfr").iter().zip(&want) {
        assert!((a - b).abs() < 2e-3, "cfr root {a} vs solved {b}");
    }
    assert!((f(&c["game_value"]["oop"]) - value).abs() < 0.1, "cfr {} vs {value}", c["game_value"]);
    for h in ["nat-solved", "nat-loaded", "nat-small", "nat-cfr"] {
        call("postflop_close", json!({"handle": h}));
    }
}

/// Pio's format cannot hold the compact storage: said before the solve and by `postflop_save`, and the solved spot stays (until
/// 2026-12-25 writing it panicked, and the tree was gone). The other storages save.
#[test]
fn a_cfr_of_every_storage_or_a_refusal_that_keeps_the_tree() {
    let d = dir("cfr-storage");
    for (storage, low) in [("f32", false), ("f32", true), ("16bit", false), ("compact", false), ("compact_avg", false)] {
        let what = format!("{storage} low {low}");
        let mut args = turn();
        args["storage"] = json!(storage);
        args["low_memory"] = json!(low);
        args["handle"] = json!("cfr-storage");
        let cfr = d.join(format!("{storage}-{low}.cfr")).to_string_lossy().into_owned();
        let compact = storage.starts_with("compact");
        if compact {
            let mut early = args.clone();
            early["save"] = json!(cfr);
            let e = theta_api::call("postflop_solve", &early).map(|o| o.text).unwrap_err();
            assert!(e.contains(".theta") && !e.contains("internal error"), "{what}: {e}");
            assert!(theta_api::call("postflop_node", &json!({"handle": "cfr-storage", "line": ""})).is_err(), "{what}: refused before it was solved");
        }
        call("postflop_solve", args);
        let want = root_frequencies("cfr-storage");
        let saved = cfr_inside::call("postflop_save", &json!({"handle": "cfr-storage", "save": cfr}));
        if compact {
            let e = saved.map(|o| o.text).unwrap_err();
            assert!(e.contains(".theta") && !e.contains("internal error"), "{what}: {e}");
            assert!(!std::path::Path::new(&cfr).exists());
        } else {
            saved.unwrap_or_else(|e| panic!("{what}: {e}"));
            call("postflop_load", json!({"file": cfr, "handle": "cfr-back"}));
            for (a, b) in root_frequencies("cfr-back").iter().zip(&want) {
                assert!((a - b).abs() < 2e-3, "{what}: {a} for {b}");
            }
            call("postflop_close", json!({"handle": "cfr-back"}));
        }
        // The tree is still there, and saves in theta's own format.
        assert_eq!(root_frequencies("cfr-storage"), want, "{what}");
        let own = d.join(format!("{storage}-{low}.theta"));
        call("postflop_save", json!({"handle": "cfr-storage", "save": own.to_string_lossy()}));
        call("postflop_close", json!({"handle": "cfr-storage"}));
    }
}

/// What is wrong with the file a solve is to be saved in is said before the solve; what goes wrong after it leaves the answer and the
/// open spot.
#[test]
fn a_save_that_fails_loses_no_solve() {
    let d = dir("save-fails");
    let refused = |op: &str, mut args: Value, more: Value| {
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call(op, &args).map(|o| o.json.to_string()).unwrap_err()
    };
    // Solves so long that the test would not end if they ran first.
    let long = |mut a: Value| {
        a["max_iterations"] = json!(100_000_000);
        a
    };
    let nowhere = d.join("no such folder").join("x.theta").to_string_lossy().into_owned();
    assert!(refused("postflop_solve", long(turn()), json!({"save": nowhere})).contains("no such folder"));
    let ok = d.join("x.theta").to_string_lossy().into_owned();
    assert!(refused("postflop_solve", long(turn()), json!({"save": ok, "save_precision": "f16"})).contains("save_precision"));
    let cfr = d.join("x.cfr").to_string_lossy().into_owned();
    assert!(refused("postflop_solve", long(turn()), json!({"save": cfr, "save_precision": "strategy16"})).contains(".theta"));
    let three = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "bets": {"bet": [50]}, "iterations": 100_000_000,
        "players": [{"name": "A", "stack": 100, "range": "KK,QQ"}, {"name": "B", "stack": 100, "range": "AA,KJ"}, {"name": "C", "stack": 100, "range": "TT,22"}],
    });
    assert!(refused("postflop_solve_multiway", three.clone(), json!({"save": nowhere})).contains("no such folder"));
    assert!(refused("postflop_solve_multiway", three, json!({"save": ok, "save_precision": "f16"})).contains("precision"));
    let hand = json!({"stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 100_000_000_000u64});
    assert!(refused("nash", hand, json!({"save": nowhere})).contains("no such folder"));
    assert!(!std::path::Path::new(&ok).exists());

    // A disk that is full by then: found out only when it is written.
    let full = d.join("full.theta");
    let mut args = turn();
    args["handle"] = json!("save-fails");
    args["save"] = json!(full.to_string_lossy());
    theta_runtime::files::full::set(&full, true);
    let out = theta_api::call("postflop_solve", &args).unwrap();
    theta_runtime::files::full::set(&full, false);
    assert!(out.json["save_error"].is_string() && out.json["saved"].is_null(), "{}", out.json);
    assert!(out.text.contains("not saved: ") && out.json["warnings"].to_string().contains("save-fails"), "{}", out.text);
    call("postflop_save", json!({"handle": "save-fails", "save": ok}));
    call("postflop_close", json!({"handle": "save-fails"}));
}

/// A multiway game saved by postflop_solve_multiway (with bunching and a cash preset, which only
/// theta-api knows) opens with postflop_load_multiway: same values and strategies, and solves on.
#[test]
fn multiway_game_as_theta() {
    let d = dir("multiway");
    let file = d.join("three.theta").to_string_lossy().into_owned();
    let spot = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30,
        "players": [
            {"name": "BB", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s"},
            {"name": "CO", "stack": 100, "range": "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s"},
            {"name": "BTN", "stack": 100, "range": "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true}, "iterations": 40, "check_every": 1000, "threads": 2,
        "cash": "wa-1-3", "lines": ["x-x"],
        "bunching": {"default": "8max", "in_pot": ["CO", "BTN", "BB"], "depth_bb": 40},
        "save": file,
    });
    let solved = call("postflop_solve_multiway", spot);
    assert_eq!(solved["saved"]["kind"], "multiway", "{}", solved["saved"]);
    let loaded = call("postflop_load_multiway", json!({"file": file, "lines": ["x-x"]}));
    for k in ["players", "nodes", "lines", "iterations"] {
        assert_eq!(solved[k], loaded[k], "{k}");
    }
    assert_eq!(loaded["spot"]["cash"], "wa-1-3");
    assert!(loaded["bunching"].is_object(), "bunching is rebuilt from the file");
    let more = call("postflop_load_multiway", json!({"file": file, "iterations": 10}));
    assert_eq!(more["iterations"], 50);
    // The 2-way loader names the right operation.
    let e = theta_api::call("postflop_load", &json!({"file": file})).unwrap_err();
    assert!(e.contains("postflop_load_multiway"), "{e}");
}

/// `runout_bets: {"file": path}`: the save keeps the rules, not the path, so it loads back (the same tree and
/// strategies) after the rules file is gone (review 2026-12-20 #18).
#[test]
fn runout_rules_from_a_file_are_saved_as_rules() {
    let d = dir("runout");
    let rules_file = d.join("rules.json");
    let rules = json!([{"street": "river", "cards": "Ac", "oop": {"bet": "33"}}]);
    std::fs::write(&rules_file, json!({"rules": rules}).to_string()).unwrap();
    let mut args = turn();
    args["handle"] = json!("nat-runout");
    args["max_iterations"] = json!(20);
    args["runout_bets"] = json!({"file": rules_file.to_string_lossy()});
    call("postflop_solve", args);
    let want = root_frequencies("nat-runout");
    // The rule is in the tree: OOP's river bet after Ac is 33 % of the pot, elsewhere 75 %.
    let ac = call("postflop_node", json!({"handle": "nat-runout", "line": "check, check, Ac"}));
    let other = call("postflop_node", json!({"handle": "nat-runout", "line": "check, check, 3d"}));
    let pct = |n: &Value| n["actions"].as_array().unwrap().iter().filter_map(|a| a["pct_pot"].as_f64()).collect::<Vec<_>>();
    assert_eq!((pct(&ac), pct(&other)), (vec![33.0], vec![75.0]), "{ac} {other}");
    for ext in ["theta", "cfr"] {
        let file = d.join(format!("turn.{ext}"));
        call("postflop_save", json!({"handle": "nat-runout", "save": file.to_string_lossy()}));
        std::fs::remove_file(&rules_file).ok();
        let h = format!("nat-runout-{ext}");
        call("postflop_load", json!({"file": file.to_string_lossy(), "handle": h}));
        for (a, b) in root_frequencies(&h).iter().zip(&want) {
            assert!((a - b).abs() < 2e-3, "{ext}: {a} vs {b}");
        }
        let back = call("postflop_node", json!({"handle": h, "line": "check, check, Ac"}));
        assert_eq!(pct(&back), vec![33.0], "{ext}");
        call("postflop_close", json!({"handle": h}));
    }
    call("postflop_close", json!({"handle": "nat-runout"}));
}

/// Bunching without a named method is marked as the program's choice, which HRC mode (these tests' mode) turns off where a
/// caller sends it: not for a spot that was solved with it, here or in theta's own mode.
#[test]
fn a_save_keeps_its_bunching_in_hrc_mode() {
    assert!(theta_preflop::compat::hrc());
    let d = dir("hrc-bunching");
    let folds = json!({"folded": [{"seat": "HJ", "range": "22+,A2s+"}, {"seat": "SB", "range": "KK"}]});
    let two = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "stack": 60, "oop_range": "KK,AK,QJs,JTs", "ip_range": "AA,KQ,98s,A2s",
        "bets": {"river": {"bet": "50,a"}}, "max_iterations": 40, "accuracy": 0, "threads": 2, "bunching": folds});
    let three = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "bets": {"bet": [50], "allin": true}, "iterations": 20, "threads": 2, "bunching": folds,
        "players": [{"stack": 60, "range": "KK,AK,JTs"}, {"stack": 60, "range": "AA,KQ,98s"}, {"stack": 60, "range": "QQ,AQ,76s"}]});
    for (solve, load, args) in [("postflop_solve", "postflop_load", two), ("postflop_solve_multiway", "postflop_load_multiway", three)] {
        let file = d.join(format!("{load}.theta")).to_string_lossy().into_owned();
        let mut args = args;
        args["save"] = json!(file);
        let solved = call(solve, args);
        let loaded = call(load, json!({"file": file}));
        for x in [&solved, &loaded] {
            let used = [&x["bunching"], &x["run"]["bunching"], &x["spot"]["bunching"]].into_iter().find(|b| b.is_object()).unwrap_or(&Value::Null);
            assert_eq!(used["method"], "marginal", "{solve}: {used}");
        }
        // The same settings as a file made in theta's own mode has them.
        let mut own = json!({"bunching": loaded["spot"]["bunching"]});
        own["bunching"]["by_default"] = json!(true);
        theta_study::spots::bunching::keep_solved(&mut own);
        assert_eq!(own["bunching"].get("by_default"), None, "{solve}");
    }
}

/// The disk is full when the solve is done: it is answered, and every kind of solve says so in the same place. A call that solved
/// nothing and was only to write its file is an error.
#[test]
fn a_full_disk_after_a_solve() {
    use theta_runtime::{files::full, unsaved};
    let d = dir("full-disk");
    let three = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "bets": {"bet": [50]}, "iterations": 10,
        "players": [{"name": "A", "stack": 100, "range": "KK,QQ"}, {"name": "B", "stack": 100, "range": "AA,KJ"}, {"name": "C", "stack": 100, "range": "TT,22"}],
    });
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500});
    let mut two = turn();
    two["handle"] = json!("full-disk");
    let with = |a: &Value, k: &str, file: &std::path::Path| {
        let mut a = a.clone();
        a[k] = json!(file.to_string_lossy());
        a
    };
    for (op, args) in [("postflop_solve", &two), ("postflop_solve_multiway", &three), ("nash", &hand)] {
        let file = d.join(format!("{op}.theta"));
        full::set(&file, true);
        let out = theta_api::call(op, &with(args, "save", &file)).unwrap_or_else(|e| panic!("{op}: {e}"));
        full::set(&file, false);
        assert!(unsaved::why(&out.json).is_some_and(|e| e.contains("No space")) && out.json["saved"].is_null(), "{op}: {}", out.json);
        assert!(out.json["warnings"].to_string().contains("not saved: ") && out.text.contains("not saved: "), "{op}: {}", out.text);
        assert!(!file.exists());
        let out = call(op, with(args, "save", &file));
        assert!(unsaved::why(&out).is_none() && file.exists(), "{op}");
    }
    call("postflop_close", json!({"handle": "full-disk"}));
    // Only to be written: "Save as" of the 3-way page, the viewer file.
    let copy = d.join("copy.theta");
    std::fs::write(&copy, "another spot").unwrap();
    full::set(&copy, true);
    for (op, from, key) in [("postflop_load_multiway", "file", "save"), ("load", "path", "save"), ("load", "path", "save_viewer")] {
        let source = d.join(if op == "load" { "nash.theta" } else { "postflop_solve_multiway.theta" });
        let e = theta_api::call(op, &with(&json!({from: source.to_string_lossy(), "overwrite": true}), key, &copy)).map(|o| o.text).unwrap_err();
        assert!(e.contains("No space"), "{op} {key}: {e}");
    }
    // A selected branch is solved without a deal of the whole tree being counted: solved all the same.
    let branch = json!({"path": d.join("nash.theta").to_string_lossy(), "threads": 1, "overwrite": true, "solve_branch": {"node": 1, "iterations": 300}});
    for threads in [1, 2] {
        let mut a = with(&branch, "save", &copy);
        a["threads"] = json!(threads);
        let out = theta_api::call("load", &a).unwrap_or_else(|e| panic!("a solved branch was thrown away: {e}"));
        assert!(unsaved::why(&out.json).is_some(), "{threads} threads");
    }
    // So is what a step found.
    let steps = json!({"path": d.join("nash.theta").to_string_lossy(), "threads": 1, "overwrite": true, "steps": [{"best_response": {"node": 0, "action": 1}}]});
    let out = theta_api::call("load", &with(&steps, "save", &copy)).unwrap_or_else(|e| panic!("a step's answer was thrown away: {e}"));
    assert!(unsaved::why(&out.json).is_some());
    // Solved further: the answer again.
    let further = with(&json!({"file": d.join("postflop_solve_multiway.theta").to_string_lossy(), "overwrite": true, "iterations": 10}), "save", &copy);
    assert!(unsaved::why(&call("postflop_load_multiway", further)).is_some());
    full::set(&copy, false);
    assert_eq!(std::fs::read(&copy).unwrap(), b"another spot");
}

/// A file that is replaced stays whole when the new one cannot be written: Pio's format (which also removed it), its settings file,
/// "Duplicate hand" over another.
#[test]
fn a_full_disk_keeps_the_older_file() {
    use theta_runtime::files::full;
    let d = dir("keeps-old");
    let mut args = turn();
    args["handle"] = json!("keeps-old");
    call("postflop_solve", args);
    let (cfr, settings) = (d.join("old.cfr"), d.join("old.cfr.theta.json"));
    let save = || cfr_inside::call("postflop_save", &json!({"handle": "keeps-old", "save": cfr.to_string_lossy()}));
    std::fs::write(&cfr, "an older spot").unwrap();
    std::fs::write(&settings, "its settings").unwrap();
    full::set(&cfr, true);
    let e = save().map(|o| o.text).unwrap_err();
    full::set(&cfr, false);
    assert!(e.contains("No space"), "{e}");
    assert_eq!((std::fs::read(&cfr).unwrap(), std::fs::read(&settings).unwrap()), (b"an older spot".to_vec(), b"its settings".to_vec()));
    // The settings file cannot follow: the older one must not pass for this spot's.
    full::set(&settings, true);
    assert!(save().is_err());
    full::set(&settings, false);
    assert!(!settings.exists());
    save().unwrap();
    assert!(settings.exists() && std::fs::read_dir(&*d).unwrap().count() == 2, "no temporary file stays");
    call("postflop_close", json!({"handle": "keeps-old"}));

    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 100});
    let (one, two) = (d.join("one.theta"), d.join("two.theta"));
    for f in [&one, &two] {
        let mut a = hand.clone();
        a["save"] = json!(f.to_string_lossy());
        a["seed"] = json!(if f == &one { 1 } else { 2 });
        call("nash", a);
    }
    let old = std::fs::read(&two).unwrap();
    let copy = json!({"path": one.to_string_lossy(), "to": two.to_string_lossy(), "overwrite": true});
    full::set(&two, true);
    assert!(theta_api::call("duplicate_hand", &copy).is_err());
    full::set(&two, false);
    assert_eq!(std::fs::read(&two).unwrap(), old);
    call("duplicate_hand", copy);
    assert_eq!(std::fs::read(&two).unwrap(), std::fs::read(&one).unwrap());
}
