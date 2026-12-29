//! What a 2-way flop solve runs when the call names no averaging weight: t^4 (`dcfr-g4`) with one pot or more behind, t^2
//! (`dcfr`) with less (`CfrVariant::automatic`; results/averaging_flop_check_2026-12-24), on every path that solves flops:
//! solve, report, nodelock, trusted read, save, head start, cache, bunching (patterns, bet sizing and My Hands: golden_api, whose
//! answers name it). theta's own mode, as users get it (`cargo test` sets HRC mode, which keeps t^2: flop_default_weight_hrc.rs). No ante: every spot starts postflop (the pot
//! is dead money at the root).

use serde_json::{json, Value};

const OOP: &str = "KK,77,QJs,A5s,98s";
const IP: &str = "AA,AKs,KQs,T9s";

fn fixed() {
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
}

mod cfr_inside;

fn call(op: &str, args: Value) -> Value {
    cfr_inside::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn with(mut a: Value, more: Value) -> Value {
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

/// A small flop, pot 100 (no river bets: two runouts of cards make even this 1,000 rivers).
fn spot(stack: f64, more: Value) -> Value {
    fixed();
    with(
        json!({"board": "Ks7d2c", "pot": 100, "ante": 0, "stack": stack, "oop_range": OOP, "ip_range": IP,
            "bets": {"flop": {"bet": "50"}, "turn": {"bet": "66"}, "river": {"bet": ""}}, "cap": 1,
            "accuracy": 0, "max_iterations": 20, "check_every": 20, "threads": 2, "device": "cpu", "cache": false}),
        more,
    )
}

fn solve(stack: f64, more: Value) -> Value {
    call("postflop_solve", spot(stack, more))
}

/// The answer's numbers: equal for equal solves.
fn numbers(r: &Value) -> Value {
    json!([r["game_value"], r["exploitability"], r["run"]["total_iterations"]])
}

fn variant(r: &Value) -> &str {
    r["run"]["cfr_variant"].as_str().unwrap_or("none named")
}

#[test]
fn one_pot_behind_is_the_line() {
    for (stack, want, other) in [(99.0, "dcfr", "dcfr-g4"), (100.0, "dcfr-g4", "dcfr"), (101.0, "dcfr-g4", "dcfr")] {
        let auto = solve(stack, json!({}));
        assert_eq!(variant(&auto), want, "{stack}");
        assert_eq!(numbers(&auto), numbers(&solve(stack, json!({"cfr_variant": want}))), "{stack}");
        // A choice wins on either side.
        let chosen = solve(stack, json!({"cfr_variant": other}));
        assert_eq!(variant(&chosen), other, "{stack}");
        assert_ne!(numbers(&auto), numbers(&chosen), "{stack}");
    }
    // The same in 16 bits, and with uneven stacks under ICM: the effective stack counts, not the longer one.
    assert_eq!(variant(&solve(100.0, json!({"storage": "16bit"}))), "dcfr-g4");
    let icm = |stack: f64| {
        variant(&solve(stack, json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [stack, 400], "other_stacks": [300]}}))).to_string()
    };
    assert_eq!([icm(99.0), icm(100.0)], ["dcfr", "dcfr-g4"]);
    // Rake, bounties and FGS are payoffs of the same tree: the depth alone decides.
    for more in [
        json!({"rake": {"fraction": 0.05, "cap": 8}}),
        json!({"rake": {"fraction": 0.05, "cap": 8}, "storage": "16bit"}),
        json!({"equity": {"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}}, "table": {"stacks": [300, 300], "other_stacks": [300]}}),
    ] {
        assert_eq!([99.0, 100.0].map(|stack| variant(&solve(stack, more.clone())).to_string()), ["dcfr", "dcfr-g4"], "{more}");
    }
    // Big blinds, a fraction of a chip under and at the pot; bet sizes rounded to whole chips change nothing.
    let bb = |stack: f64, unit: f64| variant(&solve(stack, json!({"pot": 5.5, "chip_unit": unit}))).to_string();
    assert_eq!([bb(5.49, 1.0), bb(5.5, 1.0), bb(5.49, 0.01), bb(5.5, 0.01)], ["dcfr", "dcfr-g4", "dcfr", "dcfr-g4"]);
}

#[test]
fn the_rest_is_as_it_was() {
    // Rivers: t^2, not named. Turns: t^4 at any stack.
    for stack in [50.0, 200.0] {
        assert!(solve(stack, json!({"board": "Ks7d2c5h9s"}))["run"].get("cfr_variant").is_none());
        assert_eq!(variant(&solve(stack, json!({"board": "Ks7d2c5h"}))), "dcfr-g4");
    }
    // No averages: dcfr+ as before, not named.
    for more in [json!({"low_memory": true}), json!({"storage": "compact"})] {
        let auto = solve(200.0, more.clone());
        assert!(auto["run"].get("cfr_variant").is_none(), "{}", auto["run"]);
        assert_eq!(numbers(&auto), numbers(&solve(200.0, with(more, json!({"cfr_variant": "dcfr+"})))));
    }
    // DCFR+'s average (compact_avg), and the compact storage where auto picks it because nothing else fits.
    assert!(solve(200.0, json!({"storage": "compact_avg"}))["run"].get("cfr_variant").is_none());
    let est = solve(200.0, json!({"estimate_only": true}))["estimate"].clone();
    let small = solve(200.0, json!({"memory_mb": 0.95 * f(&est["memory_bytes_compressed"]) / 1e6}));
    assert_eq!(small["run"]["estimate"]["storage"], "compact", "{}", small["run"]["estimate"]);
    assert!(small["run"].get("cfr_variant").is_none(), "{}", small["run"]);
    // Pio's algorithms name nothing.
    let pio = solve(200.0, json!({"algorithm": "pio_cfr", "max_iterations": 5, "check_every": 5}));
    assert!(pio["run"].get("cfr_variant").is_none(), "{}", pio["run"]);
    // 3-way flops keep their own default.
    let three = |more: Value| {
        let a = json!({"board": "Ks7d2c", "pot": 30, "ante": 0, "players": [{"stack": 40, "range": "KK,AQs"}, {"stack": 40, "range": "77,QJs"}, {"stack": 40, "range": "AA,T9s"}],
            "bets": {"flop": {"bet": [50]}, "turn": {"bet": []}, "river": {"bet": []}}, "cap": 1, "iterations": 20, "threads": 2, "device": "cpu", "cache": false});
        call("postflop_solve_multiway", with(a, more))
    };
    let (auto, squared) = (three(json!({})), three(json!({"algorithm": "dcfr"})));
    assert_eq!((&auto["algorithm"], &auto["players"], &auto["nodes"]), (&json!("dcfr"), &squared["players"], &squared["nodes"]));
    assert_ne!(auto["players"], three(json!({"algorithm": "dcfr-g4"}))["players"]);
}

/// One small two-tone flop to 0.3 % of the pot: the reported gain is the strategies' own, measured again on the tree with
/// every turn and river card written out.
#[test]
fn a_t4_flop_reaches_its_target_with_the_gain_true() {
    let r = solve(150.0, json!({"board": "Kh7h2c", "accuracy": 0.3, "max_iterations": 2000, "check_every": null, "handle": "fw-true"}));
    assert_eq!((variant(&r), &r["run"]["converged"], &r["isomorphic"]), ("dcfr-g4", &json!(true), &json!(true)), "{}", r["run"]);
    let e = f(&r["exploitability"]);
    assert!(e > 0.0 && e <= 0.3, "{e}");
    // Saved and read back, the file's strategies measured from the tree alone.
    let dir = theta_runtime::tempdir::TempDir::new("flop-weight-true");
    let file = dir.join("flop.theta").to_string_lossy().into_owned();
    call("postflop_save", json!({"handle": "fw-true", "save": file}));
    let mut file = std::fs::File::open(&file).unwrap();
    let r2 = |t: &str| theta_postflop::range::Range::parse(t).unwrap();
    let street = |bet: f64| theta_postflop::tree::StreetSizes { bet: vec![bet], ..Default::default() };
    let sizes = [street(50.0), street(66.0), Default::default()];
    let cfg = theta_postflop::tree::TreeConfig {
        board: theta_postflop::cards::parse_board("Kh7h2c").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 1, sizes: [sizes.clone(), sizes], ..Default::default()
    };
    let mut g = theta_postflop::Game::with_options(cfg, [&r2(OOP), &r2(IP)], theta_postflop::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap();
    theta_postflop::save::install(&mut g, &mut file).unwrap();
    assert_eq!(g.averaging(), 4);
    g.unmerge_dead_rivers();
    g.expand_isomorphic();
    assert!(!g.is_isomorphic() && !g.has_dead_rivers(), "every card is its own subtree");
    // The plain walk (no fast kernel).
    let gain = g.exploitability().0;
    assert!((gain - e).abs() < 1e-3, "reported {e}, measured {gain}");
}

/// Fast mode runs the rule too, and "Exact" after it goes on under the same weight to a Default solve's very numbers.
#[test]
fn fast_mode_and_exact_after_it() {
    let exact = json!({"accuracy": 0.3, "max_iterations": 2000, "check_every": null});
    for (stack, want) in [(90.0, "dcfr"), (110.0, "dcfr-g4")] {
        let h = format!("fw-fast-{stack}");
        let fast = solve(stack, json!({"accuracy": null, "max_iterations": 2000, "check_every": null, "mode": "fast", "handle": h}));
        assert_eq!(variant(&fast), want, "{}", fast["run"]);
        let on = solve(stack, with(exact.clone(), json!({"handle": h})));
        assert!(on["run"]["continued_from"].is_number(), "{}", on["run"]);
        let anew = solve(stack, exact.clone());
        assert_eq!((variant(&on), &on["game_value"], &on["exploitability"]), (want, &anew["game_value"], &anew["exploitability"]));
    }
}

/// Bet sizes chosen on a flop: every solve behind the choice runs the spot's own weight and says so.
#[test]
fn chosen_sizes_name_the_weight() {
    for (stack, want) in [(99.0, "dcfr"), (100.0, "dcfr-g4")] {
        fixed();
        let s = json!({"board": "Ks7d2c", "pot": 100, "ante": 0, "stack": stack, "oop_range": "KK,QJs", "ip_range": "AA,KQs", "device": "cpu", "threads": 2,
            "bets": {"turn": {"bet": "66", "raise": ""}, "river": {"bet": "", "raise": ""}}, "cap": 1, "accuracy": 5, "max_iterations": 20});
        let r = call("postflop_auto_sizing", json!({"spot": s, "bets": "33,75", "raises": "a", "allin": "choose", "max_bets": 1, "max_raises": 1, "rounds": 1, "choose_raises": false}));
        assert_eq!(r["simplified"]["cfr_variant"], want, "{stack}: {}", r["simplified"]);
    }
}

#[test]
fn a_report_follows_the_spots_depth() {
    fixed();
    let report = |stack: f64| {
        let mut s = spot(stack, json!({}));
        for k in ["board", "threads", "device", "cache", "check_every"] {
            s.as_object_mut().unwrap().remove(k);
        }
        call("postflop_report", json!({"spot": s, "flops": ["Ks7d2c", "8h8d3s"], "threads": 2, "device": "cpu", "why": false, "cache": false}))
    };
    for (stack, want) in [(99.0, "dcfr"), (100.0, "dcfr-g4")] {
        let rows = report(stack)["flops"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r["cfr_variant"] == want), "{stack}: {rows:?}");
        // The row is the solve of that flop alone.
        let alone = solve(stack, json!({"check_every": null}));
        let pct = f(&alone["exploitability_pct"]);
        assert!((f(&rows[0]["exploitability_pct"]) - pct).abs() < 1e-9, "{stack}: {} against {pct}", rows[0]["exploitability_pct"]);
    }
}

/// Saved and loaded, a flop goes on with the weight it was started with: a new t^4 one, and a t^2 one from before
/// (its file names no weight), which the answers then name.
#[test]
fn a_saved_flop_goes_on_with_its_weight() {
    fixed();
    let dir = theta_runtime::tempdir::TempDir::new("flop-weight");
    let lock = |h: &str| call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "accuracy": 0, "max_iterations": 15}));
    for (name, want) in [("auto", "dcfr-g4"), ("dcfr", "dcfr")] {
        let h = format!("fw-{name}");
        solve(150.0, json!({"handle": h, "cfr_variant": name}));
        for ext in ["theta", "cfr"] {
            let file = dir.join(format!("{name}.{ext}")).to_string_lossy().into_owned();
            call("postflop_save", json!({"handle": h, "save": file}));
            if name == "dcfr" {
                forget_the_choice(&file, ext);
            }
            let loaded = format!("{h}-{ext}");
            let read = call("postflop_load", json!({"file": file, "handle": loaded}));
            let named = if name == "dcfr" { json!("dcfr") } else { json!("auto") };
            assert_eq!(read["spot"]["cfr_variant"], named, "{name} {ext}");
            assert_eq!(read["cfr_variant"], want, "{name} {ext}: what was read says its weight");
            // Solved again from its settings: the same weight, so the same numbers.
            let again = call("postflop_load", json!({"file": file, "handle": format!("{loaded}-again"), "resolve": true}));
            assert_eq!(again["game_value"], solve(150.0, json!({"cfr_variant": want}))["game_value"], "{name} {ext}");
            let after = lock(&loaded);
            assert_eq!(variant(&after), want, "{name} {ext}: {}", after["run"]);
            if ext == "theta" {
                // And ends where the solve that was never saved does.
                let twin = format!("{loaded}-twin");
                solve(150.0, json!({"handle": twin, "cfr_variant": name}));
                let never = lock(&twin);
                assert_eq!((&after["after"]["game_value"], &after["after"]["exploitability"]), (&never["after"]["game_value"], &never["after"]["exploitability"]), "{name}");
            }
        }
    }
}

