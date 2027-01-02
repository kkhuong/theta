//! The "Bunching" tab of HRC's node dialog, replayed on
//! `tests/data/pio/odd_chips.hrcz`. `tests/data/bunching_odd_chips.json`
//! holds, for six nodes and generator states, what HRC's own classes give
//! (`re/harness/compare_bunching.py --file .. --save`, `BunchingHarness.java`):
//! the table as its label provider prints it, the counters, and the chart
//! values in the panel's order (ace first; the port lists deuce first).

mod bunching_panel;

use theta_runtime::recordings::Cases;

#[test]
fn equals_hrc() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let hand = format!("{dir}/pio/odd_chips.hrcz");
    let answers = Cases::read(format!("{dir}/bunching_odd_chips.json")).check(|case, want| bunching_panel::panel(&hand, case, want));
    assert!(answers.iter().filter(|a| a.get("steps").is_some()).count() >= 4);
}
