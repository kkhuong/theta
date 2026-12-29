//! Play as model: folds by smallest EV loss (theta-study models/postflop.rs, `fit_folds`), bets too by name (`fit_ev`; the owner, 2026-12-28: "yes like fold bad hands first",
//! "but obviously blockers and unblockers consideration also important").

use serde_json::{json, Value};
use std::collections::BTreeMap;

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn solve(handle: &str, more: Value) -> f64 {
    // From nothing: an open spot of that name would give the solve a head start, and other averages.
    let _ = theta_api::call("postflop_close", &json!({"handle": handle}));
    let mut a = json!({
        "board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "handle": handle,
        "oop_range": "KK,99,77,A7,A5s,QJ,JT,K9,KT,T8s,86s,66,44,33", "ip_range": "AK,KQ,99,QJ,T9,87s,A5s,86s,JT,KJ",
        "bets": {"river": {"bet": "50", "raise": "a"}}, "threads": 2, "accuracy": 0.1, "max_iterations": 1000});
    for (k, v) in more.as_object().unwrap() {
        a[k] = v.clone();
    }
    let r = call("postflop_solve", a);
    // The solve's own accuracy per hand, in the EVs' unit: closer EVs are one to the fit.
    f(&r["gain"]["oop"]).max(f(&r["gain"]["ip"]))
}

fn model(stats: Value) -> Value {
    let stats: Value = stats.as_object().unwrap().iter().map(|(k, v)| (k.clone(), json!({"value": v, "evidence": "estimated"}))).collect::<serde_json::Map<_, _>>().into();
    json!({"name": "m", "description": "", "kind": "custom", "preflop": {}, "postflop": {"any": stats}})
}

fn play(handle: &str, player: &str, stats: Value, fit: Option<&str>) -> Value {
    let mut a = json!({"handle": handle, "model": model(stats), "player": player, "max_iterations": 0});
    if let Some(x) = fit {
        a["fit"] = json!(x);
    }
    call("postflop_play_as_model", a)["model"].clone()
}

struct Hand {
    weight: f64,
    strategy: Vec<f64>,
    ev: Vec<f64>,
}

