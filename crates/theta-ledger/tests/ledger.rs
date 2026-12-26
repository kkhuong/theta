//! Ledger tests: claim, lease expiry, reclaim, done / failed / skipped, release, compaction, torn lines, reconcile with
//! duplicates and gaps, the worker feed, several processes claiming at once, and a worker killed mid-block.
//! Workers are tiny synthetic processes (this test binary run again on one test), never a solver.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use theta_ledger::reconcile::reconcile;
use theta_ledger::{now, Feed, Ledger, Worker};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!(
            "theta-ledger-test-{tag}-{}-{}",
            std::process::id(),
            (now() * 1e6) as u64
        ));
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn w(name: &str) -> Worker {
    Worker {
        worker: name.into(),
        machine: "test".into(),
    }
}

fn nums(r: &[(u64, u64)]) -> Vec<u64> {
    r.iter().flat_map(|&(a, b)| a..b).collect()
}

#[test]
fn claims_are_disjoint_and_lowest_first() {
    let t = Tmp::new("claim");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("hu", 100, None).unwrap();
    let a = l.claim("hu", 5, &w("a"), 60.0, 0.0).unwrap().unwrap();
    let b = l.claim("hu", 5, &w("b"), 60.0, 0.0).unwrap().unwrap();
    assert_eq!(nums(&a.ranges), (100..105).collect::<Vec<_>>());
    assert_eq!(nums(&b.ranges), (105..110).collect::<Vec<_>>());
    assert_ne!(a.id, b.id);
    // A second handle on the same file sees both leases.
    let mut l2 = Ledger::open(t.file("l.log")).unwrap();
    let c = l2.claim("hu", 3, &w("c"), 60.0, 0.0).unwrap().unwrap();
    assert_eq!(nums(&c.ranges), vec![110, 111, 112]);
    // Datasets have their own number space.
    l.define_dataset("icm", 0, Some(2)).unwrap();
    assert_eq!(
        nums(
            &l.claim("icm", 10, &w("a"), 60.0, 0.0)
                .unwrap()
                .unwrap()
                .ranges
        ),
        vec![0, 1]
    );
    assert!(
        l.claim("icm", 1, &w("a"), 60.0, 0.0).unwrap().is_none(),
        "limit reached"
    );
    assert!(l.define_dataset("hu", 7, None).is_err(), "conflicting base");
    assert!(l.claim("nope", 1, &w("a"), 60.0, 0.0).is_err());
}

#[test]
fn lease_expiry_returns_numbers_and_renew_keeps_them() {
    let t = Tmp::new("expiry");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("hu", 0, None).unwrap();
    let a = l.claim("hu", 4, &w("a"), 10.0, 100.0).unwrap().unwrap(); // expires at 110
    let b = l.claim("hu", 4, &w("b"), 10.0, 100.0).unwrap().unwrap(); // 4..8
    l.renew(b.id, 10.0, 105.0).unwrap(); // b now to 115
    l.done("hu", 0, 1, Some((a.id, 120.0))).unwrap(); // a's first spot done; a renewed to 120
                                                      // At 111: a is still held (renewed by the done), nothing of it is free.
    assert_eq!(
        nums(
            &l.claim("hu", 2, &w("c"), 10.0, 111.0)
                .unwrap()
                .unwrap()
                .ranges
        ),
        vec![8, 9]
    );
    // At 116: b expired (115), a not yet (120): b's four numbers come back first, lowest first.
    let d = l.claim("hu", 4, &w("d"), 10.0, 116.0).unwrap().unwrap();
    assert_eq!(nums(&d.ranges), vec![4, 5, 6, 7]);
    // At 125: a expired: its unfinished 1,2,3 are reclaimed; the done 0 never is.
    let e = l.claim("hu", 3, &w("e"), 10.0, 125.0).unwrap().unwrap();
    assert_eq!(nums(&e.ranges), vec![1, 2, 3]);
    let s = l.refresh().unwrap();
    assert_eq!(s.leases[&a.id].worker, "a");
    assert_eq!(s.datasets["hu"].done.len(), 1);
}

