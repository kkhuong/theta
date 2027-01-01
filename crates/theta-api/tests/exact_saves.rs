//! Hands of the enumerated engine and their `.theta` files: what a call answered and what its file answers once it is opened, field by field and to the bit;
//! solving on from the file as solving on without closing; every setting changed alone noticed; damaged and mixed-up files refused.
//! Random small tables of 2 to 4 players. `THETA_FUZZ_SEEDS` for more of them.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use theta_preflop::compat::{self, Compat};
use theta_runtime::tempdir::TempDir;

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }
}

fn seeds(n: u64) -> u64 {
    std::env::var("THETA_FUZZ_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(n)
}

fn call(op: &str, args: &Value) -> Result<Value, String> {
    compat::set(Compat::Fixed);
    theta_api::call_uncached(op, args).map(|o| o.json)
}

fn with(mut a: Value, more: Value) -> Value {
    for (k, v) in more.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

/// An answer without what is of the call and not of the hand: the device's block, what is said of the file, the settings `load` adds.
fn hand_of(v: &Value) -> Value {
    let mut v = v.clone();
    for k in ["run", "warnings", "file_info", "settings"] {
        v.as_object_mut().unwrap().shift_remove(k);
    }
    v
}

/// The first place where two answers differ.
fn apart(a: &Value, b: &Value, at: String) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let names: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            names.into_iter().find_map(|k| apart(&a[k], &b[k], format!("{at}/{k}")))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (p, q))| apart(p, q, format!("{at}/{i}"))),
        _ => {
            // (As text: every bit of a number, and -0 is not 0.)
            let (x, y) = (a.to_string(), b.to_string());
            let short = |t: &str| t.chars().take(80).collect::<String>();
            (x != y).then(|| format!("{at}: {} / {}", short(&x), short(&y)))
        }
    }
}

fn same(a: &Value, b: &Value, what: &str) {
    if let Some(d) = apart(&hand_of(a), &hand_of(b), String::new()) {
        panic!("{what}: {d}");
    }
}

const VIEW: fn() -> Value = || json!({"full": true, "detail": ["evs", "reach", "locks"]});

/// Solved, saved, opened, compared; solved on after opening, against the same steps without closing. The file.
fn round_trip(dir: &Path, name: &str, hand: &Value) -> PathBuf {
    let path = dir.join(format!("{name}.theta"));
    let solved = call("nash", &with(with(hand.clone(), VIEW()), json!({"save": path}))).unwrap_or_else(|e| panic!("{name}: {e}: {hand}"));
    let opened = call("load", &with(json!({"path": path}), VIEW())).unwrap_or_else(|e| panic!("{name}: {e}: {hand}"));
    same(&solved, &opened, name);
    assert!(opened["file_info"].get("notes").is_none(), "{name}: {}", opened["file_info"]["notes"]);
    let on = call("load", &with(json!({"path": path, "iterations": 7, "save": dir.join(format!("{name}-on.theta"))}), VIEW())).unwrap();
    let straight = call("nash", &with(with(hand.clone(), VIEW()), json!({"steps": [{"iterate": {"iterations": 7}}]}))).unwrap_or_else(|e| panic!("{name}: {e}: {hand}"));
    same(&straight, &on, &format!("{name}, solved on"));
    assert!(on["iterations"].as_u64() == Some(solved["iterations"].as_u64().unwrap() + 7));
    let again = call("load", &with(json!({"path": dir.join(format!("{name}-on.theta"))}), VIEW())).unwrap();
    same(&on, &again, &format!("{name}, saved again"));
    path
}

