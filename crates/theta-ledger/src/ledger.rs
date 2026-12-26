//! The ledger file: an append-only JSON-lines log of events, replayed into a `State`. Several processes on one machine
//! share it through an exclusive file lock held for each read-decide-append step (`transact`).
//!
//! Why a log and not SQLite: no dependency (a C build) for pods; one text file a person can read, `grep`, copy and
//! concatenate; a crash can only tear the last line, which the next writer cuts off under the lock; reads need no lock
//! (they stop at the last newline). The price is replay time (a spot is one short line; `compact` shrinks the log to a
//! snapshot, finished spots as ranges).
//!
//! The first line is a header with a generation number; `compact` rewrites the file in place with the next generation, so
//! any other open handle sees the change and replays from the start.

use crate::state::{Event, Lease, Span, State};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub type Result<T> = io::Result<T>;

pub fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(io::Error::other(msg.into()))
}

/// Unix seconds now.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Who holds a lease.
#[derive(Clone, Debug)]
pub struct Worker {
    pub worker: String,
    pub machine: String,
}

pub struct Ledger {
    path: PathBuf,
    file: File,
    state: State,
    offset: u64,
}

impl Ledger {
    /// Opens the ledger at `path`, creating it (with its header) when missing.
    pub fn open(path: impl AsRef<Path>) -> Result<Ledger> {
        let path = path.as_ref().to_path_buf();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        // Write access, not append: Windows refuses set_len (cutting a torn line, compaction) on an append-only handle.
        // Every write seeks to the end first, under the lock.
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path)?;
        let mut l = Ledger { path, file, state: State::default(), offset: 0 };
        l.transact(true, |s| Ok(((), if s.gen == 0 { vec![Event::Log { v: 1, gen: 1, next_id: 1 }] } else { vec![] })))?;
        Ok(l)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The state as of the last refresh (call `refresh` first for the file's latest).
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Replays what other processes appended since the last look (no lock: stops at the last complete line).
    /// On Windows a file lock is mandatory: reading while another process holds it (one `transact`, moments) fails with
    /// error 33, so the look waits for it there, at most a minute.
    pub fn refresh(&mut self) -> Result<&State> {
        const ERROR_LOCK_VIOLATION: i32 = 33;
        let start = std::time::Instant::now();
        loop {
            match self.replay() {
                Err(e) if cfg!(windows) && e.raw_os_error() == Some(ERROR_LOCK_VIOLATION) && start.elapsed().as_secs() < 60 => {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                Err(e) => return Err(e),
                Ok(()) => return Ok(&self.state),
            }
        }
    }

    fn replay(&mut self) -> Result<()> {
        let len = self.file.metadata()?.len();
        if self.offset > 0 {
            // Compaction rewrote the file (new generation) or truncated it: start over.
            let gen_now = self.header_gen()?;
            if len < self.offset || gen_now != Some(self.state.gen) {
                self.state = State::default();
                self.offset = 0;
            }
        }
        if len > self.offset {
            let mut buf = Vec::with_capacity((len - self.offset) as usize);
            self.file.seek(SeekFrom::Start(self.offset))?;
            (&self.file).take(len - self.offset).read_to_end(&mut buf)?;
            let upto = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            for line in buf[..upto].split(|&b| b == b'\n').filter(|l| !l.iter().all(|c| c.is_ascii_whitespace())) {
                match serde_json::from_slice::<Event>(line) {
                    Ok(e) => self.state.apply(&e),
                    Err(_) => self.state.bad_lines += 1,
                }
            }
            self.offset += upto as u64;
        }
        Ok(())
    }

    fn header_gen(&mut self) -> Result<Option<u64>> {
        let mut head = [0u8; 160];
        self.file.seek(SeekFrom::Start(0))?;
        let n = (&self.file).read(&mut head)?;
        let line = head[..n].split(|&b| b == b'\n').next().unwrap_or(&[]);
        Ok(match serde_json::from_slice::<Event>(line) {
            Ok(Event::Log { gen, .. }) => Some(gen),
            _ => None,
        })
    }

    /// One locked step: replay, let `f` look at the state and return a result plus events to append, append them (one
    /// write), apply them. `sync`: flush to disk before unlocking (claims; finished spots can be redone, claims cannot).
    pub fn transact<R>(&mut self, sync: bool, f: impl FnOnce(&State) -> Result<(R, Vec<Event>)>) -> Result<R> {
        self.file.lock()?;
        let r = self.locked(sync, f);
        let _ = self.file.unlock();
        r
    }

    fn locked<R>(&mut self, sync: bool, f: impl FnOnce(&State) -> Result<(R, Vec<Event>)>) -> Result<R> {
        self.refresh()?;
        // A torn last line (a writer died mid-write) is cut off: only writers cut, and we hold the lock.
        if self.file.metadata()?.len() > self.offset {
            self.file.set_len(self.offset)?;
        }
        let (r, events) = f(&self.state)?;
        if !events.is_empty() {
            let mut text = String::new();
            for e in &events {
                text.push_str(&serde_json::to_string(e).map_err(io::Error::other)?);
                text.push('\n');
            }
            self.file.seek(io::SeekFrom::End(0))?;
            self.file.write_all(text.as_bytes())?;
            if sync {
                self.file.sync_data()?;
            }
            self.offset += text.len() as u64;
            for e in &events {
                self.state.apply(e);
            }
        }
        Ok(r)
    }

    /// Creates the dataset (its own number space) or checks that it exists with this `base`.
    pub fn define_dataset(&mut self, ds: &str, base: u64, limit: Option<u64>) -> Result<()> {
        self.define_dataset_v(ds, base, limit, None)
    }

    /// Like `define_dataset`, with the dataset's label version (an opaque string: rounding mode, target, iteration cap, engine
    /// commit ...). The version is fixed when the dataset is created; asking again with another one is an error (a new
    /// label version is a new dataset). `ver: None` accepts whatever the dataset has.
    pub fn define_dataset_v(&mut self, ds: &str, base: u64, limit: Option<u64>, ver: Option<&str>) -> Result<()> {
        let ver: Option<String> = ver.map(crate::reconcile::canonical_version_text);
        self.transact(true, |s| match s.datasets.get(ds) {
            Some(d) if d.base != base => err(format!("dataset {ds} exists with base {} (asked {base})", d.base)),
            Some(d) if ver.is_some() && d.ver.as_deref() != ver.as_deref() => err(format!("dataset {ds} has label version {:?} (asked {ver:?}); a new label version is a new dataset", d.ver)),
            Some(_) => Ok(((), vec![])),
            None => Ok(((), vec![Event::Dataset { ds: ds.into(), base, limit, ver: ver.clone() }])),
        })
    }

    /// Numbers [a, b) of the dataset belong to someone else: no claim takes them.
    pub fn exclude(&mut self, ds: &str, a: u64, b: u64, why: &str) -> Result<()> {
        self.transact(true, |s| {
            need_ds(s, ds)?;
            Ok(((), vec![Event::Exclude { ds: ds.into(), a, b, why: why.into() }]))
        })
    }

    /// Takes up to `count` of the lowest free numbers on a lease of `ttl` seconds from `now`. None: nothing is free.
    pub fn claim(&mut self, ds: &str, count: u64, who: &Worker, ttl: f64, now: f64) -> Result<Option<Lease>> {
        self.lease(ds, count, who, ttl, now, false)
    }

    /// Like `claim`, for a block handed to a remote worker (a pod) that cannot reach the ledger: the lease is `remote`
    /// and normally long (hours); the pod's output files are reconciled later.
    pub fn assign(&mut self, ds: &str, count: u64, who: &Worker, ttl: f64, now: f64) -> Result<Option<Lease>> {
        self.lease(ds, count, who, ttl, now, true)
    }

    fn lease(&mut self, ds: &str, count: u64, who: &Worker, ttl: f64, now: f64, remote: bool) -> Result<Option<Lease>> {
        self.transact(true, |s| {
            need_ds(s, ds)?;
            let ranges = s.free(ds, count, now).unwrap_or_default();
            if ranges.is_empty() {
                return Ok((None, vec![]));
            }
            let id = s.next_id.max(1);
            let ver = s.datasets[ds].ver.clone();
            let lease = Lease { id, ds: ds.into(), ranges: ranges.clone(), worker: who.worker.clone(), machine: who.machine.clone(),
                remote, ver: ver.clone(), at: now, until: now + ttl, released: false };
            let e = Event::Claim { id, ds: ds.into(), ranges, w: who.worker.clone(), m: who.machine.clone(), remote, at: now, until: now + ttl, ver: ver.clone() };
            Ok((Some(lease), vec![e]))
        })
    }

    /// Pushes a lease's expiry to `now + ttl` (never earlier). Errors when the lease does not exist.
    pub fn renew(&mut self, id: u64, ttl: f64, now: f64) -> Result<()> {
        self.transact(false, |s| match s.leases.get(&id) {
            None => err(format!("no lease {id}")),
            Some(_) => Ok(((), vec![Event::Renew { id, until: now + ttl, at: now }])),
        })
    }

    /// Gives back what a lease did not finish (they are claimable at once).
    pub fn release(&mut self, id: u64, now: f64) -> Result<()> {
        self.transact(true, |s| match s.leases.get(&id) {
            None => err(format!("no lease {id}")),
            Some(_) => Ok(((), vec![Event::Release { id, at: now }])),
        })
    }

    /// Marks [a, b) finished. `lease`: the lease that did the work, renewed to `now + ttl` at the same time.
    pub fn done(&mut self, ds: &str, a: u64, b: u64, lease: Option<(u64, f64)>) -> Result<()> {
        self.transact(false, |s| {
            need_ds(s, ds)?;
            Ok(((), vec![Event::Done { ds: ds.into(), a, b, id: lease.map(|l| l.0), until: lease.map(|l| l.1), src: None }]))
        })
    }

    pub fn fail(&mut self, ds: &str, n: u64, why: &str, worker: &str) -> Result<()> {
        self.transact(true, |s| {
            need_ds(s, ds)?;
            Ok(((), vec![Event::Fail { ds: ds.into(), n, err: why.into(), w: worker.into() }]))
        })
    }

    pub fn skip(&mut self, ds: &str, a: u64, b: u64, why: &str) -> Result<()> {
        self.transact(true, |s| {
            need_ds(s, ds)?;
            Ok(((), vec![Event::Skip { ds: ds.into(), a, b, why: why.into() }]))
        })
    }

    /// Failed numbers in [a, b) return to the pool.
    pub fn retry(&mut self, ds: &str, a: u64, b: u64) -> Result<()> {
        self.transact(true, |s| {
            need_ds(s, ds)?;
            Ok(((), vec![Event::Retry { ds: ds.into(), a, b }]))
        })
    }

    /// Unfinished numbers of [base, upto) (default: up to the frontier), as ranges.
    pub fn gaps(&mut self, ds: &str, upto: Option<u64>) -> Result<Vec<Span>> {
        let s = self.refresh()?;
        need_ds(s, ds)?;
        let upto = upto.unwrap_or_else(|| s.frontier(ds));
        Ok(s.gaps(ds, upto).unwrap_or_default())
    }

    /// Rewrites the log in place as a snapshot (done and skipped as ranges; expired and released leases dropped; the
    /// reasons of skips are lost). Other open handles replay from the start at their next look.
    pub fn compact(&mut self, now: f64) -> Result<(u64, u64)> {
        self.file.lock()?;
        let r = (|| {
            self.refresh()?;
            let before = self.file.metadata()?.len();
            let events = self.state.snapshot(now);
            let mut text = String::new();
            for e in &events {
                text.push_str(&serde_json::to_string(e).map_err(io::Error::other)?);
                text.push('\n');
            }
            // One write of the new content to a fresh file, swapped in with a rename would orphan other handles'
            // files; truncating and rewriting in place keeps every handle on this file.
            self.file.set_len(0)?;
            self.file.seek(io::SeekFrom::Start(0))?;
            self.file.write_all(text.as_bytes())?;
            self.file.sync_data()?;
            self.state = State::default();
            self.offset = 0;
            self.refresh()?;
            Ok((before, text.len() as u64))
        })();
        let _ = self.file.unlock();
        r
    }
}

fn need_ds(s: &State, ds: &str) -> Result<()> {
    if s.datasets.contains_key(ds) {
        Ok(())
    } else {
        err(format!("unknown dataset {ds} (define it first: init)"))
    }
}
