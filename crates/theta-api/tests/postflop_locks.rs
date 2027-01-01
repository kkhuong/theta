//! Locks on decisions after the flop of a whole-hand Monte Carlo solve (the port's own: HRC
//! accepts such a lock but fails when it shows the node). Such a decision keeps a strategy per
//! bucket of the card abstraction; a lock is per bucket (`buckets`), by hand class with the
//! stand-in abstraction whose buckets are the classes, `"current"`, or a range mapped onto the
//! buckets through a board (`theta_preflop::mc::boardlock`).

use theta_runtime::tempdir::TempDir;
use theta_api::call;
use serde_json::{json, Value};

/// A flop decision of BB after SB limps and BB checks: decision 2.
const FLOP: usize = 2;

fn hand(abstraction: &str) -> Value {
    json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "rng_state": [1, 2, 3, 4], "full": true, "abstraction": abstraction,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0]},
        "postflop": {"type": "basic"},
    })
}

fn with(mut base: Value, more: Value) -> Value {
    for (k, v) in more.as_object().unwrap() {
        base[k] = v.clone();
    }
    base
}

fn decisions(result: &Value) -> Vec<Value> {
    result["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "decision").cloned().collect()
}

/// The strategy of an action of a decision, per bucket; not a number for one without a strategy.
fn strategy(result: &Value, decision: usize, action: usize) -> Vec<f64> {
    let d = &decisions(result)[decision];
    d["actions"][action]["strategy"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()
}

/// Whether a lock on what was played holds after more deals: a bucket that had no strategy to lock may have learnt one.
fn assert_held(now: &[f64], locked: &[f64]) {
    assert_eq!(now.len(), locked.len());
    for (bucket, (now, locked)) in now.iter().zip(locked).enumerate() {
        assert!((now - locked).abs() < 1e-6 || locked.is_nan(), "bucket {bucket}: {now} for {locked}");
    }
}

fn have_abstractions() -> bool {
    call("nash", &with(hand("default"), json!({"estimate_only": true}))).is_ok()
}

fn temp(dir: &TempDir, name: &str) -> String {
    dir.file(name)
}

#[test]
fn a_lock_by_class_holds_through_sampling_and_unlock_restores_it() {
    let range = "TT+, AK, 72o:0.5";
    let locked = call("nash", &with(hand("classes"), json!({
        "iterations": 6000, "lock_after": 2000,
        "locks": [{"node": FLOP, "action": 1, "range": range}],
    })))
    .unwrap()
    .json;
    assert_eq!(decisions(&locked)[FLOP]["street"], 1);
    let wanted: Vec<f64> = theta_preflop::range::parse_range(range).unwrap().iter().map(|&x| f64::from(x)).collect();
    // The strategy shown is what was locked, after 6000 more deals.
    assert_eq!(strategy(&locked, FLOP, 1), wanted);
    let fold: Vec<f64> = strategy(&locked, FLOP, 0);
    assert!(fold.iter().zip(&wanted).all(|(f, w)| (f + w - 1.0).abs() < 1e-12));

    // The same with steps; unlocking lets the regrets play again.
    let steps = with(hand("classes"), json!({
        "iterations": 2000, "detail": ["locks"],
        "steps": [{"lock": {"node": FLOP, "action": 1, "range": range}}, {"iterate": {"iterations": 4000}}],
    }));
    let stepped = call("nash", &steps).unwrap().json;
    assert_eq!(strategy(&stepped, FLOP, 1), wanted);
    assert_eq!(decisions(&stepped)[FLOP]["actions"][1]["locked"], true);
    let mut released = steps.clone();
    released["steps"].as_array_mut().unwrap().extend([json!({"unlock": {"node": FLOP, "action": 1}}), json!({"iterate": {"iterations": 4000}})]);
    let released = call("nash", &released).unwrap().json;
    assert_eq!(decisions(&released)[FLOP]["actions"][1]["locked"], false);
    let now = strategy(&released, FLOP, 1);
    assert!(now.iter().zip(&wanted).any(|(a, b)| (a - b).abs() > 0.05), "the strategy did not move after the unlock");
    assert!(decisions(&released)[FLOP]["visits"].as_u64() > decisions(&stepped)[FLOP]["visits"].as_u64());

    // "current" locks the action as it is played, also after the flop.
    let current = call("nash", &with(hand("classes"), json!({
        "iterations": 0, "steps": [{"iterate": {"iterations": 3000}}, {"lock": {"node": FLOP, "action": 0, "range": "current"}}],
    })))
    .unwrap()
    .json;
    let before = strategy(&current, FLOP, 0);
    let later = call("nash", &with(hand("classes"), json!({
        "iterations": 0,
        "steps": [{"iterate": {"iterations": 3000}}, {"lock": {"node": FLOP, "action": 0, "range": "current"}}, {"iterate": {"iterations": 3000}}],
    })))
    .unwrap()
    .json;
    assert_held(&strategy(&later, FLOP, 0), &before);

    // set_strategy too.
    let set = call("nash", &with(hand("classes"), json!({
        "iterations": 1000, "steps": [{"set_strategy": {"node": FLOP, "ranges": [null, "AA, KK"]}}, {"iterate": {"iterations": 1000}}],
    })))
    .unwrap()
    .json;
    let aces_kings: Vec<f64> = theta_preflop::range::parse_range("AA, KK").unwrap().iter().map(|&x| f64::from(x)).collect();
    assert_eq!(strategy(&set, FLOP, 1), aces_kings);
}

#[test]
fn locks_after_the_flop_are_saved_and_loaded() {
    let dir = TempDir::new("postflop-locks");
    let path = temp(&dir, "saved.hrcz");
    let range = "AA, KK:0.75, 72o:0.5";
    let locked = call("nash", &with(hand("classes"), json!({
        "iterations": 3000, "lock_after": 1000, "save": path,
        "locks": [{"node": FLOP, "action": 1, "range": range}, {"node": 8, "action": 2, "range": "current"}],
    })))
    .unwrap()
    .json;
    let wanted: Vec<f64> = theta_preflop::range::parse_range(range).unwrap().iter().map(|&x| f64::from(x)).collect();
    // The file holds the lock records.
    let raw = call("load", &json!({"path": path, "raw": true})).unwrap().json;
    let locks: Vec<&Value> =
        raw["nodes"].as_array().unwrap().iter().filter(|n| n["data"]["locked"].as_array().is_some_and(|l| !l.is_empty())).collect();
    assert_eq!(locks.len(), 2);
    assert!(locks.iter().all(|n| n["street"].as_u64() > Some(0)));
    // Loaded and sampled further, the locks hold.
    let loaded = call("load", &json!({"path": path, "iterations": 3000, "threads": 1, "full": true, "detail": ["locks"]})).unwrap().json;
    assert_eq!(strategy(&loaded, FLOP, 1), wanted);
    // The file keeps locks in single precision, as HRC's.
    let single: Vec<f64> = strategy(&locked, 8, 2).iter().map(|&x| f64::from(x as f32)).collect();
    assert_held(&strategy(&loaded, 8, 2), &single);
    assert_eq!(decisions(&loaded)[8]["actions"][2]["locked"], true);
}

#[test]
fn a_range_is_mapped_onto_the_buckets_through_a_board() {
    if !have_abstractions() {
        eprintln!("HRC's abstraction files are not available; skipping");
        return;
    }
    let base = with(hand("default"), json!({"iterations": 2000}));
    // Without a board there is nothing to map a range per class onto.
    let refused = call("nash", &with(base.clone(), json!({"locks": [{"node": FLOP, "action": 1, "range": "AA"}]}))).unwrap_err();
    assert!(refused.contains("give a board"), "{refused}");
    let range = "AA, KK, 72o:0.5, Ah5h";
    let board = "AsKd7h";
    let before = call("nash", &base).unwrap().json;
    let locked = call("nash", &with(base.clone(), json!({"steps": [{"lock": {"node": FLOP, "action": 1, "range": range, "board": board}}]})))
        .unwrap()
        .json;
    let shown = strategy(&locked, FLOP, 1);
    assert_eq!(shown.len(), 1024);
    // What the lock should be: the mean of the combos of the board in each bucket, the current frequency elsewhere.
    let combos = theta_preflop::hands::combos();
    let weights: Vec<f64> = (0..1326)
        .map(|c| {
            let name = theta_preflop::cards::cards_to_string(combos.cards[c]);
            let class = theta_preflop::range::parse_range("AA, KK, 72o:0.5").unwrap()[combos.class[c] as usize] as f64;
            class + if name == "Ah5h" { 1.0 } else { 0.0 }
        })
        .collect();
    // The buckets of the board, from a solver of the same hand.
    let solver_buckets = board_buckets_of(&base, board);
    let (expected, reached) = theta_preflop::mc::boardlock::frequencies_on_board(&solver_buckets, &weights, &strategy(&before, FLOP, 1));
    assert!(reached > 50, "{reached}");
    for (b, (s, e)) in shown.iter().zip(&expected).enumerate() {
        assert!((s - e).abs() < 1e-12 || (s.is_nan() && e.is_nan()), "bucket {b}: {s} vs {e}");
    }
    // Per bucket directly.
    let per_bucket: Vec<f64> = (0..1024).map(|b| (b % 7) as f64 / 6.0).collect();
    let direct = call("nash", &with(base.clone(), json!({"steps": [{"lock": {"node": FLOP, "action": 0, "buckets": per_bucket}}, {"iterate": {"iterations": 2000}}]})))
        .unwrap()
        .json;
    assert_eq!(strategy(&direct, FLOP, 0), per_bucket);
    let wrong = call("nash", &with(base, json!({"steps": [{"lock": {"node": FLOP, "action": 0, "buckets": [0.5, 0.5]}}]}))).unwrap_err();
    assert!(wrong.contains("2 frequencies for 1024 buckets"), "{wrong}");
}

/// The bucket of each combo at the flop decision on `board`, from the abstractions a saved
/// hand names (as the range export finds them).
fn board_buckets_of(base: &Value, board: &str) -> Vec<Option<usize>> {
    let dir = TempDir::new("postflop-locks");
    let path = temp(&dir, "buckets.hrcz");
    call("nash", &with(base.clone(), json!({"iterations": 0, "save": path}))).unwrap();
    let raw = call("load", &json!({"path": path, "raw": true})).unwrap().json;
    let list = &raw["settings"]["engine"]["configuration"]["abstractions"];
    let registry = theta_preflop::abstraction::Registry::global();
    let chosen: Vec<_> = (1..=3).map(|s| registry.require(list[s]["id"].as_str().unwrap()).unwrap()).collect();
    let set = registry.set(chosen[0], chosen[1], chosen[2]).unwrap();
    let streets = theta_preflop::cards::Board::parse(board).unwrap().streets;
    let buckets = set.combo_buckets(1, &streets[..=1], 0).unwrap().unwrap();
    let combos = theta_preflop::hands::combos();
    (0..1326).map(|c| (combos.cards[c] & streets[1] == 0 && buckets[c] >= 0).then(|| buckets[c] as usize)).collect()
}