fn tables(d: &mut Dice, players: usize) -> Value {
    let stacks: Vec<f64> = (0..players).map(|_| d.pick(&[300.0, 750.5, 1000.0, 1450.0, 2200.0, 5000.0])).collect();
    let ante = d.pick(&[(0.0, "regular"), (12.5, "regular"), (100.0, "bb_ante_first"), (100.0, "bb_blind_first")]);
    let push_fold = d.below(2) == 0 || players == 4;
    let tree = if push_fold { json!({"type": "push_fold"}) } else { json!({"type": "simple", "preflop_sizes": ["2.2bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}) };
    json!({"stacks": stacks, "big_blind": 100, "small_blind": 50, "ante": ante.0, "ante_type": ante.1, "tree": tree, "iterations": 30 + d.below(20),
        "algorithm": d.pick(&["fictitious_play", "cfr_plus"]), "seed": d.below(1000), "bunching": d.pick(&["none", "folded"])})
}

fn many(kind: &str, n: u64, equity: impl Fn(&mut Dice, usize) -> Value) {
    let dir = TempDir::new(&format!("exact-{kind}"));
    for seed in 0..seeds(n) {
        let mut d = Dice(seed * 7919 + kind.len() as u64);
        let players = 2 + seed as usize % 3;
        let hand = tables(&mut d, players);
        let equity = equity(&mut d, players);
        round_trip(dir.path(), &format!("{kind}{seed}"), &with(hand, json!({"equity": equity})));
    }
}

fn bounty(d: &mut Dice, n: usize) -> Value {
    match d.below(3) {
        0 => Value::Null,
        1 => json!({"type": "knockout", "amount": 7.5}),
        _ => json!({"type": "progressive", "bounties": (0..n).map(|k| 3.25 * k as f64).collect::<Vec<_>>(), "factor": 0.5}),
    }
}

#[test]
fn chip_ev_with_and_without_rake() {
    many("chips", 6, |d, _| d.pick(&[json!({"model": "chip_ev"}), json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 300, "type": "full"}})]));
}

#[test]
fn icm_and_bounties() {
    many("icm", 6, |d, n| match d.below(2) {
        0 => json!({"model": "icm", "payouts": [50, 30.5, 20], "bounty": bounty(d, n)}),
        _ => json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10.25], "other_stacks": [700, 1234.56], "bounty": bounty(d, n), "other_bounty": 4.5}),
    });
}

#[test]
fn satellites() {
    many("satellite", 3, |_, _| json!({"model": "satellite", "seats": 1, "seat_value": 100, "extra": [40]}));
}

