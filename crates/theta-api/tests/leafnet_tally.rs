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

/// A failed spot reaches the ledger and the run's own count, is not handed out again, and the numbers the run did not
/// get to are free as soon as the feed is dropped (the generator drops it before `finish` ends the process).
#[test]
fn a_failed_spot_goes_to_the_ledger_and_the_tally() {
    use theta_ledger::{Feed, Ledger, Worker};
    let path = out("ledger");
    let log = format!("{path}.ledger");
    std::fs::remove_file(&log).ok();
    // Env is process-wide: the only test here that sets LEDGER.
    std::env::set_var("LEDGER", &log);
    std::env::set_var("LEDGER_BLOCK", "4");
    let mut feed = Some(Feed::from_env("hu", 100, std::path::Path::new(&path), "n").unwrap().unwrap());
    std::env::remove_var("LEDGER");
    std::env::remove_var("LEDGER_BLOCK");
    let mut t = Tally::new(&path, 0.02);
    let mut next = |feed: &mut Option<Feed>| feed.as_mut().unwrap().next_spot().unwrap() as usize;
    let a = next(&mut feed);
    feed.as_mut().unwrap().done(a as u64);
    t.written += 1;
    let b = next(&mut feed);
    assert!(!t.fail(feed.as_mut(), b, "no curve"));
    assert_eq!((a, b, t.written, t.skipped), (100, 101, 1, 1));
    drop(feed);
    let skipped = format!("{path}.skipped");
    assert_eq!(spots::numbers_in(&skipped).into_iter().collect::<Vec<_>>(), vec![101]);
    let mut l = Ledger::open(&log).unwrap();
    let d = &l.state().datasets["hu"];
    assert!(d.done.contains(100) && d.failed[&101].1 == "no curve" && !d.failed.contains_key(&102));
    let who = Worker { worker: "next".into(), machine: "m".into() };
    let lease = l.claim("hu", 2, &who, 60.0, theta_ledger::now()).unwrap().unwrap();
    assert_eq!(lease.ranges, vec![(102, 104)]);
    std::fs::remove_file(skipped).unwrap();
    std::fs::remove_file(log).ok();
}
