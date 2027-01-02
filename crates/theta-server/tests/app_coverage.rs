//! The app has what the API has: every operation and argument of the schema has a line in `tests/data/app_coverage.tsv`
//! that names its place in the app or says why it is not there. Runs `tests/app_coverage.mjs` in node; skipped with a
//! notice when node is missing. The list as Markdown: `node tests/app_coverage.mjs OPS_JSON web/app/js tests/data/app_coverage.tsv --markdown`
//! (OPS_JSON from `theta ops --json`).

use std::path::Path;
use std::process::Command;

/// What the checker says about a table: its output, and whether it passed. None: node is not installed.
fn check(table: &str) -> Option<(String, bool)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = theta_runtime::tempdir::TempDir::new("app-coverage");
    let (ops, tsv) = (dir.join("ops.json"), dir.join("table.tsv"));
    let list: Vec<_> = theta_api::operations().iter().map(|o| serde_json::json!({"name": o.name, "input_schema": o.input_schema})).collect();
    std::fs::write(&ops, serde_json::json!({ "operations": list }).to_string()).unwrap();
    std::fs::write(&tsv, table).unwrap();
    match Command::new("node").arg(here.join("tests/app_coverage.mjs")).arg(&ops).arg(here.join("web/app/js")).arg(&tsv).output() {
        Ok(o) => Some((String::from_utf8_lossy(&o.stderr).into_owned(), o.status.success())),
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

const TABLE: &str = include_str!("data/app_coverage.tsv");

#[test]
fn every_operation_and_argument_has_a_place_in_the_app_or_a_reason() {
    if let Some((said, ok)) = check(TABLE) {
        assert!(ok, "{said}");
    }
}

/// The check can fail: a line taken out, a word the app does not hold, a name the schema does not have.
#[test]
fn a_missing_line_a_false_place_and_an_old_name_fail() {
    let without: String = TABLE.lines().filter(|l| !l.starts_with("postflop_solve.pot\t")).map(|l| format!("{l}\n")).collect();
    let without_value: String = TABLE.lines().filter(|l| !l.starts_with("library_spots.kind=vs_5bet\t")).map(|l| format!("{l}\n")).collect();
    let cases = [
        (without_value, "library_spots.kind: the app never sends its value \"vs_5bet\""),
        (without, "postflop_solve.pot: no line"),
        (TABLE.replace("postflop_solve.pot\tapp\tpostflop/setup.js", "postflop_solve.pot\tapp\tpostflop/setup.js#no_such_word"), "does not send \"no_such_word\""),
        (format!("{TABLE}postflop_solve.gone\tout\tx\n"), "postflop_solve.gone: in the table, not in the schema"),
    ];
    for (table, want) in cases {
        let Some((said, ok)) = check(&table) else { return };
        assert!(!ok && said.contains(want), "wanted \"{want}\", got: {said}");
    }
}
