//! A player all-in before the board (`stack` 0) and what each put in (`invested`): who can win which pot, through the operation and its files. The pots
//! themselves: `theta_postflop::multiway::payoff`'s own tests. Until 2026-12-29 such a player won the others' side pot too.

use serde_json::{json, Value};

fn solve(v: &Value) -> Result<Value, String> {
    theta_api::call("postflop_solve_multiway", v).map(|o| o.json)
}

/// A river nobody can bet on, `players` as (stack, invested, hand), with `more` over it. Kc Qd 7h 4s 2c: KK beats QQ beats 77 beats AA beats JJ.
fn river(pot: f64, players: &[(f64, f64, &str)], more: Value) -> Value {
    let players: Vec<Value> = players.iter().enumerate().map(|(i, (stack, put, hand))| json!({"name": (b"ABCD"[i] as char).to_string(), "stack": stack, "invested": put, "range": hand})).collect();
    let mut v = json!({"board": "Kc Qd 7h 4s 2c", "pot": pot, "ante": 0, "players": players, "bets": {"bet": [], "raise": [], "allin": false}, "iterations": 10, "threads": 1, "device": "cpu"});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn evs(o: &Value) -> Vec<f64> {
    o["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).collect()
}

fn near(got: &[f64], want: &[f64], what: &str) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 2e-4), "{what}: {got:?}, not {want:?}");
}

/// With either evaluator.
fn pays(v: &Value, want: &[f64], what: &str) {
    for evaluator in ["fast", "brute"] {
        let mut v = v.clone();
        v["evaluator"] = json!(evaluator);
        near(&evs(&solve(&v).unwrap_or_else(|e| panic!("{what}: {e}"))), want, &format!("{what}, {evaluator}"));
    }
}

const SHORT: [(f64, f64, &str); 3] = [(50.0, 12.0, "QsQh"), (0.0, 6.0, "KsKh"), (50.0, 12.0, "JsJh")];

#[test]
fn a_short_player_wins_the_main_pot_only() {
    pays(&river(30.0, &SHORT, json!({})), &[12.0, 18.0, 0.0], "one short player");
    // Two of them, and 5 chips of players who folded: 4 x 4 + 5 = 21, 6 x 3 = 18, 5 x 2 = 10.
    let two = [(0.0, 4.0, "KsKh"), (0.0, 10.0, "QsQh"), (50.0, 15.0, "7s7c"), (90.0, 15.0, "JsJh")];
    pays(&river(49.0, &two, json!({})), &[21.0, 18.0, 10.0, 0.0], "two short players");
    // The big blind's ante, 2 above what anybody else put in: the main pot's, 6 x 3 + 2.
    let ante = [(50.0, 12.0, "QsQh"), (0.0, 6.0, "KsKh"), (50.0, 14.0, "JsJh")];
    pays(&river(32.0, &ante, json!({})), &[12.0, 20.0, 0.0], "an ante");
    // Each pot is raked: 1.8 and 1.2; with a cap of 2 the main pot leaves 0.2.
    pays(&river(30.0, &SHORT, json!({"rake": {"fraction": 0.1}})), &[10.8, 16.2, 0.0], "a rake");
    pays(&river(30.0, &SHORT, json!({"rake": {"fraction": 0.1, "cap": 2}})), &[11.8, 16.2, 0.0], "a capped rake");
    // Nobody all-in: whatever invested says, one pot.
    let deep = [(50.0, 12.0, "QsQh"), (1.0, 6.0, "KsKh"), (50.0, 12.0, "JsJh")];
    pays(&river(30.0, &deep, json!({})), &[0.0, 30.0, 0.0], "nobody all-in");
}

/// A bets 15 into 30. C folds: the side pot of 12 is A's at once, and B still has the main pot. C calls: 12 and C's 15 are A's.
#[test]
fn a_fold_leaves_the_side_pot_to_the_one_who_bet() {
    let bets = |c: &str| json!({"bets": {"bet": [50], "raise": [], "allin": false}, "cap": 1, "locks": [{"line": "", "player": "A", "strategy": {"b15": "QsQh"}}, {"line": "b15", "player": "C", "strategy": {c: "JsJh"}}]});
    pays(&river(30.0, &SHORT, bets("f")), &[12.0, 18.0, 0.0], "C folds");
    pays(&river(30.0, &SHORT, bets("c")), &[27.0, 18.0, -15.0], "C calls");
    // The best hand folds the side pot away: C has KK, A 77, B QQ.
    let bluffed = [(50.0, 12.0, "7s7c"), (0.0, 6.0, "QsQh"), (50.0, 12.0, "KsKh")];
    let fold = json!({"bets": {"bet": [50], "raise": [], "allin": false}, "cap": 1, "locks": [{"line": "", "player": "A", "strategy": {"b15": "7s7c"}}, {"line": "b15", "player": "C", "strategy": {"f": "KsKh"}}]});
    pays(&river(30.0, &bluffed, fold), &[12.0, 18.0, 0.0], "a bluff");
}

