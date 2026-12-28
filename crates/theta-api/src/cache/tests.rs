use super::*;
use std::cell::Cell;

fn temp_cache(tag: &str) -> (theta_runtime::tempdir::TempDir, Cache) {
    let td = theta_runtime::tempdir::TempDir::new(&format!("cache-{tag}"));
    let dir = td.to_path_buf();
    (td, Cache { dir, limit_bytes: 1 << 30, version: "test-1".into(), build: "b".into() })
}

#[test]
fn spot_fingerprint_is_the_spot_not_the_solving() {
    let base = json!({"board": "Ks7d2c", "pot": 6.1, "ante": 0, "stack": 37.7, "oop_range": "AA,KK", "ip_range": "QQ, AK", "accuracy": 0.5});
    let fp = |v: &Value| spot_fingerprint("postflop_solve", v);
    let same = |change: Value| {
        let mut v = base.clone();
        for (k, x) in change.as_object().unwrap() {
            v[k] = x.clone();
        }
        fp(&v)
    };
    assert_eq!(fp(&base).len(), 16);
    // Solving, output and file settings, spaces in a range, a default given or not: the same spot.
    for change in [json!({"accuracy": 0.2}), json!({"max_iterations": 50, "threads": 2, "mode": "fast", "storage": "u16"}), json!({"ip_range": "QQ,AK"}),
                   json!({"save": "/tmp/x.theta", "handle": "h1", "hands": true}), json!({"pot": 6.10})] {
        assert_eq!(same(change.clone()), fp(&base), "{change}");
    }
    // The spot itself: a different one.
    for change in [json!({"board": "Kh7d2c"}), json!({"pot": 6}), json!({"stack": 97}), json!({"oop_range": "AA"}),
                   json!({"bets": {"flop": {"bet": "33"}}}), json!({"cap": 4}), json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}})] {
        assert_ne!(same(change.clone()), fp(&base), "{change}");
    }
    // Another operation with the same arguments is another spot.
    assert_ne!(spot_fingerprint("postflop_report", &base), fp(&base));
    // Push/fold to full tree, ante or a stack changed: a different preflop spot; iterations or seed: the same.
    let nash = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first"});
    let n = |extra: Value| {
        let mut v = nash.clone();
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        spot_fingerprint("nash", &v)
    };
    assert_eq!(n(json!({"iterations": 50, "seed": 7})), n(json!({})));
    let flops = |rule: Value| n(json!({"postflop": {"type": "realization", "accuracy_of": rule}}));
    assert_eq!(flops(json!("mean gain")), flops(json!("largest gain")), "how exact the flop solves are");
    assert_eq!(flops(json!("mean gain")), n(json!({"postflop": {"type": "realization"}})), "as a result kept before the setting has it");
    assert_ne!(n(json!({"engine": "monte_carlo"})), n(json!({})));
    assert_ne!(n(json!({"ante": 0})), n(json!({})));
    assert_ne!(n(json!({"stacks": [1000, 1000, 900]})), n(json!({})));
    let op = fingerprint_op(&json!({"operation": "nash", "args": nash, "result": n(json!({}))})).unwrap();
    assert_eq!(op.json["stale"], json!(false));
    let op = fingerprint_op(&json!({"operation": "nash", "args": nash, "result": n(json!({"ante": 0}))})).unwrap();
    assert_eq!(op.json["stale"], json!(true));
    assert_eq!(fingerprint_op(&json!({"operation": "nash", "args": nash})).unwrap().json["stale"], Value::Null);
    assert!(fingerprint_op(&json!({"operation": "nope", "args": {}})).is_err());
}

fn nash_args() -> Value {
    json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 50})
}

/// The real `nash`, counting how often it ran.
fn solve_counted<'a>(count: &'a Cell<u32>) -> impl Fn(&Value) -> Result<Output, String> + 'a {
    move |a: &Value| {
        count.set(count.get() + 1);
        crate::call_uncached("nash", a)
    }
}

fn without_marks(mut v: Value) -> Value {
    if let Some(m) = v.as_object_mut() {
        m.remove("cached");
        m.remove("cache");
    }
    v
}

#[test]
fn same_arguments_hit_with_the_same_json() {
    let (_td, cache) = temp_cache("hit");
    let n = Cell::new(0);
    let first = cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    // Key order, 1000 vs 1000.0, defaults written out and threads do not matter.
    let same = json!({"small_blind": 50.0, "ante": 0, "big_blind": 100, "stacks": [1000.0, 1000], "iterations": 50,
                      "threads": 3, "engine": "enumerated"});
    let second = cache.through("nash", &same, solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 1, "the second call is answered from the cache");
    assert_eq!(second.json["cached"], true);
    assert!(second.json["cache"]["solve_seconds"].as_f64().is_some());
    assert_eq!(without_marks(second.json.clone()), first.json);
    assert!(first.json.get("cached").is_none());
}