#[test]
fn fgs_simulates_no_next_hand() {
    many("fgs", 3, |d, n| json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "depth_3way": 1, "bounty": bounty(d, n)}));
    // The values are in the file: none is worked out again.
    let dir = TempDir::new("exact-fgs-known");
    let hand = json!({"stacks": [900, 1500, 1200], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_ante_first", "iterations": 20,
        "equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 2, "depth_3way": 1}});
    let path = round_trip(dir.path(), "fgs", &hand);
    let save = theta_hrc::files::read_any(&path).unwrap();
    assert!(save.next_hands.is_some());
    let (solver, told) = save.enumerated_solver().unwrap();
    assert_eq!((solver.valuation.simulated(), told), (0, vec![]));
}

/// The tree of a script is in the file, the script is not; the continuation model works its table out from the file's settings.
#[test]
fn script_trees_and_the_continuation_model() {
    let dir = TempDir::new("exact-others");
    let script = "function getSizingsPreflop(ctx) { return ctx.getBetCount() < 2 ? ctx.sizingsPreflop('2.5bb, all-in') : ctx.sizingsPreflop('all-in'); }
        function canFlatCallPreflop(ctx) { return true; } function hasNextStreetBetting(ctx) { return false; } function getSizingsPostflop(ctx) { return []; }";
    round_trip(dir.path(), "script", &with(three(), json!({"iterations": 10, "tree": {"type": "script", "source": script}})));
    round_trip(dir.path(), "continuation", &with(three(), json!({"iterations": 10, "equity": {"model": "continuation", "payouts": [50, 30, 20], "steps": 6}})));
}

/// The big blind folds a free check and the hand is checked down: it ends on the river, so that it is raked where a flop was seen. The file's actions stop at
/// the fold. Both engines; a Monte Carlo hand goes on with the file's values.
#[test]
fn a_fold_beside_a_check_ends_where_it_did() {
    let dir = TempDir::new("exact-check-down");
    for (i, rake) in ["no_flop_no_drop", "gg_network"].into_iter().enumerate() {
        for stacks in [json!([1000, 1000]), json!([1000, 700, 1000])] {
            let hand = json!({"stacks": stacks, "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20, "check_nodes": "check_down",
                "tree": {"type": "simple", "allowed_flats_per_raise": [1, 0, 0, 0, 0], "allow_sb_complete": true},
                "equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 300, "type": rake}}});
            let name = format!("rake{i}-{}", stacks.as_array().unwrap().len());
            round_trip(dir.path(), &name, &hand);
            let path = dir.join(format!("{name}-mc.theta"));
            let dealt = with(hand, json!({"engine": "monte_carlo", "iterations": 2000, "threads": 1, "full": true}));
            let solved = call("nash", &with(dealt, json!({"save": path}))).unwrap();
            let ends = |v: &Value| -> Vec<Vec<f64>> {
                fn numbers(v: &Value, out: &mut Vec<f64>) {
                    match v {
                        Value::Array(l) => l.iter().for_each(|x| numbers(x, out)),
                        Value::Object(m) => m.values().for_each(|x| numbers(x, out)),
                        v => out.extend(v.as_f64()),
                    }
                }
                let of = |n: &Value| (n["type"] != "decision").then(|| {
                    let mut out = vec![];
                    numbers(n, &mut out);
                    out
                });
                v["nodes"].as_array().unwrap().iter().filter_map(of).collect()
            };
            for more in [0, 2000] {
                let opened = call("load", &json!({"path": path, "full": true, "iterations": more, "threads": 1})).unwrap();
                assert!(opened["file_info"].get("notes").is_none(), "{name}: {}", opened["file_info"]["notes"]);
                let (a, b) = (ends(&solved), ends(&opened));
                assert!(a.iter().any(|x| x.len() > 1) && a.len() == b.len() && a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 1e-3), "{name}: the ends pay otherwise");
            }
        }
    }
}

/// The call's seed goes on with the hand: a step to cfr_plus draws by it, on the file and in a session; a call that names one wins; hand_config names it.
#[test]
fn the_seed_of_the_call_is_in_the_file() {
    use theta_api::live;
    let dir = TempDir::new("exact-seed");
    let hand = with(three(), json!({"seed": 7}));
    let steps = json!([{"iterate": {"iterations": 6, "algorithm": "cfr_plus"}}]);
    round_trip_of_steps(dir.path(), "seed", &hand, &steps);
    let path = dir.join("seed-before.theta");
    let straight = |seed: u64| call("nash", &with(with(hand.clone(), VIEW()), json!({"seed": seed, "steps": steps}))).unwrap();
    same(&straight(3), &call("load", &with(json!({"path": path, "steps": steps, "seed": 3}), VIEW())).unwrap(), "another seed");
    assert!(apart(&hand_of(&straight(3)), &hand_of(&straight(7)), String::new()).is_some());
    let id = live::create(&json!({"path": path})).unwrap();
    live::wait(&id).unwrap();
    live::apply(&id, &steps).unwrap();
    live::wait(&id).unwrap();
    same(&straight(7), &live::result(&id, Some(&VIEW())).unwrap()["result"], "a session");
    assert_eq!(call("hand_config", &json!({"path": path})).unwrap()["nash"]["seed"], 7);
}

/// An amount no part of a chip holds: said again when the hand is opened.
#[test]
fn a_rounded_amount_is_said_again() {
    use theta_api::live;
    let dir = TempDir::new("exact-rounded");
    let path = dir.join("thirds.theta");
    let hand = with(three(), json!({"small_blind": 100.0 / 3.0, "iterations": 3, "save": path}));
    let solved = call("nash", &hand).unwrap();
    assert_eq!(solved["warnings"][0]["code"], "amount_rounded");
    assert_eq!(call("load", &json!({"path": path})).unwrap()["warnings"], solved["warnings"]);
    let id = live::create(&json!({"path": path})).unwrap();
    live::wait(&id).unwrap();
    assert_eq!(live::result(&id, None).unwrap()["result"]["warnings"], solved["warnings"]);
}

fn three() -> Value {
    json!({"stacks": [1000, 1500, 800], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_ante_first", "iterations": 40,
        "equity": {"model": "icm", "payouts": [50, 30, 20]}})
}

#[test]
fn nodelocks_and_steps() {
    let dir = TempDir::new("exact-locks");
    let locked = with(three(), json!({"locks": [{"node": 0, "action": 1, "range": "22+,A2s+,KTo+"}], "lock_after": 20}));
    let path = round_trip(dir.path(), "locked", &locked);
    let opened = call("load", &json!({"path": path})).unwrap();
    assert_eq!(opened["file_info"]["nodelocks"].as_array().unwrap().len(), 1, "{}", opened["file_info"]);
    // A step to the other algorithm, a strategy set by hand, a nodelock taken off.
    let steps = json!([{"iterate": {"iterations": 9, "algorithm": "cfr_plus", "seed": 5}}, {"lock": {"node": 1, "action": 1, "range": "TT+"}}, {"unlock": {"node": 0, "action": 1}}]);
    round_trip_of_steps(dir.path(), "steps", &locked, &steps);
    // Without the lock it is another hand: the comparison sees it.
    let free = call("nash", &with(three(), VIEW())).unwrap();
    assert!(apart(&hand_of(&free), &hand_of(&call("load", &with(json!({"path": path}), VIEW())).unwrap()), String::new()).is_some());
}

/// [`round_trip`] of a call with steps, which are done to the opened file as well.
fn round_trip_of_steps(dir: &Path, name: &str, hand: &Value, steps: &Value) {
    let (before, after) = (dir.join(format!("{name}-before.theta")), dir.join(format!("{name}-after.theta")));
    call("nash", &with(hand.clone(), json!({"save": before}))).unwrap();
    let straight = call("nash", &with(with(hand.clone(), VIEW()), json!({"steps": steps, "save": after}))).unwrap();
    same(&straight, &call("load", &with(with(json!({"path": before}), VIEW()), json!({"steps": steps}))).unwrap(), "steps on the file");
    same(&straight, &call("load", &with(json!({"path": after}), VIEW())).unwrap(), "the file after the steps");
}

#[test]
fn player_models_and_trust_the_read() {
    let dir = TempDir::new("exact-models");
    let profile = json!({"name": "Somebody's name", "source": {"path": "a source"}, "preflop": {"any": {"rfi": {"raise": 0.2, "allin": 0.6}, "any": {"call": 0.5, "allin": 0.1}}}});
    for (name, trust) in [("model", Value::Null), ("trusted", json!(0.6))] {
        let mut models = json!({"seats": {"SB": profile}, "hero": "BB", "equilibrium_iterations": 20});
        if !trust.is_null() {
            models["trust"] = trust.clone();
        }
        for hand in [three(), with(three(), json!({"algorithm": "cfr_plus", "bunching": "folded"}))] {
            let path = dir.join(format!("{name}.theta"));
            let hand = with(hand, json!({"models": models}));
            let solved = call("nash", &with(with(hand.clone(), VIEW()), json!({"save": path}))).unwrap();
            assert_eq!(solved["models"]["trust"], trust);
            // Its name is in the file, and nothing of where it came from.
            assert_eq!(solved["models"]["seats"]["SB"]["model"], "Somebody's name");
            assert!(!call("load", &json!({"path": path, "raw": true})).unwrap().to_string().contains("a source"));
            assert!(call("hand_config", &json!({"path": path})).unwrap()["notes"].to_string().contains("Somebody's name"));
            same(&solved, &call("load", &with(json!({"path": path}), VIEW())).unwrap(), name);
            let straight = call("nash", &with(with(hand, VIEW()), json!({"steps": [{"iterate": {"iterations": 7}}]}))).unwrap();
            same(&straight, &call("load", &with(json!({"path": path, "iterations": 7}), VIEW())).unwrap(), &format!("{name}, solved on"));
        }
    }
}

/// The name does not make another hand; one that no writer writes is cut to a line; a call that differs in it alone is answered from the cache under its own.
#[test]
fn a_player_models_name() {
    let dir = TempDir::new("exact-names");
    let of = |name: Value| {
        let mut profile = json!({"preflop": {"any": {"any": {"call": 0.3, "allin": 0.3}}}});
        if !name.is_null() {
            profile["name"] = name;
        }
        with(three(), json!({"iterations": 5, "models": {"seats": {"BU": profile}, "equilibrium_iterations": 5}}))
    };
    let mut prints = vec![];
    let long = format!("\u{202e}<b>x</b>\n{}", "y".repeat(300));
    for (i, (name, shown)) in [(json!("Hero's pool"), "Hero's pool".to_string()), (Value::Null, "player model".into()), (json!(long), format!("<b>x</b>{}", "y".repeat(92)))].into_iter().enumerate() {
        let path = dir.join(format!("{i}.theta"));
        call("nash", &with(of(name), json!({"save": path}))).unwrap();
        assert_eq!(call("load", &json!({"path": path})).unwrap()["models"]["seats"]["BU"]["model"], shown.as_str());
        prints.push(theta_hrc::files::read_any(&path).unwrap().settings["fingerprint"].clone());
    }
    assert!(prints[0].is_string() && prints.iter().all(|p| *p == prints[0]));
    let cache = theta_api::cache::Cache { dir: dir.join("cache"), limit_bytes: 1 << 30, version: "t".into(), build: "t".into() };
    let ask = |name: &str, more: Value| {
        let args = with(of(json!(name)), more);
        cache.through("nash", &args, |a| theta_api::call_uncached("nash", a)).unwrap().json
    };
    let first = ask("one", json!({}));
    let second = ask("two", json!({}));
    assert_eq!((&first["cached"], &second["cached"]), (&Value::Null, &json!(true)));
    assert_eq!((&first["models"]["seats"]["BU"]["model"], &second["models"]["seats"]["BU"]["model"]), (&json!("one"), &json!("two")));
    // A file has the name in it: another name's is not handed out.
    for name in ["one", "two"] {
        let path = dir.join(format!("{name}.theta"));
        ask(name, json!({"save": path}));
        assert_eq!(call("load", &json!({"path": path})).unwrap()["models"]["seats"]["BU"]["model"], name);
    }
}

/// The file with its words changed and its checksums made right again, as somebody who writes such files could.
fn changed(file: &Path, to: &Path, change: impl FnOnce(&mut Value)) {
    let bytes = std::fs::read(file).unwrap();
    std::fs::write(to, theta_runtime::stored::mangled::meta(&bytes, change)).unwrap();
}

#[test]
fn every_setting_changed_alone_is_noticed() {
    let dir = TempDir::new("exact-settings");
    let path = round_trip(dir.path(), "whole", &with(three(), json!({"iterations": 10})));
    let to = dir.join("changed.theta");
    // Every number, word and yes or no of the list, by its place.
    fn places(v: &Value, at: String, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| places(v, format!("{at}/{k}"), out)),
            Value::Array(l) => l.iter().enumerate().for_each(|(i, v)| places(v, format!("{at}/{i}"), out)),
            _ => out.push(at),
        }
    }
    let whole = theta_hrc::files::read_any(&path).unwrap();
    let mut all = vec![];
    places(&whole.settings["inputs"], "/settings/inputs".into(), &mut all);
    places(&whole.state, "/state".into(), &mut all);
    places(&json!(whole.enumerated.as_ref().unwrap().words), "/enumerated".into(), &mut all);
    assert!(all.len() > 45, "{}: {all:?}", all.len());
    for place in &all {
        changed(&path, &to, |m| {
            let v = m.pointer_mut(place).unwrap_or_else(|| panic!("{place}"));
            *v = match &*v {
                Value::Number(n) => json!(n.as_f64().unwrap() + 1.0),
                Value::String(s) => json!(format!("{s}x")),
                Value::Bool(b) => json!(!b),
                _ => json!(1),
            };
        });
        let e = call("load", &json!({"path": to})).err().unwrap_or_else(|| panic!("{place}: opened"));
        assert!(!e.contains("internal error"), "{place}: {e}");
    }
    // A swapped seat.
    changed(&path, &to, |m| m.pointer_mut("/settings/inputs/table/stacks").unwrap().as_array_mut().unwrap().swap(0, 1));
    assert!(call("load", &json!({"path": to})).is_err());
    // A lost one is named.
    changed(&path, &to, |m| drop(m.pointer_mut("/settings/inputs/table").unwrap().as_object_mut().unwrap().shift_remove("splash")));
    assert!(call("load", &json!({"path": to})).unwrap_err().contains("splash"));
}