/// A look at the ledger while another process is inside its locked step: on Windows the lock is mandatory, and the read
/// failed (error 33) until 2026-12-24. The step ends only after the look has begun.
#[test]
fn a_look_during_another_writers_step_waits_for_it() {
    let t = Tmp::new("look");
    let path = t.file("l.log");
    let (mut writer, mut reader) = (Ledger::open(&path).unwrap(), Ledger::open(&path).unwrap());
    let (locked, looks) = (std::sync::Barrier::new(2), std::sync::Barrier::new(2));
    std::thread::scope(|s| {
        s.spawn(|| {
            writer
                .transact(true, |_| {
                    locked.wait();
                    looks.wait();
                    // windows: keeps the lock while the other thread looks; a look after it only makes the check weaker
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    Ok(((), vec![]))
                })
                .unwrap()
        });
        locked.wait();
        // What a plain read meets there now.
        #[cfg(windows)]
        assert_eq!(std::fs::read(&path).unwrap_err().raw_os_error(), Some(33));
        looks.wait();
        assert_eq!(reader.refresh().unwrap().gen, 1);
    });
}

#[test]
fn reclaim_mixes_gaps_and_fresh_numbers() {
    let t = Tmp::new("reclaim");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("hu", 0, None).unwrap();
    let a = l.claim("hu", 3, &w("a"), 5.0, 0.0).unwrap().unwrap();
    let _b = l.claim("hu", 3, &w("b"), 1000.0, 0.0).unwrap().unwrap();
    l.done("hu", 1, 2, None).unwrap();
    let _ = a;
    // a expired at 5: free are 0, 2 (1 is done), then fresh 6, 7.
    let c = l.claim("hu", 4, &w("c"), 10.0, 6.0).unwrap().unwrap();
    assert_eq!(nums(&c.ranges), vec![0, 2, 6, 7]);
}

#[test]
fn done_failed_skipped_and_release() {
    let t = Tmp::new("states");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("hu", 0, None).unwrap();
    l.exclude("hu", 0, 2, "old slice").unwrap();
    let a = l.claim("hu", 6, &w("a"), 1000.0, 0.0).unwrap().unwrap();
    assert_eq!(nums(&a.ranges), vec![2, 3, 4, 5, 6, 7]);
    l.done("hu", 2, 3, Some((a.id, 2000.0))).unwrap();
    l.fail("hu", 3, "solver error", "a").unwrap();
    l.skip("hu", 4, 5, "bad spot").unwrap();
    let s = l.refresh().unwrap().clone();
    assert_eq!(s.unfinished(&s.leases[&a.id]), 3); // 5, 6, 7
    l.release(a.id, 10.0).unwrap();
    // Released: 5, 6, 7 are free at once; 3 (failed), 4 (skipped), 2 (done), 0-1 (excluded) are not.
    let b = l.claim("hu", 5, &w("b"), 10.0, 11.0).unwrap().unwrap();
    assert_eq!(nums(&b.ranges), vec![5, 6, 7, 8, 9]);
    // retry returns the failed spot to the pool.
    l.retry("hu", 0, 100).unwrap();
    let c = l.claim("hu", 1, &w("c"), 10.0, 11.0).unwrap().unwrap();
    assert_eq!(nums(&c.ranges), vec![3]);
    // Done wins over a failure; failing a done spot is ignored.
    l.fail("hu", 2, "late", "a").unwrap();
    assert!(l.refresh().unwrap().datasets["hu"].failed.is_empty());
}

