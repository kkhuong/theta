//! How a tournament's ICM is computed when the call leaves it open ("auto"): the same for one tournament before the flop and with two and three players
//! after it, by the players left in all. The mode is process-wide, so the tests take turns.

use serde_json::{json, Value};
use std::sync::Mutex;
use theta_hrc::HrcSave;
use theta_preflop::compat::{self, Compat};
use theta_preflop::mtt_de::MttMethod;
use theta_preflop::nash::EquityModel;
use theta_runtime::tempdir::TempDir;

static MODE: Mutex<()> = Mutex::new(());

fn call(op: &str, args: Value) -> Value {
    std::env::set_var("THETA_CACHE", "off");
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn equity(left: usize, method: &str) -> Value {
    let elsewhere: Vec<f64> = (0..left - 6).map(|k| 900.0 + (k * 370 % 1700) as f64).collect();
    json!({"model": "mtt_icm", "payouts": [50, 30, 20, 12, 8], "other_stacks": elsewhere, "method": method})
}

fn preflop(left: usize, method: &str, file: &str) -> Value {
    call("nash", json!({"stacks": [1500, 900, 2000, 1200, 1000, 1700], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular", "equity": equity(left, method),
        "engine": "monte_carlo", "iterations": 2000, "seed": 3, "threads": 1, "save": file}))
}

fn two_way(left: usize, method: &str, file: &str) -> Value {
    call("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 300, "ante": 0, "stack": 850, "oop_range": "QQ+,AK,KQ,77", "ip_range": "TT+,AK,KJ,QJs", "bets": {"river": {"bet": "75", "raise": "a"}},
        "equity": equity(left, method), "table": {"stacks": [1850, 850], "other_stacks": [1500, 1200, 1000, 1700]}, "accuracy": 0, "max_iterations": 50, "threads": 1, "device": "cpu", "save": file}))
}

fn three_way(left: usize, method: &str, file: &str) -> Value {
    call("postflop_solve_multiway", json!({"board": "Kc Qd 7h 4s 2c", "pot": 300, "ante": 0, "bets": {"bet": [50], "raise": [60], "allin": true}, "cap": 2, "iterations": 50, "threads": 1, "device": "cpu",
        "players": [{"name": "SB", "stack": 900, "range": "KK,QQ:0.5"}, {"name": "BB", "stack": 1900, "range": "AA,KJ"}, {"name": "CO", "stack": 1100, "range": "TT,22"}],
        "others": [1500, 1000, 1700], "equity": equity(left, method), "save": file}))
}

/// `method` and `method_chosen` of a file, before the flop or after it.
fn method_in(file: &str) -> [Value; 2] {
    if file.ends_with(".hrcz") {
        let eq = &theta_save::Save::read_file(file).unwrap().settings["eqmodel"];
        return [eq["thetamethod"].clone(), eq["method_chosen"].clone()];
    }
    let mut out = [Value::Null, Value::Null];
    theta_runtime::stored::mangled::meta(&std::fs::read(file).unwrap(), |m| {
        let model = &m["settings"]["inputs"]["payoffs"]["model"];
        out = [model["method"].clone(), model["method_chosen"].clone()];
    });
    out
}

/// `file` as a Theta with another rule would have written it: its automatic method is `method`.
fn by_another_rule(file: &str, method: &str) {
    if file.ends_with(".hrcz") {
        let mut save = theta_save::Save::read_file(file).unwrap();
        save.settings["eqmodel"]["thetamethod"] = json!(method);
        return save.write_file(file).unwrap();
    }
    let changed = theta_runtime::stored::mangled::meta(&std::fs::read(file).unwrap(), |m| m["settings"]["inputs"]["payoffs"]["model"]["method"] = json!(method));
    std::fs::write(file, changed).unwrap();
    // (Of such a Theta the fingerprint is another too.)
    let (op, key) = if file.ends_with("two.theta") { ("postflop_load", "file") } else { ("postflop_load_multiway", "file") };
    if let Err(e) = theta_api::call(op, &json!({key: file, "device": "cpu"})) {
        std::fs::write(file, theta_runtime::stored::mangled::mended(&std::fs::read(file).unwrap(), &e).unwrap_or_else(|| panic!("{e}"))).unwrap();
    }
}

