//! Bad and extreme input to the preflop and payout operations (`results/preflop_fuzz_2026-12-24`): every leaf of a valid
//! call replaced by numbers and values that make no sense. Always an answer in finite numbers or an error with a
//! message; never a panic, never minutes of work.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Valid calls, small enough to run hundreds of times.
fn calls() -> Vec<(&'static str, Value)> {
    let base = json!({"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0.1, "ante_type": "regular", "iterations": 2, "cache": false, "max_active": 2});
    let with = |more: Value| {
        let mut a = base.clone();
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let two = |more: Value| {
        let mut a = with(more);
        a["stacks"] = json!([10, 8]);
        a
    };
    vec![
        ("nash", with(json!({"splash": 1, "straddle": "single"}))),
        ("nash", with(json!({"equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 1}}}))),
        ("nash", with(json!({"equity": {"model": "icm", "payouts": [50, 30], "bounty": {"type": "knockout", "amount": 5}}}))),
        ("nash", with(json!({"equity": {"model": "icm", "payouts": [50, 30], "bounty": {"type": "progressive", "bounties": [5, 6, 7], "factor": 0.5}}}))),
        ("nash", with(json!({"equity": {"model": "mtt_icm", "payouts": [50, 30, 20], "other_stacks": [10, 20], "bounty": {"type": "progressive", "bounties": [5, 6, 7]}, "other_bounty": 5}}))),
        ("nash", with(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40], "milestone": {"target": 20}}}))),
        ("nash", with(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40], "other_stacks": [10], "other_bounty": 1, "bounty": {"type": "knockout", "amount": 5}}}))),
        ("nash", two(json!({"equity": {"model": "fgs", "payouts": [50, 30], "depth": 1, "depth_3way": 1, "next_level": {"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 0.25}}}))),
        ("nash", two(json!({"tree": {"type": "general", "preflop_allin_threshold": 40, "preflop_add_allin_spr": 7, "allowed_flats_per_raise": [1, 1], "max_bet": 5, "max_bet_total": 9, "max_raises_per_street": 2, "bet_increment": 0.5, "min_bet": 1, "caller_extra": 0.5, "seat_sizes": [{"seat": 0, "open": "2bb"}]}}))),
        ("nash", two(json!({"tree": {"type": "simple", "preflop_sizes": ["2bb", null], "preflop_allin_threshold": 40, "allowed_flats_per_raise": [1]}, "locks": [{"node": 0, "action": 0, "range": "22+, A2s+:0.5"}], "lock_after": 1}))),
        ("nash", two(json!({"engine": "monte_carlo", "iterations": 200, "threads": 1, "runouts": 1, "postflop": {"type": "basic", "postflop_geo": [[66], [66]]}, "abstraction": "classes", "locks": [{"node": 0, "action": 0, "range": "22+"}], "frequency_locks": [{"node": 1, "targets": [0.5, -1], "edge": [0, 0]}]}))),
        ("icm", json!({"stacks": [10, 20, 30], "payouts": [50, 30, 20]})),
        ("bubble_factors", json!({"stacks": [10, 20, 30], "big_blind": 1, "small_blind": 0.5, "ante": 0.1, "ante_type": "regular", "equity": {"model": "icm", "payouts": [50, 30, 20]}})),
        ("equity", json!({"hero": "AA:0.5, KQs", "villain": "22+", "third": "A2s+"})),
        ("range", json!({"range": "22+", "fill": 0.15})),
        ("fgs_depth", json!({"players": 5, "rules": "2,4,3;5,7,2", "depth": 1})),
        ("mtt_stacks", json!({"stacks": [10, 20, 30], "big_blind": 1, "structure_chips": 500, "average": 20, "players": 9, "shape": 0.5, "randomize": true, "bounties": [5, 5, 5], "other_bounty": 5})),
        ("mtt_stacks", json!({"stacks": [10, 20, 30], "total_chips": 500})),
        ("payout_ladder", json!({"entries": 200, "prize_pool": 10000, "paid_share": 0.15})),
        ("payout_ladder", json!({"text": "1  $100\n2-3  $50", "prize_pool": 200})),
        ("hand_config", json!({"nash": {"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0.1, "ante_type": "regular", "equity": {"model": "icm", "payouts": [50, 30]}}})),
        ("tree_preview", json!({"nash": {"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0, "tree": {"type": "general"}}, "limit": 500})),
        ("preflop_memory", json!({"nash": {"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo"}})),
        (
            "nash",
            json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 100, "threads": 1, "cache": false,
                   "postflop": {"type": "basic"}, "abstraction": "strict",
                   // On the turn: with exact hands and a spoilt range (every hand) a flop needs 4 GB, and the calls run side by side.
                   "subtree": {"board": "As7d2c5c", "start": "C, X, X, X", "ranges": ["AA,KK", "QQ:0.5,AhKh"], "runout": "9h"}}),
        ),
    ]
}

/// Every place in a value: the path to each number, text, list and object.
fn places(v: &Value, at: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    if !at.is_empty() {
        out.push(at.clone());
    }
    let mut go = |k: String, x: &Value| {
        at.push(k);
        places(x, at, out);
        at.pop();
    };
    match v {
        Value::Object(m) => m.iter().for_each(|(k, x)| go(k.clone(), x)),
        Value::Array(l) => l.iter().enumerate().for_each(|(i, x)| go(i.to_string(), x)),
        _ => {}
    }
}

fn put(v: &Value, path: &[String], new: Option<Value>) -> Value {
    let mut v = v.clone();
    let pointer: String = path[..path.len() - 1].iter().map(|p| format!("/{p}")).collect();
    let last = &path[path.len() - 1];
    match v.pointer_mut(&pointer).unwrap() {
        Value::Object(m) => match new {
            Some(x) => {
                m.insert(last.clone(), x);
            }
            None => {
                m.remove(last);
            }
        },
        Value::Array(l) => {
            let i: usize = last.parse().unwrap();
            match new {
                Some(x) => l[i] = x,
                None => {
                    l.remove(i);
                }
            }
        }
        _ => unreachable!(),
    }
    v
}

fn bad_for(old: &Value) -> Vec<Option<Value>> {
    let mut out = vec![None, Some(Value::Null), Some(json!("x")), Some(json!([])), Some(json!({}))];
    if old.is_number() {
        out.extend([-1.0, 0.0, 0.001, 0.004, 1e-300, 1e9, 1e15, 1e17, 1e300, -1e300].map(|x| Some(json!(x))));
    }
    if old.is_u64() {
        out.extend([1_000_000_000u64, i64::MAX as u64, u64::MAX].map(|x| Some(json!(x))));
        out.push(Some(json!(-1)));
    }
    match old {
        Value::String(_) => out.extend(["", "AsAs", "AA:-1", "AA:2", "AA:1e400", "AA:nan", "-5bb", "0x", "1e300bb", "99999999999999999999%", "ZZ", "é", "éF, C", "R1e300", "Rnan", "AsAs2c", "As7d2c2c", "AsAs, KhKh", "0,0,0;-1,-1,-1"].map(|x| Some(json!(x)))),
        Value::Array(l) => {
            out.push(Some(Value::Array(l.iter().cycle().take(l.len() * 8).cloned().collect())));
            out.push(Some(Value::Array(l.iter().cycle().take(2_000).cloned().collect())));
        }
        _ => {}
    }
    out
}

/// Large numbers here only ask for more work, which is the caller's to ask for (a job can be cancelled).
fn work(path: &[String]) -> bool {
    path.iter().any(|p| ["iterations", "lock_after", "threads", "limit", "runouts"].contains(&p.as_str()))
}

struct Seen {
    what: String,
    took: Duration,
    /// None: a panic.
    result: Option<Result<Value, String>>,
}

fn attempt(name: &str, what: String, args: &Value) -> Seen {
    let started = Instant::now();
    let result = std::panic::catch_unwind(|| theta_api::call(name, args)).ok().map(|r| r.map(|o| o.json));
    Seen { what, took: started.elapsed(), result }
}

/// A call that takes longer is taken for one that does not end. (Three sound ones took up to 36 s on a busy Intel Mac of GitHub's; on four Linux cores this whole program takes 8 s.
/// So a call that only became slow is not seen here: this finds the endless ones.)
const LONGEST: Duration = Duration::from_secs(90);

/// What is wrong with an answer, if anything.
fn wrong(seen: &Seen, args: &Value) -> Option<String> {
    let Some(result) = &seen.result else { return Some("panicked".into()) };
    if seen.took > LONGEST {
        return Some(format!("took {:?}", seen.took));
    }
    let Ok(value) = result else { return result.as_ref().err().filter(|e| e.trim().is_empty()).map(|_| "an error without a message".into()) };
    let ev = value["ev"].as_array()?;
    let ev: Option<Vec<f64>> = ev.iter().map(Value::as_f64).collect();
    let Some(ev) = ev else { return Some(format!("an EV is not a number: {}", value["ev"])) };
    let most = ev.iter().fold(0.0f64, |a, b| a.max(b.abs()));
    if ev.iter().any(|x| *x < -1e-9 * most) {
        return Some(format!("a stack or prize worth less than nothing: {ev:?}"));
    }
    // Chips are only moved around.
    if args["equity"].is_null() {
        let chips: f64 = args["stacks"].as_array()?.iter().filter_map(Value::as_f64).sum::<f64>() + args["splash"].as_f64().unwrap_or(0.0);
        let sum: f64 = ev.iter().sum();
        // A hundredth per amount for the rounding.
        if (sum - chips).abs() > 0.06 + 1e-6 * chips {
            return Some(format!("{chips} chips are worth {sum}"));
        }
    }
    None
}

/// Runs every call with every leaf spoilt, on every core; `each` sees every answer.
fn spoil(each: &(dyn Fn(&str, &Seen, &Value) + Sync)) {
    std::env::set_var("THETA_COMPAT", "fixed");
    let mut jobs: Vec<(&str, String, Value)> = Vec::new();
    for (name, args) in calls() {
        assert!(theta_api::call(name, &args).is_ok(), "{name} {args}: {:?}", theta_api::call(name, &args).err());
        let mut paths = Vec::new();
        places(&args, &mut Vec::new(), &mut paths);
        for p in paths {
            for bad in bad_for(args.pointer(&format!("/{}", p.join("/"))).unwrap()) {
                if work(&p) && bad.as_ref().is_none_or(|b| b.is_null() || b.as_f64().is_some_and(|x| x > 1e6)) {
                    continue;
                }
                let what = format!("{} = {}", p.join("."), bad.as_ref().map_or("gone".into(), |b| b.to_string().chars().take(60).collect::<String>()));
                jobs.push((name, what, put(&args, &p, bad)));
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                while let Some((name, what, args)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    each(name, &attempt(name, what.clone(), args), args);
                }
            });
        }
    });
}

#[test]
fn bad_input_is_an_error_or_a_sound_answer() {
    let found = std::sync::Mutex::new(Vec::new());
    spoil(&|name, seen, args| {
        if let Some(w) = wrong(seen, args) {
            found.lock().unwrap().push(format!("{name}: {}: {w}", seen.what));
        }
    });
    let found = found.into_inner().unwrap();
    assert!(found.is_empty(), "{} calls:\n{}", found.len(), found.join("\n"));
}

/// A list where an object belongs was read by the order of its fields: `"locks": [["[]", 0, "22+"]]` was a nodelock.
#[test]
fn a_list_is_no_object_anywhere() {
    let hand = |more: Value| {
        let mut a = json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 1});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let fgs = |next: Value| json!({"equity": {"model": "fgs", "payouts": [50, 30], "depth": 2, "next_level": next}});
    let steps = |step: Value| json!({"steps": [step]});
    let cases = [
        ("nash", json!([[10, 10], 1])),
        ("nash", hand(fgs(json!([1, 2, 1, 0])))),
        ("nash", hand(json!({"locks": [["[]", 0, "22+"]]}))),
        ("nash", hand(steps(json!({"iterate": [5]})))),
        ("nash", hand(json!({"tree": ["push_fold"]}))),
        ("nash", hand(json!({"tree": ["simple", ["2.5bb"]]}))),
        ("nash", hand(json!({"engine": "monte_carlo", "postflop": ["realization"]}))),
        ("nash", hand(json!({"plots": [["range_vs_players", 0, 1]]}))),
        ("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 7, "ante": 0, "ip_range": "KK", "oop_range": {"gtow": ["x.json"]}})),
        ("nash", hand(json!({"tree": {"type": "general", "seat_sizes": [[0, "2.5bb", null, null]]}}))),
        ("nash", hand(json!({"engine": "monte_carlo", "postflop": {"type": "realization", "caps": [300]}}))),
        ("nash", hand(json!({"engine": "monte_carlo", "postflop": {"type": "realization", "bets": ["33", "75", "75"]}}))),
        ("tree_preview", json!({"nash": hand(json!({"locks": [["[]", 0, "22+"]]}))})),
        ("preflop_memory", json!([hand(json!({}))])),
        ("preflop_trust", json!({"hand": hand(json!({"models": [{}, "BB"]}))})),
        ("subtree_from", json!({"path": "none.theta", "node": 0, "board": "Kh7d2c", "tree": ["push_fold"]})),
        ("subtree_from", json!({"path": "none.theta", "node": 0, "board": "Kh7d2c", "postflop": ["off"]})),
        ("range", json!(["22+"])),
    ];
    for (name, args) in cases {
        let refused = theta_api::call(name, &args).map(|o| o.json).unwrap_err();
        assert!(refused.contains("an object with names is needed, not ["), "{name} {args}: {refused}");
    }
    // The place too, in a call and in a hand inside one.
    let locked = hand(json!({"locks": [["[]", 0, "22+"]]}));
    for (name, args) in [("nash", locked.clone()), ("tree_preview", json!({"nash": locked}))] {
        let refused = theta_api::call(name, &args).map(|o| o.json).unwrap_err();
        assert!(refused.contains(r#"arguments: locks[0]: an object with names is needed, not ["[]",0,"22+"]"#), "{name}: {refused}");
    }
}

/// The bad calls that were answered (or panicked, or ran for minutes) before 2026-12-24.
#[test]
fn refused_with_a_reason() {
    std::env::set_var("THETA_COMPAT", "fixed");
    let hand = |more: Value| {
        let mut a = json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 1, "cache": false});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let icm = |bounty: Value| hand(json!({"equity": {"model": "icm", "payouts": [50, 30], "bounty": bounty}}));
    let cases = [
        // EVs of -7e16 chips.
        ("nash", hand(json!({"stacks": [1e17, 10, 10]})), "too many"),
        ("nash", hand(json!({"splash": 1e17})), "too many"),
        ("nash", hand(json!({"big_blind": 1e17})), "too many"),
        ("nash", hand(json!({"small_blind": 2})), "larger than big_blind"),
        // Played without an ante.
        ("nash", hand(json!({"ante": 4e-7, "ante_type": "regular"})), "the smallest amount"),
        ("nash", icm(json!({"type": "knockout", "amount": -5})), "non-negative"),
        ("nash", icm(json!({"type": "progressive", "bounties": [5, -1, 5]})), "non-negative"),
        ("nash", hand(json!({"equity": {"model": "satellite", "seats": 1, "seat_value": 10, "extra": [-4], "milestone": {"target": 20}}})), "non-negative"),
        ("nash", hand(json!({"equity": {"model": "fgs", "payouts": [50, 30], "next_level": {"at_depth": 1, "big_blind": 1, "small_blind": 5, "ante": 0}}})), "next_level"),
        // Panics.
        ("bubble_factors", json!({"stacks": [4e-7, 10], "equity": {"model": "icm", "payouts": [1]}}), "the smallest amount"),
        ("bubble_factors", json!({"stacks": vec![10; 24], "equity": {"model": "icm", "payouts": [1]}}), "two to ten"),
        (
            "nash",
            json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "postflop": {"type": "basic"}, "abstraction": "strict",
                   "subtree": {"board": "As7d2c", "start": "é, X", "ranges": ["AA", "KK"]}}),
            "not possible",
        ),
        // Tens of millions of stacks, billions of prizes.
        ("mtt_stacks", json!({"stacks": [10, 20, 30], "total_chips": 1e9}), "too many"),
        ("payout_ladder", json!({"entries": 1_000_000_000_000u64, "prize_pool": 100}), "too many"),
    ];
    for (name, args, reason) in cases {
        match std::panic::catch_unwind(|| theta_api::call(name, &args)) {
            Err(_) => panic!("{name} {args}: panicked"),
            Ok(Ok(out)) => panic!("{name} {args}: answered {}", out.json),
            Ok(Err(e)) => assert!(e.contains(reason), "{name} {args}: {e}"),
        }
    }
}

/// An ante that no count of the chips holds is played as the nearest, and the answer says so; one of 0.125 with a big blind of 1
/// is exact (`fine_amounts.rs`; it was played as 0.13 until 2026-12-24).
#[test]
fn a_rounded_ante_is_said() {
    std::env::set_var("THETA_COMPAT", "fixed");
    let solve = |bb: f64, ante: f64| {
        theta_api::call("nash", &json!({"stacks": [10.0 * bb, 10.0 * bb], "big_blind": bb, "small_blind": bb / 2.0, "ante": ante, "ante_type": "regular", "iterations": 1, "cache": false})).unwrap().json
    };
    let warning = solve(1.0, 1.0 / 7.0)["warnings"][0].clone();
    assert_eq!(warning["code"], "amount_rounded");
    assert!(warning["message"].as_str().unwrap().contains("played as 0.142857."), "{warning}");
    assert!(solve(1.0, 0.125)["warnings"].is_null() && solve(100.0, 12.5)["warnings"].is_null());
}

#[test]
#[ignore = "prints every answer to a bad call"]
fn show() {
    spoil(&|name, s, _| {
        let shown = match &s.result {
            None => "PANIC".to_string(),
            Some(Err(e)) => format!("error: {}", e.chars().take(110).collect::<String>()),
            Some(Ok(v)) => format!("OK ev {} start {}", v["ev"], v["start_equity"]),
        };
        println!("{name:<14} {:<50} {:>6} ms  {shown}", s.what, s.took.as_millis());
    });
}