#[test]
fn a_changed_result_argument_misses() {
    let (_td, cache) = temp_cache("miss");
    let n = Cell::new(0);
    cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    let mut other = nash_args();
    other["stacks"] = json!([1000, 900]);
    let out = cache.through("nash", &other, solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 2);
    assert!(out.json.get("cached").is_none());
    // cache: false solves again and the operation never sees the flag.
    let mut off = nash_args();
    off["cache"] = json!(false);
    cache.through("nash", &off, solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 3);
}

#[test]
fn a_new_version_or_build_misses() {
    let (_td, cache) = temp_cache("version");
    let n = Cell::new(0);
    cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    let newer = Cache { version: "test-2".into(), ..cache.clone() };
    assert_ne!(cache.key("nash", &nash_args()), newer.key("nash", &nash_args()));
    newer.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 2);
    // An entry under the right key but written by another version is a miss, and removed.
    let key = cache.key("nash", &nash_args());
    let path = cache.entry(&key);
    let mut entry: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    entry["version"] = json!("test-0");
    std::fs::write(&path, entry.to_string()).unwrap();
    cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 3);
}

#[test]
fn a_corrupt_entry_is_ignored() {
    let (_td, cache) = temp_cache("corrupt");
    let n = Cell::new(0);
    cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    let key = cache.key("nash", &nash_args());
    std::fs::write(cache.entry(&key), b"{\"format\": 1, \"json\": {trunc").unwrap();
    let out = cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 2, "solved again");
    assert!(out.json.get("cached").is_none());
    // And stored again: the next call hits.
    let out = cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
    assert_eq!((n.get(), out.json["cached"].clone()), (2, json!(true)));
}

/// Another program between placing a tree and its entry: the reader finds two that do not fit, and takes neither away.
#[test]
fn a_reader_leaves_a_store_under_way_alone() {
    let (td, cache) = temp_cache("under-way");
    let solve = |args: &Value| {
        theta_runtime::files::write_whole(args["save"].as_str().unwrap().as_ref(), "a tree").unwrap();
        Ok(Output { json: json!({"saved": {"file": args["save"]}}), text: String::new() })
    };
    let args = json!({"board": "Ks7d2c", "pot": 6, "ante": 0, "stack": 40, "oop_range": "AA", "ip_range": "KK", "save": td.join("out.theta")});
    cache.through("postflop_solve", &args, solve).unwrap();
    let tree = std::fs::read_dir(&cache.dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "theta") && !p.ends_with("out.theta")).unwrap();
    let entry = tree.with_extension("json");
    std::fs::write(&tree, "the newer tree").unwrap();
    let staged = tree.with_extension("json.1-1.tmp");
    std::fs::write(&staged, "its entry").unwrap();
    let plan = Plan::of("postflop_solve", &args).unwrap();
    let key = cache.key("postflop_solve", &plan.args);
    assert!(cache.lookup("postflop_solve", &key, &plan, None).is_none() && tree.exists() && entry.exists());
    // No store: a damaged answer goes, as before.
    std::fs::remove_file(&staged).unwrap();
    assert!(cache.lookup("postflop_solve", &key, &plan, None).is_none() && !tree.exists() && !entry.exists());
}

#[test]
fn least_recently_used_entries_are_evicted() {
    let (_td, mut cache) = temp_cache("evict");
    let n = Cell::new(0);
    let args = |bb: u32| json!({"stacks": [1000, 1000], "big_blind": bb, "small_blind": 50, "ante": 0, "iterations": 20});
    cache.through("nash", &args(100), solve_counted(&n)).unwrap();
    let one = cache.stats()["bytes"].as_u64().unwrap();
    // Room for two entries.
    cache.limit_bytes = one * 2 + one / 2;
    // The order of use is the files' times: set by hand, minutes apart, so no clock's step can make two of them equal.
    let used = |bb: u32, minutes_ago: u64| {
        let time = SystemTime::now() - std::time::Duration::from_secs(60 * minutes_ago);
        let file = std::fs::File::options().append(true).open(cache.entry(&cache.key("nash", &args(bb)))).unwrap();
        file.set_modified(time).unwrap();
    };
    used(100, 30);
    cache.through("nash", &args(110), solve_counted(&n)).unwrap();
    used(110, 20);
    // A hit renews the first.
    cache.through("nash", &args(100), solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 2);
    cache.through("nash", &args(120), solve_counted(&n)).unwrap();
    assert_eq!(cache.stats()["entries"], 2);
    // 110 was the least recently used: gone; 100 still answers.
    cache.through("nash", &args(100), solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 3);
    cache.through("nash", &args(110), solve_counted(&n)).unwrap();
    assert_eq!(n.get(), 4);
    assert_eq!(cache.clear(), 2);
    assert_eq!(cache.stats()["entries"], 0);
}

