//! Solve cache on disk: a repeated question is answered from the last answer.
//!
//! [`crate::call`] passes the solving operations through [`through`]: `nash` (enumerated and
//! Monte Carlo), `postflop_solve`, `postflop_solve_multiway` and `postflop_report`. The key is a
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
//!   program never answers from an older one's results) and the compat mode (`THETA_COMPAT`).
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
//! [`Cache::unpin`] (`fast_pack clear`) removes one pack's. They are still misses after theta is rebuilt or
//! updated, like every entry: a pack is solved again after an update.

use crate::Output;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The operations the cache answers.
pub const OPERATIONS: [&str; 4] = ["nash", "postflop_solve", "postflop_solve_multiway", "postflop_report"];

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
            "theta solve cache {FORMAT}\n{}\n{}\n{}\n{name}\n{}{}",
            self.version,
            self.build,
            theta_preflop::compat::name(),
            serde_json::to_string(&canon).unwrap_or_default(),
            if leafnet { format!("\n{}", theta_preflop::realize::leafnet::identity()) } else { String::new() }
        );
        let digest = Sha256::digest(text.as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Runs `solve` (the operation without the cache) for `name`, or answers from the cache.
    /// `args` may carry `cache: false`; `solve` never sees `cache`.
    pub fn through(&self, name: &str, args: &Value, solve: impl FnOnce(&Value) -> Result<Output, String>) -> Result<Output, String> {
        let Some(plan) = Plan::of(name, args) else {
            return solve(&strip_cache_flag(args));
        };
        let key = self.key(name, &plan.args);
        if !plan.refresh {
            if let Some(hit) = self.lookup(name, &key, &plan) {
                // A pack that asks for an answer the cache had keeps it from now on.
                if let Some(pack) = &plan.pin {
                    let _ = std::fs::write(self.artifact(&key, "pin"), pack);
                }
                return Ok(hit);
            }
        }
        let mut run_args = plan.args.clone();
        // postflop_solve keeps its tree: into the cache if the call does not save it.
        let injected = (plan.keeps_tree && plan.save.is_none()).then(|| self.artifact(&key, "tmp.theta"));
        if let Some(path) = &injected {
            let _ = std::fs::create_dir_all(&self.dir);
            run_args["save"] = json!(path.to_string_lossy());
            // A fast pack's trees: 16-bit strategies, a quarter of the disk.
            if plan.pin.is_some() {
                run_args["save_precision"] = json!("strategy16");
            }
        }
        let started = Instant::now();
        let result = solve(&run_args);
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
        // A run stopped before its end (a cancelled job) is not the answer to the question: not kept.
        if out.json["cancelled"] == json!(true) || out.json["run"]["cancelled"] == json!(true) {
            if let Some(path) = &injected {
                let _ = std::fs::remove_file(path);
                if let Some(m) = out.json.as_object_mut() {
                    m.remove("saved");
                }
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
            (Some(path), _) => Some((path.clone(), "theta".to_string(), true)),
            (None, Some(path)) => Some((PathBuf::from(path), plan.save_ext.clone(), false)),
            _ => None,
        };
        // A cache that cannot be written is no reason to fail the call.
        if let Some(pack) = &plan.pin {
            let _ = std::fs::create_dir_all(&self.dir);
            let _ = std::fs::write(self.artifact(&key, "pin"), pack);
        }
        let _ = self.store(name, &key, &plan, &stored, &out.text, seconds, artifact);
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
            let whole = std::fs::read(a).ok().is_some_and(|b| entry["artifact_sum"].as_str() == Some(sha256_hex(&b).as_str()));
            if !whole {
                self.remove(key);
                return None;
            }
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
            let opened = crate::postflop::load(&load).ok()?;
            json["handle"] = opened.json["handle"].clone();
        }
        if let (Some(to), Some(from)) = (&plan.save, &artifact) {
            let bytes = std::fs::copy(from, to).ok()?;
            let mut saved = json!({"file": to, "bytes": bytes, "from_cache": true});
            if plan.save_ext == "theta" || plan.save_ext.is_empty() {
                saved["format"] = json!("theta");
            }
            json["saved"] = saved;
        }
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
            "(cached: solved {} ago in {:.1} s; cache: false solves again)\n{}",
            age_text(solved),
            seconds,
            entry["text"].as_str().unwrap_or("")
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
        artifact: Option<(PathBuf, String, bool)>,
    ) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let mut ext_stored = Value::Null;
        let mut artifact_sum = Value::Null;
        if let Some((from, ext, moved)) = artifact {
            let ext = if ext.is_empty() { "theta".to_string() } else { ext };
            let to = self.artifact(key, &ext);
            let ok = if moved {
                std::fs::rename(&from, &to).is_ok()
            } else {
                let tmp = self.artifact(key, &format!("{ext}.tmp"));
                std::fs::copy(&from, &tmp).is_ok() && std::fs::rename(&tmp, &to).is_ok()
            };
            if !ok {
                if moved {
                    let _ = std::fs::remove_file(&from);
                }
                return Err("could not keep the solved tree".into());
            }
            ext_stored = json!(ext);
            artifact_sum = std::fs::read(&to).map(|b| json!(sha256_hex(&b))).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string(&json!({"json": json, "text": text})).map_err(|e| e.to_string())?;
        let stored_at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let entry = json!({
            "format": FORMAT, "version": self.version, "build": self.build, "compat": theta_preflop::compat::name(),
            "operation": name, "stored_at": stored_at, "solve_seconds": seconds, "provenance": plan.provenance,
            "artifact": ext_stored, "artifact_sum": artifact_sum, "sum": sha256_hex(body.as_bytes()), "body": body,
        });
        let tmp = self.dir.join(format!("{key}.json.tmp"));
        std::fs::write(&tmp, serde_json::to_vec(&entry).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.entry(key)).map_err(|e| e.to_string())?;
        self.evict();
        Ok(())
    }

    /// Removes an entry and its tree.
    fn remove(&self, key: &str) {
        for (k, path) in self.files() {
            if k == key {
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
    match Cache::from_env() {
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
    provenance: Value,
    /// `cache_pin`: the fast pack that keeps this entry.
    pin: Option<String>,
}

impl Plan {
    fn of(name: &str, args: &Value) -> Option<Plan> {
        let obj = args.as_object()?;
        if obj.get("cache") == Some(&Value::Bool(false)) || truthy(obj.get("estimate_only")) {
            return None;
        }
        if name == "nash" && WRITES.iter().any(|k| obj.get(*k).is_some_and(|v| !v.is_null())) {
            return None;
        }
        // Goes on from a saved game, which the key would hold by name only (and the file is as large as the game).
        if obj.get("load").is_some_and(|v| !v.is_null()) {
            return None;
        }
        // The files the call names, read here once for the key and for the solve. One that cannot be read: not
        // cached, and the solve says what is wrong.
        crate::study_host::install();
        let args = &theta_study::inputs::resolve(name, args).ok()?;
        let save = obj.get("save").and_then(Value::as_str).map(str::to_string);
        let save_ext = save
            .as_deref()
            .map(|s| Path::new(s).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default())
            .unwrap_or_default();
        let keeps_tree = name == "postflop_solve";
        if keeps_tree && save.is_some() && !(save_ext.is_empty() || save_ext == "theta") {
            return None;
        }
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
        Some(Plan {
            args: strip_cache_flag(args),
            refresh: truthy(obj.get("refresh")),
            keeps_tree,
            handle: obj.get("handle").and_then(Value::as_str).filter(|h| !h.trim().is_empty()).map(str::to_string),
            save,
            save_ext: if keeps_tree && save_ext.is_empty() { "theta".into() } else { save_ext },
            provenance,
            pin: obj.get("cache_pin").and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_string),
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
            "operation": {"type": "string", "description": "The solving operation of the spot: nash, postflop_solve, postflop_solve_multiway, postflop_report (any operation)."},
            "args": {"type": "object", "description": "Its arguments, as a solve call or the spot form sends them."},
            "result": {"type": "string", "description": "The fingerprint of the spot the result on screen was solved for (this operation on the solve's own arguments): the answer then says whether the spot still matches it (stale)."},
        }
    })
}

/// The arguments as the key sees them (see the module documentation).
pub fn canonical(name: &str, args: &Value) -> Value {
    // Files by their content (nothing is read when `args` went through `Plan::of`, which did it).
    let resolved = theta_study::inputs::resolve(name, args);
    let mut obj = resolved.as_ref().unwrap_or(args).as_object().cloned().unwrap_or_default();
    for k in IGNORED {
        obj.remove(k);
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
    normalise(&Value::Object(obj), "")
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
mod tests {
    use super::*;
    use std::cell::Cell;

    fn temp_cache(tag: &str) -> (theta_runtime::tempdir::TempDir, Cache) {
        let td = theta_runtime::tempdir::TempDir::new(&format!("cache-{tag}"));
        let dir = td.to_path_buf();
        (td, Cache { dir, limit_bytes: 1 << 30, version: "test-1".into(), build: "b".into() })
    }

    #[test]
    fn spot_fingerprint_is_the_spot_not_the_solving() {
        let base = json!({"board": "Ks7d2c", "pot": 6.1, "stack": 37.7, "oop_range": "AA,KK", "ip_range": "QQ, AK", "accuracy": 0.5});
        let fp = |v: &Value| spot_fingerprint("postflop_solve", v);
        let same = |change: Value| {
            let mut v = base.clone();
            for (k, x) in change.as_object().unwrap() {
                v[k] = x.clone();
            }
            fp(&v)
        };
        assert_eq!(fp(&base).len(), 16);
        // Solving, output and file settings, spaces in a range, a default given or not: the same spot.
        for change in [json!({"accuracy": 0.2}), json!({"max_iterations": 50, "threads": 2, "mode": "fast", "storage": "u16"}), json!({"ip_range": "QQ,AK"}),
                       json!({"save": "/tmp/x.theta", "handle": "h1", "hands": true}), json!({"pot": 6.10})] {
            assert_eq!(same(change.clone()), fp(&base), "{change}");
        }
        // The spot itself: a different one.
        for change in [json!({"board": "Kh7d2c"}), json!({"pot": 6}), json!({"stack": 97}), json!({"oop_range": "AA"}),
                       json!({"bets": {"flop": {"bet": "33"}}}), json!({"cap": 4}), json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}})] {
            assert_ne!(same(change.clone()), fp(&base), "{change}");
        }
        // Another operation with the same arguments is another spot.
        assert_ne!(spot_fingerprint("postflop_report", &base), fp(&base));
        // Push/fold to full tree, ante or a stack changed: a different preflop spot; iterations or seed: the same.
        let nash = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first"});
        let n = |extra: Value| {
            let mut v = nash.clone();
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            spot_fingerprint("nash", &v)
        };
        assert_eq!(n(json!({"iterations": 50, "seed": 7})), n(json!({})));
        assert_ne!(n(json!({"engine": "monte_carlo"})), n(json!({})));
        assert_ne!(n(json!({"ante": 0})), n(json!({})));
        assert_ne!(n(json!({"stacks": [1000, 1000, 900]})), n(json!({})));
        let op = fingerprint_op(&json!({"operation": "nash", "args": nash, "result": n(json!({}))})).unwrap();
        assert_eq!(op.json["stale"], json!(false));
        let op = fingerprint_op(&json!({"operation": "nash", "args": nash, "result": n(json!({"ante": 0}))})).unwrap();
        assert_eq!(op.json["stale"], json!(true));
        assert_eq!(fingerprint_op(&json!({"operation": "nash", "args": nash})).unwrap().json["stale"], Value::Null);
        assert!(fingerprint_op(&json!({"operation": "nope", "args": {}})).is_err());
    }

    fn nash_args() -> Value {
        json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "iterations": 50})
    }

    /// The real `nash`, counting how often it ran.
    fn solve_counted<'a>(count: &'a Cell<u32>) -> impl Fn(&Value) -> Result<Output, String> + 'a {
        move |a: &Value| {
            count.set(count.get() + 1);
            crate::call_uncached("nash", a)
        }
    }

    fn without_marks(mut v: Value) -> Value {
        if let Some(m) = v.as_object_mut() {
            m.remove("cached");
            m.remove("cache");
        }
        v
    }

    #[test]
    fn same_arguments_hit_with_the_same_json() {
        let (_td, cache) = temp_cache("hit");
        let n = Cell::new(0);
        let first = cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        // Key order, 1000 vs 1000.0, defaults written out and threads do not matter.
        let same = json!({"small_blind": 50.0, "big_blind": 100, "stacks": [1000.0, 1000], "iterations": 50,
                          "threads": 3, "engine": "enumerated"});
        let second = cache.through("nash", &same, solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 1, "the second call is answered from the cache");
        assert_eq!(second.json["cached"], true);
        assert!(second.json["cache"]["solve_seconds"].as_f64().is_some());
        assert_eq!(without_marks(second.json.clone()), first.json);
        assert!(first.json.get("cached").is_none());
    }

    #[test]
    fn a_changed_result_argument_misses() {
        let (_td, cache) = temp_cache("miss");
        let n = Cell::new(0);
        cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        let mut other = nash_args();
        other["stacks"] = json!([1000, 900]);
        let out = cache.through("nash", &other, solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 2);
        assert!(out.json.get("cached").is_none());
        // cache: false solves again and the operation never sees the flag.
        let mut off = nash_args();
        off["cache"] = json!(false);
        cache.through("nash", &off, solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 3);
    }

    #[test]
    fn a_new_version_or_build_misses() {
        let (_td, cache) = temp_cache("version");
        let n = Cell::new(0);
        cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        let newer = Cache { version: "test-2".into(), ..cache.clone() };
        assert_ne!(cache.key("nash", &nash_args()), newer.key("nash", &nash_args()));
        newer.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 2);
        // An entry under the right key but written by another version is a miss, and removed.
        let key = cache.key("nash", &nash_args());
        let path = cache.entry(&key);
        let mut entry: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        entry["version"] = json!("test-0");
        std::fs::write(&path, entry.to_string()).unwrap();
        cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 3);
    }

    #[test]
    fn a_corrupt_entry_is_ignored() {
        let (_td, cache) = temp_cache("corrupt");
        let n = Cell::new(0);
        cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        let key = cache.key("nash", &nash_args());
        std::fs::write(cache.entry(&key), b"{\"format\": 1, \"json\": {trunc").unwrap();
        let out = cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 2, "solved again");
        assert!(out.json.get("cached").is_none());
        // And stored again: the next call hits.
        let out = cache.through("nash", &nash_args(), solve_counted(&n)).unwrap();
        assert_eq!((n.get(), out.json["cached"].clone()), (2, json!(true)));
    }

    #[test]
    fn least_recently_used_entries_are_evicted() {
        let (_td, mut cache) = temp_cache("evict");
        let n = Cell::new(0);
        let args = |bb: u32| json!({"stacks": [1000, 1000], "big_blind": bb, "small_blind": 50, "iterations": 20});
        cache.through("nash", &args(100), solve_counted(&n)).unwrap();
        let one = cache.stats()["bytes"].as_u64().unwrap();
        // Room for two entries.
        cache.limit_bytes = one * 2 + one / 2;
        std::thread::sleep(std::time::Duration::from_millis(20));
        cache.through("nash", &args(110), solve_counted(&n)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        // A hit renews the first.
        cache.through("nash", &args(100), solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 2);
        std::thread::sleep(std::time::Duration::from_millis(20));
        cache.through("nash", &args(120), solve_counted(&n)).unwrap();
        assert_eq!(cache.stats()["entries"], 2);
        // 110 was the least recently used: gone; 100 still answers.
        cache.through("nash", &args(100), solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 3);
        cache.through("nash", &args(110), solve_counted(&n)).unwrap();
        assert_eq!(n.get(), 4);
        assert_eq!(cache.clear(), 2);
        assert_eq!(cache.stats()["entries"], 0);
    }

    #[test]
    #[cfg(unix)]
    fn the_limit_respects_free_disk_space() {
        let (_td, cache) = temp_cache("disk");
        let cache = Cache { limit_bytes: u64::MAX, ..cache };
        let free = free_disk_bytes(&cache.dir).expect("df works here");
        assert!(free > 0);
        // Other programs write meanwhile: within 1%.
        let limit = cache.effective_limit(0) as f64;
        assert!((limit - free as f64 / 10.0).abs() < free as f64 / 1000.0, "{limit} vs {free}");
        let small = Cache { limit_bytes: 1000, ..cache };
        assert_eq!(small.effective_limit(0), 1000);
    }

    #[test]
    fn ranges_and_ignored_fields_are_normalised() {
        let (_td, cache) = temp_cache("canon");
        let a = json!({"oop_range": "AA, KK,QQ", "board": "Kh7d2c", "threads": 4, "save": "x.theta"});
        let b = json!({"oop_range": "AA,KK,QQ", "board": "Kh7d2c", "progress": true});
        assert_eq!(cache.key("postflop_solve", &a), cache.key("postflop_solve", &b));
        let with_null = json!({"oop_range": "AA,KK,QQ", "board": "Kh7d2c", "memory_mb": null, "bunching": null});
        assert_eq!(cache.key("postflop_solve", &b), cache.key("postflop_solve", &with_null));
        let c = json!({"oop_range": "AA,KK", "board": "Kh7d2c"});
        assert_ne!(cache.key("postflop_solve", &a), cache.key("postflop_solve", &c));
        // Monte Carlo: the seed is part of the key.
        let mc = |seed: u64| json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "seed": seed});
        assert_ne!(cache.key("nash", &mc(1)), cache.key("nash", &mc(2)));
        let mut unseeded = mc(1);
        unseeded.as_object_mut().unwrap().remove("seed");
        assert_eq!(cache.key("nash", &mc(1)), cache.key("nash", &unseeded), "the default seed is 1");
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
