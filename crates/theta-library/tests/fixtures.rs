//! Replays recorded cases: `tests/data/*.jsonl` holds one `{"case": .., "hrc": ..}` per line, answered by HRC's own
//! classes (`re/harness/run_lib.sh`, saved by `re/harness/compare_lib.py --save`), or `{"case": .., "theta": ..,
//! "differs_from_hrc": ..}` where HRC is wrong, with the names of the differences (docs/reference/hrc-differences.md). This crate
//! must give the same answer, character for character and bit for bit.
//!
//! `GOLDEN_UPDATE=1` records theta's answer for every case that differs from its recording; the test then fails until
//! the case's `differs_from_hrc` names why HRC is wrong there.

mod common;

use theta_runtime::recordings::Cases;

#[test]
fn recorded_cases() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut cases = 0;
    for file in std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()) {
        let answers = Cases::read(file).check(|entry, recorded| {
            let case = &entry["case"];
            // Three-way pots need the three-way table, which a checkout may lack.
            if case["op"] == "hand"
                && case["stacks"].as_array().unwrap().len() > 2
                && theta_preflop::preflop3::table().is_err()
            {
                eprintln!("no three-way table: {case} skipped");
                return recorded.clone();
            }
            let ours = common::run_case(case, false);
            let mut expected = recorded.clone();
            common::normalise(&mut expected);
            if ours == expected {
                recorded.clone()
            } else {
                ours
            }
        });
        cases += answers.len();
    }
    assert!(cases > 0, "no fixtures in {}", dir.display());
}

#[test]
fn builtin_structures() {
    // HRC's structures.json is not in the repository.
    let Ok(lib) = theta_library::structure::builtin() else {
        return;
    };
    assert_eq!(lib.structure_count(), 15);
    for (path, s) in lib.list() {
        let e = theta_library::structure::StructureEditor::from_structure(s).unwrap();
        assert_eq!(e.verify().unwrap(), None, "{path}");
        assert_eq!(e.payouts().unwrap(), s.payouts().unwrap(), "{path}");
    }
}
