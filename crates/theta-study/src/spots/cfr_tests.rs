//! A `.cfr` holds strategies and no game: everything else comes from the settings beside it. An opened one is the game that was solved.

use super::*;

/// As7d2c9h4s, pot 100, one bet of the pot: 5 % rake costs the players 7.5 of the 100 chips.
const RIVER: &str = r#"{"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc,JcTc", "ip_range": "AhKs,QsQd,8h8d",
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
        let mut v = theta_postflop::save::named(g, &settings).unwrap();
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
        let mut open = load_spot(&file, false, false, None).unwrap();
        let (was, is) = (game_of(&spot), game_of(&open));
        for (k, v) in was.as_object().unwrap().iter().filter(|(k, v)| is[k.as_str()] != **v) {
            wrong.push(format!("{name}, {k}: {v} solved, {} opened", is[k.as_str()]));
        }
        // 16 bits of strategy.
        let unit = spot.scale / 100.0;
        let mut same = |what: &str, by: f64, a: [f64; 2], b: [f64; 2]| {
            if !(0..2).all(|p| (a[p] - b[p]).abs() < by) {
                wrong.push(format!("{name}, {what}: {a:?} solved, {b:?} opened"));
            }
        };
        same("EVs", 0.02 * unit, spot.results.ev, open.results.ev);
        let shown = |s: &mut Spot| {
            let p = node_report(s, "r:0", vec![], false).unwrap()["players"].clone();
            ["oop", "ip"].map(|k| p[k]["values"]["ev"].as_f64().unwrap())
        };
        same("EVs of the root", 0.02 * unit, shown(&mut spot), shown(&mut open));
        let pct = |s: &Spot| results_json(s)["exploitability_pct"].as_f64().unwrap_or(f64::NAN);
        same("accuracy in % of the pot", 0.05, [pct(&spot); 2], [pct(&open); 2]);
        if spot.fast && spot.engine.with_game(|g| !g.kernel_options().last_iterate).unwrap() {
            // The method goes on as well.
            let how = |s: &Spot| s.engine.with_game(|g| format!("{:?}", g.kernel_options())).unwrap();
            assert_eq!(how(&open), how(&spot), "{name}");
        }
        same("accuracy", 0.02 * unit, [spot.results.exploitability; 2], [open.results.exploitability; 2]);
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
        let open = load_spot(&file, false, false, None).unwrap();
        let (was, is) = (results_json(&spot), results_json(&open));
        for (k, p) in [("gain", "oop"), ("gain", "ip"), ("game_value", "oop"), ("game_value", "ip")] {
            let (a, b) = (was[k][p].as_f64().unwrap(), is[k][p].as_f64().unwrap());
            assert!((a - b).abs() < 0.02, "{k} {p}: {a} solved, {b} opened");
        }
        assert!(is["gain"]["oop"].as_f64().unwrap() + is["gain"]["ip"].as_f64().unwrap() > 0.1, "{is}");
        assert!((was["exploitability_pct"].as_f64().unwrap() - is["exploitability_pct"].as_f64().unwrap()).abs() < 0.05, "{was} {is}");
    }
}

/// A small pot: the accuracy is the players' gains, not three decimals of a chip.
#[test]
fn an_opened_cfr_measures_a_small_pot() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-small");
    let file = d.join("x.cfr").to_string_lossy().into_owned();
    for pot in [5.5, 0.5] {
        let mut spot = solved(&with(RIVER, json!({"pot": pot, "stack": pot * 1.5, "chip_unit": pot / 100.0, "accuracy": 0.008})));
        save_spot(&mut spot, &file, false).unwrap();
        let (was, is) = (results_json(&spot), results_json(&load_spot(&file, false, false, None).unwrap()));
        let of = |v: &Value, k: &str, p: &str| v[k][p].as_f64().unwrap();
        let pct = is["exploitability_pct"].as_f64().unwrap();
        let gains = (of(&is, "gain", "oop") + of(&is, "gain", "ip")) / 2.0 / pot * 100.0;
        assert!(pct > 0.001 && (pct - gains).abs() < 1e-4, "pot {pot}: {pct} % of the pot, the gains say {gains} (solved to {})", was["exploitability_pct"]);
        for p in ["oop", "ip"] {
            assert!((of(&was, "game_value", p) - of(&is, "game_value", p)).abs() < 2e-4 * pot, "pot {pot} {p}: {} solved, {} opened", was["game_value"], is["game_value"]);
        }
    }
}

