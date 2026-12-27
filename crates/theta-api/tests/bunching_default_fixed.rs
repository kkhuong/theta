//! Bunching where a solve knows who folded, without being asked (the owner's default, 2026-12-24), in the mode of the
//! built programs (`Compat::Fixed`; cargo test's own default is HRC mode, which keeps it off). One process, one mode.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};

fn call(op: &str, args: Value) -> Value {
    compat::set(Compat::Fixed);
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn river() -> Value {
    json!({
        "board": "Kh7d2c5s9h", "pot": 550, "ante": 0, "stack": 1800,
        "oop_range": "99-22,A9s-A2s,K9s-K2s,QTs+,JTs,T9s,98s,87s,A9o-A2o,K9o-K7o,QJo", "ip_range": "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,A8o+,KTo+,QTo+,JTo",
        "bets": {"river": {"bet": "75", "raise": "a"}}, "threads": 2, "accuracy": 0.5, "max_iterations": 1000,
    })
}

/// A saved GTO Wizard tree (kk/1) of four seats: CO folds, BTN raises to 2, SB folds, BB calls; the top `share` of the
/// classes (in theta's order) plays on, the rest folds.
fn small_tree() -> tempfile_like::File {
    let order: Vec<String> = (0..169).map(theta_library::gtow::class).collect();
    let node = |line: &str, actor: &str, on: &str, share: usize| {
        let on_row: Vec<f64> = (0..169).map(|k| if k < share { 100.0 } else { 0.0 }).collect();
        let off: Vec<f64> = on_row.iter().map(|x| 100.0 - x).collect();
        json!({"line": line, "actor": actor, "actions": [{"code": "F", "name": "Fold"}, {"code": on, "name": on}], "f": [off, on_row]})
    };
    let tree = json!({"meta": {"order": order}, "nodes": {
        "CO open": node("", "CO", "R2", 50), "BTN open": node("F", "BTN", "R2", 80),
        "SB vs BTN": node("F-R2", "SB", "C", 40), "BB vs BTN": node("F-R2-F", "BB", "C", 100),
    }});
    tempfile_like::File::new("small_tree.json", &tree.to_string())
}

/// A file in the system's temporary folder, removed when dropped.
mod tempfile_like {
    pub struct File {
        _dir: theta_runtime::tempdir::TempDir,
        pub path: String,
    }
    impl File {
        pub fn new(name: &str, text: &str) -> File {
            let dir = theta_runtime::tempdir::TempDir::new("bunching");
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            File { path: path.to_string_lossy().into_owned(), _dir: dir }
        }
    }
}

/// Both ranges from one saved tree at the line that closes the betting: the line's folds are modelled without being
/// asked for. Any other way of giving the two ranges says nothing of who folded, and none is assumed.
#[test]
fn the_ranges_line_says_who_folded() {
    let file = small_tree();
    let at = |line: &str, actor: &str| json!({"gtow": {"file": file.path, "line": line, "actor": actor}});
    let solve = |oop: Value, ip: Value, b: Option<Value>| {
        let mut a = river();
        if let Some(b) = b {
            a["bunching"] = b;
        }
        (a["oop_range"], a["ip_range"]) = (oop, ip);
        call("postflop_solve", a)
    };
    let line = "F-R2-F-C";
    let auto = solve(at(line, "BB"), at(line, "BTN"), None);
    let used = &auto["run"]["bunching"];
    assert_eq!((used["method"].as_str(), used["folded"].clone(), used["line"].as_str()), (Some("marginal"), json!(["CO", "SB"]), Some(line)), "{used}");
    let given = solve(at(line, "BB"), at(line, "BTN"), Some(json!({"from_gtow": {"file": file.path, "line": line}})));
    assert_eq!(auto["game_value"], given["game_value"]);
    // A method alone keeps the line's folds; without a line it is an error, not a guess.
    let sep = solve(at(line, "BB"), at(line, "BTN"), Some(json!({"method": "separable"})));
    assert_eq!((sep["run"]["bunching"]["method"].as_str(), &sep["run"]["bunching"]["folded"]), (Some("separable"), &used["folded"]));
    let mut typed = river();
    typed["bunching"] = json!({"method": "separable"});
    assert!(theta_api::call("postflop_solve", &typed).unwrap_err().contains("not known"));
    let off = solve(at(line, "BB"), at(line, "BTN"), Some(json!("none")));
    assert_ne!(auto["game_value"], off["game_value"]);
    // Read before the betting ends, at two lines, or one of them typed: not known.
    for (oop, ip) in [(at("F-R2-F", "BB"), at("F-R2-F", "BTN")), (at(line, "BB"), at("F-R2-F", "BTN")), (at(line, "BB"), json!("AA,KK,QQ,AKs"))] {
        assert_eq!(solve(oop, ip, None)["run"]["bunching"]["method"], "none");
    }
}

/// A saved tree without every spot (rare lines are not read): a line it has no spot at is not over by that. The seats that
/// have not acted, or not answered the last raise, are named by nobody's folds; and a line nobody folds on says so.
#[test]
fn a_line_of_a_partial_tree_is_not_taken_for_closed() {
    let file = small_tree();
    let used = |file: &str, line: &str, oop: &str, ip: &str| {
        let at = |actor: &str| json!({"gtow": {"file": file, "line": line, "actor": actor}});
        let mut a = river();
        (a["oop_range"], a["ip_range"]) = (at(oop), at(ip));
        call("postflop_solve", a)["run"]["bunching"].clone()
    };
    // The SB calls: the BB still acts, but the file has no spot there.
    let open = used(&file.path, "F-R2-C", "SB", "BTN");
    assert_eq!(open["method"], "none", "{open}");
    assert!(open["reason"].as_str().unwrap().contains("not known"), "{open}");
    // The BB 3-bets and the opener's answer is missing.
    let text = std::fs::read_to_string(&file.path).unwrap().replace("\"C\"", "\"R8\"");
    let raised = tempfile_like::File::new("raised.json", &text);
    assert_eq!(used(&raised.path, "F-R2-F-R8", "BB", "BTN")["method"], "none");
    // Heads-up: nobody folded, which is known.
    let mut two: Value = serde_json::from_str(&std::fs::read_to_string(&file.path).unwrap()).unwrap();
    let mut nodes = serde_json::Map::new();
    for (name, from, line) in [("SB open", "BTN open", ""), ("BB vs SB", "BB vs BTN", "R2")] {
        let mut n = two["nodes"][from].clone();
        (n["line"], n["actor"]) = (json!(line), json!(&name[..2]));
        nodes.insert(name.into(), n);
    }
    two["nodes"] = Value::Object(nodes);
    let two = tempfile_like::File::new("two.json", &two.to_string());
    assert_eq!(used(&two.path, "R2-C", "BB", "SB"), json!({"method": "none", "reason": "nobody folded before the flop"}));
}

/// Two typed ranges: who folded is not known, no seats are guessed, and the report says so.
#[test]
fn two_typed_ranges_solve_without() {
    let r = call("postflop_solve", river());
    assert_eq!(r["run"]["bunching"]["method"], "none");
    assert!(r["run"]["bunching"]["reason"].as_str().unwrap().contains("not known"), "{}", r["run"]["bunching"]);
}

/// A caller's own default ("by_default": the app's) is on here; HRC mode turns it off (inputs::resolve, below) but never
/// what the user asked for. Not run in HRC mode here (one process, one mode): the argument's resolution alone.
#[test]
fn the_callers_default_is_the_plain_setting() {
    compat::set(Compat::Fixed);
    let b = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
    let mut by_default = b.clone();
    by_default["by_default"] = json!(true);
    let r = |b: Value| theta_study::inputs::resolve("postflop_solve", &json!({"bunching": b})).unwrap()["bunching"].clone();
    assert_eq!(r(by_default), r(b));
}

/// Auto sizing solves with the folded players' cards too, and says so.
#[test]
fn auto_sizing_takes_bunching() {
    let mut spot = river();
    spot["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
    let r = call("postflop_auto_sizing", json!({"spot": spot, "bets": "33,75,a", "raises": "a", "rounds": 1}));
    assert_eq!(r["bunching"]["method"], "marginal", "{}", r["bunching"]);
}

/// My Hands: the hand says who folded. The flops solve with the charts' folds for its seats and depth; "none" turns it off.
#[test]
fn my_hands_models_the_players_who_folded() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/my_hands.txt")).unwrap();
    // The first hand is enough, barely solved: which folds the spot gets, not its answer.
    let first = text[..text.match_indices("PokerStars Hand #").nth(1).unwrap().0].trim_end();
    let args = json!({"text": first, "max_iterations": 3, "accuracy": 50, "threads": 2, "why": false});
    let on = call("my_hands", args.clone());
    let spots = |r: &Value| -> Vec<Value> { r["decisions"].as_array().unwrap().iter().filter(|d| d["street"] != "preflop").map(|d| d["open"]["spot"]["bunching"].clone()).collect() };
    let used = spots(&on);
    assert!(used.iter().any(|b| b["default"] == "8max" && b["players"].is_u64() && b["in_pot"].as_array().unwrap().len() == 2), "{used:?}");
    assert!(on["postflop_bunching"]["marginal"].as_u64().unwrap() > 0, "{}", on["postflop_bunching"]);
    let mut off = args;
    off["bunching"] = json!("none");
    let off = call("my_hands", off);
    assert!(spots(&off).iter().all(|b| b == "none"));
    assert_eq!(off["postflop_bunching"]["marginal"], 0);
}

/// The folded seats and the bunching a spot is solved with, without solving it.
fn resolved(spot: Value) -> Result<Value, String> {
    compat::set(Compat::Fixed);
    theta_study::inputs::resolve("postflop_solve", &spot).map(|s| theta_study::spots::bunching::used_by(&s))
}

/// `seats` with the spot's big blind among them.
fn seated(pot: f64, stack: f64, mut seats: Value) -> Value {
    let mut a = river();
    a["big_blind"] = seats.as_object_mut().and_then(|s| s.shift_remove("big_blind")).unwrap_or_default();
    (a["pot"], a["stack"], a["seats"]) = (json!(pot), json!(stack), seats);
    a
}

/// Typed ranges with `seats`: the charts' folds without being asked for, the same solve as `bunching.default` by hand.
#[test]
fn seats_turn_bunching_on() {
    let typed = seated(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "big_blind": 100}));
    let auto = call("postflop_solve", typed.clone());
    let used = &auto["run"]["bunching"];
    assert_eq!((&used["method"], &used["folded"], &used["depth_bb"]), (&json!("marginal"), &json!(["U8", "U7", "LJ", "HJ", "CO", "SB"]), &json!(20.0)), "{used}");
    let mut by_hand = river();
    by_hand["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20.75});
    assert_eq!(auto["game_value"], call("postflop_solve", by_hand)["game_value"]);
    // Off stays off, and a method alone keeps the seats' folds.
    let with = |b: Value| {
        let mut a = typed.clone();
        a["bunching"] = b;
        resolved(a).unwrap()
    };
    assert_eq!(with(json!("none")), json!({"method": "none", "reason": "off (asked for)"}));
    assert_eq!((&with(json!({"method": "separable"}))["method"], &with(json!({"method": "separable"}))["folded"]), (&json!("separable"), &used["folded"]));
    // Pio's algorithms promise Pio's numbers; HRC mode HRC's (the seats are checked all the same).
    let mut pio = typed.clone();
    pio["algorithm"] = json!("original_pio");
    assert!(resolved(pio).unwrap()["reason"].as_str().unwrap().contains("Pio"));
}

