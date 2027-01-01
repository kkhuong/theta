//! Replays what HRC itself did with the test scripts in `tests/scripts`
//! (`re/harness/gen_script_fixtures.py` records it through HRC's GraalJS
//! bridge and tree builder): the trees must be identical, the values of the
//! context API equal, and a script HRC refuses must be refused.
//!
//! A case with `theta` for `hrc` is Theta's own answer where HRC is wrong: `differs_from_hrc` names why, by the entries of
//! docs/reference/hrc-differences.md. `GOLDEN_UPDATE=1` records it for every case that differs from its recording; the test
//! then fails until the reason is named.

mod common;

use common::{lines, script_tree, setup};
use serde_json::{json, Value};
use theta_preflop::tree::custom;
use theta_runtime::recordings::{is_thetas_own, DIFFERS_FROM_HRC};
use theta_script::Script;

/// Compares every case of a fixture with `ours` of its input. The answers, for what else a test asks of them.
fn check(fixture: &str, ours: impl Fn(&Value, &Value) -> Value) -> Vec<Value> {
    let (mut lines, mut wrong, mut answers) = (vec![], vec![], vec![]);
    for (i, case) in common::lines(fixture).into_iter().enumerate() {
        let what = format!("{fixture} case {i}");
        let want = &case[if is_thetas_own(&case, &what) { "theta" } else { "hrc" }];
        let got = ours(&case["input"], want);
        if let Some(d) = differ(&got, want, "") {
            wrong.push(format!("{what}{d}"));
            lines.push(json!({"input": case["input"], "theta": got, DIFFERS_FROM_HRC: case.get(DIFFERS_FROM_HRC).unwrap_or(&json!([]))}));
        } else {
            lines.push(case);
        }
        answers.push(got);
    }
    if !wrong.is_empty() && std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1") {
        std::fs::write(common::fixture(fixture), lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    answers
}

/// The first place two answers differ.
fn differ(ours: &Value, want: &Value, at: &str) -> Option<String> {
    match (ours, want) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).enumerate().find_map(|(i, (a, b))| differ(a, b, &format!("{at}[{i}]"))),
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => a.iter().find_map(|(k, v)| differ(v, &b[k], &format!("{at}.{k}"))),
        _ => (ours != want).then(|| format!("{at}: {ours} for {want}")),
    }
}

fn check_trees(fixture: &str) -> usize {
    let trees = check(fixture, |input, _| {
        let (decisions, ends) = script_tree(input).unwrap().unwrap_or_else(|e| panic!("{fixture}: {e}"));
        json!({"decisions": decisions, "ends": ends})
    });
    trees.iter().map(|t| t["decisions"].as_array().unwrap().len()).sum()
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
    let answers = check("context_api.jsonl", |input, want| {
        let setup = setup(input);
        let prober = Script::load("").unwrap();
        let walk = |visit: &mut dyn FnMut(&theta_preflop::betting::Position)| {
            let rules = common::rules(input).unwrap().unwrap();
            let tree = custom::decisions_with(&setup, common::max_active(input, &setup), &rules.tree_rules(), &rules.postflop_rules(), common::limit(input), &mut *visit);
            rules.check().unwrap();
            tree
        };
        let (decisions, ends) = walk(&mut |_| ()).unwrap();
        // (Among the odd arguments are sizing hints that no tree may ask for: the values are read, the walk that asked is refused.)
        let mut probes = vec![];
        let asked = walk(&mut |pos| probes.push(prober.eval_with_context(pos, input["probeEach"].as_str().unwrap()).unwrap()));
        assert!(asked.unwrap_err().contains("a geometric sizing hint must be a positive pot fraction"));
        let at = |p: &Value| json!([p[0], probes[p[0].as_u64().unwrap() as usize]]);
        json!({"probes": want["probes"].as_array().unwrap().iter().map(at).collect::<Vec<_>>(), "decisions": decisions, "ends": ends})
    });
    let values: usize = answers.iter().flat_map(|a| a["probes"].as_array().unwrap()).map(|p| serde_json::from_str::<Vec<Value>>(p[1].as_str().unwrap()).unwrap().len()).sum();
    assert!(values > 2000, "{values} values compared");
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
                assert!(!ours.is_empty());
                refused += 1;
            }
            None => {
                let (decisions, _) = result
                    .unwrap_or_else(|e| panic!("{name}: HRC builds a tree, the port fails: {e}"));
                let wanted: Vec<&str> = hrc["decisions"].as_array().unwrap().iter().map(|d| d.as_str().unwrap()).collect();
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
