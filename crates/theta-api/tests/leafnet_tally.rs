//! The leaf-net generators' failed spots (examples/leafnet_spots `Tally`): recorded, and too many of them stop the run.

#[path = "../examples/leafnet_spots/mod.rs"]
#[allow(dead_code)]
mod spots;
use spots::Tally;

fn out(name: &str) -> String {
    let p = std::env::temp_dir().join(format!("theta-tally-{}-{name}.jsonl", std::process::id()));
    std::fs::remove_file(format!("{}.skipped", p.display())).ok();
    p.display().to_string()
}

#[test]
fn a_run_like_the_one_that_lost_29_of_48_spots_stops_at_the_third() {
    let path = out("many");
    let mut t = Tally::new(&path, 0.02);
    assert!(!t.skip(3_000_000, "start stacks"));
    t.written += 1;
    assert!(!t.skip(3_000_004, "start stacks"));
    assert!(t.skip(3_000_012, "start stacks"), "three failures of four spots did not stop the run");
    assert!(t.too_many());
    let f = format!("{path}.skipped");
    let n: Vec<usize> = spots::numbers_in(&f).into_iter().collect();
    assert_eq!(n.len(), 3);
    std::fs::remove_file(f).unwrap();
}

#[test]
fn a_rare_failure_is_recorded_but_does_not_end_the_run() {
    let path = out("few");
    let mut t = Tally::new(&path, 0.02);
    t.written = 400;
    for n in 0..8 {
        assert!(!t.skip(n, "x"), "stopped at {n}");
    }
    assert!(!t.too_many()); // 8 of 408
    assert!(t.skip(8, "x")); // 9 of 409 is over 2 %
    std::fs::remove_file(format!("{path}.skipped")).unwrap();
    // One failure in a run of one spot: the run ends with an error.
    let mut one = Tally::new(&path, 0.02);
    assert!(!one.skip(1, "x"));
    assert!(one.too_many());
    std::fs::remove_file(format!("{path}.skipped")).unwrap();
}