#[test]
fn damaged_and_mixed_up_files_are_refused() {
    let dir = TempDir::new("exact-damaged");
    let one = round_trip(dir.path(), "one", &with(three(), json!({"iterations": 10})));
    let bytes = std::fs::read(&one).unwrap();
    let to = dir.join("damaged.theta");
    let mut d = Dice(3);
    for i in 0..60 {
        let mut b = bytes.clone();
        if i % 3 == 0 {
            b.truncate(d.below(bytes.len()));
        } else {
            let at = 64 + d.below(bytes.len() - 64);
            b[at] ^= 1 << d.below(8);
        }
        std::fs::write(&to, b).unwrap();
        let e = call("load", &json!({"path": to})).err().unwrap_or_else(|| panic!("damage {i}: opened"));
        assert!(!e.contains("internal error"), "{e}");
    }
    // Another hand's numbers in this one's file, of the same tree and size.
    let other = round_trip(dir.path(), "other", &with(three(), json!({"iterations": 11})));
    let mut save = theta_hrc::files::read_any(&one).unwrap();
    save.enumerated = theta_hrc::files::read_any(&other).unwrap().enumerated;
    save.state["eqpost"][0] = json!(1.0);
    save.write_theta_file(&to, Default::default()).unwrap();
    let opened = call("load", &json!({"path": to})).unwrap();
    assert!(opened["file_info"]["notes"][0].as_str().unwrap().contains("the strategies"), "{}", opened["file_info"]);
}

