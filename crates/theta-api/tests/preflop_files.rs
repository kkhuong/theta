//! A `.theta` file of a hand before the flop holds what the hand is built from (`settings.inputs`, theta-save's `inputs`): it opens as the same hand
//! whatever the program fills in by then and by whichever rules it runs, solved again from its own list it gives the same numbers, and a setting that is
//! lost or another is noticed. A program of its own: the defaults and the rules are the whole program's.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};
use theta_study::defaults::use_others;

static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

fn with(mut a: Value, more: &Value) -> Value {
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

/// Hands by name: what each leaves to the program or could lose on the way.
fn hands() -> Vec<(&'static str, Value)> {
    let pay = json!([50, 30, 20]);
    let hand = |more: Value| with(json!({"stacks": [1500, 900, 2100], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular", "engine": "monte_carlo", "iterations": 4000, "seed": 3, "threads": 1, "device": "cpu"}), &more);
    let table = json!({"board": "As9c7h", "start": "R250, C", "ranges": ["22+,A2s+:0.7", "TT-22,AhKh:0.33333"]});
    vec![
        ("everything left out", hand(json!({}))),
        ("the general tree", hand(json!({"tree": {"type": "general"}}))),
        ("what HRC's words leave out", hand(json!({"check_nodes": "fold", "tree": {"type": "general", "caller_extra": 1, "seat_sizes": [{"seat": 0, "open": "3.12345bb"}], "sizes_open_sb": "3.33333bb", "max_bet": 400}}))),
        ("rake", hand(json!({"tree": {"type": "general"}, "equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 60}}}))),
        ("who posts the ante", hand(json!({"ante": 100, "ante_type": "bb_blind_first", "tree": {"type": "general"}}))),
        ("straddle and splash", hand(json!({"stacks": [1500, 900, 2100, 1000], "straddle": "single", "splash": 40}))),
        ("the depth of FGS", hand(json!({"stacks": [1500, 900], "equity": {"model": "fgs", "payouts": pay}}))),
        ("the ICM method and the bounty's factor", hand(json!({"equity": {"model": "mtt_icm", "payouts": pay, "other_stacks": vec![1300; 120], "bounty": {"type": "progressive", "bounties": [1, 2, 3]}, "other_bounty": 3}}))),
        ("the steps of the continuation model", hand(json!({"stacks": [1500, 900], "equity": {"model": "continuation", "payouts": [60, 40], "max_active": 2}}))),
        ("a milestone in fine chips", hand(json!({"stacks": [15, 9, 21], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular", "equity": {"model": "satellite", "seats": 2, "seat_value": 100, "milestone": {"target": 30.1}}}))),
        ("after the flop, by hands", hand(json!({"stacks": [1500, 900], "tree": {"type": "general"}, "postflop": {"type": "general", "postflop_add_allin_spr": [2, 3]}, "abstraction": "classes"}))),
        ("a table of card groups", hand(json!({"stacks": [1500, 1500], "tree": {"type": "general"}, "postflop": {"type": "basic"}, "abstraction": "64", "sampling": "explore", "runouts": 2}))),
        ("a flop by rule", hand(json!({"stacks": [1500, 900], "postflop": {"type": "basic"}, "abstraction": "strict,balanced,relaxed", "subtree": table}))),
        ("flops by the leaf net", hand(json!({"tree": {"type": "general"}, "postflop": {"type": "leafnet", "rounds": 1, "round_iterations": 4000, "cache_dir": ""}}))),
        ("flops solved", hand(json!({"stacks": [1500, 1500], "tree": {"type": "general"}, "postflop": {"type": "realization", "flops": 1, "rounds": 1, "round_iterations": 4000, "max_spots": 1, "target_pct": 40, "max_iterations": 2,
            "bets": {"flop": [], "turn": [], "river": [], "raise": [], "allin": true, "cap": 1}, "cache_dir": ""}}))),
    ]
}

/// The numbers of an answer.
fn numbers(v: &Value) -> Value {
    json!([v["start_equity"], v["ev"], v["nodes"], v["iterations"]])
}

fn notes(v: &Value) -> String {
    v["file_info"]["notes"].as_array().map_or(String::new(), |l| l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"))
}

#[test]
fn a_file_opens_the_same_whatever_the_program_fills_in() {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("preflop-defaults");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let mut wrong = vec![];
    for rules in [Compat::Fixed, Compat::Hrc] {
        for (what, a) in hands() {
            compat::set(rules);
            use_others(false);
            let solved = call("nash", &with(a, &json!({"save": file, "full": true}))).unwrap_or_else(|e| panic!("{what}: {e}"));
            let read = || {
                let opened = call("load", &json!({"path": file, "full": true}))?;
                let on = if what.starts_with("flops") { Value::Null } else { numbers(&call("load", &json!({"path": file, "full": true, "iterations": 500, "threads": 1}))?) };
                let lazy = call("load", &json!({"path": file, "lazy": true, "nodes": {"open": ["[]"], "depth": 1}})).map_or(Value::Null, |v| numbers(&v));
                Ok::<_, String>((json!([numbers(&opened), on, lazy]), notes(&opened)))
            };
            let (same, said) = read().unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(said, "", "{what}");
            // (What was sampled is in the file in single precision, the starting values are as they were.)
            assert_eq!(same[0][0], solved["start_equity"], "{what}");
            use_others(true);
            compat::set(if rules == Compat::Fixed { Compat::Hrc } else { Compat::Fixed });
            match read() {
                Ok((v, said)) if v == same && said.is_empty() => {}
                Ok((_, said)) => wrong.push(format!("{what}, {rules:?}: other numbers ({said})")),
                Err(e) => wrong.push(format!("{what}, {rules:?}: {e}")),
            }
        }
    }
    use_others(false);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `hand_config` of a file gives the call that solves its hand anew: with every setting named, so that no default is asked, and the same numbers.
#[test]
fn a_file_is_solved_again_from_its_own_list() {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("preflop-again");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let schema = theta_api::operations().into_iter().find(|o| o.name == "nash").unwrap().input_schema;
    let mut wrong = vec![];
    for rules in [Compat::Fixed, Compat::Hrc] {
        for (what, a) in hands() {
            compat::set(rules);
            use_others(false);
            let first = call("nash", &with(a.clone(), &json!({"save": file, "full": true}))).unwrap();
            let config = call("hand_config", &json!({"path": file})).unwrap();
            assert_eq!(config["tree_restored"], true, "{what}: {}", config["notes"]);
            let again = &config["nash"];
            for part in ["tree", "postflop"] {
                let named = again[part].as_object().unwrap();
                let known = schema["properties"][part]["oneOf"].as_array().unwrap().iter().find(|v| v["properties"]["type"]["const"] == named["type"]);
                for k in known.unwrap()["properties"].as_object().unwrap().keys() {
                    // (A cap that is not there is none; where the tables are kept is this machine's; exact solves are not the leaf net's.)
                    let left = !named.contains_key(k) && !["max_bet", "max_raises", "bet_increment", "min_bet", "cache_dir"].iter().any(|n| k.contains(n));
                    if left {
                        wrong.push(format!("{what}: {part}.{k} is not named"));
                    }
                }
            }
            let mut call_again = with(again.clone(), &json!({"iterations": a["iterations"], "seed": 3, "threads": 1, "device": "cpu", "full": true}));
            if what.starts_with("flops") {
                call_again["postflop"]["cache_dir"] = json!("");
            }
            // (A method that was automatic is so again for a hand taken from a file, which may be changed: left out there. The file says which it was.)
            if again["equity"]["model"] == "mtt_icm" {
                assert!(again["equity"].get("method").is_none(), "{what}");
                let list = theta_hrc::files::settings_of_file(&file).unwrap()["inputs"].clone();
                assert_eq!(list["payoffs"]["method_chosen"], "auto", "{list}");
                call_again["equity"]["method"] = list["payoffs"]["method"].clone();
            }
            use_others(true);
            match call("nash", &call_again) {
                Ok(v) if numbers(&v) == numbers(&first) => {}
                Ok(_) => wrong.push(format!("{what}, {rules:?}: other numbers from {call_again}")),
                Err(e) => wrong.push(format!("{what}, {rules:?}: {e} from {call_again}")),
            }
        }
    }
    use_others(false);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `file` with its meta changed, as `out`, and its checksum of the settings made again: what these tests look at is what is behind it.
fn with_meta(file: &str, out: &str, change: impl FnOnce(&mut Value)) {
    let b = std::fs::read(file).unwrap();
    let word = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as usize;
    let dir = zstd::stream::decode_all(&b[word(16)..word(16) + word(24)]).unwrap();
    let n = u32::from_le_bytes(dir[..4].try_into().unwrap()) as usize;
    let mut meta: Value = serde_json::from_slice(&dir[4..4 + n]).unwrap();
    change(&mut meta);
    if meta["settings"]["sha256"].is_string() {
        let mut sum = theta_preflop::abstraction::sha256::Sha256::new();
        [&meta["settings"]["inputs"], &meta["settings"]["hrc"], &meta["state"]].into_iter().chain(meta["settings"].get("accuracy")).for_each(|v| sum.update(&theta_runtime::answers::in_bytes(v)));
        meta["settings"]["sha256"] = json!(sum.finish_hex());
    }
    let meta = serde_json::to_vec(&meta).unwrap();
    let dir = zstd::bulk::compress(&[&(meta.len() as u32).to_le_bytes()[..], &meta, &dir[4 + n..]].concat(), 3).unwrap();
    let mut to = b[..word(16)].to_vec();
    to[24..32].copy_from_slice(&(dir.len() as u64).to_le_bytes());
    to.extend(dir);
    theta_runtime::stored::header::seal(&mut to);
    std::fs::write(out, to).unwrap();
}

#[test]
fn a_lost_setting_is_noticed() {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    compat::set(Compat::Fixed);
    use_others(false);
    let d = theta_runtime::tempdir::TempDir::new("preflop-lost");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let other = at("other.theta");
    let all = hands();
    let file = |what: &str| {
        let f = at(&format!("{what}.theta"));
        if !std::path::Path::new(&f).exists() {
            let a = &all.iter().find(|h| h.0 == what).unwrap().1;
            call("nash", &with(a.clone(), &json!({"save": f}))).unwrap();
        }
        f
    };
    // The hand, where in its list, what is there instead.
    let method = "the ICM method and the bounty's factor";
    let lost = [
        ("rake", "/payoffs/rake", Value::Null),
        ("rake", "/payoffs/rake/fraction", json!(0.04)),
        ("rake", "/payoffs/rake/cap", json!(30)),
        ("rake", "/payoffs/rake/taken", json!("at_a_showdown")),
        ("rake", "/table/stacks/0", json!(1600)),
        ("everything left out", "/table/stacks/1", json!(901)),
        ("everything left out", "/table/ante", json!(0)),
        ("everything left out", "/table/moving_button", json!(true)),
        ("who posts the ante", "/table/ante_type", json!("every_player")),
        ("straddle and splash", "/table/straddle", json!("none")),
        ("straddle and splash", "/table/splash", json!(0)),
        ("the depth of FGS", "/payoffs/payouts/0", json!(55)),
        ("the depth of FGS", "/payoffs/depth", json!(1)),
        (method, "/payoffs/method", json!("hrc")),
        (method, "/payoffs/bounty/factor", json!(0.25)),
        (method, "/payoffs/bounty", Value::Null),
        (method, "/payoffs/other_stacks/7", json!(5000)),
        ("the steps of the continuation model", "/payoffs/steps", json!(12)),
        ("a flop by rule", "/start/hands/0/1/0", json!(0.6)),
        ("a flop by rule", "/table/moving_button", json!(true)),
        ("a table of card groups", "/table/splash", json!(1)),
        ("a milestone in fine chips", "/payoffs/target", json!(3010)),
        ("a milestone in fine chips", "/table/parts_of_a_chip", json!(100)),
    ];
    let mut missed = vec![];
    for (what, place, new) in lost {
        with_meta(&file(what), &other, |m| *m["settings"]["inputs"].pointer_mut(place).unwrap_or_else(|| panic!("{what}: {place}")) = new.clone());
        match call("load", &json!({"path": other})) {
            Err(e) => println!("{what}, {place} {new}: refused: {}", e.lines().next().unwrap_or("")),
            Ok(v) if notes(&v).contains(" in the file, ") => println!("{what}, {place} {new}: {}", notes(&v)),
            Ok(_) => missed.push(format!("{what}: {place} {new}")),
        }
    }
    assert!(missed.is_empty(), "not a word of:\n{}", missed.join("\n"));
    // Nothing opens, deals on or is solved again by HRC's words or by the game's: without them every hand is as it was.
    for (what, _) in &all {
        let file = file(what);
        with_meta(&file, &other, |m| {
            m["settings"]["hrc"] = json!({});
            m["game"] = json!({"table": {"stacks": [5]}});
        });
        for more in [json!({"full": true}), json!({"iterations": 300, "threads": 1}), json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 1}})] {
            let read = |f: &str| call("load", &with(json!({"path": f}), &more)).map(|v| (numbers(&v), notes(&v))).map_err(|e| e.replace(f, ""));
            assert_eq!(read(&other), read(&file), "{what}, {more}");
        }
        let again = |f: &str| call("hand_config", &json!({"path": f})).map(|v| json!([v["nash"], v["notes"], v["tree_restored"]])).unwrap();
        assert_eq!(again(&other), again(&file), "{what}");
    }
}

/// Every field of every list, changed one at a time: the hand is refused by its fingerprint or in words, or the field is on the list of what is left out of the
/// fingerprint, with its reason there (`theta_runtime::answers::LEFT_OUT`).
#[test]
fn every_field_of_a_hand_is_in_its_fingerprint() {
    fn leaves(v: &Value, at: &str, f: &mut Vec<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, x)| leaves(x, &format!("{at}/{k}"), f)),
            Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| leaves(x, &format!("{at}/{i}"), f)),
            Value::Null => {}
            _ => f.push(at.into()),
        }
    }
    const NAMES: [[&str; 2]; 8] = [["every_player", "big_blind_blind_first"], ["big_blind_ante_first", "big_blind_blind_first"], ["none", "single"], ["every_pot", "at_a_showdown"], ["hrc", "de"], ["fixed", "hrc"],
        ["dealt", "in_the_deck"], ["leafnet", "realization"]];
    // What the hand as built is asked for itself: a change there has to be refused too.
    const BUILT: [&str; 5] = ["table", "start", "hands", "rake", "poker_game"];
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    compat::set(Compat::Fixed);
    use_others(false);
    let d = theta_runtime::tempdir::TempDir::new("preflop-fields");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let (mut asked, mut by_print, mut wrong) = (std::collections::BTreeSet::new(), 0, vec![]);
    for (i, (what, hand)) in hands().into_iter().enumerate() {
        let (file, other) = (at(&format!("{i}.theta")), at("other.theta"));
        call("nash", &with(hand, &json!({"save": file}))).unwrap_or_else(|e| panic!("{what}: {e}"));
        let (mut all, mut model) = (vec![], Value::Null);
        with_meta(&file, &other, |m| {
            leaves(&m["settings"]["inputs"], "", &mut all);
            model = m["settings"]["inputs"]["payoffs"]["name"].clone();
        });
        for place in all {
            let general = place.split('/').map(|x| if x.parse::<usize>().is_ok() { "#" } else { x }).collect::<Vec<_>>().join("/");
            if !asked.insert((model.to_string(), general)) {
                continue;
            }
            with_meta(&file, &other, |m| {
                let x = m["settings"]["inputs"].pointer_mut(&place).unwrap();
                *x = match &*x {
                    Value::Number(n) if n.is_u64() => json!(n.as_u64().unwrap() + 1),
                    Value::Number(n) => json!(n.as_f64().unwrap() * 1.5 + 0.25),
                    Value::Bool(b) => json!(!*b),
                    x => {
                        let s = x.as_str().unwrap();
                        let known = NAMES.iter().find_map(|[a, b]| if s == *a { Some(*b) } else { (s == *b).then_some(*a) });
                        known.map_or_else(|| json!(format!("{s}x")), |k| json!(k))
                    }
                };
            });
            let left_out = theta_runtime::answers::LEFT_OUT.iter().any(|(p, _)| !BUILT.contains(p) && format!("{place}/").starts_with(&format!("/{p}/")));
            match call("load", &json!({"path": other})) {
                Err(e) => by_print += usize::from(e.contains("its fingerprint is")),
                Ok(_) if left_out => {}
                Ok(_) => wrong.push(format!("{what}: {place}")),
            }
        }
    }
    assert!(wrong.is_empty(), "another hand under the same fingerprint:\n{}", wrong.join("\n"));
    assert!(by_print >= 40, "only {by_print} of {} fields were refused by the fingerprint", asked.len());
}

#[test]
fn files_of_others_are_refused_in_words() {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    compat::set(Compat::Fixed);
    use_others(false);
    let d = theta_runtime::tempdir::TempDir::new("preflop-refused");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let other = at("other.theta");
    let solve = |what: &str| {
        let f = at(&format!("{what}.theta"));
        call("nash", &with(hands().into_iter().find(|h| h.0 == what).unwrap().1, &json!({"save": f, "iterations": 200}))).unwrap();
        f
    };
    let read = || call("load", &json!({"path": other})).map(|v| v["ev"].clone());
    let (table, rule, plain) = (solve("a table of card groups"), solve("a flop by rule"), solve("everything left out"));
    // Card groups that are not this Theta's.
    let turn = theta_preflop::abstraction::Registry::global().for_street(2)[0].id.clone();
    for (file, place, new) in [
        (&table, "/card_groups/by_street/0/table", json!("00ff")),
        (&table, "/card_groups/by_street/0/table", json!(turn)),
        (&rule, "/card_groups/checksum", json!("00ff")),
        (&rule, "/card_groups/by_street/1/made_by", json!("strict")),
        (&rule, "/start/hands/0/0/1", json!("AsAh KdKs")),
    ] {
        with_meta(file, &other, |m| *m["settings"]["inputs"].pointer_mut(place).unwrap() = new.clone());
        let e = read().unwrap_err();
        assert!(e.contains("other card groups than this Theta has"), "{place} {new}: {e}");
    }
    // Another table with as many groups would be read without a word but for its checksum: the numbers fit.
    let hand = call("load", &json!({"path": table, "full": true})).unwrap();
    assert!(hand["nodes"].as_array().unwrap().iter().any(|n| n["street"].as_u64() > Some(0)), "the hand has no flop");
    with_meta(&table, &other, |m| m["settings"]["inputs"]["card_groups"] = Value::Null);
    assert!(read().is_err());
    // A file from before the list, one of a later list, a setting beside it.
    with_meta(&plain, &other, |m| {
        let hrc = m["settings"]["hrc"].take();
        m["settings"] = hrc;
    });
    assert!(read().unwrap_err().contains("before the first release: solve the spot again"));
    with_meta(&plain, &other, |m| m["settings"]["inputs"]["version"] = json!(2));
    assert!(read().unwrap_err().contains("update Theta"));
    for place in ["/settings", "/settings/inputs", "/settings/inputs/table", "/settings/inputs/tree", "/settings/inputs/tree/before_the_flop", "/settings/inputs/table/bet_caps/1", "/settings/inputs/payoffs", "/settings/method"] {
        with_meta(&plain, &other, |m| m.pointer_mut(place).unwrap()["of_later"] = json!(1));
        assert!(read().unwrap_err().contains("of_later"), "{place}");
    }
    with_meta(&table, &other, |m| m["settings"]["inputs"]["card_groups"]["by_street"][2]["of_later"] = json!(1));
    assert!(read().unwrap_err().contains("of_later"));
    // Numbers no hand has.
    let fgs = solve("the depth of FGS");
    for (file, place, new) in [
        (&plain, "/tree/players_in_a_pot", 0), (&plain, "/tree/players_in_a_pot", 1), (&plain, "/tree/players_in_a_pot", 4), (&plain, "/tree/players_in_a_pot", 1u64 << 60),
        (&fgs, "/payoffs/depth", 21), (&fgs, "/payoffs/depth_3way", 21), (&fgs, "/payoffs/depth_3way", 1u64 << 60),
    ] {
        with_meta(file, &other, |m| *m["settings"]["inputs"].pointer_mut(place).unwrap() = json!(new));
        let e = read().unwrap_err();
        assert!(e.contains("must be") && e.contains(if place.starts_with("/tree") { "players_in_a_pot" } else { "depth" }), "{place} {new}: {e}");
    }
    // A call may allow more players than there are: the file says all of them, and it is the same hand.
    let of = |most: u64| {
        let v = call("nash", &with(hands().into_iter().find(|h| h.0 == "the general tree").unwrap().1, &json!({"max_active": most, "save": other, "iterations": 200, "full": true}))).unwrap();
        (numbers(&v), theta_hrc::files::settings_of_file(&other).unwrap()["inputs"]["tree"]["players_in_a_pot"].clone())
    };
    assert_eq!(of(9), of(3));
    assert_eq!(of(9).1, 3);
}

/// Antes of an eighth, a seventh and a third of a blind, stacks between the hundredths: the user's numbers are in the file in full, and the hand comes back to
/// the bit, typed in blinds or in chips. Both ways are the same hand: to the bit where a millionth of a chip holds the amounts (an eighth). A seventh or a
/// third of a blind is not the same number of them in both, so the trees are the same up to a millionth of a blind and so are the strategies until the first
/// deal whose sampled action falls on the other side: from there the two are as far apart as two seeds, and meet again as the hand is solved
/// (results/format_preflop_2026-12-26).
#[test]
fn a_hand_of_odd_amounts_comes_back_whole() {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    compat::set(Compat::Fixed);
    use_others(false);
    let d = theta_runtime::tempdir::TempDir::new("preflop-odd");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let stacks = [19.875, 7.3125, 31.0, 12.5, 40.0, 9.875, 25.0, 15.0625, 22.0];
    // The part of a blind the ante is, the blind in chips that makes it a whole number of them.
    let mut n = 2;
    for (part, blind) in [(1.0 / 8.0, 100.0), (1.0 / 7.0, 700.0), (1.0 / 3.0, 300.0)] {
        for (kind, straddle) in [("regular", "off"), ("bb_blind_first", "off"), ("bb_ante_first", "single")] {
            for tree in ["push_fold", "general"] {
                n = if n == 9 { 2 } else { n + 1 };
                let straddle = if n < 4 { "off" } else { straddle };
                let what = format!("{n} players, ante {part} {kind}, straddle {straddle}, {tree}");
                let call_of = |bb: f64, deals: u64| {
                    let typed: Vec<f64> = stacks[..n].iter().map(|s| s * bb).collect();
                    let ante = if bb == 1.0 { part } else { (part * bb * 1e6).round() / 1e6 };
                    let a = json!({"stacks": typed.clone(), "big_blind": bb, "small_blind": bb / 2.0, "ante": ante, "ante_type": kind, "straddle": straddle, "tree": {"type": tree}, "max_active": 2,
                        "engine": "monte_carlo", "iterations": deals, "seed": 3, "threads": 1, "device": "cpu", "full": true});
                    (a, typed, ante)
                };
                let solve = |bb: f64| {
                    let (a, typed, ante) = call_of(bb, 3000);
                    let a = with(a, &json!({"save": file}));
                    let solved = call("nash", &a).unwrap_or_else(|e| panic!("{what}: {e}"));
                    let list = theta_hrc::files::settings_of_file(&file).unwrap()["inputs"]["table"].clone();
                    assert_eq!((&list["stacks"], &list["ante"], &list["big_blind"]), (&json!(typed), &json!(ante), &json!(bb)), "{what}");
                    let read = |more: Value| call("load", &with(json!({"path": file, "full": true}), &more)).unwrap_or_else(|e| panic!("{what}, blind {bb}: {e}"));
                    let opened = read(json!({}));
                    assert_eq!((&opened["start_equity"], notes(&opened)), (&solved["start_equity"], String::new()), "{what}");
                    let paths = |v: &Value| v["nodes"].as_array().unwrap().iter().map(|n| n["path"].clone()).collect::<Vec<_>>();
                    assert_eq!(paths(&opened), paths(&solved), "{what}");
                    // Saved again it is the same file's hand, and solved again from its list the same solve.
                    let again = call("hand_config", &json!({"path": file})).unwrap()["nash"].clone();
                    assert_eq!((&again["stacks"], &again["ante"]), (&json!(typed), &json!(ante)), "{what}");
                    read(json!({"save": file}));
                    assert_eq!(numbers(&read(json!({}))), numbers(&opened), "{what}");
                    let resolved = call("nash", &with(again, &json!({"iterations": 3000, "seed": 3, "threads": 1, "device": "cpu", "full": true}))).unwrap();
                    assert_eq!(numbers(&resolved), numbers(&solved), "{what}");
                    solved
                };
                let (blinds, chips) = (solve(1.0), solve(blind));
                // (Null: a hand the solve never came to there.)
                let played = |v: &Value| -> Vec<f64> {
                    let nodes = v["nodes"].as_array().unwrap();
                    nodes.iter().flat_map(|n| n["actions"].as_array().into_iter().flatten()).flat_map(|a| a["strategy"].as_array().unwrap()).map(|x| x.as_f64().unwrap_or(-1.0)).collect()
                };
                let ev = |v: &Value, bb: f64| v["ev"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() / bb).collect::<Vec<_>>();
                let far = |a: &[f64], b: &[f64]| {
                    assert_eq!(a.len(), b.len(), "{what}: another tree");
                    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
                };
                // The lines of the tree: the words between the amounts, and the amounts in blinds.
                let lines = |v: &Value, bb: f64| {
                    let all = v["nodes"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap()).collect::<Vec<_>>().join(" ");
                    let number = |c: char| c.is_ascii_digit() || c == '.';
                    let words = all.split(number).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("#");
                    (words, all.split(|c| !number(c)).filter_map(|n| n.parse::<f64>().ok()).map(|n| n / bb).collect::<Vec<_>>())
                };
                let ((words, amounts), (other_words, other_amounts)) = (lines(&blinds, 1.0), lines(&chips, blind));
                assert!(words == other_words && far(&amounts, &other_amounts) < 1e-6, "{what}: another tree");
                if part == 0.125 {
                    assert_eq!((far(&played(&blinds), &played(&chips)), far(&ev(&blinds, 1.0), &ev(&chips, blind)) < 1e-9), (0.0, true), "{what}");
                } else {
                    let short = |bb: f64| call("nash", &call_of(bb, 100).0).unwrap();
                    let (blinds, chips) = (short(1.0), short(blind));
                    let (played, ev) = (far(&played(&blinds), &played(&chips)), far(&ev(&blinds, 1.0), &ev(&chips, blind)));
                    assert!(played < 1e-6 && ev < 1e-6, "{what}: {played} {ev}");
                }
            }
        }
    }
}