/// A decision: its actions' kinds, and every hand's reach, mix and what each action is worth to it by its best play.
fn at(handle: &str, line: &str) -> (Vec<String>, BTreeMap<String, Hand>) {
    let n = call("postflop_node", json!({"handle": handle, "line": line, "hands": true}));
    let worth = call("postflop_exploit", json!({"handle": handle, "line": line}));
    let worth: BTreeMap<&str, &Value> = worth["hands"].as_array().unwrap().iter().map(|h| (h["hand"].as_str().unwrap(), &h["values"])).collect();
    let nums = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect::<Vec<f64>>();
    let hands = n["hands"].as_array().unwrap().iter().filter(|h| f(&h["weight"]) > 0.0).map(|h| {
        let name = h["hand"].as_str().unwrap();
        let strategy = nums(&h["strategy"]);
        // (A hand that meets nobody has no EV.)
        (name.to_string(), Hand { weight: f(&h["weight"]), ev: worth.get(name).map_or(vec![f64::NAN; strategy.len()], |v| nums(v)), strategy })
    });
    (n["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap().to_string()).collect(), hands.collect())
}

fn share(hands: &BTreeMap<String, Hand>, k: usize) -> f64 {
    hands.values().map(|h| h.weight * h.strategy[k]).sum::<f64>() / hands.values().map(|h| h.weight).sum::<f64>()
}

/// Facing a bet: the folds asked are met, nothing a bet beats folds, and a hand that loses more by folding never folds more often.
fn check_folds(handle: &str, line: &str, player: &str, more: &Value, asked: &[f64]) {
    for &want in asked {
        let band = solve(handle, more.clone());
        let (kinds, before) = at(handle, line);
        let fold = kinds.iter().position(|k| k == "fold").unwrap();
        let info = play(handle, player, json!({"fold_to_bet": want, "raise_vs_bet": 0.0}), None);
        assert_eq!(info["fit"], "folds");
        let (_, after) = at(handle, line);
        let what = format!("{handle} {player} {line} asked {want}");
        match info["never_folds"]["asked"].as_f64() {
            Some(_) => assert!(share(&after, fold) < want, "{what}"),
            None => assert!((share(&after, fold) - want).abs() < 1e-4, "{what}: {}", share(&after, fold)),
        }
        // What the hand goes on with at its best, over the fold.
        let loss = |h: &str| (0..kinds.len()).filter(|&k| k != fold).map(|k| before[h].ev[k]).fold(f64::NEG_INFINITY, f64::max) - before[h].ev[fold];
        for (x, a) in &after {
            for (y, b) in &after {
                let ((lx, ly), (fx, fy)) = ((loss(x), loss(y)), (a.strategy[fold], b.strategy[fold]));
                // (EVs within the solve's accuracy go by its frequencies.)
                if lx > band * 1.01 && lx > ly + band && ly.is_finite() {
                    assert!(fx <= fy + 1e-4, "{what}: {x} loses {lx} by folding and folds {fx}, {y} loses {ly} and folds {fy} (band {band})");
                }
            }
        }
    }
}

#[test]
fn hands_that_lose_most_by_folding_fold_last() {
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [20, 20], "other_stacks": [40]}});
    for (name, more) in [("chips", json!({})), ("icm", icm), ("compact", json!({"storage": "compact"})), ("averages", json!({"storage": "compact_avg"}))] {
        let h = format!("mf-{name}");
        solve(&h, more.clone());
        // The solve's own rate, and just beside it.
        for (line, player) in [("check, bet 50", "oop"), ("bet 50", "ip")] {
            let (kinds, hands) = at(&h, line);
            let own = share(&hands, kinds.iter().position(|k| k == "fold").unwrap());
            check_folds(&h, line, player, &more, &[0.0, own - 0.01, own, own + 0.01, 0.7, 0.9, 1.0]);
        }
        call("postflop_close", json!({"handle": h}));
    }
}

/// The spot that showed it: a nit folds 70 % to a bet, and top set was among the folds 45 % of the time. By name the old way stays.
#[test]
fn a_nit_does_not_fold_top_set() {
    let set = |fit: Option<&str>| {
        solve("mf-nit", json!({}));
        play("mf-nit", "oop", json!({"fold_to_bet": 0.7, "raise_vs_bet": 0.04}), fit);
        let (kinds, hands) = at("mf-nit", "check, bet 50");
        let fold = kinds.iter().position(|k| k == "fold").unwrap();
        assert!((share(&hands, fold) - 0.7).abs() < 1e-4);
        ["KsKd", "KdKc", "KsKc"].iter().filter_map(|h| hands.get(*h)).map(|h| h.strategy[fold]).fold(0.0, f64::max)
    };
    assert_eq!(set(None), 0.0);
    assert!(set(Some("scale")) > 0.05);
    let e = theta_api::call("postflop_play_as_model", &json!({"handle": "mf-nit", "model": model(json!({"fold_to_bet": 0.7})), "player": "oop", "fit": "best"})).unwrap_err();
    assert!(e.to_string().contains("scale"), "{e}");
    call("postflop_close", json!({"handle": "mf-nit"}));
}