#[test]
#[cfg(unix)]
fn the_limit_respects_free_disk_space() {
    let (_td, cache) = temp_cache("disk");
    let cache = Cache { limit_bytes: u64::MAX, ..cache };
    let free = free_disk_bytes(&cache.dir).expect("df works here");
    assert!(free > 0);
    // Other programs write meanwhile: within 1%.
    let limit = cache.effective_limit(0) as f64;
    assert!((limit - free as f64 / 10.0).abs() < free as f64 / 1000.0, "{limit} vs {free}");
    let small = Cache { limit_bytes: 1000, ..cache };
    assert_eq!(small.effective_limit(0), 1000);
}

#[test]
fn ranges_and_ignored_fields_are_normalised() {
    let (_td, cache) = temp_cache("canon");
    let a = json!({"oop_range": "AA, KK,QQ", "board": "Kh7d2c", "threads": 4, "save": "x.theta"});
    let b = json!({"oop_range": "AA,KK,QQ", "board": "Kh7d2c", "progress": true});
    assert_eq!(cache.key("postflop_solve", &a), cache.key("postflop_solve", &b));
    let with_null = json!({"oop_range": "AA,KK,QQ", "board": "Kh7d2c", "memory_mb": null, "bunching": null});
    assert_eq!(cache.key("postflop_solve", &b), cache.key("postflop_solve", &with_null));
    let c = json!({"oop_range": "AA,KK", "board": "Kh7d2c"});
    assert_ne!(cache.key("postflop_solve", &a), cache.key("postflop_solve", &c));
    // Monte Carlo: the seed is part of the key.
    let mc = |seed: u64| json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "seed": seed});
    assert_ne!(cache.key("nash", &mc(1)), cache.key("nash", &mc(2)));
    let mut unseeded = mc(1);
    unseeded.as_object_mut().unwrap().remove("seed");
    assert_eq!(cache.key("nash", &mc(1)), cache.key("nash", &unseeded), "the default seed is 1");
}

/// The FGS depth is keyed by its number, so no answer solved at depth 1 stands for a request without a depth (which meant
/// 1 until 2026-12-24), and one depth said in different ways is one question.
#[test]
fn the_fgs_depth_is_keyed_by_its_number() {
    let cache = Cache { dir: "/nonexistent".into(), limit_bytes: 0, version: "1".into(), build: "a".into() };
    let one_question = |op: &str, args: &dyn Fn(Value) -> Value, depth: u64| {
        let key = |more: Value| {
            let mut equity = json!({"model": "fgs", "payouts": [50, 30, 20]});
            equity.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            cache.key(op, &args(equity))
        };
        let bare = key(json!({}));
        for same in [json!({"depth": depth}), json!({"depth": null}), json!({"depth_rules": "auto"}), json!({"depth_rules": "default"}),
                     json!({"depth_rules": "2,4,3;5,7,2;2,10,1"}), json!({"depth": 1, "depth_rules": "auto"})] {
            assert_eq!(key(same.clone()), bare, "{op}: {same}");
        }
        for other in [json!({"depth": depth + 1}), json!({"depth_rules": "2,10,0"}), json!({"depth_3way": 2})] {
            assert_ne!(key(other.clone()), bare, "{op}: {other}");
        }
    };
    one_question("nash", &|e| json!({"stacks": [10, 10, 10], "equity": e}), 3);
    one_question("nash", &|e| json!({"stacks": [10, 10, 10, 10, 10], "equity": e}), 2);
    one_question("nash", &|e| json!({"stacks": vec![10; 8], "equity": e}), 1);
    one_question("postflop_solve", &|e| json!({"pot": 5, "equity": e}), 3);
    one_question("postflop_solve", &|e| json!({"pot": 5, "equity": e, "table": {"other_stacks": [10, 10, 10]}}), 2);
    one_question("postflop_report", &|e| json!({"spot": {"pot": 5, "equity": e, "table": {"other_stacks": [10, 10, 10]}}}), 2);
    one_question("postflop_solve", &|e| json!({"pot": 5, "equity": e, "table": {"table_stacks": [10, 10, 10, 10, 10], "seats": [4, 0]}}), 2);
    one_question("postflop_solve_multiway", &|e| json!({"pot": 5, "equity": e, "table_stacks": vec![10; 8]}), 1);
    assert_eq!(canonical("nash", &json!({"stacks": [10, 10], "equity": {"model": "icm", "payouts": [1]}}))["equity"], json!({"model": "icm", "payouts": [1]}));
}

