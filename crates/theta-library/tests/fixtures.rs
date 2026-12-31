//! Replays recorded cases: `tests/data/*.jsonl` holds one `{"case": .., "hrc": ..}` per line, answered by HRC's own
//! classes (`re/harness/run_lib.sh`, saved by `re/harness/compare_lib.py --save`), or `{"case": .., "theta": ..,
//! "differs": ..}` where HRC is wrong, with the names of the differences (docs/reference/hrc-differences.md). This crate
//! must give the same answer, character for character and bit for bit.
//!
//! `GOLDEN_UPDATE=1` records theta's answer for every case that differs from its recording; the test then fails until
//! the case's `differs` names why HRC is wrong there.

mod common;

use serde_json::{json, Value};

#[test]
fn recorded_cases() {
    let differences = include_str!("../../../docs/reference/hrc-differences.md");
    let update = std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let (mut cases, mut problems) = (0, Vec::new());
    for file in std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()) {
        let mut lines = Vec::new();
        for (n, line) in std::fs::read_to_string(&file).unwrap().lines().enumerate() {
            let entry: Value = serde_json::from_str(line).unwrap();
            let case = &entry["case"];
            let at = format!("{}:{} case {case}", file.display(), n + 1);
            // Three-way pots need the three-way table, which a checkout may lack.
            if case["op"] == "hand"
                && case["stacks"].as_array().unwrap().len() > 2
                && theta_preflop::preflop3::table(theta_preflop::compat::Compat::Fixed).is_err()
            {
                eprintln!("no three-way table: {at} skipped");
                lines.push(line.to_string());
                continue;
            }
            let own = entry.get("theta");
            if own.is_some() {
                let named = entry["differs"].as_array().unwrap();
                assert!(
                    !named.is_empty(),
                    "{at}: why HRC is wrong here is not named"
                );
                for name in named.iter().map(|e| e.as_str().unwrap()) {
                    assert!(
                        differences.contains(&format!("**{name}**")),
                        "{at}: no entry \"{name}\" in hrc-differences.md"
                    );
                }
            }
            let mut expected = own.unwrap_or(&entry["hrc"]).clone();
            common::normalise(&mut expected);
            let got = common::run_case(case, false);
            cases += 1;
            if got == expected {
                lines.push(line.to_string());
                continue;
            }
            let (g, e) = (got.as_object().unwrap(), expected.as_object().unwrap());
            for key in e.keys().chain(g.keys().filter(|k| !e.contains_key(*k))) {
                if g.get(key) != e.get(key) {
                    problems.push(format!(
                        "{at}\n key {key}\n  recorded {:?}\n  theta    {:?}",
                        e.get(key),
                        g.get(key)
                    ));
                }
            }
            let differs = entry.get("differs").cloned().unwrap_or_else(|| json!([]));
            lines.push(json!({"case": case, "theta": got, "differs": differs}).to_string());
        }
        if update {
            std::fs::write(&file, lines.join("\n") + "\n").unwrap();
        }
    }
    assert!(cases > 0, "no fixtures in {}", dir.display());
    assert!(
        problems.is_empty(),
        "{} differences:\n{}",
        problems.len(),
        problems.join("\n")
    );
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
