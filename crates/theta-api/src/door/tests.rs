use super::*;
use serde_json::json;

fn refused(operation: &str, args: Value) -> String {
    enter(operation, &args).map(|_| ()).expect_err(&format!("{operation} takes {args}")).to_string()
}

/// Every number of every operation says what it may be and its unit: a new field is added to the table, or has its range in its schema.
#[test]
fn every_number_says_its_range_and_its_unit() {
    fn walk(schema: &Value, name: &str, at: &str, wrong: &mut Vec<String>) {
        if kinds(schema).iter().any(|k| matches!(k, Kind::Number | Kind::Integer)) {
            let bounded = ["minimum", "exclusiveMinimum", "maximum", "exclusiveMaximum"].iter().any(|b| schema.get(b).is_some());
            if !bounded && !numbers::knows(name) {
                wrong.push(format!("{at}: no range"));
            }
        }
        for (k, s) in schema["properties"].as_object().into_iter().flatten() {
            let at = format!("{at}.{k}");
            if kinds(s).iter().any(|k| matches!(k, Kind::Number | Kind::Integer)) && s.get("description").is_none() {
                wrong.push(format!("{at}: no description"));
            }
            walk(s, k, &at, wrong);
        }
        for of in [&schema["items"], &schema["additionalProperties"]].into_iter().filter(|s| s.is_object()) {
            walk(of, name, at, wrong);
        }
        for form in alternatives(schema).into_iter().flatten() {
            walk(form, name, at, wrong);
        }
    }
    let mut wrong = Vec::new();
    for op in crate::operations() {
        walk(&op.input_schema, "", op.name, &mut wrong);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The tester's calls that were taken: each is refused, with the field's name and what it takes.
#[test]
fn a_value_that_means_nothing_is_refused_with_its_name() {
    let spot = |name: &str, v: Value| {
        let mut a = json!({"board": "KcQd7h4s2c", "pot": 100, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ", "ante": 0});
        a[name] = v;
        a
    };
    assert_eq!(refused("postflop_solve", spot("accuracy", json!(-1))), "accuracy must be at least 0, not -1");
    assert!(refused("postflop_solve", spot("time_limit", json!(-1))).starts_with("time_limit must be "));
    assert_eq!(refused("postflop_solve", spot("cache", json!("false"))), "cache must be true or false, not the text \"false\"");
    assert_eq!(refused("nash", json!({"stacks": [1, 1], "big_blind": "100"})), "big_blind must be a number, not the text \"100\": write 100, without quotes");
    assert_eq!(refused("nash", json!({"stacks": [1, -1]})), "stacks.1 must be above 0, not -1");
    // Three players and more: the same words.
    let seat = |stack: f64, invested: f64| json!({"stack": stack, "range": "QQ", "invested": invested});
    let three = |more: Value| {
        let mut call = json!({"board": "KcQd7h4s2c", "pot": 12, "ante": 0, "players": [seat(20.0, 4.0), seat(20.0, 4.0), seat(20.0, 4.0)]});
        call.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call
    };
    for (more, says) in [
        (json!({"pot": -1}), "pot must be above 0"), (json!({"folded_invested": [-1]}), "folded_invested.0 must be at least 0"), (json!({"round_to": 0}), "round_to must be above 0"),
        (json!({"players": [seat(-1.0, 4.0), seat(20.0, 4.0)]}), "players.0.stack must be at least 0"), (json!({"players": [seat(20.0, -1.0), seat(20.0, 4.0)]}), "players.0.invested must be at least 0"),
        (json!({"rake": {"fraction": 1.5, "cap": 1}}), "rake.fraction must be at least 0 and at most 1"), (json!({"rake": {"fraction": 0.05, "cap": -1}}), "rake.cap must be at least 0"),
    ] {
        assert!(refused("postflop_solve_multiway", three(more)).starts_with(says), "{says}");
    }
    let capped = json!({"stacks": [1, 1], "tree": {"type": "general", "max_bet": -1}});
    assert!(refused("nash", capped).starts_with("tree.max_bet must be above 0"));
    assert_eq!(refused("nash", json!({"seed": 1.5})), "seed must be a whole number, not 1.5");
    assert!(refused("postflop_solve", spot("oop_range", json!({"gtow": {"combos": true}}))).starts_with("oop_range.gtow"));
    let satellite = |extra: Value| json!({"equity": {"model": "satellite", "seats": 1, "seat_value": 100, "extra": extra}});
    assert!(refused("nash", satellite(json!([10, 20]))).starts_with("equity.extra must fall from first place down"));
    assert!(enter("nash", &satellite(json!([20, 10]))).is_ok() && enter("nash", &satellite(json!([]))).is_ok());
    // A word nobody knows, also where nothing would have looked it up (a hand that ends before the flop).
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "iterations": 1, "abstraction": "NaN"});
    assert!(crate::call("nash", &hand).unwrap_err().contains("unknown abstraction \"NaN\""));
    // Fields that stand beside a choice of forms.
    assert_eq!(refused("play_new", json!({"stack_bb": 100, "ante": "live", "duplicate": "NaN"})), "duplicate must be true or false, not the text \"NaN\"");
    assert!(refused("nash", json!({"steps": [{"iterate": {"iterations": "NaN"}}]})).starts_with("steps.0.iterate.iterations must be "));
    for operation in ["icm", "nash", "review_hands", "postflop_solve", "bubble_factors"] {
        let with = |payouts: Value| match operation {
            "icm" => json!({"stacks": [5, 4, 3], "payouts": payouts}),
            "review_hands" => json!({"payouts": payouts}),
            _ => json!({"equity": {"model": "icm", "payouts": payouts}}),
        };
        assert!(refused(operation, with(json!([-50, 30, 20]))).contains("must be at least 0, not -50"), "{operation}");
        assert!(refused(operation, with(json!([20, 30, 50]))).contains("Payout for place 2 can't be larger than for place 1"), "{operation}");
        assert!(refused(operation, with(json!([]))).contains("must have at least 1 entry"), "{operation}");
        assert!(enter(operation, &with(json!([50, 30, 30]))).is_ok(), "{operation}");
    }
}

/// Null is a field left out, wherever it stands, and what an operation is handed back from an answer stays as it is.
#[test]
fn null_is_left_out() {
    let args = json!({"seed": null, "device": null, "equity": {"model": "chip_ev", "rake": null}, "stacks": [100, 100]});
    assert_eq!(*enter("nash", &args).unwrap(), json!({"equity": {"model": "chip_ev"}, "stacks": [100, 100]}));
    // Null is a value of its own here: the size is the one of another setting.
    let sizes = json!({"stacks": [100, 100], "tree": {"type": "general", "sizes_3bet_bb_vs_sb": null}});
    assert_eq!(*enter("nash", &sizes).unwrap(), sizes);
    let game = json!({"state": {"hand": null}});
    assert_eq!(*enter("play_act", &game).unwrap(), game);
    assert!(matches!(enter("nash", &json!({"seed": 1})).unwrap(), Cow::Borrowed(_)));
}

/// An export, and a save, ask before they write over a file; a save goes over an older save without a word, and a file with nothing in it is none.
#[test]
fn a_file_is_written_over_only_when_it_is_said() {
    let dir = theta_runtime::tempdir::TempDir::new("door-files");
    let (text, solve, empty) = (dir.file("notes.txt"), dir.file("spot.theta"), dir.file("empty.csv"));
    std::fs::write(&text, "mine").unwrap();
    std::fs::write(&solve, [&theta_save::native::MAGIC[..], b"and the rest"].concat()).unwrap();
    std::fs::write(&empty, "").unwrap();
    // Each operation's file, as the arguments name it, and whether it may be an older save.
    for (operation, place, over_a_save) in [
        ("bubble_export", "/file", false), ("hand_histories", "/output", false), ("json_export", "/output", false), ("nash", "/export/file", false), ("hand_config", "/save", false),
        ("postflop_ladders", "/file", false), ("nash", "/save", true), ("postflop_solve", "/save", true), ("postflop_solve_multiway", "/save", true), ("convert", "/output", true),
    ] {
        let (inside, name) = place[1..].split_once('/').map_or((None, &place[1..]), |(inside, name)| (Some(inside), name));
        let ask = |path: &str, overwrite: Option<bool>| {
            let mut file = json!({name: path});
            if let Some(o) = overwrite {
                file["overwrite"] = json!(o);
            }
            enter(operation, &inside.map_or(file.clone(), |inside| json!({inside: file}))).map(Cow::into_owned)
        };
        let why = ask(&text, None).unwrap_err();
        assert!(why.to_string().contains("exists already; give \"overwrite\": true"), "{operation}: {why}");
        assert!(ask(&text, Some(false)).is_err() && ask(&solve, Some(false)).is_err(), "{operation}: a no is a no, over a solve too");
        assert_eq!(why.to_string().contains("in \"export\""), inside == Some("export"), "{operation}: {why}");
        assert_eq!(ask(&solve, None).is_ok(), over_a_save, "{operation}");
        for free in [empty.clone(), dir.file("new.theta")] {
            assert!(ask(&free, None).is_ok(), "{operation}: {free}");
        }
        // The operation itself is not told.
        assert!(ask(&text, Some(true)).unwrap().pointer(&format!("{}/overwrite", place.rsplit_once('/').unwrap().0)).is_none(), "{operation}");
    }
    assert_eq!(std::fs::read(&text).unwrap(), b"mine");
}

/// `~/` is the home folder, as in a shell: a folder of the name `~` was made where the program ran, and the star kept there.
/// Files that one `overwrite` is for are named together; those of another argument are asked for next.
#[test]
fn two_files_of_one_call_are_both_asked_for() {
    let dir = theta_runtime::tempdir::TempDir::new("door-two");
    let [save, viewer, csv] = ["a.txt", "b.txt", "c.txt"].map(|name| dir.file(name));
    [&save, &viewer, &csv].into_iter().for_each(|file| std::fs::write(file, "mine").unwrap());
    let mut call = json!({"save": save, "save_viewer": viewer, "export": {"file": csv}});
    let both = enter("nash", &call).unwrap_err().to_string();
    assert!(both.contains("a.txt and ") && both.contains("b.txt exist already") && !both.contains("c.txt"), "{both}");
    call["overwrite"] = json!(true);
    let last = enter("nash", &call).unwrap_err().to_string();
    assert!(last.contains("c.txt exists already") && !last.contains("a.txt"), "{last}");
    call["export"]["overwrite"] = json!(true);
    assert!(enter("nash", &call).is_ok());
}

#[test]
fn a_path_in_the_home_folder_is_read_as_a_shell_does() {
    let Some(home) = theta_runtime::files::in_home("~/theta/library") else { return };
    assert!(!home.starts_with('~') && home.ends_with("library"), "{home}");
    assert_eq!(enter("library_mark", &json!({"library": "~/theta/library", "id": "a"})).unwrap()["library"], json!(home));
    assert!(matches!(enter("library_mark", &json!({"library": "x~/y", "id": "a"})).unwrap(), Cow::Borrowed(_)));
}

/// The arguments of another operation inside one's own are held to that one's schema, with the place in front.
#[test]
fn arguments_inside_arguments_are_held_to_their_own_schema() {
    assert_eq!(refused("postflop_report", json!({"spot": {"pot": -1}})), "spot.pot must be above 0, not -1");
    assert_eq!(refused("report_queue", json!({"action": "add", "args": {"spot": {"pot": 10, "accuracy": -1}}})), "args.spot.accuracy must be at least 0, not -1");
    assert_eq!(refused("preflop_trust", json!({"hand": {"iterations": "many"}})), "hand.iterations must be a whole number, not the text \"many\"");
}

/// A live session takes the arguments of `nash` past `call`: the same door.
#[test]
fn a_live_session_has_the_same_door() {
    let hand = |extra: Value| {
        let mut hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 1});
        hand.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        hand
    };
    let refused = crate::live::create(&hand(json!({"equity": {"model": "icm", "payouts": [30, 70]}}))).unwrap_err();
    assert!(refused.contains("Payout for place 2 can't be larger than for place 1"), "{refused}");
    let id = crate::live::create(&hand(json!({"seed": null}))).unwrap();
    crate::live::wait(&id).unwrap();
    let said = |e: crate::live::Error| e.to_string();
    assert!(said(crate::live::apply(&id, &json!([{"iterate": {"iterations": "NaN"}}])).unwrap_err()).contains("steps.0.iterate.iterations must be"));
    assert!(said(crate::live::check_view(&json!({"full": "yes"})).unwrap_err()).contains("full must be true or false"));
    let dir = theta_runtime::tempdir::TempDir::new("live-door");
    let notes = dir.file("notes.theta");
    std::fs::write(&notes, "my notes").unwrap();
    assert!(crate::live::save(&id, &json!({"path": notes})).is_err());
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "my notes");
    crate::live::save(&id, &json!({"path": notes, "overwrite": true})).unwrap();
    crate::live::close(&id);
}