/// A `.cfr` whose settings file does not say how it was averaged (saved before 2026-12-25) is solved with the default when it is
/// solved again, from its settings or on from what was read, whatever it was built with; one that says it keeps it. As read, the
/// answer names no weight that was not recorded, and saving it again does not make one up.
#[test]
fn a_cfr_without_a_note_is_solved_with_the_default() {
    fixed();
    let dir = theta_runtime::tempdir::TempDir::new("cfr-note");
    let turn = json!({"board": "Ks7d2c5h"});
    let river = json!({"board": "Ks7d2c5h9s", "bets": {"river": {"bet": "75"}}});
    let lock = |h: &str| call("postflop_lock", json!({"handle": h, "line": "", "strategy": {"all": [0.3, 0.7]}, "accuracy": 0, "max_iterations": 15}));
    // An SPR of 1.5, 1 and under 1; `built`: what the file was solved with.
    for (k, (street, stack, built, default)) in
        [(json!({}), 150.0, "dcfr", "dcfr-g4"), (json!({}), 100.0, "dcfr", "dcfr-g4"), (json!({}), 90.0, "dcfr-g4", "dcfr"), (turn, 50.0, "dcfr", "dcfr-g4"), (river, 150.0, "dcfr-g4", "dcfr")].into_iter().enumerate()
    {
        let on_flop = street.get("board").is_none();
        let h = format!("cfr-note-{k}");
        solve(stack, with(street.clone(), json!({"handle": h, "cfr_variant": built})));
        let file = dir.join(format!("{k}.cfr")).to_string_lossy().into_owned();
        call("postflop_save", json!({"handle": h, "save": file}));
        forget_the_choice(&file, "cfr");
        let open = |file: &str, resolve: bool| call("postflop_load", json!({"file": file, "handle": format!("{h}-{resolve}"), "resolve": resolve}));
        let fresh = |v: &str| solve(stack, with(street.clone(), json!({"cfr_variant": v})))["game_value"].clone();
        // With its note: the weight it was built with.
        assert_eq!((&open(&file, false)["cfr_variant"], &open(&file, true)["game_value"]), (&json!(built), &fresh(built)), "{k}");
        let noted = lock(&format!("{h}-false"));
        assert_eq!(variant(&noted), built, "{k}");
        // Without.
        let side = format!("{file}.theta.json");
        let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
        assert!(meta.as_object_mut().unwrap().remove("averaging").is_some());
        std::fs::write(&side, meta.to_string()).unwrap();
        let read = open(&file, false);
        assert!(read.get("cfr_variant").is_none() && read["spot"].get("cfr_variant").is_none(), "{k}: {}", read["cfr_variant"]);
        let again = dir.join(format!("{k}-again.cfr")).to_string_lossy().into_owned();
        call("postflop_save", json!({"handle": format!("{h}-false"), "save": again}));
        let said: Value = serde_json::from_str(&std::fs::read_to_string(format!("{again}.theta.json")).unwrap()).unwrap();
        assert!(said.get("averaging").is_none(), "{k}: {said}");
        let resolved = open(&file, true);
        // (To the accuracy the file had reached, by whatever weight it was built with.)
        let to = json!({"cfr_variant": default, "accuracy": resolved["run"]["target_exploitability_pct"], "max_iterations": resolved["target"]["max_iterations"]});
        assert_eq!(resolved["game_value"], solve(stack, with(street.clone(), to))["game_value"], "{k}");
        assert_ne!(resolved["game_value"], fresh(built), "{k}: the test tells the weights apart");
        // Named after a solve by the rule of `run.cfr_variant`: t^2 on turns and rivers goes without saying.
        let says = (on_flop || default != "dcfr").then_some(default);
        assert_eq!(resolved.get("cfr_variant").and_then(Value::as_str), says, "{k}");
        open(&file, false);
        let on = lock(&format!("{h}-false"));
        assert_eq!(on["run"].get("cfr_variant").and_then(Value::as_str), says, "{k}: {}", on["run"]);
        // The averages start again: nothing of the file's is left in the answer, the same as from a file built the other way.
        let twin = format!("{h}-twin");
        solve(stack, with(street.clone(), json!({"handle": twin, "cfr_variant": default})));
        let theirs = dir.join(format!("{k}-twin.cfr")).to_string_lossy().into_owned();
        call("postflop_save", json!({"handle": twin, "save": theirs}));
        call("postflop_load", json!({"file": theirs, "handle": twin}));
        assert_eq!(lock(&twin)["after"]["game_value"], on["after"]["game_value"], "{k}");
    }
}

