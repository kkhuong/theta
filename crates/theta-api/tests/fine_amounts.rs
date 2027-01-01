//! Amounts finer than a hundredth of a chip (`results/fine_amounts_2026-12-24`): a hand given with big blind 1 and ante
//! 0.125 is the hand with 100 and 12.5, to the bit, in every operation that takes it; and what no count of the chips holds is
//! refused or said. The reference is always the same call in larger chips.
//! `THETA_FUZZ_SEEDS` for more random hands.

use serde_json::{json, Map, Value};
use theta_preflop::grain::Grain;
use theta_runtime::tempdir::TempDir;

/// The keys of a call whose numbers are chips.
const CHIPS: [&str; 24] = [
    "stacks", "big_blind", "small_blind", "ante", "splash", "other_stacks", "target", "cap", "max_bet", "max_bet_total", "bet_increment",
    "min_bet", "postflop_max_bet", "postflop_max_bet_total", "postflop_bet_increment", "postflop_min_bet", "pot", "stack", "invested",
    "round_to", "others", "table_stacks", "chip_unit", "total_chips",
];

/// `x` times ten to the `places`, as its decimal text says (40.1 is 4010, not 4010.0000000000005).
fn shift(x: f64, places: i32) -> f64 {
    format!("{x}e{places}").parse().unwrap()
}

/// `"[R2.25, C1.25]"` with every amount shifted.
fn shift_line(text: &str, places: i32) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(|c: char| !c.is_ascii_digit() && c != '.').map_or(rest.len(), |e| at + e);
        out.push_str(&shift(rest[at..end].parse().unwrap(), places).to_string());
        rest = &rest[end..];
    }
    out + rest
}

fn numbers(v: &Value, places: i32) -> Value {
    match v {
        Value::Number(x) => json!(shift(x.as_f64().unwrap(), places)),
        Value::Array(list) => list.iter().map(|x| numbers(x, places)).collect(),
        other => other.clone(),
    }
}

/// The call with every amount of chips shifted.
fn larger(args: &Value, places: i32) -> Value {
    match args {
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| {
                let new = match v {
                    // `cap` is a count in a postflop tree, `ante` an object nowhere.
                    Value::Number(_) | Value::Array(_) if CHIPS.contains(&k.as_str()) && !(k == "cap" && !m.contains_key("fraction")) => numbers(v, places),
                    Value::String(s) if k == "start" || k == "action" => json!(shift_line(s, places)),
                    _ => larger(v, places),
                };
                (k.clone(), new)
            })
            .collect::<Map<_, _>>()
            .into(),
        Value::Array(list) => list.iter().map(|v| larger(v, places)).collect(),
        other => other.clone(),
    }
}

/// What an answer says in chips.
const ANSWER_LINES: [&str; 7] = ["at", "path", "action", "start", "export_path", "root", "node"];

/// Differences between an answer and that of the same call in chips `10^places` times larger. `chips`: the values are chips
/// (chip EV) and must be the larger ones divided, to the bit; else they are the same numbers.
fn differences(small: &Value, large: &Value, places: i32, chips: bool, at: &str, out: &mut Vec<String>) {
    const VALUES: [&str; 9] = ["ev", "start_equity", "exploitability", "equity", "ev_vs_best", "ev_sum", "edge", "eqpre", "eqpost"];
    // (Two solves have two ids.)
    const SKIP: [&str; 13] = ["solve_id", "note", "steps", "memory", "seconds", "saved", "settings", "run", "elapsed_ms", "warnings", "build_seconds", "cpu_seconds", "ms"];
    let over = 10f64.powi(places);
    match (small, large) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, x) in a {
                if SKIP.contains(&k.as_str()) {
                    continue;
                }
                let Some(y) = b.get(k) else {
                    out.push(format!("{at}.{k}: only in the small answer"));
                    continue;
                };
                let here = format!("{at}.{k}");
                match (x, y) {
                    _ if k == "quality" => of_quality(x, y, if chips { over } else { 1.0 }, &here, out),
                    (Value::String(x), Value::String(y)) if ANSWER_LINES.contains(&k.as_str()) => {
                        if shift_line(x, places) != *y {
                            out.push(format!("{here}: {x} and {y}"));
                        }
                    }
                    _ if ["stacks", "big_blind", "small_blind", "ante", "other_stacks", "total_chips", "chips", "amount", "pot"].contains(&k.as_str()) => differences(&numbers(x, places), &numbers(y, 0), places, chips, &here, out),
                    _ if chips && VALUES.contains(&k.as_str()) => divided(x, y, over, &here, out),
                    _ => differences(x, y, places, chips, &here, out),
                }
            }
            out.extend(b.keys().filter(|k| !a.contains_key(*k) && !SKIP.contains(&k.as_str())).map(|k| format!("{at}.{k}: only in the large answer")));
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).enumerate().for_each(|(i, (x, y))| differences(x, y, places, chips, &format!("{at}[{i}]"), out));
        }
        (x, y) if x == y => {}
        (x, y) => out.push(format!("{at}: {x} and {y}")),
    }
}