type Solve = fn(usize, &str, &str) -> Value;
const KINDS: [(&str, Solve); 3] = [("hand.hrcz", preflop), ("two.theta", two_way), ("three.theta", three_way)];

#[test]
fn one_tournament_has_one_method_on_every_street() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    let d = TempDir::new("mtt-method");
    for (name, solve) in KINDS {
        let file = d.join(name).to_string_lossy().into_owned();
        let named = |left: usize, method: &str| {
            solve(left, method, &file);
            method_in(&file)
        };
        compat::set(Compat::Fixed);
        // The field changes and changes back: "auto" is decided anew each time, a method by hand stays.
        for (left, used) in [(20, "hrc"), (21, "de"), (120, "de"), (20, "hrc"), (6 + 100, "de")] {
            assert_eq!(named(left, "auto"), [json!(used), json!("auto")], "{name}, {left} left");
            for method in ["hrc", "de"] {
                assert_eq!(named(left, method), [json!(method), json!("by_hand")], "{name}, {left} left");
            }
        }
        compat::set(Compat::Hrc);
        for left in [20, 21, 130] {
            // (An HRC file is HRC's own: only a method by hand is in it.)
            let want = if name == "hand.hrcz" { [Value::Null, Value::Null] } else { [json!("hrc"), json!("auto")] };
            assert_eq!(named(left, "auto"), want, "{name}, {left} left, HRC mode");
        }
    }
}

/// Going on with a solve keeps its file's method, though this Theta's rule would give another.
#[test]
fn a_solve_goes_on_by_its_files_method() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    let d = TempDir::new("mtt-goes-on");
    for (name, solve) in KINDS {
        for (left, asked, was) in [(60, "auto", "hrc"), (20, "auto", "de"), (60, "hrc", "hrc")] {
            let (file, next) = (d.join(name).to_string_lossy().into_owned(), d.join(&format!("next-{name}")).to_string_lossy().into_owned());
            solve(left, asked, &file);
            by_another_rule(&file, was);
            match name {
                "hand.hrcz" => _ = call("load", json!({"path": file, "iterations": 500, "threads": 1, "save": next})),
                "two.theta" => {
                    let open = call("postflop_load", json!({"file": file, "device": "cpu"}));
                    call("postflop_resolve", json!({"handle": open["handle"], "max_iterations": 10, "accuracy": 0}));
                    call("postflop_save", json!({"handle": open["handle"], "save": next}));
                }
                _ => _ = call("postflop_load_multiway", json!({"file": file, "threads": 1, "device": "cpu", "iterations": 60, "save": next})),
            }
            assert_eq!(method_in(&next), [json!(was), json!(if asked == "auto" { "auto" } else { "by_hand" })], "{name}, {left} left, {asked}");
        }
    }
}

/// Every number of `v`, in order.
fn numbers(v: &Value, out: &mut Vec<f64>) {
    match v {
        Value::Number(x) => out.extend(x.as_f64()),
        Value::Array(a) => a.iter().for_each(|x| numbers(x, out)),
        Value::Object(m) => m.values().for_each(|x| numbers(x, out)),
        _ => {}
    }
}

