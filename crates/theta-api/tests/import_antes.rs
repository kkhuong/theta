//! Preflop audit 2026-12-21: hand histories in which only the big blind posts the ante (a BB ante, as theta's own
//! hand histories and Theta Play write them) must import as a BB ante, not as an ante from every player.
//!
//! The antes are read from the posts in the fixed mode only (HRC mode keeps what the parser read, and `cargo test`
//! runs in HRC mode: .cargo/config.toml), so every test here sets `Compat::Fixed` first.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};

fn hand(antes: &[&str]) -> String {
    let posts: String = antes.iter().map(|p| format!("{p}: posts the ante 200\n")).collect();
    format!(
        "PokerStars Hand #200000000001: Tournament #3000000001, $100+$5 USD Hold'em No Limit - Level X (100/200) - 2026/12/01 20:00:00 UTC\n\
Table '3000000001 1' 6-max Seat #4 is the button\n\
Seat 1: Ann (2000 in chips)\nSeat 2: Bob (2000 in chips)\nSeat 3: Cid (2000 in chips)\n\
Seat 4: Dee (2000 in chips)\nSeat 5: Eve (2000 in chips)\nSeat 6: Fay (2000 in chips)\n\
{posts}Eve: posts small blind 100\nFay: posts big blind 200\n\
*** HOLE CARDS ***\nDealt to Dee [Kh 8d]\n\
Ann: folds\nBob: folds\nCid: folds\nDee: folds\nEve: raises 1800 to 2000 and is all-in\nFay: folds\n\
Uncalled bet (1800) returned to Eve\nEve collected 600 from pot\n\
*** SUMMARY ***\nTotal pot 600 | Rake 0\n\
Seat 1: Ann folded before Flop (didn't bet)\nSeat 2: Bob folded before Flop (didn't bet)\n\
Seat 3: Cid folded before Flop (didn't bet)\nSeat 4: Dee (button) folded before Flop (didn't bet)\n\
Seat 5: Eve (small blind) collected (600)\nSeat 6: Fay (big blind) folded before Flop\n\n\n"
    )
}

fn nash_args(text: &str) -> Value {
    compat::set(Compat::Fixed);
    let r = theta_api::call("import_hands", &json!({"text": text})).unwrap().json;
    r["hands"][0]["nash"].clone()
}

/// Chips the antes put in: the pot before anybody acts is these and the blinds.
fn antes(a: &Value) -> f64 {
    let ante = a["ante"].as_f64().unwrap();
    match a["ante_type"].as_str().unwrap_or("regular") {
        "regular" => ante * a["stacks"].as_array().unwrap().len() as f64,
        _ => ante,
    }
}

/// How often the button opens all-in in the push/fold solve of the imported arguments.
fn button_push(mut a: Value) -> f64 {
    a["cache"] = json!(false);
    let r = theta_api::call("nash", &a).unwrap().json;
    let nodes = r["nodes"].as_array().unwrap();
    let button = r["seats"].as_array().unwrap().len() as u64 - 3;
    // The button's first decision: everyone before folded.
    let bu = nodes.iter().find(|n| n["player"] == json!(button)).unwrap_or_else(|| panic!("{}", nodes[0]));
    bu["actions"].as_array().unwrap().iter().filter(|x| x["action"] != "F").map(|x| x["frequency"].as_f64().unwrap()).sum()
}

#[test]
fn an_ante_from_everyone_imports_as_one() {
    assert_eq!(antes(&nash_args(&hand(&["Ann", "Bob", "Cid", "Dee", "Eve", "Fay"]))), 1200.0);
}

#[test]
fn a_big_blind_ante_imports_as_one() {
    let a = nash_args(&hand(&["Fay"]));
    eprintln!("imported: {a}");
    let mut right = a.clone();
    right["ante_type"] = json!("bb_blind_first");
    eprintln!("button all-in: imported {:.4}, as a BB ante {:.4}", button_push(a.clone()), button_push(right));
    assert_eq!(antes(&a), 200.0, "the hand history's antes are one post of 200");
}

/// My Hands: the flop pot of a hand with a BB ante. 40bb stacks, BTN opens to 500, the BB calls: 1000 + the small
/// blind's 100 + one ante of 200 = 1300 in the pot; the BB has 8000 - 200 - 500 = 7300 behind.
#[test]
fn my_hands_flop_pot_with_a_big_blind_ante() {
    compat::set(Compat::Fixed);
    let all = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/my_hands.txt")).unwrap();
    let first = all.split("\n\n\n").next().unwrap();
    let text: String = first
        .lines()
        .filter(|l| !l.contains("posts the ante") || l.starts_with("Hero"))
        .map(|l| if l.contains("posts the ante") { "Hero: posts the ante 200\n".to_string() } else { format!("{l}\n") })
        .collect();
    // Narrow ranges: every decision's WHY takes minutes with wide ones.
    let r = theta_api::call("my_hands", &json!({"text": text, "max_iterations": 1, "accuracy": 10, "threads": 2, "ranges": {"open_early": 0.08, "open_middle": 0.08, "open_late": 0.08, "open_sb": 0.08, "call_open": 0.08, "defend_bb": 0.08, "limp": 0.08}})).unwrap().json;
    let spot = &r["decisions"][0]["open"]["spot"];
    eprintln!("pot {}, stack {}", spot["pot"], spot["stack"]);
    assert_eq!((spot["pot"].as_f64(), spot["stack"].as_f64()), (Some(1300.0), Some(7300.0)));
}

/// A tournament before its antes start: the hand has none, says 0 and asks nothing, for every site's reader. (No reader takes a cash hand: HRC's do not.)
#[test]
fn a_hand_without_an_ante_says_none() {
    compat::set(Compat::Fixed);
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../theta-history/tests/data/history/samples");
    let mut sites = std::collections::BTreeSet::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path().to_string_lossy().into_owned();
        // (The damaged ones are for the readers' own tests.)
        if path.contains("damaged") {
            continue;
        }
        let Ok(out) = theta_api::call("import_hands", &json!({"path": path})) else { continue };
        for h in out.json["hands"].as_array().unwrap().iter().filter(|h| h["ante"] == 0.0 && h["nash"].is_object()) {
            assert!(h["nash"]["ante"] == 0.0 && h["nash"].get("ante_type").is_none() && h.get("ante_type").is_none(), "{h}");
            if sites.insert(h["site"].to_string()) {
                theta_api::call("hand_config", &json!({"nash": h["nash"]})).unwrap_or_else(|e| panic!("{path}: {e}"));
            }
        }
    }
    assert!(sites.len() >= 18, "{sites:?}");
}
