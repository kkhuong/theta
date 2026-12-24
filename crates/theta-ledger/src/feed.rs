//! The worker's side: a stream of spot numbers from the ledger (or from a block handed to a pod), and the calls that
//! report each spot's result. Opt-in through environment variables; without them the data generators keep their own
//! numbering.
//!
//!   LEDGER=path          claim blocks from this ledger (a block of LEDGER_BLOCK, default 8, on a lease of LEDGER_TTL
//!                        seconds, default 1800, renewed by a heartbeat thread and by every finished spot)
//!   LEDGER_DATASET=name  the number space (default: what the program passes); created on first use
//!   LEDGER_VERSION=str   the label version of a NEW dataset (opaque: rounding mode, target, iterations, engine commit); asking
//!                        for another version of an existing dataset is an error
//!   LEDGER_WORKER=id     (default host-pid)   LEDGER_MACHINE=name (default the host name)
//!   LEDGER_RANGE=a..b[,c..d]   a pod: no ledger file, only these numbers, skipping those already in the OUT file
//!
//! A worker that dies leaves its lease to expire; the numbers it did not finish go back to the pool.

use crate::ledger::{now, Ledger, Worker};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub struct Feed {
    mode: Mode,
    limit: Option<u64>,
    produced: u64,
}

enum Mode {
    Ledger(Box<Claimed>),
    Block(VecDeque<(u64, u64)>),
}

struct Claimed {
    ledger: Ledger,
    ds: String,
    who: Worker,
    block: u64,
    ttl: f64,
    queue: VecDeque<(u64, u64)>,
    lease: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    heartbeat: Option<std::thread::JoinHandle<()>>,
}

pub fn host_name() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Parses `a..b[,c..d]` (also `a-b`).
pub fn parse_ranges(s: &str) -> Result<Vec<(u64, u64)>, String> {
    s.split(',')
        .map(|p| {
            let (a, b) = p
                .split_once("..")
                .or_else(|| p.split_once('-'))
                .ok_or_else(|| format!("range {p:?}: want a..b"))?;
            let (a, b): (u64, u64) = (
                a.trim().parse().map_err(|_| format!("range {p:?}"))?,
                b.trim().parse().map_err(|_| format!("range {p:?}"))?,
            );
            if a >= b {
                return Err(format!("range {p:?} is empty"));
            }
            Ok((a, b))
        })
        .collect()
}

impl Feed {
    /// A feed from the environment, or None when neither LEDGER nor LEDGER_RANGE is set. `default_ds` and `base`: the
    /// dataset's name and first number when the ledger does not have it yet. `out`: the OUT file (block mode skips the
    /// numbers already in it; `key` is its JSON field for the number).
    pub fn from_env(
        default_ds: &str,
        base: u64,
        out: &std::path::Path,
        key: &str,
    ) -> Result<Option<Feed>, String> {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if let Some(r) = env("LEDGER_RANGE") {
            let mut have = crate::intervals::IntervalSet::default();
            if let Ok(f) = std::fs::File::open(out) {
                use std::io::BufRead;
                for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                    if let Some(n) = crate::reconcile::spot_number(&line, key) {
                        have.insert(n, n + 1);
                    }
                }
            }
            // Numbers the OUT file already holds are left out of the queue.
            let mut q = VecDeque::new();
            for (a, b) in parse_ranges(&r)? {
                let mut cur = a;
                for (x, y) in have.iter().filter(|&(x, y)| y > a && x < b) {
                    if x > cur {
                        q.push_back((cur, x));
                    }
                    cur = cur.max(y);
                }
                if cur < b {
                    q.push_back((cur, b));
                }
            }
            return Ok(Some(Feed {
                mode: Mode::Block(q),
                limit: None,
                produced: 0,
            }));
        }
        let Some(path) = env("LEDGER") else {
            return Ok(None);
        };
        let ds = env("LEDGER_DATASET").unwrap_or_else(|| default_ds.to_string());
        let num = |k: &str, d: f64| env(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
        let machine = env("LEDGER_MACHINE").unwrap_or_else(host_name);
        let worker =
            env("LEDGER_WORKER").unwrap_or_else(|| format!("{machine}-{}", std::process::id()));
        let mut ledger = Ledger::open(&path).map_err(|e| format!("LEDGER {path}: {e}"))?;
        let limit = env("LEDGER_LIMIT").and_then(|v| v.parse().ok());
        ledger
            .define_dataset_v(&ds, base, limit, env("LEDGER_VERSION").as_deref())
            .map_err(|e| format!("LEDGER {path}: {e}"))?;
        let c = Claimed {
            ledger,
            ds,
            who: Worker { worker, machine },
            block: num("LEDGER_BLOCK", 8.0).max(1.0) as u64,
            ttl: num("LEDGER_TTL", 1800.0).max(1.0),
            queue: VecDeque::new(),
            lease: Arc::new(AtomicU64::new(0)),
            stop: Arc::new(AtomicBool::new(false)),
            heartbeat: None,
        };
        let mut c = Box::new(c);
        c.start_heartbeat(std::path::PathBuf::from(&path));
        eprintln!(
            "ledger {path}: dataset {}, worker {} on {}, blocks of {}, lease {} s",
            c.ds, c.who.worker, c.who.machine, c.block, c.ttl
        );
        Ok(Some(Feed {
            mode: Mode::Ledger(c),
            limit: None,
            produced: 0,
        }))
    }

