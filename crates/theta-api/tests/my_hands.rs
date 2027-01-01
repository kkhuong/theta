//! my_hands (myhands.rs): preflop push/fold grading, 2-way postflop grading through exact flop
//! solves, mistakes, leaks, stats and the replay data.

use serde_json::json;

#[test]
fn reviews_preflop_and_postflop_decisions() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/my_hands.txt")).unwrap();
    // Narrow ranges: every decision's WHY takes minutes with wide ones.
    let r = theta_api::call("my_hands", &json!({"text": text, "max_iterations": 10, "accuracy": 3, "threads": 2, "ranges": {"open_early": 0.08, "open_middle": 0.08, "open_late": 0.08, "open_sb": 0.08, "call_open": 0.08, "defend_bb": 0.08, "limp": 0.08}})).unwrap().json;
    assert_eq!(r["hands"], 3);
    eprintln!("notes {}", r["notes"]);
    let decisions = r["decisions"].as_array().unwrap();
    // Hand 1: the hero (BB) defends, checks, calls the c-bet, checks, bets the river: four postflop decisions.
    let h1: Vec<_> = decisions.iter().filter(|d| d["hand"] == "300000000001").collect();
    assert!(h1.len() >= 3, "{h1:?}");
    assert_eq!(h1[0]["street"], "flop");
    assert_eq!(h1[0]["position"], "OOP");
    assert!(h1.iter().any(|d| d["spot"] == "facing a c-bet"), "{h1:?}");
    // Hand 3: 7 bb on the button, K-J off folded: a push/fold decision (a clear push).
    let h3: Vec<_> = decisions.iter().filter(|d| d["hand"] == "300000000003").collect();
    assert_eq!(h3.len(), 1, "{h3:?}");
    assert_eq!(h3[0]["street"], "preflop");
    assert_eq!(h3[0]["action"], "fold");
    assert!(h3[0]["loss_bb"].as_f64().unwrap() > 0.0);
    // Worst first, leaks, stats, replays, trend.
    let m = r["mistakes"].as_array().unwrap();
    for w in m.windows(2) {
        assert!(w[0]["loss_bb"].as_f64().unwrap_or(0.0) >= w[1]["loss_bb"].as_f64().unwrap_or(0.0));
    }
    assert!(!r["leaks"]["street"].as_array().unwrap().is_empty());
    assert!(r["stats"].as_array().unwrap().iter().any(|s| s["stat"] == "VPIP"));
    assert_eq!(r["replays"].as_array().unwrap().len(), 3);
    assert_eq!(r["trend"].as_array().unwrap().len(), 2);
    // Every postflop decision can be opened in Postflop.
    assert!(h1[0]["open"]["spot"]["board"].as_str().unwrap().len() == 6);
    // ODDS and WHY against every other choice (GTOpen 1.52 / 1.53's ideas).
    let mut faced = 0;
    for d in decisions.iter().filter(|d| d["street"] != "preflop") {
        let ev = |label: &serde_json::Value| d["mix"].as_array().unwrap().iter().find(|m| m["label"] == *label).map(|m| m["ev_bb"].as_f64().unwrap());
        // Each WHY: the parts add up to its gain; its edge is the EV of the hero's action less the other's.
        for w in d["whys"].as_array().into_iter().flatten() {
            let sum: f64 = w["parts"].as_object().unwrap().values().map(|v| v.as_f64().unwrap()).sum();
            assert!((sum - w["gain_bb"].as_f64().unwrap()).abs() < 0.01, "{w}");
            let (mine, other) = (ev(&d["action"]).unwrap(), ev(&w["other"]).unwrap());
            assert!((w["edge_bb"].as_f64().unwrap() - (mine - other)).abs() < 0.002, "{w}");
            let sign = if w["yours"] == "target" { 1.0 } else { -1.0 };
            assert!((sign * w["gain_bb"].as_f64().unwrap() - (mine - other)).abs() < 0.01, "{w} vs {mine} - {other}");
            assert!(w["other"] != d["action"]);
        }
        // A call faced: the sums close, what the call gets less what it needs, times the pot with the call in it,
        // is the call's EV over the fold.
        if let Some(c) = d["odds"]["call"].as_object() {
            faced += 1;
            let (pot, call, odds) = (c["pot"].as_f64().unwrap(), c["call"].as_f64().unwrap(), c["pot_odds"].as_f64().unwrap());
            assert!((odds - call / (pot + call)).abs() < 1e-3, "{d}");
            if let (Some(net), Some(gain)) = (c.get("net").and_then(|x| x.as_f64()), c.get("gain").and_then(|x| x.as_f64())) {
                assert!((net * (pot + call) - gain).abs() < 0.01, "{d}");
                let fold = d["mix"].as_array().unwrap().iter().find(|m| m["label"] == "Fold").unwrap()["ev_bb"].as_f64().unwrap();
                let calls = d["mix"].as_array().unwrap().iter().find(|m| m["label"].as_str().unwrap().starts_with("Call")).unwrap()["ev_bb"].as_f64().unwrap();
                assert!((gain - (calls - fold)).abs() < 0.01, "{d}");
                if let Some(eqr) = c.get("eqr").and_then(|x| x.as_f64()) {
                    let eq = c["equity"].as_f64().unwrap();
                    assert!((eqr * eq - c["got"].as_f64().unwrap()).abs() < 1e-4);
                }
            }
            let mdf = &d["odds"]["mdf"];
            assert!((0.0..=1.0).contains(&mdf["mdf"].as_f64().unwrap()) && (0.0..=1.0 + 1e-6).contains(&mdf["defends"].as_f64().unwrap()), "{d}");
        }
        for b in d["odds"]["bluffs"].as_array().into_iter().flatten() {
            let (risk, pot, needs) = (b["risk"].as_f64().unwrap(), b["pot"].as_f64().unwrap(), b["needs"].as_f64().unwrap());
            assert!((needs - risk / (risk + pot)).abs() < 1e-3, "{b}");
            assert!(b["folds"].is_null() || (0.0..=1.0).contains(&b["folds"].as_f64().unwrap()), "{b}");
        }
    }
    // Hand 1's hero calls the c-bet: that decision has a call's ODDS and a WHY of the call against the fold.
    assert!(faced >= 1, "no ODDS facing a bet: {decisions:?}");
    let call = h1.iter().find(|d| d["spot"] == "facing a c-bet").unwrap();
    assert!(call["whys"].as_array().unwrap().iter().any(|w| w["closes"] == true && w["base"] == "Fold"), "{call}");
}

