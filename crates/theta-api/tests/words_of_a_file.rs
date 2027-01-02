//! Every word of a file of three and more players and of a hand before the flop, one after the other: taken away, misspelled, of another kind, impossible,
//! and with a name nobody knows beside it. Each is refused with its name and the file's, or it is on the list here with its reason. (Two players:
//! theta-study `spots/words_tests.rs`.)

use serde_json::{json, Value};
use theta_runtime::stored::mangled;
use theta_runtime::words::all_refused;

/// Of every kind of file: names a newer Theta may add (told by the answer, `file_info.not_known_here`), and what is for people alone.
const EVERY: &[(&str, &str)] = &[
    ("zzz: unknown", "beside all"), ("layout.zzz: unknown", "beside the layout"),
    ("game.", "the game in words; it is built from settings.inputs"), 
    ("solved_with", "the machines it ran on"), ("writer: impossible", "free text; a newer version in it is told"), ("layout.", "how the records lie, for other programs; the order of the hands, read here, is refused"),
    ("settings.inputs.poker_game: impossible", "\"does not solve ...\""), ("settings.inputs.betting: impossible", "\"does not solve ...\""),
];

fn call(op: &str, args: &Value) -> Result<Value, String> {
    // (HRC shows every hand on one board.)
    theta_api::call_uncached(op, args).map(|o| o.json)
}


const HRCS: (&str, &str) = ("settings.hrc.", "refused by settings.sha256: HRC's words of the same hand");
const PRIZES: (&str, &str) = ("tournament.", "the tournament in words; a contradiction to the settings is told");
const TEXT: (&str, &str) = ("written_as: impossible", "free text");
const LIST: (&str, &str) = ("settings.inputs: of another kind", "refused as \"what the hand is built from\"");

/// `solve` with `args` saved, and each wrong word of its file opened by `open`.
fn walk(solve: &str, mut args: Value, open: &str, by: &str, more: &[(&str, &str)]) {
    let dir = theta_runtime::tempdir::TempDir::new("words");
    let (good, bad) = (dir.path().join("good.theta"), dir.path().join("bad.theta"));
    args["save"] = json!(good);
    call(solve, &args).unwrap_or_else(|e| panic!("{e}"));
    let bytes = std::fs::read(&good).unwrap();
    let mut words = Value::Null;
    mangled::meta(&bytes, |m| words = m.clone());
    let opening = json!({by: bad, "threads": 1});
    let passed: Vec<_> = more.iter().chain(EVERY).copied().collect();
    let refused = all_refused(&words, "bad.theta", &passed, &mut |w| {
        std::fs::write(&bad, mangled::meta(&bytes, |m| *m = w.clone())).unwrap();
        Ok(call(open, &opening).map(drop)?)
    });
    assert!(refused.is_empty(), "{} of them:\n{}", refused.len(), refused.join("\n"));
}

#[test]
fn three_players() {
    let seats: Vec<Value> = [("SB", "KK,QQ"), ("BB", "AA,KJ"), ("BTN", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let args = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50], "raise": []}, "cap": 1, "threads": 1, "players": seats, "iterations": 40, "target_exploitability": 0.001, "check_every": 7, "mccfr_samples": 77,
        "spike_guard": true, "spike_grace": 0.4, "evaluator": "general", "ante": 1.5, "ante_type": "regular", "equity": {"model": "icm", "payouts": [50, 30, 20]},
        "locks": [{"line": "", "player": "SB", "strategy": {"x": "KK,QQ"}}]});
    walk("postflop_solve_multiway", args, "postflop_load_multiway", "file", &[
        PRIZES, TEXT, ("checks.made[0]: missing", "a look fewer: how many a solve made is not said elsewhere"), ("method.zzz: unknown", "beside the method"), ("settings.zzz: unknown", "beside the settings"), ("settings.target.zzz: unknown", "beside the target"),
        ("settings.results.zzz: unknown", "beside the results"), ("settings.pot_worth.zzz: unknown", "beside what the pot is worth"),
        // Told, not refused: a file whose numbers this Theta counts otherwise opens, and says so.
        ("settings.results.", "compared with what is measured on opening"), ("settings.pot_worth.", "compared with what this Theta pays"),
        ("settings.inputs.payoffs.model.payouts[", "refused by the fingerprint: any prizes are possible ones"),
        // As typed, to fill the form.
        ("settings.spot.bets.", "sizes in any of a call's forms; the tree is settings.inputs.tree"),
        ("settings.spot.players[0].name", "a name somebody typed"), ("settings.spot.players[2].name", "a name somebody typed"),
        ("settings.spot.equity.payouts[", "the amounts are settings.inputs.payoffs'"),
    ]);
}