/// The cache's own file cannot be written: the solve is answered all the same, with nothing of the cache in it. (Until 2026-12-25 the
/// solved tree was lost.) First a cache folder that cannot be, then a file that fails after the solve.
#[test]
fn a_cache_that_cannot_be_written_costs_no_solve() {
    let (td, good) = temp_cache("full");
    std::fs::write(td.join("file"), "x").unwrap();
    let bad = Cache { dir: td.join("file"), ..temp_cache("unused").1 };
    let args = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "handle": "cache-full",
                      "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1});
    let out = bad.through("postflop_solve", &args, |a| {
        assert!(a.get("save").is_none(), "{a}");
        crate::call_uncached("postflop_solve", a)
    });
    assert_eq!(out.unwrap().json["handle"], "cache-full");
    let out = good
        .through("postflop_solve", &args, |a| {
            let mut out = crate::call_uncached("postflop_solve", a)?;
            out.json["save_error"] = json!("no room");
            out.json["warnings"] = json!(["another", "not saved: no room"]);
            out.text = "answer\nwarning: another\nwarning: not saved: no room".into();
            Ok(out)
        })
        .unwrap();
    assert!(out.json.get("save_error").is_none());
    assert_eq!((&out.json["warnings"], out.text.as_str()), (&json!(["another"]), "answer\nwarning: another"));
    let again = Cell::new(false);
    good.through("postflop_solve", &args, |a| {
        again.set(true);
        crate::call_uncached("postflop_solve", a)
    })
    .unwrap();
    assert!(again.get(), "an answer without its tree was kept");
}

/// A Monte Carlo hand whose file cannot be written, with another hand's file at that path: that file is not this answer's. (On
/// 2026-12-25 the cache kept it and gave it out as the hand asked for.) Neither is an answer kept that says it was not saved.
#[test]
fn an_old_file_is_never_this_answers() {
    use theta_runtime::files::full;
    let (td, cache) = temp_cache("old-file");
    let hand = |stack: u64, save: &std::path::Path| {
        json!({"stacks": [stack, stack], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500, "save": save.to_string_lossy()})
    };
    let stack_in = |file: &std::path::Path| crate::call_uncached("load", &json!({"path": file.to_string_lossy()})).unwrap().json["start_equity"][0].clone();
    let solve = |a: &Value| crate::call_uncached("nash", a);
    let (file, other) = (td.join("hand.theta"), td.join("copy.theta"));
    crate::call_uncached("nash", &hand(300, &file)).unwrap();
    let old = stack_in(&file);
    full::set(&file, true);
    let out = cache.through("nash", &hand(1000, &file), solve).unwrap();
    full::set(&file, false);
    assert!(theta_runtime::unsaved::why(&out.json).is_some_and(|e| e.contains("No space")), "{}", out.json["warnings"]);
    assert!(out.text.contains("not saved"), "{}", out.text);
    assert_eq!(stack_in(&file), old, "the old file is as it was");
    let again = cache.through("nash", &hand(1000, &other), solve).unwrap();
    assert!(again.json["cached"].is_null() && theta_runtime::unsaved::why(&again.json).is_none(), "{}", again.json);
    assert_ne!(stack_in(&other), old, "another hand's file was given out");
    // Written this time, so kept: the third call is answered with this hand's file.
    let third = td.join("third.theta");
    let kept = cache.through("nash", &hand(1000, &third), |_| panic!("solved again")).unwrap();
    assert_eq!(kept.json["cached"], json!(true));
    assert_eq!(stack_in(&third), stack_in(&other));
}

/// A fast pack exists to be kept: an answer that cannot be is a failure of the pack, not a spot solved.
#[test]
fn a_pack_whose_answer_cannot_be_kept_says_so() {
    let (td, good) = temp_cache("pack");
    std::fs::write(td.join("file"), "x").unwrap();
    let args = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "handle": "cache-pack",
                      "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1, "cache_pin": "p"});
    let bad = Cache { dir: td.join("file"), ..temp_cache("pack-unused").1 };
    assert!(bad.through("postflop_solve", &args, |_| panic!("solved for nothing")).is_err());
    let full = good.through("postflop_solve", &args, |a| {
        let mut out = crate::call_uncached("postflop_solve", a)?;
        out.json["save_error"] = json!("no room");
        Ok(out)
    });
    assert!(full.unwrap_err().contains("no room"));
}

/// A cached answer copied over an older file on a full disk: that file stays whole, and the answer comes with the mark, not after another
/// solve.
#[test]
fn a_cached_file_never_cuts_an_older_one() {
    use theta_runtime::files::full;
    let (td, cache) = temp_cache("cut");
    let args = |save: &std::path::Path| json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500, "save": save.to_string_lossy()});
    cache.through("nash", &args(&td.join("first.theta")), |a| crate::call_uncached("nash", a)).unwrap();
    let file = td.join("older.theta");
    std::fs::write(&file, "an older hand").unwrap();
    let again = |file: &std::path::Path| cache.through("nash", &args(file), |a| crate::call_uncached("nash", a).map(|_| panic!("solved again")));
    full::set(&file, true);
    let out = again(&file).unwrap();
    full::set(&file, false);
    assert_eq!(std::fs::read(&file).unwrap(), b"an older hand");
    assert!(theta_runtime::unsaved::why(&out.json).is_some() && out.text.contains("not saved: ") && out.json["saved"].is_null(), "{}", out.json);
    assert!(theta_runtime::unsaved::why(&again(&file).unwrap().json).is_none());
    assert_eq!(std::fs::read(&file).unwrap(), std::fs::read(td.join("first.theta")).unwrap());
    // A folder that is not there is the call's mistake: the operation says so.
    assert!(cache.through("nash", &args(&td.join("none").join("x.theta")), |a| crate::call_uncached("nash", a)).is_err());
}