#[test]
fn what_cannot_be_saved_or_read_says_so() {
    let dir = TempDir::new("exact-refused");
    let hrcz = dir.join("hand.hrcz");
    let e = call("nash", &with(three(), json!({"save": hrcz}))).unwrap_err();
    assert!(e.contains(".theta") && !hrcz.exists(), "{e}");
    let hand = with(three(), json!({"iterations": 10, "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}}));
    let path = round_trip(dir.path(), "hand", &hand);
    for (op, args) in [("convert", json!({"input": path, "output": hrcz})), ("line_stats", json!({"path": path})), ("load", json!({"path": path, "sampling": "plain"})), ("load", json!({"path": path, "reset": "all"})),
        ("convert", json!({"input": path, "output": dir.join("small.theta"), "precision": "strategy16"}))] {
        let e = call(op, &args).unwrap_err();
        assert!(e.contains("enumerated"), "{op}: {e}");
    }
    // What reads any hand does.
    let load = |p: &Path| call("load", &with(json!({"path": p}), VIEW())).unwrap();
    call("convert", &json!({"input": path, "output": dir.join("copy.theta")})).unwrap();
    same(&load(&path), &load(&dir.join("copy.theta")), "converted");
    let listed = call("pio_export", &json!({"path": path, "all": true})).unwrap();
    let node = listed["nodes"].as_array().unwrap().iter().find(|n| n.get("error").is_none()).unwrap()["path"].clone();
    let own = call("nash", &with(hand, json!({"json_export": {"scope": "all"}, "pio_export": {"node": node}})));
    let own = own.unwrap();
    // (On its own the export says how good it is; in a solve's answer the answer does.)
    let mut alone = call("pio_export", &json!({"path": path, "node": node})).unwrap();
    assert!(alone.as_object_mut().unwrap().remove("quality").is_some());
    assert_eq!(own["pio_export"], alone);
    let (a, b) = (&own["json_export"], call("json_export", &json!({"path": path, "scope": "all"})).unwrap());
    if let Some(d) = apart(a, &b, String::new()) {
        panic!("json_export: {d}");
    }
    // One decision, some of them, and with `lazy`: each its entry of the whole answer.
    let whole = load(&path);
    let entry = |p: &Value| whole["nodes"].as_array().unwrap().iter().find(|n| n["path"] == *p).unwrap().clone();
    let one = call("load", &with(json!({"path": path, "node": 1}), VIEW())).unwrap();
    assert_eq!(one["nodes"], json!([entry(&one["nodes"][0]["path"])]));
    let few = call("load", &with(json!({"path": path, "lazy": true, "nodes": {"depth": 1}}), VIEW())).unwrap();
    assert!(few["nodes"].as_array().unwrap().iter().all(|n| *n == entry(&n["path"])) && few["ev"] == whole["ev"]);
    // The setup alone, for a form: it says that the solve is in the file.
    let setup = call("hand_config", &json!({"path": path})).unwrap();
    assert_eq!(setup["nash"]["engine"], "enumerated");
    assert!(setup["notes"].to_string().contains("finished solve"), "{}", setup["notes"]);
}

#[test]
fn a_live_session_saves_and_opens() {
    use theta_api::live;
    let dir = TempDir::new("exact-live");
    compat::set(Compat::Fixed);
    let hand = with(three(), json!({"iterations": 12}));
    let path = dir.join("live.theta");
    let idle = |id: &str| {
        while live::status(id).unwrap()["state"] != "idle" {
            assert_ne!(live::status(id).unwrap()["state"], "failed", "{}", live::status(id).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let first = live::create(&hand).unwrap();
    idle(&first);
    for (name, value) in [("viewers", json!(true)), ("viewer", json!("yes")), ("precision", json!("half"))] {
        let e = live::save(&first, &json!({"path": path, name: value})).unwrap_err().to_string();
        assert!(e.contains(name) && !std::path::Path::new(&path).exists(), "{name}: {e}");
    }
    assert!(live::save(&first, &json!([path, false, null])).unwrap_err().to_string().contains("an object with names is needed"));
    let wrote = live::save(&first, &json!({"path": path})).unwrap();
    assert_eq!(wrote["bytes"], std::fs::metadata(&path).unwrap().len());
    assert!(live::save(&first, &json!({"path": dir.join("live.hrcz")})).is_err() && live::save(&first, &json!({})).is_err());
    let second = live::create(&json!({"path": path})).unwrap();
    idle(&second);
    let result = |id: &str| live::result(id, Some(&VIEW())).unwrap()["result"].clone();
    same(&result(&first), &result(&second), "opened");
    let steps = json!([{"iterate": {"iterations": 5}}]);
    for id in [&first, &second] {
        live::apply(id, &steps).unwrap();
        idle(id);
    }
    same(&result(&first), &result(&second), "solved on");
    same(&result(&first), &call("load", &with(json!({"path": path, "iterations": 5}), VIEW())).unwrap(), "load");
}

/// The line to an end, and who is in and what it pays.
type PaidAt = (String, Vec<f64>);

/// Every end of a Monte Carlo hand by its line: who is in and what it pays, as the answer has it.
fn ends(v: &Value) -> Vec<PaidAt> {
    fn numbers(v: &Value, out: &mut Vec<f64>) {
        match v {
            Value::Array(l) => l.iter().for_each(|x| numbers(x, out)),
            v => out.extend(v.as_f64()),
        }
    }
    let of = |n: &Value| {
        let mut out = vec![];
        numbers(&n["players"], &mut out);
        numbers(&n["equity"], &mut out);
        (n["path"].to_string(), out)
    };
    v["nodes"].as_array().unwrap().iter().filter(|n| n["type"] != "decision").map(of).collect()
}

/// Written, opened, saved again and opened: the same ends, no word about them, and it is the hand it was. None: the call itself was refused.
fn dealt_hand_comes_back(dir: &Path, name: &str, hand: &Value) -> Option<usize> {
    let (one, two) = (dir.join(format!("{name}.theta")), dir.join(format!("{name}-again.theta")));
    let solved = call("nash", &with(hand.clone(), json!({"save": one, "full": true}))).ok()?;
    let mut paths = 0;
    for (file, more) in [(&one, json!({"iterations": 60, "threads": 1, "save": two})), (&two, json!({}))] {
        for more in [json!({}), more] {
            let opened = call("load", &with(json!({"path": file, "full": true}), more)).unwrap_or_else(|e| panic!("{name}: {e}: {hand}"));
            assert!(opened["file_info"].get("notes").is_none(), "{name}: {}: {hand}", opened["file_info"]["notes"]);
            let (a, b) = (ends(&solved), ends(&opened));
            paths = a.len();
            let same = |(x, y): (&PaidAt, &PaidAt)| x.0 == y.0 && x.1.len() == y.1.len() && x.1.iter().zip(&y.1).all(|(p, q)| (p - q).abs() < 1e-3);
            assert!(a.len() == b.len() && a.iter().zip(&b).all(same), "{name}: other ends: {hand}");
        }
    }
    Some(paths)
}

/// A file says on which street each end is, whatever made the tree: branches with another rule for a fold beside a check than the hand's, pruned actions,
/// steps. (Until 2026-12-29 it was worked out from the hand's own rule: such a branch made a file that did not open.)
#[test]
fn every_end_is_on_the_street_it_was() {
    let dir = TempDir::new("exact-ends");
    let limps = json!({"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 0, 0, 0, 0], "allow_sb_complete": true});
    let rake = |t: &str| json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 300, "type": t}});
    let base = json!({"engine": "monte_carlo", "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 300, "threads": 1});
    // The two that were found.
    let branch = with(base.clone(), json!({"stacks": [1000, 1000, 1000], "tree": {"type": "push_fold"},
        "add_branch": {"node": 0, "action": "C", "check_nodes": "fold", "iterations": 50, "tree": limps}}));
    assert!(dealt_hand_comes_back(dir.path(), "branch", &branch).is_some());
    let pruned = with(base.clone(), json!({"stacks": [1000, 1000], "tree": limps, "check_nodes": "check_down", "equity": rake("no_flop_no_drop"), "steps": [{"prune_children": {"node": 0, "action": 1}}]}));
    assert!(dealt_hand_comes_back(dir.path(), "pruned", &pruned).is_some());
    let (mut done, mut most) = ([0; 4], 0);
    for seed in 0..seeds(60) {
        let mut d = Dice(seed * 104_729 + 11);
        let n = 2 + d.below(3);
        let check = |d: &mut Dice| d.pick(&["plain", "check_down", "fold_tree", "fold"]);
        let kind = d.pick(&["no_flop_no_drop", "gg_network", "full"]);
        let mut hand = with(base.clone(), json!({"stacks": (0..n).map(|_| d.pick(&[300, 1000, 1500, 2500])).collect::<Vec<_>>(), "equity": rake(kind), "check_nodes": check(&mut d),
            "tree": d.pick(&[limps.clone(), json!({"type": "push_fold"})])}));
        let what = d.below(4);
        if what != 1 {
            let action = d.pick(&["C", "R250", "R400"]);
            hand["add_branch"] = json!({"node": d.below(4), "action": action, "check_nodes": check(&mut d), "iterations": 30, "tree": limps});
        }
        if what != 0 {
            let step = d.pick(&["prune", "prune_children"]);
            hand["steps"] = json!([{step: {"node": d.below(4), "action": d.below(3)}}, {"iterate": {"iterations": 30}}]);
        }
        if let Some(ends) = dealt_hand_comes_back(dir.path(), &format!("random{seed}"), &hand) {
            done[what] += 1;
            most = most.max(ends);
        }
        // The enumerated engine, whose trees have neither: the rule alone.
        hand.as_object_mut().unwrap().retain(|k, _| !["engine", "add_branch", "steps", "threads"].contains(&k.as_str()));
        if seed % 6 == 0 && n < 4 {
            round_trip(dir.path(), &format!("exact{seed}"), &with(hand, json!({"iterations": 8, "max_active": n})));
        }
    }
    assert!(done.iter().all(|&n| n >= 5) && most > 20, "too few were made: {done:?}, {most} ends");
}

/// Every reset scales what was learnt by 1e-20: three of them put the sums under what a file's single precision holds, and the hand opened with half of the
/// hands at every action equally often. Before the flop and after it, the sums alone and the regrets too, and the small file.
#[test]
fn a_hand_reset_again_and_again_opens_as_it_was() {
    let dir = TempDir::new("exact-resets");
    let hand = |more: Value| with(json!({"engine": "monte_carlo", "stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 3000, "threads": 1, "full": true}), more);
    let flop = json!({"tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}, "postflop": {"type": "basic"}, "abstraction": "classes"});
    // (-1: a hand no deal has reached; the files say so of the same ones.)
    fn frequencies(v: &Value) -> Vec<f64> {
        let actions = v["nodes"].as_array().unwrap().iter().flat_map(|n| n["actions"].as_array().into_iter().flatten());
        actions.flat_map(|a| a["strategy"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(-1.0))).collect()
    }
    for (name, tree) in [("push", json!({})), ("flop", flop)] {
        for reset in ["sums", "all"] {
            for times in [1, 3, 9] {
                let path = dir.join(format!("{name}-{reset}-{times}.theta"));
                let small = dir.join("small.theta");
                let solved = call("nash", &with(hand(tree.clone()), json!({"save": path, "steps": vec![json!({"reset": reset}); times]}))).unwrap();
                call("convert", &json!({"input": path, "output": small, "precision": "strategy16"})).unwrap();
                let was = frequencies(&solved);
                for (file, near) in [(&path, 1e-6), (&small, 1e-4)] {
                    let is = frequencies(&call("load", &json!({"path": file, "full": true})).unwrap());
                    let other = was.iter().zip(&is).filter(|(a, b)| (*a - *b).abs() > near).count();
                    assert!(was.len() == is.len() && other == 0, "{name}, {times} resets of {reset}: {other} of {} frequencies are others", was.len());
                }
            }
        }
    }
}

/// A file from before the seed, the ends' streets and mccfr's random numbers were kept says so, and the way out where there is one.
#[test]
fn files_of_an_earlier_theta_say_what_to_do() {
    let dir = TempDir::new("exact-earlier");
    let to = dir.join("earlier.theta");
    let said = |op: &str, args: Value| {
        let e = call(op, &args).expect_err("opened");
        assert!(e.contains("saved by an earlier Theta") && e.contains("again") && !e.contains("missing field"), "{e}");
        e.contains(".hrcz and with this one back to .theta")
    };
    let dealt = dir.join("dealt.theta");
    call("nash", &with(three(), json!({"engine": "monte_carlo", "iterations": 200, "threads": 1, "save": dealt}))).unwrap();
    let exact = dir.join("exact.theta");
    call("nash", &with(three(), json!({"iterations": 5, "save": exact}))).unwrap();
    // No street at the ends: the byte an earlier Theta left at 0.
    let no_streets = |file: &Path, out: &Path| {
        let bytes = theta_runtime::stored::mangled::directory(&std::fs::read(file).unwrap(), |_| (), |rest| {
            let mut at = 0;
            // (A node: parent, type, number of actions, of children, street, player; the actions; a decision's children. The tables follow the tree.)
            for _ in 0..theta_hrc::files::read_any(file).unwrap().nodes.len() {
                let (end, actions) = (rest[at + 4] == 2, rest[at + 5] as usize);
                let children = u16::from_le_bytes([rest[at + 6], rest[at + 7]]) as usize;
                if end {
                    rest[at + 8] = 0;
                }
                at += 10 + 8 * actions + 4 * children;
            }
        });
        std::fs::write(out, bytes).unwrap();
    };
    for (file, seed, hrcz) in [(&dealt, "/settings/method", true), (&exact, "/enumerated", false)] {
        changed(file, &to, |m| drop(m.pointer_mut(seed).unwrap().as_object_mut().unwrap().shift_remove("seed")));
        assert_eq!(said("load", json!({"path": to})), hrcz);
        no_streets(file, &to);
        assert_eq!(said("load", json!({"path": to})), hrcz);
    }
    // One that came from an .hrcz has no method, and its ends said nothing.
    let hrcz = dir.join("dealt.hrcz");
    call("convert", &json!({"input": dealt, "output": hrcz})).unwrap();
    let back = dir.join("back.theta");
    call("convert", &json!({"input": hrcz, "output": back})).unwrap();
    call("load", &json!({"path": back})).unwrap();
    no_streets(&back, &to);
    assert!(said("load", json!({"path": to})));
    let players: Vec<Value> = [("SB", "KK,QQ"), ("BB", "AK,KQ"), ("BTN", "77,AQ")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let pot = dir.join("pot.theta");
    call("postflop_solve_multiway", &json!({"board": "Kc Qd 7h 4s 2c", "pot": 40, "ante": 0, "players": players, "bets": {"bet": [50], "raise": [], "allin": true}, "algorithm": "mccfr", "compress": false,
        "isomorphism": false, "mccfr_samples": 20, "iterations": 5, "threads": 1, "save": pot})).unwrap();
    changed(&pot, &to, |m| drop(m["method"].as_object_mut().unwrap().shift_remove("random_state")));
    assert!(!said("postflop_load_multiway", json!({"file": to})));
}
