//! What a two-player file may not leave open: which board it is of, how much each bet is, what decides where two places could say it, and what is
//! refused before it is solved or saved.

use serde_json::{json, Value};
use theta_runtime::stored::mangled;

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

fn with(base: &Value, more: Value) -> Value {
    let mut a = base.clone();
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

fn river() -> Value {
    json!({"board": "Ks7d2c4h9s", "pot": 100, "ante": 0, "stack": 200, "oop_range": "AA,QQ", "ip_range": "JJ,TT", "bets": {"river": {"bet": "50", "raise": "50"}}, "max_iterations": 20, "accuracy": 0, "threads": 1, "device": "cpu"})
}

struct Files(theta_runtime::tempdir::TempDir);

impl Files {
    fn new(name: &str) -> Files {
        std::env::set_var("THETA_CACHE", "off");
        // (The tests run in HRC mode, which counts in hundredths of a chip.)
        theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
        Files(theta_runtime::tempdir::TempDir::new(name))
    }
    fn at(&self, n: &str) -> String {
        self.0.join(n).to_string_lossy().into_owned()
    }
    fn solved(&self, n: &str, spot: &Value) -> String {
        let f = self.at(n);
        call("postflop_solve", &with(spot, json!({"save": f}))).unwrap_or_else(|e| panic!("{n}: {e}"));
        f
    }
    fn changed(&self, file: &str, change: impl FnOnce(&mut Value)) -> String {
        let to = self.at("changed.theta");
        std::fs::write(&to, mangled::meta(&std::fs::read(file).unwrap(), change)).unwrap();
        to
    }
}

fn open(file: &str) -> Result<Value, String> {
    call("postflop_load", &json!({"file": file, "device": "cpu"}))
}

fn meta(file: &str) -> Value {
    theta_postflop::save::Index::read(&mut std::fs::File::open(file).unwrap()).unwrap().meta
}

/// On a river no line of play names a card: another board with the same hands and bets is another game all the same.
#[test]
fn another_board_is_another_game() {
    let d = Files::new("another-board");
    for (n, more) in [("full.theta", json!({})), ("small.theta", json!({"save_precision": "strategy16"}))] {
        let file = d.solved(n, &with(&river(), more));
        for board in ["Ks7d2c4h3s", "8s7d6c4h9s"] {
            let e = open(&d.changed(&file, |m| m["settings"]["inputs"]["tree"]["board"] = json!(board))).unwrap_err();
            assert!(e.contains("another game"), "{n} {board}: {e}");
        }
    }
}

/// Antes of an eighth of a blind, three players' shares of one: stacks and pots with many decimals, all-ins beside bets of the same first two or three.
#[test]
fn every_bet_has_a_name_of_its_own_whatever_the_amounts() {
    let d = Files::new("exact-amounts");
    let mut n = 0;
    for (pot, stack) in [(40.12, 40.125), (5.125, 19.875), (5.375, 22.375), (40.1428, 40.0 + 1.0 / 7.0), (16.0 / 3.0, 40.0 / 3.0), (1.0 / 3.0, 5.0 / 7.0), (0.037, 0.5)] {
        for unit in [0.0001, 0.001, 0.01, 0.05, 1.0] {
            if unit > stack {
                continue;
            }
            let spot = json!({"board": "Kh9h5d2d", "pot": pot, "ante": 0, "stack": stack, "oop_range": "QQ,A5s", "ip_range": "AA,JJ", "chip_unit": unit, "max_iterations": 5, "accuracy": 0, "threads": 1, "device": "cpu",
                "bets": {"turn": {"bet": "33.31,33.34,100,a"}, "river": {"bet": "50,100,a"}}});
            let name = format!("{pot} {stack} {unit}");
            let file = d.solved("x.theta", &spot);
            let paths = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap().paths;
            assert_eq!(paths.iter().collect::<std::collections::HashSet<_>>().len(), paths.len(), "{name}: two decisions of one name");
            // Each line is the one way to write it, and leads back to itself.
            for p in &paths {
                let own = theta_postflop::line::from_file(p).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(&theta_postflop::line::to_file(&own).unwrap(), p, "{name}: {own}");
            }
            // A nodelock below a bet comes back to its decision.
            let opened = open(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
            let last = paths.iter().filter(|p| p.contains("-/") && p.contains('b')).max_by_key(|p| p.len()).unwrap();
            let line = theta_postflop::line::from_file(last).unwrap();
            call("postflop_lock", &json!({"handle": opened["handle"], "line": line, "max_iterations": 2, "accuracy": 0})).unwrap_or_else(|e| panic!("{name} {line}: {e}"));
            let again = d.at("locked.theta");
            call("postflop_save", &json!({"handle": opened["handle"], "save": again})).unwrap();
            assert_eq!(meta(&again)["settings"]["locked"], json!([last]), "{name}");
            let node = |h: &Value| call("postflop_node", &json!({"handle": h, "line": line})).unwrap_or_else(|e| panic!("{name} {line}: {e}"))["actions"].clone();
            assert_eq!(node(&open(&again).unwrap()["handle"]), node(&opened["handle"]), "{name}");
            // The amounts are the numbers typed, to the bit.
            let tree = &meta(&file)["settings"]["inputs"]["tree"];
            assert_eq!((tree["pot"].as_f64(), tree["stacks"][0].as_f64()), (Some(pot), Some(stack)), "{name}");
            n += 1;
        }
    }
    assert!(n > 25, "{n}");
}

/// The list the spot is built from decides, whatever the form's text beside it says.
#[test]
fn what_was_typed_decides_nothing() {
    let d = Files::new("typed");
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 900], "other_stacks": [400]}});
    for (n, more) in [("chips.theta", json!({})), ("icm.theta", icm)] {
        let file = d.solved(n, &with(&river(), more));
        let was = open(&file).unwrap();
        let other = d.changed(&file, |m| {
            let s = &mut m["settings"]["spot"];
            (s["pot"], s["stack"], s["board"]) = (json!(50), json!(77), json!("Ks7d2c4h3s"));
        });
        let now = open(&other).unwrap();
        for k in ["game_value", "exploitability", "exploitability_pct", "pot_value", "pot", "stack", "board", "root", "worst_gain"] {
            assert_eq!(now[k], was[k], "{n}: {k}");
        }
        let again = d.at("again.theta");
        call("postflop_save", &json!({"handle": now["handle"], "save": again})).unwrap();
        assert_eq!(meta(&again)["settings"]["pot_worth"], meta(&file)["settings"]["pot_worth"], "{n}");
        assert_eq!(meta(&again)["settings"]["spot"]["pot"], json!(100.0), "{n}");
    }
}

