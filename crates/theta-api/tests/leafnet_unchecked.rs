//! `nash` with a leaf net after the flop: which net each kind of payouts gets when the call does not say (the net for payouts, by the owner's
//! word of 2026-12-26; until then the chip net), what the answer and the file say of it, and what they warn of.

use serde_json::{json, Value};
use theta_hrc::HrcSave;
use theta_runtime::tempdir::TempDir;

fn solve(equity: &Value, icm: Option<bool>, save: Option<&str>) -> Result<Value, String> {
    let mut postflop = json!({"type": "leafnet", "rounds": 1, "round_iterations": 2000, "cache_dir": ""});
    if let Some(icm) = icm {
        postflop["icm"] = json!(icm);
    }
    let mut args = json!({"stacks": [15, 20, 25], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
        "engine": "monte_carlo", "iterations": 2000, "seed": 7, "threads": 1, "tree": {"type": "general"}, "equity": equity, "postflop": postflop});
    if let Some(path) = save {
        args["save"] = json!(path);
    }
    theta_api::call("nash", &args).map(|o| o.json)
}

/// The warnings of the leaf net: [(code, message)].
fn warnings(out: &Value) -> Vec<(String, String)> {
    let list = out["warnings"].as_array().cloned().unwrap_or_default();
    let said = |w: &Value, k: &str| w[k].as_str().unwrap_or_default().to_string();
    list.iter().filter(|w| said(w, "code").starts_with("leafnet_")).map(|w| (said(w, "code"), said(w, "message"))).collect()
}

/// The numbers of an answer.
fn numbers(out: &Value) -> Value {
    json!([out["ev"], out["nodes"]])
}

#[test]
#[cfg_attr(miri, ignore = "preflop solves")]
fn every_kind_of_payouts_gets_the_net_for_payouts() {
    let ko = json!({"type": "knockout", "amount": 5});
    let pay = json!([50, 30, 20]);
    let cases = [
        ("icm", json!({"model": "icm", "payouts": pay}), "3.6 %", None),
        ("one prize", json!({"model": "icm", "payouts": [100]}), "3.1 %", None),
        ("icm, bounties", json!({"model": "icm", "payouts": pay, "bounty": ko}), "3.6 %", Some("bounties")),
        ("fgs", json!({"model": "fgs", "payouts": pay, "depth": 1}), "3.7 %", None),
        ("satellite", json!({"model": "satellite", "seats": 2, "seat_value": 100}), "6.4 %", None),
        ("field", json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [9, 25, 18]}), "3.6 %", Some("other tables")),
        ("field, bounties", json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [9, 25, 18], "bounty": ko}), "3.6 %", Some("other tables and bounties")),
        ("satellite with a field", json!({"model": "satellite", "seats": 3, "seat_value": 100, "other_stacks": [9, 25, 18]}), "6.4 %", Some("other tables")),
    ];
    for (name, equity, off, unchecked) in &cases {
        let auto = solve(equity, None, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(auto["leaf_net"], "tournament", "{name}");
        assert_eq!(numbers(&auto), numbers(&solve(equity, Some(true), None).unwrap()), "{name}: the net asked for by name");
        let said = warnings(&auto);
        assert_eq!(said[0].0, "leafnet_error", "{name}");
        assert!(said[0].1.contains(off) && said[0].1.contains("Satellites") == name.starts_with("satellite"), "{name}: {}", said[0].1);
        let rest: Vec<(String, String)> = unchecked.iter().map(|what| ("leafnet_unchecked".to_string(), format!("Tournament leaf net: not yet checked against exact solves with {what}."))).collect();
        assert_eq!(said[1..], rest, "{name}");
        // The chip net by name: another answer, and it says what it does not know.
        let chip = solve(equity, Some(false), None).unwrap();
        assert_eq!(chip["leaf_net"], "chip", "{name}");
        assert_ne!(numbers(&chip), numbers(&auto), "{name}");
        let said = warnings(&chip);
        assert!(said.len() == 1 && said[0].0 == "leafnet_chip_under_payouts" && said[0].1.contains("does not know the payouts"), "{name}: {said:?}");
        assert_eq!(said[0].1.contains("Solve again"), *name != "one prize", "{name}");
        assert_eq!(said[0].1.contains("31 %"), name.starts_with("satellite"), "{name}");
    }
}

#[test]
#[cfg_attr(miri, ignore = "preflop solves")]
fn chip_ev_keeps_the_chip_net() {
    let chips = json!({"model": "chip_ev"});
    let auto = solve(&chips, None, None).unwrap();
    assert_eq!((&auto["leaf_net"], warnings(&auto).len()), (&json!("chip"), 0));
    assert_eq!(numbers(&auto), numbers(&solve(&chips, Some(false), None).unwrap()));
    assert!(solve(&chips, Some(true), None).unwrap_err().contains("needs a tournament equity model"));
    let raked = solve(&json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 3}}), None, None).unwrap();
    assert_eq!(warnings(&raked).iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ["leafnet_unraked"]);
}

/// The file names its net; opened, whole or a few decisions at a time, it says what the solve said. So does a file from before the name.
#[test]
#[cfg_attr(miri, ignore = "preflop solves")]
fn a_saved_hand_says_which_net_it_used() {
    let dir = TempDir::new("leafnet-named");
    let satellite = json!({"model": "satellite", "seats": 2, "seat_value": 100});
    for (icm, net) in [(None, "tournament"), (Some(false), "chip")] {
        let path = dir.path().join(format!("{net}.hrcz")).to_str().unwrap().to_string();
        let solved = solve(&satellite, icm, Some(&path)).unwrap();
        let old = dir.path().join(format!("{net}_old.hrcz")).to_str().unwrap().to_string();
        let mut save = theta_save::Save::read_file(&path).unwrap();
        let said = save.settings["engine"]["flopvalues"].as_object_mut().unwrap();
        assert_eq!(said.remove("net"), Some(json!(net)));
        assert!(said.remove("net_fingerprint").is_some_and(|x| x.is_string()));
        save.write_file(&old).unwrap();
        for file in [&path, &old] {
            for more in [json!({}), json!({"lazy": true, "nodes": {"open": [], "depth": 0}})] {
                let mut args = json!({"path": file});
                args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                let shown = theta_api::call("load", &args).unwrap().json;
                assert_eq!((&shown["leaf_net"], warnings(&shown)), (&json!(net), warnings(&solved)), "{file} {more}");
            }
        }
    }
}