/// 21 left: "auto" is "de" to the bit, and no farther from HRC's integral than a millionth of what is at stake.
#[test]
fn the_values_stay() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    let d = TempDir::new("mtt-values");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    for left in [21, 40, 60] {
        for (solve, keys) in [(two_way as fn(usize, &str, &str) -> Value, vec!["game_value", "pot_value"]), (three_way, vec!["players"])] {
            let read = |method: &str| {
                let r = solve(left, method, &file);
                let mut out = vec![];
                keys.iter().for_each(|k| numbers(&r[*k], &mut out));
                assert!(!out.is_empty(), "{keys:?}: {}", r.as_object().unwrap().keys().cloned().collect::<Vec<_>>().join(" "));
                out
            };
            let (auto, de, hrc) = (read("auto"), read("de"), read("hrc"));
            assert_eq!(auto, de, "{left}");
            let far = de.iter().zip(&hrc).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            eprintln!("{left} left, {keys:?}: {far:.1e} from HRC's integral, of {:?}", de);
            assert!(far < 1e-6, "{left} left, {keys:?}: {far:e}");
        }
    }
}

/// A file that names no method (HRC's, or Theta's from before 2026-12-26) keeps what was automatic then; a new hand from it takes today's.
#[test]
fn a_file_without_the_name_keeps_its_method() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    let d = TempDir::new("mtt-unnamed");
    let file = d.join("x.hrcz").to_string_lossy().into_owned();
    for (left, then) in [(12, MttMethod::AutoHrc), (60, MttMethod::AutoHrc), (105, MttMethod::AutoHrc), (106, MttMethod::AutoDe)] {
        compat::set(Compat::Fixed);
        preflop(left, "auto", &file);
        let mut settings = theta_save::Save::read_file(&file).unwrap().settings;
        ["thetamethod", "method_chosen"].iter().for_each(|k| drop(settings["eqmodel"].as_object_mut().unwrap().remove(*k).unwrap()));
        let method = |settings: &Value| match theta_hrc::settings::hand_of(settings).unwrap().1 {
            EquityModel::MttIcm { method, .. } => method,
            m => panic!("{m:?}"),
        };
        assert_eq!(method(&settings), then, "{left}");
        let hand = call("hand_config", json!({"settings": settings}));
        assert!(!hand.to_string().contains("\"method\""), "{hand}");
        compat::set(Compat::Hrc);
        assert_eq!(method(&settings), MttMethod::Auto, "{left}, HRC mode");
    }
}

/// A hand opened and changed is a new one: 20 left (HRC's integral), 100 more elsewhere, solved: DE-ICM, and back. A choice by hand stays, also one that
/// "auto" would have made.
#[test]
fn an_opened_hand_is_automatic_again() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    let d = TempDir::new("mtt-reopened");
    let (file, next) = (d.join("x.hrcz").to_string_lossy().into_owned(), d.join("y.hrcz").to_string_lossy().into_owned());
    for (left, after, asked, then) in [(20, 120, "auto", "de"), (20, 21, "auto", "de"), (120, 20, "auto", "hrc"), (20, 120, "hrc", "hrc"), (60, 20, "de", "de"), (60, 120, "hrc", "hrc")] {
        preflop(left, asked, &file);
        let opened = call("hand_config", json!({"path": file}));
        let mut hand = opened["nash"].clone();
        assert!(hand["equity"].is_object(), "{opened}");
        assert_eq!(hand["equity"]["method"].as_str().unwrap_or("auto"), asked, "{left} left");
        hand["equity"]["other_stacks"] = equity(after, "auto")["other_stacks"].clone();
        for (k, v) in [("engine", json!("monte_carlo")), ("iterations", json!(500)), ("seed", json!(3)), ("threads", json!(1)), ("save", json!(next))] {
            hand[k] = v;
        }
        call("nash", hand);
        assert_eq!(method_in(&next), [json!(then), json!(if asked == "auto" { "auto" } else { "by_hand" })], "{left} left, {asked}, then {after}");
        // A setup that was never solved keeps "auto" as it is.
        let setup = call("hand_config", json!({"nash": {"stacks": [1000, 2000, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "equity": equity(left, asked)}}));
        let eq = &setup["settings"]["eqmodel"];
        assert_eq!((eq["thetamethod"].as_str(), eq["method_chosen"].as_str()), if asked == "auto" { (None, Some("auto")) } else { (Some(asked), Some("by_hand")) }, "{setup}");
    }
}