/// A method the caller names beside the seats is the caller's: `marginal` is then not turned into exact on narrow folds. Without
/// one, or with the caller's own `by_default`, it is the program's.
#[test]
fn a_method_named_beside_the_seats_stays() {
    compat::set(Compat::Fixed);
    let with = |b: Value| {
        let mut a = seated(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "big_blind": 100}));
        a["bunching"] = b;
        theta_study::inputs::resolve("postflop_solve", &a).unwrap()["bunching"].clone()
    };
    let own = |b: &Value| b["by_default"] == true;
    for m in ["marginal", "separable", "exact"] {
        let b = with(json!({"method": m}));
        assert!(!own(&b) && b["method"] == m && b["default"] == "8max", "{b}");
    }
    for b in [Value::Null, json!({"counting": {"samples": 100_000}}), json!({"method": "marginal", "by_default": true})] {
        let b = with(b);
        assert!(own(&b) && b["method"] == "marginal" && b["default"] == "8max", "{b}");
    }
}

/// Resolving resolved arguments changes nothing, whatever says who folded (HRC mode: tests/postflop_bunching.rs).
#[test]
fn resolving_twice_changes_nothing() {
    compat::set(Compat::Fixed);
    let file = small_tree();
    let gtow = |line: &str, actor: &str| json!({"gtow": {"file": file.path, "line": line, "actor": actor}});
    let seats = json!({"oop": "BB", "ip": "BTN"});
    let folded = json!({"folded": [{"seat": "HJ", "range": "KK"}, {"seat": "CO", "range": gtow("F", "BTN")}]});
    let charts = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
    let of_line = json!({"from_gtow": {"file": file.path, "line": "F-R2-F-C"}});
    let mut spots = vec![];
    for bunching in [Value::Null, json!("none"), json!({"method": "none"}), json!({"method": "none", "reason": "a reason"}), json!({"method": "marginal"}), json!({"method": "exact"}),
        json!({"counting": "exact"}), folded, charts, of_line, json!("nobody folded")] {
        for seats in [Value::Null, seats.clone(), json!({"oop": "BB", "ip": "SB", "players": 2, "depth_bb": 20}), json!({"oop": "BB", "ip": "CO", "depth_bb": 20, "pot_type": "limped"})] {
            for named in [false, true] {
                let mut a = river();
                a["big_blind"] = json!(100);
                (a["bunching"], a["seats"]) = (bunching.clone(), seats.clone());
                if named {
                    (a["oop_range"], a["ip_range"]) = (gtow("F-R2-F-C", "BB"), gtow("F-R2-F-C", "BTN"));
                }
                spots.push(a);
            }
        }
    }
    let mut on = 0;
    for a in &spots {
        let players = ["SB", "BB", "BTN"].map(|s| json!({"name": s, "stack": 1800, "range": "QQ+,AK"}));
        let mut three = json!({"board": "Kh7d2c5s9h", "pot": 750, "players": players});
        three["bunching"] = a["bunching"].clone();
        if !a["seats"].is_null() {
            three["seats"] = json!({"in_pot": ["SB", "BB", "BTN"], "depth_bb": 20});
        }
        for (op, args) in [("postflop_solve", a.clone()), ("postflop_report", json!({"spot": a})), ("postflop_patterns", json!({"spot": a})), ("postflop_solve_multiway", three)] {
            // (A method alone, with nothing that says who folded, is an error of the solve; it resolves all the same or not at all.)
            let Ok(once) = theta_study::inputs::resolve(op, &args) else { continue };
            assert_eq!(theta_study::inputs::resolve(op, &once).unwrap(), once, "{op}: {args}");
            on += usize::from([&once["bunching"], &once["spot"]["bunching"]].iter().any(|b| b["by_default"] == true));
        }
    }
    assert!(on > 50, "{on} with the default on");
}