/// Folds and raises told together: both are met, the raises are scaled within what goes on, and bets stay those of the scaled fit.
#[test]
fn folds_first_then_raises_scaled_within_what_goes_on() {
    let after = |stats: Value, fit: Option<&str>, line: &str, player: &str| {
        solve("mf-both", json!({}));
        play("mf-both", player, stats, fit);
        at("mf-both", line)
    };
    let both = json!({"fold_to_bet": 0.6, "raise_vs_bet": 0.1, "stab": 0.7});
    let (kinds, hands) = after(both.clone(), None, "check, bet 50", "oop");
    let k = |x: &str| kinds.iter().position(|a| a == x).unwrap();
    assert!((share(&hands, k("fold")) - 0.6).abs() < 1e-4 && (share(&hands, k("raise")) - 0.1).abs() < 1e-4, "{} {}", share(&hands, k("fold")), share(&hands, k("raise")));
    // One factor: of two hands that both raised in the solve, the shares of what goes on keep their proportion.
    solve("mf-both", json!({}));
    let before = at("mf-both", "check, bet 50").1;
    let part = |h: &Hand| h.strategy[k("raise")] / (h.strategy[k("raise")] + h.strategy[k("call")]);
    let factors: Vec<f64> = hands.iter().filter(|(n, h)| h.strategy[k("fold")] < 0.99 && part(&before[*n]) > 0.05).map(|(n, h)| part(h) / part(&before[n])).collect();
    assert!(factors.len() > 3 && factors.iter().all(|x| (x - factors[0]).abs() < 1e-3), "{factors:?}");
    // Nobody has bet: the default is the scaled fit, to the bit.
    let bets = |fit| after(both.clone(), fit, "check", "ip").1.into_iter().map(|(n, h)| (n, h.strategy)).collect::<Vec<_>>();
    assert_eq!(bets(None), bets(Some("scale")));
    call_close("mf-both");
}

/// Bets by EV loss (`fit` "ev"): the share asked is met, and a bet given up or taken up costs the least.
#[test]
fn bets_by_the_same_measure() {
    for want in [0.05, 0.3, 0.9] {
        let band = solve("mf-bet", json!({}));
        let (kinds, before) = at("mf-bet", "check");
        let bets: Vec<usize> = (0..kinds.len()).filter(|&k| kinds[k] != "check").collect();
        let check = kinds.iter().position(|k| k == "check").unwrap();
        // One size, so that what a bet is worth is one number.
        let mut stats = model(json!({"stab": want}));
        stats["postflop"]["any"]["bet_size_pct"] = json!({"value": 50, "evidence": "estimated"});
        call("postflop_play_as_model", json!({"handle": "mf-bet", "model": stats, "player": "ip", "fit": "ev", "max_iterations": 0}));
        let (_, after) = at("mf-bet", "check");
        let betting: f64 = bets.iter().map(|&k| share(&after, k)).sum();
        assert!((betting - want).abs() < 1e-4, "{want}: {betting}");
        let gain = |h: &str| before[h].ev[bets[0]] - before[h].ev[check];
        let often = |h: &Hand| bets.iter().map(|&k| h.strategy[k]).sum::<f64>();
        for (x, a) in &after {
            for (y, b) in &after {
                let apart = gain(x) > gain(y) + 1e-4 && (gain(x) > band * 1.01 || gain(y) < -band * 1.01);
                assert!(!apart || often(a) >= often(b) - 1e-4, "{want}: {x} gains {} and bets {}, {y} gains {} and bets {}", gain(x), often(a), gain(y), often(b));
            }
        }
    }
    call("postflop_close", json!({"handle": "mf-bet"}));
}

