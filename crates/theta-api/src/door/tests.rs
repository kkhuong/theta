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
    assert_eq!(refused("nash", json!({"stacks": [1, 1], "big_blind": "100"})), "big_blind must be a number, not the text \"100\"");
    assert_eq!(refused("nash", json!({"stacks": [1, -1]})), "stacks.1 must be at least 0, not -1");
    assert_eq!(refused("nash", json!({"seed": 1.5})), "seed must be a whole number, not 1.5");
    assert!(refused("postflop_solve", spot("oop_range", json!({"gtow": {"combos": true}}))).starts_with("oop_range.gtow"));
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
        assert!(ask(&text, Some(false)).is_err(), "{operation}");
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