/// `file` as a version with other tree rules would have written it: solved with the settings `was`, naming the settings `is`.
fn from_another_tree(file: &str, was: Value, is: &Value, digest: bool, on_it: &dyn Fn(&str)) {
    // (A .theta file is built from its own list, whatever was typed.)
    let other = file.ends_with(".theta").then(|| solved(&with(&with(RIVER, was.clone()).to_string(), is.clone())).kept.inputs);
    let h = register(None, solved(&with(RIVER, was)));
    on_it(&h);
    let spot = get(&h).unwrap();
    let mut spot = spot.lock().unwrap();
    spot.kept.typed = Some(crate::parse(&with(&json!(spot.kept.typed).to_string(), is.clone())).unwrap());
    if let Some(i) = other {
        spot.kept.inputs = i;
    }
    save_spot(&mut spot, file, false).unwrap();
    drop(spot);
    spots().remove(&h);
    if file.ends_with(".cfr") && !digest {
        let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(sidecar(file)).unwrap()).unwrap();
        meta.as_object_mut().unwrap().remove("tree");
        std::fs::write(sidecar(file), meta.to_string()).unwrap();
    }
}

fn bets(bet: &str) -> Value {
    json!({"river": {"bet": bet, "raise": []}})
}

/// A file solved on another tree than its settings give today is refused, and says so: also where the two look the same in the whole chips of a `.cfr` (a bet
/// to 3 that is 2.5 today, 2026-12-26). The files it says nothing against open.
#[test]
fn a_file_of_another_tree_is_refused_in_words() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-tree");
    let small = json!({"pot": 1, "stack": 5, "chip_unit": 0.01, "bets": bets("250"), "allin_threshold": 1, "caps": {"max_bet": 3}});
    let small_was = json!({"pot": 1, "stack": 5, "chip_unit": 0.01, "bets": bets("300")});
    // (A smallest bet of 0.7 in steps of 0.5 is 1 today.)
    let least = |unit: f64| json!({"pot": 1, "stack": 5, "chip_unit": unit, "bets": bets("10"), "caps": {"min_bet": 0.7, "bet_increment": 0.1}});
    let (least, least_was) = (least(0.5), least(0.1));
    let big = json!({"stack": 500, "bets": bets("250"), "allin_threshold": 1, "caps": {"max_bet": 300}});
    let big_was = json!({"stack": 500, "bets": bets("300")});
    for kind in ["cfr", "theta"] {
        let file = d.join(format!("x.{kind}")).to_string_lossy().into_owned();
        for digest in [false, true] {
            for (was, is, says) in [(&small_was, &small, ""), (&least_was, &least, ""), (&big_was, &big, "r:0:c:b300 in the file and r:0:c:b250 today")] {
                from_another_tree(&file, was.clone(), is, digest, &|_| ());
                let e = load_spot(&file, false, false, None).err().unwrap_or_else(|| panic!("{kind}, digest {digest}: opened {is}"));
                assert!(e.contains("another tree") && e.contains("resolve: true") && !e.contains("damaged") && e.contains(&if kind == "theta" { says.replace("r:0:c:", "x-") } else { says.to_string() }), "{kind}: {e}");
                assert_eq!(theta_runtime::fault::of(&e).unwrap().code, theta_runtime::fault::Code::FileTree, "{e}");
                // The same settings on their own tree.
                from_another_tree(&file, is.clone(), &json!({}), true, &|_| ());
                load_spot(&file, false, false, None).unwrap();
            }
        }
        // From before the digest: whole chips show the tree, and without a largest bet nothing had changed.
        for more in [big.clone(), small_was.clone()] {
            from_another_tree(&file, more, &json!({}), false, &|_| ());
            load_spot(&file, false, false, None).unwrap();
        }
    }
}

