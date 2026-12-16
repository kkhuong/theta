//! The resource manager: every in-memory registry of a long-running theta process (a server, the GUI, an
//! agent's session) is a [`Registry`] with limits, so that memory returns to where it was once the work is
//! done (refactor phase 4, docs/REFACTOR_2026-12.md; the soak test `scripts/soak.sh` checks it).
//!
//! A registry maps keys to values (usually `Arc`s) and keeps, per entry, when it was last used and how many
//! bytes it holds in memory. Its [`Limits`]:
//!
//! - `max_entries`: the least recently used entry goes when there are more (caches, blueprints);
//! - `max_bytes`: a memory budget. A dropping registry drops the least recently used entries until the
//!   resident bytes fit; a spilling one ([`Registry::spilling`]: open postflop solves) never drops an entry
//!   but names the ones to move to disk ([`Registry::over_budget`]); the owner writes them out, reloads one
//!   when it is used again and reports the new size ([`Registry::set_bytes`]);
//! - `idle`: an entry not used for this long expires (sessions, per-session locks, finished jobs).
//!
//! An entry that is in use (the registry's `in_use` test, e.g. an `Arc` held outside the registry, a job
//! still running) is never dropped, expired or spilled. Dropped values are released after the registry's
//! lock is let go, so a value's `Drop` may use registries itself.
//!
//! **Where the limits come from** ([`setting`]), first match wins: the environment variable
//! `THETA_<NAME>` (e.g. `THETA_OPEN_SOLVES_MB`), the `limits` object of the tuning file
//! ([`crate::tuning::limit`]), the built-in default, which for memory budgets is a share of this machine's
//! memory ([`crate::sysinfo::total_memory`]). They are resource limits, not speed knobs: `theta tune`
//! lists only the speed knobs.
//!
//! Every registry made with [`Registry::global`] is listed by [`report`] (name, entries, resident bytes,
//! limits and how many entries were dropped, expired and spilled) and swept by [`sweep_all`].

use serde_json::{json, Value};
use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

/// The limits of a registry; 0 / None: no limit of that kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    pub max_entries: usize,
    pub max_bytes: u64,
    pub idle: Option<Duration>,
}

/// What [`report`] shows of one registry.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub name: &'static str,
    pub entries: usize,
    /// Bytes held in memory (spilled entries count 0).
    pub resident_bytes: u64,
    pub limits: Limits,
    /// Entries dropped for `max_entries` or a dropping registry's `max_bytes`.
    pub dropped: u64,
    /// Entries that expired (`idle`).
    pub expired: u64,
    /// Entries a spilling registry's owner moved out of memory (`set_bytes` to 0).
    pub spilled: u64,
}

impl Stats {
    pub fn json(&self) -> Value {
        json!({
            "name": self.name, "entries": self.entries, "resident_bytes": self.resident_bytes,
            "max_entries": self.limits.max_entries, "max_bytes": self.limits.max_bytes,
            "idle_seconds": self.limits.idle.map(|d| d.as_secs()),
            "dropped": self.dropped, "expired": self.expired, "spilled": self.spilled,
        })
    }
}

/// A registry as the manager sees it.
pub trait Managed: Send + Sync {
    fn stats(&self) -> Stats;
    /// Expire idle entries and enforce the limits now.
    fn sweep(&self);
}

fn all() -> &'static Mutex<Vec<&'static dyn Managed>> {
    static ALL: OnceLock<Mutex<Vec<&'static dyn Managed>>> = OnceLock::new();
    ALL.get_or_init(Default::default)
}

/// Adds a registry of another kind (one that keeps its own map, like theta-api's live sessions) to
/// [`report`] and [`sweep_all`].
pub fn manage(r: &'static dyn Managed) {
    all().lock().unwrap().push(r);
}

/// Every managed registry, in the order they were made.
pub fn report() -> Vec<Stats> {
    let list: Vec<&'static dyn Managed> = all().lock().unwrap().clone();
    list.iter().map(|r| r.stats()).collect()
}

/// Sweeps every managed registry.
pub fn sweep_all() {
    let list: Vec<&'static dyn Managed> = all().lock().unwrap().clone();
    for r in list {
        r.sweep();
    }
}

/// A limit setting `name` (upper case, e.g. `OPEN_SOLVES_MB`): `THETA_<NAME>`, else the tuning file's
/// `limits.<name in lower case>`, else `default`. A value that is not a whole number is ignored.
pub fn setting(name: &str, default: u64) -> u64 {
    std::env::var(format!("THETA_{name}"))
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .or_else(|| crate::tuning::limit(&name.to_ascii_lowercase()))
        .unwrap_or(default)
}

