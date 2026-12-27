//! EV, EQ and EQR at postflop nodes (`postflop_node`; theta_postflop::eqr): EQ against brute-force
//! enumeration on a river and a turn node, EQR's definition (EV as a share of the pot over EQ x P,
//! P GTO Wizard's pot: the street's starting pot + the player's chips on the street, + those chips
//! once more facing a bet) at every hand and on a hand-built spot, P on a later street, and EQR
//! from chip EV under ICM.

use serde_json::{json, Value};
use theta_postflop::cards::{combo_cards, Card};
use theta_postflop::eval::eval;

const N: usize = 1326;

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn row(v: &Value) -> Vec<f64> {
    let a = v.as_array().unwrap_or_else(|| panic!("not a row: {v}"));
    assert_eq!(a.len(), N);
    a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

fn board_of(s: &str) -> Vec<Card> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len() / 2).map(|i| theta_postflop::cards::parse_card(&s[2 * i..2 * i + 2]).unwrap()).collect()
}

/// Brute force: a hand's equity and matchup weight against `villain` (1326 reaches) on `board`,
/// every runout dealt (turn: each river card; river: none), wins 1, ties 1/2.
fn brute(hero: (Card, Card), villain: &[f64], board: &[Card]) -> (f64, f64) {
    let used = |c: Card, extra: &[Card]| c == hero.0 || c == hero.1 || board.contains(&c) || extra.contains(&c);
    let runouts: Vec<Vec<Card>> = match board.len() {
        5 => vec![vec![]],
        4 => (0..52u8).filter(|&c| !used(c, &[])).map(|c| vec![c]).collect(),
        n => panic!("board of {n} cards"),
    };
    let (mut num, mut den) = (0.0, 0.0);
    for v in 0..N {
        let r = villain[v];
        if r <= 0.0 {
            continue;
        }
        let (a, b) = combo_cards(v);
        if used(a, &[]) || used(b, &[]) {
            continue;
        }
        for run in &runouts {
            if run.contains(&a) || run.contains(&b) {
                continue;
            }
            let mut full: Vec<Card> = board.to_vec();
            full.extend(run);
            let mut h = full.clone();
            h.extend([hero.0, hero.1]);
            let mut o = full;
            o.extend([a, b]);
            let (x, y) = (eval(&h), eval(&o));
            num += r * if x > y { 1.0 } else if x == y { 0.5 } else { 0.0 };
            den += r;
        }
    }
    (num, den)
}

/// Every hand of both players at `line` against brute force, and the ranges' EQ (reach x matchups).
fn check_eq(handle: &str, line: &str, board: &str) {
    let n = call("postflop_node", json!({"handle": handle, "line": line, "hands": true}));
    let board = board_of(n["board"].as_str().unwrap_or(board));
    let mut checked = 0;
    for (me, opp) in [("oop", "ip"), ("ip", "oop")] {
        let range = row(&n["players"][me]["range"]);
        let villain = row(&n["players"][opp]["range"]);
        let eq = row(&n["players"][me]["hand_equity"]);
        let (mut s, mut w) = (0.0, 0.0);
        for i in 0..N {
            if range[i] <= 0.0 {
                continue;
            }
            let (num, den) = brute(combo_cards(i), &villain, &board);
            if den <= 0.0 {
                continue;
            }
            let want = num / den;
            assert!((eq[i] - want).abs() < 2e-5, "{line} {me} hand {i}: EQ {} brute force {want}", eq[i]);
            s += range[i] * num;
            w += range[i] * den;
            checked += 1;
        }
        let range_eq = f(&n["players"][me]["values"]["eq"]);
        assert!((range_eq - s / w).abs() < 2e-5, "{line} {me}: range EQ {range_eq} brute force {}", s / w);
    }
    assert!(checked > 20, "{checked} hands checked");
}

fn river_spot(handle: &str) -> Value {
    json!({
        "board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40,
        "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
        "bets": {"river": {"bet": "50,100", "raise": "100"}},
        "accuracy": 0.2, "max_iterations": 400, "threads": 2, "handle": handle,
    })
}

