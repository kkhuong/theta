//! Replays the cases HRC's own classes answered (`re/harness/run_lib.sh`,
//! saved by `re/harness/compare_lib.py --save`): `tests/data/*.jsonl` holds
//! one `{"case": .., "hrc": ..}` per line, and this crate must give the same
//! answer, character for character and bit for bit.

mod common;

use serde_json::Value;

#[test]
fn hrc_fixtures() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let (mut cases, mut skipped) = (0, 0);
    for file in files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "jsonl"))
    {
        for (n, line) in std::fs::read_to_string(file).unwrap().lines().enumerate() {
            let entry: Value = serde_json::from_str(line).unwrap();
            let case = &entry["case"];
            // Three-way pots need 3wh.dat, which is not in the repository.
            if case["op"] == "hand"
                && case["stacks"].as_array().unwrap().len() > 2
                && theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_err()
            {
                skipped += 1;
                continue;
            }
            let mut expected = entry["hrc"].clone();
            common::normalise(&mut expected);
            let got = common::run_case(case, false);
            if got != expected {
                let (g, e) = (got.as_object().unwrap(), expected.as_object().unwrap());
                for (k, v) in e {
                    if g.get(k) != Some(v) {
                        panic!(
                            "{}:{} case {case}\n key {k}\n  hrc  {v}\n  port {:?}",
                            file.display(),
                            n + 1,
                            g.get(k)
                        );
                    }
                }
                panic!(
                    "{}:{} case {case}: extra keys in {got}",
                    file.display(),
                    n + 1
                );
            }
            cases += 1;
        }
    }
    assert!(cases > 0, "no fixtures in {}", dir.display());
    eprintln!("{cases} cases identical to HRC, {skipped} skipped");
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