/// `share` of this machine's memory in MB (at least `floor_mb`; `floor_mb` when it is unknown).
pub fn memory_share_mb(share: f64, floor_mb: u64) -> u64 {
    crate::sysinfo::total_memory().map_or(floor_mb, |b| ((b as f64 * share) / (1u64 << 20) as f64) as u64).max(floor_mb)
}

struct Entry<V> {
    value: V,
    bytes: u64,
    used: Instant,
    /// Order of use (larger: more recent); ties of `used` are broken by it.
    tick: u64,
}

struct Inner<K, V> {
    map: HashMap<K, Entry<V>>,
    tick: u64,
    dropped: u64,
    expired: u64,
    spilled: u64,
}

/// See the module documentation.
pub struct Registry<K, V> {
    name: &'static str,
    limits: RwLock<Limits>,
    spill: bool,
    in_use: fn(&V) -> bool,
    inner: Mutex<Inner<K, V>>,
}

fn never<V>(_: &V) -> bool {
    false
}

impl<K: Eq + Hash + Clone + Send + 'static, V: Clone + Send + 'static> Registry<K, V> {
    /// A dropping registry: entries over a limit are dropped.
    pub fn new(name: &'static str, limits: Limits) -> Self {
        Registry {
            name,
            limits: RwLock::new(limits),
            spill: false,
            in_use: never::<V>,
            inner: Mutex::new(Inner { map: HashMap::new(), tick: 0, dropped: 0, expired: 0, spilled: 0 }),
        }
    }

    /// A spilling registry: `max_bytes` never drops an entry; [`Registry::over_budget`] names the entries
    /// to move out of memory.
    pub fn spilling(name: &'static str, limits: Limits) -> Self {
        Registry { spill: true, ..Self::new(name, limits) }
    }

    /// The test of an entry in use (never dropped, expired or spilled).
    pub fn in_use(mut self, f: fn(&V) -> bool) -> Self {
        self.in_use = f;
        self
    }

