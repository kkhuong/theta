//! Every answer that holds a strategy or an EV says how good it is, in one form (docs/design/answer_quality_2027-01.md). An operation added later has to be
//! put on one of the two lists here.

use serde_json::{json, Value};
use theta_api::{call, live, operations};
use theta_runtime::quality::{GainOf, Problem, Quality, Verdict};
use theta_runtime::tempdir::TempDir;

/// Operations without a strategy or an EV of a solve of ours in their answers, and why.
const WITHOUT: &[(&str, &[&str])] = &[
    (
        "cards, ranges, equities and prizes are counted, not solved",
        &[
            "range",
            "equity",
            "icm",
            "eval",
            "badugi_hand",
            "badugi_deal",
            "badugi_draw",
            "badugi_showdown",
            "filter_by_edge",
            "ev_graph",
            "bunching",
            "bubble_factors",
            "hand_categories",
            "saved_ranges",
            "structures",
            "structure",
            "mtt_stacks",
            "payout_ladder",
            "icm_bust_outs",
            "quiz_grade",
        ],
    ),
    (
        "they read, write or list",
        &[
            "convert",
            "subtree_from",
            "import_hands",
            "tracker_import",
            "file_kind",
            "spot_fingerprint",
            "postflop_save",
            "postflop_close",
            "postflop_locks",
            "postflop_report_save",
            "postflop_report_load",
            "report_queue",
            "line_stats_control",
            "rename_hand",
            "duplicate_hand",
            "library_edit",
            "library_mark",
            "model_list",
            "model_get",
            "model_save",
            "model_copy",
            "badugi_tables",
            "badugi_table_get",
            "model_delete",
            "model_from_vault",
            "practice_score",
        ],
    ),
    (
        "settings and trees, nothing solved yet",
        &[
            "hand_config",
            "add_postflop_data",
            "change_abstraction",
            "fgs_depth",
            "tree_preview",
            "sizing_notation",
            "preflop_memory",
            "reference",
            "tune",
            "play_new",
            "play_act",
            "play_state",
            "play_end",
            "play_structures",
            "badugi_play_new",
            "badugi_play_act",
            "badugi_play_draw",
            "badugi_play_next",
            "badugi_play_state",
        ],
    ),
    (
        "another program's numbers and words",
        &["gtow_range", "upi", "bubble_export"],
    ),
];

fn quality(name: &str, answer: &Value) -> Quality {
    serde_json::from_value(answer["quality"].clone())
        .unwrap_or_else(|e| panic!("{name}: {e}: {}", answer["quality"]))
}

/// Calls `name`; its answer with its quality, after what holds for every one of them.
fn asked(name: &str, args: Value) -> (Value, Quality) {
    let out = call(name, &args).unwrap_or_else(|e| panic!("{name}: {e}"));
    let q = quality(name, &out.json);
    assert!(q.text.starts_with("quality"), "{name}: {}", q.text);
    assert!(
        q.gain.is_some() || q.verdict != Verdict::Good,
        "{name}: nothing measured is not good"
    );
    (out.json, q)
}

fn spot(handle: &str, accuracy: f64, iterations: u64) -> Value {
    json!({"board": "QsJd6c3h", "oop_range": "QQ,AKs,87s,KTs,A5s", "ip_range": "AA,KJs,JJ,T9s,A4s", "pot": 20, "stack": 50, "bets": {"turn": "50", "river": "75"},
           "small_blind": 1, "big_blind": 2, "ante": 0, "accuracy": accuracy, "max_iterations": iterations, "handle": handle, "cache": false})
}

fn hand(more: Value) -> Value {
    let mut h = json!({"stacks": [1500, 1500, 1500], "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_ante_first"});
    h.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    h
}

#[test]
fn every_operation_is_on_a_list() {
    let mut shown = recorded_with_quality();
    shown.extend(CALLED_HERE.iter().map(|name| name.to_string()));
    let without: Vec<&str> = WITHOUT
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .collect();
    let missing: Vec<&str> = operations()
        .iter()
        .map(|o| o.name)
        .filter(|name| !shown.contains(*name) && !without.contains(name))
        .collect();
    assert!(missing.is_empty(), "no recorded answer and no test shows how good their answers are (theta_runtime::quality); or say why they need not: {missing:?}");
}