#[test]
fn eq_matches_brute_force_on_a_river() {
    call("postflop_solve", river_spot("eq-river"));
    check_eq("eq-river", "", "Ks9d5c2h2d");
    check_eq("eq-river", "check", "Ks9d5c2h2d");
    check_eq("eq-river", "bet 50", "Ks9d5c2h2d");
    call("postflop_close", json!({"handle": "eq-river"}));
}

#[test]
fn eq_matches_brute_force_on_a_turn() {
    call("postflop_solve", json!({
        "board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 200,
        "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
        "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}},
        "max_iterations": 80, "accuracy": 0, "threads": 2, "handle": "eq-turn",
    }));
    check_eq("eq-turn", "", "Ks7s2h5h");
    check_eq("eq-turn", "bet 50", "Ks7s2h5h");
    call("postflop_close", json!({"handle": "eq-turn"}));
}

/// GTO Wizard's EQR pot on the spot's first street (a river: the street began with the root pot):
/// the root pot + my chips, + my chips once more when I face a bet.
fn gtow_pot(root_pot: f64, inv: f64, other: f64) -> f64 {
    root_pot + inv + if other > inv { inv } else { 0.0 }
}

/// EQR = (EV + chips put in since the root) / (EQ x P), per hand, per class and per range, at the
/// root, after a check, facing a bet and facing a raise (where the bettor's EV counts the bet as
/// spent), P being GTO Wizard's pot (`eqr_pot` in the reply).
#[test]
fn eqr_follows_its_definition() {
    call("postflop_solve", river_spot("eqr-def"));
    for line in ["", "check", "bet 50", "bet 50, raise"] {
        let n = call("postflop_node", json!({"handle": "eqr-def", "line": line, "hands": true}));
        assert_eq!(n["type"], "decision", "{line}");
        for me in ["oop", "ip"] {
            let p = &n["players"][me];
            let inv = f(&n["invested"][me]);
            let other = f(&n["invested"][if me == "oop" { "ip" } else { "oop" }]);
            let pot = f(&n["eqr_pot"][me]);
            assert!((pot - gtow_pot(20.0, inv, other)).abs() < 1e-9, "{line} {me}: P {pot}");
            if line.is_empty() || line == "check" {
                assert!((pot - f(&n["pot"])).abs() < 1e-9, "{line} {me}: no bet outstanding, P is the whole pot");
            }
            let (range, ev, eq, eqr) = (row(&p["range"]), row(&p["hand_ev"]), row(&p["hand_equity"]), row(&p["hand_eqr"]));
            let mut defined = 0;
            for i in 0..N {
                if range[i] <= 0.0 || !ev[i].is_finite() || !eq[i].is_finite() {
                    continue;
                }
                if eq[i] <= 0.0 {
                    assert!(eqr[i].is_nan(), "{line} {me} hand {i}: EQ 0 has EQR {}", eqr[i]);
                    continue;
                }
                let want = (ev[i] + inv) / (eq[i] * pot);
                assert!((eqr[i] - want).abs() < 1e-9 * want.abs().max(1.0), "{line} {me} hand {i}: EQR {} want {want}", eqr[i]);
                defined += 1;
            }
            assert!(defined > 10, "{line} {me}: {defined}");
            // The range: pot-share EV over (EQ x pot), both averaged by reach x matchups.
            let v = &p["values"];
            let want = (f(&v["ev"]) + inv) / (f(&v["eq"]) * pot);
            assert!((f(&v["eqr"]) - want).abs() < 1e-9, "{line} {me}: range EQR {} want {want}", v["eqr"]);
            for (class, c) in p["class_values"].as_object().unwrap() {
                if let (Some(e), Some(q), Some(r)) = (c["ev"].as_f64(), c["eq"].as_f64(), c["eqr"].as_f64()) {
                    assert!((r - (e + inv) / (q * pot)).abs() < 1e-9 * r.abs().max(1.0), "{line} {me} {class}");
                }
            }
        }
        // Heads-up on a river (no rake): the two ranges' EVs (theta's: chips put in since the root
        // spent) add up to the starting pot at every node, when weighted by reach x matchups.
        let sum = f(&n["players"]["oop"]["values"]["ev"]) + f(&n["players"]["ip"]["values"]["ev"]);
        assert!((sum - 20.0).abs() < 1e-6, "{line}: range EVs add up to {sum}");
        // The acting player's grid and hands carry the same EQR.
        let me = if n["player"] == "OOP" { "oop" } else { "ip" };
        for (class, cell) in n["grid"].as_object().unwrap() {
            assert_eq!(cell["eqr"], n["players"][me]["class_values"][class]["eqr"], "{line} {class}");
        }
        let eqr = row(&n["players"][me]["hand_eqr"]);
        for h in n["hands"].as_array().unwrap() {
            let i = (0..N).find(|&i| {
                let (a, b) = combo_cards(i);
                let (a, b) = (theta_postflop::cards::card_str(a), theta_postflop::cards::card_str(b));
                let name = h["hand"].as_str().unwrap();
                name == format!("{a}{b}") || name == format!("{b}{a}")
            });
            if let (Some(i), Some(x)) = (i, h["eqr"].as_f64()) {
                assert!((x - eqr[i]).abs() < 1e-12, "{line} {}", h["hand"]);
            }
        }
    }
    // At the root nobody has put chips in: each range's EV (reach x matchups) is its game value.
    let root = call("postflop_node", json!({"handle": "eqr-def", "line": ""}));
    for me in ["oop", "ip"] {
        let (ev, gv) = (f(&root["players"][me]["values"]["ev"]), f(&root["results"]["game_value"][me]));
        assert!((ev - gv).abs() < 1e-4, "{me}: range EV {ev}, game value {gv}");
    }
    call("postflop_close", json!({"handle": "eqr-def"}));
}