/// Bluff-catchers of one strength: the one that blocks the other player's bluffs folds before the one that blocks his value. Which does which
/// is counted, combo by combo. The same for bluffs: the one that blocks what calls bluffs first.
#[test]
fn blockers_decide_between_hands_of_one_strength() {
    // Kh7d2c5s9h: every hand of OOP's is a pair of nines, behind each king, 7-7 and the straight and ahead of each bluff.
    let more = json!({"oop_range": "A9s,A9o,Q9s,J9s,T9s", "ip_range": "KK,AK,KQ,K7s,JT,QJ,QT,86s", "accuracy": 0.02, "max_iterations": 4000});
    solve("mf-block", more.clone());
    // What IP bets with, and what beats the nines: by hand of his.
    let (kinds, ip) = at("mf-block", "check");
    let bet = kinds.iter().position(|k| k == "bet").unwrap();
    let value = |h: &str| h.contains('K') || (h.contains('8') && h.contains('6'));
    let shares = |a: &str, b: &str| a.as_bytes().chunks(2).any(|x| b.as_bytes().chunks(2).any(|y| x == y));
    // Of what bets into a hand, the share that beats it: the call is worth less the higher it is.
    let beaten = |mine: &str| {
        let live = || ip.iter().filter(|(h, _)| !shares(h, mine)).map(|(h, x)| (h, x.weight * x.strategy[bet]));
        live().filter(|(h, _)| value(h)).map(|x| x.1).sum::<f64>() / live().map(|x| x.1).sum::<f64>()
    };
    let (kinds, before) = at("mf-block", "check, bet 50");
    let (fold, call) = (kinds.iter().position(|k| k == "fold").unwrap(), kinds.iter().position(|k| k == "call").unwrap());
    let own = share(&before, fold);
    let info = play("mf-block", "oop", json!({"fold_to_bet": (own + 1.0) / 2.0, "raise_vs_bet": 0.0}), None);
    assert!(info["never_folds"].is_null(), "{info}");
    let (_, after) = at("mf-block", "check, bet 50");
    let band = 0.02 / 100.0 * 10.0 * 3.0;
    let mut apart = 0;
    for (x, a) in &after {
        for (y, b) in &after {
            // The two differ by what they block alone: calling wins or loses the same amounts.
            let (vx, vy) = (before[x].ev[call], before[y].ev[call]);
            if beaten(x) > beaten(y) + 0.02 {
                assert!(vx < vy, "{x} faces {} that beats it and calling is worth {vx}, {y} {} and {vy}", beaten(x), beaten(y));
                if vy.abs() > band || vx.abs() > band {
                    assert!(a.strategy[fold] >= b.strategy[fold] - 1e-4, "{x} ({vx}) folds {}, {y} ({vy}) {}", a.strategy[fold], b.strategy[fold]);
                    apart += (a.strategy[fold] > b.strategy[fold] + 0.5) as usize;
                }
            }
        }
    }
    assert!(apart > 0, "no pair told apart by its blockers");
    call_close("mf-block");
}

/// Bluffs of one strength (nothing, behind all OOP has): the more often what OOP holds beside it folds, the sooner it bets.
#[test]
fn the_bluff_that_leaves_more_folds_bets_first() {
    solve("mf-bluff", json!({"oop_range": "A9s,A9o,Q9s,J9s,T9s,KJ,KQ,KT", "ip_range": "KK,AK,JT,QJ,QT,86s", "accuracy": 0.02, "max_iterations": 4000}));
    let (kinds, oop) = at("mf-bluff", "check, bet 50");
    let fold = kinds.iter().position(|k| k == "fold").unwrap();
    let shares = |a: &str, b: &str| a.as_bytes().chunks(2).any(|x| b.as_bytes().chunks(2).any(|y| x == y));
    let folds = |mine: &str| {
        let live = || oop.iter().filter(|(h, _)| !shares(h, mine)).map(|x| x.1);
        live().map(|h| h.weight * h.strategy[fold]).sum::<f64>() / live().map(|h| h.weight).sum::<f64>()
    };
    let bluff = |h: &str| !h.contains('K') && !h.contains('8');
    let bets = |hands: &BTreeMap<String, Hand>, kinds: &[String]| hands.iter().filter(|x| bluff(x.0)).map(|(h, x)| (h.clone(), 1.0 - x.strategy[kinds.iter().position(|k| k == "check").unwrap()])).collect::<Vec<_>>();
    let (kinds, before) = at("mf-bluff", "check");
    let own = 1.0 - share(&before, kinds.iter().position(|k| k == "check").unwrap());
    let mut m = model(json!({"stab": (own + 1.0) / 2.0}));
    m["postflop"]["any"]["bet_size_pct"] = json!({"value": 50, "evidence": "estimated"});
    call("postflop_play_as_model", json!({"handle": "mf-bluff", "model": m, "player": "ip", "fit": "ev", "max_iterations": 0}));
    let after = bets(&at("mf-bluff", "check").1, &kinds);
    let mut apart = 0;
    for (x, bx) in &after {
        for (y, by) in &after {
            // (A bet of 5 into 10: 0.2 % more folds is 0.03 chips, beyond the 0.002 the solve leaves open.)
            if folds(x) > folds(y) + 0.002 {
                assert!(bx >= &(by - 1e-4), "{x} leaves {} folds and bets {bx}, {y} {} and {by}", folds(x), folds(y));
                apart += (*bx > by + 0.5) as usize;
            }
        }
    }
    assert!(apart > 0, "no bluff told from another: {after:?}");
    call_close("mf-bluff");
}