/// Operations whose `quality` a test of this crate calls for, where no recorded answer has one: here, and `fast_pack.rs`.
/// (`badugi_study` needs a trained table: what it says is tested in `badugi_quality.rs`.)
const CALLED_HERE: &[&str] = &[
    "postflop_river_cards",
    "postflop_ladder",
    "postflop_ladders",
    "fast_pack",
    "badugi_study",
    "badugi_solve_last_round",
    "badugi_play_review",
];

/// The operations a recorded answer (golden/expected) shows `quality` of.
fn recorded_with_quality() -> std::collections::BTreeSet<String> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/expected");
    let files = std::fs::read_dir(folder).unwrap();
    let cases = files.map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap());
    let steps = cases.flat_map(|text| {
        let case: Value = serde_json::from_str(&text).unwrap();
        case["steps"].as_array().cloned().unwrap_or_default()
    });
    steps
        .filter(|step| says_quality(&step["json"]))
        .map(|step| step["op"].as_str().unwrap().to_string())
        .collect()
}

/// Somewhere in an answer, in itself or in one of its parts.
fn says_quality(answer: &Value) -> bool {
    match answer {
        Value::Object(fields) => {
            fields
                .get("quality")
                .is_some_and(|q| q["verdict"].is_string())
                || fields.values().any(says_quality)
        }
        Value::Array(items) => items.iter().any(says_quality),
        _ => false,
    }
}

#[test]
fn an_open_spot_says_it_wherever_it_is_shown() {
    let (_, q) = asked("postflop_solve", spot("q-good", 0.2, 3000));
    assert_eq!(
        (q.verdict, q.to_do.is_none()),
        (Verdict::Good, true),
        "{q:?}"
    );
    for (name, more) in [
        ("postflop_node", json!({"line": "check"})),
        ("postflop_study", json!({"line": ""})),
        ("postflop_quiz", json!({"line": ""})),
        ("postflop_why", json!({"line": ""})),
        ("postflop_exploit", json!({"line": ""})),
        (
            "postflop_other_sizes",
            json!({"line": "check, check, 2c", "sizes": [33]}),
        ),
        ("postflop_accuracy_at", json!({"line": "check"})),
        ("postflop_solve_on", json!({"line": "check, check, 2c"})),
        ("postflop_incentives", json!({})),
        ("postflop_river_cards", json!({"line": "check, check"})),
        (
            "postflop_ladder",
            json!({"line": "check, bet 50", "leak": "overfold", "steps": [5], "max_iterations": 40}),
        ),
        ("postflop_ladders", json!({"index": 0})),
    ] {
        let mut args = more;
        args["handle"] = json!("q-good");
        asked(name, args);
    }
    // The read that is trusted is a nodelock.
    asked(
        "postflop_lock",
        json!({"handle": "q-good", "line": "", "frequency": {"action": "check", "frequency": 0.9}, "max_iterations": 40}),
    );
    asked(
        "postflop_trust",
        json!({"handle": "q-good", "sweep": [1.0], "max_iterations": 40}),
    );
    // (A flop is good at 0.05 %, a turn at 0.2 %.)
    let flop = json!({"board": "QsJd6c", "oop_range": "QQ,AKs", "ip_range": "AA,KJs", "accuracy": 0.1, "handle": "q-flop"});
    let mut args = spot("q-flop", 0.1, 3000);
    args.as_object_mut()
        .unwrap()
        .extend(flop.as_object().unwrap().clone());
    args["bets"] = json!({"flop": "50", "turn": "50", "river": "75"});
    assert_eq!(asked("postflop_solve", args).1.gain.unwrap().good_pct, 0.05);
    asked(
        "postflop_turn_cards",
        json!({"handle": "q-flop", "line": "check, check"}),
    );
}