/// P on a later street: a turn spot, bet and call on the turn, then a river bet. The river began
/// with the root pot plus both turn bets; the river bettor's P adds his river bet, the player
/// facing it has P = the river's starting pot. EQR follows from P as on the first street.
#[test]
fn eqr_pot_on_a_later_street() {
    call("postflop_solve", json!({
        "board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 200,
        "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
        "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}},
        "max_iterations": 40, "accuracy": 0, "threads": 2, "handle": "eqr-street",
    }));
    let turn_bet = 50.0;
    let start = 100.0 + 2.0 * turn_bet;
    let river_bet = 0.75 * start;
    for (line, oop_p, ip_p) in [
        ("bet 50, call, 3c", start, start),
        ("bet 50, call, 3c, bet 75", start + river_bet, start),
        ("check, bet 50, call, 3c, check, bet 75", start, start + river_bet),
    ] {
        let n = call("postflop_node", json!({"handle": "eqr-street", "line": line, "hands": true}));
        assert_eq!(n["type"], "decision", "{line}: {n}");
        let (po, pi) = (f(&n["eqr_pot"]["oop"]), f(&n["eqr_pot"]["ip"]));
        assert!((po - oop_p).abs() < 1e-6 && (pi - ip_p).abs() < 1e-6, "{line}: P oop {po} ip {pi}, want {oop_p} {ip_p}");
        for me in ["oop", "ip"] {
            let v = &n["players"][me]["values"];
            let inv = f(&n["invested"][me]);
            if let (Some(e), Some(q), Some(r)) = (v["ev"].as_f64(), v["eq"].as_f64(), v["eqr"].as_f64()) {
                let want = (e + inv) / (q * f(&n["eqr_pot"][me]));
                assert!((r - want).abs() < 1e-9, "{line} {me}: range EQR {r} want {want}");
            }
        }
    }
    call("postflop_close", json!({"handle": "eqr-street"}));
}

