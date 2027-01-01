//! The 3-way page (`web/app/js/multiwaymodel.js`, `multiwaysettings.js`): the model alone (`tests/multiway_form.mjs` in
//! node), then held to the solver: a solve from the form gives the numbers of the same question written by hand; every
//! Advanced setting is taken, and one greyed out changes nothing; at every decision of solved trees the page has the same
//! player to act and the same pot. Skipped with a notice when node is missing.

use theta_runtime::error::Error;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

fn node(args: &[&str]) -> Option<(String, String, bool)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node").arg(here.join("tests/multiway_form.mjs")).arg(here.join("web/app/js")).args(args).output() {
        Ok(o) => Some((String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), o.status.success())),
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

fn cases() -> Option<Value> {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let (out, err, ok) = node(&["--cases"])?;
    assert!(ok, "{err}");
    Some(serde_json::from_str(&out).unwrap())
}

fn call(args: &Value) -> Result<Value, Error> {
    let mut a = args.clone();
    a["cache"] = json!(false);
    a["threads"] = json!(1);
    // Compared to the bit.
    a["device"] = json!("cpu");
    Ok(theta_api::call("postflop_solve_multiway", &a)?.json)
}

/// The players' EVs and gains, and the first decision; the solver's error otherwise.
fn solve(args: &Value) -> Result<Value, Error> {
    let r = call(args)?;
    Ok(json!([r["players"], r["iterations"], r["nodes"][0]["frequencies"], r["nodes"][0]["classes"]]))
}

#[test]
fn the_model_sends_reads_back_and_refuses() {
    if let Some((_, err, ok)) = node(&[]) {
        assert!(ok, "3-way form checks failed:\n{err}");
    }
}