/// A flop decision shows at once: with the whole hand's number, which is said to be that, unless the hand seldom comes there or its own is asked for.
#[test]
fn a_flop_decision_has_the_hand_s_number_until_its_own_is_asked_for() {
    // (OOP has nothing to bet with: IP is ahead with every hand.)
    let mut args = spot("q-at-once", 0.5, 400);
    args["board"] = json!("QsJd6c");
    args["oop_range"] = json!("3c3s,4c4s,5c5s");
    args["ip_range"] = json!("QhQc,JhJc,AdAs");
    args["bets"] = json!({"flop": "50", "turn": "50", "river": "75"});
    asked("postflop_solve", args);
    let at = |name: &str, line: &str| asked(name, json!({"handle": "q-at-once", "line": line}));
    let of = |q: &Quality| q.gain.unwrap().of;
    let (node, checked) = at("postflop_node", "check");
    assert_eq!(of(&checked), GainOf::Hand, "{checked:?}");
    assert!(checked.text.contains("the whole hand's"), "{checked:?}");
    for (name, line) in [
        ("postflop_accuracy_at", "check"),
        ("postflop_quiz", "check"),
        ("postflop_node", "bet 50"),
        ("postflop_node", "check, check, 2c"),
    ] {
        let (_, own) = at(name, line);
        assert_eq!(of(&own), GainOf::Decision, "{name} {line}: {own:?}");
        assert!(!own.text.contains("the whole hand's"), "{own:?}");
    }
    // Which EVs are about equal goes by the pot of the decision.
    let (after, bet) = at("postflop_node", "check, bet 50");
    let pots = |node: &Value| node["pot"].as_f64().unwrap();
    assert_eq!(of(&bet), GainOf::Hand, "{bet:?}");
    let times = bet.about_equal_ev.unwrap() / checked.about_equal_ev.unwrap();
    assert!(
        (times - pots(&after) / pots(&node)).abs() < 1e-6,
        "{times} {} {}",
        pots(&after),
        pots(&node)
    );
}

/// Stopped early: every answer about the spot says so, first in its text, and what helps.
#[test]
fn a_rough_solve_is_said_first() {
    let out = call("postflop_solve", &spot("q-rough", 0.2, 10)).unwrap();
    let q = quality("postflop_solve", &out.json);
    assert_eq!(q.verdict, Verdict::NotConverged, "{q:?}");
    assert!(
        out.text.starts_with("quality: not converged"),
        "{}",
        out.text
    );
    assert!(
        q.to_do.is_some() && q.gain.unwrap().good_pct == 0.2,
        "{q:?}"
    );
    let node = call(
        "postflop_node",
        &json!({"handle": "q-rough", "line": "check"}),
    )
    .unwrap();
    assert!(
        node.text.starts_with("quality: ")
            && quality("postflop_node", &node.json).verdict > Verdict::Good,
        "{}",
        node.text
    );
}

/// A nodelock without a solve after it: the strategies are not the spot's any more.
#[test]
fn a_stale_spot_is_never_good() {
    asked("postflop_solve", spot("q-stale", 0.2, 3000));
    asked(
        "postflop_lock",
        json!({"handle": "q-stale", "line": "", "frequency": {"action": "check", "frequency": 0.5}, "max_iterations": 0}),
    );
    let (_, q) = asked("postflop_node", json!({"handle": "q-stale", "line": ""}));
    assert!(
        q.verdict >= Verdict::NotMeasured && q.not_good.iter().any(|n| n.what == Problem::Stale),
        "{q:?}"
    );
}

/// The betting after the last draw is solved, and says what both players could still win; a review goes by strategies nobody measured.
#[test]
fn badugi_says_it() {
    let args = |iterations: u32| json!({"cards": "As2h3d4c", "iterations": iterations});
    let (json, rough) = asked("badugi_solve_last_round", args(5));
    let one = 100.0 * json["off"].as_f64().unwrap();
    assert!(
        (rough.gain.unwrap().pct - one).abs() < 1e-9 && rough.verdict > Verdict::Good,
        "{rough:?}"
    );
    let (_, more) = asked("badugi_solve_last_round", args(40));
    assert!(
        more.gain.unwrap().pct < one && more.verdict <= rough.verdict,
        "{more:?}"
    );
    let game = call("badugi_play_new", &json!({"seed": 1})).unwrap().json;
    call(
        "badugi_play_act",
        &json!({"session": game["session"], "action": "fold"}),
    )
    .unwrap();
    let (_, q) = asked("badugi_play_review", json!({"session": game["session"]}));
    assert_eq!(q.verdict, Verdict::NotMeasured, "{q:?}");
}