/// The folded seats for tables of 2 to 9 players and each kind of pot.
#[test]
fn seats_of_every_table_and_pot() {
    let folded = |pot: f64, stack: f64, mut seats: Value| {
        seats["big_blind"] = json!(100);
        let u = resolved(seated(pot, stack, seats)).unwrap();
        (u["folded"].clone(), u["left_out"].clone(), u["reason"].clone())
    };
    let all = ["U9", "U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
    for n in 3..=9usize {
        let want: Vec<&str> = all[9 - n..].iter().copied().filter(|s| *s != "BTN" && *s != "BB").collect();
        assert_eq!(folded(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "players": n})).0, json!(want), "{n} players");
    }
    assert_eq!(folded(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "players": 2})).2, "nobody folded before the flop");
    // U9 in the pot means nine players.
    assert_eq!(folded(550.0, 1800.0, json!({"oop": "BB", "ip": "U9"})).0.as_array().unwrap().len(), 7);
    // A 3-bet pot by its size: the seats behind the 3-bettor stay random; the same pot named as raised does not.
    assert_eq!(folded(1700.0, 3200.0, json!({"oop": "CO", "ip": "BTN"})), (json!(["U8", "U7", "LJ", "HJ"]), json!(["SB", "BB"]), Value::Null));
    assert_eq!(folded(1700.0, 3200.0, json!({"oop": "CO", "ip": "BTN", "pot_type": "raised"})).0.as_array().unwrap().len(), 6);
    assert_eq!(folded(750.0, 3200.0, json!({"oop": "CO", "ip": "BTN"})).1, Value::Null);
    // Limped: the seats before the limper fold as when folded to, the seats behind it as facing its open.
    let spot = |pot: f64, extra: Value| {
        let mut s = json!({"oop": "BB", "ip": "CO", "big_blind": 100});
        s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        theta_study::inputs::resolve("postflop_solve", &seated(pot, 3900.0, s)).unwrap()["bunching"].clone()
    };
    compat::set(Compat::Fixed);
    assert_eq!(spot(350.0, json!({}))["limped"], true);
    assert!(spot(550.0, json!({})).get("limped").is_none());
    let weights = |b: Value| {
        let built = theta_study::spots::bunching::build(&b, "Kh7d2c", false).unwrap().0;
        built.folded_hands().to_vec()
    };
    let (mut limp, mut open) = (spot(350.0, json!({})), spot(550.0, json!({})));
    for b in [&mut limp, &mut open] {
        b["depth_bb"] = json!(40);
    }
    assert_eq!(weights(limp.clone()), weights(open), "the same folds as behind an open");
    // A limper that folded later is the one the seats behind it faced.
    limp["left_out"] = json!(["LJ"]);
    let seen = |b: &Value, seat: &str| weights(b.clone())[["U8", "U7", "HJ", "BTN", "SB"].iter().position(|s| *s == seat).unwrap()].clone();
    let facing = |raiser: &str, seat: &str| -> usize {
        let (r, _) = theta_postflop::bunching::chart_fold("8max", 40.0, Some(raiser), seat).unwrap();
        r.0.iter().filter(|w| **w > 0.0).count()
    };
    assert_eq!(seen(&limp, "HJ").len(), facing("LJ", "HJ"));
    // Nobody folds the BB to a limp: in such a pot without it, its cards stay random (it was an error, "no 'first BB'").
    assert_eq!(folded(300.0, 1800.0, json!({"oop": "SB", "ip": "BTN", "players": 4})), (json!(["CO"]), json!(["BB"]), Value::Null));
    // A seat with chips in that folded, a dead small blind.
    assert_eq!(folded(2500.0, 3000.0, json!({"oop": "BB", "ip": "BTN", "raiser": "HJ", "left_out": ["HJ"], "players": 6})), (json!(["LJ", "CO", "SB"]), json!(["HJ"]), Value::Null));
    assert_eq!(folded(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "players": 5, "dead_sb": true})).0, json!(["LJ", "HJ", "CO"]));
    // The stacks of the others say how many play.
    let mut icm = seated(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "big_blind": 100}));
    icm["table"] = json!({"other_stacks": [2000, 900]});
    assert_eq!(resolved(icm).unwrap()["folded"], json!(["CO", "SB"]));
    // A seated table with its big blind says who sits where: no `seats` needed. A dead small blind is seen from the button's place.
    let mut seated_table = river();
    seated_table["table"] = json!({"table_stacks": [1500, 2000, 1800, 900, 1200, 1800], "seats": [5, 3]});
    seated_table["big_blind"] = json!(100);
    assert_eq!(resolved(seated_table.clone()).unwrap()["folded"], json!(["LJ", "HJ", "CO", "SB"]));
    seated_table["table"] = json!({"table_stacks": [1500, 2000, 1800, 900, 1800], "seats": [4, 3]});
    assert_eq!(resolved(seated_table.clone()).unwrap()["folded"], json!(["LJ", "HJ", "CO"]));
    seated_table["big_blind"] = Value::Null;
    assert!(resolved(seated_table).unwrap()["reason"].as_str().unwrap().contains("give seats"));
    // Everyone who folded faced a 3-bet: off, with that reason, and still so when the spot comes back.
    let none = theta_study::inputs::resolve("postflop_solve", &seated(1900.0, 3000.0, json!({"oop": "SB", "ip": "BTN", "players": 3, "big_blind": 100}))).unwrap();
    assert!(none["bunching"]["reason"].as_str().unwrap().contains("faced a 3-bet"), "{}", none["bunching"]);
    assert_eq!(theta_study::inputs::resolve("postflop_solve", &none).unwrap()["bunching"], none["bunching"]);
}

