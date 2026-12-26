//! Files other days' thetas wrote (`data/saves/<day>`, made by `make.mjs` there) open for ever and give what the program that wrote them read; and
//! the 3-way and 4-way saves of today go through a round trip in every storage. The heads-up ones do in theta-study's `round_trip_tests`, with the
//! devices; a preflop hand's in `native_saves.rs`, `golden_formats.rs` and `mc_load_seed.rs`. docs/reference/saves.md lists what belongs where.

use serde_json::{json, Value};
use std::path::Path;

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

/// The first place two answers differ: numbers by more than a rounding.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64()?, y.as_f64()?);
            ((x - y).abs() > 1e-6 * (1.0 + x.abs().max(y.abs()))).then(|| format!("{at}: {x} then, {y} now"))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (x, y))| differ(x, y, &format!("{at}[{i}]"))),
        // A field an answer has gained since is no difference.
        (Value::Object(x), Value::Object(y)) => x.iter().find_map(|(k, v)| differ(v, &y[k], &format!("{at}.{k}"))),
        _ => (a != b).then(|| format!("{at}: {a} then, {b} now")),
    }
}

/// Folders of files from before the format was settled.
const BEFORE_THE_RELEASE: [&str; 2] = ["2026-12-25", "2026-12-26-mac"];

#[test]
fn files_of_earlier_days_open_and_say_the_same() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/saves");
    let (mut wrong, mut files, mut old) = (vec![], 0, 0);
    for day in std::fs::read_dir(root).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        for about in std::fs::read_dir(&day).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let name = about.display().to_string();
            let about: Value = serde_json::from_slice(&std::fs::read(&about).unwrap()).unwrap();
            // (`x.cfr.theta.json`: a .cfr's settings.)
            let Some(op) = about["op"].as_str() else { continue };
            files += 1;
            let mut args = about["args"].clone();
            for k in ["file", "path"] {
                if let Some(f) = args[k].as_str().map(|f| day.join(f)) {
                    args[k] = json!(f.to_string_lossy());
                }
            }
            // A .theta file of the days before the format of the first release is refused in plain words; what other programs read too opens.
            let theirs = args["file"].as_str().or(args["path"].as_str()).unwrap().ends_with(".theta");
            if theirs && BEFORE_THE_RELEASE.iter().any(|d| day.ends_with(d)) {
                old += 1;
                let e = call(op, &args).unwrap_err();
                let plain = theta_runtime::fault::of(&e).map(|f| f.plain).unwrap_or_default();
                if !e.contains("before the first release: solve the spot again") || !plain.contains("older version") {
                    wrong.push(format!("{name}: {e} / {plain}"));
                }
                continue;
            }
            match call(op, &args) {
                Ok(now) => wrong.extend(differ(&about["answer"], &now, "").map(|d| format!("{name}{d}"))),
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
    }
    assert!(files - old >= 35 && old >= 60, "{files} files, {old} of before");
    assert!(wrong.is_empty(), "{} of {files}:\n{}", wrong.len(), wrong.join("\n"));
}

/// A `.theta` file with its directory's meta changed.
fn with_meta(file: &str, change: impl FnOnce(&mut Value)) {
    let b = std::fs::read(file).unwrap();
    let word = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as usize;
    let dir = zstd::stream::decode_all(&b[word(16)..word(16) + word(24)]).unwrap();
    let n = u32::from_le_bytes(dir[..4].try_into().unwrap()) as usize;
    let mut meta: Value = serde_json::from_slice(&dir[4..4 + n]).unwrap();
    change(&mut meta);
    let meta = serde_json::to_vec(&meta).unwrap();
    let dir = zstd::bulk::compress(&[&(meta.len() as u32).to_le_bytes()[..], &meta, &dir[4 + n..]].concat(), 3).unwrap();
    let mut out = b[..word(16)].to_vec();
    out[24..32].copy_from_slice(&(dir.len() as u64).to_le_bytes());
    out.extend(dir);
    theta_runtime::stored::header::seal(&mut out);
    std::fs::write(file, out).unwrap();
}