#[test]
fn a_spot_that_cannot_be_is_refused_before_it_is_solved() {
    Files::new("cannot-be");
    for (more, word) in [
        (json!({"allin_threshold": -1}), "allin_threshold"),
        (json!({"caps": {"max_bet": -5}}), "caps"),
        (json!({"bets": {"river": {"bet": [-50]}}}), "bet"),
        (json!({"oop_range": "AA:1e30,QQ"}), "weight"),
        (json!({"chip_unit": 0.00001}), "chip_unit"),
        (json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+"}], "method": "marginal", "counting": {"samples": 0}}}), "samples"),
    ] {
        match call("postflop_solve", &with(&river(), more.clone())) {
            Ok(_) => panic!("{more} was solved"),
            Err(e) => assert!(e.contains(word), "{more}: {e}"),
        }
    }
}

/// A raw command after the solve that changes the game: its file would be of another than its list says, and never open. (A setting for the next tree changes none.)
#[test]
fn a_spot_a_raw_command_changed_is_not_saved_as_the_one_before() {
    let d = Files::new("raw-command");
    for (command, word) in [("set_rake 0.1 5", "rake"), ("set_range IP KK\nbuild_tree", "ranges"), ("set_pot 0 0 60\nbuild_tree", "tree settings")] {
        let spot = call("postflop_solve", &river()).unwrap();
        call("upi", &json!({"handle": spot["handle"], "commands": command})).unwrap();
        let e = call("postflop_save", &json!({"handle": spot["handle"], "save": d.at("x.theta")})).unwrap_err();
        assert!(e.contains(word), "{command}: {e}");
    }
    // One that only reads changes nothing.
    let spot = call("postflop_solve", &with(&river(), json!({"rake": {"fraction": 0.05, "cap": 3.3}}))).unwrap();
    call("upi", &json!({"handle": spot["handle"], "commands": "calc_results"})).unwrap();
    call("postflop_save", &json!({"handle": spot["handle"], "save": d.at("y.theta")})).unwrap();
    open(&d.at("y.theta")).unwrap();
}

/// Stacks of others in the field and a satellite's target are chips in the file, as every amount, however fine the hand is counted.
#[test]
fn amounts_of_the_field_are_chips() {
    let d = Files::new("field-in-chips");
    let table = json!({"stacks": [200, 900], "other_stacks": [400.125]});
    for (n, equity, place, want) in [
        ("mtt.theta", json!({"model": "mtt_icm", "payouts": [50, 30, 20], "other_stacks": [300.125, 250]}), "/other_stacks", json!([300.125, 250.0])),
        ("milestone.theta", json!({"model": "satellite", "seats": 2, "seat_value": 100, "milestone": {"target": 1000.125}}), "/target", json!(1000.125)),
    ] {
        let spot = with(&river(), json!({"equity": equity, "table": table}));
        let Ok(solved) = call("postflop_solve", &with(&spot, json!({"save": d.at(n)}))) else { panic!("{n}: {:?}", call("postflop_solve", &spot).err()) };
        let payoffs = meta(&d.at(n))["settings"]["inputs"]["payoffs"].clone();
        assert!(payoffs["parts_of_a_chip"].as_u64().unwrap() > 100, "{payoffs}");
        assert_eq!(payoffs["model"].pointer(place), Some(&want), "{payoffs}");
        assert_eq!(open(&d.at(n)).unwrap()["game_value"], solved["game_value"], "{n}");
    }
}

#[test]
fn damage_and_newer_names_are_told_apart() {
    let d = Files::new("told-apart");
    let file = d.solved("x.theta", &river());
    let opened = open(&d.changed(&file, |m| (m["settings"]["target"]["of_later"], m["settings"]["seat_odds"]) = (json!(1), json!([1, 2])))).unwrap();
    assert_eq!(opened["file_info"]["not_known_here"], json!(["settings.seat_odds", "settings.target.of_later"]));
    let opened = open(&d.changed(&file, |m| m["writer"] = json!("theta 99.1.0"))).unwrap();
    assert!(opened["file_info"]["notes"].to_string().contains("newer Theta"), "{}", opened["file_info"]);
    for (k, v) in [("locked", json!("x")), ("held", json!([1]))] {
        let e = open(&d.changed(&file, |m| m["settings"][k] = v)).unwrap_err();
        assert!(e.contains(k), "{e}");
    }
    for k in ["storage", "contents", "averaging", "averages_restart", "trusted_read", "incentives", "isomorphic", "dead_rivers", "iteration"] {
        let e = open(&d.changed(&file, |m| drop(m.as_object_mut().unwrap().remove(k)))).unwrap_err();
        assert!(e.contains(k), "without {k}: {e}");
    }
    for wrong in [json!("4"), json!(258), json!(-1)] {
        let e = open(&d.changed(&file, |m| m["averaging"] = wrong.clone())).unwrap_err();
        assert!(e.contains("averaging"), "{wrong}: {e}");
    }
    // One bit of the version is damage; the first byte too.
    for (at, bit) in [(8, 1), (8, 2), (8, 4), (9, 1), (0, 1)] {
        let mut b = std::fs::read(&file).unwrap();
        b[at] ^= bit;
        std::fs::write(d.at("bit.theta"), b).unwrap();
        let e = open(&d.at("bit.theta")).unwrap_err();
        assert!(e.contains("damaged") && !e.contains("first release") && !e.contains(".theta.theta"), "{at} {bit}: {e}");
    }
}

/// The method in the file decides how a solve goes on, not what was typed or is automatic today.
#[test]
fn a_solve_goes_on_by_the_method_of_its_file() {
    let d = Files::new("method");
    let turn = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs", "ip_range": "QQ+,AKs", "bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}, "max_iterations": 20, "accuracy": 0, "threads": 1, "device": "cpu"});
    let on = |file: &str| {
        let o = open(file).unwrap();
        let r = call("postflop_resolve", &json!({"handle": o["handle"], "max_iterations": 20, "accuracy": 0})).unwrap();
        let again = d.at("on.theta");
        call("postflop_save", &json!({"handle": o["handle"], "save": again})).unwrap();
        (r["results"]["game_value"].clone(), r["results"]["exploitability"].clone(), meta(&again))
    };
    for (n, more) in [("dcfr", json!({})), ("pcfr+", json!({})), ("dcfr-g3", json!({"prune": true})), ("dcfr+", json!({"low_memory": true})), ("dcfr-g4", json!({}))] {
        let file = d.solved("x.theta", &with(&with(&turn, json!({"cfr_variant": n})), more));
        let (value, gain, m) = on(&file);
        assert_eq!((&m["method"]["algorithm"], m["changes"].as_array().map(Vec::len)), (&json!(n), Some(0)), "{m}");
        let untold = d.changed(&file, |m| ["cfr_variant", "prune"].iter().for_each(|k| drop(m["settings"]["spot"].as_object_mut().unwrap().remove(*k))));
        let (v, g, m) = on(&untold);
        assert_eq!((v, g, &m["method"]["algorithm"]), (value, gain, &json!(n)), "{n}");
    }
    let e = open(&d.changed(&d.solved("y.theta", &river()), |m| m["method"]["algorithm"] = json!("ccfr-9"))).unwrap_err();
    assert!(e.contains("ccfr-9") && e.contains("update Theta"), "{e}");
}