#[test]
fn a_spot_from_the_form_solves_as_the_same_call_by_api() {
    let Some(all) = cases() else { return };
    let list = all["cases"].as_array().unwrap();
    let mut evs = vec![];
    for c in list {
        let name = c["name"].as_str().unwrap();
        let form = solve(&c["form"]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(Ok(&form), solve(&c["api"]).as_ref(), "{name}: from the form, and by API");
        evs.push((name, form[0].clone()));
    }
    assert_eq!(evs.len(), 9);
    for (name, x) in &evs[1..] {
        assert_ne!(x, &evs[0].1, "{name} solves as plain chip EV");
    }
}

#[test]
fn every_setting_does_what_the_form_says() {
    let Some(all) = cases() else { return };
    let list = all["settings"].as_array().unwrap();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            s.spawn(|| loop {
                let Some(c) = list.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { return };
                let got = solve(&c["args"]);
                let wrong = match (&got, c.get("forced").map(solve)) {
                    (Err(e), _) => Some(format!("{}: refused: {e}", c["name"])),
                    (Ok(a), Some(Ok(b))) if *a != b => Some(format!("{}: greyed out ({}), but it changes the answer", c["name"], c["why"])),
                    _ => None,
                };
                bad.lock().unwrap().extend(wrong);
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(list.len() > 50 && bad.is_empty(), "{} of {}:\n{}", bad.len(), list.len(), bad.join("\n"));
}

#[test]
fn the_table_of_every_decision_is_the_trees() {
    let Some(all) = cases() else { return };
    let river = &all["cases"][0]["form"];
    let turn = all["settings"].as_array().unwrap().iter().find(|c| c["name"] == "turn").unwrap()["args"].clone();
    // Short and unequal stacks: calls for less, side pots, players all-in while the others go on.
    let mut uneven = river.clone();
    for (p, s) in [6.0, 14.0, 30.0].iter().enumerate() {
        uneven["players"][p]["stack"] = json!(s);
    }
    uneven["cap"] = json!(3);
    let mut four = uneven.clone();
    let players = four["players"].as_array_mut().unwrap();
    players.insert(1, json!({"name": "HJ", "stack": 9, "range": "88,AJs,T9s"}));
    let mut seen = 0;
    for (args, lines) in [(river, vec!["x-x-x"]), (&uneven, vec!["x-x-x", "b6"]), (&four, vec!["x-x-x-x"]), (&turn, vec!["x-x-x", "x-x-x-/Ah", "x-x-x-/Ah-x", "x-x-x-/Ah-x-x-x", "x-x-x-/Tc-x-b5.94"])] {
        let mut a = args.clone();
        a["lines"] = json!(lines);
        a["iterations"] = json!(20);
        let r = call(&a).unwrap();
        let mut nodes = r["nodes"].as_array().unwrap().clone();
        nodes.extend(r["lines"].as_array().unwrap().iter().cloned());
        let chips = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>();
        let whole = a["pot"].as_f64().unwrap() + a["players"].as_array().unwrap().iter().map(|p| p["stack"].as_f64().unwrap()).sum::<f64>();
        for n in &nodes {
            let t = &n["table"];
            assert!((t["pot"].as_f64().unwrap() + chips(&t["behind"]) - whole).abs() < 1e-9, "{n}");
            assert!((t["pot_start"].as_f64().unwrap() + chips(&t["put"]) - t["pot"].as_f64().unwrap()).abs() < 1e-9, "{n}");
            // The tree has the pot at its decisions.
            if let Some(pot) = n["pot"].as_str() {
                assert_eq!(pot.parse::<f64>().unwrap(), t["pot"].as_f64().unwrap(), "{n}");
                seen += 1;
            }
        }
    }
    assert!(seen > 60, "only {seen} decisions");
}

/// Players called "A", "B", "C" or "BU": opened from their file, shown, nodelocked and solved again under those names. until 2026-12-29 the
/// form called them BB, CO and BTN and the nodelock did not: "No player".
#[test]
fn players_keep_the_names_of_their_file() {
    let Some(all) = cases() else { return };
    let dir = theta_runtime::tempdir::TempDir::new("multiway-names");
    let mut asked = vec![];
    let names = [vec!["A", "B", "C"], vec!["BB", "CO", "BU"], vec!["A", "B", "C", "D"]];
    for (i, names) in names.iter().enumerate() {
        let mut a = all["cases"][0]["form"].clone();
        let one = a["players"][0].clone();
        a["players"] = names.iter().map(|n| { let mut p = one.clone(); p["name"] = json!(n); p }).collect();
        a.as_object_mut().unwrap().remove("seats");
        a["bunching"] = json!("none");
        for (k, v) in [("small_blind", 0.5), ("big_blind", 1.0), ("ante", 0.0)] {
            a[k] = json!(v);
        }
        a["iterations"] = json!(5);
        a["save"] = json!(dir.join(format!("{i}.theta")));
        call(&a).unwrap();
        let r = theta_api::call("postflop_load_multiway", &json!({"file": a["save"], "detail_depth": 1})).unwrap().json;
        asked.push(json!({"spot": r["spot"], "node": r["nodes"][0]}));
    }
    let file = dir.join("spots.json");
    std::fs::write(&file, json!(asked).to_string()).unwrap();
    let Some((out, err, ok)) = node(&["--names", file.to_str().unwrap()]) else { return };
    assert!(ok, "{err}");
    let back: Vec<Value> = serde_json::from_str(&out).unwrap();
    for (names, b) in names.iter().zip(&back) {
        assert_eq!((b["actor"].as_str(), b["other"].as_str()), (Some(names[0]), Some(names[1..].join(", ").as_str())));
        let r = call(&b["args"]).unwrap_or_else(|e| panic!("{names:?}: {e}"));
        assert_eq!(r["players"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect::<Vec<_>>(), *names);
        assert_eq!(b["args"]["locks"][0]["player"], names[0]);
    }
}

/// A player all-in before the board: what each put in says who can win which pot, so the form sends it back as the file has it, for chips and for
/// prizes; the table shows him with nothing behind and never to act.
#[test]
fn a_player_all_in_before_the_board_comes_back_whole() {
    let Some(all) = cases() else { return };
    let dir = theta_runtime::tempdir::TempDir::new("multiway-all-in");
    let mut asked = vec![];
    let mut first = vec![];
    for (i, name) in ["nodelock", "ICM"].iter().enumerate() {
        let mut a = all["cases"].as_array().unwrap().iter().find(|c| c["name"] == *name).unwrap()["form"].clone();
        a.as_object_mut().unwrap().remove("locks");
        for (k, v) in [("small_blind", json!(0.5)), ("big_blind", json!(1.0)), ("ante", json!(0.0)), ("bunching", json!("none")), ("iterations", json!(20)), ("save", json!(dir.join(format!("{i}.theta"))))] {
            a[k] = v;
        }
        let pot = a["pot"].as_f64().unwrap();
        for (p, put) in [(0, pot * 0.2), (1, pot * 0.4), (2, pot * 0.4)] {
            a["players"][p]["invested"] = json!(put);
        }
        a["players"][0]["stack"] = json!(0);
        if let Some(seat) = a["players"][0]["seat"].as_u64() {
            a["table_stacks"][seat as usize] = json!(0);
        }
        let r = call(&a).unwrap_or_else(|e| panic!("{name}: {e}"));
        let t = &r["nodes"][0]["table"];
        assert_eq!((&t["behind"][0], &r["nodes"][0]["player"]), (&json!(0.0), &a["players"][1]["name"]), "{name}: {t}");
        let back = theta_api::call("postflop_load_multiway", &json!({"file": a["save"], "detail_depth": 1})).unwrap().json;
        asked.push(json!({"spot": back["spot"], "node": back["nodes"][0]}));
        first.push(r["players"].clone());
    }
    let file = dir.join("spots.json");
    std::fs::write(&file, json!(asked).to_string()).unwrap();
    let Some((out, err, ok)) = node(&["--names", file.to_str().unwrap()]) else { return };
    assert!(ok, "{err}");
    for (b, was) in serde_json::from_str::<Vec<Value>>(&out).unwrap().iter().zip(&first) {
        let mut again = b["args"].clone();
        again.as_object_mut().unwrap().remove("locks");
        let r = call(&again).unwrap();
        assert_eq!(&r["players"], was, "the same game again");
    }
}

/// The forms name positions while no solver has been asked: the seats they mean and the order after the flop are the engine's.
#[test]
fn positions_and_their_order_are_the_engines() {
    let Some((out, err, ok)) = node(&["--seats"]) else { return };
    assert!(ok, "{err}");
    let all: Vec<Value> = serde_json::from_str(&out).unwrap();
    assert_eq!(all.len(), 15);
    for x in all {
        let (n, dead) = (x["n"].as_u64().unwrap() as usize, x["dead"].as_bool().unwrap());
        let names = theta_preflop::positions::seat_names(n, dead);
        let at = x["at"].as_array().unwrap();
        // Nine with a dead small blind: the first seat is one more than the names the app has.
        let first = usize::from(n == 9 && dead);
        assert_eq!(at.len(), n - first, "{x}");
        for (position, seat) in at.iter().map(|p| (p[0].as_str().unwrap(), &names[p[1].as_u64().unwrap() as usize])) {
            match position {
                "BTN" => assert_eq!(seat, "BU", "{x}"),
                // (The engine counts the early seats from the first one, the app from the last.)
                "U7" | "U8" | "U9" => assert!(seat.starts_with("UTG"), "{x}"),
                p => assert!(seat == p || (p == "LJ" || p == "HJ") && seat == "UTG", "{x}: {p} is {seat}"),
            }
        }
        if let Some(order) = x["order"].as_array() {
            let mut seats: Vec<usize> = (first..n).collect();
            seats.sort_by_key(|&s| theta_preflop::betting::postflop_place(n, dead, s));
            assert_eq!(order.iter().map(|s| s.as_u64().unwrap() as usize).collect::<Vec<_>>(), seats, "{x}");
        }
    }
}

/// The calls after their files were opened in the form and asked again.
fn asked_again(calls: &[Value]) -> Option<Vec<Value>> {
    let dir = theta_runtime::tempdir::TempDir::new("multiway-again");
    let spots: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut a = c.clone();
            a["save"] = json!(dir.join(format!("{i}.theta")));
            call(&a).unwrap_or_else(|e| panic!("{e}: {c}"));
            theta_api::call("postflop_load_multiway", &json!({"file": a["save"]})).unwrap_or_else(|e| panic!("{e}: {c}")).json["spot"].clone()
        })
        .collect();
    let file = dir.join("spots.json");
    std::fs::write(&file, json!(spots).to_string()).unwrap();
    let (out, err, ok) = node(&["--again", file.to_str().unwrap()])?;
    assert!(ok, "{err}");
    Some(serde_json::from_str(&out).unwrap())
}

/// A river nobody bets on: `players` as (stack, invested, hand).
fn river(pot: f64, players: &[(f64, f64, &str)], more: Value) -> Value {
    let players: Vec<Value> = players.iter().zip(["A", "B", "C", "D"]).map(|((stack, put, hand), name)| json!({"name": name, "stack": stack, "invested": put, "range": hand})).collect();
    let mut v = json!({"board": "Kc Qd 7h 4s 2c", "pot": pot, "players": players, "bets": {"river": {"bet": [], "raise": [], "allin": false}}, "iterations": 1, "bunching": "none", "ante": 0, "small_blind": 0.5, "big_blind": 1});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

/// Who can win which part of the pot, worked by hand, from the call and from the form after its file was opened there; and what the call is told.
#[test]
fn the_form_asks_the_same_pots_again() {
    let codes = |r: &Value| r["warnings"].as_array().map_or(vec![], |w| w.iter().map(|x| x["code"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    let hj = |bb: f64| [(50.0, 8.0, "QsQh"), (0.0, bb, "KsKh"), (50.0, 8.0, "JsJh")];
    let six = json!({"in_pot": ["LJ", "CO", "BTN"], "players": 6});
    let with = |seats: &Value, more: Value| {
        let mut v = json!({"seats": seats});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let table = |v: &mut Value, stacks: Value, seats: [usize; 3]| {
        v["table_stacks"] = stacks;
        seats.iter().enumerate().for_each(|(i, s)| v["players"][i]["seat"] = json!(s));
    };
    let mut ante = river(22.6, &[(30.0, 10.0, "QsQh"), (0.0, 0.1, "KsKh"), (30.0, 10.0, "JsJh")], json!({"ante": 0.2, "ante_type": "regular"}));
    table(&mut ante, json!([40, 40, 40, 30, 0, 30, 40, 40]), [3, 4, 5]);
    let dead = json!({"in_pot": ["HJ", "CO", "BTN"], "players": 4, "dead_sb": true});
    let list: Vec<(&str, Value, [f64; 3], Vec<&str>)> = vec![
        ("folded blinds", river(17.7, &hj(0.2), with(&six, json!({}))), [16.7, 1.0, 0.0], vec![]),
        ("a pot a hundredth short", river(17.69, &hj(0.2), with(&six, json!({}))), [16.69, 1.0, 0.0], vec![]),
        ("a pot far too small", river(17.0, &hj(0.2), with(&six, json!({}))), [16.0, 1.0, 0.0], vec!["pot_too_small"]),
        ("an opener who folded, not said", river(21.0, &hj(1.0), with(&six, json!({}))), [14.0, 7.0, 0.0], vec!["pot_not_explained"]),
        ("an opener who folded, said", river(21.0, &hj(1.0), with(&six, json!({"folded_invested": [2.5]}))), [15.5, 5.5, 0.0], vec![]),
        ("everybody who folded, no seats", river(21.0, &hj(1.0), json!({"folded_invested": [2.5, 0.5, 1]})), [15.5, 5.5, 0.0], vec![]),
        ("no seats", river(17.7, &hj(0.2), json!({})), [15.6, 2.1, 0.0], vec!["pot_not_explained"]),
        ("part of a regular ante at eight seats", ante, [21.8, 0.8, 0.0], vec![]),
        ("a dead small blind", river(22.2, &[(30.0, 10.0, "QsQh"), (0.0, 0.2, "KsKh"), (30.0, 10.0, "JsJh")], with(&dead, json!({"ante": 1, "ante_type": "bb_ante_first"}))), [20.4, 1.8, 0.0], vec![]),
    ];
    let calls: Vec<Value> = list.iter().map(|x| x.1.clone()).collect();
    let Some(again) = asked_again(&calls) else { return };
    for ((what, first, want, told), back) in list.iter().zip(&again) {
        for (which, a) in [("the call", first), ("from the form", back)] {
            let r = call(a).unwrap_or_else(|e| panic!("{what}, {which}: {e}"));
            let got: Vec<f64> = r["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).collect();
            assert!(got.iter().zip(want).all(|(x, y)| (x - y).abs() < 1e-3), "{what}, {which}: {got:?}, not {want:?}: {a}");
            assert_eq!(codes(&r), *told, "{what}, {which}");
        }
    }
    for (more, says) in [(json!({"folded_invested": [9]}), "and the pot is 21"), (json!({"folded_invested": [1, 1, 1, 1]}), "folded_invested: 4 players"), (json!({"folded_invested": [-1]}), "folded_invested")] {
        let e = call(&river(21.0, &hj(1.0), with(&six, more.clone()))).unwrap_err();
        assert!(e.to_string().contains(says), "{more}: {e}");
    }
}

/// Random hands with a player all-in before the board, as a call can say them (seats or table_stacks or neither, every ante, a dead small blind, 3 to 9 seats, chips and
/// prizes, folded players told of or not, a pot a little off): the file opened in the form and asked again has the same pots.
#[test]
fn every_way_to_say_a_hand_goes_through_the_form() {
    use theta_api::postflop::multiway::parse;
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut roll = |k: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) as usize % k
    };
    let mut calls = vec![];
    while calls.len() < 240 {
        let (n, k) = (3 + roll(7), 3 + roll(2));
        let dead_sb = roll(4) == 0;
        if k > n {
            continue;
        }
        // Seats in preflop order; with a dead small blind the last but one is the button.
        let names: Vec<&str> = {
            let all = ["U9", "U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
            let all: Vec<&str> = all.into_iter().filter(|x| !dead_sb || *x != "SB").collect();
            if n > all.len() {
                continue;
            }
            all[all.len() - n..].to_vec()
        };
        let mut seats: Vec<usize> = (0..n).collect();
        (1..n).rev().for_each(|i| seats.swap(i, roll(i + 1)));
        seats.truncate(k);
        seats.sort_by_key(|&s| match names[s] { "SB" => 0, "BB" => 1, _ => 2 + s });
        let kind = ["none", "regular", "bb_ante_first", "bb_blind_first"][roll(4)];
        let ante = if kind == "none" { 0.0 } else { [0.15, 1.0][roll(2)] };
        let to = 2.0 + roll(12) as f64;
        let mut pot = 0.0;
        let mut table = vec![0.0; n];
        let mut folded = vec![];
        for s in 0..n {
            let blind = match names[s] { "SB" => 0.5, "BB" => 1.0, _ => 0.0 };
            let own = if kind == "regular" || kind != "none" && names[s] == "BB" { ante } else { 0.0 };
            if seats.contains(&s) {
                continue;
            }
            table[s] = 20.0 + roll(50) as f64;
            let opened = blind == 0.0 && roll(3) == 0;
            let put = if opened { to.min(2.5) } else { blind } + own;
            if opened {
                folded.push(put);
            }
            pot += put;
        }
        let players: Vec<Value> = seats
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                let own = if kind == "regular" || kind != "none" && names[s] == "BB" { ante } else { 0.0 };
                let short = i == k - 1 && roll(2) == 0 || i == 1;
                let start = if short { 0.05 * (1 + roll(60)) as f64 } else { to + own + roll(60) as f64 };
                let put = f64::min(start, to + own);
                table[s] = ((start - put) * 100.0).round() / 100.0;
                pot += put;
                let (name, hand) = [("A", "QsQh"), ("B", "KsKh"), ("C", "JsJh"), ("D", "7s7c")][i];
                json!({"name": name, "stack": table[s], "invested": (put * 100.0).round() / 100.0, "range": hand})
            })
            .collect();
        let off = [0.0, 0.0, -0.01, 0.01][roll(4)];
        let mut a = river(((pot + off) * 100.0).round() / 100.0, &[], json!({"players": players, "ante": ante}));
        if kind != "none" {
            a["ante_type"] = json!(kind);
        }
        let how = roll(5);
        if how < 2 {
            a["seats"] = json!({"in_pot": seats.iter().map(|&s| names[s]).collect::<Vec<_>>()});
            if roll(4) > 0 {
                a["seats"]["players"] = json!(n);
            }
            if dead_sb {
                a["seats"]["dead_sb"] = json!(true);
            }
        } else if how < 4 {
            a["table_stacks"] = json!(table);
            seats.iter().enumerate().for_each(|(i, &s)| a["players"][i]["seat"] = json!(s));
            // (Said where the button folded: his place alone does not show it.)
            if dead_sb && !seats.contains(&(n - 2)) {
                a["seats"] = json!({"in_pot": seats.iter().map(|&s| names[s]).collect::<Vec<_>>(), "players": n, "dead_sb": true});
            }
            if roll(2) == 0 {
                a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
            }
        } else if roll(2) == 0 {
            // Called by positions, and nothing said of who sits where.
            seats.iter().enumerate().for_each(|(i, &s)| a["players"][i]["name"] = json!(names[s]));
        }
        if !folded.is_empty() && roll(2) == 0 {
            a["folded_invested"] = json!(folded);
        }
        if roll(6) == 0 {
            ["small_blind", "big_blind"].iter().for_each(|k| drop(a.as_object_mut().unwrap().remove(*k)));
            // (The form names its blinds, and a big blind has a say in how finely chips are counted: said here, both are counted alike.)
            a["parts_of_a_chip"] = json!(10_000);
        }
        if roll(8) == 0 {
            a.as_object_mut().unwrap().remove("folded_invested");
            (0..k).for_each(|i| drop(a["players"][i].as_object_mut().unwrap().remove("invested")));
        }
        // (A big blind all-in for part of the ante and the like may be no hand at all.)
        if parse(&a).is_ok() {
            calls.push(a);
        }
    }
    let Some(again) = asked_again(&calls) else { return };
    let (mut wrong, mut layered) = (vec![], 0);
    for (a, b) in calls.iter().zip(&again) {
        let before = parse(a).unwrap().payoff.before;
        layered += u32::from(before != Default::default());
        match parse(b) {
            Ok(p) if p.payoff.before == before && p.cfg.pot == parse(a).unwrap().cfg.pot => {}
            r => wrong.push(format!("{a}\n  -> {b}\n  {before:?}\n  {:?}", r.map(|p| p.payoff.before))),
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), calls.len(), wrong.iter().take(3).cloned().collect::<Vec<_>>().join("\n"));
    assert!(layered > 150, "{layered}");
}