/// What lists many files (sorts, filters) reads the first bytes of each; a setting of a newer Theta is refused, or passed over with a word where
/// the file says that it changes no answer.
#[test]
fn a_file_is_summed_up_at_its_start_and_a_newer_setting_is_no_surprise() {
    let d = theta_runtime::tempdir::TempDir::new("summary");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let two = json!({"board": "Ks7d2c4h9s", "pot": 100, "stack": 200, "oop_range": "QQ+,AKs", "ip_range": "QQ+,AKs", "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1,
        "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 900], "other_stacks": [400]}, "seats": {"oop": "BB", "ip": "BTN", "big_blind": 20}, "save": at("two.theta")});
    call("postflop_solve", &two).unwrap();
    let seats: Vec<Value> = [("SB", "KK,QQ"), ("BB", "AA,KJ"), ("BTN", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let mut three = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": 5, "threads": 1, "players": seats, "save": at("three.theta")});
    call("postflop_solve_multiway", &three).unwrap();
    three["players"][0]["name"] = json!("Ann");
    three["save"] = json!(at("people.theta"));
    call("postflop_solve_multiway", &three).unwrap();
    call("nash", &json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "engine": "monte_carlo", "iterations": 2000, "seed": 1, "threads": 1, "save": at("before.theta")})).unwrap();
    let summary = |n: &str| {
        // The file cut off behind the summary is enough.
        let mut b = std::fs::read(at(n)).unwrap();
        b.truncate(theta_runtime::stored::header::LEN + u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize);
        theta_runtime::stored::read_summary(&mut std::io::Cursor::new(b)).unwrap()
    };
    let (a, b, c) = (summary("two.theta"), summary("three.theta"), summary("before.theta"));
    let names = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert!(names(&a) == names(&b) && names(&b) == names(&c), "{a} {b} {c}");
    assert_eq!((&a["kind"], &a["players"], &a["positions"], &a["board"]), (&json!("postflop"), &json!(2), &json!(["BB", "BTN"]), &json!("Ks7d2c4h9s")), "{a}");
    assert_eq!((&a["payoffs"]["model"], &a["table_stacks"], &a["big_blind"], &a["contents"]), (&json!("icm"), &json!([200.0, 900.0, 400.0]), &json!(20), &json!("full")), "{a}");
    assert!(a["accuracy"]["exploitability_pct_of_the_pot"].is_number() && b["accuracy"]["largest_gain_pct_of_the_pot"].is_number(), "{a} {b}");
    assert_eq!((&b["players"], &b["positions"], &b["stacks"]), (&json!(3), &json!(["SB", "BB", "BTN"]), &json!([60.0, 60.0, 60.0])), "{b}");
    assert!(summary("people.theta")["positions"].is_null(), "a person's name");
    assert_eq!((&c["kind"], &c["players"], &c["positions"], &c["board"]), (&json!("preflop"), &json!(3), &json!(["BU", "SB", "BB"]), &json!("none")), "{c}");
    // The second largest stack, for any number of players; not the blinds the solver took where nobody gave them.
    assert_eq!((&a["effective_stack"], &b["effective_stack"], &c["effective_stack"]), (&json!(200.0), &json!(60.0), &json!(10.0)), "{a} {b} {c}");
    let mut plain = two.clone();
    (plain["seats"], plain["save"]) = (Value::Null, json!(at("plain.theta")));
    call("postflop_solve", &plain).unwrap();
    assert!(summary("plain.theta")["big_blind"].is_null());
    three["equity"] = two["equity"].clone();
    call("postflop_solve_multiway", &three).unwrap();
    let meta = |f: &str| if f == "plain.theta" { theta_postflop::save::Index::read(&mut std::fs::File::open(at(f)).unwrap()).unwrap().meta } else { theta_postflop::multiway::save::Index::read_file(&at(f)).unwrap().meta };
    for t in ["plain.theta", "people.theta"].map(|f| meta(f)["tournament"].clone()) {
        assert!(t["average_stack_chips"].is_number() && t["players_left"].is_number(), "{t}");
        assert!(["small_blind", "big_blind", "ante", "average_stack_bb"].iter().all(|k| t.get(*k).is_some_and(Value::is_null)), "{t}");
    }
    // A report: the spot's part of it.
    let flop = json!({"flops": [{"flop": "Kh7d2c"}, {"flop": "As8d3c"}], "spot": two, "game": {"players": 2, "pot": 100, "effective_stack": 200}, "solved_with": [{"iterations_to": 2}]});
    call("postflop_report_save", &json!({"path": at("report.theta"), "flop": flop})).unwrap();
    let r = theta_runtime::stored::read_summary(&mut std::fs::File::open(at("report.theta")).unwrap()).unwrap();
    assert_eq!(names(&r), names(&a));
    assert_eq!((&r["kind"], &r["board"], &r["positions"], &r["big_blind"], &r["contents"]), (&json!("report"), &json!("2 flops"), &json!(["BB", "BTN"]), &json!(20), &json!("strategy")), "{r}");
    assert!(r["iterations"].is_null() && r["writer"].as_str().unwrap().starts_with("theta "), "{r}");
    // The pot as the app's form names it.
    for (chosen, want) in [("limped", "limped"), ("raised", "single raised"), ("3bet", "3-bet")] {
        plain["seats"] = json!({"oop": "BB", "ip": "BTN", "big_blind": 20, "pot_type": chosen});
        call("postflop_solve", &plain).unwrap();
        assert_eq!(summary("plain.theta")["pot_type"], want);
    }
    // An argument that is none is left out of the file, and said.
    three["tomorow"] = json!(1);
    let saved = call("postflop_solve_multiway", &three).unwrap()["saved"]["warnings"].to_string();
    assert!(saved.contains("tomorow: no setting"), "{saved}");
    // A setting of tomorrow.
    for (file, op) in [("two.theta", "postflop_load"), ("three.theta", "postflop_load_multiway")] {
        let args = json!({"file": at(file)});
        let settings = |m: &mut Value| if op == "postflop_load" { m["settings"]["spot"]["tomorrow"] = json!(1) } else { m["settings"]["tomorrow"] = json!(1) };
        with_meta(&at(file), settings);
        let e = call(op, &args).unwrap_err();
        assert!(e.contains("tomorrow") && e.contains("update Theta"), "{op}: {e}");
        with_meta(&at(file), |m| m["may_be_passed_over"] = json!(["tomorrow"]));
        let told = call(op, &args).unwrap()["file_info"]["notes"].to_string();
        assert!(told.contains("tomorrow"), "{op}: {told}");
    }
}

/// What a newer Theta adds to a file: a measured result by player (a seat's chance before the flop, say) is named and closes nothing; what the file
/// says it `needs` is refused by its name. In every kind of file, and in one of strategies.
#[test]
fn a_newer_field_is_named_and_a_need_is_refused() {
    let d = theta_runtime::tempdir::TempDir::new("newer-field");
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/saves/2026-12-26-format-1");
    for (name, op, path) in [
        ("preflop.theta", "load", "path"), ("f32-reduced.theta", "postflop_load", "file"), ("strategy16.theta", "postflop_load", "file"), ("3way-f32.theta", "postflop_load_multiway", "file"),
    ] {
        let file = d.join(name).to_string_lossy().into_owned();
        std::fs::copy(folder.join(name), &file).unwrap();
        let open = || call(op, &json!({path: file}));
        assert!(open().unwrap()["file_info"].get("not_known_here").is_none(), "{name}");
        with_meta(&file, |m| m["seat_chances"] = json!([0.7, 0.2, 0.1]));
        assert_eq!(open().unwrap()["file_info"]["not_known_here"], json!(["seat_chances"]), "{name}");
        // A save says that the new file is without it.
        let again = d.join("again.theta").to_string_lossy().into_owned();
        let said = if op == "postflop_load" {
            call(op, &json!({path: file, "handle": "newer"})).unwrap();
            call("postflop_save", &json!({"handle": "newer", "save": again})).unwrap()
        } else {
            call(op, &json!({path: file, "save": again})).unwrap()
        };
        assert!(said.to_string().contains("also holds seat_chances"), "{name}: {said}");
        with_meta(&file, |m| m["needs"] = json!(["tomorrow"]));
        let e = open().unwrap_err();
        assert!(e.contains("(tomorrow): update Theta"), "{name}: {e}");
    }
}

/// A file saved small says so, before the flop and 3-way too, is refused for what needs regrets, and is solved again from the start.
#[test]
fn strategies_are_for_study() {
    let d = theta_runtime::tempdir::TempDir::new("for-study");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let seats: Vec<Value> = [("A", "KK,QQ"), ("B", "AA,KJ"), ("C", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let three = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": 5, "threads": 1, "players": seats});
    for (precision, contents) in [("f32", "full"), ("strategy16", "strategy")] {
        let mut a = three.clone();
        (a["save"], a["save_precision"]) = (json!(at("three.theta")), json!(precision));
        call("postflop_solve_multiway", &a).unwrap();
        let open = |more: u32| call("postflop_load_multiway", &json!({"file": at("three.theta"), "threads": 1, "iterations": more}));
        let info = open(0).unwrap()["file_info"].clone();
        assert_eq!((&info["contents"], &info["solved_with"][0]["iterations_to"]), (&json!(contents), &json!(5)));
        match open(5) {
            Ok(_) => assert_eq!(contents, "full"),
            Err(e) => assert!(contents == "strategy" && e.contains("strategies only"), "{e}"),
        }
    }
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "threads": 1, "iterations": 500, "sampling": "plain", "save": at("hand.theta")});
    call("nash", &hand).unwrap();
    call("convert", &json!({"input": at("hand.theta"), "output": at("small.theta"), "precision": "strategy16"})).unwrap();
    let load = |file: &str, more: Value| {
        let mut a = json!({"path": at(file), "threads": 1});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call("load", &a)
    };
    assert_eq!(load("hand.theta", json!({})).unwrap()["file_info"]["contents"], "full");
    assert_eq!(load("small.theta", json!({})).unwrap()["file_info"]["contents"], "strategy");
    assert!(load("small.theta", json!({"iterations": 100})).unwrap_err().contains("strategies only"));
    load("small.theta", json!({"iterations": 100, "reset": "all", "save": at("again.theta")})).unwrap();
    assert_eq!(load("again.theta", json!({})).unwrap()["file_info"]["contents"], "full");
    // Sampled on as it was, and every stretch noted.
    load("hand.theta", json!({"iterations": 100, "save": at("on.theta")})).unwrap();
    let meta = theta_save::native::Index::read(&mut std::fs::File::open(at("on.theta")).unwrap()).unwrap().meta;
    assert_eq!(meta["game"]["method"]["sampling"], "plain");
    assert_eq!((&meta["solved_with"][0]["iterations_to"], &meta["solved_with"][0]["unit"], &meta["solved_with"][0]["stretches"]), (&json!(600), &json!("deals"), &json!(2)), "{}", meta["solved_with"]);
    for k in ["table", "payoff", "tree", "bunching", "method"] {
        assert!(!meta["game"][k].is_null(), "{k}");
    }
}

/// A 3-way file whose storage does not fit goes on in the other one, and the answer and the next file say so.
#[test]
fn a_change_of_storage_is_said_and_written() {
    let d = theta_runtime::tempdir::TempDir::new("storage-said");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let range = "22+,A2s+,KTs+,QTs+,JTs,ATo+,KQo";
    let seats: Vec<Value> = ["A", "B", "C"].iter().map(|n| json!({"name": n, "stack": 60, "range": range})).collect();
    let spot = |more: Value| {
        let mut a = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50, 100]}, "iterations": 2, "threads": 2, "players": seats, "compress": false});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call("postflop_solve_multiway", &a).unwrap()
    };
    let size = spot(json!({"estimate_only": true}));
    let limit = (size["memory_mb"].as_f64().unwrap() + size["memory_mb_compressed"].as_f64().unwrap()) / 2.0;
    spot(json!({"save": file}));
    let open = |limit: Option<f64>| call("postflop_load_multiway", &json!({"file": file, "threads": 2, "memory_limit_mb": limit, "iterations": 1, "save": file})).unwrap()["file_info"].clone();
    assert!(open(None).get("changes").is_none());
    let info = open(Some(limit));
    let change = &info["changes"][0];
    assert_eq!((&change["what"], &change["from"], &change["to"], &change["at_iteration"]), (&json!("storage"), &json!("f32"), &json!("16bit"), &json!(3)), "{info}");
    assert!(info["notes"][0].as_str().unwrap().contains("16bit"));
    assert_eq!(open(None)["changes"], info["changes"]);
}

