//! The Postflop form's payout models and Advanced settings (`web/app/js/payouts.js`, `postflopsettings.js`): the model
//! alone (`tests/payouts.mjs` in node), then held to the solver: a solve from the form gives the numbers of the same
//! question written by hand as an API call; every pair of settings the form lets through is solved; what it stops, or
//! greys out with a reason, the solver refuses or ignores. Skipped with a notice when node is missing.

use theta_runtime::error::Error;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

fn node(args: &[&str]) -> Option<(String, String, bool)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node").arg(here.join("tests/payouts.mjs")).arg(here.join("web/app/js")).args(args).output() {
        Ok(o) => Some((String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), o.status.success())),
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

fn cases() -> Option<Value> {
    // As the app runs (a test process starts in HRC mode, which leaves out bunching that is only a default).
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let (out, err, ok) = node(&["--cases"])?;
    assert!(ok, "{err}");
    Some(serde_json::from_str(&out).unwrap())
}

/// The game values, the exploitability and the root's strategy; the solver's error otherwise.
fn solve(args: &Value) -> Result<Value, Error> {
    let mut a = args.clone();
    // The answer on disk of an earlier run says nothing about this one; "use the saved answers" is the default anyway.
    a["cache"] = json!(false);
    a["handle"] = json!(format!("payouts-{:?}", std::thread::current().id()));
    a["threads"] = json!(1);
    let r = theta_api::call("postflop_solve", &a)?.json;
    let _ = theta_api::call("postflop_close", &json!({"handle": r["handle"]}));
    Ok(json!([r["game_value"], r["exploitability_pct"], r["root"]["actions"], r["iterations"]]))
}

#[test]
fn the_model_sends_reads_back_and_refuses() {
    if let Some((_, err, ok)) = node(&[]) {
        assert!(ok, "payout form checks failed:\n{err}");
    }
}

#[test]
fn every_payout_model_from_the_form_solves_as_the_same_call_by_api() {
    let Some(all) = cases() else { return };
    let list = all["cases"].as_array().unwrap();
    let mut seen: Vec<(String, Value)> = vec![];
    for c in list {
        let name = c["name"].as_str().unwrap();
        let (form, api) = (solve(&c["form"]), solve(&c["api"]));
        let form = form.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(Ok(&form), api.as_ref(), "{name}: from the form, and by API");
        seen.push((name.into(), form));
    }
    assert_eq!(seen.len(), 16);
    // The models are not all one: each differs from chip EV (its setting reached the solver).
    for (name, x) in &seen[1..] {
        assert_ne!(x[0], seen[0].1[0], "{name} is chip EV");
    }
    // The same table as a list and by seat is the same ICM.
    let of = |n: &str| &seen.iter().find(|x| x.0 == n).unwrap().1;
    assert_eq!(of("ICM, a list")[0], of("ICM, by seat")[0]);
    assert_eq!(of("progressive KO, a list")[0], of("progressive KO, by seat")[0]);
}

/// What is wrong with one choice of settings: let through but refused, or stopped / greyed out though it counts.
fn wrong(p: &Value) -> Option<String> {
    let name = p["name"].as_str().unwrap();
    let forced = p.get("forced").map(solve);
    if let Some(why) = p["stopped"].as_str() {
        return matches!(forced, Some(Ok(_))).then(|| format!("{name}: the form refuses it ({why}), the solver does not"));
    }
    match (solve(&p["args"]), forced) {
        (Err(e), _) => Some(format!("{name}: the form lets it through, the solver says: {e}")),
        // Greyed out: refused, or the same answer with and without.
        (Ok(a), Some(Ok(b))) if a != b => Some(format!("{name}: greyed out ({}), but it changes the answer", p["why"])),
        _ => None,
    }
}

#[test]
fn every_pair_of_settings_does_what_the_form_says() {
    let Some(all) = cases() else { return };
    let pairs: Vec<&Value> = ["pairs", "turns"].iter().flat_map(|k| all[*k].as_array().unwrap()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            s.spawn(|| loop {
                let Some(p) = pairs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { return };
                bad.lock().unwrap().extend(wrong(p));
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(pairs.len() > 500, "{} pairs", pairs.len());
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), pairs.len(), bad.join("\n"));
}

/// The settings of the tree and of the algorithm reach the solver: alone on a turn, each changes the answer.
#[test]
fn a_changed_setting_changes_the_solve() {
    let Some(all) = cases() else { return };
    let plain = solve(&all["plain"]["turn"]).unwrap();
    for key in ["treePreset", "ownSizes", "allinThreshold", "commitTurn", "commitRiver", "maxBetTotal", "runoutBets", "settle=\"on\"", "storage=\"compact\"", "lowMemory", "variant=\"dcfr+\"", "algorithm=\"pio_cfr\""] {
        let p = all["turns"].as_array().unwrap().iter().find(|p| p["name"].as_str().unwrap().starts_with(&format!("turn: {key}"))).unwrap_or_else(|| panic!("no case {key}"));
        assert_ne!(solve(&p["args"]).unwrap(), plain, "{key} changes nothing");
    }
}
