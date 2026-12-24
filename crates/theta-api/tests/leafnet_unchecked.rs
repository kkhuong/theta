//! `nash` with the tournament leaf net says where the net was never checked against exact flop solves (other tables,
//! bounties), and says nothing where it was (single-table ICM and FGS).

use serde_json::{json, Value};

fn warnings(equity: Value, postflop: Value) -> Vec<String> {
    let args = json!({"stacks": [15, 20, 25], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
        "engine": "monte_carlo", "iterations": 2000, "seed": 7, "threads": 1, "tree": {"type": "general"}, "equity": equity, "postflop": postflop});
    let out = theta_api::call("nash", &args).unwrap().json;
    assert!(out["realization"].is_object());
    let list = out["warnings"].as_array().cloned().unwrap_or_default();
    list.iter().filter(|w| w["code"] == "leafnet_unchecked").map(|w| w["message"].as_str().unwrap().to_string()).collect()
}

#[test]
#[cfg_attr(miri, ignore = "preflop solves")]
fn the_tournament_net_warns_with_other_tables_and_bounties() {
    let net = |icm: bool| json!({"type": "leafnet", "rounds": 1, "round_iterations": 2000, "cache_dir": "", "icm": icm});
    let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
    let ko = json!({"type": "knockout", "amount": 5});
    let mtt = json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [9, 25, 18]});
    let (mut icm_ko, mut mtt_ko) = (icm.clone(), mtt.clone());
    icm_ko["bounty"] = ko.clone();
    mtt_ko["bounty"] = ko;
    let says = |what: &str| vec![format!("Tournament leaf net: not yet checked against exact solves with {what}.")];
    assert_eq!(warnings(icm, net(true)), Vec::<String>::new());
    assert_eq!(warnings(icm_ko, net(true)), says("bounties"));
    assert_eq!(warnings(mtt.clone(), net(true)), says("other tables"));
    assert_eq!(warnings(mtt_ko, net(true)), says("other tables and bounties"));
    // The chip net is another model: not this warning's business.
    assert_eq!(warnings(mtt, net(false)), Vec::<String>::new());
}