/// The rake a 3-way file names is the one that was paid, wherever the call gave it.
#[test]
fn a_three_way_file_names_its_rake() {
    let d = theta_runtime::tempdir::TempDir::new("multiway-rake");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let seats: Vec<Value> = [("A", "KK,QQ"), ("B", "AA,KJ"), ("C", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    for (more, want) in [
        (json!({}), json!("none")),
        (json!({"rake": {"fraction": 0.05, "cap": 3}}), json!({"fraction": 0.05, "cap": 3.0})),
        (json!({"rake": {"fraction": 0.05}}), json!({"fraction": 0.05, "cap": null})),
        (json!({"equity": {"model": "chip_ev", "rake": {"fraction": 0.04, "cap": 2}}, "max_memory_mb": 900}), json!({"fraction": 0.04, "cap": 2.0})),
    ] {
        let mut a = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": 5, "threads": 1, "players": seats, "save": file});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call("postflop_solve_multiway", &a).unwrap();
        let index = theta_postflop::multiway::save::Index::read_file(&file).unwrap();
        assert_eq!(index.meta["game"]["rake"], want);
        assert!(index.settings().get("max_memory_mb").is_none());
    }
}

/// Saved after 20 iterations, opened, 20 more: the 40 iterations of a solve that was never closed, to the bit, in the storage of the file.
#[test]
fn three_and_four_players_round_trip_in_every_storage() {
    let d = theta_runtime::tempdir::TempDir::new("multiway-round-trip");
    for players in [3, 4] {
        for (board, turn) in [("Kc Qd 7h 4s 2c", false), ("Ks 8d 4c 7h", true)] {
            if turn && players == 4 {
                continue; // (4-way showdowns by brute force: a turn takes minutes.)
            }
            for storage in ["f32", "16bit", "low_memory"] {
                let seats = [("A", "KK,QQ,AK"), ("B", "AA,KJ,98s"), ("C", "TT,22,87s"), ("D", "77,A5s")];
                let args = |iterations: u32| {
                    let mut a = json!({"board": board, "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": iterations, "device": "cpu", "threads": 1, "hand_evs": true,
                        "players": seats[..players].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect::<Vec<_>>()});
                    a[if storage == "low_memory" { "low_memory" } else { "compress" }] = json!(storage != "f32");
                    a
                };
                let what = format!("{players} players, {board}, {storage}");
                let file = d.join("spot.theta").to_string_lossy().into_owned();
                let mut first = args(20);
                first["save"] = json!(file);
                call("postflop_solve_multiway", &first).unwrap();
                let compressed = || theta_postflop::multiway::save::Index::read_file(&file).unwrap().meta["compressed"].clone();
                let before = compressed();
                let settings = theta_postflop::multiway::save::Index::read_file(&file).unwrap().settings().clone();
                let meta = theta_postflop::multiway::save::Index::read_file(&file).unwrap().meta;
                for k in ["players", "board", "pot", "stacks", "bets", "bets_and_raises_per_street", "chip_unit", "caps", "rake", "payoffs", "bunching", "algorithm", "answer"] {
                    assert!(!meta["game"][k].is_null(), "{what}: {k} is not named");
                }
                assert!(meta["storage"].is_string() && meta["sums"] == (storage != "low_memory"), "{what}");
                assert!(settings.get("threads").is_none() && settings.get("save").is_none(), "{what}: {settings}");
                let on = call("postflop_load_multiway", &json!({"file": file, "device": "cpu", "threads": 1, "iterations": 20, "hand_evs": true, "save": file})).unwrap_or_else(|e| panic!("{what}: {e}"));
                let whole = call("postflop_solve_multiway", &args(40)).unwrap();
                assert_eq!((&on["players"], &on["iterations"]), (&whole["players"], &whole["iterations"]), "{what}");
                assert_eq!(before, compressed(), "{what}");
            }
        }
    }
}

/// Nodelocks for the whole solve, and lifted before, at and after the save: opened they are as the file has them, and solved on the lift still comes. On a GPU too
/// where one takes 3-way solves (its kernels on software Vulkan: theta-postflop `check_lock_saves`).
#[test]
fn nodelocks_of_three_and_four_players_round_trip() {
    let d = theta_runtime::tempdir::TempDir::new("multiway-locks");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    for (players, device, storage) in [(3, "cpu", "f32"), (3, "cpu", "16bit"), (3, "cpu", "low_memory"), (3, "gpu", "f32"), (3, "gpu", "16bit"), (4, "cpu", "f32")] {
        for until in [None, Some(10), Some(20), Some(30)] {
            let what = format!("{players} players, {storage}, {device}, lifted at {until:?}");
            let seats = [("A", "KK,QQ,AK"), ("B", "AA,KJ,98s"), ("C", "TT,22,87s"), ("D", "77,A5s")];
            let args = |iterations: u32| {
                let mut lock = json!({"player": "A", "line": "", "strategy": {"x": "KK,AK:0.5", "b15": "AK:0.5"}});
                if let Some(u) = until {
                    lock["until_iteration"] = json!(u);
                }
                let mut a = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": iterations, "check_every": 1000, "threads": 1, "hand_evs": true, "device": device,
                    "locks": [lock], "players": seats[..players].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect::<Vec<_>>()});
                a[if storage == "low_memory" { "low_memory" } else { "compress" }] = json!(storage != "f32");
                a
            };
            let mut first = args(20);
            first["save"] = json!(file);
            let solved = call("postflop_solve_multiway", &first).unwrap_or_else(|e| panic!("{what}: {e}"));
            let load = |more: u32| call("postflop_load_multiway", &json!({"file": file, "device": device, "threads": 1, "iterations": more, "check_every": 1000, "hand_evs": true})).unwrap_or_else(|e| panic!("{what}: {e}"));
            let read = load(0);
            for k in ["players", "nodes", "iterations"] {
                assert_eq!(solved[k], read[k], "{what}: {k}");
            }
            let on = load(20);
            // (KK never bets while the nodelock is on.)
            let kings = |o: &Value| o["nodes"][0]["classes"]["KK"]["strategy"][0].clone();
            assert!(until.is_some() || (kings(&on) == 1.0 && kings(&read) == 1.0), "{what}: {}", on["nodes"][0]);
            if solved["run"]["device"] == "cpu" {
                let whole = call("postflop_solve_multiway", &args(40)).unwrap();
                assert_eq!((&on["players"], &on["nodes"], &on["iterations"]), (&whole["players"], &whole["nodes"], &whole["iterations"]), "{what}");
            }
        }
    }
}