#[test]
fn compaction_keeps_state_and_other_handles_follow() {
    let t = Tmp::new("compact");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    let mut other = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("hu", 0, None).unwrap();
    for i in 0..50u64 {
        l.done("hu", i, i + 1, None).unwrap();
    }
    l.fail("hu", 60, "x", "a").unwrap();
    let live = l.claim("hu", 5, &w("a"), 1e12, 0.0).unwrap().unwrap(); // 50..55
    let _dead = l.claim("hu", 5, &w("b"), 1.0, 0.0).unwrap().unwrap(); // 55..60, long expired
    let before = other.refresh().unwrap().datasets["hu"].done.len();
    let (a, b) = l.compact(1000.0).unwrap();
    assert!(b < a, "snapshot is smaller: {a} -> {b}");
    // The other handle replays from the start and agrees.
    let s = other.refresh().unwrap();
    assert_eq!(s.datasets["hu"].done.len(), before);
    assert_eq!(s.datasets["hu"].failed.len(), 1);
    assert!(
        s.leases.contains_key(&live.id) && s.leases.len() == 1,
        "expired lease dropped"
    );
    // Ids stay unique after compaction.
    let c = other
        .claim("hu", 1, &w("c"), 10.0, 1000.0)
        .unwrap()
        .unwrap();
    assert!(c.id > live.id);
    assert_eq!(nums(&c.ranges), vec![55]);
}

#[test]
fn torn_last_line_is_ignored_then_cut() {
    let t = Tmp::new("torn");
    let path = t.file("l.log");
    {
        let mut l = Ledger::open(&path).unwrap();
        l.define_dataset("hu", 0, None).unwrap();
        l.done("hu", 0, 3, None).unwrap();
    }
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"{\"t\":\"done\",\"ds\":\"hu\",\"a\":3,\"b\"")
        .unwrap();
    let mut l = Ledger::open(&path).unwrap(); // a read ignores the torn line
    assert_eq!(l.state().datasets["hu"].done.len(), 3);
    l.done("hu", 5, 6, None).unwrap(); // the writer cuts it off, then appends whole lines
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.ends_with('\n') && !text.contains("\"b\"\n"), "{text}");
    let l2 = Ledger::open(&path).unwrap();
    assert_eq!(l2.state().bad_lines, 0);
    assert_eq!(l2.state().datasets["hu"].done.len(), 4);
}

fn write_jsonl(path: &Path, rows: &[(u64, f64)]) {
    let text: String = rows
        .iter()
        .map(|(n, e)| format!("{{\"n\":{n},\"flop\":\"AsKd2c\",\"exploitability_pct\":{e}}}\n"))
        .collect();
    std::fs::write(path, text).unwrap();
}

#[test]
fn reconcile_marks_done_finds_duplicates_and_gaps() {
    let t = Tmp::new("reconcile");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("hu", 100, Some(120)).unwrap();
    // Mac worker file: 100-103; pod file: 102 (a duplicate, a better solve), 104, 105, 108 (gap 106-107); 90 and 125 are outside.
    write_jsonl(
        &t.file("mac.jsonl"),
        &[(100, 1.0), (101, 1.0), (102, 1.5), (103, 1.0)],
    );
    write_jsonl(
        &t.file("pod.jsonl"),
        &[
            (102, 0.5),
            (104, 1.0),
            (105, 1.0),
            (108, 1.0),
            (90, 1.0),
            (125, 1.0),
        ],
    );
    // A torn tail and a line without a number are counted, not used.
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(t.file("pod.jsonl"))
        .unwrap();
    f.write_all(b"{\"flop\":\"x\"}\n{\"n\":109,\"fl").unwrap();
    drop(f);
    // The ledger already knows 100 (a Mac worker with the ledger finished it).
    l.done("hu", 100, 101, None).unwrap();
    let merged = t.file("merged.jsonl");
    let r = reconcile(
        &mut l,
        "hu",
        &[t.file("mac.jsonl"), t.file("pod.jsonl")],
        "n",
        "label_version",
        Some(&merged),
    )
    .unwrap();
    assert_eq!((r.files, r.lines, r.bad_lines, r.torn_tails), (2, 11, 1, 1));
    assert_eq!(r.unique, 9, "100-105, 108, and 90 and 125 outside");
    assert_eq!(r.duplicates, vec![(102, 2)]);
    assert_eq!(r.outside, vec![90, 125]);
    assert_eq!((r.newly_done, r.already_done), (6, 1)); // 101-105, 108 new; 100 already
    assert_eq!(
        r.gaps,
        vec![(106, 108)],
        "below the frontier (109): 106 and 107"
    );
    // The merged file keeps the better duplicate (0.5, from the pod) once.
    let m = std::fs::read_to_string(&merged).unwrap();
    assert_eq!(
        m.lines().filter(|l| l.starts_with("{\"n\":102,")).count(),
        1
    );
    assert!(m.contains("\"n\":102,\"flop\":\"AsKd2c\",\"exploitability_pct\":0.5"));
    assert_eq!(r.merged, Some(m.lines().count() as u64));
    // Reconciling again changes nothing.
    let r2 = reconcile(
        &mut l,
        "hu",
        &[t.file("mac.jsonl"), t.file("pod.jsonl")],
        "n",
        "label_version",
        None,
    )
    .unwrap();
    assert_eq!(r2.newly_done, 0);
}

