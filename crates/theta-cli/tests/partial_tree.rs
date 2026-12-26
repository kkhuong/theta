//! `pie nash` and `pie load` give the whole tree by default and part of it with --show-open,
//! --show-selected, --show-depth or --summary-only.

use serde_json::Value;
use std::process::Command;

fn pie(args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_theta")).args(args).arg("--json").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    value.get("result").cloned().unwrap_or(value)
}

fn decisions(result: &Value) -> Vec<String> {
    result["nodes"].as_array().unwrap().iter().map(|n| n["path"].to_string()).collect()
}

#[test]
fn whole_or_part_of_the_tree() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/selfplay_3way_pko.hrcz");
    let whole = pie(&["load", file]);
    assert!(whole.get("selection").is_none());
    let all = decisions(&whole);
    assert!(all.len() > 3);

    let summary = pie(&["load", file, "--summary-only"]);
    assert_eq!(decisions(&summary), all[..1]);
    assert_eq!(summary["selection"]["decisions"].as_u64(), Some(all.len() as u64));
    assert_eq!(summary["ev"], whole["ev"]);

    let open = pie(&["load", file, "--show-open", "0"]);
    let got = decisions(&open);
    assert!(got.len() > 1 && got.len() < all.len());
    // Every node is the whole result's node.
    for node in open["nodes"].as_array().unwrap() {
        assert!(whole["nodes"].as_array().unwrap().contains(node));
    }

    let deeper = pie(&["load", file, "--show-open", "0", "--show-depth", "9"]);
    assert_eq!(decisions(&deeper), all);

    let picked = pie(&["load", file, "--show-selected", "3"]);
    assert_eq!(decisions(&picked).len(), 2);

    let nash = pie(&["nash", "--stacks", "1500,1200,900", "--blinds", "100,50,0", "--show-open", "0"]);
    assert!(nash["selection"]["decisions"].as_u64().unwrap() as usize >= decisions(&nash).len());
}

#[test]
fn mystery_bounties_are_knockouts_of_the_average_envelope() {
    let base = ["nash", "--stacks", "2000,1500,1000", "--blinds", "100,50,10", "--ante-type", "regular", "--icm", "50,30,20"];
    let mystery = pie(&[&base[..], &["--mystery", "300,10"]].concat());
    let knockout = pie(&[&base[..], &["--bounty", "30"]].concat());
    assert_eq!(mystery["ev"], knockout["ev"]);
    assert_eq!(mystery["nodes"], knockout["nodes"]);
}