/// Everything a `.theta` file holds as text: its summary and its meta, or a report's document.
fn words(file: &str) -> String {
    let b = std::fs::read(file).unwrap();
    let word = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as usize;
    let unpacked = zstd::stream::decode_all(&b[word(16)..word(16) + word(24)]).unwrap();
    String::from_utf8_lossy(&[&b[..], &unpacked].concat()).into_owned()
}

/// The names of people a script types into a spot stay in its answers and go into no file; nodelocks named by them stay on their players. What somebody named
/// in HRC (a payout structure) stays in the hand's file.
#[test]
fn no_file_names_a_person() {
    let d = theta_runtime::tempdir::TempDir::new("no-names");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    const PEOPLE: [&str; 4] = ["Ann Example", "Example Bob", "Carl_77", "Dora's"];
    // The third is called what the first will go by.
    let seats: Vec<Value> = [(PEOPLE[0], "KK,QQ,AK"), (PEOPLE[1], "AA,KJ,98s"), ("P0", "TT,22,87s")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let spot = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": 20, "threads": 1, "hand_evs": true, "players": seats, "save": at("three.theta"),
        "locks": [{"player": PEOPLE[0], "line": "", "strategy": {"x": "KK,AK:0.5", "b15": "AK:0.5"}}, {"player": "P0", "line": "x-x", "strategy": {"x": "TT", "b15": "22,87s"}}],
        "bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+"}, {"seat": PEOPLE[2], "range": "22+,A2s+"}], "method": "marginal"}});
    let solved = call("postflop_solve_multiway", &spot).unwrap();
    assert_eq!(solved["players"][0]["name"], PEOPLE[0]);
    assert!(solved["saved"]["warnings"][0].as_str().unwrap().contains(PEOPLE[1]), "{}", solved["saved"]);
    let read = call("postflop_load_multiway", &json!({"file": at("three.theta"), "threads": 1, "hand_evs": true})).unwrap();
    let unnamed = |v: &Value| {
        let mut v = json!([v["players"], v["nodes"]]);
        fn strip(v: &mut Value) {
            match v {
                Value::Object(m) => {
                    ["name", "player"].iter().for_each(|k| drop(m.remove(*k)));
                    m.values_mut().for_each(strip);
                }
                Value::Array(a) => a.iter_mut().for_each(strip),
                _ => {}
            }
        }
        strip(&mut v);
        v
    };
    assert_eq!(differ(&unnamed(&solved), &unnamed(&read), ""), None);
    assert_eq!(read["spot"]["players"].as_array().unwrap().iter().map(|p| p["name"].clone()).collect::<Vec<_>>(), [Value::Null, Value::Null, json!("P0")]);
    assert_eq!((&read["spot"]["locks"][0]["player"], &read["spot"]["locks"][1]["player"]), (&json!(0), &json!(2)));
    // On from the file: the nodelocks are where they were.
    let on = call("postflop_load_multiway", &json!({"file": at("three.theta"), "threads": 1, "hand_evs": true, "iterations": 20})).unwrap();
    let mut whole = spot.clone();
    (whole["iterations"], whole["save"]) = (json!(40), Value::Null);
    assert_eq!(differ(&unnamed(&call("postflop_solve_multiway", &whole).unwrap()), &unnamed(&on), ""), None);
    // Two players and a report.
    let two = json!({"board": "Ks7d2c4h9s", "pot": 100, "stack": 200, "oop_range": "QQ+,AKs", "ip_range": "QQ+,AKs", "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1,
        "bunching": {"folded": [{"seat": PEOPLE[3], "range": "22+,A2s+"}], "method": "marginal"}, "save": at("two.theta")});
    call("postflop_solve", &two).unwrap();
    call("postflop_report_save", &json!({"path": at("report.theta"), "flop": {"flops": [{"flop": "Kh7d2c", "bunching": {"folded": [{"seat": PEOPLE[3], "combos": 3}]}}], "spot": two}, "request": {"spot": two}})).unwrap();
    for file in ["three.theta", "two.theta", "report.theta"] {
        let text = words(&at(file));
        assert!(text.contains("\"kind\""), "{file}");
        assert_eq!(PEOPLE.iter().filter(|n| text.contains(**n)).collect::<Vec<_>>(), [&""; 0], "{file}");
    }
    // Saved again, as HRC's own file and back.
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "threads": 1, "iterations": 100, "equity": {"model": "icm", "payouts": [3, 1]}, "save": at("hand.theta")});
    call("nash", &hand).unwrap();
    let mut save = theta_save::Save::read_theta(std::fs::File::open(at("hand.theta")).unwrap()).unwrap();
    save.settings["eqmodel"]["structure"]["name"] = json!(PEOPLE[1]);
    save.settings["notes"] = json!(PEOPLE[2]);
    save.write_theta_file(at("hand.theta"), Default::default()).unwrap();
    for (from, to) in [("hand.theta", "again.theta"), ("again.theta", "hrc.hrcz"), ("hrc.hrcz", "last.theta")] {
        let read = call("load", &json!({"path": at(from), "threads": 1, "save": at(to)})).unwrap();
        assert_eq!((&read["settings"]["eqmodel"]["structure"]["name"], &read["settings"]["notes"]), (&json!(PEOPLE[1]), &json!(PEOPLE[2])), "{from}");
    }
    let last = theta_save::Save::read_theta(std::fs::File::open(at("last.theta")).unwrap()).unwrap();
    assert_eq!(last.settings["eqmodel"]["structure"]["name"], PEOPLE[1]);
}

