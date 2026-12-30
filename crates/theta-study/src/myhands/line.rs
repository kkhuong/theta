//! What a hand's preflop line allows My hands to grade: the assumed flop range of each player (by the last thing the
//! player did before the flop), whether a short-stack decision was a push or a call of one, and what a big blind of
//! prize money is worth in it.

use serde_json::Value;

/// The assumed ranges: the role a preflop line gives a player, the top share of hands assumed for it (`None`: nothing is
/// assumed, a pot with it is graded only when `ranges` gives one) and what the player did, for the notes.
pub const ROLES: [(&str, Option<f64>, &str); 17] = [
    ("open_early", Some(0.15), "opened"),
    ("open_middle", Some(0.22), "opened"),
    ("open_late", Some(0.42), "opened"),
    ("open_sb", Some(0.40), "opened"),
    ("call_open", Some(0.14), "called an open"),
    ("defend_bb", Some(0.40), "called an open"),
    ("three_bet", Some(0.08), "3-bet"),
    ("call_three_bet", Some(0.14), "called a 3-bet"),
    ("four_bet", Some(0.03), "4-bet"),
    ("limp", Some(0.35), "limped"),
    ("check_bb", None, "checked in a limped pot"),
    ("raise_limpers", None, "raised limpers"),
    ("limp_call", None, "limped and called a raise"),
    ("limp_raise", None, "limped and re-raised"),
    ("call_four_bet", None, "called a 4-bet"),
    ("five_bet", None, "5-bet or more"),
    ("call_five_bet", None, "called a 5-bet or more"),
];

