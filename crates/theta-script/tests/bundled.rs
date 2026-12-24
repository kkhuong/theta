//! HRC's own four scripts, run by this crate's engine, against the native
//! ports of them in `theta_preflop::tree`: for random hands and settings
//! (`re/harness/compare_script.py --random N --native --cases ..` wrote the
//! inputs) both must build the same tree. The scripts are HRC's and not in
//! the repository; without `re/extracted` the test does nothing.

mod common;

use common::{lines, native, script_tree, setup};
use theta_preflop::tree::custom;

#[test]
fn scripts_and_native_ports_build_the_same_trees() {
    let cases = lines("bundled_cases.jsonl");
    let (mut compared, mut decisions) = (0, 0);
    for (i, input) in cases.iter().enumerate() {
        let Some(scripted) = script_tree(input) else {
            eprintln!("skipped: HRC's scripts are not in re/extracted");
            return;
        };
        let setup = setup(input);
        let (rules, postflop) = (native::tree_rules(input), native::postflop_rules(input));
        let native = custom::decisions(
            &setup,
            common::max_active(input, &setup),
            &rules,
            &postflop,
            common::limit(input),
        );
        match (scripted, native) {
            (Ok(a), Ok(b)) => {
                for (j, (x, y)) in a.0.iter().zip(&b.0).enumerate() {
                    assert_eq!(
                        x, y,
                        "case {i}, decision {j}: script (left) and native rules (right)\n{input}"
                    );
                }
                assert_eq!(
                    (a.0.len(), a.1),
                    (b.0.len(), b.1),
                    "case {i}: tree sizes\n{input}"
                );
                decisions += a.0.len();
            }
            (a, b) => panic!(
                "case {i}: script {:?}, native {:?}\n{input}",
                a.err(),
                b.err()
            ),
        }
        compared += 1;
    }
    assert!(
        compared > 200 && decisions > 20_000,
        "{compared} trees, {decisions} decisions"
    );
}