/// A `.cfr` of a variant outside t^2, t^3 and t^4, or of one of Pio's algorithms: no weight is noted (it said t^2), and the
/// opened spot names what its settings name.
#[test]
fn a_cfr_of_another_variant_notes_no_weight() {
    fixed();
    let dir = theta_runtime::tempdir::TempDir::new("cfr-other");
    for (k, more) in [
        json!({"cfr_variant": "pcfr+"}),
        json!({"cfr_variant": "pdcfr+"}),
        json!({"cfr_variant": "dcfr-pf"}),
        json!({"cfr_variant": "linear"}),
        json!({"algorithm": "pio_cfr"}),
    ]
    .into_iter()
    .enumerate()
    {
        let h = format!("cfr-other-{k}");
        solve(150.0, with(more.clone(), json!({"handle": h, "device": "cpu"})));
        let file = dir.join(format!("{k}.cfr")).to_string_lossy().into_owned();
        call("postflop_save", json!({"handle": h, "save": file}));
        let meta: Value = serde_json::from_str(&std::fs::read_to_string(format!("{file}.theta.json")).unwrap()).unwrap();
        assert!(meta.get("averaging").is_none(), "{more}: {}", meta["averaging"]);
        let read = call("postflop_load", json!({"file": file, "handle": format!("{h}-read")}));
        assert_eq!(read.get("cfr_variant").and_then(Value::as_str), more["cfr_variant"].as_str(), "{more}");
    }
}

