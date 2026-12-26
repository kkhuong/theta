//! Solve cache on disk: a repeated question is answered from the last answer.
//!
//! [`crate::call`] passes the solving operations through [`through`]: `nash` (enumerated and
//! Monte Carlo), `postflop_solve`, `postflop_solve_multiway`, `postflop_report` and `postflop_patterns`. The key is a
//! SHA-256 of
//!
//! - the operation's arguments that can change the result, normalised: object keys sorted,
//!   the schema's top-level defaults filled in (so `{"iterations": 300}` and nothing are the
//!   same question), whole numbers written one way (`20` = `20.0`), whitespace removed from
//!   range strings (any key containing `range`), `null` = left out; without the fields that cannot change it
//!   ([`IGNORED`]: threads, memory limits, progress, the save path, the session handle, ..);
//! - a file named by the arguments counts by its content, not its name: it is read once and put into the arguments
//!   (`theta_study::inputs::resolve`), and the key and the solve both use that reading. `postflop_solve_multiway`
//!   with `load` (go on from a saved game) always solves;
//! - for a preflop solve with `postflop: leafnet`, the contents of the nets in use (`THETA_LEAFNET*` can switch them
//!   without another build);
//! - theta's version, the build (size and time of the running program, so that a rebuilt
//!   program never answers from an older one's results) and the compat mode (`THETA_COMPAT`);
//! - `THETA_DEVICE`, where it names a device other than `auto` and the answer depends on it (`device_from_env`).
//!
//! An entry is `<key>.json` (the result as JSON and text, when and how fast it was solved) and,
//! where the operation keeps a solved tree, the tree as a file beside it:
//!
//! - `postflop_solve` always (theta's native `.theta` save, written into the cache if the call
//!   did not ask for one): a hit reopens it with `postflop_load` under the call's `handle`, so
//!   `postflop_node`, locks and saves work as after a solve. A `.cfr` save is not cached.
//! - `nash`, `postflop_solve_multiway`: the file the call saved (`save`), if it did. A later call
//!   with `save` gets a copy; one that asks for a save the entry lacks solves again.
//!
//! Monte Carlo (`nash` with `engine: monte_carlo`) is noisy: its result depends on the seed and,
//! with more than one thread, on how the threads interleave. The rule: the seed is part of the
//! key (default 1, as the solver itself uses), so the cache answers only the same deals from the
//! same seed. With `threads: 1` that answer is exactly what a new run would give; with more it
//! is an equivalent run of the same seed (a new one differs by sampling noise only). The hit
//! says which (`cache.provenance`: seed, deals, runouts, threads, `repeatable`). A call that
//! wants a fresh sample changes `seed` or passes `cache: false`.
//!
//! Not cached: `cache: false`, `estimate_only`, calls with other files to write (`nash`
//! `save_viewer` / `export` / `json_export` / `pio_export`), failures and cancelled runs. `postflop_report`'s
//! `refresh: true` solves again and replaces the entry.
//!
//! Where: `THETA_CACHE_DIR`, else `~/Library/Caches/theta` (macOS), `$XDG_CACHE_HOME/theta` or
//! `~/.cache/theta` (Linux), `%LOCALAPPDATA%\theta\cache` (Windows). Size: `THETA_CACHE_MB`
//! (default 2048), and never more than a tenth of the free disk space (free + the cache's own
//! size); after each store the least recently used entries (by file time, which a hit
//! renews) are removed until the cache fits. `THETA_CACHE=off` turns it off (`cargo test` sets
//! that in `.cargo/config.toml`). An entry that cannot be read, or was written by another
//! version, build or mode, is a miss and is removed. `theta cache stats|clear`.
//!
//! **Pinned entries** (fast packs, theta-study's `packs`): a call with `cache_pin: "<pack>"` (not part of the
//! key, never passed to the operation) stores its entry with a `<key>.pin` file naming the pack. Pinned entries
//! are never evicted and do not count toward the size limit; a pinned `postflop_solve` keeps its tree with 16-bit
//! strategies (`save_precision: strategy16`, about 4x smaller, EVs within about 1e-4 of the pot when reopened); `theta cache clear` removes them too, and
//! [`Cache::unpin`] (`fast_pack clear`) removes one pack's. A call with `cache_pin` is solved to be kept: where its answer
//! cannot be (the cache is off, the call is one it does not answer, the disk is full) it is an error. They are still misses after theta is rebuilt or
//! updated, like every entry: a pack is solved again after an update.

use crate::Output;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use theta_runtime::files::{write_whole, Staged};

/// The operations the cache answers.
pub const OPERATIONS: [&str; 5] = ["nash", "postflop_solve", "postflop_solve_multiway", "postflop_report", "postflop_patterns"];

/// Top-level arguments that do not change a result.
const IGNORED: [&str; 12] = [
    "cache_pin",
    "save_precision",
    "threads",
    "progress",
    "cache",
    "memory_mb",
    "memory_limit_mb",
    "estimate_limit",
    "refresh",
    "handle",
    "save",
    "save_settings",
];

/// Arguments that make a call write files the cache does not keep: such calls always solve.
const WRITES: [&str; 4] = ["save_viewer", "export", "json_export", "pio_export"];

/// Entry layout; a change makes older entries misses.
/// 2: the answer (`json`, `text`) is kept as one string (`body`) with its SHA-256 (`sum`): a damaged entry (a flipped
/// digit is still JSON) is found and solved again, not served. The tree file's own SHA-256 is `artifact_sum`.
const FORMAT: u64 = 2;