/// How good the answers are: the same verdict, from gains that are shares of the pot, so that a division more or less may round them.
fn of_quality(small: &Value, large: &Value, over: f64, at: &str, out: &mut Vec<String>) {
    let near = |path: &str, over: f64| match (small.pointer(path).and_then(Value::as_f64), large.pointer(path).and_then(Value::as_f64)) {
        (Some(x), Some(y)) => (x - y / over).abs() <= 1e-9 * x.abs().max(1e-3),
        (x, y) => x == y,
    };
    if small["verdict"] != large["verdict"] || !near("/gain/pct", 1.0) || !near("/about_equal_ev", over) {
        out.push(format!("{at}: {small} and {large}"));
    }
}

/// `x` is `y` divided, to the bit.
fn divided(x: &Value, y: &Value, over: f64, at: &str, out: &mut Vec<String>) {
    match (x, y) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).enumerate().for_each(|(i, (x, y))| divided(x, y, over, &format!("{at}[{i}]"), out)),
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap() / over);
            if a.to_bits() != b.to_bits() {
                out.push(format!("{at}: {a} and {b}"));
            }
        }
        _ if x == y => {}
        _ => out.push(format!("{at}: {x} and {y}")),
    }
}

fn call(op: &str, args: &Value) -> Result<Value, String> {
    std::env::set_var("THETA_COMPAT", "fixed");
    let mut args = args.clone();
    if op == "nash" {
        args["cache"] = json!(false);
    }
    theta_api::call(op, &args).map(|o| o.json)
}

fn with(mut a: Value, b: Value) -> Value {
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

/// Solves `args` and the same hand in larger chips; panics with the differences.
fn same_hand(args: &Value, places: i32) -> Value {
    let (small, large) = (call("nash", args), call("nash", &larger(args, places)));
    let (small, large) = match (small, large) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(a), Err(b)) => {
            let expected = |e: &str| e.contains("decision") || e.contains("is not supported");
            assert!(expected(&a) && expected(&b), "{a}\n{b}\n{args}");
            return Value::Null;
        }
        (a, b) => panic!("{args}\nsmall: {:?}\nlarge: {:?}", a.err(), b.err()),
    };
    let model = args["equity"]["model"].as_str().unwrap_or("chip_ev");
    let mut out = Vec::new();
    differences(&small, &large, places, model == "chip_ev", "", &mut out);
    assert!(out.is_empty(), "{args}\n{}", out.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
    assert!(small["warnings"].is_null() || !small["warnings"].to_string().contains("amount_rounded"), "{}", small["warnings"]);
    small
}