/// A file made on another computer: another system, processor, memory and number of threads in its words, and this one's in the solve that goes on.
#[test]
fn a_file_of_another_computer_opens_and_goes_on_the_same() {
    let d = Files::new("other-computer");
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 900], "other_stacks": [400]}});
    for (n, more) in [("chips", json!({})), ("icm", icm), ("16bit", json!({"storage": "16bit"})), ("compact", json!({"storage": "compact"})), ("rake", json!({"rake": {"fraction": 0.05, "cap": 3}}))] {
        let file = d.solved("x.theta", &with(&with(&river(), json!({"board": "Kh9h5d2d", "oop_range": "QQ+,AKs", "ip_range": "QQ+,AKs"})), more));
        let theirs = d.changed(&file, |m| {
            let l = &mut m["solved_with"][0];
            for (k, v) in [("os", json!("macos")), ("arch", json!("aarch64")), ("cpu", json!("Apple M3 Pro")), ("cores", json!(11)), ("threads", json!(11)), ("memory_bytes", json!(1u64 << 45)),
                ("memory_limit_bytes", json!(1u64 << 44)), ("device", json!("gpu")), ("gpu_kernel", json!("metal")), ("gpus", json!(["Apple M3 Pro"]))]
            {
                l[k] = v;
            }
        });
        let mut all = vec![];
        for (file, threads) in [(&file, 1), (&theirs, 1), (&theirs, 2), (&theirs, 3)] {
            std::env::set_var("THETA_THREADS", threads.to_string());
            let o = open(file).unwrap_or_else(|e| panic!("{n}: {e}"));
            let r = call("postflop_resolve", &json!({"handle": o["handle"], "max_iterations": 20, "accuracy": 0})).unwrap_or_else(|e| panic!("{n}: {e}"));
            all.push(json!([o["game_value"], o["exploitability"], o["root"], r["results"]["game_value"], r["results"]["exploitability"]]));
        }
        assert!(all.windows(2).all(|w| w[0] == w[1]), "{n}: {all:#?}");
    }
}