/// Takes `cfr_variant` out of a saved file's settings, as in the files of a default flop solved before 2026-12-24.
fn forget_the_choice(file: &str, ext: &str) {
    if ext == "cfr" {
        let side = format!("{file}.theta.json");
        let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
        assert!(meta["averaging"].is_u64(), "{meta}");
        assert!(meta["spot"].as_object_mut().unwrap().insert("cfr_variant".into(), Value::Null).is_some());
        std::fs::write(&side, meta.to_string()).unwrap();
        return;
    }
    // The same game under the settings without it.
    let mut r = std::fs::File::open(file).unwrap();
    let index = theta_postflop::save::Index::read(&mut r).unwrap();
    assert_eq!(index.averaging(), Some(2));
    let mut settings = index.settings().clone();
    assert!(settings["spot"].as_object_mut().unwrap().insert("cfr_variant".into(), Value::Null).is_some());
    let range = |t: &str| theta_postflop::range::Range::parse(t).unwrap();
    let street = |bet: f64| theta_postflop::tree::StreetSizes { bet: vec![bet], ..Default::default() };
    let sizes = [street(50.0), street(66.0), Default::default()];
    let cfg = theta_postflop::tree::TreeConfig {
        board: theta_postflop::cards::parse_board("Ks7d2c").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 1, sizes: [sizes.clone(), sizes], ..Default::default()
    };
    let options = theta_postflop::solver::BuildOptions { compressed: false, isomorphic: index.meta["isomorphic"] == true };
    let mut g = theta_postflop::Game::with_dead_rivers(cfg, [&range(OOP), &range(IP)], options, index.dead_rivers()).unwrap();
    theta_postflop::save::install(&mut g, &mut r).unwrap();
    drop(r);
    let mut w = std::fs::File::create(file).unwrap();
    theta_postflop::save::save(&g, &settings.to_string(), &mut w, Default::default()).unwrap();
}