#[test]
fn three_players_say_it() {
    let (json, q) = asked(
        "postflop_solve_multiway",
        json!({"board": "QsJd6c3h2s", "pot": 20, "ante": 0, "iterations": 300, "target_exploitability": 0.3, "small_blind": 1, "big_blind": 2, "bets": {"bet": [50], "raise": [60]}, "cap": 2,
        "players": [{"name": "SB", "stack": 30, "range": "QQ,AKs"}, {"name": "BB", "stack": 30, "range": "JJ,98s"}, {"name": "BTN", "stack": 30, "range": "AA,KTs"}]}),
    );
    assert_eq!(q.verdict, Verdict::Good, "{q:?}");
    // A decision hardly anybody comes to is not vouched for by the hand's gain.
    let mut seldom = 0;
    for n in json["nodes"].as_array().unwrap() {
        let (here, reached) = (
            quality("a decision of three", n),
            n["reached"].as_f64().unwrap(),
        );
        assert_eq!(here.verdict == Verdict::NotMeasured, reached < 0.01, "{n}");
        seldom += usize::from(reached < 0.01);
    }
    assert!(seldom > 0);
}

/// Against a player model: only the seats that learn are held to what they could win, and how far the EVs are off nobody knows, so it is never good and no
/// two plays are about equal.
#[test]
fn against_a_player_model_nothing_is_claimed() {
    let hand = json!({"stacks": [2500, 2500], "small_blind": 50, "big_blind": 100, "ante": 0, "iterations": 300, "models": {"seats": {"SB": "maniac"}, "hero": "BB"}});
    for (name, args) in [
        ("nash", hand.clone()),
        ("preflop_trust", json!({"hand": hand, "trust": 1.0})),
    ] {
        let (_, q) = asked(name, args);
        assert_eq!(
            (q.verdict, q.about_equal_ev),
            (Verdict::NotMeasured, None),
            "{name}: {q:?}"
        );
        assert!(
            q.gain.unwrap().pct < 0.2
                && q.not_good[0].text.contains("model of SB")
                && q.to_do.is_none(),
            "{name}: {q:?}"
        );
    }
}

/// A push-or-fold review has nobody's measure behind it: its mistakes are not "too close to call".
#[test]
fn a_loss_nobody_measured_is_not_too_close() {
    let text = include_str!("data/my_hands.txt");
    let (json, _) = asked("my_hands", json!({"text": text, "postflop": false}));
    let decisions: Vec<&Value> = json["decisions"].as_array().unwrap().iter().collect();
    assert!(
        decisions
            .iter()
            .any(|d| d["loss_bb"].as_f64().unwrap_or(0.0) > 0.0),
        "{json}"
    );
    let (round, _) = asked("practice_round", json!({"review": json}));
    let items = round["items"].as_array().unwrap();
    assert!(!items.is_empty(), "{round}");
    for item in items {
        for choice in 0..item["choices"].as_array().unwrap().len() {
            let (graded, q) = asked("practice_grade", json!({"item": item, "choice": choice}));
            assert!(
                q.verdict == Verdict::NotMeasured && graded["too_close"] == json!(false),
                "{graded}"
            );
        }
    }
}

#[test]
fn a_hand_before_the_flop_says_it() {
    let (json, q) = asked("nash", hand(json!({"iterations": 300})));
    assert_eq!(q.verdict, Verdict::Good, "{q:?}");
    for n in json["nodes"].as_array().unwrap() {
        quality("nash, a decision", n);
    }
    assert_eq!(
        asked("nash", hand(json!({"iterations": 3}))).1.verdict,
        Verdict::NotConverged
    );
}

