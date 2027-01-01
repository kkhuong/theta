//! The rest of `fine_amounts.rs`: what reads a hand or takes a table besides `nash`: exports, hand histories, scripts, live
//! sessions, 3-way and 2-way postflop (`results/fine_amounts_2026-12-24`).

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    try_call(op, args).unwrap_or_else(|e| panic!("{op} {args}: {e}"))
}

fn try_call(op: &str, args: &Value) -> Result<Value, String> {
    std::env::set_var("THETA_COMPAT", "fixed");
    let mut args = args.clone();
    if ["nash", "postflop_solve", "postflop_solve_multiway"].contains(&op) {
        args["cache"] = json!(false);
    }
    theta_api::call(op, &args).map(|o| o.json)
}

fn with(mut a: Value, b: Value) -> Value {
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

fn floats(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(list) => list.iter().flat_map(floats).collect(),
        Value::Object(m) => m.values().flat_map(floats).collect(),
        other => other.as_f64().into_iter().collect(),
    }
}

/// The same hand with big blind 1 and with 100.
fn hands(equity: [Value; 2]) -> [Value; 2] {
    let [small, large] = equity;
    [
        json!({"stacks": [40.125, 22.5, 15.625], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular", "equity": small}),
        json!({"stacks": [4012.5, 2250, 1562.5], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular", "equity": large}),
    ]
}

fn chip_ev() -> [Value; 2] {
    [json!({"model": "chip_ev"}), json!({"model": "chip_ev"})]
}

/// Pio's export and the hand histories of a saved hand are in the caller's chips; HRC's JSON export and the range export
/// (big blinds) are the same but for the amounts.
#[test]
fn exports_of_a_saved_hand() {
    let dir = TempDir::new("fine-exports");
    let files = ["small", "large"].map(|name| dir.join(format!("{name}.theta")).to_string_lossy().into_owned());
    for (args, file) in hands(chip_ev()).iter().zip(&files) {
        let tree = json!({"type": "general", "sizes_open_bu": "2.125bb", "allowed_flats_per_raise": [1, 1, 1, 1, 0]});
        call("nash", &with(args.clone(), json!({"engine": "monte_carlo", "iterations": 2000, "threads": 1, "tree": tree, "save": file})));
    }
    let both = |op: &str, args: [Value; 2]| [0, 1].map(|i| call(op, &with(json!({"path": files[i]}), args[i].clone())));

    let [a, b] = both("pio_export", [json!({"node": "R2.125, F, C1.125"}), json!({"node": "R212.5, F, C112.5"})]);
    let [a, b] = [a, b].map(|x| serde_json::from_str::<Value>(x["text"].as_str().unwrap()).unwrap());
    assert_eq!(a["pot"], 5.125, "2.125 twice, the small blind and three antes");
    assert_eq!(a["players"][0]["startingStack"], 15.625);
    for key in ["pot", "utilities"] {
        let (x, y) = (floats(&a[key]), floats(&b[key]));
        assert!(!x.is_empty() && x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| (x - y / 100.0).abs() < 1e-9), "{key}: {x:?} {y:?}");
    }
    assert_eq!(a["players"][0]["range"], b["players"][0]["range"]);

    // One seed, one hand after the other: the same text with every amount divided.
    let play = json!({"hands": 40, "batch_size": 40, "rng_state": [1, 2, 3, 4], "first_hand": 1, "tournament": 1, "date": "2026/01/02 03:04:05 UTC"});
    let [a, b] = both("hand_histories", [play.clone(), play]);
    let (a, b) = (a["text"].as_str().unwrap(), b["text"].as_str().unwrap());
    assert!(a.contains("(40.125 in chips)") && a.contains("posts the ante 0.125") && a.contains("raises 1.125 to 2.125"), "{a}");
    assert_eq!(a.lines().count(), b.lines().count());
    // Read back by the importer, which holds hundredths: the seats and the blinds are there.
    let read = call("import_hands", &json!({"text": a}));
    assert_eq!(read["hands"].as_array().unwrap().len(), 40);

    let [a, b] = both("json_export", [json!({"format": "text"}), json!({"format": "text"})]);
    assert_eq!(a["text"], b["text"], "amounts in big blinds");
    let [a, b] = both("json_export", [json!({}), json!({})]);
    let nodes = |x: &Value| x["files"].as_object().unwrap().iter().filter(|(k, _)| k.starts_with("nodes/")).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>();
    assert_eq!(nodes(&a), nodes(&b));
    // The archive's amounts are whole numbers: of the hand in larger chips, which its settings say.
    let settings: Value = serde_json::from_str(a["files"]["settings.json"].as_str().unwrap()).unwrap();
    assert_eq!((&settings["handdata"]["chipScale"], &settings["handdata"]["blinds"]), (&json!(100), &json!([10000, 5000, 1250])));
    assert!(!b["files"]["settings.json"].as_str().unwrap().contains("chipScale"), "a hand in hundredths is written as before");
}

/// A tree script sees and returns hundredths of the caller's chips, whatever the hand is counted in.
#[test]
fn a_script_sees_the_callers_chips() {
    let source = "function getSizingsPreflop(ctx) { return ctx.getBetCount() == 1 ? [225, ctx.sizingBigBlinds(3)] : ctx.sizingAllIn(); }
                  function canFlatCallPreflop(ctx) { return false; }
                  function getSizingsPostflop(ctx) { return []; }
                  function hasNextStreetBetting(ctx) { return false; }";
    let actions = |ante: f64| -> Vec<Value> {
        let hand = json!({"stacks": [40, 40], "big_blind": 1, "small_blind": 0.5, "ante": ante, "ante_type": "regular", "iterations": 2, "tree": {"type": "script", "source": source}});
        call("nash", &hand)["nodes"][0]["actions"].as_array().unwrap().iter().map(|a| a["action"].clone()).collect()
    };
    assert_eq!(actions(0.12), ["F", "R2.25", "R3"]);
    assert_eq!(actions(0.125), ["F", "R2.25", "R3"]);
    let setting = json!({"stacks": [40, 40], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 2, "tree": {"type": "script", "settings": {"OPEN": "2.125bb"},
        "source": source.replace("[225, ctx.sizingBigBlinds(3)]", "ctx.sizingsPreflop(OPEN)")}});
    assert_eq!(call("nash", &setting)["nodes"][0]["actions"][1]["action"], "R2.125");
}

/// A live session is the hand `nash` solves.
#[test]
fn a_live_session_plays_the_exact_hand() {
    let [args, _] = hands(chip_ev());
    for engine in [json!({"iterations": 20}), json!({"engine": "monte_carlo", "iterations": 500, "threads": 1})] {
        let args = with(args.clone(), engine);
        let whole = call("nash", &args);
        let id = theta_api::live::create(&args).unwrap();
        theta_api::live::wait(&id).unwrap();
        let live = theta_api::live::result(&id, None).unwrap_or_else(|_| panic!("no result"));
        theta_api::live::close(&id);
        // A Monte Carlo session keeps its strategies as its working file has them, in single precision.
        let keys = if args["engine"] == "monte_carlo" { &["ev", "start_equity"][..] } else { &["ev", "start_equity", "nodes"] };
        for key in keys {
            assert_eq!(live["result"][*key], whole[*key], "{key}");
        }
        assert_eq!(live["result"]["start_equity"][0], 40.125);
    }
    // What no count of the chips holds is said here too.
    let id = theta_api::live::create(&with(args, json!({"ante": 1.0 / 7.0, "ante_type": "regular", "iterations": 2}))).unwrap();
    theta_api::live::wait(&id).unwrap();
    let live = theta_api::live::result(&id, None).unwrap_or_else(|_| panic!("no result"));
    theta_api::live::close(&id);
    assert_eq!(live["result"]["warnings"][0]["code"], "amount_rounded", "{}", live["result"]["warnings"]);
}

fn three_way(scale: f64, equity: Value) -> Value {
    let x = |chips: f64| chips * scale;
    let player = |name: &str, range: &str, stack: f64, seat: usize| json!({"name": name, "stack": x(stack), "invested": x(2.125), "range": range, "seat": seat});
    json!({
        "board": "Kc Qd 7h 4s 2c", "pot": x(7.375), "round_to": x(0.125),
        "players": [player("SB", "KK,QQ,A5s", 40.125, 2), player("BB", "AK,77,65s", 17.8125, 3), player("CO", "TT,AQ,JTs", 23.0, 0)],
        "table_stacks": [x(23.0), x(12.0625), x(40.125), x(17.8125)],
        "big_blind": x(1.0), "small_blind": x(0.5), "ante": x(0.125), "ante_type": "regular",
        "caps": {"min_bet": x(1.0)},
        "equity": equity, "bets": {"bet": [37, 80], "raise": [60], "allin": true}, "iterations": 40, "device": "cpu", "threads": 1, "hand_evs": true,
    })
}

/// 3-way postflop: the tree is the same in both, every total exact, and so is the tournament value of every end.
#[test]
fn three_way_postflop() {
    let payouts = [50, 30, 20];
    for (model, equity) in [
        ("icm", json!({"model": "icm", "payouts": payouts})),
        ("fgs", json!({"model": "fgs", "payouts": payouts, "depth": 1})),
        ("chip_ev", json!({"model": "chip_ev"})),
    ] {
        let (a, b) = (call("postflop_solve_multiway", &three_way(1.0, equity.clone())), call("postflop_solve_multiway", &three_way(1000.0, equity)));
        let (x, y) = (&a["nodes"][0], &b["nodes"][0]);
        assert_eq!(x["pot"], "7.375");
        let totals = |v: &Value, over: f64| v["actions"].as_array().unwrap().iter().filter_map(|t| t.as_str().unwrap().strip_prefix('b')).map(|t| t.parse::<f64>().unwrap() / over).collect::<Vec<_>>();
        assert_eq!(totals(x, 1.0), totals(y, 1000.0), "{model}");
        assert!(totals(x, 1.0).contains(&2.75), "37% of 7.375, to the nearest eighth: {x}");
        let evs = |v: &Value, over: f64| v["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).sum::<f64>() / over;
        if model == "chip_ev" {
            assert!((evs(&a, 1.0) - 7.375).abs() < 1e-4 && (evs(&b, 1000.0) - 7.375).abs() < 1e-4, "{} {}", evs(&a, 1.0), evs(&b, 1000.0));
            for (p, q) in a["players"].as_array().unwrap().iter().zip(b["players"].as_array().unwrap()) {
                assert!((p["ev"].as_f64().unwrap() - q["ev"].as_f64().unwrap() / 1000.0).abs() < 1e-3, "{} {}", p["ev"], q["ev"]);
            }
        } else {
            // To the f32 the engine works in: a tournament model's values of the two hands may differ in a double's last digits.
            for (p, q) in a["players"].as_array().unwrap().iter().zip(b["players"].as_array().unwrap()) {
                assert!((p["ev"].as_f64().unwrap() - q["ev"].as_f64().unwrap()).abs() < 1e-5, "{model}: {} {}", p["ev"], q["ev"]);
            }
            let frequencies = |v: &Value| v["frequencies"].as_array().unwrap().iter().map(|f| f.as_f64().unwrap()).collect::<Vec<_>>();
            assert!(frequencies(x).iter().zip(frequencies(y)).all(|(f, g)| (f - g).abs() < 1e-4), "{model}: {x} {y}");
        }
    }
    let third = try_call("postflop_solve_multiway", &with(three_way(1.0, json!({"model": "chip_ev"})), json!({"pot": 22.0 / 3.0, "iterations": 1}))).unwrap();
    assert!(third["warnings"][0]["message"].as_str().unwrap().starts_with("pot: 7.33333"), "{}", third["warnings"]);
}

/// 2-way postflop under a tournament model: the table's stacks are valued as they are, not to the nearest hundredth.
#[test]
fn two_way_postflop_values_the_exact_table() {
    let solve = |stacks: [f64; 2], other: f64| {
        let spot = json!({"board": "Kh7d2c5s9h", "pot": 2, "ante": 0, "stack": stacks[0], "oop_range": "AA,QQ,T8s", "ip_range": "KK,AK,JTs", "bets": {"river": {"bet": "75"}},
            "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": stacks, "other_stacks": [other]}, "max_iterations": 60, "accuracy": 0.01, "threads": 1});
        call("postflop_solve", &spot)
    };
    let fold = |stacks: [f64; 2], other: f64| {
        let r = solve(stacks, other);
        let n = call("postflop_node", &json!({"handle": r["handle"], "line": ""}));
        n["icm_units"]["fold_value"]["oop"].as_f64().unwrap()
    };
    let icm = |s: [f64; 3]| theta_preflop::equity::icm(&s, &[50.0, 30.0, 20.0])[0];
    // Three stacks of a few hundredths, where the rounding is worst.
    let got = fold([4.0625, 4.0625], 0.1125);
    assert!((got - icm([4.0625, 6.0625, 0.1125])).abs() < 1e-9, "{got} and {}", icm([4.0625, 6.0625, 0.1125]));
    assert_eq!(call("postflop_node", &json!({"handle": solve([4.0625, 4.0625], 0.1125)["handle"], "line": ""}))["icm_units"]["chips_in_play"], 10.2375);
}

/// Bet tokens have two decimals; an all-in of a stack with more is an all-in all the same, for its exact amount, and a
/// nodelock finds it by that name. (Until 2026-12-24 it was a bet of 17.06.)
#[test]
fn an_all_in_of_a_fine_stack_is_an_all_in() {
    for stack in [17.0625, 17.066, 17.06, 40.0] {
        let spot = json!({"board": "Kh7d2c5s9h", "pot": 6.375, "ante": 0, "stack": stack, "oop_range": "AA,QQ,T8s", "ip_range": "KK,AK,JTs",
            "bets": {"river": {"bet": "33,a", "raise": "a"}}, "cap": 2, "chip_unit": 0.0625, "max_iterations": 20, "accuracy": 0, "threads": 1});
        let r = call("postflop_solve", &spot);
        let actions = r["root"]["actions"].as_array().unwrap();
        let jams: Vec<&Value> = actions.iter().filter(|a| a["allin"] == true).collect();
        assert_eq!(jams.len(), 1, "{stack}: {actions:?}");
        assert_eq!((&jams[0]["amount"], &jams[0]["size"]), (&json!(stack), &json!("allin")), "{stack}");
        call("postflop_lock", &json!({"handle": r["handle"], "line": "", "ranges": {"allin": "AA"}, "partial": true, "max_iterations": 0}));
    }
}

/// A path written with a rounded amount finds nothing, and the error names the path the hand has.
#[test]
fn a_path_with_a_rounded_amount_is_answered_with_the_exact_one() {
    let hand = |engine: &str, lock: Value| json!({"stacks": [12, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular", "engine": engine, "iterations": 5, "locks": [lock]});
    for engine in ["enumerated", "monte_carlo"] {
        let asked = |node: &str, action: Value| try_call("nash", &hand(engine, json!({"node": node, "action": action, "range": "AA"})));
        let e = asked("R11.87", json!(1)).unwrap_err();
        assert!(e.contains("no decision is reached by \"R11.87\"") && e.contains("R11.875"), "{engine}: {e}");
        let e = asked("", json!("R11.87")).unwrap_err();
        assert!(e.contains("no action \"R11.87\"") && e.contains("R11.875"), "{engine}: {e}");
        assert!(!asked("R11.5", json!(1)).unwrap_err().contains("11.875"), "{engine}: not a rounding");
        asked("R11.875", json!(1)).unwrap();
    }
}

/// A hand typed in blinds (0.5 / 1, ante 0.125) and in chips (2,500 / 5,000, ante 625) is one hand: before the flop, 2-way and 3-way, the same decisions and,
/// scaled, the same EVs. What bets are rounded to is given in both: left out, it is a whole chip, or a hundredth in a small 2-way pot.
#[test]
fn blinds_and_chips_are_one_hand() {
    const BB: f64 = 5000.0;
    let chip_ev = json!({"model": "chip_ev"});
    // Before the flop.
    let nash = |x: f64| call("nash", &json!({"stacks": [40.125 * x, 22.5 * x, 15.625 * x], "big_blind": x, "small_blind": 0.5 * x, "ante": 0.125 * x, "ante_type": "regular", "equity": chip_ev, "iterations": 60, "threads": 1}));
    let (a, b) = (nash(1.0), nash(BB));
    let labels = |v: &Value| v["nodes"].as_array().unwrap().iter().map(|n| n["actions"].as_array().unwrap().len()).collect::<Vec<_>>();
    assert_eq!(labels(&a), labels(&b));
    assert!(!labels(&a).is_empty());
    let evs = |v: &Value| floats(&v["equity"]["ev"]).into_iter().chain(floats(&v["evs"])).chain(floats(&v["ev"])).collect::<Vec<_>>();
    assert!(!evs(&a).is_empty(), "{a}");
    assert!(evs(&a).iter().zip(evs(&b)).all(|(x, y)| (x - y / BB).abs() < 1e-3), "{:?} {:?}", evs(&a), evs(&b));
    // 2-way.
    let two = |x: f64| call("postflop_solve", &json!({"board": "Kh7d2c5s9h", "pot": 6.375 * x, "ante": 0, "stack": 37.125 * x, "oop_range": "AA,QQ,T8s", "ip_range": "KK,AK,JTs", "chip_unit": 0.05 * x,
        "bets": {"river": {"bet": "33,75,a", "raise": "50,a"}}, "cap": 3, "allin_threshold": 0.1, "max_iterations": 1500, "accuracy": 0, "settle": false, "threads": 1}));
    let (a, b) = (two(1.0), two(BB));
    let bets = |v: &Value, x: f64| v["root"]["actions"].as_array().unwrap().iter().filter_map(|a| a["amount"].as_f64()).map(|t| (t / x * 1e6).round()).collect::<Vec<_>>();
    assert_eq!(bets(&a, 1.0), bets(&b, BB));
    assert_eq!(bets(&a, 1.0)[..2], [2.1e6, 4.8e6], "33 % and 75 % of 6.375, in steps of 0.05");
    for p in ["oop", "ip"] {
        let ev = |v: &Value| v["game_value"][p].as_f64().unwrap();
        assert!((ev(&a) - ev(&b) / BB).abs() < 1e-3, "{p}: {} {}", ev(&a), ev(&b));
    }
    // The hand in chips is saved, opened and nodelocked by the names of its bets, which are over the 65,535 chips Pio's own files hold.
    let d = TempDir::new("chips");
    let file = d.join("chips.theta").to_string_lossy().into_owned();
    call("postflop_save", &json!({"handle": b["handle"], "save": file}));
    let open = call("postflop_load", &json!({"file": file}));
    assert_eq!(bets(&open, BB), bets(&b, BB));
    assert_eq!(*bets(&open, BB).last().unwrap(), 37.125e6);
    let jam = format!("r:0:b{}", 37.125 * BB);
    let node = call("postflop_node", &json!({"handle": open["handle"], "line": jam}));
    assert_eq!(node["actions"].as_array().unwrap().len(), 2, "{node}");
    call("postflop_lock", &json!({"handle": open["handle"], "line": jam, "strategy": {"all": [0, 1]}, "max_iterations": 0}));
    // 3-way.
    let (a, b) = (call("postflop_solve_multiway", &three_way(1.0, chip_ev.clone())), call("postflop_solve_multiway", &three_way(BB, chip_ev.clone())));
    let totals = |v: &Value, x: f64| v["nodes"][0]["actions"].as_array().unwrap().iter().filter_map(|t| t.as_str().unwrap().strip_prefix('b')).map(|t| (t.parse::<f64>().unwrap() / x * 1e6).round()).collect::<Vec<_>>();
    assert_eq!(totals(&a, 1.0), totals(&b, BB));
    for (p, q) in a["players"].as_array().unwrap().iter().zip(b["players"].as_array().unwrap()) {
        assert!((p["ev"].as_f64().unwrap() - q["ev"].as_f64().unwrap() / BB).abs() < 1e-3, "{} {}", p["ev"], q["ev"]);
    }
}

/// 3-way with a step that has no end in decimals (a chip at a big blind of 3, typed in blinds): the tree of the same hand in chips, a bet of a blind named so
/// and allowed beside a smallest bet of one; saved, opened and nodelocked by that name.
#[test]
fn a_three_way_step_of_a_third() {
    let spot = |x: f64| json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 4.0 * x, "ante": 0, "round_to": x / 3.0, "cap": 2, "bunching": "none",
        "players": [{"name": "SB", "stack": 10.0 * x, "range": "KK,QQ,A5s"}, {"name": "BB", "stack": 7.0 * x, "range": "AK,77,65s"}, {"name": "CO", "stack": 9.0 * x, "range": "TT,AQ,JTs"}],
        "caps": {"min_bet": x}, "bets": {"bet": [11, 71], "raise": [61], "allin": true}, "iterations": 40, "device": "cpu", "threads": 1, "hand_evs": true,
    });
    let (a, b) = (call("postflop_solve_multiway", &spot(1.0)), call("postflop_solve_multiway", &spot(3.0)));
    assert_eq!(a.get("warnings"), None, "{}", a["warnings"]);
    let bets = |v: &Value| v["nodes"][0]["actions"].as_array().unwrap().iter().filter_map(|t| t.as_str().unwrap().strip_prefix('b').map(String::from)).collect::<Vec<_>>();
    assert_eq!((bets(&a), bets(&b)), (["1", "3", "9"].map(String::from).to_vec(), ["3", "9", "27"].map(String::from).to_vec()));
    let evs = |v: &Value| v["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).collect::<Vec<_>>();
    assert!(evs(&a).iter().zip(evs(&b)).all(|(x, y)| (x - y / 3.0).abs() < 1e-4), "{:?} {:?}", evs(&a), evs(&b));
    let d = TempDir::new("third");
    let file = d.join("third.theta").to_string_lossy().into_owned();
    let mut kept = spot(1.0);
    kept["save"] = json!(file);
    call("postflop_solve_multiway", &kept);
    let open = call("postflop_load_multiway", &json!({"file": file, "lines": ["b1"]}));
    assert!(open["nodes"].as_array().unwrap().iter().any(|n| n["path"] == "b1"), "{}", open["nodes"][0]);
    let mut locked = spot(1.0);
    locked["locks"] = json!([{"line": "b1", "player": "BB", "strategy": {"c": "AK,77,65s"}}]);
    call("postflop_solve_multiway", &locked);
}

/// A river under prizes and a bounty for 12 blinds, `stack` behind, at a table with the two players' stacks `both`.
fn prizes_and_a_bounty(stack: f64, both: [f64; 2], bb: f64) -> Value {
    json!({
        "board": "Qh 9c 5d 2s 7h", "pot": 12.0 * bb, "stack": stack, "oop_range": "AA,KQs,JTs,55", "ip_range": "QQ,AQs,KJs",
        "bets": {"river": {"bet": "50", "raise": "a"}}, "chip_unit": 0.01 * bb, "small_blind": 0.5 * bb, "big_blind": bb,
        "equity": {"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 20}},
        "table": {"stacks": both, "other_stacks": [25.0 * bb]},
        "max_iterations": 200, "check_every": 200, "device": "cpu", "threads": 1, "bunching": "none",
    })
}

/// An effective stack with no end in decimals is its player's whole stack, whichever way the table's count rounds it (43/3 down, 50/3 up) and however
/// coarse that count is: all-in he is out, and his bounty is paid. The same as with the stack typed in millionths.
#[test]
fn a_third_of_a_blind_is_all_in_under_prizes() {
    for bb in [1.0, 1e8] {
        for stack in [43.0 / 3.0, 50.0_f64 / 3.0] {
            let values = |stack: f64| {
                let long = 30.0 * bb;
                [[stack, long], [long, stack], [stack, stack]].map(|both| floats(&call("postflop_solve", &prizes_and_a_bounty(stack, both, bb))["game_value"]))
            };
            let typed = (stack * 1e6).round() / 1e6;
            for (a, b) in values(stack * bb).iter().flatten().zip(values(typed * bb).iter().flatten()) {
                assert!((a - b).abs() < 1e-4, "{stack} x {bb}: {a}, typed in millionths {b}");
            }
        }
    }
}

/// Both players have more behind than can go in: nobody can be knocked out, which the stacks of the table deny. The answer says so.
#[test]
fn a_stack_shorter_than_both_players_is_told() {
    let told = |both: [f64; 2]| {
        let answer = call("postflop_solve", &prizes_and_a_bounty(34.0, both, 1.0));
        answer["warnings"].as_array().into_iter().flatten().any(|w| w.as_str().unwrap().contains("nobody can be knocked out"))
    };
    assert!(told([50.0, 60.0]));
    assert!(!told([34.0, 60.0]) && !told([60.0, 34.0]) && !told([34.0, 34.0]));
}