/// A limit stands in the schema alone: a number at its very edge is taken by the operation too. (Just past it the door has refused it: one that the operation
/// refuses itself is a second limit for the same number.) Each call is whole but for the number that is tried.
#[test]
fn no_operation_has_a_limit_of_its_own() {
    let river = json!({"board": "KcQd7h4s2c", "pot": 12, "stack": 20, "ante": 0, "oop_range": "KK,65s", "ip_range": "QQ", "max_iterations": 2, "threads": 1, "device": "cpu", "cache": false});
    let hand = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 1, "threads": 1});
    let with = |base: &Value, more: Value| {
        let mut all = base.clone();
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    let three = json!({"board": "KcQd7h4s2c", "pot": 12, "ante": 0, "iterations": 1, "threads": 1, "device": "cpu", "cache": false, "players": [
        {"stack": 20, "range": "KK", "invested": 4}, {"stack": 20, "range": "QQ", "invested": 4}, {"stack": 20, "range": "77", "invested": 4}]});
    let satellite = json!({"model": "satellite", "seats": 1, "seat_value": 10, "extra": [4], "other_stacks": [500]});
    let mtt = json!({"model": "mtt_icm", "payouts": [50, 30, 20], "other_stacks": [500, 400]});
    let calls = [
        ("postflop_solve", with(&river, json!({"rake": {"fraction": 0.05, "cap": 3}, "caps": {"max_bet": 10}}))),
        ("postflop_solve_multiway", with(&three, json!({"rake": {"fraction": 0.05, "cap": 3}, "caps": {"max_bet": 10}}))),
        ("postflop_solve_multiway", with(&three, json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "folded_invested": [0]}))),
        ("nash", hand.clone()),
        ("nash", with(&hand, json!({"equity": satellite}))),
        ("nash", with(&hand, json!({"equity": mtt}))),
        ("nash", with(&hand, json!({"tree": {"type": "general", "max_bet": 500}}))),
        ("nash", with(&hand, json!({"engine": "monte_carlo", "iterations": 10, "target_ci": 5}))),
        ("icm", json!({"stacks": [5, 4, 3], "payouts": [50, 30, 20]})),
        ("bubble_factors", json!({"stacks": [1000, 800, 500], "equity": {"model": "icm", "payouts": [50, 30]}})),
        ("mtt_stacks", json!({"stacks": [10, 20, 30], "other_stacks": [10], "bounties": [1, 1, 1], "total_chips": 200})),
        ("range", json!({"range": "AA", "fill": 0.5})),
        ("structure", json!({"structure": "50,30,20", "bounty": 1})),
        ("preflop_trust", json!({"hand": with(&hand, json!({"models": {"seats": {"BB": "station"}, "hero": "SB"}})), "trust": 0.5})),
    ];
    // What one number means for another stays with the operation: an effective stack of 0 is for an estimate only.
    const TOGETHER: &[(&str, &str)] = &[("postflop_solve", "/stack")];
    let mut own = Vec::new();
    for (operation, call) in calls {
        let took = crate::call(operation, &call);
        assert!(took.is_ok(), "{operation} {call}: {}", took.err().unwrap_or_default());
        for (at, edge) in edges(schema_of(operation).unwrap(), &call).into_iter().filter(|(at, _)| !TOGETHER.contains(&(operation, at))) {
            let mut tried = call.clone();
            *tried.pointer_mut(&at).unwrap_or_else(|| panic!("{at}")) = edge.clone();
            if let Err(e) = crate::call(operation, &tried) {
                own.push(format!("{operation} {at} = {edge}: {e}"));
            }
        }
    }
    assert!(own.is_empty(), "{}", own.join("\n"));
}