/// No decision graded: nothing lost is 0, not "-0.00 bb" (the sum of no numbers is -0).
#[test]
fn nothing_graded_loses_nothing() {
    let text = "PokerStars Hand #300000000077: Tournament #3000000001, $10+$1 USD Hold'em No Limit - Level V (75/150) - 2026/03/14 19:05:12 ET
Table '3000000001 1' 9-max Seat #1 is the button
Seat 1: alpha (9000 in chips)
Seat 2: Hero (9000 in chips)
Seat 3: bravo (9000 in chips)
Hero: posts small blind 75
bravo: posts big blind 150
*** HOLE CARDS ***
Dealt to Hero [7h 2d]
alpha: folds
Hero: folds
Uncalled bet (75) returned to bravo
bravo collected 150 from pot
*** SUMMARY ***
Total pot 150 | Rake 0
";
    let r = theta_api::call("my_hands", &json!({"text": text})).unwrap();
    assert_eq!((&r.json["hands"], &r.json["graded"]), (&json!(1), &json!(0)));
    assert!(!r.text.contains("-0.00") && r.json["loss_bb"].as_f64().unwrap().is_sign_positive(), "{}", r.text);
}

/// A decision is graded in the hand's own pot: the bet of 1.9 bb and the 6 bb the hero folded to are the sizes of the solve. (They were followed as 2.83
/// and 7.91 bb, and a call on the river, after which nothing is left to play, was said to bring 114 % of its equity.)
#[test]
fn a_decision_is_graded_at_the_hands_own_sizes() {
    let text = "PokerStars Hand #300000000055: Tournament #4000000001, $10+$1 USD Hold'em No Limit - Level V (100/200) - 2026/12/10 19:05:12 ET
Table '4000000001 1' 6-max Seat #3 is the button
Seat 1: alpha (8000 in chips)
Seat 2: bravo (8000 in chips)
Seat 3: Hero (8000 in chips)
Seat 4: delta (8000 in chips)
Seat 5: echo (8000 in chips)
alpha: posts the ante 20
bravo: posts the ante 20
Hero: posts the ante 20
delta: posts the ante 20
echo: posts the ante 20
delta: posts small blind 100
echo: posts big blind 200
*** HOLE CARDS ***
Dealt to Hero [Kh Qd]
alpha: folds
bravo: folds
Hero: raises 260 to 460
delta: folds
echo: calls 260
*** FLOP *** [Ks 7d 2c]
echo: checks
Hero: bets 380
echo: calls 380
*** TURN *** [Ks 7d 2c] [5h]
echo: checks
Hero: checks
*** RIVER *** [Ks 7d 2c 5h] [3s]
echo: bets 1200
Hero: folds
Uncalled bet (1200) returned to echo
echo collected 1880 from pot
*** SUMMARY ***
Total pot 1880 | Rake 0
Board [Ks 7d 2c 5h 3s]
";
    let ask = json!({"text": text, "max_iterations": 20, "why": false, "ranges": {"open_late": 0.1, "defend_bb": 0.1}});
    let r = theta_api::call("my_hands", &ask).unwrap().json;
    let on = |street: &str| r["decisions"].as_array().unwrap().iter().find(|d| d["street"] == street).unwrap_or_else(|| panic!("no {street}: {}", r["notes"])).clone();
    let (flop, river) = (on("flop"), on("river"));
    assert_eq!((&flop["played"], &flop["action"]), (&json!("Bet 1.9 bb"), &json!("Bet 1.9 bb (34%)")));
    assert!(river["mix"].as_array().unwrap().iter().any(|m| m["label"] == "Call 6 bb"), "{}", river["mix"]);
    assert!(flop["mapped"].is_null() && river["mapped"].is_null(), "{} {}", flop["mapped"], river["mapped"]);
    let realised = river["odds"]["call"]["eqr"].as_f64().unwrap();
    assert!((realised - 1.0).abs() < 0.002, "a call on the river brings {realised} of its equity");
}
