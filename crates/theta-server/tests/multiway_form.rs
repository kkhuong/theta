//! The 3-way page (`web/app/js/multiwaymodel.js`, `multiwaysettings.js`): the model alone (`tests/multiway_form.mjs` in
//! node), then held to the solver: a solve from the form gives the numbers of the same question written by hand; every
//! Advanced setting is taken, and one greyed out changes nothing; at every decision of solved trees the page has the same
//! player to act and the same pot. Skipped with a notice when node is missing.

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

fn call(args: &Value) -> Result<Value, String> {
    let mut a = args.clone();
    a["cache"] = json!(false);
    a["threads"] = json!(1);
    // Compared to the bit.
    a["device"] = json!("cpu");
    Ok(theta_api::call("postflop_solve_multiway", &a)?.json)
}

/// The players' EVs and gains, and the first decision; the solver's error otherwise.
fn solve(args: &Value) -> Result<Value, String> {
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
        let names = theta_preflop::named::seat_names(n, dead);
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