/// Bet sizes are text, a list, or one number, wherever a menu is given, and the three are one tree.
#[test]
fn a_bet_size_is_a_number_too() {
    let tree = |bets: Value| {
        let call = json!({"board": "KcQd7h4s", "pot": 10, "stack": 100, "ante": 0, "oop_range": "KK,65s", "ip_range": "QQ", "estimate_only": true, "bets": bets});
        crate::call("postflop_solve", &call).unwrap_or_else(|e| panic!("{bets}: {e}")).json["estimate"]["nodes"].as_u64().expect("nodes")
    };
    let text = tree(json!({"turn": {"bet": "40", "raise": "60", "donk": "40"}, "ip": {"river": {"bet": "75", "raise": "50"}}}));
    assert_eq!(tree(json!({"turn": {"bet": 40, "raise": 60, "donk": 40}, "ip": {"river": {"bet": 75, "raise": 50}}})), text);
    assert_eq!(tree(json!({"turn": {"bet": [40], "raise": [60], "donk": [40]}, "ip": {"river": {"bet": [75], "raise": [50]}}})), text);
    assert_ne!(tree(json!({"turn": {"bet": 41, "raise": 60, "donk": 40}, "ip": {"river": {"bet": [75, 150], "raise": 50}}})), text);
    // A street that is sizes alone: its bets.
    assert_eq!(tree(json!({"turn": 40, "river": "75"})), tree(json!({"turn": {"bet": 40}, "river": {"bet": [75]}})));
    // Three players: the same forms.
    let nodes = |menu: Value| {
        let seat = json!({"stack": 100, "range": "KK,65s", "invested": 4});
        let call = json!({"board": "KcQd7h4s2c", "pot": 12, "ante": 0, "iterations": 0, "threads": 1, "cache": false, "players": [seat, seat, seat], "bets": menu});
        crate::call("postflop_solve_multiway", &call).unwrap_or_else(|e| panic!("{menu}: {e}")).json["nodes"].clone()
    };
    let text = nodes(json!({"bet": "33,75,a", "raise": "60"}));
    assert_eq!(nodes(json!({"bet": [33, 75], "raise": 60, "allin": true})), text);
    assert_ne!(nodes(json!({"bet": [33, 75], "raise": 60})), text);
    let report = json!({"spot": {"pot": 10, "stack": 20, "ante": 0, "oop_range": "AA", "ip_range": "QQ", "bets": {"flop": {"bet": 33}, "oop": {"river": {"bet": 75}}}}, "flops": ["Ks7d2c"]});
    assert!(enter("postflop_report", &report).is_ok());
}