/// P after a re-raise (GTO Wizard's range totals, `fixtures/gtow`): the re-raiser's chips from
/// before his re-raise count once more; the player facing it counts his own chips twice. River,
/// pot 20: OOP bets 10, IP raises 50% (to 30), OOP re-raises 50% (to 80).
#[test]
fn eqr_pot_after_a_reraise() {
    call("postflop_solve", json!({
        "board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 400,
        "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT",
        "bets": {"river": {"bet": "50", "raise": "50"}},
        "accuracy": 1, "max_iterations": 60, "threads": 2, "handle": "eqr-rr",
    }));
    let n = call("postflop_node", json!({"handle": "eqr-rr", "line": "bet 50, raise, raise", "hands": true}));
    assert_eq!(n["type"], "decision", "{n}");
    assert_eq!(n["player"], "IP");
    let (oop, ip) = (f(&n["invested"]["oop"]), f(&n["invested"]["ip"]));
    let ip_before: f64 = 30.0; // IP decided facing the re-raise with his raise in
    assert!((ip - ip_before).abs() < 1e-6 && oop > ip, "{}", n["invested"]);
    // OOP last decided facing IP's raise, with his bet of 10 in.
    assert!((f(&n["eqr_pot"]["oop"]) - (20.0 + oop + 10.0)).abs() < 1e-6, "{}", n["eqr_pot"]);
    assert!((f(&n["eqr_pot"]["ip"]) - (20.0 + 2.0 * ip)).abs() < 1e-6, "{}", n["eqr_pot"]);
    for me in ["oop", "ip"] {
        let v = &n["players"][me]["values"];
        let want = (f(&v["ev"]) + f(&n["invested"][me])) / (f(&v["eq"]) * f(&n["eqr_pot"][me]));
        assert!((f(&v["eqr"]) - want).abs() < 1e-9, "{me}: {v}");
    }
    call("postflop_close", json!({"handle": "eqr-rr"}));
}

/// A hand-built river: OOP has only the nuts, IP only air. OOP bets the pot and IP folds, so at
/// IP's decision OOP's EV (theta's: the bet counts as spent) is the starting pot, its pot share the
/// whole pot (the bettor's P: the starting pot + his bet), and its EQR exactly 100%; IP's air has no
/// equity and no EQR (IP's P, facing the bet, is the starting pot).
#[test]
fn eqr_of_the_nuts_against_air_is_100_percent() {
    call("postflop_solve", json!({
        "board": "AsKd7c4h2s", "pot": 10, "ante": 0, "stack": 50,
        "oop_range": "AA", "ip_range": "65s,63s",
        "bets": {"river": {"bet": "100", "raise": ""}},
        "accuracy": 0.01, "max_iterations": 500, "threads": 1, "handle": "eqr-nuts",
    }));
    let n = call("postflop_node", json!({"handle": "eqr-nuts", "line": "bet 100", "hands": true}));
    assert_eq!(n["player"], "IP");
    assert!((f(&n["pot"]) - 20.0).abs() < 1e-9);
    assert!((f(&n["invested"]["oop"]) - 10.0).abs() < 1e-9);
    assert!((f(&n["eqr_pot"]["oop"]) - 20.0).abs() < 1e-9 && (f(&n["eqr_pot"]["ip"]) - 10.0).abs() < 1e-9, "{}", n["eqr_pot"]);
    let oop = &n["players"]["oop"]["values"];
    assert!((f(&oop["eq"]) - 1.0).abs() < 1e-9, "{oop}");
    assert!((f(&oop["ev"]) - 10.0).abs() < 1e-3, "{oop}");
    assert!((f(&oop["eqr"]) - 1.0).abs() < 1e-4, "{oop}");
    let ip = &n["players"]["ip"]["values"];
    assert!(f(&ip["eq"]).abs() < 1e-9 && ip["eqr"].is_null(), "{ip}");
    call("postflop_close", json!({"handle": "eqr-nuts"}));
}