#[test]
fn reconcile_marks_skipped_lines_skipped_not_done() {
    let t = Tmp::new("skipline");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset("three", 0, None).unwrap();
    std::fs::write(t.file("a.jsonl"), "{\"n\":0,\"exploitability_pct\":1.0}\n{\"n\":1,\"skipped\":\"900 MB over cap\"}\n{\"n\":2,\"skipped\":\"over\"}\n").unwrap();
    std::fs::write(t.file("b.jsonl"), "{\"n\":2,\"exploitability_pct\":4.0}\n").unwrap();
    let r = reconcile(
        &mut l,
        "three",
        &[t.file("a.jsonl"), t.file("b.jsonl")],
        "n",
        "label_version",
        None,
    )
    .unwrap();
    assert_eq!((r.newly_done, r.skipped), (2, 1)); // 0 and 2 (a real line beats the skipped one) done; 1 skipped
    assert!(r.gaps.is_empty(), "{:?}", r.gaps);
    let s = l.refresh().unwrap();
    assert_eq!(
        (
            s.datasets["three"].done.len(),
            s.datasets["three"].skipped.len()
        ),
        (2, 1)
    );
}

static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn feed_block_mode_skips_numbers_already_in_out() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = Tmp::new("block");
    write_jsonl(&t.file("out.jsonl"), &[(10, 1.0), (11, 1.0), (14, 1.0)]);
    // Env is process-wide: this is the only test that sets LEDGER_RANGE.
    std::env::set_var("LEDGER_RANGE", "10..16,20..22");
    let mut f = Feed::from_env("hu", 0, &t.file("out.jsonl"), "n")
        .unwrap()
        .unwrap();
    std::env::remove_var("LEDGER_RANGE");
    let mut got = vec![];
    while let Some(n) = f.next_spot() {
        got.push(n);
    }
    assert_eq!(got, vec![12, 13, 15, 20, 21]);
}

#[test]
fn feed_renews_while_working_and_releases_on_drop() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = Tmp::new("feed");
    let path = t.file("l.log");
    let mut obs = Ledger::open(&path).unwrap();
    obs.define_dataset("hu", 0, None).unwrap();
    // Not set through env: build the same feed the env path builds (a 1 s lease, renewed by the heartbeat every third of a second).
    std::env::set_var("LEDGER", &path);
    std::env::set_var("LEDGER_TTL", "1");
    std::env::set_var("LEDGER_BLOCK", "3");
    std::env::set_var("LEDGER_WORKER", "feeder");
    let mut f = Feed::from_env("hu", 0, &t.file("out.jsonl"), "n")
        .unwrap()
        .unwrap()
        .with_limit(4);
    for v in ["LEDGER", "LEDGER_TTL", "LEDGER_BLOCK", "LEDGER_WORKER"] {
        std::env::remove_var(v);
    }
    let n0 = f.next_spot().unwrap();
    f.done(n0);
    // "Work" until only the heartbeat can have renewed the lease past the end `done` gave it. A claim made just after
    // that first end (the ledger's clock is an argument) still finds the block held and gets fresh numbers, however
    // late this test's threads run.
    let until = |l: &mut Ledger| {
        l.refresh()
            .unwrap()
            .leases
            .values()
            .map(|l| l.until)
            .fold(0.0, f64::max)
    };
    let first_end = until(&mut obs);
    let waiting = std::time::Instant::now();
    while until(&mut obs) <= first_end + 0.1 {
        assert!(
            waiting.elapsed().as_secs() < 60,
            "the heartbeat never renewed the lease"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let other = obs
        .claim("hu", 3, &w("other"), 60.0, first_end + 0.1)
        .unwrap()
        .unwrap();
    assert_eq!(
        nums(&other.ranges),
        vec![3, 4, 5],
        "the feeder's 0..3 is still held"
    );
    let (n1, n2) = (f.next_spot().unwrap(), f.next_spot().unwrap());
    f.done(n1);
    f.done(n2);
    // The 4th number comes from a new block (6..9), then the limit stops the feed.
    let n3 = f.next_spot().unwrap();
    assert_eq!((n0, n1, n2, n3), (0, 1, 2, 6));
    assert!(f.next_spot().is_none());
    drop(f); // a clean stop releases the unfinished numbers (6, 7, 8) at once
    let again = obs
        .claim("hu", 3, &w("again"), 60.0, now())
        .unwrap()
        .unwrap();
    assert_eq!(nums(&again.ranges), vec![6, 7, 8]);
}

// ---------------------------------------------------------------------------------------------------------------
// Processes. A child is this test binary run on `child_worker` with LEDGER_TEST_* set; on its own that test does nothing.

fn spawn_child(
    mode: &str,
    ledger: &Path,
    out: &Path,
    extra: &[(&str, &str)],
) -> std::process::Child {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["child_worker", "--exact", "--nocapture", "--test-threads=1"])
        .env("LEDGER_TEST_MODE", mode)
        .env("LEDGER_TEST_LEDGER", ledger)
        .env("LEDGER_TEST_OUT", out)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in extra {
        c.env(k, v);
    }
    c.spawn().unwrap()
}