/// An edited flop starts from the regrets of the one under its handle, across the line between the weights too, and
/// reaches the same answer.
#[test]
fn a_head_start_across_the_line() {
    let target = json!({"accuracy": 0.2, "max_iterations": 3000, "check_every": null});
    for (from, to, want) in [(96.0, 104.0, "dcfr-g4"), (104.0, 96.0, "dcfr")] {
        let h = format!("fw-head-{from}");
        solve(from, with(target.clone(), json!({"handle": h})));
        let warm = solve(to, with(target.clone(), json!({"handle": h})));
        let head = &warm["run"]["head_start"];
        assert!(head["from"] == h.as_str() && head.get("refused").is_none(), "{head}");
        assert_eq!(variant(&warm), want);
        let cold = solve(to, target.clone());
        assert!((f(&warm["game_value"]["oop"]) - f(&cold["game_value"]["oop"])).abs() <= 0.4, "{} and {}", warm["game_value"], cold["game_value"]);
        assert!(f(&warm["exploitability"]) <= 0.2 && f(&cold["exploitability"]) <= 0.2);
    }
}

/// With a nodelock (the same strategy under both) and with bunching by each method, t^4 ends where t^2 does.
#[test]
fn nodelock_and_bunching_agree_with_t2() {
    let target = json!({"accuracy": 0.2, "max_iterations": 3000, "check_every": null});
    let near = |a: &Value, b: &Value, what: &str| {
        for p in ["oop", "ip"] {
            let gap = (f(&a["game_value"][p]) - f(&b["game_value"][p])).abs();
            assert!(gap <= 0.41, "{what} {p}: {} and {}", a["game_value"], b["game_value"]);
        }
    };
    let locked = |v: &str| {
        let h = format!("fw-lock-{v}");
        solve(150.0, with(target.clone(), json!({"handle": h, "cfr_variant": v})));
        call("postflop_lock", json!({"handle": h, "line": "", "strategy": {"all": [0.4, 0.6]}, "accuracy": 0.2, "max_iterations": 3000}))
    };
    let (a, b) = (locked("auto"), locked("dcfr"));
    assert_eq!((variant(&a), variant(&b)), ("dcfr-g4", "dcfr"));
    near(&a["after"], &b["after"], "nodelock");
    let plain = solve(150.0, target.clone());
    for method in ["separable", "marginal", "exact"] {
        let bunched = |v: &str| solve(150.0, with(target.clone(), json!({"cfr_variant": v, "bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": method}})));
        let (a, b) = (bunched("auto"), bunched("dcfr"));
        assert_eq!((variant(&a), variant(&b)), ("dcfr-g4", "dcfr"), "{method}");
        near(&a, &b, method);
        assert_ne!(a["game_value"], plain["game_value"], "{method}: bunching is on");
    }
}

