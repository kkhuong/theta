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
