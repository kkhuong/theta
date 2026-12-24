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
        "board": "Kh7d2c5s9h", "pot": 550, "stack": 1800,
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