/// Trust the read on a default flop: the re-solves run t^4 and end where t^2's do.
#[test]
fn a_trusted_read_agrees_with_t2() {
    let read = |v: &str| {
        let h = format!("fw-trust-{v}");
        solve(150.0, json!({"accuracy": 0.2, "max_iterations": 3000, "check_every": null, "handle": h, "cfr_variant": v}));
        call("postflop_lock", json!({"handle": h, "line": "check", "strategy": {"all": [0.9, 0.1]}, "max_iterations": 0}));
        let t = call("postflop_trust", json!({"handle": h, "sweep": [0.5], "accuracy": 0.2, "max_iterations": 3000}));
        let off = call("postflop_trust", json!({"handle": h, "trust": null, "max_iterations": 10}));
        (f(&t["points"][0]["ev_vs_read"]), f(&t["points"][0]["worst_case"]), variant(&off).to_string())
    };
    let (a, b) = (read("auto"), read("dcfr"));
    assert_eq!((a.2.as_str(), b.2.as_str()), ("dcfr-g4", "dcfr"));
    assert!((a.0 - b.0).abs() <= 0.5 && (a.1 - b.1).abs() <= 0.5, "{a:?} and {b:?}");
}

/// The cache: an answer another build stored is never given for the default, and a hit says which weight it holds.
#[test]
fn a_cached_t2_answer_is_not_the_new_default() {
    fixed();
    let dir = theta_runtime::tempdir::TempDir::new("flop-weight-cache");
    let cache = |build: &str| theta_api::cache::Cache { dir: dir.to_path_buf(), limit_bytes: 1 << 30, version: "1".into(), build: build.into() };
    let mut auto = spot(150.0, json!({}));
    auto.as_object_mut().unwrap().remove("cache");
    let squared = with(auto.clone(), json!({"cfr_variant": "dcfr"}));
    // The program before the change answered the same question with t^2.
    cache("before").through("postflop_solve", &auto, |a| theta_study::spots::solve(&with(a.clone(), json!({"cfr_variant": "dcfr"}))).map(theta_api::Output::from)).unwrap();
    let solved = std::cell::Cell::new(0);
    let ask = |a: &Value| {
        cache("now")
            .through("postflop_solve", a, |a| {
                solved.set(solved.get() + 1);
                theta_study::spots::solve(a).map(theta_api::Output::from)
            })
            .unwrap()
            .json
    };
    let (new, hit) = (ask(&auto), ask(&auto));
    assert_eq!((solved.get(), variant(&new), variant(&hit)), (1, "dcfr-g4", "dcfr-g4"));
    assert_eq!((hit["cached"].clone(), numbers(&hit)), (json!(true), numbers(&new)));
    // t^2 by name is another question.
    assert_eq!((variant(&ask(&squared)), solved.get()), ("dcfr", 2));
}