/// The role of a call: `raises` before it, the caller's role so far.
pub fn call_role(raises: usize, before: Option<&'static str>, bb: bool) -> &'static str {
    match raises {
        0 => "limp",
        1 | 2 if matches!(before, Some("limp" | "limp_call")) => "limp_call",
        1 if bb => "defend_bb",
        1 => "call_open",
        2 => "call_three_bet",
        3 => "call_four_bet",
        _ => "call_five_bet",
    }
}

/// The role of a raise: `raises` before it, the raiser's role so far, whether anybody limped, the position.
pub fn raise_role(raises: usize, before: Option<&'static str>, limped: bool, position: &str) -> &'static str {
    match raises {
        0 if limped => "raise_limpers",
        0 => match position {
            "SB" => "open_sb",
            "BTN" | "CO" => "open_late",
            "HJ" | "LJ" => "open_middle",
            _ => "open_early",
        },
        1 | 2 if matches!(before, Some("limp" | "limp_call")) => "limp_raise",
        1 => "three_bet",
        2 => "four_bet",
        _ => "five_bet",
    }
}

/// `ranges` may only name the roles, each with a share of hands or a range text.
pub fn check_ranges(given: &serde_json::Map<String, Value>) -> Result<(), String> {
    for (k, v) in given {
        if !ROLES.iter().any(|r| r.0 == k) {
            let names: Vec<&str> = ROLES.iter().map(|r| r.0).collect();
            return Err(format!("ranges: \"{k}\" is not one of {}", names.join(", ")));
        }
        if !(v.is_string() || v.as_f64().is_some_and(|x| x > 0.0 && x <= 1.0)) {
            return Err(format!("ranges.{k}: a share of hands over 0 and up to 1, or a range text"));
        }
    }
    Ok(())
}

/// The hero's first preflop decision as the push/fold ranges can grade it: the hero folded or moved in with nobody in
/// yet, or folded, called or moved in facing raises that were all all-ins. `Err`: why it is not graded. A raise counts as
/// all-in when it leaves the raiser nothing, or puts in as much as every player still in the hand has, or (before the
/// hero) as much as the hero has: the hero then plays for the whole stack. `antes`: each player's.
pub fn push_fold_decision(h: &Value, hero: usize, antes: &[f64]) -> Result<(), &'static str> {
    let n = antes.len();
    // What a player can put in before the flop, the ante aside.
    let can: Vec<f64> = (0..n).map(|i| h["players"][i]["stack"].as_f64().unwrap_or(0.0) - antes[i]).collect();
    let mut folded = vec![false; n];
    let mut raised = false;
    for a in h["actions"].as_array().into_iter().flatten().filter(|a| a["street"] == 0) {
        let i = a["player"].as_u64().unwrap_or(0) as usize;
        if i >= n {
            continue;
        }
        match a["action"].as_str().unwrap_or("") {
            "raise" | "bet" => {
                let to = a["amount"].as_f64().unwrap_or(0.0) + theta_runtime::amount::CHIPS_APART;
                let others = (0..n).filter(|&j| j != i && !folded[j]).map(|j| can[j]).fold(0.0, f64::max);
                let all_in = a["all_in"] == true || to >= can[i] || to >= others || (i != hero && to >= can[hero]);
                if i == hero {
                    return if all_in { Ok(()) } else { Err("your raise was not all-in") };
                }
                if !all_in {
                    return Err("the raise you faced was not all-in");
                }
                raised = true;
            }
            "call" if i == hero => return if raised { Ok(()) } else { Err("you limped") },
            "call" if !raised => return Err("a player limped"),
            "fold" if i == hero => return Ok(()),
            "fold" => folded[i] = true,
            _ => {}
        }
    }
    Err("you had no decision")
}

/// What a big blind is worth in prizes in the blinds and antes of the hand, by the rule of a postflop spot's `pot_value`:
/// half of what winning them, over losing them to `opponent`, is worth to each of the two, per chip. `posted`: antes and
/// blinds of each player. `None` when it cannot be told (nothing posted, one player's chips only).
pub fn prizes_per_bb(h: &Value, payouts: &[f64], hero: usize, opponent: usize, posted: &[f64]) -> Option<f64> {
    let bb = h["big_blind"].as_f64().filter(|x| *x > 0.0)?;
    let pot: f64 = posted.iter().sum();
    if pot.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || hero == opponent {
        return None;
    }
    let after = |winner: usize| -> Vec<f64> {
        let left: Vec<f64> = (0..posted.len())
            .map(|i| (h["players"][i]["stack"].as_f64().unwrap_or(0.0) - posted[i]).max(0.0) + if i == winner { pot } else { 0.0 })
            .collect();
        let alive: Vec<f64> = left.iter().copied().filter(|&s| s > 0.0).collect();
        let mut equity = theta_preflop::equity::icm(&alive, payouts).into_iter();
        left.iter().map(|&s| if s > 0.0 { equity.next().unwrap_or(0.0) } else { 0.0 }).collect()
    };
    let (won, lost) = (after(hero), after(opponent));
    let value = ((won[hero] - lost[hero]) + (lost[opponent] - won[opponent])) / 2.0;
    (value > 0.0 && value.is_finite()).then(|| value / pot * bb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A four-handed hand (CO, BTN, SB, BB; hero the last) at 100/200, everybody `stack`; `acts`: (player, action, amount).
    fn hand(stack: f64, acts: &[(usize, &str, f64)]) -> Value {
        json!({
            "big_blind": 200, "small_blind": 100, "ante": 25, "ante_type": "regular",
            "players": (0..4).map(|_| json!({"stack": stack})).collect::<Vec<_>>(),
            "actions": acts.iter().map(|&(p, a, x)| json!({"street": 0, "player": p, "action": a, "amount": x, "all_in": false})).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn only_all_ins_are_push_or_fold_decisions() {
        let f = |acts: &[(usize, &str, f64)], hero| push_fold_decision(&hand(3000.0, acts), hero, &[25.0; 4]);
        // The big blind calls, folds to or shoves over a 2x open: not graded.
        for reply in [(3, "call", 200.0), (3, "fold", 0.0), (3, "raise", 2975.0)] {
            assert_eq!(f(&[(0, "fold", 0.0), (1, "raise", 400.0), (2, "fold", 0.0), reply], 3), Err("the raise you faced was not all-in"));
        }
        // The same against a shove (no all-in flag, as in GG's files: the chips say it).
        for reply in [(3, "call", 2775.0), (3, "fold", 0.0)] {
            assert_eq!(f(&[(0, "fold", 0.0), (1, "raise", 2975.0), (2, "fold", 0.0), reply], 3), Ok(()));
        }
        // An overcall.
        assert_eq!(f(&[(0, "raise", 2975.0), (1, "call", 2975.0), (2, "fold", 0.0), (3, "call", 2775.0)], 3), Ok(()));
        // First in: fold and shove are, a small raise and a limp are not.
        assert_eq!(f(&[(0, "fold", 0.0), (1, "fold", 0.0)], 1), Ok(()));
        assert_eq!(f(&[(0, "fold", 0.0), (1, "raise", 2975.0)], 1), Ok(()));
        assert_eq!(f(&[(0, "fold", 0.0), (1, "raise", 400.0)], 1), Err("your raise was not all-in"));
        assert_eq!(f(&[(0, "fold", 0.0), (1, "fold", 0.0), (2, "call", 100.0)], 2), Err("you limped"));
        assert_eq!(f(&[(0, "call", 200.0), (1, "fold", 0.0)], 1), Err("a player limped"));
        // A raise that covers the hero is an all-in for the hero.
        let mut h = hand(9000.0, &[(1, "raise", 1500.0), (3, "call", 975.0)]);
        h["players"][3]["stack"] = json!(1200);
        assert_eq!(push_fold_decision(&h, 3, &[25.0; 4]), Ok(()));
    }

    #[test]
    fn the_last_action_decides_the_role() {
        assert_eq!(call_role(2, Some("open_late"), false), "call_three_bet");
        assert_eq!(call_role(3, Some("three_bet"), false), "call_four_bet");
        assert_eq!(call_role(2, Some("call_open"), false), "call_three_bet");
        assert_eq!(call_role(1, None, true), "defend_bb");
        assert_eq!(call_role(1, Some("limp"), false), "limp_call");
        assert_eq!(raise_role(1, Some("limp"), true, "SB"), "limp_raise");
        assert_eq!(raise_role(0, None, true, "BB"), "raise_limpers");
        assert_eq!(raise_role(1, None, false, "SB"), "three_bet");
        assert_eq!(raise_role(2, Some("open_late"), false, "BTN"), "four_bet");
        assert_eq!(raise_role(3, Some("three_bet"), false, "BB"), "five_bet");
    }

    #[test]
    fn a_big_blind_in_prizes() {
        let h = hand(3000.0, &[]);
        let posted = [25.0, 25.0, 125.0, 225.0];
        // One prize: a chip is worth the same everywhere, the prize over all the chips.
        let one = prizes_per_bb(&h, &[120.0], 1, 3, &posted).unwrap();
        assert!((one - 120.0 / 12_000.0 * 200.0).abs() < 1e-9, "{one}");
        // Prizes as shares of 1 or in dollars: the same worth in the prizes' own unit.
        let shares = prizes_per_bb(&h, &[0.5, 0.3, 0.2], 1, 3, &posted).unwrap();
        let dollars = prizes_per_bb(&h, &[500.0, 300.0, 200.0], 1, 3, &posted).unwrap();
        assert!((dollars / shares - 1000.0).abs() < 1e-6 && shares > 0.0 && shares < 200.0 / 12_000.0 * 1.2, "{shares}");
    }

    #[test]
    fn range_names_are_checked() {
        let m = |v: Value| check_ranges(v.as_object().unwrap());
        assert!(m(json!({"call_three_bet": 0.1, "limp_call": "22+,ATs+"})).is_ok());
        assert!(m(json!({"call_3bet": 0.1})).unwrap_err().contains("call_three_bet"));
        assert!(m(json!({"limp": 35})).is_err());
    }
}