fn call_close(handle: &str) {
    call("postflop_close", json!({"handle": handle}));
}

/// A spot saved with a model on it opens with the numbers it was saved with, whichever fit made them, says which, and keeps them when it is
/// solved on.
#[test]
fn a_saved_spot_keeps_its_model_as_it_was_fitted() {
    let d = theta_runtime::tempdir::TempDir::new("model-fit");
    let rows = |h: &str| at(h, "check, bet 50").1.into_iter().map(|(k, x)| (k, x.strategy)).collect::<Vec<_>>();
    for fit in ["folds", "ev", "scale"] {
        solve("mf-save", json!({"small_blind": 0.5, "big_blind": 1}));
        play("mf-save", "oop", json!({"fold_to_bet": 0.7, "raise_vs_bet": 0.04}), Some(fit));
        let was = rows("mf-save");
        let file = d.join(format!("{fit}.theta")).to_string_lossy().into_owned();
        call("postflop_save", json!({"handle": "mf-save", "save": file}));
        call_close("mf-save");
        let r = call("postflop_load", json!({"file": file, "handle": "mf-save"}));
        assert!(r.to_string().contains(&format!("(fit {fit})")), "{r}");
        assert_eq!(rows("mf-save"), was, "{fit}: as saved");
        call("postflop_resolve", json!({"handle": "mf-save", "max_iterations": 50}));
        for ((h, a), (_, b)) in rows("mf-save").iter().zip(&was) {
            assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6), "{fit} solved on: {h} {a:?} {b:?}");
        }
        call_close("mf-save");
    }
}

/// A file whose numbers are of the version before the fit by EV loss (dd7c1b2b; a nit's 70 % and 4 % on OOP), its words of today: it opens with the scaled numbers it was
/// saved with, says so, and keeps them when it is solved on.
#[test]
fn a_file_from_before_opens_with_its_scaled_model() {
    let data = |f: &str| format!("{}/tests/data/model_fit/{f}", env!("CARGO_MANIFEST_DIR"));
    let was: BTreeMap<String, Vec<f64>> = serde_json::from_str(&std::fs::read_to_string(data("model-scaled.json")).unwrap()).unwrap();
    let r = call("postflop_load", json!({"file": data("model-scaled.theta"), "handle": "mf-old"}));
    assert!(r.to_string().contains("(fit scale)"), "{r}");
    for more in [0, 50] {
        if more > 0 {
            call("postflop_resolve", json!({"handle": "mf-old", "max_iterations": more}));
        }
        for (h, x) in at("mf-old", "check, bet 50").1 {
            assert!(x.strategy.iter().zip(&was[&h]).all(|(a, b)| (a - b).abs() < 1e-5), "{more} iterations on: {h} {:?} {:?}", x.strategy, was[&h]);
        }
    }
    call_close("mf-old");
}