/// A trusted read a file does not name rightly is refused, not left out.
#[test]
fn a_trusted_read_that_cannot_be_read_is_refused() {
    let d = theta_runtime::tempdir::TempDir::new("trusted-damaged");
    let file = d.join("t.theta").to_string_lossy().into_owned();
    let spot = json!({"board": "Ks7d2c4h9s", "pot": 100, "stack": 200, "oop_range": "QQ+,AKs", "ip_range": "QQ+,AKs", "bets": {"river": {"bet": [50]}}, "max_iterations": 20, "threads": 1, "handle": "trusted-damaged"});
    call("postflop_solve", &spot).unwrap();
    call("postflop_lock", &json!({"handle": "trusted-damaged", "line": "r:0:c", "strategy": {"all": [1, 1]}, "max_iterations": 20})).unwrap();
    call("postflop_trust", &json!({"handle": "trusted-damaged", "hero": "oop", "trust": 0.5})).unwrap();
    for (says, want) in [(json!({"hero": 2, "trust": 0.5}), "trusted read cannot be read"), (json!({"hero": 0}), "trusted read cannot be read"), (json!("none"), "does not say who trusts it")] {
        call("postflop_save", &json!({"handle": "trusted-damaged", "save": file})).unwrap();
        call("postflop_load", &json!({"file": file, "handle": "trusted-back"})).unwrap();
        with_meta(&file, |m| m["trusted_read"] = says.clone());
        let e = call("postflop_load", &json!({"file": file, "handle": "trusted-back"})).unwrap_err();
        assert!(e.contains(want), "{says}: {e}");
    }
}