/// `resolve` of such a file solves its settings, and names what sat on the other tree.
#[test]
fn a_file_of_another_tree_is_solved_again_from_its_settings() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-tree-again");
    let is = json!({"stack": 500, "bets": bets("250"), "allin_threshold": 1, "caps": {"max_bet": 300}});
    let was = json!({"stack": 500, "bets": bets("300")});
    let fresh = solved(&with(RIVER, is.clone())).results.ev;
    let locked = |h: &str| drop(lock(&json!({"handle": h, "line": "check", "strategy": {"all": [0, 1]}, "max_iterations": 200})).unwrap());
    let raw = |h: &str| drop(get(h).unwrap().lock().unwrap().engine.cmd("lock_node r:0:c").unwrap());
    let bonus = |h: &str| drop(incentives(&json!({"handle": h, "line": "check", "incentives": {"bet 300": 300}})).unwrap());
    let trusted = |h: &str| {
        locked(h);
        exploit::call("postflop_trust", &json!({"handle": h, "hero": "oop", "trust": 0.7, "max_iterations": 200})).unwrap().unwrap();
    };
    let cases: [(&dyn Fn(&str), &[&str]); 5] =
        [(&|_| (), &["no nodelocks"]), (&locked, &["the nodelock at r:0:c"]), (&raw, &["the nodelock at r:0:c"]), (&bonus, &["the bonuses on actions"]), (&trusted, &["the nodelock at r:0:c", "the trusted read"])];
    for kind in ["cfr", "theta"] {
        let file = d.join(format!("x.{kind}")).to_string_lossy().into_owned();
        for (on_it, says) in cases {
            from_another_tree(&file, was.clone(), &is, false, on_it);
            let again = load_spot(&file, true, false, None).unwrap();
            let notes = again.file_notes.join(" ");
            assert!(notes.contains("settings alone") && says.iter().all(|s| notes.contains(s)), "{kind}: {notes}");
            assert!(again.kept.nodelocks.locked().is_empty() && (0..2).all(|p| (again.results.ev[p] - fresh[p]).abs() < 1.0), "{kind}: {:?}, {fresh:?} solved", again.results.ev);
            assert!(load_spot(&file, true, true, None).unwrap().file_notes.is_empty(), "{kind}");
        }
    }
}

/// A `.cfr` alone (PioSOLVER's own, or parted from its settings) is no damaged file: it says what is missing, by name, opened and solved again.
#[test]
fn a_cfr_without_its_settings_says_so() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-alone");
    let file = d.join("mine.cfr").to_string_lossy().into_owned();
    save_spot(&mut solved(&with(RIVER, json!({}))), &file, false).unwrap();
    let settings = std::fs::read_to_string(sidecar(&file)).unwrap();
    let refused = |resolve: bool| {
        let e = cfr_parked::load(&json!({"file": file, "resolve": resolve})).err().expect("opened");
        let f = theta_runtime::fault::of(&e).unwrap();
        assert!(!e.contains("damaged") && !f.plain.contains("damaged"), "{e}");
        (f.code.as_str(), f.plain, e)
    };
    for resolve in [false, true] {
        std::fs::remove_file(sidecar(&file)).unwrap();
        let (code, plain, e) = refused(resolve);
        assert_eq!((code, plain.as_str()), ("file_settings", "Theta needs the settings file it writes beside a .cfr, and mine.cfr.theta.json is not there."));
        assert!(e.contains("mine.cfr.theta.json is missing"), "{e}");
        std::fs::write(sidecar(&file), json!({"spot": null}).to_string()).unwrap();
        assert_eq!(refused(resolve).0, "file_settings");
        // Its settings are what cannot be read, not the .cfr.
        std::fs::write(sidecar(&file), "{").unwrap();
        let e = cfr_parked::load(&json!({"file": file, "resolve": resolve})).err().unwrap();
        assert!(theta_runtime::fault::of(&e).unwrap().plain.starts_with("mine.cfr.theta.json cannot be read"), "{e}");
        std::fs::write(sidecar(&file), &settings).unwrap();
        cfr_parked::load(&json!({"file": file, "resolve": resolve})).unwrap();
    }
}
