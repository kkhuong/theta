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

/// Final stacks of a call's end, `after` put in after the board by player, `hands` by player (the larger the better; 0: folded).
/// (In hundredths of a chip.)
fn end(call: &Value, after: &[f64], hands: &[u32]) -> theta_postflop::multiway::payoff::HandEnd {
    let mut call = call.clone();
    call["parts_of_a_chip"] = json!(100);
    let p = theta_api::postflop::multiway::parse(&call).unwrap_or_else(|e| panic!("{e}: {call}"));
    let units = |x: f64| (x * p.cfg.chip as f64).round() as i64;
    let key = theta_postflop::multiway::tree::EndKey { invested: after.iter().map(|&x| units(x)).collect(), folded: hands.iter().map(|&h| h == 0).collect() };
    let strength: Vec<Option<u32>> = hands.iter().map(|&h| (h > 0).then_some(h)).collect();
    p.payoff.end_state(&key, &strength).0
}

fn stacks(call: &Value, after: &[f64], hands: &[u32]) -> Vec<f64> {
    end(call, after, hands).stacks.iter().map(|&x| x as f64 / 100.0).collect()
}

/// Several short stacks, in big blinds: 0.3, 4 and 9 all-in with a fourth player covering; two of the same size; ties across pots; the shortest best and the middle second.
#[test]
fn short_stacks_by_hand() {
    // 0.3 x 4 = 1.2, 3.7 x 3 = 11.1, 5 x 2 = 10, and a dead 1.5 in the main pot.
    let four = river(23.8, &[(0.0, 0.3, "KsKh"), (0.0, 4.0, "QsQh"), (0.0, 9.0, "7s7c"), (91.0, 9.0, "JsJh")], json!({}));
    for (hands, want) in [([4, 3, 2, 1], [2.7, 11.1, 10.0, 91.0]), ([1, 2, 3, 4], [0.0, 0.0, 0.0, 114.8]), ([4, 1, 3, 2], [2.7, 0.0, 21.1, 91.0]), ([3, 3, 2, 1], [1.35, 12.45, 10.0, 91.0]), ([3, 3, 2, 2], [1.35, 12.45, 5.0, 96.0])] {
        near(&stacks(&four, &[0.0; 4], &hands), &want, "three short stacks");
    }
    // Two equal ones: 4 x 4 = 16, and 5 x 2 = 10 of the others.
    let two = river(26.0, &[(0.0, 4.0, "KsKh"), (0.0, 4.0, "QsQh"), (50.0, 9.0, "7s7c"), (91.0, 9.0, "JsJh")], json!({}));
    near(&stacks(&two, &[0.0; 4], &[3, 3, 1, 2]), &[8.0, 8.0, 50.0, 101.0], "two equal ones");
    // And C all-in on the river for 50: 100 more for D or C.
    near(&stacks(&two, &[0.0, 0.0, 50.0, 50.0], &[4, 3, 2, 1]), &[16.0, 0.0, 110.0, 41.0], "two equal ones and a later all-in");
}

/// A short big blind that starts with 1.5: ante first, 1 is dead and 0.5 plays; blind first, 1 plays and 0.5 is dead. And a button that starts with 0.5, the small
/// blind folded, the ante the big blind's.
#[test]
fn the_big_blinds_ante_is_dead_money() {
    let seated = |kind: &str, table: [f64; 3], players: Value, pot: f64| {
        let mut v = river(pot, &SHORT, json!({"small_blind": 0.5, "big_blind": 1, "ante": 1, "ante_type": kind, "table_stacks": table}));
        v["players"] = players;
        v
    };
    // Button and small blind each put in 3. Main pot 0.5 x 3 + 1, or 1 x 3 + 0.5.
    let short_bb = json!([{"stack": 20, "invested": 3, "range": "QsQh", "seat": 1}, {"stack": 0, "invested": 1.5, "range": "KsKh", "seat": 2}, {"stack": 30, "invested": 3, "range": "JsJh", "seat": 0}]);
    for (kind, main) in [("bb_ante_first", 2.5), ("bb_blind_first", 3.5)] {
        let v = seated(kind, [30.0, 20.0, 0.0], short_bb.clone(), 7.5);
        near(&stacks(&v, &[0.0; 3], &[2, 3, 1]), &[20.0 + 7.5 - main, main, 30.0], kind);
        assert!(solve(&v).unwrap()["warnings"].is_null());
    }
    // The button's 0.5 against the big blind's 1 and the small blind's 0.5, who folded, and the ante: 1.5 + 1. The big blind's other 0.5 is back with the big blind.
    let two = json!([{"stack": 20, "invested": 2, "range": "QsQh", "seat": 2}, {"stack": 0, "invested": 0.5, "range": "KsKh", "seat": 0}]);
    let v = seated("bb_ante_first", [0.0, 40.0, 20.0], two, 3.0);
    near(&stacks(&v, &[0.0; 2], &[1, 2]), &[20.5, 2.5], "the button");
    // Folded blinds of 0.5 and 1 with a cutoff all-in for 0.2: 0.2 of each is the cutoff's, and the ante.
    let mut v = river(21.0 + 0.2 + 1.5 + 1.0 - 1.0, &SHORT, json!({"small_blind": 0.5, "big_blind": 1, "ante": 1, "ante_type": "bb_ante_first", "table_stacks": [30, 0, 30, 40, 50]}));
    v["players"] = json!([{"stack": 30, "invested": 10, "range": "QsQh", "seat": 0}, {"stack": 0, "invested": 0.2, "range": "KsKh", "seat": 1}, {"stack": 30, "invested": 10, "range": "JsJh", "seat": 2}]);
    near(&stacks(&v, &[0.0; 3], &[2, 3, 1])[..3], &[30.0 + 22.7 - 2.0, 2.0, 30.0], "folded blinds");
    // Every player posts 0.2 of ante: who is all-in for 0.1 of it wins 0.1 of each, folded players included.
    let mut v = river(20.1 + 1.5 + 0.4, &SHORT, json!({"small_blind": 0.5, "big_blind": 1, "ante": 0.2, "ante_type": "regular", "table_stacks": [30, 0, 30, 40, 50]}));
    v["players"] = json!([{"stack": 30, "invested": 10, "range": "QsQh", "seat": 0}, {"stack": 0, "invested": 0.1, "range": "KsKh", "seat": 1}, {"stack": 30, "invested": 10, "range": "JsJh", "seat": 2}]);
    near(&stacks(&v, &[0.0; 3], &[2, 3, 1])[..3], &[30.0 + 22.0 - 0.5, 0.5, 30.0], "part of an ante");
}

