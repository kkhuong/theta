//! Tests of `spots` (postflop_solve's sessions), in a file of their own (spots.rs stays under check-arch's 3,000 lines).

use super::*;

/// The memory of building (not solving) a `postflop_solve` request's tree in its storage: the node metadata,
/// showdown tables and process are resident after the build, the regret rows are mapped but untouched until the
/// first iteration. A measurement, run by hand (results/arena_storage_2026-12-18: the GTO Wizard-exact Ks7d2c
/// flop in compact, whose 9.7 GB of rows this Mac cannot hold, checks the estimate's metadata at 14.5 M nodes):
///   THETA_BUILD_REQUEST=FILE.json cargo test --release -p theta-study --lib -- --ignored --nocapture build_only_memory
#[test]
#[ignore = "a measurement run by hand (THETA_BUILD_REQUEST), results/arena_storage_2026-12-18"]
fn build_only_memory() {
    let Ok(path) = std::env::var("THETA_BUILD_REQUEST") else { return };
    let mut req: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for k in ["save", "estimate_only", "cache"] {
        req.as_object_mut().unwrap().remove(k);
    }
    let mut a: SolveArgs = crate::parse(&req).unwrap();
    a.build_only = true;
    let before = theta_runtime::os::peak_rss_bytes().unwrap_or(0);
    let t = Instant::now();
    let (_spot, est) = build_and_solve(&a, None).unwrap();
    let peak = theta_runtime::os::peak_rss_bytes().unwrap_or(0);
    let e = &est["estimate"];
    println!(
        "build_only {}: {} nodes, storage {}, built in {:.1} s, peak RSS {} (before the build {}), estimate {} = parts {}",
        path,
        e["nodes"],
        e["storage"],
        t.elapsed().as_secs_f64(),
        peak,
        before,
        e["memory_bytes"],
        e["memory_parts"]
    );
}

#[test]
fn classes() {
    assert_eq!(class_of("AhKh"), "AKs");
    assert_eq!(class_of("Kd9c"), "K9o");
    assert_eq!(class_of("9cKd"), "K9o");
    assert_eq!(class_of("7d7c"), "77");
    let g = grid_classes();
    assert_eq!((g[0].as_str(), g[1].as_str(), g[13].as_str(), g[168].as_str()), ("AA", "AKs", "AKo", "22"));
}

#[test]
fn bet_lines() {
    let b = Some(json!({"river": {"bet": "75,a"}, "oop": {"river": {"donk": [33]}}}));
    let lines = bet_commands(&b, 5).unwrap();
    assert!(lines.contains(&"set_bet_sizes oop,river,bet,75,a".to_string()), "{lines:?}");
    assert!(lines.contains(&"set_bet_sizes oop,river,donk,33".to_string()));
    assert!(lines.contains(&"set_bet_sizes ip,river,raise,60".to_string()));
    assert_eq!(lines.len(), 5);
    assert!(bet_commands(&Some(json!({"preflop": {}})), 3).is_err());
    assert!(bet_commands(&Some(json!({"flop": {"bet": "x"}})), 3).is_err());
}

#[test]
fn raise_level_lines() {
    // Levels split by "|", or an array of lists: raise (level 1), then raise2, raise3, ...
    for raise in [json!("33,55 | a"), json!([[33, 55], ["a"]]), json!([[33, 55], "a"])] {
        let lines = bet_commands(&Some(json!({"river": {"bet": "50", "raise": raise}})), 5).unwrap();
        assert!(lines.contains(&"set_bet_sizes oop,river,raise,33,55".to_string()), "{lines:?}");
        assert!(lines.contains(&"set_bet_sizes oop,river,raise2,a".to_string()), "{lines:?}");
        assert!(lines.contains(&"set_bet_sizes ip,river,raise2,a".to_string()), "{lines:?}");
    }
    // An empty level: no sized raise there.
    let lines = bet_commands(&Some(json!({"ip": {"river": {"raise": "60 | | 25"}}})), 5).unwrap();
    assert!(lines.ends_with(&["set_bet_sizes ip,river,raise,60".to_string(), "set_bet_sizes ip,river,raise2,".to_string(), "set_bet_sizes ip,river,raise3,25".to_string()]), "{lines:?}");
    // A plain list stays one command (the old trees, byte for byte).
    let lines = bet_commands(&Some(json!({"river": {"raise": [33, 55, "a"]}})), 5).unwrap();
    assert!(lines.contains(&"set_bet_sizes oop,river,raise,33,55,a".to_string()) && !lines.iter().any(|l| l.contains("raise2")));
    assert!(bet_commands(&Some(json!({"river": {"raise": "33 | x"}})), 5).is_err());
    assert_eq!(crate::mode::keep_sizes(&json!("25,33,75 | 50,a"), 1), json!("33 | 50,a"));
}

