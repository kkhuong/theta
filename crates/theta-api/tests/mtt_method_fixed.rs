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
    call("nash", json!({"stacks": [1500, 900, 2000, 1200, 1000, 1700], "big_blind": 100, "small_blind": 50, "ante": 10, "equity": equity(left, method),
        "engine": "monte_carlo", "iterations": 2000, "seed": 3, "threads": 1, "save": file}))
}

fn two_way(left: usize, method: &str, file: &str) -> Value {
    call("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 300, "stack": 850, "oop_range": "QQ+,AK,KQ,77", "ip_range": "TT+,AK,KJ,QJs", "bets": {"river": {"bet": "75", "raise": "a"}},
        "equity": equity(left, method), "table": {"stacks": [1850, 850], "other_stacks": [1500, 1200, 1000, 1700]}, "accuracy": 0, "max_iterations": 50, "threads": 1, "device": "cpu", "save": file}))
}

fn three_way(left: usize, method: &str, file: &str) -> Value {
    call("postflop_solve_multiway", json!({"board": "Kc Qd 7h 4s 2c", "pot": 300, "bets": {"bet": [50], "raise": [60], "allin": true}, "cap": 2, "iterations": 50, "threads": 1, "device": "cpu",
        "players": [{"name": "SB", "stack": 900, "range": "KK,QQ:0.5"}, {"name": "BB", "stack": 1900, "range": "AA,KJ"}, {"name": "CO", "stack": 1100, "range": "TT,22"}],
        "others": [1500, 1000, 1700], "equity": equity(left, method), "save": file}))
}

/// The method each of the three files names.
fn named(left: usize, method: &str) -> [Value; 3] {
    let d = TempDir::new("mtt-method");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let (hand, two, three) = (at("hand.hrcz"), at("two.theta"), at("three.theta"));
    preflop(left, method, &hand);
    two_way(left, method, &two);
    three_way(left, method, &three);
    let meta = |f: &str| {
        let mut out = Value::Null;
        theta_runtime::stored::mangled::meta(&std::fs::read(f).unwrap(), |m| out = m["settings"]["inputs"]["payoffs"]["model"]["method"].clone());
        out
    };
    let settings = theta_save::Save::read_file(&hand).unwrap().settings;
    [settings["eqmodel"]["thetamethod"].clone(), meta(&two), meta(&three)]
}

#[test]
fn one_tournament_has_one_method_on_every_street() {
    let _turn = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    for (left, asked, used) in [(20, "auto", "hrc"), (21, "auto", "de"), (60, "auto", "de"), (130, "auto", "de"), (60, "hrc", "hrc"), (12, "de", "de")] {
        assert_eq!(named(left, asked), [json!(used), json!(used), json!(used)], "{left} left, {asked}");
    }
    compat::set(Compat::Hrc);
    for left in [20, 21, 130] {
        assert_eq!(named(left, "auto"), [Value::Null, json!("hrc"), json!("hrc")], "{left} left, HRC mode");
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
    for (left, then) in [(12, MttMethod::Hrc), (60, MttMethod::Hrc), (105, MttMethod::Hrc), (106, MttMethod::De)] {
        compat::set(Compat::Fixed);
        preflop(left, "auto", &file);
        let mut settings = theta_save::Save::read_file(&file).unwrap().settings;
        settings["eqmodel"].as_object_mut().unwrap().remove("thetamethod").unwrap();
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