/// The tree is in the cache, its answer is not: nothing to open the tree by. For a pack a failure, and the tree does not stay behind.
#[test]
fn a_pack_whose_entry_cannot_be_kept_says_so() {
    use theta_runtime::files::full;
    let (_td, cache) = temp_cache("entry");
    let mut args = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "handle": "cache-entry",
                          "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1, "cache_pin": "p"});
    let key = cache.key("postflop_solve", &Plan::of("postflop_solve", &args).unwrap().args);
    let solve = |a: &Value| crate::call_uncached("postflop_solve", a);
    full::set(&cache.entry(&key), true);
    assert!(cache.through("postflop_solve", &args, solve).unwrap_err().contains("No space"));
    assert_eq!(cache.files().iter().filter(|(k, _)| *k == key).count(), 0, "the tree of an answer that is not there");
    // Without a pack the answer is what was asked for.
    args.as_object_mut().unwrap().remove("cache_pin");
    assert!(cache.through("postflop_solve", &args, solve).is_ok());
    full::set(&cache.entry(&key), false);
    args["cache_pin"] = json!("p");
    assert!(cache.through("postflop_solve", &args, solve).is_ok());
    assert!(cache.answer("postflop_solve", &args).is_some());
}

/// A pack's answer is there, and a later call that solves the spot again cannot be stored: the older answer, its tree and its pin stay
/// as they were, and so does a file another process is about to put there. (On 2026-12-25 all of it was deleted.)
#[test]
fn a_store_that_fails_keeps_the_answer_that_was_there() {
    use theta_runtime::files::full;
    let (td, cache) = temp_cache("keeps");
    let river = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "handle": "cache-keeps",
                       "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1});
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20});
    let sampled = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500});
    for (op, args, again) in [
        ("postflop_solve", &river, json!({"refresh": true})),
        ("nash", &hand, json!({"refresh": true})),
        // An answer without a file: a call that wants one solves again.
        ("nash", &sampled, json!({"save": td.join("hand.theta").to_string_lossy()})),
    ] {
        let with = |more: &Value| {
            let mut a = args.clone();
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            a
        };
        // (`refresh` is a report's argument; the cache reads it for any operation.)
        let solve = |a: &Value| {
            let mut a = a.clone();
            a.as_object_mut().unwrap().remove("refresh");
            crate::call_uncached(op, &a)
        };
        cache.through(op, &with(&json!({"cache_pin": "p"})), solve).unwrap();
        let key = cache.key(op, &Plan::of(op, args).unwrap().args);
        let other = cache.artifact(&key, "999-0.tmp.theta");
        std::fs::write(&other, "another process's").unwrap();
        let files = || {
            let mut f: Vec<_> = cache.files().into_iter().filter(|(k, _)| *k == key).map(|(_, p)| (p.clone(), std::fs::read(p).unwrap())).collect();
            f.sort();
            f
        };
        let before = files();
        for (part, pack) in [("json", false), ("json", true), ("pin", true)] {
            let mut a = with(&again);
            if pack {
                a["cache_pin"] = json!("p");
            }
            full::set(&cache.artifact(&key, part), true);
            let out = cache.through(op, &a, solve);
            full::set(&cache.artifact(&key, part), false);
            assert_eq!(out.as_ref().err().is_some_and(|e| e.contains("No space")), pack, "{op} {again} {part}: {:?}", out.as_ref().err());
            assert!(files() == before, "{op} {again}, {part} on a full disk: {:?}", files().iter().map(|f| &f.0).collect::<Vec<_>>());
            assert_eq!(cache.answer(op, args).unwrap().json["cached"], true);
        }
        assert_eq!(cache.pinned()[0]["pack"], "p");
        cache.clear();
        std::fs::remove_file(other).unwrap();
    }
}

/// A pack's call answered by the cache: a pin that cannot be written is an error, not an empty file that keeps the answer for nobody,
/// and such a file is written again. A pack does not take another one's answers.
#[test]
fn a_pin_is_whole_or_said() {
    use theta_runtime::files::full;
    let (_td, cache) = temp_cache("pin");
    let args = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20});
    let solve = |a: &Value| crate::call_uncached("nash", a);
    cache.through("nash", &args, solve).unwrap();
    let mut pinned = args.clone();
    pinned["cache_pin"] = json!("p");
    let pin = cache.artifact(&cache.key("nash", &Plan::of("nash", &args).unwrap().args), "pin");
    full::set(&pin, true);
    let e = cache.through("nash", &pinned, |_| panic!("solved again")).unwrap_err();
    assert!(e.contains("No space") && !pin.exists(), "{e}");
    assert!(cache.pin("nash", &args, "p").is_err());
    full::set(&pin, false);
    std::fs::write(&pin, "").unwrap();
    cache.through("nash", &pinned, |_| panic!("solved again")).unwrap();
    assert_eq!(std::fs::read_to_string(&pin).unwrap(), "p");
    cache.pin("nash", &args, "q").unwrap();
    assert_eq!(std::fs::read_to_string(&pin).unwrap(), "p");
    assert!(cache.pin("nash", &json!({"stacks": [900, 900], "big_blind": 100, "small_blind": 50, "ante": 0}), "p").is_err());
}