/// Seats no table has are errors that say what to give, not a silent solve without.
#[test]
fn seats_that_cannot_be() {
    for (seats, says) in [
        (json!({"oop": "BB", "ip": "BTN"}), "big_blind"),
        (json!({"oop": "BB", "ip": "BB", "big_blind": 100}), "one seat"),
        (json!({"oop": "BB", "ip": "LJ", "players": 4, "big_blind": 100}), "4-handed"),
        (json!({"oop": "BB", "ip": "UTG", "big_blind": 100}), "UTG"),
        (json!({"oop": "BB", "ip": "BTN", "big_blind": 100, "opener": "BTN"}), "opener"),
        (json!({"oop": "BB", "big_blind": 100}), "ip"),
    ] {
        let e = resolved(seated(550.0, 1800.0, seats.clone())).unwrap_err();
        assert!(e.contains(says) && e.starts_with("seats"), "{seats}: {e}");
    }
}

/// Three players: from a line that names all three ranges, and from the seats of typed ones.
#[test]
fn three_players_know_who_folded() {
    let order: Vec<String> = (0..169).map(theta_library::gtow::class).collect();
    let node = |line: &str, actor: &str, on: &str, share: usize| {
        let on_row: Vec<f64> = (0..169).map(|k| if k < share { 100.0 } else { 0.0 }).collect();
        json!({"line": line, "actor": actor, "actions": [{"code": "F", "name": "Fold"}, {"code": on, "name": on}], "f": [on_row.iter().map(|x| 100.0 - x).collect::<Vec<_>>(), on_row]})
    };
    let tree = json!({"meta": {"order": order}, "nodes": {
        "CO open": node("", "CO", "R2", 50), "BTN open": node("F", "BTN", "R2", 80), "SB vs BTN": node("F-R2", "SB", "C", 40), "BB vs BTN SB": node("F-R2-C", "BB", "C", 100),
    }});
    let file = tempfile_like::File::new("three.json", &tree.to_string());
    let args = |range: &dyn Fn(&str) -> Value| json!({"board": "Kh7d2c5s9h", "pot": 700, "ante": 0, "bets": {"bet": [75], "allin": true}, "iterations": 5, "threads": 2,
        "players": (["SB", "BB", "BTN"].map(|s| json!({"name": s, "stack": 1800, "range": range(s)})))});
    let from_line = |line: &str| args(&|s| json!({"gtow": {"file": file.path, "line": line, "actor": s}}));
    let on = call("postflop_solve_multiway", from_line("F-R2-C-C"));
    assert_eq!((&on["bunching"]["method"], &on["bunching"]["folded"]), (&json!("marginal"), &json!(["CO"])), "{}", on["bunching"]);
    // A line where one of the three still has to act does not say it is over.
    let open = call("postflop_solve_multiway", from_line("F-R2-C"));
    assert!(open["bunching"]["reason"].as_str().unwrap().contains("not known"), "{}", open["bunching"]);
    let mut typed = args(&|_| json!("22+,A2s+,K9s+,QTs+,ATo+"));
    assert!(call("postflop_solve_multiway", typed.clone())["bunching"]["reason"].as_str().unwrap().contains("seats"));
    typed["seats"] = json!({"in_pot": ["SB", "BB", "BTN"], "players": 6});
    typed["big_blind"] = json!(100);
    assert_eq!(call("postflop_solve_multiway", typed.clone())["bunching"]["folded"], json!(["LJ", "HJ", "CO"]));
    typed["bunching"] = json!("none");
    assert_eq!(call("postflop_solve_multiway", typed)["bunching"]["reason"], "off (asked for)");
}