#[test]
fn child_worker() {
    let Ok(mode) = std::env::var("LEDGER_TEST_MODE") else {
        return;
    };
    let ledger = std::env::var("LEDGER_TEST_LEDGER").unwrap();
    let out = std::env::var("LEDGER_TEST_OUT").unwrap();
    let id = std::process::id();
    let who = Worker {
        worker: format!("child-{id}"),
        machine: "test".into(),
    };
    let mut l = Ledger::open(&ledger).unwrap();
    use std::io::Write;
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&out)
        .unwrap();
    match mode.as_str() {
        // Claim blocks of 3 until 600 numbers exist; each claimed number is appended to OUT; all marked done.
        "race" => {
            while let Some(lease) = l.claim("hu", 3, &who, 600.0, now()).unwrap() {
                for n in lease.ranges.iter().flat_map(|&(a, b)| a..b) {
                    if n >= 600 {
                        return;
                    }
                    writeln!(log, "{n}").unwrap();
                    l.done("hu", n, n + 1, Some((lease.id, now() + 600.0)))
                        .unwrap();
                }
                if lease.ranges.last().is_some_and(|r| r.1 > 600) {
                    return;
                }
            }
        }
        // Claim 10 numbers on a 4 s lease, finish 3, then hang (the parent kills it).
        "crash" => {
            let lease = l.claim("hu", 10, &who, 4.0, now()).unwrap().unwrap();
            for n in lease.ranges.iter().flat_map(|&(a, b)| a..b).take(3) {
                l.done("hu", n, n + 1, Some((lease.id, now() + 4.0)))
                    .unwrap();
            }
            writeln!(log, "ready").unwrap();
            log.flush().unwrap();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        _ => panic!("mode {mode}"),
    }
}

#[test]
fn several_processes_never_claim_a_number_twice() {
    let t = Tmp::new("race");
    let path = t.file("l.log");
    let mut l = Ledger::open(&path).unwrap();
    l.define_dataset("hu", 0, Some(600)).unwrap();
    let outs: Vec<PathBuf> = (0..6).map(|i| t.file(&format!("claimed{i}.txt"))).collect();
    let kids: Vec<_> = outs
        .iter()
        .map(|o| spawn_child("race", &path, o, &[]))
        .collect();
    for mut k in kids {
        assert!(k.wait().unwrap().success());
    }
    let mut all = vec![];
    for o in &outs {
        let text = std::fs::read_to_string(o).unwrap_or_default();
        all.extend(text.lines().map(|x| x.parse::<u64>().unwrap()));
    }
    let uniq: BTreeSet<u64> = all.iter().copied().collect();
    assert_eq!(all.len(), uniq.len(), "a number was claimed twice");
    assert_eq!(uniq, (0..600).collect::<BTreeSet<_>>(), "gap or overshoot");
    let s = l.refresh().unwrap().clone();
    assert_eq!(s.datasets["hu"].done.len(), 600);
    assert_eq!(s.bad_lines, 0);
    assert!(l.gaps("hu", None).unwrap().is_empty());
    // Six processes took leases concurrently: ids are unique (leases are a map keyed by id, so none was overwritten).
    assert!(s.leases.len() >= 600 / 3 - 10, "{} leases", s.leases.len());
}

