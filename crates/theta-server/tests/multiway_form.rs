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
fn the_page_follows_every_line_as_the_solver_does() {
    let Some(all) = cases() else { return };
    let dir = theta_runtime::tempdir::TempDir::new("multiway-replay");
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
    let mut spots = vec![];
    for (args, lines) in [(river, vec!["x-x-x"]), (&uneven, vec!["x-x-x", "b6"]), (&four, vec!["x-x-x-x"]), (&turn, vec!["x-x-x", "x-x-x-/Ah", "x-x-x-/Ah-x", "x-x-x-/Ah-x-x-x", "x-x-x-/Tc-x-b5.94"])] {
        let mut a = args.clone();
        a["lines"] = json!(lines);
        a["iterations"] = json!(20);
        let r = call(&a).unwrap();
        let mut nodes = r["nodes"].as_array().unwrap().clone();
        nodes.extend(r["lines"].as_array().unwrap().iter().cloned());
        let nodes: Vec<Value> = nodes.iter().map(|n| json!({"path": n["path"], "player": n["player"], "pot": n["pot"], "cards": n["cards"], "terminal": n["terminal"]})).collect();
        let players: Vec<Value> = a["players"].as_array().unwrap().iter().map(|p| json!({"pos": p["name"], "stack": p["stack"]})).collect();
        spots.push(json!({"ctx": {"board": a["board"], "pot": a["pot"], "players": players}, "nodes": nodes}));
    }
    let file = dir.join("spots.json");
    std::fs::write(&file, json!(spots).to_string()).unwrap();
    if let Some((_, err, ok)) = node(&["--replay", file.to_str().unwrap()]) {
        assert!(ok, "{err}");
    }
}