/// What a file says of players is a list by player, for any number of them: no field is named for one of two (what the user typed, `spot`, is the call's own).
#[test]
fn no_field_is_named_for_one_of_two_players() {
    fn named(v: &Value, at: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => m.iter().filter(|(k, _)| at != "/settings" || *k != "spot").for_each(|(k, v)| {
                if ["oop", "ip", "hero", "villain", "player_1", "player_2"].contains(&k.as_str()) && !(k == "hero" && v.is_u64()) {
                    out.push(format!("{at}/{k}"));
                }
                named(v, &format!("{at}/{k}"), out);
            }),
            Value::Array(l) => l.iter().for_each(|x| named(x, at, out)),
            _ => (),
        }
    }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/saves/2026-12-26-format-1");
    let mut read = 0;
    for file in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "theta")) {
        let r = &mut std::fs::File::open(&file).unwrap();
        let summary = theta_runtime::stored::read_summary(r).unwrap();
        let meta = match summary["kind"].as_str() {
            Some("postflop") => theta_postflop::save::Index::read(r).unwrap().meta,
            Some("multiway") => theta_postflop::multiway::save::Index::read_file(&file.to_string_lossy()).unwrap().meta,
            _ => continue,
        };
        let mut out = vec![];
        named(&meta, "", &mut out);
        named(&summary, "/summary", &mut out);
        assert!(out.is_empty(), "{}: {out:?}", file.display());
        let n = summary["players"].as_u64().unwrap() as usize;
        assert!(summary["stacks"].is_null() || summary["stacks"].as_array().unwrap().len() == n, "{}: {summary}", file.display());
        assert!(summary["accuracy"]["gains"].as_array().is_none_or(|l| l.len() == n), "{}: {summary}", file.display());
        read += 1;
    }
    assert!(read > 25, "{read}");
}

