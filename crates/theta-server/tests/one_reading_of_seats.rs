//! What the two players of a spot are called in `bets` and `runout_bets`: the app (`web/app/js/betsizes.js` twoNames) reads the seats of a request as the
//! solver does, its own example for "Sizes by runout" is solved as it stands, and a spot goes through the form with its players' own sizes. Skipped with a
//! notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_study::spots::{bets::two_players, bunching::Seats};

/// What `script` prints, with `args` as its `given` and the app's folder as `app`.
fn node(script: &str, given: &Value) -> Option<Value> {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/app/js");
    let head = "const app = process.argv[1], given = JSON.parse(process.argv[2]); globalThis.localStorage ??= { getItem: () => null, setItem() {} };";
    let out = Command::new("node")
        .args(["--input-type=module", "-e", &format!("{head}{script}")])
        .arg(format!("file://{}", app.display()))
        .arg(given.to_string())
        .output();
    match out {
        Ok(o) => {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            Some(serde_json::from_slice(&o.stdout).unwrap())
        }
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

#[test]
fn the_app_reads_seats_as_the_solver_does() {
    let seats = [
        Value::Null,
        json!({}),
        json!({"oop": "BB", "ip": "BTN"}),
        json!({"oop": "bb", "ip": "Btn"}),
        json!({"oop": "BB"}),
        json!({"oop": "BB", "in_pot": ["CO", "SB"]}),
        json!({"in_pot": ["BB", "BTN"]}),
        json!({"in_pot": ["BTN", "BB"]}),
        json!({"in_pot": ["btn", "sb"], "players": 6}),
        json!({"in_pot": ["SB", "BB"], "players": 2}),
        json!({"in_pot": ["SB", "BB"], "players": 3}),
        json!({"in_pot": ["BB", "CO", "BTN"]}),
        json!({"in_pot": ["BB", "UTG"]}),
        json!({"in_pot": ["BB"]}),
    ];
    let solver: Vec<[String; 2]> = seats
        .iter()
        .flat_map(|s| {
            let read: Option<Seats> = serde_json::from_value(s.clone()).unwrap();
            [None, Some(2)].map(|at_the_table| two_players(read.as_ref(), at_the_table))
        })
        .collect();
    let script = "const { twoNames } = await import(`${app}/betsizes.js`); console.log(JSON.stringify(given.flatMap((s) => [twoNames(s), twoNames(s, { table_stacks: [20, 20] })])));";
    if let Some(app) = node(script, &json!(seats)) {
        assert_eq!(app, json!(solver));
    }
}

/// Of a new form, of one that cannot say who sat where, and on a turn: what the empty field shows is solved with what the form sends beside it.
#[test]
fn the_example_for_sizes_by_runout_is_solved() {
    let script = "const P = await import(`${app}/postflopform.js`), { seatsArg } = await import(`${app}/seats.js`), { POSTFLOP_SETTINGS } = await import(`${app}/postflopsettings.js`);
        const rules = POSTFLOP_SETTINGS.find((s) => s.key === 'runoutBets');
        console.log(JSON.stringify(given.map((more) => { const f = { ...P.freshForm(), ...more }; return { seats: seatsArg(f) ?? null, rules: JSON.parse(rules.placeholder(f)) }; })));";
    let forms = json!([{"posGuess": false}, {"posGuess": true}, {"posGuess": false, "oopPos": "SB", "ipPos": "CO", "board": "Kh7d2c5s"}]);
    let Some(shown) = node(script, &forms) else {
        return;
    };
    for (i, x) in shown.as_array().unwrap().iter().enumerate() {
        assert_eq!(x["seats"].is_null(), i == 1, "{x}");
        let board = if i == 2 { "Kh7d2c5s" } else { "Kh7d2c" };
        let mut args = json!({"board": board, "pot": 10, "stack": 30, "ante": 0, "bunching": "none", "oop_range": "QQ", "ip_range": "JJ", "bets": {"bet": "50", "raise": ""},
            "runout_bets": x["rules"], "estimate_only": true});
        if !x["seats"].is_null() {
            args["seats"] = x["seats"].clone();
        }
        theta_api::call("postflop_solve", &args).unwrap_or_else(|e| panic!("{args}: {e}"));
    }
}

#[test]
fn own_sizes_go_through_the_form_however_the_seats_were_said() {
    let script = "const P = await import(`${app}/postflopform.js`);
        console.log(JSON.stringify(given.map((s) => P.spotForm({}, P.solveSpotFields(s, 1).fields).ownSizes)));";
    let spot = |seats: Value, first: &str| json!({"board": "Kh7d2c", "pot": 10, "stack": 30, "oop_range": "QQ", "ip_range": "JJ", "seats": seats, "bets": {"bet": "50", first: {"flop": {"bet": "20"}}}});
    let spots = json!([
        spot(json!({"in_pot": ["BTN", "BB"]}), "BB"),
        spot(json!({"oop": "bb", "ip": "btn"}), "BB"),
        spot(Value::Null, "oop")
    ]);
    if let Some(own) = node(script, &spots) {
        for x in own.as_array().unwrap() {
            assert_eq!(x["oopBet"]["flop"], "20", "{own}");
        }
    }
}

/// Donk bets for everybody are of everybody but the last to act: a spot of 3 or 4 players with them goes through the 3-way page and is solved again, the same.
#[test]
fn donk_bets_for_everybody_go_through_the_form() {
    let script = "const M = await import(`${app}/multiwaymodel.js`);
        console.log(JSON.stringify(given.map((s) => M.requestOf(M.spotForm(null, M.requestFields(s).fields)))));";
    let spot = |names: &[&str]| {
        let players: Vec<Value> = names
            .iter()
            .zip(["KK,A5s", "QQ,AKs", "JJ,T9s", "99,KQs"])
            .map(|(n, r)| json!({"name": n, "stack": 60, "range": r}))
            .collect();
        json!({"board": "Kh7d2c5s", "pot": 20, "ante": 0, "bunching": "none", "cap": 2, "round_to": 1, "iterations": 3, "check_every": 3, "threads": 1, "cache": false, "device": "cpu", "players": players,
            "bets": {"turn": {"bet": "66", "raise": ""}, "river": {"bet": "25,80", "raise": "", "donk": "20"}}})
    };
    let spots = [spot(&["SB", "BB", "BTN"]), spot(&["SB", "BB", "CO", "BTN"])];
    let Some(sent) = node(script, &json!(spots)) else {
        return;
    };
    for (spot, mut sent) in spots.iter().zip(sent.as_array().unwrap().clone()) {
        let names: Vec<&str> = spot["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        for name in &names[..names.len() - 1] {
            assert_eq!(sent["bets"][name]["river"]["donk"], "20", "{sent}");
        }
        assert!(sent["bets"].get(names[names.len() - 1]).is_none(), "{sent}");
        for k in ["iterations", "check_every", "threads", "device", "cache"] {
            sent[k] = spot[k].clone();
        }
        let solve = |args: &Value| {
            let answer = theta_api::call("postflop_solve_multiway", args)
                .unwrap_or_else(|e| panic!("{args}: {e}"))
                .json;
            (answer["players"].clone(), answer["nodes"].clone())
        };
        assert_eq!(solve(spot), solve(&sent));
    }
}
