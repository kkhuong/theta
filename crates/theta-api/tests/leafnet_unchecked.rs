//! `nash` with a leaf net after the flop: which net each kind of payouts gets when the call does not say (the net for payouts, by the owner's
//! word of 2026-12-26; until then the chip net), what the answer and the file say of it, and what they warn of.

use serde_json::{json, Value};
use theta_hrc::HrcSave;
use theta_runtime::tempdir::TempDir;

fn solve(equity: &Value, icm: Option<bool>, save: Option<&str>) -> Result<Value, String> {
    solve_at(&[15.0, 20.0, 25.0], equity, icm, save)
}

fn solve_at(stacks: &[f64], equity: &Value, icm: Option<bool>, save: Option<&str>) -> Result<Value, String> {
    let mut postflop = json!({"type": "leafnet", "rounds": 1, "round_iterations": 2000, "cache_dir": ""});
    if let Some(icm) = icm {
        postflop["icm"] = json!(icm);
    }
    let mut args = json!({"stacks": stacks, "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
        "engine": "monte_carlo", "iterations": 2000, "seed": 7, "threads": 1, "runouts": 1, "tree": {"type": "general"}, "equity": equity, "postflop": postflop});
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
        ("icm", json!({"model": "icm", "payouts": pay}), "1.9 %", None),
        ("bubble", json!({"model": "icm", "payouts": [60, 40]}), "2.5 %", None),
        ("icm, bounties", json!({"model": "icm", "payouts": pay, "bounty": ko}), "1.9 %", Some("bounties")),
        ("one prize, bounties", json!({"model": "icm", "payouts": [100], "bounty": ko}), "3.1 %", Some("bounties")),
        ("fgs", json!({"model": "fgs", "payouts": pay, "depth": 1}), "3.7 %", None),
        ("satellite", json!({"model": "satellite", "seats": 2, "seat_value": 100}), "6.4 %", None),
        ("field", json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [9, 25, 18]}), "2.5 %", Some("other tables")),
        ("field, bounties", json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [9, 25, 18], "bounty": ko}), "2.5 %", Some("other tables and bounties")),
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
        assert!(said[0].1.contains("Solve again") && !said[0].1.contains("18 %"), "{name}: {}", said[0].1);
        assert_eq!(said[0].1.contains("31 %"), name.starts_with("satellite"), "{name}");
    }
}

/// Where prize money is linear in chips the hand is the chip EV hand: the same strategies with the same net, the prizes shared out as the chips are
/// and all of them handed out. The net for payouts, asked for by name, is worse there and says so.
#[test]
#[cfg_attr(miri, ignore = "preflop solves")]
fn payouts_linear_in_chips_are_the_chip_ev_hand() {
    let field = json!({"model": "mtt_icm", "payouts": [112], "other_stacks": [9, 25, 18]});
    // One prize as large as all the chips: a deal is then worth the same number in both units, so the same deals teach the same (another prize
    // is the same game with other rounding, equal only after many deals).
    let cases = [
        ("two players", vec![15.0, 25.0], json!({"model": "icm", "payouts": [60, 40]}), 60.0, 40.0, 0.0),
        ("one prize", vec![15.0, 20.0, 25.0], json!({"model": "icm", "payouts": [60]}), 60.0, 0.0, 0.0),
        ("one prize, other tables", vec![15.0, 20.0, 25.0], field, 112.0, 0.0, 52.0),
    ];
    for (name, stacks, equity, first, second, elsewhere) in &cases {
        let auto = solve_at(stacks, equity, None, None).unwrap();
        assert_eq!((&auto["leaf_net"], warnings(&auto)), (&json!("chip"), vec![]), "{name}");
        let by_name = solve_at(stacks, equity, Some(false), None).unwrap();
        assert_eq!((numbers(&by_name), warnings(&by_name)), (numbers(&auto), vec![]), "{name}: the chip net by name");
        let chips = solve_at(stacks, &json!({"model": "chip_ev"}), None, None).unwrap();
        let ev = |out: &Value| -> Vec<f64> { out["ev"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
        let table: f64 = stacks.iter().sum();
        for (prize, chip) in ev(&auto).iter().zip(ev(&chips)) {
            let share = second + (first - second) * chip / (table + elsewhere);
            assert!((prize - share).abs() < 1e-3, "{name}: {prize}, as chips {share}");
        }
        if *elsewhere == 0.0 {
            assert!((ev(&auto).iter().sum::<f64>() - first - second).abs() < 1e-6, "{name}: {:?}", ev(&auto));
        }
        let tournament = solve_at(stacks, equity, Some(true), None).unwrap();
        let said = warnings(&tournament);
        assert!(tournament["leaf_net"] == "tournament" && said.len() == 1 && said[0].0 == "leafnet_linear", "{name}: {said:?}");
        assert_eq!(said[0].1.contains("trained on tables of 3 to 9 players"), stacks.len() == 2, "{name}");
    }
    // Two players with bounties or next hands to come: not chips, and not what the net was tested with either.
    let knockout = json!({"model": "icm", "payouts": [60, 40], "bounty": {"type": "knockout", "amount": 5}});
    let said = warnings(&solve_at(&[15.0, 25.0], &knockout, None, None).unwrap());
    assert!(said[0].0 == "leafnet_error" && said[1].1.contains("bounties and two players. It was trained on tables of 3 to 9 players"), "{said:?}");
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