/// The older `players.*.ev` / `players.*.equity` are the range's mean over hands weighted by reach x
/// matchups, once (they weighted by the reach twice on the Pio reader's path, so a range whose hands
/// had different reach got the wrong mean). A hand-checkable river with no betting: board AsKd7c4h2s,
/// pot 10; OOP holds AA (3 combos, reach 1: wins) and JJ (6 combos at reach 0.5: loses), IP holds QQ.
/// OOP's range has 3 combos that win and 3 (weighted) that lose: EQ 1/2, EV 5 (half of the pot of 10);
/// IP the other half. (Reach weighted twice would give OOP 3 / 4.5: EQ 2/3, EV 6.67.) Both fields
/// equal the `values` average, and the two EVs add up to the pot.
#[test]
fn range_ev_and_equity_weight_reach_once() {
    call("postflop_solve", json!({
        "board": "AsKd7c4h2s", "pot": 10, "ante": 0, "stack": 50,
        "oop_range": "AA,JJ:0.5", "ip_range": "QQ",
        "bets": {"river": {"bet": "", "raise": ""}},
        "accuracy": 0.01, "max_iterations": 20, "threads": 1, "handle": "eqr-reach",
    }));
    let n = call("postflop_node", json!({"handle": "eqr-reach", "line": ""}));
    for (me, want) in [("oop", 5.0), ("ip", 5.0)] {
        let p = &n["players"][me];
        assert!((f(&p["ev"]) - want).abs() < 1e-3, "{me}: ev {}", p["ev"]);
        assert!((f(&p["equity"]) - 0.5).abs() < 1e-6, "{me}: equity {}", p["equity"]);
        assert_eq!(p["ev"], p["values"]["ev"], "{me}");
        assert_eq!(p["equity"], p["values"]["eq"], "{me}");
    }
    call("postflop_close", json!({"handle": "eqr-reach"}));
}

/// On the spot of `river_spot`, the old fields equal `values` at every node, and the two ranges' EVs
/// add up to the starting pot (theta's EV spends the chips put in since the root).
#[test]
fn old_fields_equal_values_at_every_node() {
    call("postflop_solve", river_spot("eqr-old"));
    for line in ["", "check", "bet 50", "check, bet 50", "bet 50, raise"] {
        let n = call("postflop_node", json!({"handle": "eqr-old", "line": line}));
        for me in ["oop", "ip"] {
            let p = &n["players"][me];
            assert_eq!(p["ev"], p["values"]["ev"], "{line} {me}");
            assert_eq!(p["equity"], p["values"]["eq"], "{line} {me}");
        }
        let sum = f(&n["players"]["oop"]["ev"]) + f(&n["players"]["ip"]["ev"]);
        assert!((sum - 20.0).abs() < 1e-6, "{line}: EVs add up to {sum}");
    }
    call("postflop_close", json!({"handle": "eqr-old"}));
}

