//! A file holds what its solve used: a program whose every default is another (`theta_study::defaults::OTHERS`) opens it, reads the same from it and
//! solves on with the same numbers. Each spot leaves out what the program fills in. A program of its own: the defaults are the whole program's.

use serde_json::{json, Value};
use theta_study::defaults::use_others;

/// The defaults and the rules are the whole program's: one test at a time.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

/// Spots by name: what each leaves to the program.
fn two_players() -> Vec<(&'static str, Value)> {
    let sized = json!({"bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}});
    let with = |more: Value| {
        let mut a = sized.clone();
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let pay = json!([50, 30, 20]);
    let seated = json!({"table_stacks": [400, 200, 900], "seats": [1, 2]});
    vec![
        ("bets, raises and the cap", json!({})),
        ("raises", with(json!({"stack": 900}))),
        ("the fine chip unit", with(json!({"pot": 5.5, "stack": 11.25}))),
        ("rake on folds", with(json!({"rake": {"fraction": 0.05}}))),
        ("the blinds and depth of FGS", with(json!({"equity": {"model": "fgs", "payouts": pay}, "table": seated, "ante": 0}))),
        ("the small blind of FGS", with(json!({"equity": {"model": "fgs", "payouts": pay, "depth": 1}, "table": {"table_stacks": [400, 200, 900], "seats": [1, 2]}, "big_blind": 20, "ante": 0}))),
        ("the ICM method", with(json!({"equity": {"model": "mtt_icm", "payouts": pay, "other_stacks": vec![300; 120], "bounty": {"type": "progressive", "bounties": [1, 2, 3]}, "other_bounty": 3}, "table": {"other_stacks": [400]}}))),
        ("the bounty's factor", with(json!({"equity": {"model": "icm", "payouts": pay, "bounty": {"type": "progressive", "bounties": [10, 20, 15]}}, "table": {"stacks": [200, 900], "other_stacks": [400]}}))),
        ("the steps of the continuation model", with(json!({"equity": {"model": "continuation", "payouts": [60, 40]}, "ante": 0}))),
        ("folding charts and the deals counted", with(json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20}}))),
    ]
}

