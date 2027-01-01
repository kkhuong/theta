//! Side pots of 4 to 9 players against a count made apart from Theta (`data/side_pots.json`, from results/answers_check_2026-12-26/side_pots.mjs: 395 ends, 35 of
//! them worked out by hand): who is left with what, who is out and by whom, and the rake.

use theta_runtime::error::Error;
use serde_json::Value;
use std::sync::Arc;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use theta_postflop::multiway::tree::EndKey;

struct Chips;

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

#[test]
fn every_end_of_four_to_nine_players_is_paid_as_counted() {
    // A chip in so many parts that the odd one of a split does not show.
    const PARTS: f64 = 1e6;
    let units = |v: &Value| (v.as_f64().unwrap() * PARTS).round() as i64;
    let list = |v: &Value| v.as_array().unwrap().iter().map(units).collect::<Vec<i64>>();
    let cases: Vec<Value> = serde_json::from_str(include_str!("data/side_pots.json")).unwrap();
    let (mut wrong, mut met, mut before_the_flop, mut cannot_be) = (vec![], std::collections::BTreeSet::new(), 0, 0);
    for c in &cases {
        let (mut behind, put_in, mut pot) = (list(&c["stacks"]), list(&c["put_in"]), units(&c["dead"]));
        let n = behind.len();
        // A pot after the flop is raked always: the rules that spare one belong to hands before it.
        let left = c["folded"].as_array().unwrap().iter().filter(|x| *x == false).count();
        let r = &c["rake"];
        if r["no_flop_no_drop"] == true && c["flop"] == false || r["on_folds"] == false && left == 1 {
            before_the_flop += 1;
            continue;
        }
        // Nobody can fold who has put in the most: he faces no bet. (Drawn ends where all who did have folded.)
        let most = |out: bool| (0..n).filter(|&p| (c["folded"][p] == true) == out).map(|p| put_in[p]).max().unwrap_or(0);
        if most(true) > most(false) {
            cannot_be += 1;
            continue;
        }
        met.insert(n);
        if let Some(seat) = c["table_ante"]["seat"].as_u64() {
            let ante = units(&c["table_ante"]["chips"]);
            behind[seat as usize] -= ante;
            pot += ante;
        }
        let rake = c["rake"].as_object().map(|r| RakeRule { fraction: r["fraction"].as_f64().unwrap(), cap: r["cap"].as_f64().map_or(i64::MAX / 4, |x| (x * PARTS).round() as i64) });
        let model = PayoffModel::new(Arc::new(Chips), (0..n).collect(), behind, pot, Default::default(), rake, PARTS as i64).unwrap();
        let folded: Vec<bool> = c["folded"].as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect();
        // (1 is the best hand there; the larger the better here.)
        let strength: Vec<Option<u32>> = c["hands"].as_array().unwrap().iter().map(|h| h.as_u64().map(|h| 1000 - h as u32)).collect();
        let (end, taken) = model.end_state(&EndKey { invested: put_in, folded }, &strength);
        let near = |a: i64, b: f64| (a as f64 / PARTS - b).abs() < 1e-4;
        let after: Vec<f64> = c["after"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let out: Vec<(usize, Vec<usize>)> = end.busted_by.iter().enumerate().filter_map(|(p, b)| Some((p, b.clone()?))).collect();
        let theirs: Vec<(usize, Vec<usize>)> =
            c["busted"].as_array().unwrap().iter().map(|b| (b["seat"].as_u64().unwrap() as usize, b["by"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect())).collect();
        if !end.stacks.iter().zip(&after).all(|(a, b)| near(*a, *b)) || !near(taken, c["taken"].as_f64().unwrap()) || out != theirs {
            wrong.push(format!("{}: {:?} for {after:?}, rake {taken}, out {out:?} for {theirs:?}", c["note"], end.stacks.iter().map(|x| *x as f64 / PARTS).collect::<Vec<_>>()));
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), cases.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
    assert!(cases.len() - before_the_flop - cannot_be > 300, "{before_the_flop} and {cannot_be} left out");
    assert_eq!(met.into_iter().collect::<Vec<_>>(), [4, 5, 6, 7, 8, 9]);
}