    /// At most `n` numbers from this feed (the program's COUNT).
    pub fn with_limit(mut self, n: u64) -> Feed {
        self.limit = Some(n);
        self
    }

    /// The next spot number to make; None when the pool (or block, or limit) is exhausted.
    pub fn next_spot(&mut self) -> Option<u64> {
        if self.limit.is_some_and(|l| self.produced >= l) {
            return None;
        }
        let n = match &mut self.mode {
            Mode::Block(q) => pop(q),
            Mode::Ledger(c) => {
                if c.queue.is_empty() {
                    c.claim_next();
                }
                pop(&mut c.queue)
            }
        };
        if n.is_some() {
            self.produced += 1;
        }
        n
    }

    /// Spot `n` is finished (its line is written): recorded, and the lease renewed.
    pub fn done(&mut self, n: u64) {
        if let Mode::Ledger(c) = &mut self.mode {
            let (id, until) = (c.lease.load(Ordering::Relaxed), now() + c.ttl);
            if let Err(e) = c
                .ledger
                .done(&c.ds, n, n + 1, (id != 0).then_some((id, until)))
            {
                eprintln!("ledger: done {n}: {e}");
            }
        }
    }

    /// Spot `n` is given up on and its output says so (a `"skipped"` line, e.g. over a memory cap): not retried.
    pub fn skipped(&mut self, n: u64, why: &str) {
        if let Mode::Ledger(c) = &mut self.mode {
            if let Err(e) = c.ledger.skip(&c.ds, n, n + 1, why) {
                eprintln!("ledger: skip {n}: {e}");
            }
        }
    }

    /// Spot `n` failed (an error, not data): recorded; it is not handed out again until `retry`.
    pub fn failed(&mut self, n: u64, why: &str) {
        if let Mode::Ledger(c) = &mut self.mode {
            if let Err(e) = c.ledger.fail(&c.ds, n, why, &c.who.worker) {
                eprintln!("ledger: fail {n}: {e}");
            }
        }
    }
}

fn pop(q: &mut VecDeque<(u64, u64)>) -> Option<u64> {
    let (a, b) = *q.front()?;
    if a + 1 >= b {
        q.pop_front();
    } else {
        q[0].0 = a + 1;
    }
    Some(a)
}

impl Claimed {
    fn claim_next(&mut self) {
        match self
            .ledger
            .claim(&self.ds, self.block, &self.who, self.ttl, now())
        {
            Ok(Some(l)) => {
                self.lease.store(l.id, Ordering::Relaxed);
                self.queue = l.ranges.into_iter().collect();
            }
            Ok(None) => eprintln!("ledger: dataset {} has no free numbers", self.ds),
            Err(e) => eprintln!("ledger: claim: {e}"),
        }
    }

    /// Renews the current lease every ttl/3 while this process lives: a dead process stops renewing and the lease expires.
    fn start_heartbeat(&mut self, path: std::path::PathBuf) {
        let (lease, stop, ttl) = (self.lease.clone(), self.stop.clone(), self.ttl);
        self.heartbeat = Some(std::thread::spawn(move || {
            let Ok(mut l) = Ledger::open(&path) else {
                return;
            };
            let mut last = std::time::Instant::now();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if last.elapsed().as_secs_f64() >= ttl / 3.0 {
                    last = std::time::Instant::now();
                    let id = lease.load(Ordering::Relaxed);
                    if id != 0 {
                        let _ = l.renew(id, ttl, now());
                    }
                }
            }
        }));
    }
}

impl Drop for Claimed {
    /// A clean stop returns the unfinished numbers at once.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.heartbeat.take() {
            let _ = h.join();
        }
        let id = self.lease.load(Ordering::Relaxed);
        if id != 0 {
            let _ = self.ledger.release(id, now());
        }
    }
}