/// Stacks more than a billion apart are refused in the same words by every operation, automatic or chosen, before anything is solved; HRC's integral takes them.
#[test]
fn stacks_a_billion_apart_are_refused_in_plain_words() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    std::env::set_var("THETA_CACHE", "off");
    // Nine stacks of 160,000,000 at the largest and one of 60,000,000: 1,500,000,000.
    let eq = |crumb: bool, method: &str| {
        let mut others = vec![160e6; 9];
        others.extend(vec![1e6; 11]);
        if crumb {
            others[12] = 1.0;
        }
        json!({"model": "mtt_icm", "payouts": [50, 30, 20], "other_stacks": others, "method": method})
    };
    let hand = |stacks: Value, eq: Value| json!({"stacks": stacks, "big_blind": 1e6, "small_blind": 5e5, "ante": 0, "equity": eq, "iterations": 5});
    let two = |table: Value, eq: Value| json!({"board": "Kh7d2c5s9h", "pot": 2e6, "ante": 0, "stack": 2e7, "oop_range": "QQ+", "ip_range": "TT+", "bets": {"river": {"bet": "75"}}, "equity": eq, "table": table, "max_iterations": 5, "device": "cpu"});
    let three = |more: Value| {
        let mut a = json!({"board": "Kc Qd 7h 4s 2c", "pot": 3e6, "ante": 0, "bets": {"bet": [50]}, "iterations": 5, "device": "cpu",
            "players": [{"name": "SB", "stack": 5e7, "range": "KK"}, {"name": "BB", "stack": 5e7, "range": "AA"}, {"name": "CO", "stack": 5e7, "range": "TT"}]});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let rest = "and the ten largest stacks have 1,500,000,000 together. Tournament ICM is exact only up to a billion to one. Check the stack for a typo, or choose \"As HRC\".";
    for method in ["auto", "de"] {
        let table = |crumb: f64| json!([3e7, 6e7, 2e7, crumb]);
        let six = json!({"stacks": [6e7 - 1e6, 2e7], "other_stacks": [3e7]});
        for (op, args, who, field) in [
            ("nash", hand(table(1.0), eq(false, method)), "Seat 4", "stacks.3"),
            ("nash", hand(table(3e7), eq(true, method)), "Player 13 at the other tables", "equity.other_stacks"),
            ("postflop_solve", two(json!({"table_stacks": [1, 2e7, 6e7 - 1e6], "seats": [2, 1]}), eq(false, method)), "Seat 1", "table.table_stacks"),
            ("postflop_solve", two(json!({"stacks": [6e7 - 1e6, 2e7], "other_stacks": [3e7, 1]}), eq(false, method)), "Player 2 of the others at the table", "table.other_stacks"),
            ("postflop_solve", two(six, eq(true, method)), "Player 13 at the other tables", "equity.other_stacks"),
            ("postflop_solve_multiway", three(json!({"others": [6e7, 1], "equity": eq(false, method)})), "Player 2 of the others at the table", "others"),
            ("postflop_solve_multiway", three(json!({"others": [6e7], "equity": eq(true, method)})), "Player 13 at the other tables", "equity.other_stacks"),
        ] {
            let e = theta_api::call(op, &args).err().unwrap_or_else(|| panic!("{op} {who}: solved"));
            assert_eq!(e, format!("{who} has 1 chip {rest}"), "{op}");
            assert_eq!(theta_runtime::fault::of(&e).unwrap().field.as_deref(), Some(field), "{op} {who}");
            let mut hrc = args.clone();
            hrc["equity"]["method"] = json!("hrc");
            theta_api::call(op, &hrc).unwrap_or_else(|e| panic!("{op} {who}, as HRC: {e}"));
        }
    }
}