/// The compact storage's memory levers follow the memory limit (results/compact_river_2026-12-19, "Levers on
/// demand"): off (the base speed path) when the compact tree fits without them, both when only both fit; the
/// estimate says which and why, its bytes are the chosen layout's, and the built tree has those levers.
#[test]
fn compact_levers_follow_the_memory_limit() {
    let req = |memory_mb: f64| {
        json!({"pot": 100, "stack": 300, "board": "Kh7d2c5s", "oop_range": "99-22,A9s-A2s,K9s-K7s,QJs,JTs,T9s,98s,87s,76s,A9o-A7o,KQo",
               "ip_range": "TT+,AJs+,KQs,QJs,JTs,T9s,AQo+,KQo,55,44", "storage": "compact", "threads": 2, "memory_mb": memory_mb,
               "bets": {"turn": {"bet": "60"}, "river": {"bet": "50,120"}}})
    };
    let estimate = |memory_mb: f64| {
        let mut a: SolveArgs = crate::parse(&req(memory_mb)).unwrap();
        a.estimate_only = true;
        build_and_solve(&a, None).unwrap().1["estimate"].clone()
    };
    let roomy = estimate(1e6);
    assert_eq!(roomy["compact_levers"], "off", "{roomy}");
    let off = roomy["memory_bytes"].as_f64().unwrap();
    assert!(roomy["compact_levers_reason"].as_str().unwrap().starts_with("off: "), "{roomy}");
    // The estimate with both levers, for a limit only it fits.
    let mut a: SolveArgs = crate::parse(&req(1e6)).unwrap();
    a.estimate_only = true;
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    let est = spot.engine.estimate(2, 0.3).unwrap();
    let on = est.bytes_isomorphic_compact_levers[3] as f64;
    assert_eq!(est.bytes_isomorphic_compact_levers[0] as f64, off);
    assert!(on < off, "{on} < {off}");
    let tight = (on + off) / 2e6;
    let est_tight = estimate(tight);
    assert_ne!(est_tight["compact_levers"], "off", "{est_tight}");
    assert!(est_tight["memory_bytes"].as_f64().unwrap() <= tight * 1e6, "{est_tight}");
    assert_eq!(estimate(on / 1e6 * 1.0001)["compact_levers"], "on");
    // Built: the tree has the chosen levers.
    for (limit, want) in [(1e6, CompactLevers::OFF), (on / 1e6 * 1.0001, CompactLevers::ON)] {
        let mut a: SolveArgs = crate::parse(&req(limit)).unwrap();
        a.build_only = true;
        let (spot, out) = build_and_solve(&a, None).unwrap();
        assert_eq!(out["estimate"]["compact_levers"], want.name(), "{out}");
        assert_eq!(spot.engine.with_game(|g| g.compact_levers()).unwrap(), want);
    }
    // Over even with both: refused, naming the levers.
    let mut a: SolveArgs = crate::parse(&req(on / 2e6)).unwrap();
    a.build_only = true;
    let err = build_and_solve(&a, None).err().unwrap();
    assert!(err.contains("even with them"), "{err}");
}

/// An all-in is an all-in when the stack has a fraction of a chip (2026-12-19, "b607" on the Sims screen): UPI's
/// `set_eff_stack` builds the tree with whole chips (37.71 -> 37), so the all-in token is b37; it is compared with the
/// tree's stack, not the asked 37.71, and is labelled All-in with `allin` true, on the flop and after a bet and call.
#[test]
fn all_in_with_a_fractional_stack() {
    let req = json!({"board": "Kh7d2c", "pot": 6.1, "stack": 37.71, "oop_range": "AA,KK,AKs", "ip_range": "QQ,AK",
                     "bets": {"flop": {"bet": "50,a"}, "turn": {"bet": "75,a"}, "river": {"bet": "75,a"}}, "max_iterations": 2, "threads": 1});
    let a: SolveArgs = crate::parse(&req).unwrap();
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    assert!(spot.tree_stack <= 37.71 && spot.tree_stack >= 37.0, "{}", spot.tree_stack);
    let acts = |spot: &mut Spot, path: &str| -> Vec<Value> {
        let NodeKind::Decision { player, pot, invested, .. } = spot.node(path).unwrap() else { panic!("{path}: not a decision") };
        spot.children(path).unwrap().iter().map(|c| describe_action(c, player, pot, invested, spot.tree_stack)).collect()
    };
    let root = acts(&mut spot, "r:0");
    let jam: Vec<&Value> = root.iter().filter(|x| x["allin"] == true).collect();
    assert_eq!(jam.len(), 1, "{root:?}");
    assert!(jam[0]["label"].as_str().unwrap().starts_with("All-in"), "{root:?}");
    assert!(root.iter().all(|x| x["allin"] == true || x["pct_pot"].as_f64().unwrap_or(0.0) < 100.0), "{root:?}");
    let bet = root.iter().find(|x| x["action"] == "bet" && x["allin"] == false).unwrap()["token"].as_str().unwrap().to_string();
    let turn = format!("r:0:{bet}:c:{}", spot.children(&format!("r:0:{bet}:c")).unwrap()[0]);
    let after = acts(&mut spot, &turn);
    assert_eq!(after.iter().filter(|x| x["allin"] == true).count(), 1, "{after:?}");
}

/// A heads-up solve whose values stop being numbers ends with an error, at the start and midway, f32 and 16-bit: never
/// with a result, whatever the target.
#[test]
fn a_nan_ends_the_solve_with_an_error() {
    for storage in ["f32", "16bit"] {
        for before in [0, 20] {
            let req = json!({"board": "Kh7d2c5s9h", "pot": 100, "stack": 200, "oop_range": "AA,KQs,JTs,55", "ip_range": "KK,AQs,T9s,44",
                "storage": storage, "threads": 1, "max_iterations": before, "accuracy": 0.0, "device": "cpu"});
            let mut a: SolveArgs = crate::parse(&req).unwrap();
            a.build_only = before == 0;
            let (mut spot, _) = build_and_solve(&a, None).unwrap();
            spot.engine.game(|g| g.t.weights[1][0] = f32::NAN).unwrap();
            // A target every solve meets at its first check.
            let e = run_solver(&mut spot, 1e9, 20, None, None).unwrap_err();
            assert!(e.contains("broke down"), "{storage}, after {before}: {e}");
        }
    }
}