/// A read-only file is never replaced: by a new solve no more than by a cached answer, and it is said before the solve.
#[test]
fn a_read_only_file_is_refused_new_or_cached() {
    let (td, cache) = temp_cache("read-only");
    let args = |save: &std::path::Path| json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500, "save": save.to_string_lossy()});
    let kept = td.join("kept.theta");
    std::fs::write(&kept, "mine").unwrap();
    let mut p = std::fs::metadata(&kept).unwrap().permissions();
    p.set_readonly(true);
    std::fs::set_permissions(&kept, p).unwrap();
    let solve = |a: &Value| crate::call_uncached("nash", a);
    let new = cache.through("nash", &args(&kept), solve).unwrap_err();
    cache.through("nash", &args(&td.join("first.theta")), solve).unwrap();
    let cached = cache.through("nash", &args(&kept), solve).unwrap_err();
    assert!(new.contains("read-only") && new == cached, "{new} / {cached}");
    assert_eq!(std::fs::read(&kept).unwrap(), b"mine");
}

/// Stopped, and with the cheap bunching method where exact was refused: a pack is told that it was stopped.
#[test]
fn stopped_goes_before_second_best() {
    let (_td, cache) = temp_cache("stopped");
    let args = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20, "cache_pin": "p"});
    let answer = |cancelled: bool| {
        cache.through("nash", &args, |_| Ok(Output { json: json!({"run": {"cancelled": cancelled, "bunching": {"why_not_exact": "no room"}}}), text: String::new() }))
    };
    assert_eq!(answer(true).unwrap().json["run"]["cancelled"], true);
    assert!(answer(false).unwrap_err().contains("no room"));
}

/// The file kept with an answer is the one its own solve wrote. (Until 2026-12-26 the cache copied what lay at `save` after the solve: with two
/// spots saved to one path at once that was the other spot's file in four of ten tries, under a sum that fitted it.) Here the other
/// spot's file takes the place at the worst moment, for every operation that saves; and an answer that saved is still kept.
#[test]
fn the_file_kept_is_the_one_this_solve_wrote() {
    let (td, cache) = temp_cache("own-file");
    let river = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1});
    let players = json!([{"name": "BB", "stack": 20, "range": "QQ,99"}, {"name": "CO", "stack": 20, "range": "JJ,AK"}, {"name": "BTN", "stack": 20, "range": "TT,KQ"}]);
    let three = json!({"board": "Kh7d2c5s9h", "pot": 9, "ante": 0, "players": players, "bets": {"river": {"bet": [50], "raise": [], "allin": true}}, "cap": 1, "iterations": 20, "threads": 1});
    let sampled = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500});
    for (op, args, ext) in [("postflop_solve", &river, "theta"), ("postflop_solve_multiway", &three, "theta"), ("nash", &sampled, "theta"), ("nash", &sampled, "hrcz")] {
        cache.clear();
        let to = |name: &str| {
            let mut a = args.clone();
            a["save"] = json!(td.join(format!("{name}.{ext}")).to_string_lossy());
            a
        };
        let own = std::cell::RefCell::new(Vec::new());
        let first = cache.through(op, &to("shared"), |a| {
            let out = crate::call_uncached(op, a)?;
            let path = a["save"].as_str().unwrap();
            *own.borrow_mut() = std::fs::read(path).unwrap();
            std::fs::write(path, "another spot's file").unwrap();
            Ok(out)
        });
        first.unwrap();
        let again = cache.through(op, &to("later"), |_| panic!("{op} .{ext}: an answer that saved its file was not kept")).unwrap();
        assert_eq!(again.json["cached"], true);
        assert!(std::fs::read(td.join(format!("later.{ext}"))).unwrap() == *own.borrow(), "{op} .{ext}: the file of another spot");
    }
}