/// Saved and opened again: the seats' folds, the user's off and a reason of the spot's own all come back.
#[test]
fn a_save_keeps_what_was_used() {
    let dir = theta_runtime::tempdir::TempDir::new("bunching-seats");
    let seats = json!({"oop": "BB", "ip": "BTN", "big_blind": 100});
    for (k, (bunching, want)) in [(Value::Null, "8max"), (json!("none"), "none"), (json!({"method": "none", "reason": "a reason"}), "a reason")].into_iter().enumerate() {
        let file = dir.path().join(format!("s{k}.theta")).to_string_lossy().into_owned();
        let mut a = seated(550.0, 1800.0, seats.clone());
        (a["bunching"], a["save"], a["max_iterations"]) = (bunching, json!(file), json!(5));
        call("postflop_solve", a);
        let back = call("postflop_load", json!({"file": file}))["spot"].clone();
        assert_eq!((&back["seats"], &back["big_blind"], &back["small_blind"]), (&json!({"oop": "BB", "ip": "BTN"}), &json!(100.0), &json!(50.0)));
        let got = &back["bunching"];
        assert!(got == want || got["default"] == want || got["reason"] == want, "{got} for {want}");
        assert_eq!(resolved(back.clone()).unwrap()["method"], if want == "8max" { "marginal" } else { "none" });
    }
}