/// What a call leaves open about the ante is told.
#[test]
fn an_ante_nobody_placed_is_told() {
    let codes = |v: &Value| solve(v).unwrap()["warnings"].as_array().map_or(vec![], |w| w.iter().map(|x| x["code"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    let ante = [(50.0, 12.0, "QsQh"), (0.0, 6.0, "KsKh"), (50.0, 14.0, "JsJh")];
    assert_eq!(codes(&river(32.0, &ante, json!({}))), ["invested_taken_as_ante"]);
    assert_eq!(codes(&river(32.0, &ante, json!({"ante": 2, "ante_type": "bb_ante_first"}))), ["ante_not_placed", "invested_taken_as_ante"]);
    assert!(codes(&river(30.0, &SHORT, json!({}))).is_empty());
}

/// The ends of 24 spots by a calculator written apart from Theta (`reference/pots_check`, side_spots.jsonl: four orders of the hands each, everybody in to the river).
#[test]
fn the_ends_of_spots_counted_apart() {
    let mut ends = 0;
    for line in include_str!("data/side_spots.jsonl").lines() {
        let o: Value = serde_json::from_str(line).unwrap();
        let call = &o["call"];
        let behind: Vec<f64> = call["players"].as_array().unwrap().iter().map(|p| p["stack"].as_f64().unwrap()).collect();
        for e in o["ends"].as_array().unwrap() {
            // The line: x, c, bN (to N on the street), a card.
            let n = behind.len();
            let (mut after, mut street, mut at) = (vec![0.0; n], vec![0.0; n], usize::MAX);
            for token in e["line"].as_str().unwrap().split(['-', '/']) {
                let next = |at: usize, after: &[f64]| (1..=n).map(|k| at.wrapping_add(k) % n).find(|&p| behind[p] > after[p]);
                match token {
                    "" => continue,
                    t if t.len() == 2 && "23456789TJQKA".contains(&t[..1]) => (street, at) = (vec![0.0; n], usize::MAX),
                    t => {
                        let p = if at == usize::MAX { (0..n).find(|&p| behind[p] > after[p]) } else { next(at, &after) }.unwrap();
                        let to = match t.strip_prefix('b') {
                            Some(x) => x.parse().unwrap(),
                            None if t == "c" => street.iter().copied().fold(0.0, f64::max),
                            None => street[p],
                        };
                        let more = (to - street[p]).min(behind[p] - after[p]);
                        (after[p], street[p], at) = (after[p] + more, street[p] + more, p);
                    }
                }
            }
            let hands: Vec<u32> = e["players_ahead"].as_array().unwrap().iter().map(|x| 10 - x.as_u64().unwrap() as u32).collect();
            let want: Vec<f64> = e["final_stacks"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let got = stacks(call, &after, &hands);
            // (An odd hundredth of a split.)
            assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.021), "{} {}: {got:?}, not {want:?}", o["tag"], e["hands"]);
            ends += 1;
        }
    }
    assert_eq!(ends, 96);
}

/// Random hands from the blinds to the river at a table of 3 to 9, up to four of them in at the board with one all-in at least, more all-ins and folds on each street: the
/// call's ends against `theta_preflop::betting::end_state` of the same hand, chip for chip, with who busted whom.
#[test]
fn whole_hands_are_paid_as_the_preflop_engine_pays_them() {
    use theta_preflop::betting::{end_state, AnteType, BettingState, HandSetup};
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut roll = |k: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        ((x >> 20) % k) as usize
    };
    let (mut hands, mut later, mut short_bb) = (0, 0, 0);
    while hands < 10_000 {
        let n = 3 + roll(7);
        // In hundredths of a chip; big blind 100.
        let start: Vec<i64> = (0..n).map(|_| if roll(2) == 0 { 5 + 5 * roll(60) as i64 } else { 500 + 5 * roll(2000) as i64 }).collect();
        let (kind, name) = [(AnteType::Regular, "regular"), (AnteType::BigBlindAnteFirst, "bb_ante_first"), (AnteType::BigBlindBlindFirst, "bb_blind_first")][roll(3)];
        let ante = [0, 15, 100][roll(3)];
        let mut setup = HandSetup::new(start.clone(), 100, 50, ante);
        setup.ante_type = kind;
        let mut s = BettingState::new(&setup);
        // Up to four go on; all others fold what they posted.
        let mut order: Vec<usize> = (0..n).collect();
        (1..n).rev().for_each(|i| order.swap(i, roll(i as u64 + 1)));
        let k = 2 + roll(3).min(n - 2);
        let mut seats = order[..k].to_vec();
        // (Who is all-in by a blind or an ante does not fold.)
        if order[k..].iter().any(|&p| s.stacks[p] == 0) {
            continue;
        }
        let to = 100 + 5 * roll(300) as i64;
        for &p in &seats {
            let more = (to - s.bets[p]).clamp(0, s.stacks[p]);
            s.stacks[p] -= more;
            s.bets[p] += more;
        }
        order[k..].iter().for_each(|&p| s.folded |= 1 << p);
        // (Nobody folds who has put in the most.)
        let most = |out: bool| (0..n).filter(|&p| s.is_folded(p) == out).map(|p| s.bets[p] + s.committed[p]).max().unwrap_or(0);
        let folds_the_most = most(true) > most(false);
        // The part of the largest bet that nobody has matched goes back.
        let top = (0..n).max_by_key(|&p| s.bets[p]).unwrap();
        let second = (0..n).filter(|&p| p != top).map(|p| s.bets[p]).max().unwrap();
        s.stacks[top] += s.bets[top] - second;
        s.bets[top] = second;
        if !seats.iter().any(|&p| s.stacks[p] == 0) || folds_the_most {
            continue;
        }
        // After the board: small blind, big blind, then the others.
        seats.sort_by_key(|&p| (p + 2) % n);
        let behind = s.stacks.clone();
        let chips = |u: i64| u as f64 / 100.0;
        let pot = s.pot();
        let players: Vec<Value> = seats.iter().map(|&p| json!({"stack": chips(behind[p]), "invested": chips(start[p] - behind[p]), "seat": p, "range": "AA,KK"})).collect();
        let mut call = json!({"board": "7c 5d 2h", "pot": chips(pot), "players": players, "bets": {"bet": [50]}, "small_blind": 0.5, "big_blind": 1, "ante": chips(ante),
            "table_stacks": behind.iter().map(|&u| chips(u)).collect::<Vec<_>>(), "equity": {"model": "icm", "payouts": [50, 30, 20]}});
        if ante > 0 {
            call["ante_type"] = json!(name);
        }
        // Three streets: a bet by one with chips, the others call, call for less or fold.
        for _ in 0..3 {
            let can: Vec<usize> = seats.iter().copied().filter(|&p| !s.is_folded(p) && s.stacks[p] > 0).collect();
            if can.len() < 2 || roll(3) == 0 {
                continue;
            }
            let better = can[roll(can.len() as u64)];
            let bet = (5 + 5 * roll(200) as i64).min(s.stacks[better]);
            for &p in &can {
                if p != better && roll(4) == 0 {
                    s.folded |= 1 << p;
                    continue;
                }
                let more = bet.min(s.stacks[p]);
                s.stacks[p] -= more;
                s.bets[p] += more;
                later += (s.stacks[p] == 0) as u32;
            }
        }
        s.street = 3;
        let ranks: Vec<i32> = (0..n).map(|_| 1 + roll(4) as i32).collect();
        let theirs = end_state(&s, &s.unfolded_players().iter().map(|&p| ranks[p]).collect::<Vec<_>>(), None, &[]);
        let after: Vec<f64> = seats.iter().map(|&p| chips(behind[p] - s.stacks[p])).collect();
        let strength: Vec<u32> = seats.iter().map(|&p| if s.is_folded(p) { 0 } else { ranks[p] as u32 }).collect();
        let ours = end(&call, &after, &strength);
        assert_eq!((&ours.stacks, &ours.busted_by, ours.split), (&theirs.stacks, &theirs.busted_by, theirs.split), "{call}\nstart {start:?}, after {after:?}, hands {strength:?}");
        hands += 1;
        short_bb += (seats.contains(&(n - 1)) && behind[n - 1] == 0 && s.dead > 0) as u32;
    }
    assert!(later > 300 && short_bb > 300, "{later} all-ins after the board, {short_bb} short big blinds who paid the ante");
}