/// Iterations, and the most the exploitability may differ between the CPU and the device (a share of the larger, and % of the pot), by SPR.
///
/// At an SPR of 0.6 one stop at 120 iterations cannot be compared on any device: moving the stack by a millionth scatters the CPU
/// alone as widely (120 iterations, % of the pot: median 0.018 and largest 0.129; GPU 0.020 and 0.235; both 0.019 and 0.170;
/// measured on a Mac, 2026-12-25). At 60 iterations, before those jumps begin, nothing scatters (CPU 0.0791, GPU 0.0818, both 0.0817; largest
/// 0.084), so the cases are compared there, with a tighter bar. At 2,000 all are at 0.0001.
fn compared_at(stack: f64) -> (u32, f64, f64) {
    if stack < 100.0 {
        (60, 0.0, 0.02)
    } else {
        (120, 0.1, 0.1)
    }
}

/// On every GPU of this build and machine (skipped without one, a failure under THETA_GPU_TEST=1): the default flop runs
/// where a t^2 one does, on both sides of the line, and agrees with the CPU.
#[test]
fn the_gpu_follows_the_same_rule() {
    fixed();
    if !theta_study::spots::gpu_ready() {
        assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no GPU");
        eprintln!("skipped: no GPU in this build or machine");
        return;
    }
    let cases = [
        ("plain", json!({})),
        ("two-tone", json!({"board": "Kh7h2c"})),
        ("16bit", json!({"storage": "16bit"})),
        ("bunching", json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"}})),
        // (The default bunching: weights at every terminal, with t^4 averages from an SPR of 1 on.)
        ("marginal bunching", json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "marginal"}})),
        ("both", json!({"device": "both"})),
    ];
    for (name, more) in cases {
        for (stack, want, other) in [(60.0, "dcfr", "dcfr-g4"), (100.0, "dcfr-g4", "dcfr"), (300.0, "dcfr-g4", "dcfr")] {
            let (iterations, share, bar) = compared_at(stack);
            let on = |device: &str, v: &str| {
                let device = if device == "gpu" { more["device"].as_str().unwrap_or("gpu") } else { device };
                solve(stack, with(more.clone(), json!({"device": device, "cfr_variant": v, "max_iterations": iterations, "check_every": iterations})))
            };
            let (cpu, gpu, named) = (on("cpu", "auto"), on("gpu", "auto"), on("gpu", other));
            assert_eq!((variant(&cpu), variant(&gpu)), (want, want), "{name} {stack}");
            assert_eq!((&gpu["run"]["device"], gpu["run"].get("gpu_kernel")), (&named["run"]["device"], named["run"].get("gpu_kernel")), "{name} {stack}: {}", gpu["run"]);
            if name != "both" {
                assert_eq!(gpu["run"]["device"], "gpu", "{name} {stack}: {}", gpu["run"]);
            }
            let (a, b) = (f(&cpu["exploitability"]), f(&gpu["exploitability"]));
            println!("{name} {stack}: {} {}, exploitability {b:.4} against the CPU's {a:.4}", gpu["run"]["device"], gpu["run"]["gpu_kernel"]);
            assert!((a - b).abs() <= bar + share * a.max(b), "{name} {stack}: exploitability cpu {a}, gpu {b}");
            for p in ["oop", "ip"] {
                let (x, y) = (f(&cpu["game_value"][p]), f(&gpu["game_value"][p]));
                assert!((x - y).abs() <= a + b + 0.05, "{name} {stack} {p}: cpu {x}, gpu {y}");
            }
        }
    }
    // A nodelock after the solve stays on the GPU with the weight.
    solve(150.0, json!({"device": "gpu", "handle": "fw-gpu-lock"}));
    let r = call("postflop_lock", json!({"handle": "fw-gpu-lock", "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 60}));
    assert_eq!((&r["run"]["device"], variant(&r)), (&json!("gpu"), "dcfr-g4"), "{}", r["run"]);
}