fn models(n: usize) -> Vec<(&'static str, Value)> {
    let pko: Vec<f64> = (0..n).map(|k| 2.5 * (k % 4) as f64).collect();
    let icm = |bounty: Value| json!({"model": "icm", "payouts": [50, 30, 20], "bounty": bounty});
    vec![
        ("chip EV", json!({"model": "chip_ev"})),
        ("rake", json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 1.125}})),
        ("ICM", icm(Value::Null)),
        ("knockout", icm(json!({"type": "knockout", "amount": 7.5}))),
        ("progressive", icm(json!({"type": "progressive", "bounties": pko}))),
        ("tournament ICM", json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [40.1, 7.0625, 12.3]})),
        ("satellite", json!({"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40]})),
        ("milestone", json!({"model": "satellite", "seats": 1, "seat_value": 100, "extra": [40], "milestone": {"target": 60.125}})),
        ("FGS", json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "next_level": {"at_depth": 1, "big_blind": 1.25, "small_blind": 0.625, "ante": 0.15625}})),
    ]
}

/// Stacks in big blinds, uneven, some needing three and four decimals.
fn stacks(n: usize) -> Vec<f64> {
    [40.125, 10.0, 7.3125, 22.5, 15.625, 3.0, 11.0625, 9.125, 30.0][..n].to_vec()
}

const ANTES: [&str; 3] = ["regular", "bb_blind_first", "bb_ante_first"];

fn hand(n: usize, ante_type: &str, equity: Value) -> Value {
    // A big-blind ante of 1.125bb needs the finer count as 0.125bb from everyone does.
    let ante = if ante_type == "regular" { 0.125 } else { 1.125 };
    json!({"stacks": stacks(n), "big_blind": 1, "small_blind": 0.5, "ante": ante, "ante_type": ante_type, "equity": equity, "full": true})
}

/// 2 to 9 players, every model, an ante of 0.125bb from everyone and one of 1.125bb from the big blind in both orders.
#[test]
fn the_enumerated_engine_plays_the_same_hand() {
    for n in 2..=9 {
        for (m, (_, equity)) in models(n).into_iter().enumerate() {
            let fgs = equity["model"] == "fgs";
            for (t, ante) in ANTES.iter().enumerate() {
                // Every pair of the three (players, model, ante) once; all of them up to four players.
                if (n > 4 && (n + m + t) % 3 != 0) || (fgs && n > 6) {
                    continue;
                }
                same_hand(&with(hand(n, ante, equity.clone()), json!({"iterations": 6, "max_active": if n <= 3 { 3 } else { 2 }})), 2);
            }
        }
    }
}

#[test]
fn the_monte_carlo_engine_plays_the_same_hand() {
    let tree = json!({"type": "general", "sizes_open_others": "2.125bb", "sizes_open_bu": "2.125bb, 2.5bb + 1bb", "max_bet": 12.125});
    for n in 2..=9 {
        for (m, (_, equity)) in models(n).into_iter().enumerate() {
            let fgs = equity["model"] == "fgs";
            for (t, ante) in ANTES.iter().enumerate() {
                if (n > 3 && (n + m + t) % 3 != 0) || (fgs && n > 5) {
                    continue;
                }
                let mc = json!({"engine": "monte_carlo", "iterations": 300, "threads": 1, "seed": 7, "max_active": 2, "detail": ["evs"]});
                let mut args = with(hand(n, ante, equity.clone()), mc);
                if n <= 5 {
                    args["tree"] = tree.clone();
                }
                same_hand(&args, 2);
            }
        }
    }
}

