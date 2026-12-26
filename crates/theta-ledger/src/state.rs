//! The ledger's events and the state they build (a replay of the log). Pure: no files, no clock (callers pass `now`).

use crate::intervals::{merge, IntervalSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Span = (u64, u64);

/// One line of the log. `t` names the kind. Times are unix seconds.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Event {
    /// First line of every log: format version, generation (compaction bumps it) and the next lease id.
    Log {
        v: u32,
        gen: u64,
        #[serde(default)]
        next_id: u64,
    },
    /// A dataset: its own number space, from `base` (first number) up to `limit` (exclusive; none = unbounded).
    Dataset {
        ds: String,
        base: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u64>,
        /// Label version of the data this dataset makes: an opaque string (rounding mode, target, iteration cap, engine commit ...).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ver: Option<String>,
    },
    /// Numbers [a, b) nobody may claim (another run owns them, e.g. an old fixed slice).
    Exclude {
        ds: String,
        a: u64,
        b: u64,
        why: String,
    },
    /// A lease: `w` worker, `m` machine, `remote` for a block pre-assigned to a pod.
    Claim {
        id: u64,
        ds: String,
        ranges: Vec<Span>,
        w: String,
        m: String,
        remote: bool,
        at: f64,
        until: f64,
        /// The dataset's label version when the block was claimed (what the worker is told to make).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ver: Option<String>,
    },
    Renew {
        id: u64,
        until: f64,
        at: f64,
    },
    /// The worker returns what it did not finish.
    Release {
        id: u64,
        at: f64,
    },
    /// Numbers [a, b) are finished (`id`: the lease that made them, renewed to `until`; `src`: where it was read from).
    Done {
        ds: String,
        a: u64,
        b: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        src: Option<String>,
    },
    Fail {
        ds: String,
        n: u64,
        err: String,
        w: String,
    },
    /// Numbers [a, b) are given up on (not data, not retried).
    Skip {
        ds: String,
        a: u64,
        b: u64,
        why: String,
    },
    /// Failed numbers in [a, b) go back to the pool.
    Retry {
        ds: String,
        a: u64,
        b: u64,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Dataset {
    pub base: u64,
    pub limit: Option<u64>,
    pub ver: Option<String>,
    pub excluded: Vec<(u64, u64, String)>,
    pub excl_set: IntervalSet,
    pub done: IntervalSet,
    pub skipped: IntervalSet,
    /// number -> (times failed, last error)
    pub failed: BTreeMap<u64, (u32, String)>,
}

#[derive(Clone, Debug)]
pub struct Lease {
    pub id: u64,
    pub ds: String,
    pub ranges: Vec<Span>,
    pub worker: String,
    pub machine: String,
    pub remote: bool,
    pub ver: Option<String>,
    pub at: f64,
    pub until: f64,
    pub released: bool,
}

impl Lease {
    pub fn active(&self, now: f64) -> bool {
        !self.released && self.until > now
    }
    pub fn size(&self) -> u64 {
        self.ranges.iter().map(|r| r.1 - r.0).sum()
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub gen: u64,
    pub next_id: u64,
    pub datasets: BTreeMap<String, Dataset>,
    pub leases: BTreeMap<u64, Lease>,
    /// Lines that did not parse (skipped), and events naming an unknown dataset or lease.
    pub bad_lines: u64,
    pub orphans: u64,
}

impl State {
    pub fn apply(&mut self, e: &Event) {
        match e {
            Event::Log { gen, next_id, .. } => {
                self.gen = *gen;
                self.next_id = self.next_id.max(*next_id);
            }
            Event::Dataset {
                ds,
                base,
                limit,
                ver,
            } => {
                self.datasets.entry(ds.clone()).or_insert_with(|| Dataset {
                    base: *base,
                    limit: *limit,
                    ver: ver.clone(),
                    ..Default::default()
                });
            }
            Event::Exclude { ds, a, b, why } => match self.datasets.get_mut(ds) {
                Some(d) => {
                    d.excluded.push((*a, *b, why.clone()));
                    d.excl_set.insert(*a, *b);
                }
                None => self.orphans += 1,
            },
            Event::Claim {
                id,
                ds,
                ranges,
                w,
                m,
                remote,
                at,
                until,
                ver,
            } => {
                if !self.datasets.contains_key(ds) {
                    self.orphans += 1;
                    return;
                }
                self.next_id = self.next_id.max(id + 1);
                self.leases.insert(
                    *id,
                    Lease {
                        id: *id,
                        ds: ds.clone(),
                        ranges: ranges.clone(),
                        worker: w.clone(),
                        machine: m.clone(),
                        remote: *remote,
                        ver: ver.clone(),
                        at: *at,
                        until: *until,
                        released: false,
                    },
                );
            }
            Event::Renew { id, until, .. } => match self.leases.get_mut(id) {
                Some(l) => l.until = l.until.max(*until),
                None => self.orphans += 1,
            },
            Event::Release { id, .. } => match self.leases.get_mut(id) {
                Some(l) => l.released = true,
                None => self.orphans += 1,
            },
            Event::Done {
                ds,
                a,
                b,
                id,
                until,
                ..
            } => {
                let Some(d) = self.datasets.get_mut(ds) else {
                    return self.orphans += 1;
                };
                d.done.insert(*a, *b);
                // Done wins over an earlier failure.
                let gone: Vec<u64> = d.failed.range(*a..*b).map(|(k, _)| *k).collect();
                for k in gone {
                    d.failed.remove(&k);
                }
                if let (Some(id), Some(u)) = (id, until) {
                    if let Some(l) = self.leases.get_mut(id) {
                        l.until = l.until.max(*u);
                    }
                }
            }
            Event::Fail { ds, n, err, .. } => {
                let Some(d) = self.datasets.get_mut(ds) else {
                    return self.orphans += 1;
                };
                if !d.done.contains(*n) {
                    let f = d.failed.entry(*n).or_insert((0, String::new()));
                    f.0 += 1;
                    f.1 = err.clone();
                }
            }
            Event::Skip { ds, a, b, .. } => match self.datasets.get_mut(ds) {
                Some(d) => d.skipped.insert(*a, *b),
                None => self.orphans += 1,
            },
            Event::Retry { ds, a, b } => match self.datasets.get_mut(ds) {
                Some(d) => {
                    let gone: Vec<u64> = d.failed.range(*a..*b).map(|(k, _)| *k).collect();
                    for k in gone {
                        d.failed.remove(&k);
                    }
                }
                None => self.orphans += 1,
            },
        }
    }

    /// Everything unavailable to a new claim at `now`: finished, failed, skipped, excluded, and under an active lease.
    fn occupied(&self, name: &str, d: &Dataset, now: f64) -> Vec<Span> {
        let mut v: Vec<Span> = Vec::new();
        v.extend(d.excl_set.iter());
        v.extend(d.done.iter());
        v.extend(d.skipped.iter());
        v.extend(d.failed.keys().map(|&n| (n, n + 1)));
        for l in self
            .leases
            .values()
            .filter(|l| l.ds == name && l.active(now))
        {
            v.extend(l.ranges.iter().copied());
        }
        merge(v)
    }

    /// The lowest `count` numbers a claim at `now` may take (reclaimed gaps first, then fresh ones), as ranges; fewer
    /// (or none) when the dataset's limit is reached.
    pub fn free(&self, name: &str, count: u64, now: f64) -> Option<Vec<Span>> {
        let d = self.datasets.get(name)?;
        let end = d.limit.unwrap_or(u64::MAX);
        let (mut out, mut need, mut cur) = (Vec::new(), count, d.base);
        for (a, b) in self.occupied(name, d, now) {
            if need == 0 || cur >= end {
                break;
            }
            let hi = a.min(end);
            if hi > cur {
                let take = (hi - cur).min(need);
                out.push((cur, cur + take));
                need -= take;
            }
            cur = cur.max(b);
        }
        if need > 0 && cur < end {
            let take = (end - cur).min(need);
            out.push((cur, cur + take));
        }
        Some(out)
    }

    /// Numbers of the dataset still unfinished inside [base, upto): not done, skipped, excluded or failed, whoever leases
    /// them (the gaps a reconcile reports).
    pub fn gaps(&self, name: &str, upto: u64) -> Option<Vec<Span>> {
        let d = self.datasets.get(name)?;
        let mut v: Vec<Span> = Vec::new();
        v.extend(d.excl_set.iter());
        v.extend(d.done.iter());
        v.extend(d.skipped.iter());
        v.extend(d.failed.keys().map(|&n| (n, n + 1)));
        let (mut out, mut cur) = (Vec::new(), d.base);
        for (a, b) in merge(v) {
            if cur >= upto {
                break;
            }
            if a > cur {
                out.push((cur, a.min(upto)));
            }
            cur = cur.max(b);
        }
        if cur < upto {
            out.push((cur, upto));
        }
        Some(out)
    }

    /// One past the highest number that is done, failed, skipped or leased (the frontier of fresh numbers).
    pub fn frontier(&self, name: &str) -> u64 {
        let Some(d) = self.datasets.get(name) else {
            return 0;
        };
        let mut hi = d.base;
        hi = hi
            .max(d.done.end().unwrap_or(0))
            .max(d.skipped.end().unwrap_or(0));
        hi = hi.max(d.failed.keys().next_back().map_or(0, |n| n + 1));
        for l in self.leases.values().filter(|l| l.ds == name && !l.released) {
            hi = hi.max(l.ranges.iter().map(|r| r.1).max().unwrap_or(0));
        }
        hi
    }

    /// How many numbers of a lease are not finished (done, skipped or failed).
    pub fn unfinished(&self, l: &Lease) -> u64 {
        let Some(d) = self.datasets.get(&l.ds) else {
            return 0;
        };
        l.ranges
            .iter()
            .map(|&(a, b)| {
                let mut t = IntervalSet::default();
                for (x, y) in d.done.iter().chain(d.skipped.iter()) {
                    if y > a && x < b {
                        t.insert(x.max(a), y.min(b));
                    }
                }
                for &n in d.failed.range(a..b).map(|(k, _)| k) {
                    t.insert(n, n + 1);
                }
                (b - a) - t.len()
            })
            .sum()
    }

    /// The events that rebuild this state from an empty log (compaction): expired and released leases are dropped.
    pub fn snapshot(&self, now: f64) -> Vec<Event> {
        let mut ev = vec![Event::Log {
            v: 1,
            gen: self.gen + 1,
            next_id: self.next_id,
        }];
        for (name, d) in &self.datasets {
            ev.push(Event::Dataset {
                ds: name.clone(),
                base: d.base,
                limit: d.limit,
                ver: d.ver.clone(),
            });
            for (a, b, why) in &d.excluded {
                ev.push(Event::Exclude {
                    ds: name.clone(),
                    a: *a,
                    b: *b,
                    why: why.clone(),
                });
            }
            for (a, b) in d.done.iter() {
                ev.push(Event::Done {
                    ds: name.clone(),
                    a,
                    b,
                    id: None,
                    until: None,
                    src: Some("compact".into()),
                });
            }
            for (a, b) in d.skipped.iter() {
                ev.push(Event::Skip {
                    ds: name.clone(),
                    a,
                    b,
                    why: "compact".into(),
                });
            }
            for (n, (count, err)) in &d.failed {
                for _ in 0..*count {
                    ev.push(Event::Fail {
                        ds: name.clone(),
                        n: *n,
                        err: err.clone(),
                        w: "compact".into(),
                    });
                }
            }
        }
        for l in self.leases.values().filter(|l| l.active(now)) {
            ev.push(Event::Claim {
                id: l.id,
                ds: l.ds.clone(),
                ranges: l.ranges.clone(),
                w: l.worker.clone(),
                m: l.machine.clone(),
                remote: l.remote,
                at: l.at,
                until: l.until,
                ver: l.ver.clone(),
            });
        }
        ev
    }
}