    /// The registry for the life of the process, listed by [`report`].
    pub fn global(self) -> &'static Self
    where
        K: Sync,
        V: Sync,
    {
        let r: &'static Self = Box::leak(Box::new(self));
        manage(r);
        r
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn limits(&self) -> Limits {
        *self.limits.read().unwrap()
    }

    /// Sets the limits (and enforces them); returns those before.
    pub fn set_limits(&self, limits: Limits) -> Limits {
        let before = std::mem::replace(&mut *self.limits.write().unwrap(), limits);
        self.sweep_now();
        before
    }

    /// The value of `k`, marked as used now.
    pub fn get<Q: ?Sized + Hash + Eq>(&self, k: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let (found, gone) = {
            let mut inner = self.inner.lock().unwrap();
            let gone = self.expire(&mut inner, None);
            inner.tick += 1;
            let tick = inner.tick;
            let found = inner.map.get_mut(k).map(|e| {
                e.used = Instant::now();
                e.tick = tick;
                e.value.clone()
            });
            (found, gone)
        };
        drop(gone);
        found
    }

    /// The value of `k` without marking it used.
    pub fn peek<Q: ?Sized + Hash + Eq>(&self, k: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        self.inner.lock().unwrap().map.get(k).map(|e| e.value.clone())
    }

    pub fn contains<Q: ?Sized + Hash + Eq>(&self, k: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.inner.lock().unwrap().map.contains_key(k)
    }

    /// Puts `v` under `k` (holding `bytes` in memory), replacing and returning what was there; then the
    /// limits are enforced (never on `k` itself).
    pub fn insert(&self, k: K, v: V, bytes: u64) -> Option<V> {
        let (old, gone) = {
            let mut inner = self.inner.lock().unwrap();
            inner.tick += 1;
            let tick = inner.tick;
            let old = inner.map.insert(k.clone(), Entry { value: v, bytes, used: Instant::now(), tick }).map(|e| e.value);
            let gone = self.expire(&mut inner, Some(&k));
            (old, gone)
        };
        drop(gone);
        old
    }

    /// The value of `k`, or `make()`'s (value, bytes) put under it. `make` runs under the registry's lock:
    /// for cheap values (a lock, a small record).
    pub fn get_or_insert_with(&self, k: K, make: impl FnOnce() -> (V, u64)) -> V {
        let (v, gone) = {
            let mut inner = self.inner.lock().unwrap();
            inner.tick += 1;
            let tick = inner.tick;
            let v = match inner.map.get_mut(&k) {
                Some(e) => {
                    e.used = Instant::now();
                    e.tick = tick;
                    e.value.clone()
                }
                None => {
                    let (v, bytes) = make();
                    inner.map.insert(k.clone(), Entry { value: v.clone(), bytes, used: Instant::now(), tick });
                    v
                }
            };
            let gone = self.expire(&mut inner, Some(&k));
            (v, gone)
        };
        drop(gone);
        v
    }

    /// Records that the entry of `k` now holds `bytes` in memory (a spilled entry 0, a reloaded one its size).
    pub fn set_bytes<Q: ?Sized + Hash + Eq>(&self, k: &Q, bytes: u64)
    where
        K: Borrow<Q>,
    {
        let mut inner = self.inner.lock().unwrap();
        if let Some(e) = inner.map.get_mut(k) {
            let spilled = self.spill && e.bytes > 0 && bytes == 0;
            e.bytes = bytes;
            if spilled {
                inner.spilled += 1;
            }
        }
    }

    pub fn remove<Q: ?Sized + Hash + Eq>(&self, k: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let v = self.inner.lock().unwrap().map.remove(k).map(|e| e.value);
        v
    }

    /// Removes every entry; returns their keys.
    pub fn clear(&self) -> Vec<K> {
        let all: Vec<(K, Entry<V>)> = self.inner.lock().unwrap().map.drain().collect();
        all.into_iter().map(|(k, _)| k).collect()
    }

    /// Keeps the entries for which `keep` is true.
    pub fn retain(&self, mut keep: impl FnMut(&K, &V) -> bool) {
        let gone: Vec<Entry<V>> = {
            let mut inner = self.inner.lock().unwrap();
            let keys: Vec<K> = inner.map.iter().filter(|(k, e)| !keep(k, &e.value)).map(|(k, _)| k.clone()).collect();
            keys.iter().filter_map(|k| inner.map.remove(k)).collect()
        };
        drop(gone);
    }

    pub fn keys(&self) -> Vec<K> {
        self.inner.lock().unwrap().map.keys().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Bytes held in memory by all entries.
    pub fn resident_bytes(&self) -> u64 {
        self.inner.lock().unwrap().map.values().map(|e| e.bytes).sum()
    }

    /// A spilling registry over its `max_bytes`: the entries to move out of memory, least recently used
    /// first, until the rest fits (never `keep`, an entry in use or one holding 0 bytes). The owner writes each
    /// out and calls [`Registry::set_bytes`] with 0, which counts it as spilled.
    pub fn over_budget<Q: ?Sized + Hash + Eq>(&self, keep: Option<&Q>) -> Vec<(K, V)>
    where
        K: Borrow<Q>,
    {
        let max = self.limits().max_bytes;
        if max == 0 {
            return vec![];
        }
        let inner = self.inner.lock().unwrap();
        let mut total: u64 = inner.map.values().map(|e| e.bytes).sum();
        if total <= max {
            return vec![];
        }
        let mut order: Vec<(u64, &K, &Entry<V>)> = inner
            .map
            .iter()
            .filter(|(k, e)| e.bytes > 0 && keep.is_none_or(|q| (*k).borrow() != q) && !(self.in_use)(&e.value))
            .map(|(k, e)| (e.tick, k, e))
            .collect();
        order.sort_by_key(|(t, _, _)| *t);
        let mut out = vec![];
        for (_, k, e) in order {
            if total <= max {
                break;
            }
            total -= e.bytes;
            out.push((k.clone(), e.value.clone()));
        }
        out
    }

    /// Expires idle entries and enforces the limits now.
    pub fn sweep_now(&self) {
        let gone = {
            let mut inner = self.inner.lock().unwrap();
            self.expire(&mut inner, None)
        };
        drop(gone);
    }

    /// Removes the idle entries and those over the limits (not `keep`, not in use); returns them, to be
    /// dropped after the lock is let go.
    fn expire(&self, inner: &mut Inner<K, V>, keep: Option<&K>) -> Vec<Entry<V>> {
        let limits = self.limits();
        let mut gone = vec![];
        let free = |k: &K, e: &Entry<V>| keep != Some(k) && !(self.in_use)(&e.value);
        if let Some(idle) = limits.idle {
            let now = Instant::now();
            let old: Vec<K> = inner.map.iter().filter(|(k, e)| free(k, e) && now.duration_since(e.used) >= idle).map(|(k, _)| k.clone()).collect();
            inner.expired += old.len() as u64;
            gone.extend(old.iter().filter_map(|k| inner.map.remove(k)));
        }
        let over_entries = limits.max_entries > 0 && inner.map.len() > limits.max_entries;
        let over_bytes = |m: &HashMap<K, Entry<V>>| !self.spill && limits.max_bytes > 0 && m.values().map(|e| e.bytes).sum::<u64>() > limits.max_bytes;
        if over_entries || over_bytes(&inner.map) {
            let mut order: Vec<(u64, K)> = inner.map.iter().filter(|(k, e)| free(k, e)).map(|(k, e)| (e.tick, k.clone())).collect();
            order.sort_by_key(|(t, _)| *t);
            for (_, k) in order {
                let too_many = limits.max_entries > 0 && inner.map.len() > limits.max_entries;
                if !too_many && !over_bytes(&inner.map) {
                    break;
                }
                if let Some(e) = inner.map.remove(&k) {
                    inner.dropped += 1;
                    gone.push(e);
                }
            }
        }
        gone
    }
}

impl<K: Eq + Hash + Clone + Send + Sync + 'static, V: Clone + Send + Sync + 'static> Managed for Registry<K, V> {
    fn stats(&self) -> Stats {
        let inner = self.inner.lock().unwrap();
        Stats {
            name: self.name,
            entries: inner.map.len(),
            resident_bytes: inner.map.values().map(|e| e.bytes).sum(),
            limits: self.limits(),
            dropped: inner.dropped,
            expired: inner.expired,
            spilled: inner.spilled,
        }
    }

    fn sweep(&self) {
        self.sweep_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn least_recently_used_goes_first() {
        let r: Registry<String, u32> = Registry::new("t", Limits { max_entries: 2, ..Default::default() });
        r.insert("a".into(), 1, 0);
        r.insert("b".into(), 2, 0);
        assert_eq!(r.get("a"), Some(1));
        r.insert("c".into(), 3, 0);
        assert_eq!(r.peek("b"), None);
        assert_eq!(r.peek("a"), Some(1));
        assert_eq!(r.peek("c"), Some(3));
        assert_eq!(r.stats().dropped, 1);
    }

    #[test]
    fn byte_budget_drops_or_names_spills() {
        let r: Registry<u32, u32> = Registry::new("t", Limits { max_bytes: 100, ..Default::default() });
        r.insert(1, 1, 60);
        r.insert(2, 2, 60);
        assert_eq!(r.keys(), vec![2]);
        let s: Registry<u32, u32> = Registry::spilling("s", Limits { max_bytes: 100, ..Default::default() });
        s.insert(1, 1, 60);
        s.insert(2, 2, 60);
        s.insert(3, 3, 60);
        assert_eq!(s.len(), 3);
        let out: Vec<u32> = s.over_budget(Some(&3)).into_iter().map(|(k, _)| k).collect();
        assert_eq!(out, vec![1, 2]);
        s.set_bytes(&1, 0);
        s.set_bytes(&2, 0);
        assert!(s.over_budget::<u32>(None).is_empty());
        assert_eq!(s.resident_bytes(), 60);
        assert_eq!(s.stats().spilled, 2);
    }

    #[test]
    fn idle_entries_expire_unless_in_use() {
        let r: Registry<u32, Arc<()>> =
            Registry::new("t", Limits { idle: Some(Duration::ZERO), ..Default::default() }).in_use(|v| Arc::strong_count(v) > 1);
        let held = r.get_or_insert_with(1, || (Arc::new(()), 0));
        r.insert(2, Arc::new(()), 0);
        r.sweep_now();
        assert!(r.contains(&1));
        assert!(!r.contains(&2));
        drop(held);
        r.sweep_now();
        assert!(r.is_empty());
        assert_eq!(r.stats().expired, 2);
    }

    #[test]
    fn settings_from_the_environment() {
        std::env::set_var("THETA_REGISTRY_TEST_LIMIT", "7");
        assert_eq!(setting("REGISTRY_TEST_LIMIT", 3), 7);
        assert_eq!(setting("REGISTRY_TEST_OTHER", 3), 3);
        assert!(memory_share_mb(0.25, 64) >= 64);
    }
}