/// Any one amount is enough: with everything else in hundredths, the hand is counted finer for it.
#[test]
fn every_amount_counts() {
    let base = json!({"stacks": [20, 15, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 200, "threads": 1, "full": true});
    let general = |k: &str, v: Value| json!({"tree": with(json!({"type": "general"}), json!({k: v}))});
    let fgs = |k: &str| json!({"ante_type": "regular", "equity": {"model": "fgs", "payouts": [50, 30], "next_level": with(json!({"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 0.25}), json!({k: 1.625}))}});
    let cases = [
        json!({"stacks": [20.125, 15, 12]}),
        json!({"big_blind": 1.125}),
        json!({"small_blind": 0.375}),
        json!({"ante": 0.125, "ante_type": "regular"}),
        json!({"splash": 1.125}),
        json!({"straddle": "single", "big_blind": 1.125}),
        json!({"equity": {"model": "chip_ev", "rake": {"fraction": 0.1, "cap": 0.375}}}),
        general("sizes_open_bu", json!("2.125bb")),
        general("sizes_3bet_ip", json!("7.125bb")),
        general("seat_sizes", json!([{"seat": 0, "open": "2.375bb"}])),
        general("max_bet", json!(4.125)),
        general("max_bet_total", json!(9.125)),
        general("bet_increment", json!(0.125)),
        general("min_bet", json!(1.125)),
        json!({"tree": {"type": "simple", "preflop_sizes": ["2.125bb", "all-in"], "allowed_flats_per_raise": [1, 1]}}),
        fgs("big_blind"),
        fgs("ante"),
        json!({"tree": {"type": "general"}, "add_branch": {"node": "[]", "action": "R2.875"}}),
    ];
    let mut failed = Vec::new();
    for change in cases {
        let args = with(base.clone(), change.clone());
        if let Err(e) = std::panic::catch_unwind(|| same_hand(&args, 2)) {
            let text = e.downcast_ref::<String>().cloned().unwrap_or_default();
            failed.push(format!("{change}\n{}", text.chars().take(700).collect::<String>()));
        }
    }
    assert!(failed.is_empty(), "{} amounts:\n{}", failed.len(), failed.join("\n\n"));
}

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

/// Every number of the amounts of a call.
fn amounts(args: &Value, out: &mut Vec<f64>) {
    match args {
        Value::Object(m) => {
            for (k, v) in m {
                // Kept as numbers, never in units: they do not say how finely the hand is counted.
                if k == "other_stacks" || k == "target" {
                    continue;
                }
                if CHIPS.contains(&k.as_str()) {
                    out.extend(v.as_f64().into_iter().chain(v.as_array().into_iter().flatten().filter_map(Value::as_f64)));
                } else {
                    amounts(v, out);
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|v| amounts(v, out)),
        _ => {}
    }
}

/// Random hands given with a random big blind: the answer is that of the same hand in chips large enough for hundredths.
#[test]
fn random_hands_in_random_chips() {
    let seeds = std::env::var("THETA_FUZZ_SEEDS").ok().and_then(|x| x.parse().ok()).unwrap_or(120u64);
    let (mut finer, mut ran) = ([0usize; 3], 0);
    for seed in 0..seeds {
        let d = &mut Dice(seed ^ 0xf17e);
        let n = 2 + d.below(5);
        let bb = d.pick(&[1.0, 0.25, 0.02, 1.5, 100.0, 0.375, 40.0, 25.0, 0.0125]);
        // To six decimals: what the finest count holds.
        let chips = |x: f64| (x * bb * 1e6).round() / 1e6;
        let depth = [0.3, 1.0, 1.0625, 2.5, 7.99, 10.0, 20.03125, 50.0, 200.0];
        let equity = d.pick(&models(n)).1;
        let scaled = |v: &Value| chips(v.as_f64().unwrap());
        let mut equity = equity;
        if let Some(t) = equity.pointer_mut("/milestone/target") {
            *t = json!(scaled(t));
        }
        if let Some(c) = equity.pointer_mut("/rake/cap") {
            *c = json!(scaled(c));
        }
        if let Some(l) = equity.get_mut("other_stacks").and_then(Value::as_array_mut) {
            l.iter_mut().for_each(|s| *s = json!(scaled(s)));
        }
        for k in ["big_blind", "small_blind", "ante"] {
            if let Some(x) = equity.pointer_mut(&format!("/next_level/{k}")) {
                *x = json!(scaled(x));
            }
        }
        let mut args = json!({
            "stacks": (0..n).map(|_| chips(d.pick(&depth))).collect::<Vec<_>>(),
            "big_blind": bb, "small_blind": chips(d.pick(&[0.5, 0.4, 1.0])), "ante": chips(d.pick(&[0.0, 0.125, 0.1, 1.0])),
            "ante_type": d.pick(&ANTES), "splash": chips(d.pick(&[0.0, 0.0, 2.5])), "equity": equity, "full": true,
            "iterations": 4, "max_active": 2, "moving_button": d.below(4) == 0, "skip_sb": n > 2 && d.below(5) == 0,
        });
        if d.below(2) == 0 {
            args = with(args, json!({"engine": "monte_carlo", "iterations": 150, "threads": 1, "seed": 3}));
        }
        let mut all = Vec::new();
        amounts(&args, &mut all);
        // The chips in which hundredths are what the hand is counted in.
        let grain = Grain::for_hand(&all, Some(bb));
        let finer_by = Grain::ALL.iter().position(|g| *g == grain).unwrap();
        finer[finer_by] += 1;
        ran += usize::from(!same_hand(&args, 2 * finer_by as i32).is_null());
    }
    assert!(ran * 2 > seeds as usize && finer.iter().all(|&k| k * 12 > seeds as usize), "{ran} hands, by grain {finer:?}");
}

/// Saved, read back whole and lazily, opened for one node, exported, and set up again: always the caller's chips.
#[test]
fn a_saved_hand_keeps_the_callers_chips() {
    let dir = TempDir::new("fine-amounts");
    for (model, equity) in models(4) {
        // HRC's format reads its own way; what is in it does not depend on the model.
        for ext in if model == "chip EV" { &["theta", "hrcz"][..] } else { &["theta"] } {
            let file = |name: &str| dir.join(format!("{}-{name}.{ext}", model.replace(' ', "-"))).to_string_lossy().into_owned();
            let (small, large) = (file("small"), file("large"));
            let args = with(
                hand(4, "regular", equity.clone()),
                json!({"engine": "monte_carlo", "iterations": 300, "threads": 1, "max_active": 3, "tree": {"type": "general", "sizes_open_others": "2.125bb"}}),
            );
            let solved = call("nash", &with(args.clone(), json!({"save": small}))).unwrap();
            call("nash", &with(larger(&args, 2), json!({"save": large}))).unwrap();
            let chips = equity["model"] == "chip_ev";
            let same = |op: &str, extra: Value| {
                let (mut a, mut b) = (call(op, &with(json!({"path": small}), extra.clone())).unwrap(), call(op, &with(json!({"path": large}), larger(&extra, 2))).unwrap());
                // (Each solve's own id; the machine at the moment each was solved; and the average stack, a division with its own last digit: the total is compared.)
                for m in [&mut a, &mut b].into_iter().filter_map(|v| v["file_info"].as_object_mut()) {
                    m.remove("solve_id");
                    m.remove("solved_with");
                    m.get_mut("tournament").and_then(Value::as_object_mut).map(|t| t.remove("average_stack_chips"));
                }
                let mut out = Vec::new();
                differences(&a, &b, 2, chips, op, &mut out);
                assert!(out.is_empty(), "{model}, {op} {extra}\n{}", out.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
                a
            };
            // EQ and EQR take seconds.
            let detail = if chips && *ext == "theta" { json!(["evs", "reach", "eq"]) } else { json!(["evs", "reach"]) };
            let loaded = same("load", json!({"full": true, "detail": detail}));
            assert_eq!(loaded["nodes"][0]["actions"][1]["action"], "R2.125");
            for (a, b) in loaded["start_equity"].as_array().unwrap().iter().zip(solved["start_equity"].as_array().unwrap()) {
                assert_eq!(a, b, "{model}");
            }
            same("load", json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 1}}));
            same("load", json!({"display": "base"}));
            // Goes on from the file as the larger hand does.
            same("load", json!({"iterations": 200, "threads": 1}));
            if !chips {
                same("bubble_factors", json!({}));
            }
        }
    }
}

/// `hand_config` (a hand's settings to and from arguments) and `tree_preview`.
#[test]
fn settings_and_previews_are_in_the_callers_chips() {
    for (model, equity) in models(4) {
        let nash = with(
            json!({"stacks": stacks(4), "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular", "splash": 0.375, "equity": equity}),
            json!({"engine": "monte_carlo", "tree": {"type": "general", "sizes_open_others": "2.125bb", "max_bet": 12.125}}),
        );
        let settings = call("hand_config", &json!({"nash": nash})).unwrap()["settings"].clone();
        let back = call("hand_config", &json!({"settings": settings})).unwrap()["nash"].clone();
        for key in ["stacks", "big_blind", "small_blind", "ante", "splash"] {
            let floats = |v: &Value| numbers(v, 0);
            assert_eq!(floats(&back[key]), floats(&nash[key]), "{model} {key}");
        }
        assert_eq!(back["tree"]["max_bet"], 12.125, "{model}");
        for path in ["/other_stacks", "/milestone/target", "/rake/cap", "/next_level/ante", "/next_level/big_blind"] {
            if let Some(x) = nash["equity"].pointer(path) {
                assert_eq!(back["equity"].pointer(path), Some(x), "{model} {path}");
            }
        }
        let preview = |nash: &Value| call("tree_preview", &json!({"nash": nash, "lines": true})).unwrap();
        let (a, b) = (preview(&nash), preview(&larger(&nash, 2)));
        let mut out = Vec::new();
        for (x, y) in a["decisions"].as_array().unwrap().iter().zip(b["decisions"].as_array().unwrap()) {
            differences(x, y, 2, false, "decision", &mut out);
        }
        divided(&a["big_blind"], &b["big_blind"], 100.0, "big_blind", &mut out);
        if equity_is_chips(&nash) {
            divided(&a["start_equity"], &b["start_equity"], 100.0, "start_equity", &mut out);
        }
        assert!(out.is_empty(), "{model}: {}", out.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
    }
}

fn equity_is_chips(nash: &Value) -> bool {
    nash["equity"]["model"] == "chip_ev"
}

/// The payout operations: stacks that hundredths do not hold.
#[test]
fn bubble_factors_and_field_stacks() {
    let equity = json!({"model": "icm", "payouts": [50, 30, 20]});
    let args = json!({"stacks": [0.0125, 0.0375, 0.0625], "equity": equity});
    assert_eq!(call("bubble_factors", &args).unwrap(), call("bubble_factors", &larger(&args, 2)).unwrap());
    let csv = |a: &Value| call("bubble_export", &with(a.clone(), json!({"format": "json", "big_blind": a["stacks"][0], "small_blind": a["stacks"][0]}))).unwrap()["stacks_bb"].clone();
    assert_eq!(csv(&args), json!([1.0, 3.0, 5.0]));

    let field = json!({"stacks": [10.0625, 30.125, 20.0], "players": 30, "total_chips": 700.125, "shape": 0.5});
    let (a, b) = (call("mtt_stacks", &field).unwrap(), call("mtt_stacks", &larger(&field, 2)).unwrap());
    let mut out = Vec::new();
    divided(&a["other_stacks"], &b["other_stacks"], 100.0, "other_stacks", &mut out);
    divided(&a["settings"]["total_chips"], &b["settings"]["total_chips"], 100.0, "total_chips", &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
    assert_eq!(a["settings"]["total_chips"], 700.125);
}

/// What no count holds: said; what would vanish: refused.
#[test]
fn the_finest_amount_and_the_largest() {
    let solve = |x: Value| call("nash", &with(json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 2}), x));
    let warning = |x: Value| solve(x).unwrap()["warnings"].clone();
    for exact in [json!({}), json!({"ante": 0.125, "ante_type": "regular"}), json!({"ante": 0.123456, "ante_type": "regular"}), json!({"stacks": [40.125, 15.43125]}), json!({"ante": 0.1 + 0.2, "ante_type": "regular"})] {
        assert_eq!(warning(exact.clone()), Value::Null, "{exact}");
    }
    let third = warning(json!({"ante": 1.0 / 3.0, "ante_type": "regular"}));
    assert_eq!(third[0]["code"], "amount_rounded");
    assert!(third[0]["message"].as_str().unwrap().contains("played as 0.333333"), "{third}");
    let nash = json!({"nash": {"stacks": [10, 10], "big_blind": 1, "small_blind": 1.0 / 3.0, "ante": 0}});
    for op in ["tree_preview", "hand_config"] {
        assert_eq!(call(op, &nash).unwrap()["warnings"][0]["code"], "amount_rounded", "{op}");
    }
    // A stack so large that only hundredths are left: the ante is rounded and said, or refused when nothing is left of it.
    let rich = |ante: f64| solve(json!({"stacks": [2e10, 2e10], "ante": ante, "ante_type": "regular"}));
    assert!(rich(0.125).unwrap()["warnings"][0]["message"].as_str().unwrap().contains("played as 0.13"));
    assert!(rich(0.004).unwrap_err().contains("ante: 0.004 is less than 0.01 of a chip"));
    assert!(solve(json!({"ante": 1e-7, "ante_type": "regular"})).unwrap_err().contains("less than 0.000001 of a chip"));
    assert!(solve(json!({"stacks": [1e13, 10]})).unwrap_err().contains("too many"));
    // The largest stack that is still counted finer.
    same_hand(&json!({"stacks": [9e9, 9e9], "big_blind": 1e8, "small_blind": 5e7, "ante": 0.125, "ante_type": "regular", "iterations": 2, "full": true}), 2);
}

/// A saved hand is counted as it is: a size between two steps is refused with the nearest one.
#[test]
fn a_new_size_must_fit_the_saved_hand() {
    let dir = TempDir::new("fine-branch");
    let file = dir.join("hand.theta").to_string_lossy().into_owned();
    call("nash", &json!({"stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 100, "threads": 1, "tree": {"type": "general"}, "parts_of_a_chip": 100, "save": file})).unwrap();
    let add = |size: &str| call("load", &json!({"path": file, "add_branch": {"node": "[]", "action": size}}));
    assert!(add("R2.875").unwrap_err().contains("the nearest is 2.88"));
    assert!(add("R2.88").is_ok());
}

/// The solve cache: an answer to the rounded hand is under another key than the exact hand's, whose own is found again.
#[test]
fn the_cache_tells_exact_answers_from_rounded_ones() {
    use theta_api::cache::Cache;
    std::env::set_var("THETA_COMPAT", "fixed");
    let dir = TempDir::new("fine-cache");
    let cache = Cache { dir: dir.path().to_path_buf(), limit_bytes: 1 << 24, version: "1".into(), build: "b".into() };
    let args = |ante: f64| json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": ante, "ante_type": "regular", "iterations": 5});
    let solve = |a: &Value| theta_api::call_uncached("nash", a);
    let in_chips = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 13, "ante_type": "regular", "iterations": 5});
    let finer = |name: &str, args: &Value| cache.grain_of(name, args) != Grain::ONE;
    assert!(cache.grain_of("nash", &args(0.125)) == Grain::ALL[1] && cache.grain_of("nash", &in_chips) == Grain::ONE);
    assert!(finer("postflop_solve_multiway", &json!({"board": "Kh7d2c", "pot": 1.125, "players": []})));
    let icm = |stack: f64| json!({"pot": 2, "stack": stack, "equity": {"model": "icm", "payouts": [1]}});
    assert!(finer("postflop_solve", &icm(10.125)) && !finer("postflop_solve", &icm(10.0)));
    assert!(!finer("postflop_solve", &json!({"pot": 2.125, "stack": 10})), "chip EV counts in doubles");
    let report = |stack: f64| json!({"spot": icm(stack), "flops": "quick"});
    assert!(finer("postflop_report", &report(10.125)) && !finer("postflop_report", &report(10.0)));
    let first = cache.through("nash", &args(0.125), solve).unwrap().json;
    let again = cache.through("nash", &args(0.125), |_| panic!("solved again")).unwrap().json;
    assert_eq!(first["ev"], again["ev"]);
}
