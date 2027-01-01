//! The app's position names (`web/app/js/positions.js`) are the solver's (theta-cards `positions`): the lists, the tables of every size, the
//! seats and the order after the flop. Skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_preflop::positions::{names, our_button, Position, GROUPS, NAMES};

#[test]
fn the_apps_names_are_the_solvers() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/app/js/positions.js");
    let script = "const p = await import(process.argv[1]); const all = f => [2, 3, 4, 5, 6, 7, 8, 9].map(f); const dead = [false, true];
        console.log(JSON.stringify({ seats: p.SEATS, groups: p.GROUPS, tables: all(p.seatLabels), after: [null, 2, 8].map(n => p.SEATS.map(x => p.afterFlop(x, n))),
          at: all(n => dead.map(d => Array.from({ length: n }, (_, s) => p.positionOf(s, n, d)))),
          places: all(n => dead.map(d => p.SEATS.map(x => Math.max(-1, p.seatOf(x, n, d))))), named: ['BU', 'BTN', 'U8', 'UTG', ''].map(p.positionNamed) }));";
    let url = format!("file://{}", file.display());
    let out = match Command::new("node").args(["--input-type=module", "-e", script, &url]).output() {
        Ok(o) => o,
        Err(e) => return eprintln!("skipped: node is not installed ({e})"),
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let app: Value = serde_json::from_slice(&out.stdout).unwrap();
    let sizes = || 2..=9usize;
    // (Two-handed nobody asks for a dead small blind: the app has the small blind's seat either way.)
    let at = |s, n, dead| Position::at(s, n, dead && n > 2);
    let by = |f: &dyn Fn(usize, bool) -> Value| sizes().map(|n| json!([f(n, false), f(n, true)])).collect::<Vec<_>>();
    let place = |p: Position, n: usize, dead: bool| (0..n).find(|&s| at(s, n, dead) == Some(p) || (n == 2 && s == 0 && p == Position::BTN)).map_or(-1, |s| s as i64);
    assert_eq!(app["seats"], json!(NAMES));
    assert_eq!(app["groups"], json!(GROUPS));
    assert_eq!(app["tables"], json!(sizes().map(names).collect::<Vec<_>>()));
    assert_eq!(app["after"], json!([None, Some(2), Some(8)].map(|dealt_in| Position::ALL.map(|p| p.after_flop(dealt_in)))));
    assert_eq!(app["at"], json!(by(&|n, dead| json!((0..n).map(|s| at(s, n, dead).map(Position::name)).collect::<Vec<_>>()))));
    assert_eq!(app["places"], json!(by(&|n, dead| json!(Position::ALL.map(|p| place(p, n, dead))))));
    assert_eq!(app["named"], json!(["BU", "BTN", "U8", "UTG", ""].map(|x| Position::of(our_button(x)).map(Position::name))));
}
