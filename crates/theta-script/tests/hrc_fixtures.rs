//! Replays what HRC itself did with the test scripts in `tests/scripts`
//! (`re/harness/gen_script_fixtures.py` records it through HRC's GraalJS
//! bridge and tree builder): the trees must be identical, the values of the
//! context API equal, and a script HRC refuses must be refused.

mod common;

use common::{lines, script_tree, setup};
use serde_json::Value;
use theta_preflop::tree::custom;
use theta_script::Script;

fn strings(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect()
}

fn check_trees(fixture: &str) -> usize {
    let mut total = 0;
    for (i, case) in lines(fixture).iter().enumerate() {
        let (input, hrc) = (&case["input"], &case["hrc"]);
        let (decisions, ends) = script_tree(input)
            .unwrap()
            .unwrap_or_else(|e| panic!("{fixture} case {i}: {e}"));
        let wanted = strings(&hrc["decisions"]);
        for (j, (got, want)) in decisions.iter().zip(&wanted).enumerate() {
            assert_eq!(got, want, "{fixture} case {i}, decision {j}");
        }
        assert_eq!(
            decisions.len(),
            wanted.len(),
            "{fixture} case {i}: number of decisions"
        );
        assert_eq!(
            ends as u64,
            hrc["ends"].as_u64().unwrap(),
            "{fixture} case {i}: number of ends"
        );
        total += decisions.len();
    }
    total
}

#[test]
fn trees_of_the_test_scripts() {
    assert!(check_trees("tree_positions.jsonl") > 500);
    assert!(check_trees("tree_potmath.jsonl") > 500);
    assert!(check_trees("tree_history.jsonl") > 500);
}

/// `api_probe.js` reads every method of the context, the pot state and the
/// actions, with ordinary and odd arguments, at decisions spread over a tree.
#[test]
fn context_api_values() {
    let mut compared = 0;
    for (i, case) in lines("context_api.jsonl").iter().enumerate() {
        let (input, hrc) = (&case["input"], &case["hrc"]);
        let setup = setup(input);
        let rules = common::rules(input).unwrap().unwrap();
        let prober = Script::load("").unwrap();
        let function = input["probeEach"].as_str().unwrap();
        let mut probes = Vec::new();
        let mut visit = |pos: &theta_preflop::betting::Position| {
            probes.push(prober.eval_with_context(pos, function).unwrap())
        };
        let tree = custom::decisions_with(
            &setup,
            common::max_active(input, &setup),
            &rules.tree_rules(),
            &rules.postflop_rules(),
            common::limit(input),
            &mut visit,
        );
        rules.check().unwrap();
        let (decisions, _) = tree.unwrap();
        assert_eq!(decisions, strings(&hrc["decisions"]), "case {i}: tree");
        for probe in hrc["probes"].as_array().unwrap() {
            let at = probe[0].as_u64().unwrap() as usize;
            let want: Vec<Value> = serde_json::from_str(probe[1].as_str().unwrap()).unwrap();
            let got: Vec<Value> = serde_json::from_str(&probes[at]).unwrap();
            assert_eq!(got.len(), want.len());
            for (k, (g, w)) in got.iter().zip(&want).enumerate() {
                assert_eq!(
                    g, w,
                    "case {i}, decision {} ({}), value {k}",
                    at, decisions[at]
                );
                compared += 1;
            }
        }
    }
    assert!(compared > 2000, "{compared} values compared");
}

/// Scripts that return odd values, lack functions, throw, or are written
/// in unusual ways: HRC's verdict (builds a tree, or fails) is ours, and
/// where it builds one the trees agree.
#[test]
fn odd_scripts_get_hrcs_verdict() {
    let (mut refused, mut built) = (0, 0);
    for case in lines("odd_scripts.jsonl") {
        let (input, hrc) = (&case["input"], &case["hrc"]);
        let name = input["name"].as_str().unwrap();
        let result = script_tree(input).unwrap();
        match hrc.get("error") {
            Some(message) => {
                let ours = result.err().unwrap_or_else(|| {
                    panic!("{name}: HRC fails with {message}, the port builds a tree")
                });
                assert!(!ours.to_string().is_empty());
                refused += 1;
            }
            None => {
                let (decisions, _) = result
                    .unwrap_or_else(|e| panic!("{name}: HRC builds a tree, the port fails: {e}"));
                let wanted = strings(&hrc["decisions"]);
                assert_eq!(
                    &decisions[..wanted.len().min(decisions.len())],
                    &wanted[..],
                    "{name}"
                );
                built += 1;
            }
        }
    }
    assert!(
        refused > 40 && built > 30,
        "{refused} refused, {built} built"
    );
}