/// What a call says that is no default, by name: with it, and the same spot without it (or with another).
fn said_by_the_call() -> Vec<(&'static str, Value, Value)> {
    let pay = json!([50, 30, 20]);
    let bets = |ip: &str, donk: &str| json!({"stack": 900, "bets": {"oop": {"turn": {"bet": "66"}, "river": {"bet": "66", "donk": donk}}, "ip": {"turn": {"bet": ip}, "river": {"bet": "66"}}}});
    let spr = |low: f64| json!({"bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}, "runout_bets": [{"street": "river", "spr": [low, null], "oop": {"bet": "25"}, "ip": {"bet": "25"}}]});
    let fgs = |level: Value, kind: &str| {
        json!({"bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}, "equity": {"model": "fgs", "payouts": pay, "depth": 3, "next_level": level},
            "table": {"table_stacks": [400, 200, 900, 30], "seats": [1, 2]}, "ante": 20, "ante_type": kind, "big_blind": 20, "small_blind": 10})
    };
    let rake = |cap: Value| json!({"bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}, "rake": {"fraction": 0.05, "cap": cap}});
    vec![
        ("the sizes of a donk bet", bets("66", "150"), bets("66", "66")),
        ("the SPR of a runout rule", spr(1.0), spr(50.0)),
        ("the cap of the rake", rake(json!(2)), rake(Value::Null)),
        ("the next level of FGS", fgs(json!({"at_depth": 1, "big_blind": 60, "small_blind": 30, "ante": 60}), "bb_blind_first"), fgs(Value::Null, "bb_blind_first")),
        ("the kind of ante", fgs(Value::Null, "regular"), fgs(Value::Null, "bb_blind_first")),
    ]
}

#[test]
fn a_file_opens_the_same_whatever_the_defaults_are() {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("changed-defaults");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let mut wrong = vec![];
    let spots = two_players().into_iter().map(|(what, more)| (what, more, None)).chain(said_by_the_call().into_iter().map(|(what, more, without)| (what, more, Some(without))));
    for (i, (what, more, without)) in spots.enumerate() {
        let file = at(&format!("{i}.theta"));
        let mut a = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,A5s", "ip_range": "QQ+,AKs", "max_iterations": 10, "accuracy": 0, "threads": 1, "device": "cpu", "save": file});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        use_others(false);
        call("postflop_solve", &a).unwrap_or_else(|e| panic!("{what}: {e}"));
        // What is read from it, and after ten more iterations.
        let read = || -> Result<Value, String> {
            let opened = call("postflop_load", &json!({"file": file, "handle": "x", "device": "cpu"}))?;
            let on = call("postflop_resolve", &json!({"handle": "x", "max_iterations": 10, "accuracy": 0}))?;
            Ok(json!([opened["game_value"], opened["exploitability"], opened["root"], on["results"]["game_value"], on["results"]["exploitability"]]))
        };
        let same = read().unwrap_or_else(|e| panic!("{what}: {e}"));
        if !use_others(true) {
            return; // (No debug assertions: nothing to change.)
        }
        match read() {
            Ok(v) if v == same => {}
            Ok(v) => wrong.push(format!("{what}: other numbers, and no word: {} for {}", v[0], same[0])),
            Err(e) => wrong.push(format!("{what}: {}", e.chars().take(160).collect::<String>())),
        }
        use_others(false);
        // The change is one: solved with the others the spot is another; without what the call says too.
        use_others(without.is_none());
        a.as_object_mut().unwrap().extend(without.into_iter().flat_map(|w| w.as_object().unwrap().clone()));
        a["save"] = json!(at("others.theta"));
        let others = call("postflop_solve", &a).unwrap_or_else(|e| panic!("{what}, the others: {e}"));
        use_others(false);
        assert_ne!((&others["game_value"], &others["exploitability"]), (&same[0], &same[1]), "{what}: the spot does not depend on it");
    }
    assert!(wrong.is_empty(), "{} of {} files depend on the defaults of the day:\n{}", wrong.len(), two_players().len() + said_by_the_call().len(), wrong.join("\n"));
}

/// Every place in a JSON value: `f` gets the path to each leaf and each object's or list's own.
fn places(v: &Value, at: &str, f: &mut Vec<String>) {
    match v {
        Value::Object(m) => m.iter().for_each(|(k, x)| {
            f.push(format!("{at}/{k}"));
            places(x, &format!("{at}/{k}"), f)
        }),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| {
            // (One player's number alone, too: all stacks changed at once show in the bets.)
            // (So a yes or no in a list, and each end of a rule's range.)
            if x.is_boolean() || x.is_number() && ["/stacks", "/behind", "/spr"].iter().any(|l| at.ends_with(l)) {
                f.push(format!("{at}/{i}"));
            }
            places(x, &format!("{at}/{i}"), f)
        }),
        _ => {}
    }
}

/// `file` with what its spot is built from changed, as `out`.
fn with_inputs(file: &str, out: &str, change: impl FnOnce(&mut Value)) {
    with_meta(file, out, |m| change(&mut m["settings"]["inputs"]));
}

fn with_meta(file: &str, out: &str, change: impl FnOnce(&mut Value)) {
    std::fs::write(out, theta_runtime::stored::mangled::meta(&std::fs::read(file).unwrap(), change)).unwrap();
}

/// Each field of what a file's spot is built from: taken out, the file is refused by the field's name; changed, it is refused or reads otherwise.
#[test]
fn every_field_of_a_file_is_needed_and_used() {
    let base = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,A5s", "ip_range": "QQ+,AKs", "max_iterations": 10, "accuracy": 0, "threads": 1, "device": "cpu"});
    let ends = json!({"bets": {"turn": {"bet": "66", "raise": "60"}, "river": {"bet": "66"}}, "runout_bets": [{"street": "river", "spr": [0.1, 1.1], "oop": {"bet": "25"}, "ip": {"bet": "25"}}]});
    let spots = two_players().into_iter().chain(said_by_the_call().into_iter().map(|(what, more, _)| (what, more))).chain([("a runout rule with an end", ends)]).collect();
    every_field(spots, &base, "postflop_solve", &|f| call("postflop_load", &json!({"file": f, "handle": "y", "device": "cpu"})).map(|o| json!([o["game_value"], o["exploitability"], o["root"]])));
}

/// The same with three and four players.
#[test]
fn every_field_of_a_file_of_many_players_is_needed_and_used() {
    let base = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "bets": {"bet": [50], "raise": [60], "allin": true}, "cap": 3, "iterations": 10, "threads": 1, "device": "cpu",
        "players": [{"name": "SB", "stack": 40, "range": "KK,QQ:0.5"}, {"name": "BB", "stack": 90, "range": "AA,KJ"}, {"name": "CO", "stack": 65, "range": "TT,22"}]});
    let with = |stack: &str, v: Value| {
        let mut p = base["players"].clone();
        p[1][stack] = v;
        p
    };
    let four = |more: Value| {
        let mut p = base["players"].as_array().unwrap().clone();
        p.push(json!({"name": "BTN", "stack": 120, "range": "77,A5s"}));
        let mut a = json!({"players": p});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let pay = json!([50, 30, 20]);
    let seats = json!([{"name": "SB", "stack": 40, "range": "KK,QQ:0.5", "seat": 1}, {"name": "BB", "stack": 90, "range": "AA,KJ", "seat": 2}, {"name": "CO", "stack": 65, "range": "TT,22", "seat": 0}]);
    let spots = vec![
        ("a rake with a cap", json!({"rake": {"fraction": 0.05, "cap": 1.0}})),
        ("a player who sits out", json!({"players": with("sit_out", json!(true))})),
        ("fine chips and limits", json!({"pot": 30.5, "round_to": 0.25, "allin_threshold": 0.3, "caps": {"max_bet": 38.0, "max_bet_total": 45.0, "max_raises_per_street": 1, "bet_increment": 0.5, "min_bet": 2.5}})),
        ("ICM with a bounty that grows", four(json!({"equity": {"model": "icm", "payouts": pay, "bounty": {"type": "progressive", "bounties": [10, 20, 15, 5, 8]}}, "others": [50]}))),
        ("a tournament with other tables", json!({"equity": {"model": "mtt_icm", "payouts": pay, "other_stacks": vec![300; 120], "bounty": {"type": "progressive", "bounties": [1, 2, 3, 2]}, "other_bounty": 3}, "others": [70]})),
        ("FGS, its next level and three in a pot", json!({"players": seats, "table_stacks": [65, 40, 90], "big_blind": 8, "small_blind": 4, "ante": 2, "ante_type": "bb_blind_first",
            "equity": {"model": "fgs", "payouts": pay, "depth": 2, "depth_3way": 1, "next_level": {"at_depth": 2, "big_blind": 16, "small_blind": 8, "ante": 4}}})),
        ("players who folded", json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+,KTs+"}], "method": "marginal"}})),
        ("a turn", json!({"board": "Kc Qd 7h 4s", "iterations": 4})),
        // The short stack only calls: no decision says how much.
        ("a short stack that only calls", json!({"bets": {"bet": [], "raise": [], "allin": false}, "players": [{"name": "SB", "stack": 100, "range": "KK,QQ"}, {"name": "BB", "stack": 50, "range": "AA,KJ"},
            {"name": "CO", "stack": 100, "range": "TT,22", "bets": {"bet": [], "raise": [], "allin": true}}]})),
        // Nobody can bet: there is no decision. (And a side pot made before the board.)
        ("a short stack and a pot nobody bets at", json!({"bets": {"bet": [50]}, "players": [{"name": "SB", "stack": 0, "invested": 4, "range": "KK,QQ"}, {"name": "BB", "stack": 0, "invested": 10, "range": "AA,KJ"}, {"name": "CO", "stack": 100, "invested": 10, "range": "TT,22"}]})),
        ("four, a short one", four(json!({"iterations": 4}))),
    ];
    let read = |f: &str| {
        let o = call("postflop_load_multiway", &json!({"file": f, "threads": 1, "device": "cpu"}))?;
        Ok(json!([o["players"], o["nodes"], o["file_info"]["notes"]]))
    };
    every_field(spots, &base, "postflop_solve_multiway", &read);
}

/// `read` of a file that was changed: as it is, and, where only its fingerprint stood in the way, with the fingerprint of what it says now.
fn both(f: &str, read: &dyn Fn(&str) -> Result<Value, String>) -> [Result<Value, String>; 2] {
    let first = read(f);
    let mended = first.as_ref().err().and_then(|e| theta_runtime::stored::mangled::mended(&std::fs::read(f).unwrap(), e));
    let second = match mended {
        Some(b) => {
            std::fs::write(f, b).unwrap();
            read(f)
        }
        None => first.clone(),
    };
    [first, second]
}

/// Also: a field that changes an answer is in the fingerprint. A file with another value there is refused, or reads the same.
fn every_field(spots: Vec<(&'static str, Value)>, base: &Value, solve: &str, read: &dyn Fn(&str) -> Result<Value, String>) {
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("every-field");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    // Places by name, lists as one: each is taken out once, and changed until a spot shows it.
    // (The two ends of a range are two places.)
    let general = |place: &str| {
        let (list, end) = place.split_once("/spr").map_or((place, ""), |(l, _)| (l, &place[l.len()..]));
        list.split('/').map(|x| if x.parse::<usize>().is_ok() { "#" } else { x }).collect::<Vec<_>>().join("/") + end
    };
    let (mut silent, mut tried) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    const NAMES: [[&str; 2]; 7] = [["fixed", "hrc"], ["hrc", "de"], ["every_player", "big_blind_blind_first"], ["big_blind_ante_first", "big_blind_blind_first"], ["turn", "river"], ["marginal", "separable"], ["auto", "by_hand"]];
    let (mut left, mut asked) = (vec![], std::collections::BTreeMap::<String, bool>::new());
    for (i, (what, more)) in spots.into_iter().enumerate() {
        let (file, other) = (at(&format!("{i}.theta")), at("other.theta"));
        let mut a = base.clone();
        a["save"] = json!(file);
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        use_others(false);
        call(solve, &a).unwrap_or_else(|e| panic!("{what}: {e}"));
        let same = read(&file).unwrap();
        let (mut all, mut kind) = (vec![], String::new());
        with_inputs(&file, &other, |v| {
            places(v, "", &mut all);
            kind = format!("{} {} {}", v["payoffs"]["model"]["name"], v["hands"].as_array().unwrap().len(), what);
        });
        for place in all {
            let (parent, name) = place.rsplit_once('/').unwrap();
            let known = asked.contains_key(&general(&place));
            let used = asked.entry(general(&place)).or_default();
            if !known && name.parse::<usize>().is_err() {
                with_inputs(&file, &other, |v| drop(v.pointer_mut(parent).unwrap().as_object_mut().unwrap().remove(name)));
                match read(&other) {
                    Err(e) if e.contains(name) => {}
                    r => left.push(format!("{what}, without {place}: {}", r.err().unwrap_or("opened".into()))),
                }
            }
            // Down, then up (more players or hands ahead take minutes); null in a list (no bound) stays; a text, null or a block has no other value here: a block's own fields are asked.
            // (For what is silent: once per payoff model and number of players, each player's own.)
            let first_time = !kind.contains("continuation") && tried.insert(format!("{kind} {place}")); // (Its values take seconds: each place is asked once there.)
            for up in [false, true] {
                let mut changed = false;
                let other_number = |n: f64| if up { n * 1.5 + 0.25 } else { n * 0.5 };
                with_inputs(&file, &other, |v| {
                    let x = v.pointer_mut(&place).unwrap();
                    let new = match &*x {
                        Value::Number(n) if n.is_u64() => json!(if up { n.as_u64().unwrap() + 1 } else { n.as_u64().unwrap() / 2 }),
                        Value::Number(n) => json!(other_number(n.as_f64().unwrap())),
                        Value::Bool(b) => json!(!*b),
                        Value::String(s) if up && NAMES.iter().flatten().any(|n| n == s) => json!(NAMES.iter().find_map(|[a, b]| if s == a { Some(*b) } else { (s == b).then_some(*a) })),
                        // (Where a number may stand.)
                        Value::Null if up => json!(1.0),
                        Value::Array(l) if l.first().is_some_and(Value::is_f64) => json!(l.iter().map(|x| x.as_f64().map(other_number)).collect::<Vec<_>>()),
                        _ => return,
                    };
                    *x = new;
                    changed = true;
                });
                if changed && (!*used || first_time) {
                    let [first, second] = both(&other, read);
                    if first.is_ok_and(|v| v != same) {
                        silent.insert(format!("{what}, {place}"));
                    }
                    *used |= second.map_or(true, |v| v != same);
                } else if !changed {
                    *used = true;
                }
            }
        }
    }
    let unused: Vec<&String> = asked.iter().filter(|x| !*x.1).map(|x| x.0).filter(|p| *p != "/blinds_given").collect(); // (Words only.)
    let asked = asked.len();
    assert!(silent.is_empty(), "changed, these give another answer under the same fingerprint (theta_runtime::answers): {silent:?}");
    assert!(left.is_empty() && unused.is_empty(), "{asked} fields; not refused without:\n{}\nnot used:\n{}", left.join("\n"), unused.iter().map(|x| x.as_str()).collect::<Vec<_>>().join("\n"));
}

/// What the numbers cannot tell by themselves: hands in another order are refused; ends that are paid otherwise are said; and a file solved by HRC's rules
/// is read by them in a program that runs by its own, and saved again as what it is.
#[test]
fn a_file_says_what_does_not_fit_and_decides_its_rules() {
    use theta_preflop::compat::{mode, set, Compat};
    std::env::set_var("THETA_CACHE", "off");
    let _whole = ONE.lock().unwrap_or_else(|e| e.into_inner());
    use_others(false);
    let d = theta_runtime::tempdir::TempDir::new("does-not-fit");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let (file, other) = (at("spot.theta"), at("other.theta"));
    let before = mode();
    set(Compat::Hrc);
    let spot = json!({"board": "Kh9h5d2d", "pot": 100, "stack": 200, "oop_range": "QQ+,AKs,A5s", "ip_range": "QQ+,AKs", "bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}, "max_iterations": 10, "accuracy": 0,
        "threads": 1, "device": "cpu", "equity": {"model": "fgs", "payouts": [50, 30, 20]}, "table": {"table_stacks": [400, 200, 900], "seats": [1, 2]}, "big_blind": 20, "ante": 0, "save": file});
    call("postflop_solve", &spot).unwrap();
    let read = |f: &str| call("postflop_load", &json!({"file": f, "handle": "z", "device": "cpu"}));
    // (A file of today says by its fingerprint that a word of its list is another. The fingerprint of the changed list: as a Theta that pays otherwise.)
    let mended = |f: &str| {
        let [first, second] = both(f, &read);
        assert!(first.unwrap_err().contains("its fingerprint is"), "{f}");
        second
    };
    let numbers = |v: &Value| json!([v["game_value"], v["exploitability"], v["root"]]);
    let theirs = read(&file).unwrap();
    set(Compat::Fixed);
    let ours = read(&file).unwrap();
    assert_eq!(numbers(&ours), numbers(&theirs));
    assert!(ours["file_info"].get("notes").is_none_or(|n| n.as_array().is_none_or(Vec::is_empty)), "{}", ours["file_info"]);
    call("postflop_save", &json!({"handle": "z", "save": at("again.theta")})).unwrap();
    // Solved on, too, while the program runs by the other rules, beside a spot of its own: the rules are the spot's.
    let mut own = spot.clone();
    (own["handle"], own["save"]) = (json!("own"), Value::Null);
    let on = |own_too: bool| {
        read(&file).unwrap();
        let solve_on = |h: &str| call("postflop_resolve", &json!({"handle": h, "max_iterations": 10, "accuracy": 0})).unwrap();
        std::thread::scope(|s| {
            let beside = own_too.then(|| s.spawn(|| call("postflop_solve", &own).unwrap()));
            solve_on("z");
            beside.map(|b| numbers(&b.join().unwrap()))
        })
    };
    let node = || call("postflop_node", &json!({"handle": "z", "line": ""})).unwrap();
    let alone = call("postflop_solve", &own).unwrap();
    assert_eq!(on(true), Some(numbers(&alone)));
    let here = node();
    set(Compat::Hrc);
    on(false);
    assert_eq!(node(), here);
    set(Compat::Fixed);
    with_inputs(&file, &other, |v| v["rules"] = json!("fixed"));
    assert_ne!(numbers(&mended(&other).unwrap()), numbers(&theirs), "the rules make no difference here");
    with_meta(&at("again.theta"), &other, |m| assert_eq!((&m["settings"]["inputs"]["rules"], &m["game"]["mode"]), (&json!("hrc"), &json!("hrc"))));
    set(before);
    with_meta(&file, &other, |m| {
        let hands = m["layout"]["hands"][0].as_str().unwrap().split(' ').rev().collect::<Vec<_>>().join(" ");
        m["layout"]["hands"][0] = json!(hands);
    });
    assert!(read(&other).unwrap_err().contains("in another order"));
    with_inputs(&file, &other, |v| v["payoffs"]["model"]["payouts"] = json!([70, 20, 10]));
    let said = mended(&other).unwrap()["file_info"]["notes"].to_string();
    assert!(said.contains("pays the ends otherwise") && !said.contains("reads other values"), "{said}");
    // A place that is lost, too, in a file of strategies, whose results are not measured against the file's.
    call("postflop_load", &json!({"file": file, "handle": "z", "device": "cpu"})).unwrap();
    call("postflop_save", &json!({"handle": "z", "save": at("small.theta"), "precision": "strategy16"})).unwrap();
    assert!(!read(&at("small.theta")).unwrap()["file_info"].to_string().contains("otherwise"));
    with_inputs(&at("small.theta"), &other, |v| v["payoffs"]["model"]["payouts"] = json!([50, 30]));
    let said = mended(&other).unwrap()["file_info"]["notes"].to_string();
    assert!(said.contains("pays the ends otherwise"), "{said}");
    with_meta(&file, &other, |m| drop(m["settings"].as_object_mut().unwrap().remove("pot_worth")));
    assert!(read(&other).unwrap_err().contains("pot_worth"));
    with_inputs(&file, &other, |v| (v["version"], v["of_later"]) = (json!(2), json!(1)));
    let said = read(&other).unwrap_err();
    assert!(said.contains("update Theta") && !said.contains("of_later"), "{said}");
    with_inputs(&file, &other, |v| v["rake"] = json!({"fraction": 0.1, "cap": null, "on_folds": true}));
    assert!(read(&other).unwrap_err().contains("fingerprint"));
}