/// A file with the strategies alone does not answer a call that asks for the whole one (its precision is no part of the key); the whole one
/// answers both, and takes the small one's place.
#[test]
fn a_small_file_is_not_given_for_a_whole_one() {
    let (td, cache) = temp_cache("precision");
    let args = |name: &str, precision: Option<&str>| {
        let mut a = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "bets": {"river": {"bet": [50]}},
                           "max_iterations": 20, "threads": 1, "save": td.join(name).to_string_lossy()});
        if let Some(p) = precision {
            a["save_precision"] = json!(p);
        }
        a
    };
    let solved = Cell::new(0);
    let run = |a: &Value| {
        cache.through("postflop_solve", a, |a| {
            solved.set(solved.get() + 1);
            crate::call_uncached("postflop_solve", a)
        })
        .unwrap();
        let file = a["save"].as_str().unwrap();
        crate::call_uncached("postflop_load", &json!({"file": file})).unwrap().json["file_info"]["contents"].clone()
    };
    assert_eq!(run(&args("small.theta", Some("strategy16"))), "strategy");
    assert_eq!((run(&args("small2.theta", Some("strategy16"))), solved.get()), (json!("strategy"), 1));
    assert_eq!((run(&args("whole.theta", None)), solved.get()), (json!("full"), 2), "the small file for a whole one");
    assert_eq!((run(&args("whole2.theta", None)), solved.get()), (json!("full"), 2));
}

/// A file larger than the whole cache may be is not copied into it, to be thrown out at once: the caller has it, and nothing is left behind.
#[test]
fn a_file_larger_than_the_cache_is_not_copied() {
    let (td, mut cache) = temp_cache("too-large");
    cache.limit_bytes = 1000;
    let file = td.join("river.theta");
    let args = json!({"board": "Ks7s2h5h9c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "bets": {"river": {"bet": [50]}},
                      "max_iterations": 20, "threads": 1, "save": file.to_string_lossy()});
    let out = cache.through("postflop_solve", &args, |a| crate::call_uncached("postflop_solve", a)).unwrap();
    assert!(out.json["saved"].is_object() && std::fs::metadata(&file).unwrap().len() > 1000);
    let left: Vec<_> = std::fs::read_dir(&cache.dir).unwrap().flatten().map(|e| e.file_name()).filter(|n| n != "river.theta").collect();
    assert!(left.is_empty(), "{left:?}");
}

/// The two stop rules share their answers as far as they are as exact as asked: one by the largest gain answers a call by the mean; one by the mean
/// answers a call by the largest gain where that gain is within the accuracy too, and else the call is solved. What is given says the rule asked for,
/// which it meets, and the spot it opens goes on by it. A call that saves a file solves: the file says how its solve stopped.
#[test]
fn an_answer_of_the_other_rule_serves_where_it_is_as_exact() {
    let (td, cache) = temp_cache("rules");
    let solves = Cell::new(0);
    let solve = |a: &Value| {
        solves.set(solves.get() + 1);
        crate::call_uncached("postflop_solve", a)
    };
    let (mean, largest) = ("mean gain", "largest gain");
    let mut served = [0, 0];
    for (i, accuracy) in [8.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0, 0.5].into_iter().enumerate() {
        let by = |rule: &str, pot: u32| {
            json!({"board": "Ks7s2h5h9c", "pot": pot, "ante": 0, "stack": 150, "oop_range": "AA,QQ,JTs,A5s", "ip_range": "KK,JJ,AQs,87s", "handle": format!("rules-{i}-{pot}"),
                   "bets": {"river": {"bet": [75]}}, "accuracy": accuracy, "check_every": 2, "threads": 1, "accuracy_of": rule})
        };
        let ask = |a: &Value| {
            let before = solves.get();
            let has = cache.has("postflop_solve", a);
            let out = cache.through("postflop_solve", a, solve).unwrap().json;
            assert_eq!((has, out["cached"] == true), (solves.get() == before, solves.get() == before), "what `has` says is what is given");
            out
        };
        assert_eq!(spot_fingerprint("postflop_solve", &by(mean, 100)), spot_fingerprint("postflop_solve", &by(largest, 100)));
        let first = ask(&by(mean, 100));
        assert!(first["exploitability_pct"].as_f64().unwrap() <= accuracy && first["run"]["accuracy_of"] == mean, "{first}");
        let within = first["worst_gain"]["gain_pct"].as_f64().unwrap() <= accuracy;
        let strict = ask(&by(largest, 100));
        assert_eq!(strict["cached"] == true, within, "{accuracy} %: {}", first["worst_gain"]);
        assert!(strict["worst_gain"]["gain_pct"].as_f64().unwrap() <= accuracy);
        assert_eq!(strict["run"]["accuracy_of"], largest, "the rule asked for");
        served[usize::from(within)] += 1;
        let on = crate::call_uncached("postflop_resolve", &json!({"handle": strict["handle"], "max_iterations": 0})).unwrap().json;
        assert_eq!(on["run"]["accuracy_of"], largest, "the spot goes on by the rule asked for");
        // The other way round, on a spot of its own.
        let strict = ask(&by(largest, 101));
        assert!(strict["cached"].is_null());
        assert!(cache.has("postflop_solve", &by(largest, 101)), "{accuracy} %: not kept: {strict}");
        let given = ask(&by(mean, 101));
        assert_eq!((&given["cached"], &given["run"]["accuracy_of"]), (&json!(true), &json!(mean)), "{accuracy} %, always, as the solve arrived: {}", strict["run"]);
        // Asked with a file: solved, and the file says the rule asked for.
        let mut to_a_file = by(mean, 101);
        let file = td.join(format!("{i}.theta")).to_string_lossy().into_owned();
        to_a_file["save"] = json!(file);
        assert!(ask(&to_a_file)["cached"].is_null());
        assert_eq!(crate::call_uncached("postflop_load", &json!({"file": file})).unwrap().json["file_info"]["accuracy_of"], mean);
    }
    assert!(served[0] > 0 && served[1] > 0, "both cases met: {served:?}");
}

