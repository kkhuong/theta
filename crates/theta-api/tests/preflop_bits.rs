//! Every kind of preflop solve, with every number at full precision, for comparing two builds of the program: a change of how a hand is set up must
//! not change one bit. The bits differ between machines (libm), so nothing is pinned here.
//!
//!     THETA_BITS_RULES=fixed THETA_BITS=/tmp/before.json cargo test --profile fast-test -p theta-api --test preflop_bits -- --ignored
//!
//! before and after, then `cmp`. Without THETA_BITS the test only asks that every kind solves and opens again.

use serde_json::{json, Value};

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op} {args}: {e}")).json
}

/// What a machine or a clock says, and what an opened file may say besides.
fn numbers(mut v: Value) -> Value {
    for k in ["run", "memory", "file_info", "warnings", "settings", "realization"] {
        v.as_object_mut().unwrap().remove(k);
    }
    v
}

pub fn kinds() -> Vec<(&'static str, Value)> {
    let pay = json!([50, 30, 20]);
    let mc = |more: Value| {
        let mut a = json!({"stacks": [1500, 900, 2100], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular", "engine": "monte_carlo", "iterations": 20000});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let nash = |more: Value| {
        let mut a = mc(more);
        a["engine"] = json!("enumerated");
        a["iterations"] = json!(20);
        a
    };
    let general = json!({"type": "general", "sizes_open_bu": "2.33333bb + 1bb"});
    let after = json!({"type": "general", "postflop_flop_bet": ["33, 75", "50g"]});
    vec![
        ("mc push or fold", mc(json!({}))),
        ("mc simple", mc(json!({"tree": {"type": "simple", "preflop_sizes": ["2.5bb", "3x", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true}}))),
        ("mc general", mc(json!({"tree": general}))),
        ("mc callers and seats", mc(json!({"tree": {"type": "general", "caller_extra": 1, "seat_sizes": [{"seat": 0, "open": "3bb"}], "allow_cold_calls": true}}))),
        ("mc caps", mc(json!({"tree": {"type": "general", "max_bet": 300, "max_raises_per_street": 2}}))),
        ("mc rake", mc(json!({"tree": general, "equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 60, "type": "no_flop_no_drop"}}}))),
        ("mc big blind ante", mc(json!({"tree": general, "ante": 100, "ante_type": "bb_blind_first"}))),
        ("mc straddle, splash", mc(json!({"stacks": [1500, 900, 2100, 1000], "straddle": "single", "splash": 40}))),
        ("mc dead small blind", mc(json!({"skip_sb": true, "moving_button": true}))),
        ("mc fine chips", mc(json!({"stacks": [15, 9, 21], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular", "equity": {"model": "mtt_icm", "payouts": pay, "other_stacks": [10.1, 20, 30]}}))),
        ("mc icm bounty", mc(json!({"equity": {"model": "icm", "payouts": pay, "bounty": {"type": "progressive", "bounties": [10, 20, 15]}}}))),
        ("mc knockout, fold offered", mc(json!({"check_nodes": "fold", "equity": {"model": "icm", "payouts": pay, "bounty": {"type": "knockout", "amount": 5}}}))),
        ("mc mtt icm large", mc(json!({"equity": {"model": "mtt_icm", "payouts": pay, "other_stacks": vec![1300; 120]}}))),
        ("mc mtt icm hrc's", mc(json!({"equity": {"model": "mtt_icm", "method": "hrc", "payouts": pay, "other_stacks": vec![1300; 120]}}))),
        ("mc satellite", mc(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100}}))),
        ("mc milestone", mc(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100, "milestone": {"target": 3000}}}))),
        ("mc fgs", mc(json!({"equity": {"model": "fgs", "payouts": pay, "depth": 1, "next_level": {"at_depth": 1, "big_blind": 200, "small_blind": 100, "ante": 25}}}))),
        ("mc fgs automatic", mc(json!({"stacks": [1500, 900], "equity": {"model": "fgs", "payouts": pay}}))),
        ("mc continuation", mc(json!({"stacks": [1500, 900], "equity": {"model": "continuation", "payouts": [60, 40], "steps": 12}}))),
        ("mc six players", mc(json!({"stacks": [1500, 900, 2100, 1000, 700, 3000], "tree": general, "max_active": 3, "equity": {"model": "icm", "payouts": pay}}))),
        ("mc nine players", mc(json!({"stacks": [1500, 900, 2100, 1000, 700, 3000, 1100, 1200, 1300], "max_active": 2, "iterations": 5000}))),
        ("mc after the flop, classes", mc(json!({"stacks": [1500, 900], "tree": general, "postflop": after, "abstraction": "classes", "iterations": 5000}))),
        ("mc after the flop, tables", mc(json!({"stacks": [1500, 1500], "tree": general, "postflop": {"type": "basic"}, "abstraction": "64", "iterations": 5000}))),
        ("mc leaf net", mc(json!({"tree": general, "postflop": {"type": "leafnet", "rounds": 1, "round_iterations": 5000, "cache_dir": ""}}))),
        ("mc nodelock", mc(json!({"tree": general, "locks": [{"node": 0, "action": 0, "range": "22+"}], "lock_after": 1000, "sampling": "explore", "runouts": 2}))),
        ("mc script", mc(json!({"tree": {"type": "script", "source": theta_script_source()}}))),
        ("flop, strict", mc(json!({"stacks": [1500, 900], "postflop": after, "iterations": 5000, "abstraction": "strict", "subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["22+,A2s+:0.7", "TT-22,AhKh:0.33333"]}}))),
        ("flop, wizard's groups", mc(json!({"stacks": [1500, 900], "postflop": {"type": "basic"}, "iterations": 5000, "subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["22+,A2s+", "TT-22,AKo"]}}))),
        ("turn, relaxed, three", mc(json!({"postflop": {"type": "basic"}, "iterations": 5000, "abstraction": "strict,strict,relaxed", "subtree": {"board": "As9c7h 3h", "start": "R250, C, C, X, X, X", "ranges": ["22+", "", "TT-22,AKo"]}}))),
        ("flop, one all-in", mc(json!({"stacks": [1500, 300, 2100], "postflop": {"type": "basic"}, "iterations": 5000, "abstraction": "strict,balanced,relaxed", "subtree": {"board": "As9c7h", "start": "R600, C, C", "ranges": ["22+", "TT-22,AKo", "KQs,AA:0.25"]}}))),
        ("river, fine chips", mc(json!({"stacks": [15, 9], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular", "postflop": {"type": "basic"}, "iterations": 5000, "abstraction": "perfect", "subtree": {"board": "As9c7h 3h Kd", "start": "R2.125, C, X, X, X, R1.5, C", "ranges": ["22+", "TT-22,AKo"]}}))),
        ("nash", nash(json!({}))),
        ("nash general, four", nash(json!({"stacks": [1500, 900, 2100, 1000], "tree": general}))),
        ("nash no bunching, cfr+", nash(json!({"stacks": [1500, 900, 2100, 1000], "bunching": "none", "algorithm": "cfr_plus"}))),
        ("nash icm two in a pot", nash(json!({"max_active": 2, "equity": {"model": "icm", "payouts": pay}}))),
        ("nash rake, bb ante", nash(json!({"ante": 100, "ante_type": "bb_ante_first", "equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 60, "type": "gg_network"}}}))),
        ("nash fgs", nash(json!({"equity": {"model": "fgs", "payouts": pay, "depth": 1}}))),
        ("nash model", nash(json!({"models": {"seats": {"SB": {"name": "x", "preflop": {"any": {"any": {"call": 0.4, "fold": 0.5}}}}}, "hero": "BB", "trust": 0.6}}))),
    ]
}

fn theta_script_source() -> &'static str {
    "function getSizingsPreflop(ctx) { return [250, 100000]; }\nfunction canFlatCallPreflop(ctx) { return false; }\nfunction getSizingsPostflop(ctx) { return []; }\nfunction hasNextStreetBetting(ctx) { return false; }"
}

/// `cargo test` runs in HRC mode (.cargo/config.toml); the program's own rules are THETA_BITS_RULES=fixed.
#[test]
#[ignore]
fn every_kind_of_solve() {
    if std::env::var("THETA_BITS_RULES").is_ok_and(|r| r == "fixed") {
        theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    }
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
    let d = theta_runtime::tempdir::TempDir::new("preflop-bits");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let mut out = serde_json::Map::new();
    let mut failed = vec![];
    for (name, mut a) in kinds() {
        let extra = json!({"seed": 7, "threads": 1, "device": "cpu", "full": true});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let mc = a["engine"] == "monte_carlo";
        let started = std::time::Instant::now();
        if mc {
            a["save"] = json!(file);
        }
        let solved = theta_api::call("nash", &a);
        let seconds = started.elapsed().as_secs_f64();
        match solved {
            Ok(o) => drop(out.insert(name.into(), numbers(o.json))),
            Err(e) => {
                failed.push(format!("{name}: {e}"));
                continue;
            }
        }
        if mc {
            let started = std::time::Instant::now();
            out.insert(format!("{name}, opened"), numbers(call("load", &json!({"path": file, "full": true}))));
            println!("{name}: solved in {seconds:.2} s, opened in {:.2} s", started.elapsed().as_secs_f64());
            if !name.contains("leaf net") {
                out.insert(format!("{name}, dealt on"), numbers(call("load", &json!({"path": file, "full": true, "iterations": 1000, "threads": 1}))));
            }
        }
    }
    if let Ok(to) = std::env::var("THETA_BITS") {
        std::fs::write(to, serde_json::to_string(&Value::Object(out)).unwrap()).unwrap();
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