/// Every operation that solves a `spot` follows its seats and says what it did, in the answer and in the text.
#[test]
fn every_operation_on_a_spot_follows_the_seats() {
    compat::set(Compat::Fixed);
    let spot = |seats: bool| {
        let mut s = json!({"pot": 550, "ante": 0, "stack": 600, "oop_range": "AA,KQs,98s,76s,A5s", "ip_range": "QQ,AK,T9s,65s", "accuracy": 0, "max_iterations": 3, "settle": false, "threads": 2,
            "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}}});
        if seats {
            s["seats"] = json!({"oop": "BB", "ip": "CO", "players": 6});
            s["big_blind"] = json!(100);
        }
        s
    };
    for seats in [true, false] {
        let flops = json!(["Kh7d2c"]);
        let mut river = spot(seats);
        (river["board"], river["bets"]) = (json!("Kh7d2c5s9h"), json!({}));
        for k in ["accuracy", "max_iterations", "settle"] {
            river.as_object_mut().unwrap().remove(k);
        }
        for (op, args) in [
            ("postflop_report", json!({"spot": spot(seats), "flops": flops})),
            ("postflop_patterns", json!({"spot": spot(seats), "flops": flops})),
            ("postflop_best_size", json!({"spot": spot(seats), "flops": flops, "sizes": [33, 75]})),
            ("postflop_auto_sizing", json!({"spot": river, "bets": "75,a", "raises": "a", "rounds": 1, "max_iterations": 20})),
        ] {
            let out = theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}"));
            let b = &out.json["bunching"];
            if seats {
                assert_eq!((&b["method"], &b["folded"]), (&json!("marginal"), &json!(["LJ", "HJ", "BTN", "SB"])), "{op}: {b}");
            } else {
                assert!(b["reason"].as_str().is_some_and(|r| r.contains("give seats")), "{op}: {b}");
            }
            if op != "postflop_auto_sizing" {
                assert!(out.text.contains(if seats { "bunching: marginal, folded LJ HJ BTN SB" } else { "bunching: none" }), "{op}: {}", out.text);
            }
        }
    }
}

/// Typed folds that hold cards both players need: every operation over flops names the flops it is unsure of, and quiet ones are not named.
#[test]
fn every_operation_over_flops_names_the_doubtful_ones() {
    compat::set(Compat::Fixed);
    let spot = json!({"pot": 550, "ante": 0, "stack": 600, "oop_range": "AK,88,76s", "ip_range": "KQ,66,A5s", "accuracy": 0, "max_iterations": 3, "settle": false, "threads": 2,
        "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}}, "bunching": {"folded": [{"seat": "HJ", "range": "KK"}]}});
    let flops = json!(["Kh7d2c", "Jh7d2c"]);
    for (op, more) in [("postflop_report", json!({})), ("postflop_patterns", json!({})), ("postflop_best_size", json!({"sizes": [33, 75]}))] {
        let mut a = json!({"spot": spot, "flops": flops});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let out = theta_api::call(op, &a).unwrap_or_else(|e| panic!("{op}: {e}"));
        let named = out.json["narrow_fold_flops"].as_array().unwrap_or_else(|| panic!("{op}: {}", out.json));
        assert!(named.iter().any(|f| f.as_str().unwrap().starts_with('K')), "{op}: {named:?}");
        assert!(out.text.contains("bunching unsure"), "{op}: {}", out.text);
    }
}

/// The re-solve that follows a nodelock goes on in the same game: the value stays the one with bunching.
#[test]
fn a_resolve_keeps_the_folds() {
    let solve = |b: Value| {
        let mut a = seated(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "big_blind": 100}));
        (a["bunching"], a["accuracy"], a["hands"]) = (b, json!(0.02), json!(false));
        call("postflop_solve", a)
    };
    let ev = |r: &Value| r["game_value"]["oop"].as_f64().unwrap();
    let (on, off) = (solve(Value::Null), solve(json!("none")));
    assert!((ev(&on) - ev(&off)).abs() > 2.0, "{} {}", ev(&on), ev(&off));
    let again = call("postflop_resolve", json!({"handle": on["handle"], "max_iterations": 200, "accuracy": 0.02}))["results"].clone();
    assert!((ev(&again) - ev(&on)).abs() < 0.3, "{} after the re-solve, {} before, {} without bunching", ev(&again), ev(&on), ev(&off));
}

/// The app sends the seats beside a pack's or a file's own folds: the same solve, the same cache entry; other folds another.
#[test]
fn seats_beside_the_folds_are_the_same_cached_solve() {
    compat::set(Compat::Fixed);
    let print = |b: Value, seats: Value| {
        let mut a = river();
        (a["bunching"], a["seats"]) = (b, seats);
        call("spot_fingerprint", json!({"operation": "postflop_solve", "args": a}))["fingerprint"].clone()
    };
    let seats = json!({"oop": "BB", "ip": "BTN", "depth_bb": 20});
    let charts = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
    let pack = print(charts.clone(), Value::Null);
    assert_eq!(print(charts, seats.clone()), pack);
    assert_eq!(print(Value::Null, seats.clone()), pack);
    assert_ne!(print(json!("none"), seats), pack);
    assert_ne!(print(Value::Null, json!({"oop": "BB", "ip": "CO", "depth_bb": 20})), pack);
}

/// Folds that hold cards both players need (theta-clear-errors' review: OOP's EV 78.3 shown for 67.8): the answer warns, 2-way and 3-way, chips
/// and payouts, and exact is right. Folds from the charts are quiet.
#[test]
fn narrow_folds_are_warned_of() {
    let warned = |r: &Value, b: &Value| {
        let w = b["warning"].as_str().unwrap_or_else(|| panic!("no warning: {b}"));
        assert!(w.contains("can be off by about 11 % of the pot") && b["exploitability"].is_string(), "{w}");
        assert!(r.get("warnings").is_none_or(|l| l.as_array().unwrap().iter().any(|x| x == w)), "{r}");
    };
    let spot = |method: &str| json!({"board": "Kh7d2c5s9h", "pot": 100, "ante": 0, "stack": 150, "oop_range": "AK,88", "ip_range": "KQ,66", "bets": {"river": {"bet": "75", "raise": "a"}},
        "bunching": {"folded": [{"seat": "HJ", "range": "KK"}], "method": method}, "accuracy": 0.05, "threads": 2});
    let cheap = theta_api::call("postflop_solve", &{ compat::set(Compat::Fixed); spot("marginal") }).unwrap();
    warned(&cheap.json, &cheap.json["run"]["bunching"]);
    assert!(cheap.text.contains("The players who folded often held cards both of you need"), "{}", cheap.text);
    let exact = call("postflop_solve", spot("exact"));
    // Without a word on the method Theta takes exact by itself on rivers and turns and says why; on a flop it warns.
    let unsaid = |board: &str| {
        let mut a = spot("");
        a["bunching"].as_object_mut().unwrap().remove("method");
        (a["board"], a["bets"]) = (json!(board), json!({"flop": {"bet": "a"}, "turn": {"bet": "a"}, "river": {"bet": "75", "raise": "a"}}));
        a
    };
    let own = theta_api::call("postflop_solve", &unsaid("Kh7d2c5s9h")).unwrap();
    assert_eq!((&own.json["run"]["bunching"]["method"], &own.json["game_value"]), (&json!("exact"), &exact["game_value"]));
    assert!(own.json["run"]["bunching"]["why_exact"].as_str().unwrap().contains("exact by itself") && own.text.contains("exact by itself") && own.json.get("warnings").is_none());
    assert_eq!(call("postflop_solve", unsaid("Kh7d2c5s"))["run"]["bunching"]["method"], "exact");
    let flop = call("postflop_solve", unsaid("Kh7d2c"));
    assert_eq!(flop["run"]["bunching"]["method"], "marginal");
    assert!(flop["run"]["bunching"]["warning"].as_str().unwrap().contains("slow from a flop"));
    // The estimate is of the method that will run, with its time.
    let estimate = |b: Value| {
        let mut a = unsaid("Kh7d2c5s9h");
        (a["bunching"], a["estimate_only"]) = (b, json!(true));
        call("postflop_solve", a)["estimate"].clone()
    };
    let of = |m: Option<&str>| {
        let mut b = unsaid("Kh7d2c5s9h")["bunching"].clone();
        if let Some(m) = m {
            b["method"] = json!(m);
        }
        estimate(b)
    };
    let (unsaid_e, exact_e, cheap_e, off_e) = (of(None), of(Some("exact")), of(Some("marginal")), estimate(json!("none")));
    assert_eq!(unsaid_e["bunching"]["method"], "exact");
    assert!(unsaid_e["bunching"]["why_exact"].is_string() && exact_e["bunching"].get("why_exact").is_none());
    let per = |e: &Value| e["seconds_per_iteration"].as_f64().unwrap() / off_e["seconds_per_iteration"].as_f64().unwrap();
    for e in [&unsaid_e, &exact_e, &cheap_e] {
        assert!((per(e) / e["bunching"]["time_factor"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{e}");
        assert!(e["memory_bytes"].as_u64().unwrap() >= e["bunching"]["tables_bytes_peak"].as_u64().unwrap(), "{e}");
    }
    // The seconds the folded cards take to count are in the estimate (six folds, a river: 0.006 s was said for some 6).
    let seated_e = |method: &str| {
        let mut a = seated(550.0, 1800.0, json!({"oop": "BB", "ip": "BTN", "big_blind": 100}));
        (a["bunching"], a["estimate_only"]) = (json!({"method": method}), json!(true));
        call("postflop_solve", a)["estimate"].clone()
    };
    for m in ["marginal", "exact"] {
        let e = seated_e(m);
        let s = |v: &Value| v.as_f64().unwrap();
        let counting = s(&e["bunching"]["tables_seconds"]);
        assert!(counting > 0.0 && (s(&e["est_seconds"]) - counting - s(&e["seconds_per_iteration"]) * s(&e["est_iterations"])).abs() < 1e-9, "{m}: {e}");
        assert!(s(&e["est_seconds_range"][0]) < s(&e["est_seconds"]) && s(&e["est_seconds_range"][1]) > counting, "{m}: {e}");
    }
    // AK against KQ with KK folded, alone: no deal of the spot can come.
    for board in ["Kh7d2c5s9h", "Kh7d2c5s", "Kh7d2c"] {
        for m in ["marginal", "separable", "exact"] {
            let mut a = unsaid(board);
            (a["oop_range"], a["ip_range"], a["bunching"]["method"]) = (json!("AK"), json!("KQ"), json!(m));
            let e = theta_api::call("postflop_solve", &a).map(|_| ()).expect_err("cannot be dealt");
            assert!(e.contains("no pair of live hands can be dealt"), "{board}, {m}: {e}");
        }
    }
    // Opened again and solved again: still Theta's choice, still exact.
    let again = theta_study::inputs::resolve("postflop_solve", &unsaid("Kh7d2c5s9h")).unwrap();
    assert_eq!((&again["bunching"]["by_default"], &again["bunching"]["method"]), (&json!(true), &json!("marginal")));
    assert_eq!(call("postflop_solve", again)["run"]["bunching"]["method"], "exact");
    assert!(exact["run"]["bunching"].get("warning").is_none() && exact.get("warnings").is_none());
    let ev = |r: &Value| r["game_value"]["oop"].as_f64().unwrap();
    assert!((ev(&cheap.json) - ev(&exact)).abs() > 5.0, "{} {}", ev(&cheap.json), ev(&exact));
    let mut icm = spot("marginal");
    (icm["equity"], icm["table"]) = (json!({"model": "icm", "payouts": [50, 30, 20]}), json!({"other_stacks": [200, 90]}));
    let icm = call("postflop_solve", icm);
    warned(&icm, &icm["run"]["bunching"]);
    // The charts, at every depth: quiet.
    for depth in [10, 20, 40, 100] {
        let b = call("postflop_solve", seated(550.0, depth as f64 * 100.0 - 275.0, json!({"oop": "BB", "ip": "BTN", "depth_bb": depth})))["run"]["bunching"].clone();
        assert!(b["misdealt_share"].as_f64().unwrap() > 0.0 && b.get("warning").is_none(), "{depth}bb: {b}");
    }
    let three = |ranges: [&str; 3], b: Value| {
        call("postflop_solve_multiway", json!({"board": "Kh7d2c5s9h", "pot": 750, "ante": 0, "bets": {"bet": [75], "allin": true}, "iterations": 5, "threads": 2, "bunching": b,
            "players": (["SB", "BB", "BTN"].iter().zip(ranges).map(|(s, r)| json!({"name": s, "stack": 1800, "range": r})).collect::<Vec<_>>())}))["bunching"].clone()
    };
    let b = three(["AK,88", "KQ,66", "JJ,TT"], json!({"folded": [{"seat": "CO", "range": "KK"}]}));
    assert!(b["warning"].as_str().unwrap().contains("no exact method") && b.get("note").is_none(), "{b}");
    let b = three(["AK,88", "KQ,66", "JJ,TT"], json!({"folded": [{"seat": "CO", "range": "KK"}], "method": "exact"}));
    assert!(b["method"] == "marginal" && b["note"].as_str().unwrap().contains("asked for exact"), "{b}");
    let wide = "22-JJ,A2s-AJs,K5s+,Q7s+,J8s+,T8s+,97s+,87s,76s,65s,A8o-AQo,KTo+,QTo+,JTo";
    let b = three([wide, wide, "22+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,ATo+,KJo+,QJo"], json!({"default": "8max", "in_pot": ["SB", "BB", "BTN"], "depth_bb": 20}));
    assert!(b["misdealt_share"].as_f64().unwrap() > 0.0 && b.get("warning").is_none(), "{b}");
}

/// A turn on every default at once: the seats' folds, t^4 averages, suit twins read through each other (hearts and diamonds
/// are alike on this board); solved, nodelocked, saved, opened and edited, in chips and under ICM. BB against BTN, 8 players,
/// 20bb deep, pot 5.5bb, chips of a hundredth of the big blind, no ante. Against t^2 and against the tree written out.
#[test]
fn a_default_turn_with_the_seats_folds() {
    let dir = theta_runtime::tempdir::TempDir::new("bunching-turn");
    let f = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("no number: {v}"));
    for icm in [false, true] {
        let spot = |handle: &str, bet: &str, more: Value| {
            // (`players`: under ICM the tournament table's four stacks would name a table of four.)
            let mut a = seated(550.0, 600.0, json!({"oop": "BB", "ip": "BTN", "big_blind": 100, "depth_bb": 20, "players": 8}));
            (a["board"], a["accuracy"], a["max_iterations"]) = (json!("Ks7s2c4c"), json!(0.1), json!(3000));
            (a["oop_range"], a["ip_range"]) = (json!("77-44,A9s-A7s,A5s,K9s-K7s,QJs,JTs,98s,K9o"), json!("TT-77,A7s+,K9s+,QTs+,JTs,AJo+,KJo+"));
            a["bets"] = json!({"turn": {"bet": bet, "raise": "a"}, "river": {"bet": "66,a", "raise": "a"}});
            (a["handle"], a["device"], a["cache"]) = (json!(format!("{handle}-{icm}")), json!("cpu"), json!(false));
            if icm {
                a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
                a["table"] = json!({"stacks": [600, 900], "other_stacks": [500, 1200]});
            }
            for (k, v) in more.as_object().unwrap() {
                a[k] = v.clone();
            }
            a
        };
        let file = dir.path().join(format!("turn-{icm}.theta")).to_string_lossy().into_owned();
        let auto = call("postflop_solve", spot("dt-auto", "66", json!({"save": file})));
        let run = &auto["run"];
        assert_eq!((&run["cfr_variant"], &run["bunching"]["method"], &run["bunching"]["folded"]), (&json!("dcfr-g4"), &json!("marginal"), &json!(["U8", "U7", "LJ", "HJ", "CO", "SB"])), "icm {icm}");
        // Accuracy 0.1 % of the pot (under ICM of what it is worth): two such answers are at most twice that apart.
        let worth = f(&auto["exploitability"]) / f(&auto["exploitability_pct"]).max(1e-12) * 100.0;
        let near = |a: &Value, b: &Value, what: &str| {
            for p in ["oop", "ip"] {
                let gap = (f(&a["game_value"][p]) - f(&b["game_value"][p])).abs();
                assert!(gap <= 0.002 * worth + 1e-9, "icm {icm}, {what}, {p}: {} and {}", a["game_value"], b["game_value"]);
            }
        };
        let squared = call("postflop_solve", spot("dt-squared", "66", json!({"cfr_variant": "dcfr"})));
        let full = call("postflop_solve", spot("dt-full", "66", json!({"isomorphic": false})));
        near(&auto, &squared, "t^2");
        near(&auto, &full, "the tree written out");
        let off = call("postflop_solve", spot("dt-off", "66", json!({"bunching": "none"})));
        assert!((f(&auto["game_value"]["oop"]) - f(&off["game_value"]["oop"])).abs() > 0.002 * worth, "icm {icm}: the folds change nothing here");
        // (Always checking is one game for all three; a frequency between would keep each solve's own choice of hands.)
        let lock = |handle: &str| {
            let r = call("postflop_lock", json!({"handle": format!("{handle}-{icm}"), "line": "", "frequency": {"action": "Check", "frequency": 1.0}, "accuracy": 0.1, "max_iterations": 3000}));
            r["after"].clone()
        };
        let locked = lock("dt-auto");
        near(&locked, &lock("dt-squared"), "nodelocked, t^2");
        near(&locked, &lock("dt-full"), "nodelocked, the tree written out");
        // The save holds the averages before the nodelock, its folds and its weight.
        let back = call("postflop_load", json!({"file": file, "handle": format!("dt-back-{icm}")}));
        for p in ["oop", "ip"] {
            let gap = (f(&back["game_value"][p]) - f(&auto["game_value"][p])).abs();
            assert!(gap <= 1e-6 * worth, "icm {icm}, opened again, {p}: {} and {}", back["game_value"], auto["game_value"]);
        }
        if !icm {
            // Another bet size starts from the solved turn: the same folds, the same marginal weights.
            let warm = call("postflop_solve", spot("dt-squared", "66", json!({})));
            assert!(warm["run"]["head_start"]["refused"].is_string(), "from a nodelocked spot: {}", warm["run"]["head_start"]);
            let edited = call("postflop_solve", spot("dt-squared", "50", json!({})));
            assert!(edited["run"]["head_start"].get("refused").is_none() && edited["run"]["head_start"]["from"].is_string(), "{}", edited["run"]["head_start"]);
            near(&edited, &call("postflop_solve", spot("dt-cold", "50", json!({"cfr_variant": "dcfr"}))), "edited");
        }
    }
}