/// A solve by the largest gain that ran to its limit serves no call by the mean: in a storage without averages it may have been within the accuracy by
/// the mean and moved away again (0.563 % given, asked for 0.3 %, where a solve by the mean stops at 0.271 %; the reviewer's spots, 2026-12-28).
#[test]
fn a_solve_that_did_not_arrive_serves_no_call_of_the_other_rule() {
    let river = |bet: Value| json!({"river": {"bet": bet, "raise": ["a"]}});
    let (mut missed, mut spots) = (0, vec![]);
    for (board, storage, limit) in [("Ks9d5c2h2d", json!({"low_memory": true}), 200), ("Ks7s2h5h9c", json!({"storage": "compact"}), 700)] {
        let mut spot = json!({"board": board, "pot": 100, "ante": 0, "stack": 150, "oop_range": "AA,KQ,JT,98s", "ip_range": "KK,99,QJs,A5s",
                          "bets": river(json!([75, 150])), "accuracy": 0.3, "max_iterations": limit, "threads": 1});
        spot.as_object_mut().unwrap().extend(storage.as_object().unwrap().clone());
        spots.push(spot);
    }
    for (i, spot) in spots.iter().enumerate() {
        let (_td, cache) = temp_cache(&format!("limit-{i}"));
        let ask = |rule: &str| {
            let mut a = spot.clone();
            a["accuracy_of"] = json!(rule);
            cache.through("postflop_solve", &a, |a| crate::call_uncached("postflop_solve", a)).unwrap().json
        };
        let strict = ask("largest gain");
        let mean = ask("mean gain");
        println!("{}: strict {} after {}, mean {} after {}, cached {}", spot["board"], strict["exploitability_pct"], strict["run"]["iterations"], mean["exploitability_pct"], mean["run"]["iterations"], mean["cached"]);
        assert_eq!(mean["cached"] == true, strict["run"]["converged"] == true, "{i}");
        assert!(mean["exploitability_pct"].as_f64().unwrap() <= 0.3, "{i}: {}", mean["exploitability_pct"]);
        missed += usize::from(strict["run"]["converged"] == false);
    }
    assert!(missed > 0, "a solve that ran to its limit is met");
}

/// A report by the mean serves one by the largest gain only where every flop, and every solve against a player model, is within the accuracy, and the
/// other way round only where their averages are.
#[test]
fn a_report_of_the_other_rule_serves_by_every_flop() {
    use theta_runtime::gains::Rule;
    // (A row, and its solve against the model.)
    let row = |mean: f64, worst: f64| json!({"exploitability_pct": mean, "worst_gain": {"gain_pct": worst}});
    let against = |mut r: Value, model: Value| {
        r["villain_model"] = json!({"solved_again": model});
        r
    };
    let report = |flops: &[Value]| json!({"accuracy_of": "x", "spot": {"accuracy": 1.5, "accuracy_of": "x"}, "flops": flops});
    for (mut answer, worst, mean) in [
        (report(&[row(0.9, 1.0), row(1.4, 1.5)]), true, true),
        (report(&[row(0.9, 1.0), row(1.4, 1.6)]), false, true),
        (report(&[row(0.9, 1.0), row(1.6, 1.7)]), false, false),
        (report(&[against(row(0.9, 1.0), row(1.4, 1.6))]), false, true),
        (report(&[against(row(0.9, 1.0), row(1.6, 1.7))]), false, false),
        (report(&[]), false, false),
        (report(&[json!({})]), false, false),
        (json!({"flops": [row(0.1, 0.1)]}), false, false),
    ] {
        assert_eq!((rules::serves(Rule::Worst, &answer), rules::serves(Rule::Average, &answer)), (worst, mean), "{answer}");
        if answer["spot"].is_object() {
            rules::say("postflop_report", &json!({"spot": {}}), Rule::Average, &mut answer);
            assert_eq!((&answer["accuracy_of"], &answer["spot"]["accuracy_of"]), (&json!("mean gain"), &json!("mean gain")));
        }
    }
    let args = json!({"spot": {"pot": 5, "accuracy": 1.5}});
    let by = |r: &str| spot_fingerprint("postflop_report", &rules::by("postflop_report", &args, Rule::parse(r).unwrap()));
    assert_eq!((by("mean gain"), by("largest gain")), (spot_fingerprint("postflop_report", &args), spot_fingerprint("postflop_report", &args)));
}