const DEFAULT_MB: u64 = 2048;

/// A cache directory with its size limit and the identity of the program that reads it.
#[derive(Clone, Debug)]
pub struct Cache {
    pub dir: PathBuf,
    pub limit_bytes: u64,
    /// theta's version and build, part of every key.
    pub version: String,
    pub build: String,
}

/// In the key of a call whose amounts hundredths of a chip cannot hold (an ante of 0.125 with a big blind of 1): its answer is
/// the exact hand's, not the one with rounded amounts that theta gave until 2026-12-24. The key of every other call is as it was.
const FINER: &str = "\namounts counted finer than hundredths of a chip";

/// The directory the cache uses on this system (see the module documentation): theta's cache
/// directory, shared with the preflop table cache (`tables/` in it, theta-preflop's
/// `native::mapped`), whose files this cache neither counts nor removes.
pub fn default_dir() -> Option<PathBuf> {
    theta_preflop::native::mapped::cache_dir()
}

/// Whether `THETA_CACHE` turns the cache off (`off`, `0`, `false`, `no`).
pub fn disabled_by_env() -> bool {
    theta_runtime::cache::disabled_by_env()
}

/// The running program: its size and modification time (nanoseconds), once per process.
pub(crate) fn build_stamp() -> String {
    static STAMP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    STAMP
        .get_or_init(|| {
            std::env::current_exe()
                .and_then(std::fs::metadata)
                .map(|m| {
                    let time = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
                    format!("{}-{}", m.len(), time)
                })
                .unwrap_or_else(|_| "unknown".into())
        })
        .clone()
}