/// The id is the solve's: the same in every file of it, another for another solve, also of the same game; and it names the hand a flop was made from.
#[test]
fn a_solve_has_one_id_and_names_the_hand_it_came_from() {
    let d = Files::new("ids");
    let id = |file: &str| {
        let (m, s) = (meta(file)["id"].clone(), theta_runtime::stored::read_summary(&mut std::fs::File::open(file).unwrap()).unwrap()["id"].clone());
        assert!(m == s && m.as_str().is_some_and(|x| x.len() == 32), "{m} {s}");
        m
    };
    let first = d.solved("a.theta", &river());
    let mut same = vec![];
    let o = open(&first).unwrap();
    assert_eq!(o["file_info"]["solve_id"], id(&first));
    let save = |n: &str, more: Value| {
        call("postflop_save", &with(&json!({"handle": o["handle"], "save": d.at(n)}), more)).unwrap();
        id(&d.at(n))
    };
    same.push(save("again.theta", json!({})));
    same.push(save("small.theta", json!({"precision": "strategy16"})));
    call("postflop_resolve", &json!({"handle": o["handle"], "max_iterations": 5, "accuracy": 0})).unwrap();
    same.push(save("on.theta", json!({})));
    call("postflop_lock", &json!({"handle": o["handle"], "line": "", "max_iterations": 5, "accuracy": 0})).unwrap();
    same.push(save("locked.theta", json!({})));
    assert!(same.iter().all(|x| *x == id(&first)), "{same:?}");
    let new = call("postflop_load", &json!({"file": first, "resolve": true, "device": "cpu"})).unwrap();
    call("postflop_save", &json!({"handle": new["handle"], "save": d.at("new.theta")})).unwrap();
    assert_ne!(id(&d.at("new.theta")), id(&first), "solved anew");
    assert_ne!(id(&d.solved("b.theta", &river())), id(&first), "the same game, another solve");

    // A flop from a line of a saved hand.
    let hand = d.at("hand.theta");
    call("nash", &json!({"stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_blind_first", "engine": "monte_carlo", "iterations": 5000, "seed": 1, "threads": 1, "tree": {"type": "general"}, "save": hand})).unwrap();
    let shown = call("load", &json!({"path": hand})).unwrap();
    let node = shown["nodes"].as_array().unwrap().iter().find(|n| n["path"].as_str().is_some_and(|p| p.starts_with("[F, R") && !p[1..].contains("C")) && n["player"] == 2).expect("BTN folds, SB raises");
    let spot = with(&river(), json!({"bunching": {"from_preflop": {"file": hand, "node": node["path"]}}}));
    let flop = d.solved("flop.theta", &spot);
    let (m, h) = (meta(&flop), theta_save::native::Index::read(&mut std::fs::File::open(&hand).unwrap()).unwrap().meta["id"].clone());
    assert_eq!(m["from_preflop"]["id"], h, "{}", m["from_preflop"]);
    // The hand as built, too: another solve of the same hand has another id and this fingerprint.
    let built = theta_hrc::files::settings_of_file(&hand).unwrap()["fingerprint"].clone();
    assert_eq!((built.as_str().map(str::len), &m["from_preflop"]["fingerprint"]), (Some(64), &built));
    let line = m["from_preflop"]["line"].as_str().unwrap();
    assert!(line.starts_with("f-b"), "{line}");
    // The hand itself: opened and saved, and dealt on, it is the same solve; from the start another.
    for (n, more, same) in [("saved.theta", json!({}), true), ("dealt.theta", json!({"iterations": 100}), true), ("start.theta", json!({"iterations": 100, "reset": "all"}), false)] {
        call("load", &with(&json!({"path": hand, "threads": 1, "save": d.at(n)}), more)).unwrap();
        let now = theta_save::native::Index::read(&mut std::fs::File::open(d.at(n)).unwrap()).unwrap().meta["id"].clone();
        assert!(now.is_string() && (now == h) == same, "{n}: {now} {h}");
    }
    // The hand may be gone.
    std::fs::remove_file(&hand).unwrap();
    assert_eq!(open(&flop).unwrap()["file_info"]["from_preflop"]["id"], h);
    assert_eq!(meta(&first)["from_preflop"], Value::Null);
}