/// The parts of a file in which an older Theta passes over a field it does not know without a word (docs/reference/theta-format.md): every name in them is on
/// `data/silent_fields.txt`. A new one belongs on the list `needs` where a reader must know it (`theta_runtime::file_notes`); then, or where it may be missed,
/// it is added to the list here.
#[test]
fn a_field_that_would_be_passed_over_in_silence_is_decided_on() {
    fn names(v: &Value, at: &str, out: &mut std::collections::BTreeSet<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| {
                out.insert(format!("{at}.{k}"));
                names(v, &format!("{at}.{k}"), out);
            }),
            Value::Array(l) => l.iter().for_each(|x| names(x, at, out)),
            _ => (),
        }
    }
    let d = theta_runtime::tempdir::TempDir::new("silent-fields");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let icm = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 15]}});
    let two = |more: Value| ("postflop_solve", json!({"board": "Ks7d2c4h9s", "pot": 100, "stack": 200, "oop_range": "QQ+", "ip_range": "QQ+", "bets": {"river": {"bet": [50]}}, "max_iterations": 5, "threads": 1}), more);
    let players: Vec<Value> = ["KK,QQ", "AA,KJ", "TT,22"].iter().zip(["SB", "BB", "BTN"]).map(|(r, n)| json!({"name": n, "stack": 60, "range": r})).collect();
    let three = |more: Value| ("postflop_solve_multiway", json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "players": players, "bets": {"bet": [50]}, "iterations": 5, "threads": 1}), more);
    let before = |more: Value| ("nash", json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "engine": "monte_carlo", "iterations": 2000, "seed": 1, "threads": 1}), more);
    let table = json!({"stacks": [200, 900], "other_stacks": [400], "big_blind": 20, "small_blind": 10, "ante": 2});
    let calls = [
        two(json!({"rake": {"fraction": 0.05, "cap": 3}})),
        two(json!({"equity": icm, "table": table})),
        two(json!({"equity": {"model": "fgs", "payouts": [50, 30, 20]}, "table": {"table_stacks": [200, 900, 400], "seats": [0, 1], "big_blind": 20, "small_blind": 10, "ante": 2}})),
        two(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100}, "table": table})),
        two(json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+"}]}})),
        three(json!({"rake": {"fraction": 0.05, "cap": 3}})),
        three(json!({"equity": icm})),
        before(json!({"equity": icm})),
        before(json!({"equity": {"model": "mtt_icm", "payouts": [50, 30, 20], "other_stacks": [10, 20, 30]}})),
        before(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100}})),
        before(json!({"tree": {"type": "general"}, "postflop": {"type": "leafnet", "rounds": 1, "round_iterations": 2000, "cache_dir": ""}})),
    ];
    let mut met = std::collections::BTreeSet::new();
    for (op, mut args, more) in calls {
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args["save"] = json!(file);
        call(op, &args).unwrap_or_else(|e| panic!("{op} {more}: {e}"));
        let r = &mut std::fs::File::open(&file).unwrap();
        names(&theta_runtime::stored::read_summary(r).unwrap(), "summary", &mut met);
        let (kind, parts) = match op {
            "postflop_solve" => ("two", theta_postflop::save::Index::read(r).unwrap().meta),
            "nash" => {
                let i = theta_save::native::Index::read(r).unwrap();
                // (What the hand is built from and how it was dealt are refused by the name of an unknown field: `preflop_files.rs`.)
                names(&theta_save::inputs::without_ours(&i.settings), "before.settings", &mut met);
                names(&i.state, "before.state", &mut met);
                ("before", i.meta)
            }
            _ => ("three", theta_postflop::multiway::save::Index::read(r).unwrap().meta),
        };
        ["game", "tournament", "solved_with"].iter().for_each(|k| names(&parts[*k], &format!("{kind}.{k}"), &mut met));
        names(&parts["settings"]["results"], &format!("{kind}.settings.results"), &mut met);
    }
    // (A report's own rows are the answer of `postflop_report`; here what the file has around them.)
    let report = theta_save::report::Report::default().document(0);
    report.as_object().unwrap().keys().for_each(|k| _ = met.insert(format!("report.{k}")));
    let list = include_str!("data/silent_fields.txt");
    let new: Vec<&String> = met.iter().filter(|n| !list.lines().any(|l| l == n.as_str())).collect();
    assert!(new.is_empty(), "an older Theta would pass over these without a word. Must a reader know them: `needs` (theta_runtime::file_notes). Then add them to tests/data/silent_fields.txt:\n{}", new.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
}