/// Few deals, then many: not converged, then good; out of the file the same, and what is played out of it says it too.
/// On one thread, so that every run deals the same hands: on several the play of so short a solve now and then still moves too much to be called settled.
#[test]
fn a_sampled_hand_says_it_and_its_file_keeps_it() {
    let dir = TempDir::new("quality");
    let path = dir.path().join("hand.theta");
    let few = asked(
        "nash",
        hand(json!({"engine": "monte_carlo", "iterations": 3000})),
    )
    .1;
    assert!(
        few.verdict > Verdict::Rough && few.to_do.is_some(),
        "{few:?}"
    );
    let (json, q) = asked(
        "nash",
        hand(json!({"engine": "monte_carlo", "iterations": 4_000_000, "threads": 1, "save": path})),
    );
    assert!(
        q.verdict <= Verdict::Rough
            && q.moved.is_some()
            && q.gain.unwrap().bound.is_some()
            && q.about_equal_ev.is_some(),
        "{q:?}"
    );
    let node = |json: &Value| {
        quality(
            "a decision",
            json["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["type"] == "decision")
                .unwrap(),
        )
    };
    for how in [
        json!({"path": path}),
        json!({"path": path, "lazy": true, "nodes": {"open": ["[]"], "depth": 0}}),
    ] {
        let (loaded, again) = asked("load", how);
        assert_eq!(
            (again.verdict, again.moved, again.gain),
            (q.verdict, q.moved.clone(), q.gain)
        );
        assert_eq!(node(&loaded), node(&json));
    }
    for (name, args) in [
        (
            "line_stats",
            json!({"path": path, "node": "", "hands": 2000}),
        ),
        ("hand_histories", json!({"path": path, "hands": 5})),
        ("json_export", json!({"path": path})),
        ("pio_export", json!({"path": path, "all": true})),
    ] {
        assert_eq!(asked(name, args).1.verdict, q.verdict, "{name}");
    }
}

/// A locked player is not asked to play better than his lock: what he could win by leaving it is no fault of the solve.
#[test]
fn a_lock_before_the_flop_is_no_fault() {
    let lock = json!({"node": "", "action": "R1500", "range": "22+, A2+, K2+, Q2+, J2+, T2+, 92+, 82+, 72+, 62+, 52+, 42+, 32"});
    let locked = |more: Value| {
        let mut h = json!({"stacks": [1500, 1500], "small_blind": 50, "big_blind": 100, "ante": 0, "locks": [lock]});
        h.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        asked("nash", h).1
    };
    assert_eq!(locked(json!({"iterations": 300})).verdict, Verdict::Good);
    assert!(
        locked(json!({"engine": "monte_carlo", "iterations": 3_000_000, "threads": 4})).verdict
            <= Verdict::Rough
    );
}

/// A hand kept open is the app's road to every preflop answer: it says what `nash` says, the study mode's `accuracy` with it.
#[test]
fn a_hand_kept_open_says_it_as_nash_does() {
    for (engine, iterations) in [("enumerated", 300), ("monte_carlo", 1_000_000)] {
        for mode in ["default", "fast"] {
            let args = hand(
                json!({"engine": engine, "iterations": iterations, "threads": 1, "mode": mode}),
            );
            let (once, _) = asked("nash", args.clone());
            let id = live::create(&args).unwrap();
            live::wait(&id).unwrap();
            let shown = live::result(&id, None).unwrap_or_else(|e| panic!("{engine}, {mode}: {e}"));
            let kept = &shown["result"];
            assert_eq!(
                quality("a hand kept open", kept).gain,
                quality("nash", &once).gain,
                "{engine}, {mode}"
            );
            assert_eq!(
                (&kept["mode"], &kept["accuracy"]["text"]),
                (&once["mode"], &once["accuracy"]["text"]),
                "{engine}, {mode}"
            );
            // (A million sampled hands are measured too briefly to prove a number.)
            let proven = quality("a hand kept open", kept).gain.is_some();
            assert!(proven || engine == "monte_carlo", "{engine}, {mode}");
            assert!(
                kept["accuracy"]["exploitability_pct"].is_number() == proven && shown["accuracy"].is_null(),
                "{engine}, {mode}: {shown}"
            );
            if engine == "monte_carlo" {
                // The warnings of a run on a branch are no answer about the hand.
                assert!(
                    live::result(&id, Some(&json!({"check_branch": ""}))).unwrap()["result"]
                        ["warnings"]
                        .is_array()
                );
            }
            live::close(&id);
        }
    }
}

/// For one prize two players play the game they play for chips: a sampled hand's gain is the same share of the pot, whatever unit its EVs are in.
#[test]
fn a_sampled_gain_is_a_share_of_the_pot_in_any_unit() {
    let pct = |equity: Value| {
        let args = json!({"stacks": [1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_ante_first",
            "engine": "monte_carlo", "iterations": 10_000, "threads": 1, "equity": equity});
        asked("nash", args).1.gain.unwrap().pct
    };
    let in_chips = pct(json!({"model": "chip_ev"}));
    let for_the_prize = pct(json!({"model": "icm", "payouts": [100]}));
    assert!(
        (in_chips - for_the_prize).abs() < 1e-9,
        "{in_chips} {for_the_prize}"
    );
    // So few deals leave some % of the pot to win; a pot in another unit than the EVs would say 100 times less or more.
    assert!((1.0..20.0).contains(&in_chips), "{in_chips}");
}

/// With play after the flop the new deals are too few to say how much a player could still win: the answer says so, where no bound proves it. That a hand is badly
/// solved they can show.
#[test]
fn a_sampled_hand_played_on_after_the_flop_says_only_what_is_proven() {
    let solved = |deals: u64| {
        let args = json!({"stacks": [1000, 1000, 1000, 1000, 1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_ante_first",
            "engine": "monte_carlo", "tree": {"type": "general", "sizes_open_bu": "2bb"}, "postflop": {"type": "basic"}, "iterations": deals, "threads": 4});
        asked("nash", args).1
    };
    let many = solved(1_000_000);
    assert_eq!((many.gain, many.about_equal_ev), (None, None), "{many:?}");
    assert!(many.verdict >= Verdict::NotMeasured, "{many:?}");
    assert!(many.moved.is_some() && many.text.contains("too few new hands"));
    assert_eq!(solved(2_000).verdict, Verdict::NotConverged);
}

/// Shown in another unit the EVs have other numbers; the gain is the same share of the pot, and what is about equal goes with the EVs.
#[test]
fn the_unit_shown_changes_no_gain() {
    for (engine, iterations) in [("enumerated", 20), ("monte_carlo", 30_000)] {
        let shown = |display: Value| {
            let args = hand(
                json!({"engine": engine, "iterations": iterations, "threads": 1, "display": display}),
            );
            let (json, q) = asked("nash", args);
            (
                json["start_equity"][0].as_f64().unwrap(),
                q.gain.unwrap().pct,
                q.about_equal_ev.unwrap(),
            )
        };
        let (stack, gain, about_equal) = shown(Value::Null);
        let (share, same_gain, about_equal_share) = shown(json!("table_equity"));
        assert!(share != stack, "another unit");
        assert!(
            (gain - same_gain).abs() < 1e-9 * gain,
            "{engine}: {gain} {same_gain}"
        );
        let factor = share / stack;
        assert!(
            (about_equal * factor - about_equal_share).abs() < 1e-9 * about_equal,
            "{engine}"
        );
    }
}

/// A decision held to a frequency: what its player could win there nobody measures, so the hand is not good, whatever the others could win.
#[test]
fn a_hand_held_to_a_frequency_is_never_good() {
    let locks = json!([{"node": 0, "targets": [-1, 0.3], "edge": [0, 0]}]);
    let args = json!({"stacks": [1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 0, "engine": "monte_carlo",
        "iterations": 3_000_000, "threads": 4, "frequency_locks": locks});
    let (_, q) = asked("nash", args);
    assert!(q.verdict >= Verdict::NotMeasured, "{q:?}");
    assert!(
        q.text.contains("locked to a frequency") && q.to_do.is_none(),
        "{}",
        q.text
    );
}

/// Played on after the flop, and settled before it: a verdict of its own, which says what is known and what is not.
#[test]
fn a_hand_can_be_good_before_the_flop_only() {
    let args = json!({"stacks": [500, 500], "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_ante_first",
        "engine": "monte_carlo", "tree": {"type": "general"}, "postflop": {"type": "basic"}, "iterations": 20_000_000, "threads": 4});
    let (_, q) = asked("nash", args);
    assert_eq!(
        (q.verdict, q.about_equal_ev, &q.to_do),
        (Verdict::GoodBeforeTheFlop, None, &None),
        "{q:?}"
    );
    assert!(q.gain.unwrap().bb.unwrap() < 0.1 && q.text.contains("before the flop"));
    // Good is not finished: the rule by which a solve stops asks for more hands.
    assert!(q.text.contains("20 million hands were dealt, and a solve that stops by itself deals at least 35 million"), "{}", q.text);
}
