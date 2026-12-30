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
    let Some(path) = theta_runtime::environment::BUILD_REQUEST.get() else { return };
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
        path.display(),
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
        json!({"pot": 100, "ante": 0, "stack": 300, "board": "Kh7d2c5s", "oop_range": "99-22,A9s-A2s,K9s-K7s,QJs,JTs,T9s,98s,87s,76s,A9o-A7o,KQo",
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
    use theta_postflop::tree::CompactLevers;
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

/// An all-in is an all-in when the stack has a fraction of a chip (2026-12-19, "b607" on the Sims screen), labelled
/// All-in with `allin` true, on the flop and after a bet and call. Since 2026-12-22 theta's kernel builds the exact
/// stack (37.71 puts in 37.71; UPI's `set_eff_stack` reads whole chips, 37, which only Pio's algorithms keep).
#[test]
fn all_in_with_a_fractional_stack() {
    let req = json!({"board": "Kh7d2c", "pot": 6.1, "ante": 0, "stack": 37.71, "oop_range": "AA,KK,AKs", "ip_range": "QQ,AK",
                     "bets": {"flop": {"bet": "50,a"}, "turn": {"bet": "75,a"}, "river": {"bet": "75,a"}}, "max_iterations": 2, "threads": 1});
    let a: SolveArgs = crate::parse(&req).unwrap();
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    assert_eq!(spot.tree_stack, 37.71);
    let acts = |spot: &mut Spot, path: &str| -> Vec<Value> {
        let NodeKind::Decision { player, pot, invested, .. } = spot.node(path).unwrap() else { panic!("{path}: not a decision") };
        spot.children(path).unwrap().iter().map(|c| describe_action(c, player, pot, invested, spot.tree_stack, street_chips(path))).collect()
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
    // The all-in puts in the whole 37.71.
    assert!((jam[0]["to"].as_f64().unwrap() - 37.71).abs() < 1e-9, "{root:?}");
}

/// The menu names and street totals of bets and raises (`describe_action`), by hand: pot 600 on the river, OOP bets 198
/// (b33), IP raises to 527 (r33: 198 + 0.33 x 996 = 526.7), OOP re-raises (r55: OOP calls 329 into 600 + 198 + 527
/// = 1325, pot after calling 1654; 527 + 0.55 x 1654 = 1436.7 -> 1437).
#[test]
fn bet_and_raise_names_and_street_totals() {
    let req = json!({"board": "Ks7d2c4h9s", "pot": 600, "ante": 0, "stack": 9000, "oop_range": "AA,KK,72o", "ip_range": "QQ,JJ,65s",
                     "bets": {"river": {"bet": "33", "raise": "33 | 55"}}, "cap": 4, "max_iterations": 1, "threads": 1});
    let a: SolveArgs = crate::parse(&req).unwrap();
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    let acts = |spot: &mut Spot, path: &str| -> Vec<Value> {
        let NodeKind::Decision { player, pot, invested, .. } = spot.node(path).unwrap() else { panic!("{path}: not a decision") };
        spot.children(path).unwrap().iter().map(|c| describe_action(c, player, pot, invested, spot.tree_stack, street_chips(path))).collect()
    };
    let root = acts(&mut spot, "r:0");
    assert_eq!(root[1]["size"], "b33", "{root:?}");
    assert_eq!(root[1]["street_to"], 198.0);
    let raise = acts(&mut spot, "r:0:b198");
    let r = raise.iter().find(|x| x["action"] == "raise").unwrap();
    assert_eq!((r["size"].as_str().unwrap(), r["street_to"].as_f64().unwrap()), ("r33", 527.0), "{raise:?}");
    let rr = acts(&mut spot, "r:0:b198:b527");
    let r = rr.iter().find(|x| x["action"] == "raise").unwrap();
    // A raise to 1437: 1239 more chips (OOP had 198 in), labelled with the street total as GTO Wizard and Pio show it.
    assert_eq!((r["size"].as_str().unwrap(), r["street_to"].as_f64().unwrap(), r["amount"].as_f64().unwrap()), ("r55", 1437.0, 1239.0), "{rr:?}");
    assert!(r["label"].as_str().unwrap().starts_with("Raise 1437 "), "{r}");
    assert_eq!(street_chips("r:0:b100:c:4h"), 100.0);
    assert_eq!(street_chips("r:0:b100:c:4h:b500:b1500:c:9s:c"), 1500.0);
    assert_eq!(street_chips("r:0:c:b33"), 0.0);
}


/// A 2-way solve whose values stop being numbers ends with an error, at the start and midway, f32 and 16-bit: never
/// with a result, whatever the target.
#[test]
fn a_nan_ends_the_solve_with_an_error() {
    for storage in ["f32", "16bit"] {
        for before in [0, 20] {
            let req = json!({"board": "Kh7d2c5s9h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "AA,KQs,JTs,55", "ip_range": "KK,AQs,T9s,44",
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

/// A GPU solves storage 16bit on the reduced tree the CPU builds, as f32: it is built so and counted so, and the kernel does not write it out.
/// (Until 2026-12-25 it was the full tree.) With exact bunching (f32) it is the full one, counted so from the start.
#[test]
fn a_16_bit_gpu_solve_is_built_and_counted_reduced() {
    if !device::gpu_for_tests() {
        eprintln!("no GPU: skipped");
        return;
    }
    let spot = |board: &str, storage: &str, device: &str| -> (bool, u64, u64) {
        let mut a: SolveArgs = crate::parse(&json!({"board": board, "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,AKo,A5s,JTs", "ip_range": "QQ+,AKs,AKo,T9s",
            "bets": {"flop": {"bet": "66"}, "turn": {"bet": "66"}, "river": {"bet": "66", "raise": "a"}}, "storage": storage, "device": device, "threads": 2}))
        .unwrap();
        a.build_only = true;
        let (spot, info) = build_and_solve(&a, None).unwrap();
        assert_eq!(spot.device.gpu, device != "cpu", "{:?}", spot.device.note);
        let start = |spot: &Spot| spot.engine.game(|g| (g.is_isomorphic(), g.storage_bytes() as u64)).unwrap();
        let built = start(&spot);
        if device != "cpu" {
            drop(spot.engine.gpu_start(None, None).unwrap());
            assert_eq!(start(&spot), built, "{board} {storage}: the kernel built another tree");
        }
        let e = &info["estimate"];
        assert_eq!(e["isomorphic"], built.0, "{board} {storage} {device}: the estimate's tree is not the one built");
        // The rows alone: the megabytes beside them, the same for any tree, would hide a small tree's difference.
        (built.0, built.1, e["memory_parts"]["rows"].as_u64().unwrap())
    };
    for board in ["Kh9h5d", "KsKd5h", "Kh9h5d2d"] {
        let (gpu, cpu, f32) = (spot(board, "16bit", "gpu_only"), spot(board, "16bit", "cpu"), spot(board, "f32", "gpu_only"));
        eprintln!("{board}: 16bit on the GPU {gpu:?}, on the CPU {cpu:?}; f32 on the GPU {f32:?} (reduced, bytes of rows, estimate)");
        assert!(gpu.0 && cpu.0 && f32.0, "{board}");
        for (what, (_, built, counted)) in [("16bit on the GPU", gpu), ("16bit on the CPU", cpu), ("f32 on the GPU", f32)] {
            assert!(counted.abs_diff(built) * 50 <= built, "{board}, {what}: {built} bytes of rows, {counted} counted");
        }
        assert!(gpu.1 == cpu.1 && gpu.1 < f32.1, "{board}: {gpu:?} on the GPU, {cpu:?} on the CPU, {f32:?} in f32");
    }
    // The estimate alone, the figure beside it and the limit are of that tree too; so with exact bunching.
    let ask = |more: Value| {
        let mut v = json!({"board": "KsKd5h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "22+,A2s+,K9s+,QTs+", "ip_range": "22+,A2s+,K9s+,QTs+",
            "bets": {"flop": {"bet": "66"}, "turn": {"bet": "66"}, "river": {"bet": "66", "raise": "a"}}, "threads": 2, "estimate_only": true});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let a: SolveArgs = crate::parse(&v).unwrap();
        build_and_solve(&a, None).unwrap().1["estimate"].clone()
    };
    let exact = json!({"folded": [{"seat": "HJ", "range": "22+,A2s+,KTs+,ATo+"}], "method": "exact"});
    for more in [json!({"storage": "16bit"}), json!({"storage": "f32", "bunching": exact})] {
        let on = |device: &str| {
            let mut m = more.clone();
            m["device"] = json!(device);
            ask(m)
        };
        let (gpu, cpu) = (on("gpu_only"), on("cpu"));
        let rows = |e: &Value| e["memory_parts"]["rows"].as_f64().unwrap();
        if more["storage"] == "16bit" {
            assert!(gpu["isomorphic"] == true && cpu["isomorphic"] == true && rows(&gpu) == rows(&cpu), "{more}: {} on the GPU, {} on the CPU", rows(&gpu), rows(&cpu));
            continue;
        }
        assert!(gpu["isomorphic"] == false && cpu["isomorphic"] == true, "{more}");
        assert!(rows(&gpu) > 1.3 * rows(&cpu), "{more}: {} on the GPU, {} on the CPU", rows(&gpu), rows(&cpu));
        assert!(gpu["memory_bytes"].as_f64() > cpu["memory_bytes"].as_f64());
        assert_eq!(gpu["memory_bytes"].as_f64() <= gpu["memory_limit"].as_f64().or(Some(f64::INFINITY)), gpu["fits_in_memory"] == true);
    }
}

/// A flop report against a player model, and bunching, build a tree's dead-card rivers out one by one after the build: what
/// they need is counted on that tree, in f32 as in compact (merged the count would be under what the solve takes). A plain
/// solve is counted merged.
#[test]
fn a_solve_that_a_model_builds_out_is_counted_built_out() {
    if theta_runtime::environment::DEAD_RIVERS.get().is_some() {
        return;
    }
    let bytes = |after: storage::After, storage: &str, dead: Option<bool>| {
        let mut a: SolveArgs = crate::parse(&json!({
            "board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,AKo,A5s", "ip_range": "QQ+,AKs,AKo",
            "bets": {"turn": {"bet": "66", "raise": "a"}, "river": {"bet": "66", "raise": "a"}},
            "storage": storage, "device": "cpu", "threads": 1,
        }))
        .unwrap();
        (a.estimate_only, a.dead_rivers) = (true, dead);
        let (_, v) = storage::with_storage_for(after, || build_and_solve(&a, None)).unwrap();
        v["estimate"]["memory_bytes"].as_u64().unwrap()
    };
    let model = storage::After::Nodelocks(1);
    assert!(bytes(storage::After::Any, "f32", None) < bytes(storage::After::Any, "f32", Some(false)), "nothing merges here");
    for s in ["f32", "compact", "compact_avg"] {
        assert_eq!(bytes(model, s, None), bytes(model, s, Some(false)), "{s}");
    }
    // The compact storages never merge, for a plain solve either.
    for s in ["compact", "compact_avg"] {
        assert_eq!(bytes(storage::After::Any, s, None), bytes(storage::After::Any, s, Some(false)), "{s}");
    }
}

/// Bunching, on by default where the folds are known, builds the tree without dead-card rivers at once (put on a merged tree
/// it held both trees) and is counted so. Turned off, or with nobody folded, the tree is merged and counted merged.
#[test]
fn bunching_builds_the_rivers_out_at_once_and_off_keeps_them_merged() {
    if theta_runtime::environment::DEAD_RIVERS.get().is_some() {
        return;
    }
    let solve = |bunching: Value, dead: Option<bool>| {
        let mut a: SolveArgs = crate::parse(&json!({
            "board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,AKo,A5s", "ip_range": "QQ+,AKs,AKo",
            "bets": {"turn": {"bet": "66", "raise": "a"}, "river": {"bet": "66", "raise": "a"}}, "bunching": bunching,
            "device": "cpu", "threads": 1, "max_iterations": 20, "accuracy": 0.0,
        }))
        .unwrap();
        a.dead_rivers = dead;
        let mut setup = Engine::new();
        set_up_tree(&mut setup, &a, true).unwrap();
        let (_, counted) = build_and_solve(&SolveArgs { estimate_only: true, ..a.clone() }, None).unwrap();
        let bytes = counted["estimate"]["memory_bytes"].as_u64().unwrap();
        let mut spot = build_and_solve(&a, None).unwrap().0;
        let ev = spot_results(&mut spot).unwrap().ev;
        (setup.builds_dead_rivers(), spot.engine.game(|g| g.has_dead_rivers()).unwrap(), bytes, ev)
    };
    let on = json!({"folded": [{"seat": "HJ", "range": "22+,A2s+,KTs+,ATo+"}], "method": "marginal"});
    let (built, holds, bytes, ev) = solve(on.clone(), None);
    assert!(!built && !holds, "the merged tree was built first");
    // The same tree, and so the same answer, as one merged first and built out by the weights.
    let (_, held_after, _, merged_first) = solve(on, Some(true));
    assert!(!held_after);
    assert_eq!(ev, merged_first);
    let (_, _, plain, _) = solve(Value::Null, None);
    assert!(plain < bytes, "nothing merges here");
    for off in [json!("none"), json!({"method": "none"}), bunching::none_because(bunching::NOBODY)] {
        let (built, holds, now, _) = solve(off.clone(), None);
        assert!(built && holds, "{off}");
        assert_eq!(now, plain, "{off}");
    }
}

/// `cfr_variant` "auto" is no variant's name: on a turn it is t^4 with sums, and dcfr+ in the compact storages, asked for or
/// chosen for a model. A named variant that lets regrets go below 0 keeps them out.
#[test]
fn the_automatic_variant_goes_with_every_storage() {
    let plan = |after: storage::After, storage: &str, variant: &str, mb: f64| {
        let mut a: SolveArgs = crate::parse(&json!({
            "board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,AKo,A5s,JTs", "ip_range": "QQ+,AKs,AKo,T9s",
            "bets": {"turn": {"bet": "33,66", "raise": "a"}, "river": {"bet": "33,66", "raise": "a"}},
            "storage": storage, "cfr_variant": variant, "device": "cpu", "threads": 1, "memory_mb": mb,
        }))
        .unwrap();
        a.estimate_only = true;
        storage::with_storage_for(after, || build_and_solve(&a, None)).map(|(_, v)| v["estimate"].clone())
    };
    let model = storage::After::Nodelocks(1);
    for after in [storage::After::Any, model] {
        for s in ["f32", "compact", "compact_avg"] {
            assert_eq!(plan(after, s, "auto", 4000.0).unwrap()["storage"], s, "{after:?}");
        }
    }
    // Too small for f32: the average's storage for a model.
    let f32_mb = plan(model, "f32", "auto", 4000.0).unwrap()["memory_bytes"].as_f64().unwrap() / 1e6;
    let avg_mb = plan(model, "compact_avg", "auto", 4000.0).unwrap()["memory_bytes"].as_f64().unwrap() / 1e6;
    assert!(avg_mb < f32_mb);
    let between = (avg_mb + f32_mb) / 2.0;
    assert_eq!(plan(model, "auto", "auto", between).unwrap()["storage"], "compact_avg");
    for v in ["dcfr", "dcfr-g3", "dcfr-g4"] {
        assert!(plan(model, "auto", v, between).map_or(true, |e| e["storage"] == "f32"), "{v} in a storage that floors regrets");
    }
}

/// A GPU run is refused for the model's nodelocks only where they are what does not fit.
#[test]
fn gpu_runs_count_a_models_nodelocks() {
    let locks = theta_postflop::estimate::ModelLockBytes { game: 100_000_000, gpu_list: 50_000_000 };
    let with = 1000.0 + 100.0 + 50.0 * crate::postflop::GPU_LOCK_LISTS as f64;
    assert_eq!(device::gpu_locks_refusal(1e9, &locks, with), None);
    assert!(device::gpu_locks_refusal(1e9, &locks, with - 1.0).unwrap().contains(&format!("about {with:.0} MB")));
    assert_eq!(device::gpu_locks_refusal(1e9, &locks, 999.0), None, "too big without them: the device choice's reason");
}

/// Bunching that is off for a reason (`{"method": "none", "reason": ..}`, what a spot whose folds are not known carries) leaves the
/// dead-card rivers merged, so the tree is counted merged; with a method it is counted built out.
#[test]
fn bunching_that_is_off_counts_the_merged_tree() {
    if theta_runtime::environment::DEAD_RIVERS.get().is_some() {
        return;
    }
    let bytes = |bunching: Value| {
        let mut a: SolveArgs = crate::parse(&json!({
            "board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,AKo,A5s", "ip_range": "QQ+,AKs,AKo",
            "bets": {"turn": {"bet": "66", "raise": "a"}, "river": {"bet": "66", "raise": "a"}},
            "storage": "f32", "device": "cpu", "threads": 1, "bunching": bunching,
        }))
        .unwrap();
        a.estimate_only = true;
        build_and_solve(&a, None).unwrap().1["estimate"]["memory_bytes"].as_u64().unwrap()
    };
    let plain = bytes(Value::Null);
    assert_eq!(bytes(json!("none")), plain);
    assert_eq!(bytes(bunching::none_because("who folded is not known")), plain);
    assert!(bytes(json!({"folded": [{"seat": "CO", "range": "22+"}], "method": "marginal"})) > plain);
}

/// A small river, BB against BTN, a pot and a stack of 100.
fn bb_against_btn(more: Value) -> Value {
    let mut a = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0, "stack": 100,
        "oop_range": "KK,65s,AQ,T9s", "ip_range": "QQ,AJs,KJs,A5s",
        "bets": {"river": {"bet": "50,100"}},
        "seats": {"oop": "BB", "ip": "BTN"}, "big_blind": 5,
        "max_iterations": 12, "accuracy": 0, "threads": 1,
    });
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    solve(&a).unwrap().json
}

/// `worst_gain` is the larger of the two gains whose average is the exploitability, `weaker_side` the other player: chips, rake, ICM.
#[test]
fn the_weaker_side_is_beside_the_average() {
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [150, 150], "other_stacks": [200]}});
    for (what, more) in [("chips", json!({})), ("rake", json!({"rake": {"fraction": 0.05, "cap": 3}})), ("ICM", icm)] {
        let r = bb_against_btn(more);
        let n = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("{what}: {r}"));
        let gain = [n(&r["gain"]["oop"]), n(&r["gain"]["ip"])];
        let (who, other) = if gain[1] > gain[0] { ("ip", "oop") } else { ("oop", "ip") };
        assert_eq!((&r["worst_gain"]["player"], &r["weaker_side"]["player"]), (&json!(who), &json!(other)), "{what}");
        assert_eq!(n(&r["worst_gain"]["gain"]), gain[0].max(gain[1]), "{what}");
        assert!(((gain[0] + gain[1]) / 2.0 - n(&r["exploitability"])).abs() < 1e-5 * n(&r["pot_value"]), "{what}: {r}");
        assert!((n(&r["weaker_side"]["gain_pct"]) - gain[0].max(gain[1]) / n(&r["pot_value"]) * 100.0).abs() < 1e-9, "{what}");
        spots().remove(r["handle"].as_str().unwrap());
    }
}

/// Who plays terribly is the weaker side, by his seat: BB nodelocked to jam every hand (BTN could gain by calling with the right ones), then BTN nodelocked to fold to every
/// bet (BB could gain by betting everything).
#[test]
fn the_weaker_side_is_who_plays_badly() {
    for (line, play, weak, strong) in [("", json!({"all": [0.0, 0.0, 1.0]}), "BB", "BTN"), ("bet 100", json!({"all": [1.0, 0.0]}), "BTN", "BB")] {
        let r = bb_against_btn(json!({"max_iterations": 300}));
        let h = r["handle"].as_str().unwrap().to_string();
        let l = lock(&json!({"handle": h, "line": line, "strategy": play, "max_iterations": 1, "accuracy": 0})).unwrap();
        let after = &l.json["after"];
        assert_eq!((&after["weaker_side"]["seat"], &after["worst_gain"]["seat"]), (&json!(weak), &json!(strong)), "{after}");
        assert!(after["weaker_side"]["gain_pct"].as_f64().unwrap() > 3.0, "{after}");
        assert!(crate::worst_gain::beside(after, 2).starts_with(&format!(" (weaker side: {weak}, ")), "{after}");
        spots().remove(&h);
    }
}

/// With "trust the read" the sides are the hero and the villain, the villain's gain being his read's and his free play's weighed by the trust.
#[test]
fn the_weaker_side_under_a_trusted_read() {
    let r = bb_against_btn(json!({}));
    let h = r["handle"].as_str().unwrap().to_string();
    lock(&json!({"handle": h, "line": "", "strategy": {"all": [0.0, 0.0, 1.0]}, "max_iterations": 3, "accuracy": 0})).unwrap();
    let args = json!({"handle": h, "hero": "ip", "trust": 0.4, "max_iterations": 10, "accuracy": 0});
    let t = exploit::call("postflop_trust", &args).unwrap().unwrap().json;
    let p = &t["points"][0];
    let g = |k: &str| p["gaps"][k].as_f64().unwrap();
    let villain = 0.4 * g("read") + 0.6 * g("adapting");
    let weak = if g("hero") > villain { "BB" } else { "BTN" };
    for v in [p, &t["results"]] {
        assert_eq!(v["weaker_side"]["seat"], weak, "{v}");
        assert!((v["worst_gain"]["gain"].as_f64().unwrap() - g("hero").max(villain)).abs() < 1e-3, "{v}");
    }
    spots().remove(&h);
}

/// `calc_results` over `upi` on a spot nodelocked by `postflop_lock`: the exploitability the spot itself shows (until 2026-12-25 a nodelocked hand could leave its row there).
#[test]
fn pios_text_agrees_on_a_nodelocked_spot() {
    let spot = json!({"board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ,AJs", "bets": {"river": {"bet": "100"}}, "max_iterations": 40, "accuracy": 0, "threads": 1});
    let h = solve(&spot).unwrap().json["handle"].as_str().unwrap().to_string();
    let locked = lock(&json!({"handle": h, "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 40, "accuracy": 0})).unwrap().json;
    let shown = locked["after"]["exploitability"].as_f64().unwrap();
    let said = upi(&json!({"handle": h, "commands": "calc_results"})).unwrap().text;
    let pio: f64 = said.lines().find_map(|l| l.strip_prefix("Exploitable for: ")).unwrap().trim().parse().unwrap();
    assert!((pio - shown).abs() < 2e-3, "{pio} in {said:?}, shown {shown}");
    spots().remove(&h);
}

/// A solve in a storage without averages that stops above its target says why and what to do, in the answer and its text; one that gets there, one asked for
/// no target and one with averages say nothing.
#[test]
fn a_last_iterate_above_its_target_says_so() {
    let run = |more: Value| {
        let mut a = json!({"board": "As 7d 2c 9h 4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc,JcTc", "ip_range": "AhKs,QsQd,8h8d", "cap": 1,
            "bets": {"river": {"bet": "100", "raise": []}}, "max_iterations": 20, "accuracy": 0.001, "threads": 1, "spike_guard": false, "settle": false});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let out = solve(&a).unwrap();
        let handle = out.json["handle"].as_str().unwrap().to_string();
        let note = out.json["run"]["last_iterate_note"].as_str().map(String::from);
        assert_eq!(out.text.contains("keeps no average strategy"), note.is_some(), "{more}: {}", out.text);
        (handle, note)
    };
    for (storage, more) in [("low_memory", json!({"low_memory": true})), ("compact", json!({"storage": "compact"}))] {
        let (h, note) = run(more.clone());
        let note = note.unwrap_or_else(|| panic!("{storage}: nothing said"));
        // With the results a page shows, after every solve: Re-solve that gets there takes it away, one that does not brings it back.
        let shown = || results_json(&get(&h).unwrap().lock().unwrap())["last_iterate_note"].as_str().map(String::from);
        assert_eq!(shown().as_ref(), Some(&note));
        for (accuracy, stays) in [(60.0, false), (0.0001, true)] {
            exploit::call("postflop_resolve", &json!({"handle": h, "accuracy": accuracy, "max_iterations": 10})).unwrap().unwrap();
            assert_eq!(shown().is_some(), stays, "{storage}, solved on to {accuracy} %");
        }
        if storage == "low_memory" {
            lock(&json!({"handle": h, "line": "check", "strategy": {"QsQd": [0.9, 0.1]}, "partial": true, "max_iterations": 10, "accuracy": 0.0001})).unwrap();
            assert!(shown().is_some_and(|n| n.contains("storage f32 gets nearer")), "a nodelock: {:?}, {} left", shown(), get(&h).unwrap().lock().unwrap().results.exploitability);
        }
        assert!(note.contains(&format!("storage {storage} keeps no average")) && note.contains("16bit"), "{note}");
        spots().remove(&h);
        for quiet in [json!({"accuracy": 60}), json!({"accuracy": 0})] {
            let mut a = more.clone();
            a.as_object_mut().unwrap().extend(quiet.as_object().unwrap().clone());
            let (h, note) = run(a);
            assert_eq!(note, None, "{storage}, {quiet}");
            spots().remove(&h);
        }
    }
    // A model that fixes every decision of its player: the exact answer to it says nothing of the solve before.
    let (h, note) = run(json!({"low_memory": true}));
    assert!(note.is_some());
    let model = json!({"postflop": {"any": {"stab": 0.9, "cbet": 0.9, "lead": 0.9, "fold_to_bet": 0.2, "raise_vs_bet": 0.0, "bet_size_pct": 100}}});
    let out = as_model::run(&json!({"handle": h, "model": model, "player": "ip", "accuracy": 0.0001})).unwrap().json;
    assert_eq!(out["run"]["exact_best_response"], true, "{}", out["run"]);
    assert_eq!(out["results"].get("last_iterate_note"), None);
    spots().remove(&h);
    // Stopped because it had settled, as asked. (A floor of its own: this last iterate goes round and never has both players' mistakes within the
    // default 0.5 % at once, only their average, now and then.)
    let (h, note) = run(json!({"low_memory": true, "settle": {"early": true, "floor_pct": 2}, "accuracy": 0.000001, "max_iterations": 20000}));
    let settled = get(&h).unwrap().lock().unwrap().kept.iterations;
    assert!(note.is_none() && settled < 20000, "{note:?} after {settled}");
    spots().remove(&h);
    for more in [json!({"storage": "f32"}), json!({"storage": "16bit"}), json!({"storage": "compact_avg"})] {
        let (h, note) = run(more.clone());
        assert_eq!(note, None, "{more}");
        spots().remove(&h);
    }
}

/// A mix nobody has solved in a test on a tree with matching suits solved once (`theta_postflop::support::untested`; there is none, so one is made up)
/// says so in the answer and when its file is opened; on a board without matching suits, and with every real mix, nothing is said.
#[test]
fn an_untested_mix_on_matching_suits_says_so() {
    let dir = theta_runtime::tempdir::TempDir::new("untested-mix");
    let file = dir.path().join("mix.theta").to_string_lossy().into_owned();
    for (board, variant, says) in [("Ks8s4d7d", Some(theta_postflop::kernel::CfrVariant::IregPrmPlus), true), ("Ks8h4d7c", Some(theta_postflop::kernel::CfrVariant::IregPrmPlus), false), ("Ks8s4d7d", None, false)] {
        notes::PRETEND_UNTESTED.with(|p| p.set(variant));
        let solved = solve(&json!({"board": board, "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,AKs", "ip_range": "QQ,JJ,AQs", "bets": {"turn": {"bet": "75"}, "river": {"bet": "75"}},
            "settle": false, "max_iterations": 10, "device": "cpu", "save": file})).unwrap();
        for (what, r) in [("solved", solved), ("opened", load(&json!({"file": file})).unwrap())] {
            let said = r.json["warnings"].to_string().contains("matching suits were solved once") && r.text.contains("warning: matching suits");
            assert_eq!(said, says, "{board} {what}: {}", r.json["warnings"]);
        }
    }
    notes::PRETEND_UNTESTED.with(|p| p.set(None));
}

/// Linear averaging never prunes (the owner, 2026-12-28): the same answer to the bit as without, the settings say false, and the one who asked is told.
/// A file solved with it before opens as it is, with the sentence, and solves on without; its fingerprint is the game's.
#[test]
fn linear_runs_without_prune_and_says_so() {
    let args = |more: Value| {
        let mut a = json!({"board": "Ks8s4d7d", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,AKs", "ip_range": "QQ,JJ,AQs", "bets": {"turn": {"bet": "75"}, "river": {"bet": "75"}},
            "settle": false, "cfr_variant": "linear", "max_iterations": 60, "accuracy": 0, "device": "cpu", "threads": 1});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let sentence = "prune is off for linear: with it a solve converges far more slowly";
    let (with, without) = (solve(&args(json!({"prune": true}))).unwrap(), solve(&args(json!({"prune": false}))).unwrap());
    assert_eq!(with.json["exploitability"], without.json["exploitability"]);
    assert!(with.json["warnings"].to_string().contains(sentence) && with.text.contains(sentence), "{}", with.json["warnings"]);
    assert!(without.json.get("warnings").is_none());
    let spot = get(with.json["handle"].as_str().unwrap()).unwrap();
    let mut spot = spot.lock().unwrap();
    assert!(spot.kept.typed.as_ref().unwrap().prune == Some(false) && spot.engine.with_game(|g| g.kernel_options().prune.is_none()).unwrap());
    // An older file: solved on with pruning, which only its own name brings back, and saved with the settings of its call.
    spot.engine.with_game(|g| {
        g.prune_all_the_same(Default::default());
        (0..40).for_each(|_| g.iterate());
    }).unwrap();
    spot.kept.typed.as_mut().unwrap().prune = Some(true);
    spot.kept.iterations += 40;
    spot.results = spot_results(&mut spot).unwrap();
    let dir = theta_runtime::tempdir::TempDir::new("linear-pruned");
    let path = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
    let of = |f: &str| theta_postflop::save::Index::read(&mut std::io::BufReader::new(std::fs::File::open(f).unwrap())).unwrap();
    save_spot(&mut spot, &path("old.theta"), false).unwrap();
    let old = of(&path("old.theta"));
    assert_eq!(old.method(), (theta_postflop::method::SolvedBy::Variant(CfrVariant::Linear), true));
    let now = spot.results.exploitability;
    drop(spot);
    let opened = load(&json!({"file": path("old.theta")})).unwrap();
    assert!((opened.json["exploitability"].as_f64().unwrap() - now).abs() < 1e-6);
    assert!(opened.json["file_info"]["notes"].to_string().contains(sentence) && opened.json["spot"]["prune"] == false, "{}", opened.json["file_info"]["notes"]);
    let handle = opened.json["handle"].as_str().unwrap();
    exploit::call("postflop_resolve", &json!({"handle": handle, "accuracy": 0, "max_iterations": 40})).unwrap().unwrap();
    let spot = get(handle).unwrap();
    let mut spot = spot.lock().unwrap();
    save_spot(&mut spot, &path("new.theta"), false).unwrap();
    let new = of(&path("new.theta"));
    assert_eq!(new.method(), (theta_postflop::method::SolvedBy::Variant(CfrVariant::Linear), false));
    assert!(new.meta["fingerprint"].is_string() && new.meta["fingerprint"] == old.meta["fingerprint"]);
    assert!(new.meta["changes"].to_string().contains("pruning"), "{}", new.meta["changes"]);
    assert!(spot.kept.iterations == 140 && spot.results.exploitability.is_finite());
}

/// A variant no GPU has is solved on the CPU's own (reduced) tree, also where device both cannot take the bunching and the GPU would be the faster:
/// until 2026-12-28 exact bunching hid the variant, the GPU stayed chosen and the CPU solved the tree written out for it.
#[test]
fn a_variant_for_the_cpu_keeps_its_tree_whatever_else_both_refuses() {
    device::PRETEND_GPU.with(|p| p.set(true));
    let answer = |device: &str, more: Value| {
        let mut a = json!({"board": "Ks8s4d7d", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,AKs", "ip_range": "QQ,JJ,AQs", "device": device, "cap": 1,
            "bets": {"turn": {"bet": "75"}, "river": {"bet": "75"}}, "settle": false, "max_iterations": 10, "threads": 1,
            "bunching": {"folded": [{"seat": "U8", "range": "22+,A2s+,KTs+"}], "method": "exact"}});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let r = solve(&a).unwrap().json;
        (r["isomorphic"] == true, r["run"]["estimate"]["device"].as_str().unwrap().to_string(), r["run"]["device"].as_str().unwrap().to_string())
    };
    for device in ["both", "gpu", "auto"] {
        // (The stand-in chooses the GPU: without a variant of the CPU's its tree is the full one.)
        let (reduced, chosen, _) = answer(device, json!({}));
        assert!(!reduced && chosen == "gpu", "{device}: {chosen}");
        for more in [json!({"cfr_variant": "pcfr+"}), json!({"prune": true})] {
            assert_eq!(answer(device, more.clone()), (true, "cpu".into(), "cpu".into()), "{device} {more}");
        }
    }
    device::PRETEND_GPU.with(|p| p.set(false));
}

/// Default on the handle of a Fast solve goes on with it, and warns of all that a new solve would, once: a variant that does not prune, a mix without a
/// test, the payoffs, the folded players. Until 2026-12-28 it warned of nothing.
#[test]
fn going_on_from_a_fast_solve_keeps_its_warnings() {
    notes::PRETEND_UNTESTED.with(|p| p.set(Some(theta_postflop::kernel::CfrVariant::IregPrmPlus)));
    let call = |mode: &str, handle: &str, prune: bool| {
        solve(&json!({"board": "Ks8s4d7d", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,AKs", "ip_range": "QQ,JJ,AQs", "bets": {"turn": {"bet": "75"}, "river": {"bet": "75"}},
            "settle": false, "cfr_variant": "linear", "prune": prune, "device": "cpu", "threads": 1, "mode": mode, "handle": handle, "accuracy": if mode == "fast" { 5.0 } else { 0.05 },
            "bunching": {"folded": [{"seat": "U8", "range": "22+,A2s+,KTs+"}], "method": "marginal"}})).unwrap()
    };
    let (fast, new) = (call("fast", "went-on", true), call("default", "new", true));
    let on = call("default", "went-on", true);
    assert!(on.json["run"]["continued_from"].is_u64(), "{}", on.json["run"]);
    assert_eq!(on.json["warnings"].as_array().unwrap().len(), 2, "{}", on.json["warnings"]);
    assert_eq!(on.json["warnings"], new.json["warnings"]);
    assert_eq!(on.json["warnings"], fast.json["warnings"]);
    assert_eq!(on.json["run"]["bunching"], new.json["run"]["bunching"]);
    assert_eq!(on.text.matches("warning: ").count(), 2, "{}", on.text);
    // Only who asked for prune is told: the same question without it goes on with the same solve.
    call("fast", "unasked", true);
    let on = call("default", "unasked", false);
    assert!(on.json["run"]["continued_from"].is_u64() && !on.json["warnings"].to_string().contains("prune"), "{}", on.json["warnings"]);
    notes::PRETEND_UNTESTED.with(|p| p.set(None));
    // An estimate alone says it too.
    let e = solve(&json!({"board": "Ks8s4d7d", "pot": 10, "stack": 20, "oop_range": "AA", "ip_range": "QQ", "cfr_variant": "iro-prm+", "prune": true, "estimate_only": true})).unwrap();
    assert!(e.json["warnings"][0] == "prune is off for iro-prm+, which skips no actions" && e.text.contains("warning: prune is off"), "{}", e.json["warnings"]);
}

/// The operations that solve many spots say it once, and their spot is as it ran.
#[test]
fn reports_patterns_and_auto_sizing_say_that_linear_does_not_prune() {
    let spot = json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK", "ip_range": "QQ,JJ", "bets": {"flop": {"bet": "75"}, "turn": {"bet": ""}, "river": {"bet": ""}},
        "cfr_variant": "linear", "prune": true, "accuracy": 5, "settle": false, "bunching": "none", "threads": 2});
    let args = json!({"spot": spot, "flops": ["Ks8s4d"], "device": "cpu"});
    let mut river = spot.clone();
    river["board"] = json!("Ks8s4d7d2c");
    river["bets"] = json!({"river": {"bet": "75"}});
    let answers = [crate::postflop::report(&args).unwrap(), crate::patterns::run(&args).unwrap(), auto_sizing::run(&json!({"spot": river, "streets": ["river"], "bets": [50, 100], "rounds": 1})).unwrap()];
    for (r, which) in answers.iter().zip(["report", "patterns", "auto sizing"]) {
        assert_eq!(r.json["prune_warning"], "prune is off for linear: with it a solve converges far more slowly", "{which}");
        assert_eq!(r.text.matches("warning: prune is off for linear").count(), 1, "{which}: {}", r.text);
    }
    assert!(answers[0].json["spot"]["prune"] == false && answers[1].json["report"]["spot"]["prune"] == false);
    // From memory the answer is one for both who ask for prune and who don't; the warning is only the first's.
    let mut unasked = args.clone();
    unasked["spot"]["prune"] = json!(false);
    for run in [crate::postflop::report, crate::patterns::run] {
        let quiet = run(&unasked).unwrap();
        assert!(quiet.json["prune_warning"].is_null() && !quiet.text.contains("prune is off"), "{}", quiet.text);
        let told = run(&args).unwrap();
        assert!(told.json["prune_warning"].is_string() && told.text.matches("warning: prune is off for linear").count() == 1, "{}", told.text);
    }
    assert!(crate::postflop::report(&unasked).unwrap().json["cached"] == true);
    // The other way round, on spots nobody has asked for yet: first without, and the one who asks for it then is told from memory.
    for (run, pot) in [(crate::postflop::report as fn(&Value) -> Result<Output, String>, 11), (crate::patterns::run, 12)] {
        let ask = |prune: bool| {
            let mut a = args.clone();
            (a["spot"]["pot"], a["spot"]["prune"]) = (json!(pot), json!(prune));
            run(&a).unwrap()
        };
        let quiet = ask(false);
        assert!(quiet.json["cached"] != true && quiet.json["prune_warning"].is_null() && !quiet.text.contains("prune is off"), "{}", quiet.text);
        let told = ask(true);
        // (The patterns read the report's memory and do not say so.)
        assert!(pot == 12 || told.json["cached"] == true, "solved again: {}", told.json["cached"]);
        assert!(told.json["prune_warning"].is_string() && told.text.matches("warning: prune is off for linear").count() == 1, "{}", told.text);
    }
}