#[test]
fn killed_worker_lease_expires_and_numbers_are_reclaimed() {
    let t = Tmp::new("crash");
    let path = t.file("l.log");
    let mut l = Ledger::open(&path).unwrap();
    l.define_dataset("hu", 0, None).unwrap();
    let flag = t.file("ready.txt");
    let mut kid = spawn_child("crash", &path, &flag, &[]);
    // Wait until the child has claimed 10 and finished 3.
    let t0 = std::time::Instant::now();
    while !std::fs::read_to_string(&flag)
        .unwrap_or_default()
        .contains("ready")
    {
        assert!(t0.elapsed().as_secs() < 60, "child never got ready");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let ready_at = now();
    // While the lease lives, a claim gets fresh numbers only.
    let early = l.claim("hu", 2, &w("early"), 60.0, now()).unwrap().unwrap();
    assert_eq!(nums(&early.ranges), vec![10, 11]);
    kid.kill().unwrap();
    kid.wait().unwrap();
    // The dead worker's lease runs out (4 s after its last done, which was before we saw "ready"), then its 7 unfinished numbers come back, lowest first.
    while now() < ready_at + 4.5 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let back = l
        .claim("hu", 7, &w("rescuer"), 60.0, now())
        .unwrap()
        .unwrap();
    assert_eq!(nums(&back.ranges), vec![3, 4, 5, 6, 7, 8, 9]);
    let s = l.refresh().unwrap();
    assert_eq!(
        s.datasets["hu"].done.len(),
        3,
        "its three finished numbers stayed done"
    );
}

#[test]
fn reconcile_keeps_label_versions_apart() {
    let t = Tmp::new("versions");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    l.define_dataset_v("hu", 0, None, Some("r16-t2-i60-abc123"))
        .unwrap();
    assert!(
        l.define_dataset_v("hu", 0, None, Some("other")).is_err(),
        "a new label version is a new dataset"
    );
    l.define_dataset_v("hu", 0, None, None).unwrap(); // no version asked: accepted
    let a = l.claim("hu", 2, &w("a"), 60.0, 0.0).unwrap().unwrap();
    assert_eq!(
        a.ver.as_deref(),
        Some("r16-t2-i60-abc123"),
        "a block records the dataset's version"
    );
    let line = |n: u64, v: Option<&str>, e: f64| match v {
        Some(v) => format!("{{\"n\":{n},\"label_version\":\"{v}\",\"exploitability_pct\":{e}}}\n"),
        None => format!("{{\"n\":{n},\"exploitability_pct\":{e}}}\n"),
    };
    let cur = "r16-t2-i60-abc123";
    // 0: current twice (a plain duplicate); 1: current and an older version (a conflict); 2: old version only (stale);
    // 3: no version (unknown, readable, counted); 4: unknown and current (a conflict with "unknown").
    let text = [
        line(0, Some(cur), 1.0),
        line(0, Some(cur), 0.5),
        line(1, Some(cur), 1.0),
        line(1, Some("r8-old"), 1.0),
        line(2, Some("r8-old"), 1.0),
        line(3, None, 1.0),
        line(4, None, 1.0),
        line(4, Some(cur), 1.0),
    ]
    .concat();
    std::fs::write(t.file("o.jsonl"), text).unwrap();
    let merged = t.file("m.jsonl");
    let r = reconcile(
        &mut l,
        "hu",
        &[t.file("o.jsonl")],
        "n",
        "label_version",
        Some(&merged),
    )
    .unwrap();
    assert_eq!(
        r.duplicates,
        vec![(0, 2)],
        "only same-version repeats are duplicates"
    );
    assert_eq!(
        r.version_conflicts,
        vec![
            (
                1,
                vec!["r16-t2-i60-abc123".to_string(), "r8-old".to_string()]
            ),
            (
                4,
                vec!["r16-t2-i60-abc123".to_string(), "unknown".to_string()]
            )
        ]
    );
    assert_eq!(r.stale, vec![2]);
    assert_eq!(r.newly_done, 4, "0, 1, 3, 4; the stale 2 is not done");
    assert_eq!(
        (
            r.by_version["unknown"],
            r.by_version["r8-old"],
            r.by_version[cur]
        ),
        (2, 2, 3)
    );
    assert!(
        l.refresh().unwrap().datasets["hu"].done.contains(3)
            && !l.state().datasets["hu"].done.contains(2)
    );
    // The merge keeps one line per (number, version): 0 once, 1 twice, 2, 3, 4 twice = 7.
    assert_eq!(r.merged, Some(7));
    // Lines without a version stay readable on a dataset without one.
    l.define_dataset("plain", 0, None).unwrap();
    let r2 = reconcile(
        &mut l,
        "plain",
        &[t.file("o.jsonl")],
        "n",
        "label_version",
        None,
    )
    .unwrap();
    assert_eq!((r2.newly_done, r2.stale.len()), (5, 0));
}

#[test]
fn label_version_object_form_string_form_and_missing() {
    let t = Tmp::new("verobj");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    // The dataset's version given as the object's JSON text is canonicalised (key order and 2 vs 2.0 do not matter).
    l.define_dataset_v(
        "hu",
        0,
        None,
        Some(r#"{"max_iterations":60,"engine_commit":"aaa","target_pct":2,"rounding":"nearest"}"#),
    )
    .unwrap();
    let canon = "rounding=nearest target_pct=2 max_iterations=60 tree=?"; // these lines are not heads-up (no oop/ip) and name no tree
    assert_eq!(l.state().datasets["hu"].ver.as_deref(), Some(canon));
    l.define_dataset_v("hu", 0, None, Some(canon)).unwrap(); // the canonical string names the same version
    assert!(l
        .define_dataset_v(
            "hu",
            0,
            None,
            Some(r#"{"rounding":"stochastic_all","target_pct":2.0,"max_iterations":60}"#)
        )
        .is_err());
    let o = |n: u64, r: &str, t: f64, it: u32, c: &str| {
        format!("{{\"n\":{n},\"label_version\":{{\"rounding\":\"{r}\",\"target_pct\":{t:?},\"max_iterations\":{it},\"engine_commit\":{c}}}}}\n")
    };
    let text = [
        o(0, "nearest", 2.0, 60, "\"aaa\""),
        o(0, "nearest", 2.0, 60, "\"bbb\""), // other commit only: a plain duplicate, not a conflict
        o(1, "nearest", 2.0, 60, "null"),
        o(1, "stochastic_all", 2.0, 60, "\"aaa\""), // other rounding: a conflict
        o(2, "nearest", 3.0, 60, "\"aaa\""),        // other target: stale
        "{\"n\":3,\"label_version\":\"free text\"}\n".to_string(), // a plain string: its own version, stale here
        "{\"n\":4}\n".to_string(),                                 // missing: unknown, counted
    ]
    .concat();
    std::fs::write(t.file("o.jsonl"), text).unwrap();
    let r = reconcile(
        &mut l,
        "hu",
        &[t.file("o.jsonl")],
        "n",
        "label_version",
        None,
    )
    .unwrap();
    assert_eq!(r.duplicates, vec![(0, 2)]);
    assert_eq!(r.version_conflicts.len(), 1);
    assert_eq!(r.version_conflicts[0].0, 1);
    assert_eq!(r.stale, vec![2, 3]);
    assert_eq!(
        (
            r.newly_done,
            r.by_version["unknown"],
            r.by_version["free text"]
        ),
        (3, 1, 1)
    ); // 0, 1, 4
    assert_eq!(r.by_version[canon], 2); // (0, canon) and (1, canon): the commit is not part of the version
    assert_eq!(r.commits["aaa"], 3);
    assert_eq!(r.commits["bbb"], 1);
    use theta_ledger::reconcile::{canonical_version_text, line_version};
    assert_eq!(canonical_version_text("plain"), "plain");
    assert_eq!(
        line_version("{\"n\":1,\"label_version\":null}", "label_version"),
        None
    );
}

#[test]
fn label_version_tree_is_compared_as_text_and_missing_depends_on_players() {
    let t = Tmp::new("vertree");
    let mut l = Ledger::open(t.file("l.log")).unwrap();
    let hu_tree = "f33_t75_r-_jam_cap2";
    let hu_ver = format!("rounding=nearest target_pct=2 max_iterations=60 tree={hu_tree}");
    l.define_dataset_v("hu", 0, None, Some(&hu_ver)).unwrap();
    l.define_dataset_v("three", 0, None, Some(r#"{"rounding":"nearest","target_pct":2,"max_iterations":60,"tree":"f33_t75_r-_jam_cap2"}"#)).unwrap();
    assert_eq!(
        l.state().datasets["three"].ver.as_deref(),
        Some(hu_ver.as_str())
    );
    let v = |tree: Option<&str>| {
        match tree {
        Some(t) => format!("{{\"rounding\":\"nearest\",\"target_pct\":2.0,\"max_iterations\":60,\"engine_commit\":null,\"tree\":\"{t}\"}}"),
        None => "{\"rounding\":\"nearest\",\"target_pct\":2.0,\"max_iterations\":60,\"engine_commit\":null}".to_string(),
    }
    };
    // Heads-up lines carry "oop" and "ip"; 3-way lines do not.
    let hu = |n: u64, tree: Option<&str>| {
        format!(
            "{{\"n\":{n},\"oop\":[],\"ip\":[],\"label_version\":{}}}\n",
            v(tree)
        )
    };
    let three = |n: u64, tree: Option<&str>| {
        format!(
            "{{\"n\":{n},\"ranges\":[[],[],[]],\"label_version\":{}}}\n",
            v(tree)
        )
    };
    let text = [
        hu(0, Some(hu_tree)),
        hu(0, Some(hu_tree)), // same tree: a plain duplicate
        hu(1, Some(hu_tree)),
        hu(1, Some("f33_t75_r75_cap3")), // different tree: a version conflict
        hu(2, None), // missing on a heads-up line: the heads-up default, same as n=0
        hu(3, Some("f33_t75_r75_cap3")), // only another tree: stale
    ]
    .concat();
    std::fs::write(t.file("hu.jsonl"), text).unwrap();
    let r = reconcile(
        &mut l,
        "hu",
        &[t.file("hu.jsonl")],
        "n",
        "label_version",
        None,
    )
    .unwrap();
    assert_eq!(r.duplicates, vec![(0, 2)]);
    assert_eq!(r.version_conflicts.len(), 1);
    assert_eq!(r.version_conflicts[0].0, 1);
    assert_eq!(r.stale, vec![3]);
    assert_eq!(r.newly_done, 3, "0, 1 and 2 (heads-up default tree)");
    assert_eq!(r.by_version[&hu_ver], 3);
    // 3-way: a missing tree is "?" and never the heads-up default, so it is not the dataset's version ("three" says the
    // heads-up tree text here only to prove the point).
    let text3 = [three(0, Some(hu_tree)), three(1, None)].concat();
    std::fs::write(t.file("three.jsonl"), text3).unwrap();
    let r3 = reconcile(
        &mut l,
        "three",
        &[t.file("three.jsonl")],
        "n",
        "label_version",
        None,
    )
    .unwrap();
    assert_eq!(
        r3.by_version["rounding=nearest target_pct=2 max_iterations=60 tree=?"],
        1
    );
    assert_eq!(
        r3.stale,
        vec![1],
        "the 3-way line without a tree is tree=?, not the heads-up default"
    );
    assert_eq!(r3.newly_done, 1);
}