impl Cache {
    /// The cache of this program, from the environment; `None` when it is off or has no place.
    pub fn from_env() -> Option<Cache> {
        if disabled_by_env() {
            return None;
        }
        let mb = std::env::var("THETA_CACHE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(DEFAULT_MB);
        Some(Cache { dir: default_dir()?, limit_bytes: mb << 20, version: env!("CARGO_PKG_VERSION").into(), build: build_stamp() })
    }

    fn entry(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    fn artifact(&self, key: &str, ext: &str) -> PathBuf {
        self.dir.join(format!("{key}.{ext}"))
    }

    /// The key of a call: hex SHA-256 of the identity and the normalised arguments.
    pub fn key(&self, name: &str, args: &Value) -> String {
        let canon = canonical(name, args);
        let post = &canon["postflop"];
        // The answers the leaf nets make: `leafnet`, and `three_way` (the three-player net, also under `realization`).
        let leafnet = name == "nash" && (post["type"] == "leafnet" || post == "leafnet" || post["three_way"] == true);
        let text = format!(
            "theta solve cache {FORMAT}\n{}\n{}\n{}\n{}\n{name}\n{}{}{}",
            self.version,
            self.build,
            theta_preflop::compat::name(),
            rounding_identity(),
            serde_json::to_string(&canon).unwrap_or_default(),
            if leafnet { format!("\n{}", theta_preflop::realize::leafnet::identity()) } else { String::new() },
            device_from_env(name, &canon)
        ) + if self.is_counted_finer(name, args) { FINER } else { "" };
        let digest = Sha256::digest(text.as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Whether the call's amounts need more than hundredths of a chip ([`theta_preflop::grain`]).
    pub fn is_counted_finer(&self, name: &str, args: &Value) -> bool {
        if theta_preflop::compat::hrc() {
            return false;
        }
        match name {
            "nash" => crate::nash::amounts::finer_than_hundredths(args),
            "postflop_solve_multiway" => crate::postflop::multiway::finer_than_hundredths(args),
            // A report's or a pattern's spot is an argument of its own.
            _ => [args, &args["spot"]].into_iter().any(theta_study::spots::icm::finer_than_hundredths),
        }
    }

    /// Runs `solve` (the operation without the cache) for `name`, or answers from the cache.
    /// `args` may carry `cache: false`; `solve` never sees `cache`.
    pub fn through(&self, name: &str, args: &Value, solve: impl FnOnce(&Value) -> Result<Output, String>) -> Result<Output, String> {
        let Some(plan) = Plan::of(name, args) else {
            let out = solve(&strip_cache_flag(args))?;
            // (Said before the solve where it can be: [`through`].)
            return if pin_of(args).is_some() { Err(unkept(&out, "the cache does not answer this call")) } else { Ok(out) };
        };
        let key = self.key(name, &plan.args);
        if !plan.refresh {
            if let Some(hit) = self.lookup(name, &key, &plan) {
                // A pack that asks for an answer the cache had keeps it from now on.
                if let Some(Err(e)) = plan.pin.as_ref().map(|pack| self.keep_for(&key, pack)) {
                    return Err(unkept(&hit, &e));
                }
                return Ok(hit);
            }
        }
        let mut run_args = plan.args.clone();
        // postflop_solve keeps its tree: into the cache if the call does not save it.
        let mut injected = (plan.keeps_tree && plan.save.is_none()).then(|| self.artifact(&key, &format!("{}.tmp.theta", unique())));
        // A folder that takes no file: solved without the cache; a fast pack, which is solved to be kept, is not solved at all.
        if let Some(e) = injected.as_ref().and_then(|p| std::fs::create_dir_all(&self.dir).and_then(|()| theta_runtime::files::check_writable(p)).err()) {
            if plan.pin.is_some() {
                return Err(format!("the solve cache takes no file, so the answer cannot be kept: {}: {e}", self.dir.display()));
            }
            injected = None;
        }
        if let Some(path) = &injected {
            run_args["save"] = json!(path.to_string_lossy());
            // A fast pack's trees: 16-bit strategies, a quarter of the disk.
            if plan.pin.is_some() {
                run_args["save_precision"] = json!("strategy16");
            }
        }
        // The caller's own file: a copy of what this solve writes there, made as it is written. What lies there after the solve may be
        // another call's (two spots saved to one path at once).
        let own = plan.save.as_ref().map(|to| {
            let ext = if plan.save_ext.is_empty() { "theta" } else { &plan.save_ext };
            let _ = std::fs::create_dir_all(&self.dir);
            Staged::made(self.artifact(&key, &format!("{ext}.{}.tmp", unique())), to.as_ref())
        });
        let started = Instant::now();
        let (result, written) = match (&plan.save, &own) {
            (Some(to), Some(own)) => theta_runtime::files::keeping(to.as_ref(), own.file(), self.limit_bytes, || solve(&run_args)),
            _ => (solve(&run_args), None),
        };
        let seconds = started.elapsed().as_secs_f64();
        let mut out = match result {
            Ok(out) => out,
            Err(e) => {
                if let Some(path) = &injected {
                    let _ = std::fs::remove_file(path);
                }
                return Err(e);
            }
        };
        // A file that was not written (a full disk): what lies at `save` may be another spot's, and an answer that says "not saved" is
        // not to be repeated. Neither is kept. The cache's own file nobody asked for: nothing is said of it, but to a fast pack,
        // which is solved to be kept.
        if let Some(why) = theta_runtime::unsaved::why(&out.json).map(str::to_string) {
            if injected.is_some() {
                if plan.pin.is_some() {
                    return Err(unkept(&out, &why));
                }
                theta_runtime::unsaved::forget(&mut out.json, &mut out.text);
            }
            return Ok(out);
        }
        // A run stopped before its end (a cancelled job) is not the answer to the question: not kept. Nor is one with the cheap
        // bunching method where exact was refused (a memory limit): the same question gets exact where there is room.
        let second_best = out.json["run"]["bunching"].get("why_not_exact").is_some();
        let cancelled = out.json["cancelled"] == json!(true) || out.json["run"]["cancelled"] == json!(true);
        if second_best || cancelled {
            if let Some(path) = &injected {
                let _ = std::fs::remove_file(path);
                if let Some(m) = out.json.as_object_mut() {
                    m.remove("saved");
                }
            }
            // (A pack that was stopped says that, whatever else its last spot lacked.)
            if let (true, true, Some(why)) = (second_best && !cancelled, plan.pin.is_some(), out.json["run"]["bunching"]["why_not_exact"].as_str()) {
                return Err(unkept(&out, why));
            }
            return Ok(out);
        }
        let mut stored = out.json.clone();
        if let Some(m) = stored.as_object_mut() {
            m.remove("saved");
            if plan.keeps_tree {
                m.remove("handle");
            }
        }
        if injected.is_some() {
            if let Some(m) = out.json.as_object_mut() {
                m.remove("saved");
            }
        }
        let artifact = match (&injected, &plan.save) {
            (Some(path), _) => Some((path.clone(), "theta".to_string())),
            (None, Some(_)) => own.as_ref().map(|own| (own.file().to_path_buf(), plan.save_ext.clone())),
            _ => None,
        };
        // Its file could not be copied, or nobody saw it written: an answer that names a file is not kept without it.
        let copied = match written {
            Some(Err(e)) => Err(format!("could not keep the solved tree: {e}")),
            None if own.is_some() => Err("the solve did not say that it wrote its file".to_string()),
            _ => Ok(()),
        };
        // A cache that cannot be written is no reason to fail the call, but for a fast pack, which is solved to be kept.
        if let Err(e) = copied.and_then(|()| self.store(name, &key, &plan, &stored, &out.text, seconds, artifact)) {
            if plan.pin.is_some() {
                return Err(unkept(&out, &e));
            }
        }
        Ok(out)
    }

    /// The cached answer of a call, without solving (and, for postflop_solve, its spot reopened); None on a miss
    /// or when the call is one the cache does not answer.
    pub fn answer(&self, name: &str, args: &Value) -> Option<Output> {
        let plan = Plan::of(name, args)?;
        let key = self.key(name, &plan.args);
        self.lookup(name, &key, &plan)
    }

    /// Whether the cache has a current answer to a call (same version, build and mode), without reading it.
    pub fn has(&self, name: &str, args: &Value) -> bool {
        let Some(plan) = Plan::of(name, args) else { return false };
        let key = self.key(name, &plan.args);
        let Ok(bytes) = std::fs::read(self.entry(&key)) else { return false };
        let Ok(entry) = serde_json::from_slice::<Value>(&bytes) else { return false };
        entry["format"] == FORMAT
            && entry["version"] == self.version.as_str()
            && entry["build"] == self.build.as_str()
            && entry["compat"] == theta_preflop::compat::name()
            && entry["artifact"].as_str().is_none_or(|ext| self.artifact(&key, ext).is_file())
    }

    /// Removes the entries pinned for `pack`; returns how many.
    pub fn unpin(&self, pack: &str) -> usize {
        let mut n = 0;
        for (key, path) in self.files() {
            if path.extension().is_some_and(|e| e == "pin") && std::fs::read_to_string(&path).is_ok_and(|p| p == pack) {
                self.remove(&key);
                n += 1;
            }
        }
        n
    }

    /// Entries and bytes pinned for each pack.
    pub fn pinned(&self) -> Value {
        let mut packs: std::collections::BTreeMap<String, (u64, u64)> = Default::default();
        let files = self.files();
        for (key, path) in &files {
            if path.extension().is_some_and(|e| e == "pin") {
                let pack = std::fs::read_to_string(path).unwrap_or_default();
                let bytes: u64 = files.iter().filter(|(k, _)| k == key).filter_map(|(_, p)| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
                let e = packs.entry(pack).or_default();
                e.0 += 1;
                e.1 += bytes;
            }
        }
        json!(packs.into_iter().map(|(p, (n, b))| json!({"pack": p, "entries": n, "bytes": b})).collect::<Vec<_>>())
    }

    fn lookup(&self, name: &str, key: &str, plan: &Plan) -> Option<Output> {
        let path = self.entry(key);
        let bytes = std::fs::read(&path).ok()?;
        let entry: Value = match serde_json::from_slice::<Value>(&bytes).ok().and_then(|mut e| {
            // The answer, checked against its sum, put back where the rest of this function reads it.
            let body = e["body"].as_str()?;
            if e["sum"].as_str() != Some(sha256_hex(body.as_bytes()).as_str()) {
                return None;
            }
            let body: Value = serde_json::from_str(body).ok()?;
            e["json"] = body["json"].clone();
            e["text"] = body["text"].clone();
            Some(e)
        }) {
            Some(v) => v,
            None => {
                self.remove(key);
                return None;
            }
        };
        let same = entry["format"] == FORMAT
            && entry["version"] == self.version.as_str()
            && entry["build"] == self.build.as_str()
            && entry["compat"] == theta_preflop::compat::name()
            && entry["operation"] == name
            && entry["json"].is_object();
        if !same {
            self.remove(key);
            return None;
        }
        let artifact = entry["artifact"].as_str().map(|ext| self.artifact(key, ext));
        if let Some(a) = &artifact {
            let whole = sha256_of_file(a).ok().is_some_and(|sum| entry["artifact_sum"].as_str() == Some(sum.as_str()));
            if !whole {
                // Another program may be between placing the tree and its entry: both are good in a moment.
                if !self.being_stored(key) && std::fs::read(&path).is_ok_and(|now| now == bytes) {
                    self.remove(key);
                }
                return None;
            }
        }
        // A file with the strategies alone cannot be solved on, and the call that asks for a whole one was given it without a word: it solves.
        if plan.save.is_some() && !plan.small && entry["small"] == true {
            return None;
        }
        // The tree is needed to reopen the spot, or to give a copy to a call that saves.
        if (plan.keeps_tree || plan.save.is_some()) && artifact.as_ref().is_none_or(|a| !ext_matches(a, &plan.save_ext)) {
            return None;
        }
        let mut json = entry["json"].clone();
        if plan.keeps_tree {
            let file = artifact.as_ref()?.to_string_lossy().to_string();
            let mut load = json!({"file": file});
            if let Some(h) = plan.handle.as_ref() {
                load["handle"] = json!(h);
            }
            // What the call asked for holds for what is done with the spot next; the file does not say it.
            if plan.args["device"].is_string() {
                load["device"] = plan.args["device"].clone();
            }
            let opened = theta_study::spots::load_cached(&load).ok()?;
            json["handle"] = opened.json["handle"].clone();
            // The answer is of the solve, what is open may be held rounded.
            if let Some(note) = opened.json.get("storage_note") {
                json["storage_note"] = note.clone();
            }
        }
        let mut unsaved = None;
        if let (Some(to), Some(from)) = (&plan.save, &artifact) {
            match theta_runtime::files::copy_whole(from, to.as_ref()) {
                Ok(bytes) => {
                    let mut saved = json!({"file": to, "bytes": bytes, "from_cache": true});
                    if plan.save_ext == "theta" || plan.save_ext.is_empty() {
                        saved["format"] = json!("theta");
                    }
                    json["saved"] = saved;
                }
                // No such folder: the operation says so. A full disk: solving again would not make room.
                Err(e) => {
                    theta_runtime::files::check_writable(to.as_ref()).ok()?;
                    unsaved = Some(format!("{to}: {e}"));
                }
            }
        }
        let warning = unsaved.zip(json.as_object_mut()).map(|(e, m)| {
            let monte_carlo = m.get("engine").is_some_and(|e| e == "monte_carlo");
            let in_words = |w: &str| if monte_carlo { json!({"kind": "not_saved", "message": w}) } else { json!(w) };
            format!("\nwarning: {}", theta_runtime::unsaved::mark(m, &e, "", in_words))
        });
        // Renew the entry for the least-recently-used order.
        touch(&path);
        if let Some(a) = &artifact {
            touch(a);
        }
        let solved = entry["stored_at"].as_u64().unwrap_or(0);
        let seconds = entry["solve_seconds"].as_f64().unwrap_or(0.0);
        let mut info = json!({
            "key": key, "solved_at": solved, "solve_seconds": seconds, "version": entry["version"],
            "compat": entry["compat"],
        });
        if !entry["provenance"].is_null() {
            info["provenance"] = entry["provenance"].clone();
        }
        if let Some(m) = json.as_object_mut() {
            m.insert("cached".into(), json!(true));
            m.insert("cache".into(), info);
        }
        let text = format!(
            "(cached: solved {} ago in {:.1} s; cache: false solves again)\n{}{}",
            age_text(solved),
            seconds,
            entry["text"].as_str().unwrap_or(""),
            warning.unwrap_or_default()
        );
        Some(Output { json, text })
    }

    #[allow(clippy::too_many_arguments)]
    fn store(
        &self,
        name: &str,
        key: &str,
        plan: &Plan,
        json: &Value,
        text: &str,
        seconds: f64,
        artifact: Option<(PathBuf, String)>,
    ) -> Result<(), String> {
        // Everything is written beside its place first, and only then put there: a full disk leaves an older answer to this
        // question as it was, with its tree and its pin, and nothing of this one.
        let mut tree = None;
        if let Some((made, ext)) = artifact {
            let ext = if ext.is_empty() { "theta".to_string() } else { ext };
            let to = self.artifact(key, &ext);
            let staged = Staged::made(made, &to);
            std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
            let sum = sha256_of_file(staged.file()).map_err(|e| format!("could not keep the solved tree: {e}"))?;
            tree = Some((staged, to, ext, sum));
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let body = serde_json::to_string(&json!({"json": json, "text": text})).map_err(|e| e.to_string())?;
        let stored_at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let entry = json!({
            "format": FORMAT, "version": self.version, "build": self.build, "compat": theta_preflop::compat::name(),
            "operation": name, "stored_at": stored_at, "solve_seconds": seconds, "provenance": plan.provenance,
            "artifact": tree.as_ref().map(|t| &t.2), "small": tree.is_some() && plan.small, "artifact_sum": tree.as_ref().map(|t| &t.3), "sum": sha256_hex(body.as_bytes()), "body": body,
        });
        let path = self.entry(key);
        let entry = Staged::new(&path, serde_json::to_vec(&entry).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let pin = plan.pin.as_ref().map(|pack| Staged::new(&self.artifact(key, "pin"), pack)).transpose().map_err(|e| e.to_string())?;
        // From here on only names change. The entry's fails after its tree's (Windows, a program that holds it): a tree without an
        // entry goes; under an older entry it stays, whose reader finds that the two do not fit.
        if let Some((tree, to, ..)) = tree {
            tree.place().map_err(|e| format!("could not keep the solved tree: {e}"))?;
            if let Err(e) = entry.place() {
                if !path.exists() {
                    let _ = std::fs::remove_file(to);
                }
                return Err(e.to_string());
            }
        } else {
            entry.place().map_err(|e| e.to_string())?;
        }
        if let Some(pin) = pin {
            pin.place().map_err(|e| e.to_string())?;
        }
        self.evict();
        Ok(())
    }

    /// Pins the answer `key` for `pack`; one that a pack keeps already stays that pack's.
    fn keep_for(&self, key: &str, pack: &str) -> Result<(), String> {
        let pin = self.artifact(key, "pin");
        if std::fs::read_to_string(&pin).is_ok_and(|p| !p.is_empty()) {
            return Ok(());
        }
        write_whole(&pin, pack).map_err(|e| e.to_string())
    }

    /// Pins the answer the cache has to a call for `pack`, without solving. An error where it has none.
    pub fn pin(&self, name: &str, args: &Value, pack: &str) -> Result<(), String> {
        let plan = Plan::of(name, args).filter(|_| self.has(name, args)).ok_or("the solve cache has no answer to this call")?;
        self.keep_for(&self.key(name, &plan.args), pack)
    }

    /// Whether a store of `key` is under way: its entry lies beside its place (`Staged`) until the tree is in its own.
    fn being_stored(&self, key: &str) -> bool {
        self.files().iter().any(|(k, path)| k == key && Self::in_use(path))
    }

    /// A temporary file of a store that may still run.
    fn in_use(path: &Path) -> bool {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        (name.ends_with(".tmp") || name.ends_with(".tmp.theta"))
            && std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |age| age.as_secs() < 3600))
    }

    /// Removes an entry, its tree and its pin. A temporary file may be another process's, about to become an answer: it goes only
    /// when it is an hour old, left behind by a program that ended (they live for the moment of a store).
    fn remove(&self, key: &str) {
        for (k, path) in self.files() {
            if k == key && !Self::in_use(&path) {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// Every file of the cache with the key it belongs to.
    fn files(&self) -> Vec<(String, PathBuf)> {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        dir.flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let key = name.split('.').next()?.to_string();
                (key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (key, e.path()))
            })
            .collect()
    }

    /// Entries (key, bytes, last use) from the least recently used; pinned entries (fast packs) are not listed:
    /// they are neither counted nor evicted.
    fn entries(&self) -> Vec<(String, u64, SystemTime)> {
        let files = self.files();
        let pinned: std::collections::HashSet<&String> =
            files.iter().filter(|(_, p)| p.extension().is_some_and(|e| e == "pin")).map(|(k, _)| k).collect();
        let mut by_key: std::collections::HashMap<String, (u64, SystemTime)> = std::collections::HashMap::new();
        for (key, path) in files.iter().filter(|(k, _)| !pinned.contains(k)).cloned() {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let time = meta.modified().unwrap_or(UNIX_EPOCH);
            let e = by_key.entry(key).or_insert((0, UNIX_EPOCH));
            e.0 += meta.len();
            if path.extension().is_some_and(|x| x == "json") || e.1 == UNIX_EPOCH {
                e.1 = e.1.max(time);
            }
        }
        let mut list: Vec<_> = by_key.into_iter().map(|(k, (b, t))| (k, b, t)).collect();
        list.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
        list
    }

    /// The limit in force: [`Cache::limit_bytes`], and never more than a tenth of the disk space
    /// the cache could have (free space plus what it holds now), so a full disk empties it.
    pub fn effective_limit(&self, total: u64) -> u64 {
        match free_disk_bytes(&self.dir) {
            Some(free) => self.limit_bytes.min((free + total) / 10),
            None => self.limit_bytes,
        }
    }

    /// Removes the least recently used entries until the cache fits its limit.
    pub fn evict(&self) {
        let list = self.entries();
        let mut total: u64 = list.iter().map(|e| e.1).sum();
        let limit = self.effective_limit(total);
        for (key, bytes, _) in list {
            if total <= limit {
                break;
            }
            self.remove(&key);
            total -= bytes;
        }
    }

    /// Entries, bytes, limit and place.
    pub fn stats(&self) -> Value {
        let list = self.entries();
        let bytes: u64 = list.iter().map(|e| e.1).sum();
        let mut v = json!({"dir": self.dir, "entries": list.len(), "bytes": bytes, "limit_bytes": self.limit_bytes,
               "effective_limit_bytes": self.effective_limit(bytes), "free_disk_bytes": free_disk_bytes(&self.dir),
               "version": self.version, "compat": theta_preflop::compat::name()});
        // Fast packs' entries (not counted above), when there are any.
        let pinned = self.pinned();
        if pinned.as_array().is_some_and(|p| !p.is_empty()) {
            v["pinned"] = pinned;
        }
        v
    }

    /// Removes every entry, pinned ones too; returns how many there were.
    pub fn clear(&self) -> usize {
        let keys: std::collections::BTreeSet<String> = self.files().into_iter().map(|(k, _)| k).collect();
        for key in &keys {
            self.remove(key);
        }
        keys.len()
    }
}

/// The call through the cache of this program (`THETA_CACHE*`), as [`crate::call`] makes it.
pub fn through(name: &str, args: &Value, solve: impl FnOnce(&Value) -> Result<Output, String>) -> Result<Output, String> {
    if !OPERATIONS.contains(&name) {
        return solve(args);
    }
    let cache = Cache::from_env();
    // A fast pack's call is solved to be kept: not at all where that is known not to happen.
    if pin_of(args).is_some() {
        if let Some(why) = if cache.is_none() { Some("the solve cache is off (THETA_CACHE)".to_string()) } else { bypass(name, args) } {
            return Err(format!("not solved, the answer could not be kept: {why}"));
        }
    }
    match cache {
        Some(cache) => cache.through(name, args, solve),
        None => solve(&strip_cache_flag(args)),
    }
}

/// Adds the `cache` argument to the schemas of the operations the cache answers.
pub(crate) fn document(list: &mut [crate::Operation]) {
    for op in list.iter_mut().filter(|o| OPERATIONS.contains(&o.name)) {
        if let Some(props) = op.input_schema.get_mut("properties").and_then(Value::as_object_mut) {
            props.insert(
                "cache".into(),
                json!({"type": "boolean", "default": true, "description": "Answer from the solve cache on disk if this question \
                    was solved before (the result then has cached: true and cache {solved_at, solve_seconds, provenance}); \
                    false solves again. Monte Carlo: the seed is part of the question (docs/USAGE.md, \"Solve cache\")."}),
            );
        }
    }
}

/// To a fast pack, whose answer is not kept: why, and the spot it opened is closed (a pack asks for hundreds of them).
fn unkept(out: &Output, why: &str) -> String {
    if let Some(h) = out.json["handle"].as_str() {
        let _ = crate::postflop::close(&json!({"handle": h}));
    }
    format!("solved, but the answer could not be kept in the solve cache: {why}")
}

/// `cache_pin`: the fast pack that keeps the answer.
fn pin_of(args: &Value) -> Option<&str> {
    args["cache_pin"].as_str().filter(|p| !p.is_empty())
}

/// Why the cache does not answer a call, whatever it holds: an argument of it. (Nor one whose files cannot be read, [`Plan::of`].)
fn bypass(name: &str, args: &Value) -> Option<String> {
    let given = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
    if args.get("cache") == Some(&Value::Bool(false)) {
        return Some("cache: false".into());
    }
    if truthy(args.get("estimate_only")) {
        return Some("estimate_only solves nothing".into());
    }
    // `load` goes on from a saved game, which the key would hold by name only (and the file is as large as the game).
    let writes = WRITES.iter().filter(|_| name == "nash");
    if let Some(k) = writes.chain(["load"].iter()).find(|k| given(k)) {
        return Some(format!("a call with {k} is not cached"));
    }
    let ext = args["save"].as_str().map(extension_of).unwrap_or_default();
    (name == "postflop_solve" && !ext.is_empty() && ext != "theta").then(|| format!("a .{ext} file is not cached"))
}

/// The extension of a file name in lower case ("" for none).
fn extension_of(file: &str) -> String {
    Path::new(file).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// What the cache does with one call.
struct Plan {
    /// The arguments without `cache`, as the operation gets them.
    args: Value,
    refresh: bool,
    /// postflop_solve: the solved spot is a session that a hit opens again.
    keeps_tree: bool,
    handle: Option<String>,
    save: Option<String>,
    /// Extension of `save` ("" for none).
    save_ext: String,
    /// The call asks for a file with the strategies alone (`save_precision`), or its fast pack keeps one.
    small: bool,
    provenance: Value,
    /// `cache_pin`: the fast pack that keeps this entry.
    pin: Option<String>,
}

impl Plan {
    fn of(name: &str, args: &Value) -> Option<Plan> {
        let obj = args.as_object()?;
        if bypass(name, args).is_some() {
            return None;
        }
        // The files the call names, read here once for the key and for the solve. One that cannot be read: not
        // cached, and the solve says what is wrong.
        crate::study_host::install();
        let args = &theta_study::inputs::resolve(name, args).ok()?;
        let save = obj.get("save").and_then(Value::as_str).map(str::to_string);
        let save_ext = save.as_deref().map(extension_of).unwrap_or_default();
        let keeps_tree = name == "postflop_solve";
        let monte_carlo = name == "nash" && obj.get("engine").and_then(Value::as_str) == Some("monte_carlo");
        let provenance = if monte_carlo {
            let threads = obj.get("threads").and_then(Value::as_u64).unwrap_or(0);
            json!({
                "seed": obj.get("seed").and_then(Value::as_u64).unwrap_or(1),
                "deals": obj.get("iterations").and_then(Value::as_u64).unwrap_or(1_000_000),
                "runouts": if theta_preflop::compat::hrc() { json!(1) } else { obj.get("runouts").cloned().unwrap_or(json!(crate::nash::DEFAULT_RUNOUTS)) },
                "threads": threads,
                "repeatable": threads == 1,
            })
        } else {
            Value::Null
        };
        let small = args.get("save_precision").and_then(Value::as_str) == Some("strategy16") || save.is_none() && pin_of(args).is_some();
        Some(Plan {
            args: strip_cache_flag(args),
            refresh: truthy(obj.get("refresh")),
            keeps_tree,
            handle: obj.get("handle").and_then(Value::as_str).filter(|h| !h.trim().is_empty()).map(str::to_string),
            save,
            small,
            save_ext: if keeps_tree && save_ext.is_empty() { "theta".into() } else { save_ext },
            provenance,
            pin: pin_of(args).map(str::to_string),
        })
    }
}

/// Free space on the disk of `dir` (or of its nearest existing parent), from `df -Pk`; `None`
/// where there is no `df` (Windows): only `THETA_CACHE_MB` limits the cache there.
fn free_disk_bytes(dir: &Path) -> Option<u64> {
    let mut at = dir;
    while !at.exists() {
        at = at.parent()?;
    }
    // windows: no df there: only THETA_CACHE_MB limits the cache (docs/PLATFORMS.md, open item 8)
    let out = std::process::Command::new("df").arg("-Pk").arg(at).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let kb: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb * 1024)
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

fn strip_cache_flag(args: &Value) -> Value {
    let mut a = args.clone();
    if let Some(m) = a.as_object_mut() {
        m.remove("cache");
        m.remove("cache_pin");
    }
    a
}

fn ext_matches(artifact: &Path, want: &str) -> bool {
    let want = if want.is_empty() { "theta" } else { want };
    artifact.extension().is_some_and(|e| e.eq_ignore_ascii_case(want))
}

fn touch(path: &Path) {
    if let Ok(f) = std::fs::File::options().append(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

fn age_text(stored_at: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let s = now.saturating_sub(stored_at);
    match s {
        0..=119 => format!("{s} s"),
        120..=7199 => format!("{} min", s / 60),
        7200..=172_799 => format!("{} h", s / 3600),
        _ => format!("{} days", s / 86400),
    }
}

/// Arguments that say how far, how fast or how a spot is solved, or what the answer shows, not which spot it is: left
/// out of [`spot_fingerprint`] (with [`IGNORED`] and [`WRITES`]). An argument not listed here counts as part of the
/// spot (a new one makes results look stale rather than current).
const NOT_THE_SPOT: [&str; 31] = [
    "accuracy",
    "storage",
    "spike_guard",
    "spike_grace",
    "max_iterations",
    "iterations",
    "time_limit",
    "check_every",
    "mode",
    "seed",
    "rng_state",
    "target_ci",
    "ci_interval",
    "target_exploitability",
    "estimate_only",
    "estimate_limit",
    "algorithm",
    "cfr_variant",
    "device",
    "gpu_share",
    "prune",
    "low_memory",
    "isomorphic",
    "sampling",
    "hands",
    "detail",
    "display",
    "trace",
    "plots",
    "full",
    "nodes",
];

/// The spot a solving call's arguments describe, as 16 hex digits: the cache's normalised arguments ([`canonical`]:
/// the schema's defaults filled in, keys sorted, whole numbers one way, range texts without spaces) without the
/// arguments that only set the solving or the output ([`NOT_THE_SPOT`], [`IGNORED`], [`WRITES`]). Two calls for the
/// same spot have the same fingerprint whatever their accuracy, iterations, mode, threads or files; any change of
/// the spot (board, pot, stacks, blinds, ante, ranges, bet sizes, payouts, engine, models, ...) changes it. The app
/// compares the fingerprint of the result on screen with the form's to mark a result the form no longer matches
/// (2026-12-17 audit: an edited spot kept its old strategy on screen with no sign).
pub fn spot_fingerprint(name: &str, args: &Value) -> String {
    // Filtered, not removed in place: the map keeps its order, and `remove` would move its last key (the canonical
    // order is sorted).
    let canon: Map<String, Value> = match canonical(name, args) {
        Value::Object(m) => m.into_iter().filter(|(k, _)| !NOT_THE_SPOT.contains(&k.as_str()) && !WRITES.contains(&k.as_str())).collect(),
        _ => Map::new(),
    };
    let text = format!("theta spot 1\n{name}\n{}", serde_json::to_string(&canon).unwrap_or_default());
    Sha256::digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The `spot_fingerprint` operation.
pub fn fingerprint_op(args: &Value) -> Result<Output, String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Args {
        operation: String,
        args: Value,
        #[serde(default)]
        result: Option<String>,
    }
    let a: Args = serde_json::from_value(args.clone()).map_err(|e| format!("invalid arguments: {e}"))?;
    if !crate::operations().iter().any(|o| o.name == a.operation) {
        return Err(format!("unknown operation \"{}\"", a.operation));
    }
    if !a.args.is_object() {
        return Err("args: the operation's arguments (an object)".into());
    }
    let fingerprint = spot_fingerprint(&a.operation, &a.args);
    let stale = a.result.as_ref().map(|r| r.trim() != fingerprint);
    let text = match stale {
        Some(true) => format!("{fingerprint}: stale, the spot is not the one the result was solved for ({})", a.result.unwrap_or_default()),
        Some(false) => format!("{fingerprint}: the result matches the spot"),
        None => fingerprint.clone(),
    };
    Ok(Output { json: json!({"fingerprint": fingerprint, "stale": stale}), text })
}

pub fn fingerprint_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["operation", "args"],
        "properties": {
            "operation": {"type": "string", "description": "The solving operation of the spot: nash, postflop_solve, postflop_solve_multiway, postflop_report, postflop_patterns (any operation)."},
            "args": {"type": "object", "description": "Its arguments, as a solve call or the spot form sends them."},
            "result": {"type": "string", "description": "The fingerprint of the spot the result on screen was solved for (this operation on the solve's own arguments): the answer then says whether the spot still matches it (stale)."},
        }
    })
}

/// The key's line for a device that only `THETA_DEVICE` asks for: `gpu_only` must refuse what the GPU does not run, not
/// answer from a CPU's solve, and an answer says where it was solved. Empty without the variable, so those keys stay as
/// they were, and where the answer does not depend on it: a `device` argument decides before it. The flops of a hand with realization ask the variable alone, so
/// there it counts beside the argument.
fn device_from_env(name: &str, canon: &Value) -> String {
    let post = &canon["postflop"];
    let flops = name == "nash" && (post["type"] == "realization" || post == "realization");
    let named = canon["device"].as_str().is_some_and(|d| d != "auto");
    if named && !flops {
        return String::new();
    }
    match theta_runtime::device::requested(None) {
        d if d == "auto" => String::new(),
        d => format!("\nTHETA_DEVICE {d}"),
    }
}

/// The arguments as the key sees them (see the module documentation).
pub fn canonical(name: &str, args: &Value) -> Value {
    // Files by their content (nothing is read when `args` went through `Plan::of`, which did it).
    let resolved = theta_study::inputs::resolve(name, args);
    let mut obj = resolved.as_ref().unwrap_or(args).as_object().cloned().unwrap_or_default();
    for k in IGNORED {
        obj.remove(k);
    }
    // What `seats` say is in `bunching` by now (`inputs::resolve`): the same folds named another way are the same solve.
    let spot = if obj.get("spot").is_some_and(Value::is_object) { obj.get_mut("spot").and_then(Value::as_object_mut) } else { Some(&mut obj) };
    if let (Ok(_), Some(m)) = (&resolved, spot) {
        if m.contains_key("bunching") || m.contains_key("seats") {
            m.remove("seats");
            if let Some(b) = m.get_mut("bunching").and_then(Value::as_object_mut).filter(|b| b.contains_key("default")) {
                b.remove("read_from");
            }
        }
    }
    if let Some(op) = crate::operations().into_iter().find(|o| o.name == name) {
        if let Some(props) = op.input_schema["properties"].as_object() {
            for (k, p) in props {
                if let Some(d) = p.get("default") {
                    if !IGNORED.contains(&k.as_str()) && !obj.contains_key(k) {
                        obj.insert(k.clone(), d.clone());
                    }
                }
            }
        }
    }
    // The FGS depth by its number: left out, "auto" and that number are one question.
    let mut args = Value::Object(obj);
    theta_study::equity::name_fgs_depth(&mut args);
    normalise(&args, "")
}

fn normalise(v: &Value, key: &str) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut out = Map::new();
            // A null is an option left out (serde reads both as `None`).
            for k in keys.into_iter().filter(|k| !m[*k].is_null()) {
                out.insert(k.clone(), normalise(&m[k], k));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| normalise(x, key)).collect()),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 9.0e15 => json!(f as i64),
            _ => v.clone(),
        },
        Value::String(s) if key.to_ascii_lowercase().contains("range") => {
            Value::String(s.chars().filter(|c| !c.is_whitespace()).collect())
        }
        _ => v.clone(),
    }
}

#[cfg(test)]
mod tests;

/// The sum of a file, read in pieces: a solved flop is gigabytes.
fn sha256_of_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut sum = Sha256::new();
    std::io::copy(&mut file, &mut sum)?;
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A name part no other writer of the cache folder uses at the same time (this process, this call): two processes or
/// threads solving the same key wrote the same `KEY.tmp.theta` / `KEY.json.tmp`, and the second rename found its file
/// gone (repeat_runs side_by_side: "saving ...tmp.theta: No such file or directory").
fn unique() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// The process-wide 16-bit rounding settings that change answers but are not call arguments (`THETA_STOCHASTIC_ROUNDING`,
/// `THETA_MULTIWAY_STOCHASTIC`, `THETA_EXACT_DITHER`), part of every key: a run with one of them changed must not be
/// answered from a run without it (the 3-player rows round stochastically by default since 2026-12-22).
pub fn rounding_identity() -> String {
    format!(
        "rounding {} {} exact {}",
        theta_postflop::tree::rounding_name(),
        theta_postflop::multiway::tree::rounding_name(),
        theta_postflop::tree::exact_dither() as u8
    )
}
