//! A `.cfr` holds strategies and no game: everything else comes from the settings beside it. An opened one is the game that was solved.

use super::*;

/// As7d2c9h4s, pot 100, one bet of the pot: 5 % rake costs the players 7.5 of the 100 chips.
const RIVER: &str = r#"{"board": "As7d2c9h4s", "pot": 100, "stack": 100, "oop_range": "AcAd,KcQc,JcTc", "ip_range": "AhKs,QsQd,8h8d",
    "bets": {"river": {"bet": "100", "raise": []}}, "bunching": "none", "device": "cpu", "threads": 1, "accuracy": 0.01, "max_iterations": 2000, "settle": false}"#;

fn with(base: &str, more: Value) -> Value {
    let mut v: Value = serde_json::from_str(base).unwrap();
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn solved(args: &Value) -> Spot {
    build_and_solve(&crate::parse(&with_presets(args).unwrap()).unwrap(), None).unwrap().0
}

/// The game of a spot in the words of a file, without the method that solved it.
fn game_of(spot: &Spot) -> Value {
    let settings = json!({"payoffs": spot.payoffs.as_ref().map(|p| p.in_words()), "table": spot.payoffs.as_ref().map(|p| p.table_in_words())});
    let mut game = spot.engine.with_game(|g| {
        let mut v = theta_postflop::save::named(g, &settings);
        v["tournament"] = g.notes.tournament.clone();
        v
    }).unwrap();
    for k in ["algorithm", "pruning", "answer"] {
        game.as_object_mut().unwrap().remove(k);
    }
    game["stack"] = json!([spot.stack, spot.tree_stack]);
    game["pot value"] = json!(spot.scale);
    game
}

/// Every setting of the game, one at a time and together: the opened game is the solved one, word for word, with its EVs.
#[test]
fn an_opened_cfr_is_the_game_that_was_solved() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-game");
    let file = d.join("x.cfr").to_string_lossy().into_owned();
    let rake = json!({"fraction": 0.05, "cap": 1000});
    let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
    let table = json!({"stacks": [100, 100], "other_stacks": [150]});
    let mut wrong = vec![];
    for (name, more) in [
        ("plain", json!({})),
        ("rake", json!({"rake": rake})),
        ("rake without a cap", json!({"rake": {"fraction": 0.05}})),
        ("equity.rake", json!({"equity": {"model": "chip_ev", "rake": rake}})),
        ("cash", json!({"cash": "wa-1-3"})),
        ("a stack nobody can put in", json!({"stack": 250})),
        ("a fraction of a chip", json!({"stack": 37.71, "pot": 10, "bets": {"river": {"bet": "75,a", "raise": "60"}}})),
        ("a pot of 7.5", json!({"pot": 7.5, "stack": 20})),
        ("a pot of 6.25 and rake", json!({"pot": 6.25, "stack": 20, "rake": rake})),
        ("a pot of 7.5 under ICM", json!({"pot": 7.5, "stack": 20, "equity": icm, "table": {"stacks": [20, 20], "other_stacks": [30]}})),
        ("a pot of 10.5, Pio's auto", json!({"pot": 10.5, "stack": 20, "algorithm": "auto", "device": null})),
        ("half a chip of stack, Pio's algorithm", json!({"stack": 97.5, "algorithm": "pio_cfr", "device": null})),
        ("pruning", json!({"prune": true})),
        ("pcfr+", json!({"cfr_variant": "pcfr+"})),
        ("caps", json!({"stack": 900, "caps": {"max_bet": 60, "max_raises_per_street": 2, "min_bet": 5}, "bets": {"river": {"bet": "100", "raise": "100"}}})),
        ("thresholds", json!({"allin_threshold": 0.5, "allin_commit": {"river": 0.4}, "cap": 2, "stack": 300, "bets": {"river": {"bet": "50", "raise": "60"}}})),
        ("chip_unit", json!({"chip_unit": 5, "bets": {"river": {"bet": "33", "raise": "60"}}})),
        ("each player's bets", json!({"bets": {"oop": {"river": {"bet": "30", "donk": "20"}}, "ip": {"river": {"bet": "70,a", "raise": "a"}}}})),
        ("runout_bets", json!({"board": "As7d2c9h", "bets": {"turn": {"bet": "50"}, "river": {"bet": "50"}}, "runout_bets": [{"street": "river", "oop": {"bet": "25"}, "ip": {"bet": "80"}}]})),
        ("ICM", json!({"equity": icm, "table": table})),
        ("ICM and bounties", json!({"equity": {"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 5}}, "table": table})),
        ("bunching", json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+,ATo+"}], "method": "marginal"}})),
        ("rake and bunching", json!({"rake": rake, "bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+,ATo+"}], "method": "marginal"}})),
        ("a last iterate", json!({"rake": rake, "low_memory": true})),
        ("Pio's algorithm", json!({"rake": rake, "algorithm": "pio_cfr", "device": null})),
    ] {
        let mut spot = solved(&with(RIVER, more));
        save_spot(&mut spot, &file, false).unwrap();
        let mut open = load_spot(&file, false, None).unwrap();
        let (was, is) = (game_of(&spot), game_of(&open));
        for (k, v) in was.as_object().unwrap().iter().filter(|(k, v)| is[k.as_str()] != **v) {
            wrong.push(format!("{name}, {k}: {v} solved, {} opened", is[k.as_str()]));
        }
        // 16 bits of strategy, and Pio's text in thousandths of a chip.
        let unit = spot.scale / 100.0;
        let mut same = |what: &str, by: f64, a: [f64; 2], b: [f64; 2]| {
            if !(0..2).all(|p| (a[p] - b[p]).abs() < by) {
                wrong.push(format!("{name}, {what}: {a:?} solved, {b:?} opened"));
            }
        };
        same("EVs", 0.02 * unit + 0.002, spot.results.ev, open.results.ev);
        let shown = |s: &mut Spot| {
            let p = node_report(s, "r:0", vec![], false).unwrap()["players"].clone();
            ["oop", "ip"].map(|k| p[k]["values"]["ev"].as_f64().unwrap())
        };
        same("EVs of the root", 0.02 * unit + 0.002, shown(&mut spot), shown(&mut open));
        let pct = |s: &Spot| results_json(s)["exploitability_pct"].as_f64().unwrap_or(f64::NAN);
        same("accuracy in % of the pot", 0.05, [pct(&spot); 2], [pct(&open); 2]);
        if spot.fast && spot.engine.with_game(|g| !g.kernel_options().last_iterate).unwrap() {
            // The method goes on as well.
            let how = |s: &Spot| s.engine.with_game(|g| format!("{:?}", g.kernel_options())).unwrap();
            assert_eq!(how(&open), how(&spot), "{name}");
        }
        same("accuracy", 0.02 * unit + 0.002, [spot.results.exploitability; 2], [open.results.exploitability; 2]);
        // (One count of 16 bits is 0.025 of a bet of 100.)
        same("gains", 0.05 * unit, spot.gaps, open.gaps);
        let named = |s: &Spot| ["units", "pot_value", "stale"].map(|k| results_json(s)[k].clone());
        assert_eq!(named(&open), named(&spot), "{name}");
        run_solver(&mut open, 0.01, 2000, None, None).unwrap();
        same("EVs solved on", 0.3 * unit, spot.results.ev, open.results.ev);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The gain of each player in an opened spot is measured, not 0: the .cfr of an unfinished solve, in chips and under ICM.
#[test]
fn an_opened_cfr_says_how_far_it_is() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-gain");
    let file = d.join("x.cfr").to_string_lossy().into_owned();
    let icm = json!({"board": "Kh9h5d2d3c", "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 100], "other_stacks": [100]}});
    for more in [json!({"max_iterations": 3}), icm] {
        let mut more = more;
        more["max_iterations"] = json!(3);
        let mut spot = solved(&with(RIVER, more));
        save_spot(&mut spot, &file, false).unwrap();
        let open = load_spot(&file, false, None).unwrap();
        let (was, is) = (results_json(&spot), results_json(&open));
        for (k, p) in [("gain", "oop"), ("gain", "ip"), ("game_value", "oop"), ("game_value", "ip")] {
            let (a, b) = (was[k][p].as_f64().unwrap(), is[k][p].as_f64().unwrap());
            assert!((a - b).abs() < 0.02, "{k} {p}: {a} solved, {b} opened");
        }
        assert!(is["gain"]["oop"].as_f64().unwrap() + is["gain"]["ip"].as_f64().unwrap() > 0.1, "{is}");
        assert!((was["exploitability_pct"].as_f64().unwrap() - is["exploitability_pct"].as_f64().unwrap()).abs() < 0.05, "{was} {is}");
    }
}
