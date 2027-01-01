//! Randomised search for wrong answers (results/reference_fuzz_2026-12-23): small random spots from a seed, solved by
//! the engine with a random mix of its options and judged by the reference, by the step the reference's own CFR takes
//! from the engine's state, and by exact properties (money conserved, frequencies sum to 1, saves reload to the same
//! bits, same bits on any thread count, isomorphic = full tree). A failing spot is shrunk to a small one.
//!
//! `spot2` 2-way, `spot3` the multiway solver (2 to 4 players, mostly 3), `tree2` / `tree3` the betting trees rebuilt from their
//! documentation, `model` the reference's ICM, bounties and bunching weights.

pub mod gen;
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod gpu;
pub mod model;
pub mod spot2;
pub mod spot3;
pub mod tree2;
pub mod tree3;

use std::collections::BTreeMap;

/// What a run covered and the worst differences seen, by name.
#[derive(Default, Clone)]
pub struct Tally {
    pub counts: BTreeMap<String, u64>,
    pub worst: BTreeMap<String, (f64, u64)>,
}

impl Tally {
    pub fn count(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }
    /// The largest `value` seen under `k` (a difference as a share of its bar), with the seed it came from.
    pub fn worst(&mut self, k: &str, value: f64, seed: u64) {
        let e = self.worst.entry(k.to_string()).or_insert((0.0, seed));
        if value > e.0 || value.is_nan() {
            *e = (value, seed);
        }
    }
    pub fn merge(&mut self, o: &Tally) {
        for (k, v) in &o.counts {
            *self.counts.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.worst {
            self.worst(k, v.0, v.1);
        }
    }
}

/// The mismatches of one spot.
#[derive(Default)]
pub struct Report {
    pub seed: u64,
    pub tally: Tally,
    pub bad: Vec<String>,
}

impl Report {
    pub fn new(seed: u64) -> Report {
        Report {
            seed,
            ..Default::default()
        }
    }
    /// Records `diff` against its `bar`; over it (or not a number) is a mismatch.
    pub fn bar(&mut self, name: &str, diff: f64, bar: f64, text: impl FnOnce() -> String) {
        self.tally.worst(name, if diff == 0.0 { 0.0 } else { diff / bar }, self.seed);
        if !(diff <= bar) {
            self.bad
                .push(format!("[{name}] {} (difference {diff:.3e}, bar {bar:.3e})", text()));
        }
    }
    pub fn fail(&mut self, name: &str, text: impl std::fmt::Display) {
        self.bad.push(format!("[{name}] {text}"));
    }
    /// The names of the checks that failed.
    pub fn kinds(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .bad
            .iter()
            .map(|b| b[1..b.find(']').unwrap()].to_string())
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

/// `f`, with a panic inside the engine or the checks reported as a mismatch.
pub fn guarded(seed: u64, f: impl FnOnce() -> Report + std::panic::UnwindSafe) -> Report {
    match std::panic::catch_unwind(f) {
        Ok(r) => r,
        Err(e) => {
            let text = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            let mut r = Report::new(seed);
            r.fail("panic", text);
            r
        }
    }
}

/// Greedy shrinking: take any candidate that still fails with one of the same checks, until none does.
pub fn shrink<S: Clone>(spec: &S, smaller: impl Fn(&S) -> Vec<S>, run: impl Fn(&S) -> Report) -> S {
    let want = run(spec).kinds();
    let mut cur = spec.clone();
    if want.is_empty() {
        return cur;
    }
    let t0 = std::time::Instant::now();
    while t0.elapsed().as_secs() < 20 {
        let Some(next) = smaller(&cur)
            .into_iter()
            .find(|c| run(c).kinds().iter().any(|k| want.contains(k)))
        else {
            break;
        };
        cur = next;
    }
    cur
}

/// Run `seeds` through `run` on every core; every failing seed's report, and the total.
pub fn sweep(
    seeds: std::ops::Range<u64>,
    run: impl Fn(u64) -> Report + Sync,
    seconds: f64,
) -> (Tally, Vec<Report>) {
    use std::sync::atomic::{AtomicU64, Ordering};
    let next = AtomicU64::new(seeds.start);
    let all = std::sync::Mutex::new((Tally::default(), vec![]));
    let t0 = std::time::Instant::now();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                // Each worker solves on a pool of its own: one thread unless a check asks for more.
                let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= seeds.end || t0.elapsed().as_secs_f64() > seconds {
                        return;
                    }
                    let r = pool.install(|| run(seed));
                    let mut a = all.lock().unwrap();
                    a.0.count("spots");
                    a.0.merge(&r.tally);
                    if !r.bad.is_empty() {
                        a.1.push(r);
                    }
                }
            });
        }
    });
    let (t, mut bad) = all.into_inner().unwrap();
    bad.sort_by_key(|r| r.seed);
    (t, bad)
}

/// The shrunk spot of a failing report, for a test's message.
pub fn small2(r: &Report) -> String {
    let s = shrink(&spot2::Spec2::random(r.seed), |s| s.smaller(), spot2::run);
    format!("{}\nshrunk to {}\n{}", r.bad.join("\n"), s.text(), spot2::run(&s).bad.join("\n"))
}

/// The same for the multiway solver.
pub fn small3(r: &Report) -> String {
    let s = shrink(&spot3::Spec3::random(r.seed), |s| s.smaller(), spot3::run);
    format!("{}\nshrunk to {}\n{}", r.bad.join("\n"), s.text(), spot3::run(&s).bad.join("\n"))
}