/// The player of a nodelock is a number in the file, and in its answer the name a call has, by which the app shows it and sends it again.
#[test]
fn a_nodelock_opens_with_the_players_name() {
    let dir = theta_runtime::tempdir::TempDir::new("lock-name");
    let file = dir.path().join("a.theta");
    let seats: Vec<Value> = [("SB", "KK,QQ"), ("BB", "AA,KJ"), ("BTN", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let mut args = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50], "raise": []}, "cap": 1, "threads": 1, "players": seats, "iterations": 5, "bunching": "none", "ante": 0,
        "locks": [{"line": "x", "player": "BB", "strategy": {"x": "KJ", "b15": "AA"}}, {"line": "", "player": "SB", "strategy": {"x": "KK"}, "until_iteration": 3}], "save": file});
    call("postflop_solve_multiway", &args).unwrap();
    // One action of several gone is a nodelock of the rest: not the one the numbers were solved with. As is a nodelock the settings leave out.
    let (bytes, bad) = (std::fs::read(&file).unwrap(), dir.path().join("bad.theta"));
    for change in [|l: &mut Vec<Value>| drop(l[0]["strategy"].as_object_mut().unwrap().remove("b15")), |l: &mut Vec<Value>| drop(l.remove(0))] {
        std::fs::write(&bad, mangled::meta(&bytes, |m| change(m["settings"]["locks"].as_array_mut().unwrap()))).unwrap();
        let e = call("postflop_load_multiway", &json!({"file": bad, "threads": 1})).unwrap_err();
        assert!(e.contains("settings.locks: ") && e.contains("nodelock at 'x'"), "{e}");
    }
    // (The second nodelock's time is over: its line is free in the numbers, and the file opens.)
    let spot = call("postflop_load_multiway", &json!({"file": file, "threads": 1})).unwrap()["spot"].clone();
    assert_eq!((&spot["locks"][0]["player"], &spot["locks"][1]["player"]), (&json!("BB"), &json!("SB")), "{spot}");
    args["locks"] = spot["locks"].clone();
    call("postflop_solve_multiway", &args).unwrap();
    // What works for two players only says that, not where else the file opens.
    for (op, sizes) in [("postflop_accuracy_at", None), ("postflop_solve_on", None), ("postflop_other_sizes", Some(json!([50])))] {
        let mut args = json!({"file": file, "line": ""});
        if let Some(sizes) = sizes {
            args["sizes"] = sizes;
        }
        let e = call(op, &args).unwrap_err();
        assert!(e.contains("for two players only so far"), "{op}: {e}");
    }
}

#[test]
fn a_dealt_hand() {
    let args = json!({"stacks": [1500, 900, 2200], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular", "engine": "monte_carlo", "threads": 1, "iterations": 300, "seed": 7,
        "equity": {"model": "icm", "payouts": [50, 30, 20]}});
    walk("nash", args, "load", "path", &[
        ("settings.accuracy.", "refused by the checksum over it"),
        PRIZES, HRCS, TEXT, LIST, ("settings.inputs.payoffs.payouts[", "refused by the fingerprint: any prizes are possible ones"),
    ]);
}

#[test]
fn an_enumerated_hand() {
    let args = json!({"stacks": [1500, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "enumerated", "threads": 1, "iterations": 20, "locks": [{"node": 0, "action": 1, "range": "22+"}]});
    walk("nash", args, "load", "path", &[HRCS, TEXT, LIST]);
}

/// A file has its board in the one form Theta writes, however it was typed; one from before that is refused in words about the file, not about a board
/// nobody typed just now.
#[test]
fn the_board_of_a_file_is_in_one_form() {
    let two = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "stack": 60, "ante": 0, "oop_range": "KK", "ip_range": "AA", "threads": 1, "max_iterations": 10});
    let seats = ["KK", "AA", "TT"].map(|r| json!({"stack": 60, "range": r}));
    let three = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "players": seats, "threads": 1, "iterations": 10});
    let dir = theta_runtime::tempdir::TempDir::new("boards");
    for (solve, mut args, open) in [("postflop_solve", two, "postflop_load"), ("postflop_solve_multiway", three, "postflop_load_multiway")] {
        let file = dir.path().join(format!("{solve}.theta"));
        args["save"] = json!(file);
        call(solve, &args).unwrap_or_else(|e| panic!("{e}"));
        let bytes = std::fs::read(&file).unwrap();
        let mut board = Value::Null;
        std::fs::write(&file, mangled::meta(&bytes, |m| board = std::mem::replace(&mut m["settings"]["spot"]["board"], json!("Kc,Qd,7h,4s,2c")))).unwrap();
        assert_eq!(board, "KcQd7h4s2c", "{solve}");
        let e = call(open, &json!({"file": file})).unwrap_err();
        let plain = theta_runtime::fault::of(&e).unwrap().plain;
        assert!(e.contains("saved by an earlier Theta") && e.contains("solve the spot again") && !e.contains("Write the board"), "{e}");
        assert!(plain.contains("older version"), "{plain}");
    }
}