/// A solve that goes on looks at its accuracy as the file's did, typed or not, and not as the program does by itself; the call wins.
#[test]
fn a_solve_goes_on_at_the_pace_of_its_file() {
    let d = Files::new("pace");
    let file = d.solved("x.theta", &river());
    let target = |f: &str| meta(f)["settings"]["target"].clone();
    assert_eq!(target(&file)["check_every"], json!({"part_of_those_done": 0.25, "least": 10, "most": 50}));
    let other = d.changed(&file, |m| {
        let t = &mut m["settings"]["target"];
        (t["check_every"], t["check_timing"], t["spike_grace"]) = (json!({"part_of_those_done": 0.0, "least": 7, "most": 7}), json!("fixed"), json!(0.5));
    });
    let looks = |more: Value| {
        let o = open(&other).unwrap();
        let r = call("postflop_resolve", &with(&json!({"handle": o["handle"], "max_iterations": 20, "accuracy": 0}), more)).unwrap();
        call("postflop_save", &json!({"handle": o["handle"], "save": d.at("on.theta")})).unwrap();
        (r["run"]["checks"].as_array().unwrap_or_else(|| panic!("{}", r["run"])).iter().map(|c| c["iteration"].as_u64().unwrap()).collect::<Vec<_>>(), target(&d.at("on.theta")))
    };
    let (at, t) = looks(json!({}));
    assert_eq!((at, &t["check_every"]["least"], &t["check_timing"], &t["spike_grace"]), (vec![7, 14, 20], &json!(7), &json!("fixed"), &json!(0.5)));
    assert_eq!(looks(json!({"check_every": 10})).0, [10, 20]);
    for k in ["check_every", "check_timing", "spike_guard", "spike_grace"] {
        let e = open(&d.changed(&file, |m| drop(m["settings"]["target"].as_object_mut().unwrap().remove(k)))).unwrap_err();
        assert!(!e.is_empty() && e.contains("settings.target"), "{e}");
    }
}