/// In a storage that rounds, suit twins have different rounding noise: the fit takes their mean, so that a reduced tree stays reduced. (For
/// a day it did not, whichever fit: a report took 1129 MB of a planned 605.)
#[test]
fn a_reduced_tree_in_a_rounded_storage_stays_reduced() {
    for storage in ["f32", "compact", "compact_avg"] {
        for fit in ["folds", "ev", "scale"] {
            solve("mf-twins", json!({"board": "Js8s4d2s", "storage": storage, "bets": {"turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
                                     "oop_range": "AA-88,AKs,KQs,QJs,T9s", "ip_range": "AA-99,AQs,KJs,JTs,98s", "accuracy": 2}));
            let r = call("postflop_play_as_model", json!({"handle": "mf-twins", "model": "station", "player": "ip", "max_iterations": 0, "fit": fit}));
            assert_eq!(r["results"]["isomorphic"], true, "{storage} {fit}: the tree was written out in full");
        }
    }
    call_close("mf-twins");
}

/// `postflop_play_as_model` with a solve after it, as the app calls it.
fn put_on(handle: &str, player: &str, stats: Value) -> Value {
    call("postflop_play_as_model", json!({"handle": handle, "model": model(stats), "player": player, "accuracy": 0.1, "max_iterations": 1000}))
}

fn mixes(handle: &str, line: &str) -> BTreeMap<String, Vec<f64>> {
    at(handle, line).1.into_iter().map(|(h, x)| (h, x.strategy)).collect()
}

/// A model with another number is fitted on the solve without a model, not on the other player's answer to the first (kings with a jack
/// called, ace-king folded); the same one again changes nothing.
#[test]
fn another_number_gives_what_off_and_on_gives() {
    let nit = |fold: f64| json!({"raise_vs_bet": 0.03, "fold_to_bet": fold});
    let both = |h: &str| (mixes(h, "bet 50"), mixes(h, ""));
    solve("mf-again", json!({}));
    put_on("mf-again", "ip", nit(0.1));
    let r = put_on("mf-again", "ip", nit(0.7));
    assert!(r["solved_without"].is_object(), "{r}");
    let again = both("mf-again");
    solve("mf-again", json!({}));
    put_on("mf-again", "ip", nit(0.1));
    call("postflop_play_as_model", json!({"handle": "mf-again", "off": true, "accuracy": 0.1, "max_iterations": 1000}));
    put_on("mf-again", "ip", nit(0.7));
    assert_eq!(again, both("mf-again"), "off and on");
    // And the hands of the model put on once, in the same order.
    solve("mf-again", json!({}));
    let r = put_on("mf-again", "ip", nit(0.7));
    let once = both("mf-again");
    let fold = |x: &BTreeMap<String, Vec<f64>>, rank: &str| x.iter().filter(|h| h.0.starts_with(&rank[..1]) && h.0[2..].starts_with(&rank[1..])).map(|h| h.1[at("mf-again", "bet 50").0.iter().position(|k| k == "fold").unwrap()]).sum::<f64>();
    assert!(fold(&once.0, "AK") < fold(&once.0, "KJ") && fold(&again.0, "AK") < fold(&again.0, "KJ"), "{once:?} {again:?}");
    let second = put_on("mf-again", "ip", nit(0.7));
    assert_eq!(once, both("mf-again"), "pressed twice");
    assert_eq!((&r["results"], &r["model"]), (&second["results"], &second["model"]));
    // A nodelock taken off in between: put on in full again.
    call("postflop_lock", json!({"handle": "mf-again", "unlock_all": true, "accuracy": 0.1, "max_iterations": 1000}));
    put_on("mf-again", "ip", nit(0.7));
    let k = at("mf-again", "bet 50");
    assert!((share(&k.1, k.0.iter().position(|k| k == "fold").unwrap()) - 0.7).abs() < 1e-4);
    call_close("mf-again");
}

/// A file with a model on it: the opened spot knows it, for the chip, the quiz, "off" and the next model.
#[test]
fn an_opened_file_knows_its_model() {
    let d = theta_runtime::tempdir::TempDir::new("model-file");
    let file = d.join("m.theta").to_string_lossy().into_owned();
    solve("mf-file", json!({"small_blind": 0.5, "big_blind": 1}));
    put_on("mf-file", "oop", json!({"fold_to_bet": 0.0, "raise_vs_bet": 0.0}));
    call("postflop_save", json!({"handle": "mf-file", "save": file}));
    let open = || {
        let _ = theta_api::call("postflop_close", &json!({"handle": "mf-file"}));
        call("postflop_load", json!({"file": file, "handle": "mf-file"}));
    };
    let folds = |line: &str| { let (k, h) = at("mf-file", line); share(&h, k.iter().position(|k| k == "fold").unwrap()) };
    open();
    let m = call("postflop_locks", json!({"handle": "mf-file"}))["model"].clone();
    assert_eq!((&m["player"], &m["player_index"], &m["fit"]), (&json!("OOP"), &json!(0), &json!("folds")), "{m}");
    assert!(folds("check, bet 50") < 1e-6);
    // The quiz grades the model's player by what a choice loses, not by how often the model takes it.
    let q = call("postflop_quiz", json!({"handle": "mf-file", "line": "check, bet 50", "hand": "3d3c", "action": "call"}));
    assert!(q["grade"]["verdict"] != "best" && f(&q["grade"]["ev_loss"]) > 1.0 && q["note"].is_string(), "{q}");
    // Another player's model takes its place.
    put_on("mf-file", "ip", json!({"fold_to_bet": 0.5, "raise_vs_bet": 0.0}));
    assert!((folds("bet 50") - 0.5).abs() < 1e-4 && folds("check, bet 50") > 0.05, "{}", folds("check, bet 50"));
    open();
    let r = call("postflop_play_as_model", json!({"handle": "mf-file", "off": true, "accuracy": 0.1, "max_iterations": 1000}));
    assert!(f(&r["removed"]) > 0.0 && folds("check, bet 50") > 0.05);
    assert!(call("postflop_locks", json!({"handle": "mf-file"}))["model"].is_null());
    call_close("mf-file");
}

/// The loss is the best a hand can go on with over the fold, not its own mix: where a hand also raises at a loss that the solve has not
/// put right yet, it folded always while a hand that gains less by calling never did.
#[test]
fn a_raise_that_is_not_converged_does_not_make_a_call_fold() {
    let spot = |more: Value| {
        let mut a = json!({"pot": 20, "stack": 40, "accuracy": 0, "max_iterations": 150, "bets": {"river": {"bet": "120", "raise": "a"}}});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    // (KdQh: 3.6 worse off for a fold, -2.4 by its own mix, a pair of threes -1.8.)
    let bunched = spot(json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20},
        "oop_range": "AA,JJ,TT,33,AK,AJ,AT,A9,A4s,KJ,KT,Q9s,J9s,T8s,98,97s,87s,76s,65s",
        "ip_range": "AA,KK,QQ,88,77,66,55,44,33,AK,AQ,A8,KQ,KJ,K9,K8s,QJ,QT,Q9s,JT,98,97s,86s,76s,65s"}));
    check_folds("mf-best", "bet 120", "ip", &bunched, &[0.35, 0.5, 0.6, 0.8]);
    // (7h6h: 3.3 worse off for a fold, -24 by its own mix.)
    let rounded = spot(json!({"board": "TcJdQhKs2d", "storage": "compact_avg", "oop_range": "QQ,88,66,44,AK,A9,KJ,K8s,Q9s,J9s,98,76s,65s",
        "ip_range": "KK,JJ,99,88,A7,KJ,K9,K8s,Q9s,JT,J9s,87s,86s,76s"}));
    check_folds("mf-best", "check, bet 120", "oop", &rounded, &[0.35, 0.5, 0.6, 0.8]);
    call_close("mf-best");
}
