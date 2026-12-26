//! HRC's estimate of the time left of a run with a target for the
//! convergence indicator. `tests/data/time_left.jsonl` holds steps of HRC's
//! own tracker (`mq`) and progress listener, recorded with
//! `re/harness/compare_eta.py --save`; the port must come to the same
//! samples, speed, progress, time of arrival and status line.

#[path = "common/time_left.rs"]
mod time_left;

#[test]
fn time_left_as_hrc_estimates_it() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/time_left.jsonl");
    let text = std::fs::read_to_string(path).unwrap();
    let found = time_left::replay(text.lines().map(str::to_string));
    assert!(found.differences.is_empty(), "{:#?}", found.differences);
    assert!(
        found.compared >= 150 && found.compared == found.equal,
        "{found:?}"
    );
    // The recording has every kind of status line.
    for kind in ["none", "<1min", "minutes", "hours"] {
        assert!(
            found.texts.get(kind).is_some_and(|&n| n > 0),
            "no step with ETA {kind}: {:?}",
            found.texts
        );
    }
    assert!(found.waits > 0 && found.estimates > 100, "{found:?}");
}