/// The numbers of a call with the edges of what their schema takes, each by its place.
fn edges(schema: &Value, call: &Value) -> Vec<(String, Value)> {
    fn walk(schema: &Value, v: &Value, at: &str, out: &mut Vec<(String, Value)>) {
        for form in forms(schema).filter(|form| is_kind(v, form) && names_it(v, form)) {
            match v {
                Value::Number(_) => {
                    let inside = |name: &str, by: f64| form[name].as_f64().map(|edge| if edge.fract() == 0.0 && by == 0.0 { json!(edge as i64) } else { json!(edge + by) });
                    out.extend([inside("minimum", 0.0), inside("maximum", 0.0)].into_iter().flatten().map(|edge| (at.to_string(), edge)));
                }
                Value::Object(m) => m.iter().for_each(|(k, x)| if let Some(of) = schema::field(form, k) { walk(of, x, &format!("{at}/{k}"), out) }),
                Value::Array(l) => if let (Some(of), Some(x)) = (entries(form), l.last()) { walk(of, x, &format!("{at}/{}", l.len() - 1), out) },
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(schema, call, "", &mut out);
    out
}

/// An operation that writes a file asks before it writes over one: a field of these names is in the table, or here with who asks.
#[test]
fn every_file_that_is_written_is_asked_for() {
    const WRITTEN: [&str; 4] = ["save", "save_viewer", "output", "save_to"];
    const ELSEWHERE: &[(&str, &str)] = &[
        ("structure.save_to", "a list, which is added to"), ("postflop_ladder.save_to", "a folder, with names of its own"), ("model_from_vault.save", "true or false"), ("tune.save", "true or false"),
    ];
    let mut missing = Vec::new();
    for op in crate::operations() {
        for name in properties(&op.input_schema).into_iter().flat_map(|p| p.keys()).filter(|k| WRITTEN.contains(&k.as_str())) {
            let at = format!("{}.{name}", op.name);
            if !files::asks(op.name, name) && !ELSEWHERE.iter().any(|e| e.0 == at) {
                missing.push(at);
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

/// Objects whose fields their schema leaves open, and who holds them. (Arguments of another operation: [`INSIDE`].)
const OPEN: &[(&str, &str)] = &[
    (".tree.settings", "a script's own settings"), ("nash.models.seats", "models::preflop: a profile's name or its numbers"), ("tracker_import.rows", "rows of somebody's database"),
    ("postflop_solve.runout_bets", "spots::runout: cards as names"), (".bunching.read_from", "what a file names its ranges by"), ("postflop_solve_multiway.save_settings", "kept as it is"),
    ("hand_config.settings", "HRC's own file"), ("library_edit.structure", "theta-library: a structure as HRC writes it"), ("postflop_report.villain_model.model", "models: a profile"),
    ("my_hands.ranges", "ranges by the names of roles"), ("practice_", "a round or an item as it was answered"), ("postflop_report_save.", "a report as it was answered"), ("fast_pack.pack", "packs: each spot by its own operation's door"),
    ("spot_fingerprint.args", "compared, not solved"), ("play_", "theta-play: the game as it was answered, its settings checked"), ("model_save.profile", "models: a profile"), ("postflop_play_as_model.model", "models: a profile"),
];

/// The door sees as far as the schema says: an object whose fields it does not name takes anything.
#[test]
fn every_object_names_its_fields() {
    fn walk(schema: &Value, at: &str, dark: &mut Vec<String>) {
        if kinds(schema).contains(&Kind::Object) && !forms(schema).any(|f| properties(f).is_some() || f.get("additionalProperties").is_some_and(Value::is_object)) {
            dark.push(at.into());
        }
        for form in forms(schema) {
            properties(form).into_iter().flatten().for_each(|(k, s)| walk(s, &format!("{at}.{k}"), dark));
            [entries(form), form.get("additionalProperties")].into_iter().flatten().for_each(|s| walk(s, &format!("{at}[]"), dark));
            alternatives(form).filter(|_| form != schema).into_iter().flatten().for_each(|s| walk(s, at, dark));
        }
    }
    let mut dark = Vec::new();
    for op in crate::operations() {
        walk(&op.input_schema, op.name, &mut dark);
    }
    let open = |at: &String| OPEN.iter().any(|o| at.contains(o.0)) || INSIDE.iter().any(|(op, field, _)| *at == format!("{op}.{field}"));
    dark.retain(|at| !open(at));
    assert_eq!(dark, [""; 0]);
}