/// Under ICM the EV is in payout units: EQR comes from the chip EV of the same strategies, which
/// the node reports beside it.
#[test]
fn eqr_under_icm_comes_from_chip_ev() {
    let mut s = river_spot("eqr-icm");
    s["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    s["table"] = json!({"stacks": [40, 40], "other_stacks": [60]});
    call("postflop_solve", s);
    let n = call("postflop_node", json!({"handle": "eqr-icm", "line": "bet 50", "hands": true}));
    assert_eq!(n["ev_units"], "payout");
    assert!(n["eqr_note"].is_string());
    for me in ["oop", "ip"] {
        let v = &n["players"][me]["values"];
        let inv = f(&n["invested"][me]);
        let pot = f(&n["eqr_pot"][me]);
        let chip = f(&v["chip_ev"]);
        let want = (chip + inv) / (f(&v["eq"]) * pot);
        assert!((f(&v["eqr"]) - want).abs() < 1e-6, "{me}: {v}");
        // Chip EV is in chips: a share of the 30-chip pot, not prize money.
        assert!(chip + inv > -1e-9 && chip + inv < f(&n["pot"]) + 1e-9, "{me}: {v}");
    }
    let h = &n["hands"][0];
    assert!(h.get("chip_ev").is_some() && h.get("eqr").is_some(), "{h}");
    call("postflop_close", json!({"handle": "eqr-icm"}));
}

// ------------------------------------------------------------------ preflop (detail "eq")

fn classes(v: &Value) -> Vec<f64> {
    let a = v.as_array().unwrap_or_else(|| panic!("not a class row: {v}"));
    assert_eq!(a.len(), 169);
    a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

/// Heads-up push/fold, chip EV: each decision's EQ is the exact two-way table against the other
/// player's reach (all hands at the SB's decision, the SB's jamming range at the BB's), and EQR is
/// the EV against folding, mixed by the strategy, over (EQ x pot).
#[test]
fn preflop_eq_and_eqr_follow_their_definitions() {
    let r = call("nash", json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 50,
                                "detail": ["evs", "reach", "eq"], "full": true}));
    let nodes: Vec<&Value> = r["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "decision").collect();
    let root = nodes.iter().find(|n| n["path"] == "[]").unwrap();
    let jam = classes(&root["actions"][1]["strategy"]);
    let mut checked = 0;
    for n in &nodes {
        let e = &n["eq"];
        if e["eqr"].is_null() {
            // The big blind's walk: nobody else is in the hand.
            assert!(e["note"].is_string() && e["opponents"].as_array().unwrap().is_empty(), "{e}");
            continue;
        }
        let villain: Vec<f64> = if n["path"] == "[]" { vec![1.0; 169] } else { jam.clone() };
        let mut range = [0f32; 169];
        for (x, v) in range.iter_mut().zip(&villain) {
            *x = *v as f32;
        }
        let want = theta_preflop::preflop::class_equities(&range, theta_preflop::compat::mode());
        let (eq, eqr, pot) = (classes(&e["eq"]), classes(&e["eqr"]), f(&e["pot"]));
        let reach = classes(&n["reach"]);
        let acts = n["actions"].as_array().unwrap();
        for h in 0..169 {
            match want[h] {
                Some(w) => assert!((eq[h] - w).abs() < 1e-12, "{} class {h}: EQ {} table {w}", n["path"], eq[h]),
                None => assert!(eq[h].is_nan()),
            }
            if reach[h] <= 0.0 || !(eq[h] > 0.0) {
                continue;
            }
            let share: f64 = acts.iter().map(|a| classes(&a["strategy"])[h] * classes(&a["ev"])[h]).sum();
            let want_eqr = share / (eq[h] * pot);
            assert!((eqr[h] - want_eqr).abs() < 1e-9 * want_eqr.abs().max(1.0), "{} class {h}: EQR {} want {want_eqr}", n["path"], eqr[h]);
            checked += 1;
        }
        assert!(e["range"]["eq"].is_number() && e["range"]["eqr"].is_number(), "{e}");
    }
    assert!(checked > 200, "{checked}");
}

/// Three-handed: EQ against two ranges (the three-way table); under ICM EQ stays and EQR is not
/// defined (a note says why).
#[test]
fn preflop_eq_three_way_and_icm() {
    let args = |icm: bool| {
        let mut a = json!({"stacks": [15, 12, 5], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
                           "iterations": 60, "detail": ["evs", "reach", "eq"], "full": true});
        if icm {
            a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        }
        call("nash", a)
    };
    for icm in [false, true] {
        let r = args(icm);
        let root = r["nodes"].as_array().unwrap().iter().find(|n| n["path"] == "[]").unwrap();
        let e = &root["eq"];
        assert_eq!(e["opponents"].as_array().unwrap().len(), 2, "{e}");
        let eq = classes(&e["eq"]);
        let aa = theta_preflop::hands::class_index("AA").unwrap();
        let full = [1f32; 169];
        if let Ok(Some(want)) = theta_preflop::rangetools::class_equity(aa, &full, Some(&full), theta_preflop::compat::mode()) {
            assert!((eq[aa] - want).abs() < 1e-9, "AA three-way {} want {want}", eq[aa]);
        }
        if icm {
            assert!(e["eqr"].is_null() && e["note"].as_str().unwrap().contains("chip EV"), "{e}");
        } else {
            assert!(e["eqr"].is_array() && e["range"]["eqr"].is_number(), "{e}");
        }
    }
}