/// Prizes 50, 30, 20. B wins the main pot: stacks 62, 18, 50 of 130, Malmuth-Harville by hand:
/// A: 50 x 62/130 + 30 x (18/130 x 62/112 + 50/130 x 62/80) + 20 x the rest = 23.84615 + 11.24176 + 2.96703.
/// Then with B the worst hand: B is third, A and C have 80 and 50. And a bounty of 7 on each: to A, who wins the pot with B's last chips.
#[test]
fn prizes_go_by_the_stacks_after_every_pot() {
    let icm = |more: Value| {
        let mut e = json!({"model": "icm", "payouts": [50, 30, 20]});
        e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"equity": e})
    };
    pays(&river(30.0, &SHORT, icm(json!({}))), &[38.05495, 26.28167, 35.66339], "ICM");
    let last = [(50.0, 12.0, "KsKh"), (0.0, 6.0, "JsJh"), (50.0, 12.0, "QsQh")];
    let (first, second) = (30.0 + 20.0 * 80.0 / 130.0, 30.0 + 20.0 * 50.0 / 130.0);
    pays(&river(30.0, &last, icm(json!({}))), &[first, 20.0, second], "B is out");
    let kept = evs(&solve(&river(30.0, &last, icm(json!({"bounty": {"type": "knockout", "amount": 0}})))).unwrap());
    let paid = evs(&solve(&river(30.0, &last, icm(json!({"bounty": {"type": "knockout", "amount": 7}})))).unwrap());
    // (7 for B, and of the two bounties still alive the share of the chips.)
    near(&[paid[0] - kept[0], paid[1] - kept[1], paid[2] - kept[2]], &[7.0 + 14.0 * 80.0 / 130.0, 0.0, 14.0 * 50.0 / 130.0], "the bounty");
}

/// Not said: equal shares, and what that decides; said for some: refused, where it counts.
#[test]
fn what_nobody_said_is_said() {
    let mut v = river(30.0, &SHORT, json!({}));
    (0..3).for_each(|p| drop(v["players"][p].as_object_mut().unwrap().remove("invested")));
    let o = solve(&v).unwrap();
    near(&evs(&o), &[0.0, 30.0, 0.0], "equal shares");
    assert_eq!(o["warnings"][0]["code"], "invested_not_given");
    assert!(o["warnings"][0]["message"].as_str().unwrap().contains("who can win which pot"), "{}", o["warnings"]);
    v["players"][1]["invested"] = json!(6);
    assert!(solve(&v).unwrap_err().contains("not for others"));
    let much = [(50.0, 12.0, "QsQh"), (0.0, 6.0, "KsKh"), (50.0, 12.0, "JsJh")];
    assert!(solve(&river(20.0, &much, json!({}))).unwrap_err().contains("more before the board"));
}

/// A file carries it: read, solved on and saved again it is the same spot, in chips and under prizes. A file of before is refused in plain words, but
/// where everybody put in the same.
#[test]
fn a_file_says_who_can_win_which_pot() {
    let d = theta_runtime::tempdir::TempDir::new("side-pots");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let load = |f: &str, more: u32| theta_api::call("postflop_load_multiway", &json!({"file": f, "iterations": more, "target_exploitability": 0, "threads": 1, "device": "cpu", "save": at("on.theta")})).map(|o| o.json);
    let wide = |put: [f64; 3]| [(50.0, put[0], "QQ,AKs,JTs"), (0.0, put[1], "KK,AQs,77"), (50.0, put[2], "JJ,KQs,A5s")];
    let without = |file: &str, out: &str| {
        let changed = theta_runtime::stored::mangled::meta(&std::fs::read(file).unwrap(), |m| drop(m["settings"]["inputs"].as_object_mut().unwrap().remove("invested")));
        std::fs::write(out, changed).unwrap();
    };
    for (what, more) in [("chips", json!({})), ("prizes", json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}}))] {
        let betting = |put, iterations: u32, save: &str| {
            let mut v = river(30.0, &wide(put), more.clone());
            v.as_object_mut().unwrap().extend(json!({"bets": {"bet": [50], "raise": [100], "allin": true}, "iterations": iterations, "target_exploitability": 0, "save": save, "compress": false}).as_object().unwrap().clone());
            solve(&v).unwrap()
        };
        let (short, long) = (at("short.theta"), at("long.theta"));
        let (half, whole) = (betting([12.0, 6.0, 12.0], 20, &short), betting([12.0, 6.0, 12.0], 40, &long));
        let one_pot = betting([10.0, 10.0, 10.0], 20, &at("one.theta"));
        assert_ne!(evs(&half), evs(&one_pot), "{what}: the side pot makes no difference here");
        near(&evs(&load(&short, 0).unwrap()), &evs(&half), what);
        near(&evs(&load(&short, 20).unwrap()), &evs(&whole), what);
        near(&evs(&load(&at("on.theta"), 0).unwrap()), &evs(&whole), what);
        without(&short, &at("old.theta"));
        let e = load(&at("old.theta"), 0).unwrap_err();
        assert!(e.contains("invested") && e.contains("side pot") && e.contains("solve the spot again"), "{what}: {e}");
    }
}
