//! Random search for wrong answers of the enumerated preflop engine and its payouts (`results/preflop_fuzz_2026-12-24`).
//! `THETA_FUZZ_SEEDS=5000 THETA_FUZZ_FROM=0 cargo test -p theta-preflop --profile fast-test --test preflop_fuzz -- --ignored --nocapture`

mod fuzz {
    pub mod checks;
    pub mod chips;
    pub mod future;
    pub mod prizes;
    pub mod spec;
    pub mod values;
}
use theta_runtime::err;
use theta_runtime::error::Error;
use fuzz::{checks, future, spec::Spec};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

type Check = fn(&Spec, u64) -> Result<bool, Error>;

fn run(check: Check, s: &Spec, seed: u64) -> Result<bool, Error> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(s, seed))).unwrap_or_else(|e| {
        let text = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(err!("panic: {}", text.unwrap_or_default()))
    })
}

/// The kind of a failure: its message without numbers and paths, so that shrinking keeps to one bug.
fn kind(e: &str) -> String {
    let e = e.rsplit_once("]: ").map_or(e, |x| x.1).rsplit_once("] [").map_or(e, |x| x.1);
    e.chars().filter(|c| c.is_alphabetic() || *c == ' ').take(28).collect()
}

fn shrink(check: Check, mut s: Spec, seed: u64, mut message: String) -> (Spec, String) {
    let bug = kind(&message);
    let started = std::time::Instant::now();
    'again: loop {
        for t in s.smaller() {
            if started.elapsed().as_secs() > 20 {
                break;
            }
            if let Err(m) = run(check, &t, seed) {
                if kind(&m.to_string()) == bug {
                    (s, message) = (t, m.to_string());
                    continue 'again;
                }
            }
        }
        return (s, message);
    }
}

fn search(check: Check, from: u64, to: u64, players: usize) -> Vec<String> {
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (next, ran) = (AtomicU64::new(from), AtomicUsize::new(0));
    let found: Mutex<std::collections::BTreeMap<String, (usize, String)>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                theta_preflop::resources::with_threads(1, || loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= to {
                        break;
                    }
                    let s = Spec::random(seed, players);
                    let started = std::time::Instant::now();
                    let result = run(check, &s, seed);
                    if started.elapsed().as_secs() >= 5 {
                        eprintln!("seed {seed} took {:?}: {s:?}", started.elapsed());
                    }
                    match result {
                        Ok(true) => {
                            ran.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(false) => {}
                        Err(e) => {
                            let k = kind(&e.to_string());
                            let new = {
                                let mut f = found.lock().unwrap();
                                let entry = f.entry(k.clone()).or_default();
                                entry.0 += 1;
                                entry.0 == 1
                            };
                            if new {
                                let (small, m) = shrink(check, s, seed, e.to_string());
                                eprintln!("seed {seed}: {e}\n  smallest: {m}\n  {small:?}");
                                found.lock().unwrap().get_mut(&k).unwrap().1 = format!("seed {seed}: {e}\n  smallest: {m}\n  {small:?}");
                            }
                        }
                    }
                })
            });
        }
    });
    std::panic::set_hook(quiet);
    eprintln!("{} of {} hands solved, up to {players} players", ran.load(Ordering::Relaxed), to - from);
    assert!(ran.load(Ordering::Relaxed) as u64 * 2 > to - from, "most hands must be solvable");
    found.into_inner().unwrap().into_values().map(|(k, m)| format!("{k} times: {m}")).collect()
}

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|x| x.parse().ok()).unwrap_or(default)
}

#[test]
fn random_hands() {
    let found = search(checks::all, 0, 260, 5);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// Hands of the long search that failed: weights that are 0 came out as -1e-12 after a read or nodelocks, and the EVs
/// were refused ("children outweigh the node: 0 > -0.000000000001").
#[test]
fn hands_that_failed() {
    for seed in [10606, 11747] {
        run(checks::all, &Spec::random(seed, 6), seed).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

#[test]
fn random_sampled_hands() {
    let found = search(checks::sampled, 0, 400, 6);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
#[ignore = "the long search"]
fn random_sampled_hands_long() {
    let from = number("THETA_FUZZ_FROM", 0);
    let found = search(checks::sampled, from, from + number("THETA_FUZZ_SEEDS", 5_000), number("THETA_FUZZ_PLAYERS", 9) as usize);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
#[ignore = "the long search"]
fn random_hands_long() {
    let from = number("THETA_FUZZ_FROM", 0);
    let found = search(checks::all, from, from + number("THETA_FUZZ_SEEDS", 5_000), number("THETA_FUZZ_PLAYERS", 9) as usize);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn random_payouts() {
    for seed in 0..number("THETA_FUZZ_PAYOUTS", 20_000) {
        future::payouts(seed).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

#[test]
fn random_next_hands_of_fgs() {
    let count = number("THETA_FUZZ_FGS", 24);
    let next = AtomicU64::new(0);
    let found: Mutex<Vec<String>> = Mutex::default();
    let worst = Mutex::new((0.0f64, 0));
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                theta_preflop::resources::with_threads(1, || loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= count {
                        break;
                    }
                    match future::next_hand_value(seed) {
                        Ok(gap) => {
                            let mut w = worst.lock().unwrap();
                            if gap > w.0 {
                                *w = (gap, seed);
                            }
                        }
                        Err(e) => found.lock().unwrap().push(format!("seed {seed}: {e}")),
                    }
                })
            });
        }
    });
    eprintln!("largest gap {:?} of prizes of 100", worst.lock().unwrap());
    let found = found.into_inner().unwrap();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
#[ignore = "the long search"]
fn random_hands_converge() {
    let found = search(checks::converges, 0, number("THETA_FUZZ_SEEDS", 2_000), 2);
    assert!(found.is_empty(), "{}", found.join("\n"));
}
