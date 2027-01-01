//! The preflop setup forms' payout models and Advanced settings (`web/app/js/preflopsettings.js`, `spot.js`, `cash.js`,
//! `tourney.js`): the forms alone (`tests/preflop_settings.mjs` in node), then held to the solver: a solve from the form
//! gives the numbers of the same hand written by hand as an API call; every setting, and every pair, the form lets through
//! is solved; what it stops or greys out, the solver refuses or ignores. Skipped with a notice when node is missing.

use theta_runtime::error::Error;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

fn node(args: &[&str]) -> Option<(String, String, bool)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = theta_runtime::tempdir::TempDir::new("preflop-settings");
    let ops = dir.join("ops.json");
    let list: Vec<Value> = theta_api::operations().iter().map(|o| json!({"name": o.name, "input_schema": o.input_schema})).collect();
    std::fs::write(&ops, json!({ "operations": list }).to_string()).unwrap();
    match Command::new("node").arg(here.join("tests/preflop_settings.mjs")).arg(here.join("web/app/js")).arg(&ops).args(args).output() {
        Ok(o) => Some((String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), o.status.success())),
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

fn cases() -> Option<&'static Value> {
    static CASES: OnceLock<Option<Value>> = OnceLock::new();
    CASES
        .get_or_init(|| {
            // As the app runs (a test process starts in HRC mode).
            theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
            let (out, err, ok) = node(&["--cases"])?;
            assert!(ok, "{err}");
            Some(serde_json::from_str(&out).unwrap())
        })
        .as_ref()
}

/// The seats' EVs and the first decision's strategy, one thread, from no file; the solver's error otherwise.
fn solve(args: &Value, engine: &str) -> Result<Value, Error> {
    let mut a = args.clone();
    a["engine"] = json!(engine);
    a["iterations"] = json!(if engine == "monte_carlo" { 3000 } else { 12 });
    a["threads"] = json!(1);
    a["cache"] = json!(false);
    a["nodes"] = json!({"open": ["[]"], "depth": 0});
    match a["postflop"]["type"].as_str() {
        Some("leafnet") => a["postflop"]["cache_dir"] = json!(""),
        // One flop solve takes half a minute of a core: here only that the hand is taken. That each setting changes the
        // answer was measured once (results/app_parity_2026-12-24, "Flop solves").
        Some("realization") => {
            a["estimate_only"] = json!(true);
            return Ok(theta_api::call("nash", &a).map(|_| Value::Null)?);
        }
        _ => {}
    }
    let r = theta_api::call("nash", &a)?.json;
    let actions: Vec<&Value> = r["nodes"][0]["actions"].as_array().unwrap().iter().map(|x| &x["strategy"]).collect();
    Ok(json!([r["ev"], actions]))
}

/// What is wrong with one choice of settings: let through but refused, or stopped / greyed out though it counts.
fn wrong(p: &Value) -> Option<String> {
    let (name, engine) = (p["name"].as_str().unwrap(), p["engine"].as_str().unwrap());
    let forced = p.get("forced").map(|a| solve(a, engine));
    if let Some(why) = p["stopped"].as_str() {
        // Refused by the solver too, or it does nothing (a GPU that cannot take the hand: the CPU solves it).
        let counts = matches!(&forced, Some(Ok(x)) if solve(&p["plain"], engine).as_ref() != Ok(x));
        return counts.then(|| format!("{name}: the form refuses it ({why}), the solver does not"));
    }
    match (solve(&p["args"], engine), forced) {
        (Err(e), _) => Some(format!("{name}: the form lets it through, the solver says: {e}")),
        (Ok(a), Some(Ok(b))) if a != b => Some(format!("{name}: greyed out ({}), but it changes the answer", p["why"])),
        _ => None,
    }
}

fn check(list: &[Value]) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            s.spawn(|| loop {
                let Some(p) = list.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { return };
                let found = wrong(p);
                bad.lock().unwrap().extend(found);
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), list.len(), bad.join("\n"));
}

#[test]
fn the_forms_send_read_back_and_refuse() {
    if let Some((_, err, ok)) = node(&[]) {
        assert!(ok, "preflop settings checks failed:\n{err}");
    }
}

#[test]
fn every_payout_model_from_the_form_solves_as_the_same_call_by_api() {
    let Some(all) = cases() else { return };
    let mut seen: Vec<(&str, Value)> = vec![];
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let form = solve(&c["form"], "enumerated").unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(Ok(&form), solve(&c["api"], "enumerated").as_ref(), "{name}: from the form, and by API");
        seen.push((name, form));
    }
    assert_eq!(seen.len(), 11);
    // The models are not all one: each differs from chip EV (its payouts reached the solver).
    for (name, x) in &seen[1..] {
        assert_ne!(x[0], seen[0].1[0], "{name} is chip EV");
    }
    // Every model runs on the Monte Carlo engine too.
    for c in all["cases"].as_array().unwrap() {
        solve(&c["form"], "monte_carlo").unwrap_or_else(|e| panic!("{}, Monte Carlo: {e}", c["name"]));
    }
}

#[test]
fn the_cash_and_quick_forms_solve_with_their_settings() {
    let Some(all) = cases() else { return };
    for (name, x) in all["forms"].as_object().unwrap() {
        solve(&x["args"], x["engine"].as_str().unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn every_setting_does_what_the_form_says() {
    if let Some(all) = cases() {
        check(all["single"].as_array().unwrap());
    }
}

#[test]
fn every_pair_of_settings_does_what_the_form_says() {
    if let Some(all) = cases() {
        check(all["pairs"].as_array().unwrap());
    }
}

#[test]
fn every_setting_of_the_flop_values_does_what_the_form_says() {
    if let Some(all) = cases() {
        check(all["valued"].as_array().unwrap());
    }
}

/// The settings reach the solver: alone, each changes the answer of a hand where it counts.
#[test]
fn a_changed_setting_changes_the_solve() {
    let Some(all) = cases() else { return };
    let run = |list: &str, base: &str, key: &str| {
        let list = all[list].as_array().unwrap();
        let find = |name: String| list.iter().find(|p| p["name"].as_str().unwrap().starts_with(&name)).unwrap_or_else(|| panic!("no case {name}"));
        let plain = list.iter().find(|p| p["name"] == base && p["plain"] == true).unwrap();
        let one = find(format!("{base}: {key}"));
        let engine = plain["engine"].as_str().unwrap();
        assert_ne!(solve(&one["args"], engine).unwrap(), solve(&plain["args"], engine).unwrap(), "{base}: {key} changes nothing");
    };
    for key in ["algorithm", "bunching"] {
        run("single", "push or fold", key);
    }
    run("single", "full tree, exact", "maxTotal=");
    for key in ["sampling=\"explore\"", "sampling=\"plain\"", "runouts", "seed", "flopValues", "maxTotal=", "maxTotalPost="] {
        run("single", "full tree, Monte Carlo", key);
    }
    for key in ["flopRounds", "roundSamples"] {
        run("valued", "leaf net, chip", key);
    }
    run("valued", "leaf net, icm", "leafIcm");
}
