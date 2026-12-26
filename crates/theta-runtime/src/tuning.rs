//! Speed settings ("knobs") chosen for this machine, and the file that keeps them.
//!
//! A knob is a setting that changes only how fast theta computes, never the answer beyond what
//! is already accepted (bit for bit where the work is deterministic; the GPU within the tolerance
//! of its agreement tests; multi-thread Monte Carlo, which was never repeatable). [`KNOBS`] lists
//! them; [`EXCLUDED`] lists the settings that look like speed options but change results, and stay
//! the user's choice.
//!
//! **Where a knob's value comes from**, first match wins ([`value`]):
//!
//! 1. an explicit argument of the call (`threads`, `device`; "auto" or 0 is not explicit);
//! 2. a calibration override ([`with_override`], used while `theta tune` measures);
//! 3. the knob's environment variable (e.g. `THETA_THREADS_MC`, then `THETA_THREADS`; "auto" is
//!    not a value), read once per process;
//! 4. the tuning file ([`path`]: `THETA_TUNING_FILE`, else the per-user configuration directory),
//!    when it is valid for this machine and this theta ([`fingerprint`]);
//! 5. the built-in default (what theta did before tuning existed).
//!
//! The file is written by `theta tune` (theta-api's `tune` operation), and before the first
//! solve on a machine (or after the machine or theta's version changed). `THETA_TUNE=off`
//! ignores the file and never measures (tests: `.cargo/config.toml`).

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

/// The environment variable that names the tuning file.
pub const FILE_ENV: &str = "THETA_TUNING_FILE";
/// `THETA_TUNE=off`: built-in defaults, no tuning file read, never a calibration on first use.
pub const TUNE_ENV: &str = "THETA_TUNE";
/// Layout of the file; another number is ignored (and replaced at the next calibration).
/// 2 (2026-12-19): the device table's values may be `{"both": share}` and each class lists the devices measured
/// (`postflop.device`), and the batch device (`batch.device`) is new. A format-1 file measured only the CPU and the
/// GPU: it is not read, so auto never picks a mode that file did not measure.
/// 3 (2026-12-22, GPU everywhere): one device table for every path (`device`: class key of [`crate::device::Class`] →
/// [`crate::device::Choice`]). A format-2 file is still read, its choices unchanged: `postflop.device`'s keys as
/// `solve/2/...` ([`crate::device::legacy_classes`]) and `batch.device`'s flop as `report/2/flop/*`.
pub const FORMAT: u64 = 3;

/// The format-2 file this theta still reads ([`FORMAT`]).
pub const FORMAT_2: u64 = 2;

/// The knob names of format 2 (frozen): its files' fingerprint hashed these ([`registry_hash`]), so a format-2 file
/// stays valid after knobs were added.
const FORMAT_2_KNOBS: &[&str] = &[
    "threads.mc", "threads.nash", "threads.fgs", "threads.icm", "threads.postflop", "threads.pio", "threads.multiway",
    "threads.realize", "mc.deal_batch", "fgs.chunk", "icm.lanes", "deicm.lanes", "postflop.split", "postflop.device",
    "batch.device",
];

/// One speed-only setting.
#[derive(Clone, Copy, Debug)]
pub struct Knob {
    pub name: &'static str,
    /// Environment variables that set it, most specific first.
    pub env: &'static [&'static str],
    /// The built-in default, in words.
    pub default: &'static str,
    pub what: &'static str,
    /// Why it cannot change an answer.
    pub neutral: &'static str,
}

const DETERMINISTIC_THREADS: &str =
    "each piece of work is a pure function of its inputs, written to its own slot and combined in a fixed order: the same bits on any number of threads";

/// Every speed-only knob theta has.
pub const KNOBS: &[Knob] = &[
    Knob { name: "threads.mc", env: &["THETA_THREADS_MC", "THETA_THREADS"], default: "every core",
           what: "threads of Monte Carlo preflop sampling (nash engine mc)",
           neutral: "multi-thread Monte Carlo is timing-dependent at any thread count (one thread is repeatable and stays the user's choice: threads 1)" },
    Knob { name: "threads.nash", env: &["THETA_THREADS_NASH", "THETA_THREADS"], default: "every core",
           what: "threads of the enumerated nash solver's end valuation and tasks", neutral: DETERMINISTIC_THREADS },
    Knob { name: "threads.fgs", env: &["THETA_THREADS_FGS", "THETA_THREADS"], default: "every core",
           what: "threads of Future Game Simulation (breadth-first batches, end equities)", neutral: DETERMINISTIC_THREADS },
    Knob { name: "threads.icm", env: &["THETA_THREADS_ICM", "THETA_THREADS"], default: "every core",
           what: "threads of DE-ICM (MTT ICM) fields", neutral: DETERMINISTIC_THREADS },
    Knob { name: "threads.postflop", env: &["THETA_THREADS_POSTFLOP", "THETA_THREADS"], default: "every core",
           what: "rayon threads of theta's postflop DCFR kernel (postflop_solve, postflop_report)",
           neutral: "the kernel writes each child into its own row and sums in order: the same bits on any number of threads" },
    Knob { name: "threads.pio", env: &["THETA_THREADS_PIO", "THETA_THREADS"], default: "every core",
           what: "threads of postflop_solve with Pio's algorithms (UPI set_threads)", neutral: DETERMINISTIC_THREADS },
    Knob { name: "threads.multiway", env: &["THETA_THREADS_MULTIWAY", "THETA_THREADS"], default: "every core",
           what: "rayon threads of the 3-way postflop solver", neutral: DETERMINISTIC_THREADS },
    Knob { name: "threads.realize", env: &["THETA_THREADS_REALIZE", "THETA_THREADS"], default: "every core",
           what: "threads of the flop solves of equity realization",
           neutral: "each flop is solved on its own and collected in order" },
    Knob { name: "mc.deal_batch", env: &["THETA_MC_DEAL_BATCH"], default: "1024",
           what: "deals a Monte Carlo thread takes from the shared counter at a time",
           neutral: "one thread deals the same sequence whatever the batch; with several threads the order was never fixed" },
    Knob { name: "fgs.chunk", env: &["THETA_FGS_CHUNK"], default: "64",
           what: "most FGS hands a thread takes from the shared counter at a time",
           neutral: "each hand is valued by the same code and stored by its index" },
    Knob { name: "icm.lanes", env: &["THETA_ICM_LANES"], default: "8",
           what: "ICM states valued side by side (4, 8 or 16 vector lanes)",
           neutral: "each lane does the operations of the one-at-a-time ICM in the same order: the same bits" },
    Knob { name: "deicm.lanes", env: &["THETA_DEICM_LANES"], default: "4",
           what: "DE-ICM tables and field nodes worked on side by side (2, 4 or 8 lanes)",
           neutral: "each lane does the scalar operations in the same order: the same bits" },
    Knob { name: "postflop.split", env: &["THETA_POSTFLOP_SPLIT"], default: "5",
           what: "the postflop kernel splits an action node across threads while the board has fewer cards than this (4: flop nodes only, 5: flop and turn, 6: every street)",
           neutral: "children go to disjoint rows, summed in order: the same bits split or not" },
    Knob { name: "postflop.device", env: &["THETA_DEVICE"], default: "the GPU only with exact bunching",
           what: "postflop_solve device auto: CPU, GPU or both (the CPU and the GPU on one solve, with the GPU's share) per tree class (street x size x chip EV / payoffs / exact bunching)",
           neutral: "the GPU runs the same DCFR in f32; agreement tests vs the CPU kernel (exploitability, values, per-hand EVs)" },
    Knob { name: "batch.device", env: &["THETA_BATCH_DEVICE"], default: "CPU workers only",
           what: "postflop_report device auto: the flops on the CPU only, or a GPU worker taking whole flops beside the CPU worker (both)",
           neutral: "each flop is one solve on one device, as postflop_solve on that device; the rows are put back in flop order" },
    Knob { name: "device", env: &[], default: "not measured: the CPU; nodelocks and marginal bunching, the device of the same tree without them; 3-way on NVIDIA, the GPU from 3,000 decisions and from 600 after a run's first 3-way solve (THETA_TUNE=off: Metal with exact bunching too)",
           what: "every path's device auto, per class path/players/street/size/payoff/bunching/storage (format 3; theta_runtime::device): cpu, gpu, a GPU kernel, both (with the GPU's share), or GPU workers beside the CPU workers of a batch",
           neutral: "each path's GPU route has agreement tests vs the CPU (each_device); the CPU stays the referee of final readouts" },
];

/// Settings that look like speed options but change results: never tuned.
pub const EXCLUDED: &[(&str, &str)] = &[
    ("cfr_variant", "another CFR variant converges along another path (different strategies at the same iteration)"),
    ("prune", "regret pruning changes the iterates (and convergence at deep targets)"),
    ("runouts", "Monte Carlo runouts change the sampling (variance) of the answer"),
    ("iterations / accuracy / seed", "how far a solve goes and which sample it draws"),
    ("bunching method", "exact, separable and marginal bunching are different models"),
    ("16-bit storage, save precision", "16-bit regrets and strategies change the numbers (kernel_2026-12-14: exploitability 0.344 vs 0.282 % pot)"),
    ("abstraction (buckets)", "a coarser card abstraction is a different game"),
    ("THETA_COMPAT", "HRC's quirks or the fixed behaviour"),
    ("isomorphic", "the same results, but a memory setting (and the GPU needs the full tree): kept as the user's choice, on by default"),
    ("memory_mb", "a resource limit, not a speed: it decides what may run"),
    ("solve cache", "on unless THETA_CACHE=off; a cache hit is not a speed option to measure"),
    ("THETA_FGS / THETA_ICM / THETA_ENDS = classic", "comparison switches (the same bits); batched measured 1.75-3.7x faster everywhere (results/batch_2026-12-14.md)"),
    ("allocator", "mimalloc is compiled into the programs; it has no run-time setting"),
];

/// The thread knob of each parallel part of theta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workload {
    MonteCarlo,
    Nash,
    Fgs,
    Icm,
    Postflop,
    Pio,
    Multiway,
    Realize,
}

impl Workload {
    pub const ALL: [Workload; 8] = [
        Workload::MonteCarlo,
        Workload::Nash,
        Workload::Fgs,
        Workload::Icm,
        Workload::Postflop,
        Workload::Pio,
        Workload::Multiway,
        Workload::Realize,
    ];

    pub fn knob(self) -> &'static str {
        match self {
            Workload::MonteCarlo => "threads.mc",
            Workload::Nash => "threads.nash",
            Workload::Fgs => "threads.fgs",
            Workload::Icm => "threads.icm",
            Workload::Postflop => "threads.postflop",
            Workload::Pio => "threads.pio",
            Workload::Multiway => "threads.multiway",
            Workload::Realize => "threads.realize",
        }
    }
}

/// Where a value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Argument,
    Calibration,
    Environment,
    Tuned,
    Default,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Argument => "argument",
            Source::Calibration => "calibration",
            Source::Environment => "environment",
            Source::Tuned => "tuning file",
            Source::Default => "default",
        }
    }
}

// ------------------------------------------------------------------ values

fn env_values() -> &'static HashMap<&'static str, String> {
    static ENV: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    ENV.get_or_init(|| {
        KNOBS
            .iter()
            .flat_map(|k| k.env.iter())
            .filter_map(|&name| {
                let v = std::env::var(name).ok()?.trim().to_string();
                // "auto", empty and THETA_THREADS's 0 mean "not set".
                (!v.is_empty() && !v.eq_ignore_ascii_case("auto") && v != "0").then_some((name, v))
            })
            .collect()
    })
}

fn overrides() -> &'static RwLock<HashMap<String, Value>> {
    static O: OnceLock<RwLock<HashMap<String, Value>>> = OnceLock::new();
    O.get_or_init(Default::default)
}

/// Runs `f` with knob `name` set to `value` for the whole process (above the environment and the
/// file, below explicit arguments): how the calibration tries a value. Not for concurrent use.
/// Tests that set or read the device table through [`with_override`] (process-wide, so tests running side by side
/// would see each other's tables) hold this for their whole body. Not for programs: a calibration's overrides are meant
/// to be seen by every thread.
#[doc(hidden)]
pub fn device_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn with_override<R>(name: &str, value: Value, f: impl FnOnce() -> R) -> R {
    struct Restore(String, Option<Value>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let mut o = overrides().write().unwrap();
            match self.1.take() {
                Some(v) => o.insert(self.0.clone(), v),
                None => o.remove(&self.0),
            };
        }
    }
    let before = overrides().write().unwrap().insert(name.to_string(), value);
    let _restore = Restore(name.to_string(), before);
    f()
}

fn knob(name: &str) -> Option<&'static Knob> {
    KNOBS.iter().find(|k| k.name == name)
}

/// The value of knob `name` below an explicit argument, and where it came from: a calibration
/// override, its environment variable, the tuning file; None: the built-in default.
pub fn value(name: &str) -> Option<(Value, Source)> {
    if let Some(v) = overrides().read().unwrap().get(name) {
        return Some((v.clone(), Source::Calibration));
    }
    if let Some(k) = knob(name) {
        for env in k.env {
            if let Some(v) = env_values().get(env) {
                let v = v.parse::<u64>().map_or_else(|_| Value::String(v.clone()), Value::from);
                return Some((v, Source::Environment));
            }
        }
    }
    loaded().knobs.get(name).map(|v| (v.clone(), Source::Tuned))
}

/// A numeric knob: `explicit` (None or 0: not given), else [`value`], else `default`; at least 1.
pub fn number(name: &str, explicit: Option<usize>, default: usize) -> usize {
    number_from(name, explicit, default).0
}

/// [`number`] and its [`Source`].
pub fn number_from(name: &str, explicit: Option<usize>, default: usize) -> (usize, Source) {
    if let Some(n) = explicit.filter(|&n| n > 0) {
        return (n, Source::Argument);
    }
    let envs: Vec<(&str, Option<&String>)> = knob(name).map_or(Vec::new(), |k| k.env.iter().map(|&e| (e, env_values().get(e))).collect());
    let over = overrides().read().unwrap().get(name).cloned();
    match first_number(over.as_ref(), &envs, loaded().knobs.get(name)) {
        Some((n, src)) => (n as usize, src),
        None => (default.max(1), Source::Default),
    }
}

/// The first positive number among a calibration override, the environment variables in order and the tuning
/// file. A variable that is not a positive number is skipped with a warning: `THETA_THREADS_MC=x` used to hide
/// `THETA_THREADS` and the tuned value and fall to the default (every core) without a word.
fn first_number(over: Option<&Value>, envs: &[(&str, Option<&String>)], tuned: Option<&Value>) -> Option<(u64, Source)> {
    if let Some(n) = over.and_then(Value::as_u64).filter(|&n| n > 0) {
        return Some((n, Source::Calibration));
    }
    for (name, v) in envs {
        let Some(v) = v else { continue };
        match v.parse::<u64>() {
            Ok(n) if n > 0 => return Some((n, Source::Environment)),
            _ => {
                static WARNED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
                let mut warned = WARNED.lock().unwrap_or_else(|e| e.into_inner());
                if !warned.iter().any(|w| w == name) {
                    eprintln!("theta: {name}={v:?} is not a positive whole number; ignored");
                    warned.push(name.to_string());
                }
            }
        }
    }
    tuned.and_then(Value::as_u64).filter(|&n| n > 0).map(|n| (n, Source::Tuned))
}

/// Threads of `w` when no thread budget is set: `THETA_THREADS_<W>` / `THETA_THREADS`, the tuning
/// file, else every core. (`resources::threads_for` puts a call's budget first.)
pub fn threads(w: Workload) -> usize {
    number(w.knob(), None, crate::sysinfo::cores())
}

// ---------------------------------------------------------- postflop device

pub use crate::device::{size_bucket, street};

/// A device as the tuning file names it (format 3: [`crate::device::Choice`]).
pub use crate::device::Choice as TunedDevice;

/// A format-2 `postflop.device` table (`street/size/feature` → device) as format-3 classes ([`crate::device::legacy_classes`]).
pub fn legacy_table(table: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in table {
        for c in crate::device::legacy_classes(k) {
            out.insert(c, v.clone());
        }
    }
    out
}

/// The device table in force: a calibration's override (`device`, format 3; `postflop.device`, a format-2 table, as
/// the tests and old calibrations give it), else the tuning file's.
fn device_table() -> Option<Map<String, Value>> {
    {
        let o = overrides().read().unwrap();
        if let Some(t) = o.get("device").and_then(Value::as_object) {
            return Some(t.clone());
        }
        if let Some(t) = o.get("postflop.device").and_then(Value::as_object) {
            return Some(legacy_table(t));
        }
    }
    let l = loaded();
    (!l.device.is_empty()).then(|| l.device.clone())
}

/// The tuned device of a class: Some((device, class measured)) from a calibration override or the tuning file: the
/// class itself, else the same class at the nearest **smaller** size measured (a smaller tree is harder for the GPU and
/// both, whose fixed costs weigh more there: a win there carries to bigger trees, but not
/// on a Mac, which [`crate::device::decide`] sees to; a win on a bigger tree says nothing about a smaller one), else its path's wildcard (`report/2/flop/*`). Never another field. None: not measured; the
/// caller then takes the CPU when the tuning file is valid ([`file_valid`]), never a guess. A value that is not a
/// device (another format's) is skipped.
pub fn tuned(class: &crate::device::Class) -> Option<(TunedDevice, String)> {
    let table = device_table()?;
    let want = class.key();
    let at = crate::device::SIZES.iter().position(|s| *s == class.size).unwrap_or(0);
    for i in (0..=at).rev() {
        let key = class.at_size(crate::device::SIZES[i]).key();
        if let Some(d) = table.get(&key).and_then(TunedDevice::parse) {
            return Some((d, if key == want { key } else { format!("{key} (the nearest smaller class measured, for {want})") }));
        }
    }
    let w = class.wildcard();
    if let Some(d) = table.get(&w).and_then(TunedDevice::parse) {
        return Some((d, w));
    }
    // The path-wide value (`preflop.mc/*`: the preflop paths' CPU-only answer until they have a GPU kernel).
    let p = class.path_wildcard();
    table.get(&p).and_then(TunedDevice::parse).map(|d| (d, p))
}

/// Whether the device table in force has a class starting with `prefix` (e.g. "realize/") that uses the GPU.
pub fn device_table_uses_gpu(prefix: &str) -> bool {
    device_table().is_some_and(|t| t.iter().any(|(k, v)| k.starts_with(prefix) && TunedDevice::parse(v).is_some_and(|d| d.uses_gpu())))
}

/// Whether a tuning file valid for this machine and build is loaded (or a calibration is running with a device
/// table): an unmeasured class then runs on the CPU rather than the built-in rule.
pub fn file_valid() -> bool {
    {
        let o = overrides().read().unwrap();
        if o.contains_key("device") || o.contains_key("postflop.device") {
            return true;
        }
    }
    loaded().valid
}

/// For a class the calibration gave the CPU: how much faster it was than the fastest other path measured, by their costs
/// (Some((that path's cost / the CPU's, its name))). For the device note ("CPU: measured 1.8x faster than the gpu").
pub fn measured_margin(class: &str) -> Option<(f64, String)> {
    let c = loaded().device_costs.get(class)?.clone();
    let cpu = *c.get("cpu")?;
    let (name, other) = c.iter().filter(|(k, _)| k.as_str() != "cpu").min_by(|a, b| a.1.total_cmp(b.1))?;
    (cpu > 0.0).then(|| (other / cpu, name.replace("both:", "CPU+GPU at share ")))
}

/// Starts a background measurement for a class the tuning file lacks (set by the program: theta-api's
/// `tune::start_background_fill`), given the class's key. Returns whether one was started (or is running); false without a
/// starter, or where no profile would measure it.
static BACKGROUND: OnceLock<fn(&str) -> bool> = OnceLock::new();

pub fn set_background_starter(f: fn(&str) -> bool) {
    let _ = BACKGROUND.set(f);
}

pub fn request_background(class: &str) -> bool {
    BACKGROUND.get().is_some_and(|f| f(class))
}

// ------------------------------------------------------------- learning from solves

/// The file of costs observed in real solves (`observed.json` beside the tuning file): per tree class and device, the
/// last [`OBSERVED_KEPT`] costs (seconds per iteration per GB of the tree, its own size: [`PER`]), for this machine and build only.
pub fn observed_path() -> Option<PathBuf> {
    path().map(|p| p.with_file_name("observed.json"))
}

/// What says, in a class's `costs` and in observed.json, that a cost is per GB of the tree's own size (`theta_postflop::estimate::size_bytes`): `"per": "tree"`.
/// Without it the cost is from before 2026-12-26, per GB of the process's memory, up to 2.4 times as much on Linux: the two are never compared. It stands
/// beside each class's costs, not once in a file: a file keeps what an older one had of the classes a run did not reach.
pub const PER: (&str, &str) = ("per", "tree");

/// Whether `d`, a class's costs or an observed file, is per GB of the tree's own size ([`PER`]).
fn per_tree(d: &Value) -> bool {
    d[PER.0] == PER.1
}

/// Whether `class`, raced with `costs`, may have been raced on another size of tree: Linux called the small turns medium until 2026-12-26. Such a race is
/// none, and the class is raced again.
pub fn another_size(class: &str, costs: &Value) -> bool {
    cfg!(target_os = "linux") && maybe_small(class, costs)
}

fn maybe_small(class: &str, costs: &Value) -> bool {
    let turn = |c: crate::device::Class| (c.path.as_str(), c.players, c.street.as_str(), c.size.as_str()) == ("solve", 2, "turn", "medium");
    !per_tree(costs) && crate::device::Class::parse(class).is_some_and(turn)
}

/// Costs kept per class and device.
pub const OBSERVED_KEPT: usize = 20;
/// Real solves of a path needed before they can overrule the calibration.
pub const OBSERVED_MIN: usize = 5;

fn observed() -> &'static RwLock<Option<Map<String, Value>>> {
    static O: OnceLock<RwLock<Option<Map<String, Value>>>> = OnceLock::new();
    O.get_or_init(Default::default)
}

fn observed_load() -> Map<String, Value> {
    if let Some(m) = observed().read().unwrap().as_ref() {
        return m.clone();
    }
    let m = observed_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|d| per_tree(d) && d.get("fingerprint") == Some(&fingerprint()))
        .and_then(|d| d.get("samples").and_then(Value::as_object).cloned())
        .map(|m| legacy_samples(&m))
        .unwrap_or_default();
    *observed().write().unwrap() = Some(m.clone());
    m
}

/// Observed samples with format-2 class keys (`river/small/chipev|gpu`) read under their format-3 classes; a format-3
/// key's own samples come first.
fn legacy_samples(m: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in m {
        let Some((class, device)) = k.split_once('|') else { continue };
        let new = crate::device::legacy_classes(class);
        if new.is_empty() {
            out.insert(k.clone(), v.clone());
        } else {
            for c in new {
                out.entry(format!("{c}|{device}")).or_insert_with(|| v.clone());
            }
        }
    }
    out
}

/// Records a real solve's cost (seconds per iteration per GB of the tree) for `class` on `device` ("cpu", "gpu",
/// "both:0.3"): kept in memory and written to [`observed_path`]. Nothing with `THETA_TUNE=off` or without a valid
/// tuning file (there is no calibration to compare with).
pub fn observe(class: &str, device: &str, cost: f64) {
    if disabled() || !loaded().valid || !(cost.is_finite() && cost > 0.0) {
        return;
    }
    let m = match observed_path() {
        Some(p) => observe_at(&p, &fingerprint(), &format!("{class}|{device}"), cost),
        None => {
            let mut m = observed_load();
            push_sample(&mut m, &format!("{class}|{device}"), cost);
            m
        }
    };
    *observed().write().unwrap() = Some(legacy_samples(&m));
}

fn push_sample(m: &mut Map<String, Value>, key: &str, cost: f64) {
    let mut v: Vec<Value> = m.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    v.push(json!((cost * 1e6).round() / 1e6));
    let n = v.len();
    if n > OBSERVED_KEPT {
        v.drain(..n - OBSERVED_KEPT);
    }
    m.insert(key.to_string(), Value::Array(v));
}

/// Adds one sample to the observed file at `p` and returns its samples: the file is read again first (other processes
/// and threads write it too: review 2026-12-20, a process that kept its own copy wrote back over their samples), under
/// a lock within this process, through a temporary file of its own and a rename.
fn observe_at(p: &std::path::Path, fp: &Value, key: &str, cost: f64) -> Map<String, Value> {
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut m = std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|d| per_tree(d) && d.get("fingerprint") == Some(fp))
        .and_then(|d| d.get("samples").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    push_sample(&mut m, key, cost);
    let doc = json!({"fingerprint": fp, PER.0: PER.1, "samples": m});
    let _ = crate::files::write_whole(p, doc.to_string());
    m
}

/// Median and noise (half the spread over the median) of the observed costs of `class` on `device`, with their count.
fn observed_stats(m: &Map<String, Value>, class: &str, device: &str) -> Option<(f64, f64, usize)> {
    let mut v: Vec<f64> = m.get(&format!("{class}|{device}"))?.as_array()?.iter().filter_map(Value::as_f64).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let med = v[v.len() / 2];
    Some((med, (v[v.len() - 1] - v[0]) / 2.0 / med, v.len()))
}

/// The path real solves say is faster than the calibration's choice `chosen` for `class`, if they disagree by more
/// than the margin: the choice's observed cost (at least [`OBSERVED_MIN`] solves) against each other path's (observed
/// with at least as many solves, else calibrated), which must be lower by max(5 %, twice the observed noise). None:
/// no disagreement (or too few solves), or a race whose costs are per GB of something else ([`PER`]).
pub fn learned_device(class: &str, chosen: TunedDevice) -> Option<(TunedDevice, String)> {
    let l = loaded();
    let costs = l.device_costs.get(class).filter(|_| l.per_tree.contains(class))?.clone();
    learned_from(&costs, &observed_load(), class, chosen)
}

/// [`learned_device`] on given calibration costs and observed samples.
pub fn learned_from(costs: &HashMap<String, f64>, m: &Map<String, Value>, class: &str, chosen: TunedDevice) -> Option<(TunedDevice, String)> {
    let name = |d: TunedDevice| d.cost_name();
    let (mine, noise, n) = observed_stats(m, class, &name(chosen)).filter(|s| s.2 >= OBSERVED_MIN)?;
    let margin = 0.05f64.max(2.0 * noise);
    let mut best: Option<(f64, String, &'static str)> = None;
    for (path, cal) in costs {
        if *path == name(chosen) {
            continue;
        }
        let (cost, src) = match observed_stats(m, class, path).filter(|s| s.2 >= OBSERVED_MIN) {
            Some((c, _, _)) => (c, "observed"),
            None => (*cal, "calibrated"),
        };
        if cost < mine * (1.0 - margin) && best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, path.clone(), src));
        }
    }
    let (cost, path, src) = best?;
    let d = TunedDevice::from_cost_name(&path)?;
    Some((d, format!("{class}: {n} real solves on the {} took {mine:.4} s per iteration per GB, the {path} {cost:.4} ({src}): learned", name(chosen))))
}

/// The batch device of `street` ("flop": postflop_report's flops): Some(("cpu" or "both", where it came from)) from
/// `THETA_BATCH_DEVICE` (one value for every street), a calibration override (`batch.device`: `{"flop": "both"}`), or
/// the device table's `report/2/<street>/*` (workers: "both"; format 2's `batch.device` is read as that); None: not
/// measured (CPU workers only). `locked`: a report against a player model, whose second solves are nodelocked: a class of its own
/// (`report/2/<street>/*+locked`, the override `{"flop+locked": "both"}`), never the plain report's measurement.
pub fn batch_device(street: &str, locked: bool) -> Option<(String, Source)> {
    let measured = if locked { format!("{street}+locked") } else { street.to_string() };
    if let Some((v, src)) = value("batch.device") {
        let d = match &v {
            Value::String(s) => Some(s.clone()),
            Value::Object(m) => m.get(&measured).and_then(Value::as_str).map(str::to_string),
            _ => None,
        };
        if let Some(d) = d.filter(|d| ["cpu", "both"].contains(&d.as_str())) {
            return Some((d, src));
        }
    }
    let class = crate::device::Class { path: "report".into(), players: 2, street: street.into(), size: "small".into(), payoff: String::new(), bunching: String::new(), storage: String::new(), extras: if locked { vec!["locked".into()] } else { vec![] } };
    let w = class.wildcard();
    let src = if overrides().read().unwrap().contains_key("device") { Source::Calibration } else { Source::Tuned };
    match device_table()?.get(&w).and_then(TunedDevice::parse)? {
        TunedDevice::Cpu => Some(("cpu".into(), src)),
        TunedDevice::Workers { .. } => Some(("both".into(), src)),
        _ => None,
    }
}

// ------------------------------------------------------------------ speeds

/// A measured speed of this machine from the tuning file (`speeds`): e.g.
/// `mc_deals_per_cpu_second`, `postflop_estimate_scale`. For time estimates.
pub fn speed(name: &str) -> Option<f64> {
    loaded().speeds.get(name).copied().filter(|v| v.is_finite() && *v > 0.0)
}

// ------------------------------------------------------------------ the file

/// The tuning file: `THETA_TUNING_FILE`, else `~/Library/Application Support/theta/tuning.json`
/// (macOS), `$XDG_CONFIG_HOME/theta/tuning.json` or `~/.config/theta/tuning.json` (Linux and
/// others), `%APPDATA%\theta\tuning.json` (Windows).
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(FILE_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let home = || std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let dir = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/theta")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("theta")
    } else if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
        PathBuf::from(x).join("theta")
    } else {
        home()?.join(".config/theta")
    };
    Some(dir.join("tuning.json"))
}

/// `THETA_TUNE=off` (or 0, false, no).
pub fn disabled() -> bool {
    std::env::var(TUNE_ENV).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false" | "no"))
}

/// theta's version as the fingerprint has it: the crate version and the release number
/// (version.txt) it was built with.
pub fn theta_version() -> String {
    let release = include_str!("../../../version.txt").lines().next().unwrap_or("").trim();
    format!("{} release {release}", env!("CARGO_PKG_VERSION"))
}

/// A hash of the knob names: a file written for another set of knobs is re-tuned.
fn registry_hash() -> String {
    hash_names(KNOBS.iter().map(|k| k.name))
}

fn hash_names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for name in names {
        for b in name.bytes().chain([0u8]) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// How the races are run, compared as `races`: a file raced another way is measured again. 2 (2026-12-25): every run starts from
/// nothing; before, from 2026-12-22 on (files of format 3), the CPU's repeats of a 2-way postflop spot went on from its last answer
/// and the GPU's did not, so the CPU was chosen where the GPU was faster. Files of format 2 are from before head starts.
pub const RACES: u64 = 2;

/// The fields of the fingerprint that must match for a file to be used (with the fields of [`set_fingerprint_extra`]).
pub const COMPARED: &[&str] = &["cpu", "cores", "performance_cores", "memory_gb", "os", "arch", "theta_version", "knobs", "races"];

/// More fields the program adds to the fingerprint, all compared: the build's GPU features and the GPU adapter and
/// its driver (theta-api: a measurement on another GPU, driver or build is not used). Computed once, on first use.
static EXTRA_FN: OnceLock<fn() -> Map<String, Value>> = OnceLock::new();
static EXTRA: OnceLock<Map<String, Value>> = OnceLock::new();

/// Sets the function that gives the extra fingerprint fields (the first call wins; before any tuning read).
pub fn set_fingerprint_extra(f: fn() -> Map<String, Value>) {
    let _ = EXTRA_FN.set(f);
}

fn extra() -> &'static Map<String, Value> {
    EXTRA.get_or_init(|| EXTRA_FN.get().map(|f| f()).unwrap_or_default())
}

/// The machine and the program, as compared ([`COMPARED`]).
pub fn fingerprint() -> Value {
    let gb = crate::sysinfo::total_memory().map(|b| ((b as f64) / (1u64 << 30) as f64).round() as u64);
    let f = json!({
        "cpu": crate::sysinfo::cpu_model(),
        "cores": crate::sysinfo::cores(),
        "performance_cores": crate::sysinfo::performance_cores(),
        "memory_gb": gb,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "theta_version": theta_version(),
        "knobs": registry_hash(),
        "races": RACES,
    });
    let mut f = f;
    for (k, v) in extra() {
        f[k] = v.clone();
    }
    f
}

/// [`fingerprint`] with what is recorded but not compared: the GPU and the program's build
/// (size and time of the executable that tuned; theta, theta-website and theta-upi share one file).
pub fn fingerprint_full() -> Value {
    let mut f = fingerprint();
    f["gpu"] = json!(crate::sysinfo::gpu());
    f["build"] = json!(std::env::current_exe()
        .and_then(std::fs::metadata)
        .ok()
        .map(|m| {
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            format!("{} bytes, modified {t}", m.len())
        }));
    f
}

/// What the tuning file holds for this machine.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Valid: its contents.
    Valid(Value),
    Missing,
    /// Unreadable, another format, another machine or theta: why.
    Invalid(String),
    /// `THETA_TUNE=off`, or no place for the file.
    Off,
}

/// Checks a tuning document against this machine and program.
pub fn check(doc: &Value) -> Result<(), String> {
    let format = doc.get("format").and_then(Value::as_u64);
    if format != Some(FORMAT) && format != Some(FORMAT_2) {
        return Err(format!("format {} (this theta reads {FORMAT} and {FORMAT_2})", doc.get("format").unwrap_or(&Value::Null)));
    }
    if !doc.get("knobs").is_some_and(Value::is_object) {
        return Err("no knobs".into());
    }
    let mut here = fingerprint();
    if format == Some(FORMAT_2) {
        // Its knob set as format 2 had it (knobs added since do not make it stale).
        here["knobs"] = json!(hash_names(FORMAT_2_KNOBS.iter().copied()));
        // Raced before head starts were there: sound, and without the field.
        here.as_object_mut().expect("an object").remove("races");
    }
    let there = doc.get("fingerprint").ok_or("no fingerprint")?;
    for key in COMPARED.iter().copied().chain(extra().keys().map(String::as_str)) {
        if here.get(key) != there.get(key) {
            return Err(format!("tuned for {key} {} (this one: {})", there.get(key).unwrap_or(&Value::Null), here[key]));
        }
    }
    Ok(())
}

/// The state of the tuning file now (read from disk).
pub fn state() -> State {
    if disabled() {
        return State::Off;
    }
    let Some(p) = path() else { return State::Off };
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return State::Missing,
        Err(e) => return State::Invalid(format!("{}: {e}", p.display())),
    };
    let doc: Value = match serde_json::from_str(&text) {
        Ok(d) => d,
        Err(e) => return State::Invalid(format!("{}: not JSON ({e})", p.display())),
    };
    match check(&doc) {
        Ok(()) => State::Valid(doc),
        Err(why) => State::Invalid(why),
    }
}

#[derive(Default)]
struct Loaded {
    profile: String,
    plan: u64,
    knobs: HashMap<String, Value>,
    speeds: HashMap<String, f64>,
    /// Resource limits (`limits`: open solves' memory budget, cache sizes, idle times;
    /// [`crate::registry::setting`]). Not knobs: they decide what stays in memory, not how fast.
    limits: HashMap<String, u64>,
    /// [`stale_reason`].
    stale: Option<String>,
    /// [`low_confidence`].
    low_confidence: bool,
    /// The classes measured on a busy or throttled machine; and all with a race in the file.
    low: std::collections::HashSet<String>,
    raced: std::collections::HashSet<String>,
    /// [`class_gpu_failure`].
    gpu_failed: HashMap<String, String>,
    /// [`file_valid`].
    valid: bool,
    /// The calibration's cost per class and path (seconds per iteration per GB of the tree): `knobs.device.costs`
    /// (format 2: `knobs.postflop.device.costs`, read under the format-3 classes).
    device_costs: HashMap<String, HashMap<String, f64>>,
    /// The classes whose costs can be compared with solves ([`PER`]).
    per_tree: std::collections::HashSet<String>,
    /// The device table (class key → choice): `knobs.device.value` (format 2: `postflop.device` and `batch.device`
    /// translated, [`legacy_table`]).
    device: Map<String, Value>,
}

fn cell() -> &'static RwLock<Option<Arc<Loaded>>> {
    static L: OnceLock<RwLock<Option<Arc<Loaded>>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

/// When the file was last looked at, and what it was then (time of writing, length).
type Seen = (std::time::Instant, Option<(std::time::SystemTime, u64)>);
fn stamp() -> &'static std::sync::Mutex<Option<Seen>> {
    static S: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    &S
}

/// Drops what was loaded where another program wrote the file since (a calibration in a process of its own, beside a running website):
/// looked at every [`LOOK_AGAIN`] at most.
fn look_again() {
    let mut s = stamp().lock().unwrap_or_else(|e| e.into_inner());
    if s.as_ref().is_some_and(|(at, _)| at.elapsed() < LOOK_AGAIN) {
        return;
    }
    let now = path().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| Some((m.modified().ok()?, m.len())));
    if s.as_ref().is_some_and(|(_, was)| *was != now) {
        *cell().write().unwrap() = None;
        *observed().write().unwrap() = None;
    }
    *s = Some((std::time::Instant::now(), now));
}

const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);

fn loaded() -> Arc<Loaded> {
    look_again();
    if let Some(l) = cell().read().unwrap().as_ref() {
        return l.clone();
    }
    let l = Arc::new(match state() {
        State::Valid(doc) => parse(&doc),
        State::Invalid(why) => Loaded { stale: Some(why), ..Loaded::default() },
        _ => Loaded::default(),
    });
    *cell().write().unwrap() = Some(l.clone());
    l
}

fn parse(doc: &Value) -> Loaded {
    parse_on(doc, cfg!(target_os = "linux"))
}

fn parse_on(doc: &Value, linux: bool) -> Loaded {
    let mut out = Loaded { low_confidence: doc["confidence"] == "low", valid: true, profile: doc["profile"].as_str().unwrap_or("").into(), plan: doc["device_plan"].as_u64().unwrap_or(1), ..Loaded::default() };
    if let Some(knobs) = doc["knobs"].as_object() {
        for (name, entry) in knobs {
            if knob(name).is_some() {
                if let Some(v) = entry.get("value").filter(|v| !v.is_null()) {
                    out.knobs.insert(name.clone(), v.clone());
                }
            }
        }
    }
    let costs = |c: &Value| -> HashMap<String, f64> { c.as_object().into_iter().flatten().filter_map(|(p, v)| Some((p.clone(), v.as_f64()?))).collect() };
    if doc["format"].as_u64() == Some(FORMAT_2) {
        // Format 2: heads-up classes and the flop report, read as format 3 (the same choices).
        out.knobs.remove("postflop.device");
        out.knobs.remove("batch.device");
        if let Some(t) = doc["knobs"]["postflop.device"]["value"].as_object() {
            out.device = legacy_table(t);
        }
        if doc["knobs"]["batch.device"]["value"]["flop"] == "both" {
            out.device.insert("report/2/flop/*".into(), json!({"workers": {"gpu": 1, "cpu_threads": 0}}));
        } else if doc["knobs"]["batch.device"]["value"]["flop"] == "cpu" {
            out.device.insert("report/2/flop/*".into(), json!("cpu"));
        }
        for (class, paths) in doc["knobs"]["postflop.device"]["costs"].as_object().into_iter().flatten() {
            for c in crate::device::legacy_classes(class) {
                out.device_costs.insert(c, costs(paths));
            }
        }
    } else {
        out.knobs.remove("device");
        if let Some(t) = doc["knobs"]["device"]["value"].as_object() {
            out.device = t.clone();
        }
        for (class, paths) in doc["knobs"]["device"]["costs"].as_object().into_iter().flatten() {
            out.device_costs.insert(class.clone(), costs(paths));
            if per_tree(paths) {
                out.per_tree.insert(class.clone());
            }
        }
        // (`another_size`. A thorough file is never measured again by itself, and its medium turns' last race was on a medium one: it stands.)
        if linux && out.profile != "thorough" {
            let all = &doc["knobs"]["device"]["costs"];
            out.device.retain(|class, _| !maybe_small(class, &all[class.as_str()]));
            out.device_costs.retain(|class, _| !maybe_small(class, &all[class.as_str()]));
        }
        let classes = || doc["knobs"]["device"]["classes"].as_object().into_iter().flatten();
        out.gpu_failed = classes().filter_map(|(class, c)| Some((class.clone(), gpu_failure(c)?.lines().next()?.to_string()))).collect();
        for (class, c) in classes().filter(|(_, c)| c["low_confidence"].is_boolean()) {
            out.raced.insert(class.clone());
            if c["low_confidence"] == true {
                out.low.insert(class.clone());
            }
        }
    }
    if let Some(speeds) = doc["speeds"].as_object() {
        for (name, v) in speeds {
            if let Some(x) = v.as_f64() {
                out.speeds.insert(name.clone(), x);
            }
        }
    }
    if let Some(limits) = doc.get("limits").and_then(Value::as_object) {
        for (name, v) in limits {
            if let Some(x) = v.as_u64() {
                out.limits.insert(name.clone(), x);
            }
        }
    }
    out
}

/// Why the tuning file is not used now (another machine, GPU, driver, build or format; unreadable): for notes. None:
/// valid, missing or off.
pub fn stale_reason() -> Option<String> {
    loaded().stale.clone()
}

/// Whether the file's device measurements were taken on a busy or throttled machine (`confidence: low`).
pub fn low_confidence() -> bool {
    loaded().low_confidence
}

/// How the file's note of a class says that its race had no GPU times because the GPU failed; the reason comes after it.
const GPU_FAILED: &str = "the GPU failed: ";

/// The note of a class whose GPU race failed for `why` (its first line): the CPU has it, and nothing says that the CPU is faster.
pub fn gpu_failed_note(why: &str) -> String {
    format!("{GPU_FAILED}{}", why.lines().next().unwrap_or("").chars().take(300).collect::<String>())
}

/// Why the GPU failed in the race of a class, from the file's entry of it.
pub fn gpu_failure(entry: &Value) -> Option<&str> {
    entry["note"].as_str()?.strip_prefix(GPU_FAILED)
}

/// [`gpu_failure`] of a class in the tuning file.
pub fn class_gpu_failure(class: &str) -> Option<String> {
    loaded().gpu_failed.get(class).cloned()
}

/// The same of one class's race; of a class whose race the file does not have, the file's.
pub fn class_low_confidence(class: &str) -> bool {
    let l = loaded();
    if l.raced.contains(class) { l.low.contains(class) } else { l.low_confidence }
}

/// A resource limit from the tuning file's `limits` object (e.g. `open_solves_mb`), when the file is
/// valid for this machine; see [`crate::registry::setting`].
pub fn limit(name: &str) -> Option<u64> {
    loaded().limits.get(name).copied()
}

/// Held while a solve runs, by any program: a shared lock on `tuning.json.solving` beside the file, which the system lets go when the process
/// ends, however it ends. A calibration in the background stops for it ([`anyone_solving`]). None: no place for the file, or tuning is off.
pub fn solving() -> Option<std::fs::File> {
    if disabled() || OWN.with(|o| o.get()) {
        return None;
    }
    let f = solving_file(&path()?)?;
    f.lock_shared().ok()?;
    Some(f)
}

/// Whether some program is solving now ([`solving`]).
pub fn anyone_solving() -> bool {
    path().is_some_and(|p| locked_by_someone(&p))
}

fn locked_by_someone(tuning: &std::path::Path) -> bool {
    // Another waiting calibration holds the lock for the moment of its own look: a solve still has it at the later looks, which are not in
    // step (the process's own number spaces them).
    (0..4u64).all(|k| {
        if k > 0 {
            std::thread::sleep(std::time::Duration::from_millis(1 + (std::process::id() as u64 >> (2 * k)) % 7));
        }
        solving_file(tuning).is_some_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    })
}

fn solving_file(tuning: &std::path::Path) -> Option<std::fs::File> {
    std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(tuning.with_extension("json.solving")).ok()
}

thread_local! {
    static OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs a calibration's work: what this thread solves meanwhile is its own, not a solve it should stop for ([`solving`]).
pub fn own_solves<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            OWN.with(|o| o.set(self.0));
        }
    }
    let _restore = Restore(OWN.with(|o| o.replace(true)));
    f()
}

/// The profile and the plan (`device_plan`) of the file in force.
pub fn file_profile() -> Option<(String, u64)> {
    let l = loaded();
    l.valid.then(|| (l.profile.clone(), l.plan))
}

/// The profile to run for a class the file lacks and `level` measures. A file of that profile that lacks it was cut by the time limit, which would
/// cut it again: the thorough one, which has the time.
pub fn to_run(level: crate::tuning_plan::Level) -> crate::tuning_plan::Level {
    use crate::tuning_plan::{Level, VERSION};
    let ran = file_profile().is_some_and(|(p, plan)| plan >= VERSION && Level::parse(&p).is_some_and(|has| has >= level));
    if ran { Level::Thorough } else { level }
}

/// Reads the file again (after a calibration wrote it, or a reset).
pub fn reload() {
    *stamp().lock().unwrap_or_else(|e| e.into_inner()) = None;
    *cell().write().unwrap() = None;
    *observed().write().unwrap() = None;
}

/// Writes a tuning document (whole, through a temporary file and a rename) and loads it.
pub fn store(doc: &Value) -> Result<PathBuf, String> {
    let p = path().ok_or("no place for the tuning file (set THETA_TUNING_FILE)")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    crate::files::write_whole(&p, serde_json::to_string_pretty(doc).map_err(|e| e.to_string())? + "\n").map_err(|e| format!("{}: {e}", p.display()))?;
    reload();
    Ok(p)
}

/// Deletes the tuning file; true if there was one.
pub fn reset() -> Result<bool, String> {
    let p = path().ok_or("no place for the tuning file")?;
    let removed = match std::fs::remove_file(&p) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("{}: {e}", p.display())),
    };
    reload();
    Ok(removed)
}

/// Held while one process calibrates: `tuning.json.lock` beside the file, made with
/// `create_new`, removed on drop. A lock older than [`LOCK_STALE`] is from a process that died: the holder touches it
/// every [`LOCK_HEARTBEAT`] (a default or thorough calibration runs 10-30 minutes, longer than [`LOCK_STALE`]; review
/// 2026-12-20: without the heartbeat a second process took the lock over mid-calibration, and the first one's drop then
/// removed the second's lock). The file holds the holder's pid and a token; drop removes it only while it is still ours.
pub struct Lock {
    path: PathBuf,
    token: String,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

/// A lock file older than this is taken over.
pub const LOCK_STALE: std::time::Duration = std::time::Duration::from_secs(600);
/// How often the holder touches its lock file.
pub const LOCK_HEARTBEAT: std::time::Duration = std::time::Duration::from_secs(60);

impl Drop for Lock {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if std::fs::read_to_string(&self.path).is_ok_and(|t| t.trim() == self.token) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Takes the calibration lock; None while another process holds it.
pub fn lock() -> Option<Lock> {
    lock_at(&path()?.with_extension("json.lock"), LOCK_HEARTBEAT)
}

fn lock_at(lp: &std::path::Path, heartbeat: std::time::Duration) -> Option<Lock> {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = lp.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    for _ in 0..2 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(lp) {
            Ok(mut f) => {
                use std::io::Write;
                let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
                let token = format!("{} {nanos} {}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed));
                let _ = writeln!(f, "{token}");
                drop(f);
                let stop = Arc::new(AtomicBool::new(false));
                let (flag, file, mine) = (stop.clone(), lp.to_path_buf(), token.clone());
                let _ = std::thread::Builder::new().name("theta-tune-lock".into()).spawn(move || {
                    let step = heartbeat.min(std::time::Duration::from_millis(250));
                    let mut last = std::time::Instant::now();
                    while !flag.load(Ordering::Relaxed) {
                        std::thread::sleep(step);
                        if last.elapsed() >= heartbeat && !flag.load(Ordering::Relaxed) {
                            last = std::time::Instant::now();
                            // Touched only while it is still ours (never revive a lock another process took over).
                            if !std::fs::read_to_string(&file).is_ok_and(|t| t.trim() == mine) {
                                break;
                            }
                            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&file) {
                                let _ = f.set_modified(std::time::SystemTime::now());
                            }
                        }
                    }
                });
                return Some(Lock { path: lp.to_path_buf(), token, stop });
            }
            Err(_) => {
                let old = std::fs::metadata(lp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                if old.is_some_and(|age| age > LOCK_STALE) && take_over_stale(lp) {
                    continue;
                }
                return None;
            }
        }
    }
    None
}

/// Beside the lock while a calibration nobody asked for holds it: `tuning.json.background`, with its process number, locked while it lives (a
/// killed one's lock is gone with it). Who takes the file away asks it to end.
pub struct Background {
    path: PathBuf,
    _held: std::fs::File,
}

impl Drop for Background {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn background_path() -> Option<PathBuf> {
    path().map(|p| p.with_extension("json.background"))
}

/// Marks this process's calibration as one nobody asked for (under the lock).
pub fn in_background() -> Option<Background> {
    use std::io::Write;
    let path = background_path()?;
    let mut held = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(&path).ok()?;
    // (Another program's look whether it lives holds it for a moment.)
    (0..20).find(|_| held.try_lock().is_ok() || { std::thread::sleep(std::time::Duration::from_millis(5)); false })?;
    writeln!(held, "{}", std::process::id()).ok()?;
    Some(Background { path, _held: held })
}

/// What [`end_background`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InBackground {
    None,
    /// It runs, and is asked to end.
    Asked,
    /// It was killed: its calibration lock is taken away.
    Dead,
}

/// Asks the calibration in the background, of any program, to end.
pub fn end_background() -> InBackground {
    look_at_background(true)
}

/// Takes the lock and the mark of a killed calibration in the background away; one that lives goes on.
pub fn clear_dead_background() {
    look_at_background(false);
}

fn look_at_background(end: bool) -> InBackground {
    let Some(p) = background_path() else { return InBackground::None };
    let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&p) else { return InBackground::None };
    let dead = f.try_lock().is_ok();
    // Read by its path, before the file goes (a locked one cannot be read on Windows: then it lives).
    let pid = dead.then(|| {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut &f, &mut text).ok().map(|_| text.trim().to_string())
    }).flatten().filter(|t| !t.is_empty());
    drop(f);
    if !dead && !end {
        return InBackground::None;
    }
    let _ = std::fs::remove_file(&p);
    if !dead {
        return InBackground::Asked;
    }
    // The calibration lock is the dead one's only while it names it.
    if let (Some(pid), Some(lock)) = (pid, path().map(|p| p.with_extension("json.lock"))) {
        if std::fs::read_to_string(&lock).is_ok_and(|t| t.split_whitespace().next() == Some(pid.as_str())) {
            let _ = std::fs::remove_file(&lock);
        }
    }
    InBackground::Dead
}

/// For who holds the calibration lock and is not in the background: a mark left there is nobody's.
pub fn clear_background() {
    if let Some(p) = background_path() {
        let _ = std::fs::remove_file(p);
    }
}

fn load_path() -> Option<PathBuf> {
    path().map(|p| p.with_extension("json.load"))
}

fn unix_seconds() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// A calibration that began `began` ago and ends now says how much of the 1-minute load average is its own (`tuning.json.load`): the next one,
/// started at once, would take it for another program's and mark all it measures as measured on a busy machine.
pub fn leave_load(own: f64, began: std::time::Duration) {
    if let Some(p) = load_path().filter(|_| !disabled()) {
        let now = unix_seconds();
        let _ = std::fs::write(p, format!("{own:.3} {now:.3} {:.3}\n", now - began.as_secs_f64()));
    }
}

/// What is left of it in this process's load average now (0: none ended here in the last minutes).
pub fn left_load() -> f64 {
    let text = load_path().and_then(|p| std::fs::read_to_string(p).ok());
    text.map_or(0.0, |t| left_of(&t, unix_seconds(), crate::os::load_average_age()))
}

/// [`left_load`] of the file's `text` at `now`, in an average that began `age` seconds ago. Windows keeps no average: a process makes its own from its
/// first look on, and takes off only a calibration that began after that. One that ended before is not in it, and taking it off all the same
/// would make a busy machine look quiet; one that was half over is left in, for the minute it takes to fade.
fn left_of(text: &str, now: f64, age: f64) -> f64 {
    let v: Vec<f64> = text.split_whitespace().filter_map(|x| x.parse().ok()).filter(|x: &f64| x.is_finite()).collect();
    let [own, ended, began] = v[..] else { return 0.0 };
    // (The times are written to the millisecond, so they can be a little ahead.)
    let ago = now - ended;
    if (-1.0..600.0).contains(&ago) && now - began <= age { crate::sysinfo::faded_load(own, ago) } else { 0.0 }
}

/// Whether the calibration that made the mark is asked to end.
pub fn asked_to_end() -> bool {
    background_path().is_some_and(|p| !p.exists())
}

/// Removes a stale lock file, and only a stale one. The file is first renamed to a name of our own (atomic) and its
/// age read there: two processes that both saw the old lock stale used to both remove `lp`, the second removing the
/// fresh lock the first had just made, and both then calibrated. A fresh lock taken by mistake is put back (a hard
/// link, which fails if another lock is there already). True when a stale lock is gone.
fn take_over_stale(lp: &std::path::Path) -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut aside = lp.as_os_str().to_owned();
    aside.push(format!(".stale-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let aside = std::path::PathBuf::from(aside);
    // windows: a holder that is touching the lock refuses it for a moment, and then the lock is alive
    if std::fs::rename(lp, &aside).is_err() {
        // Gone already (another process took it over): try to make the lock again.
        return true;
    }
    let age = std::fs::metadata(&aside).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a > LOCK_STALE) {
        let _ = std::fs::remove_file(&aside);
        true
    } else {
        let _ = std::fs::hard_link(&aside, lp);
        let _ = std::fs::remove_file(&aside);
        false
    }
}

/// The resource limits in force now (refactor phase 6): threads (`THETA_THREADS` or every core), theta's memory
/// limit (`THETA_MEMORY_MB`, else what is available), what is available, and the 1-minute load average
/// with "busy" when other work keeps half the cores or more busy (a calibration then repeats less and keeps to
/// its time).
pub fn limits() -> Value {
    let cores = crate::sysinfo::cores();
    let load = crate::sysinfo::load_average();
    json!({
        "cores": cores,
        "threads": crate::resources::default_threads(),
        "memory_limit_mb": crate::resources::default_memory_limit().map(|b| b >> 20),
        "available_memory_mb": crate::sysinfo::available_memory().map(|b| b >> 20),
        "load_1m": load.map(|l| (l * 100.0).round() / 100.0),
        "busy": load.is_some_and(|l| l - left_load() >= 0.5 * cores as f64),
    })
}

/// The device classes the profiles measure that the valid file (`have`) lacks, with the command that measures each, and those no profile
/// measures, with the reason ([`crate::tuning_plan`]).
fn device_classes(have: bool) -> Value {
    use crate::tuning_plan::{MEASURED, REFUSED, UNTIMED};
    let l = loaded();
    let measured = |k: &str| l.device.contains_key(k) || k.starts_with("report/") && batch_device("flop", k.ends_with("+locked")).is_some();
    let missing: Vec<Value> = MEASURED.iter().filter(|_| have).flat_map(|(level, keys)| keys.iter().map(move |k| (level, k)))
        .filter(|(_, k)| !measured(k)).map(|(level, k)| json!({"class": k, "measured_by": to_run(*level).command()})).collect();
    json!({"not_measured": missing, "never": REFUSED.iter().chain(UNTIMED).map(|(p, why)| json!({"classes": p, "why": why})).collect::<Vec<_>>()})
}

/// The knobs as `--show` prints them: each knob's value now and where it comes from (env, file,
/// default), with what the file measured.
pub fn show() -> Value {
    let doc = match state() {
        State::Valid(d) => Some(d),
        _ => None,
    };
    let mut knobs = Map::new();
    for k in KNOBS {
        let (v, src) = match value(k.name) {
            Some((v, s)) => (v, s.name()),
            // The file's device table is kept by class, not with the knobs.
            None if k.name == "device" && !loaded().device.is_empty() => (Value::Object(loaded().device.clone()), Source::Tuned.name()),
            None => (Value::String(k.default.into()), Source::Default.name()),
        };
        let mut e = json!({"value": v, "source": src, "default": k.default, "what": k.what, "neutral": k.neutral});
        if let Some(m) = doc.as_ref().and_then(|d| d["knobs"].get(k.name)) {
            e["tuned"] = m.clone();
        }
        knobs.insert(k.name.into(), e);
    }
    json!({
        "file": path(),
        "state": match state() {
            State::Valid(_) => "valid".to_string(),
            State::Missing => "missing".into(),
            State::Invalid(why) => format!("invalid: {why}"),
            State::Off => "off (THETA_TUNE=off or no place)".into(),
        },
        "tuned_at": doc.as_ref().map(|d| d["tuned_at"].clone()),
        "profile": doc.as_ref().map(|d| d["profile"].clone()),
        "seconds": doc.as_ref().map(|d| d["seconds"].clone()),
        "fingerprint": doc.as_ref().map_or_else(fingerprint, |d| d["fingerprint"].clone()),
        "speeds": doc.as_ref().map(|d| d["speeds"].clone()),
        "knobs": knobs,
        "device_classes": device_classes(doc.is_some()),
        "limits": limits(),
        "excluded": EXCLUDED.iter().map(|(n, why)| json!({"setting": n, "why": why})).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The load of a calibration that ended, in the system's average (Unix) and in the one a process on Windows makes for itself.
    #[test]
    fn a_calibrations_load_is_taken_off_only_where_it_is_in() {
        // 8 cores, over from 1,000 to 1,100, as `leave_load` writes it.
        let left = |now: f64, age: f64| left_of("8.000 1100.000 1000.000\n", now, age);
        let near = |x: f64, y: f64| (x - y).abs() < 1e-9;
        let unix = f64::INFINITY;
        assert!(near(left(1100.0, unix), 8.0) && near(left(1160.0, unix), 8.0 * (-1.0f64).exp()));
        assert_eq!(left(1701.0, unix), 0.0, "ten minutes later");
        // Windows: a new process looks for the first time after it ended, or in the middle of it; the server that ran it looked before.
        assert_eq!((left(1101.0, 0.25), left(1101.0, 0.0), left(1101.0, 50.0)), (0.0, 0.0, 0.0));
        assert!(near(left(1160.0, 200.0), 8.0 * (-1.0f64).exp()));
        assert_eq!((left_of("", 1.0, unix), left_of("8 1", 1.0, unix), left_of("NaN 1 1", 1.0, unix)), (0.0, 0.0, 0.0));
    }

    #[test]
    fn registry_is_consistent() {
        let mut names: Vec<_> = KNOBS.iter().map(|k| k.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), KNOBS.len());
        for w in Workload::ALL {
            assert!(knob(w.knob()).is_some(), "{}", w.knob());
        }
    }

    fn solve(cards: usize, bytes: u64, payoff: &str, bunching: &str, storage: &str) -> crate::device::Class {
        crate::device::Class::postflop("solve", 2, cards, bytes, payoff, bunching, storage)
    }

    /// A format-2 table (as a calibration override; the file's form is in `a_real_format_2_file_keeps_its_choices`):
    /// the nearest smaller size, never another field.
    #[test]
    fn device_classes_fall_back_to_the_nearest_size() {
        let _serial = device_test_guard();
        let table = json!({"turn/small/exact": "gpu", "turn/large/chipev": "cpu", "turn/small/chipev": "gpu"});
        with_override("postflop.device", table, || {
            assert_eq!(tuned(&solve(4, 1 << 20, "chipev", "exact", "f32")).unwrap().0, TunedDevice::Gpu);
            // Format 2's exact class stood for exact bunching with any payoff.
            assert_eq!(tuned(&solve(4, 1 << 20, "icm", "exact", "f32")).unwrap().0, TunedDevice::Gpu);
            // medium, not measured: the smaller class (small) stands for it.
            assert_eq!(tuned(&solve(4, 100 << 20, "chipev", "none", "f32")).unwrap().0, TunedDevice::Gpu);
            assert_eq!(tuned(&solve(4, 3 << 30, "chipev", "none", "f32")).unwrap().0, TunedDevice::Cpu);
            assert!(tuned(&solve(5, 1 << 20, "chipev", "exact", "f32")).is_none());
            // A last-iterate mode is a class of its own: f32's measurement does not stand in for it.
            assert!(tuned(&solve(4, 1 << 20, "chipev", "exact", "compact")).is_none());
            // Another path or player count never borrows heads-up's measurement.
            assert!(tuned(&crate::device::Class::postflop("label", 2, 4, 1 << 20, "chipev", "none", "f32")).is_none());
            assert!(tuned(&crate::device::Class::postflop("solve", 3, 4, 1 << 20, "chipev", "none", "f32")).is_none());
        });
        with_override("postflop.device", json!({"turn/small/exact-compact": "cpu", "turn/small/exact": "gpu"}), || {
            assert_eq!(tuned(&solve(4, 1 << 20, "chipev", "exact", "compact")).unwrap().0, TunedDevice::Cpu);
            assert_eq!(tuned(&solve(4, 100 << 20, "chipev", "exact", "lowmem")), None);
        });
        // Both, with its share; a value that is not a device is not a measurement.
        with_override("postflop.device", json!({"flop/medium/chipev": {"both": 0.4}, "turn/small/chipev": "fast", "turn/large/chipev": {"both": 1.5}}), || {
            assert_eq!(tuned(&solve(3, 100 << 20, "chipev", "none", "f32")).unwrap().0, TunedDevice::Both(0.4));
            assert!(tuned(&solve(4, 1 << 20, "chipev", "none", "f32")).is_none());
        });
        // Format 3 (the override `device`) first; its wildcard.
        with_override("device", json!({"solve/2/river/small/chipev/none/16bit": "gpu", "report/2/flop/*": {"workers": {"gpu": 1}}}), || {
            let (d, class) = tuned(&solve(5, 200 << 20, "chipev", "none", "16bit")).unwrap();
            assert_eq!(d, TunedDevice::Gpu);
            assert!(class.contains("nearest smaller"), "{class}");
            let report = crate::device::Class::postflop("report", 2, 3, 1 << 20, "chipev", "none", "f32");
            assert_eq!(tuned(&report).unwrap().0, TunedDevice::Workers { gpu: 1, cpu_threads: 0 });
            assert_eq!(batch_device("flop", false).map(|x| x.0), Some("both".into()));
            // Against a player model: not measured by it.
            assert_eq!(batch_device("flop", true), None);
        });
    }

    /// A path-wide value (`preflop.mc/*`) stands for every class of its path and no other path.
    #[test]
    fn a_path_wide_value_covers_its_path_only() {
        let _serial = device_test_guard();
        with_override("device", json!({"preflop.mc/*": "cpu"}), || {
            let c = crate::device::Class::preflop("preflop.mc", 6, 1 << 30, "chipev");
            assert_eq!(tuned(&c), Some((TunedDevice::Cpu, "preflop.mc/*".to_string())));
            assert!(tuned(&crate::device::Class::preflop("preflop.fgs", 6, 1 << 20, "icm")).is_none());
        });
    }

    #[test]
    fn an_unmeasured_class_never_borrows_from_a_bigger_one() {
        let _serial = device_test_guard();
        with_override("postflop.device", json!({"turn/large/chipev": "gpu", "turn/medium/exact": {"both": 0.3}}), || {
            assert_eq!(tuned(&solve(4, 1 << 20, "chipev", "none", "f32")), None);
            assert_eq!(tuned(&solve(4, 100 << 20, "chipev", "none", "f32")), None);
            assert_eq!(tuned(&solve(4, 1 << 20, "chipev", "exact", "f32")), None);
            assert_eq!(tuned(&solve(4, 3 << 30, "chipev", "exact", "f32")).unwrap().0, TunedDevice::Both(0.3));
            assert!(file_valid());
        });
    }

    /// A solve in progress is seen from any handle, two at once too, and its end; the calibration's own are not marked.
    #[test]
    #[cfg_attr(miri, ignore = "file locks")]
    fn a_solve_is_seen_while_it_runs() {
        let dir = crate::tempdir::TempDir::new("solving");
        let p = dir.path().join("tuning.json");
        let run = || {
            let f = solving_file(&p).unwrap();
            f.lock_shared().unwrap();
            f
        };
        assert!(!locked_by_someone(&p));
        let (one, two) = (run(), run());
        assert!(locked_by_someone(&p));
        drop(one);
        assert!(locked_by_someone(&p));
        drop(two);
        assert!(!locked_by_someone(&p));
        assert!(own_solves(solving).is_none());
    }

    /// The format-2 knob set's hash is the one real format-2 files carry (results/device_both_2026-12-19).
    #[test]
    fn format_2_files_keep_their_knob_hash() {
        assert_eq!(hash_names(FORMAT_2_KNOBS.iter().copied()), "c4e3ab515707a466");
        assert_ne!(registry_hash(), "c4e3ab515707a466", "format 3 added the device knob");
    }

    /// A real format-2 file (theta tune --thorough on this Mac, 2026-12-19) read by format 3: every class keeps its
    /// choice, its costs move to the new keys, and the fingerprint check passes on its own knob set.
    #[test]
    fn a_real_format_2_file_keeps_its_choices() {
        let text = include_str!("../../../results/device_both_2026-12-19/raw/tune_thorough/tuning.json");
        let mut doc: Value = serde_json::from_str(text).unwrap();
        assert_eq!(doc["format"], 2);
        // As if tuned on this machine (only the machine fields; its knob hash stays format 2's).
        let here = fingerprint();
        for k in COMPARED.iter().filter(|k| !["knobs", "races"].contains(k)) {
            doc["fingerprint"][*k] = here[*k].clone();
        }
        for (k, v) in extra() {
            doc["fingerprint"][k] = v.clone();
        }
        assert!(check(&doc).is_ok(), "{:?}", check(&doc));
        let mut bad = doc.clone();
        bad["fingerprint"]["knobs"] = json!(registry_hash());
        assert!(check(&bad).is_err(), "a format-2 file with another knob set is stale");
        // A format-3 file from before every race started from nothing (no `races`): measured again.
        let new = json!({"format": FORMAT, "fingerprint": fingerprint(), "knobs": {}});
        assert_eq!(check(&new), Ok(()));
        let mut old = new;
        old["fingerprint"].as_object_mut().unwrap().remove("races");
        assert!(check(&old).unwrap_err().contains("races"));
        let l = parse(&doc);
        let old = doc["knobs"]["postflop.device"]["value"].as_object().unwrap();
        assert_eq!(old.len(), 10);
        for (k2, v) in old {
            let news = crate::device::legacy_classes(k2);
            assert!(!news.is_empty(), "{k2}");
            for n in news {
                assert_eq!(l.device.get(&n), Some(v), "{k2} -> {n}");
                assert_eq!(l.device_costs.get(&n).map(|c| c.len()), doc["knobs"]["postflop.device"]["costs"][k2].as_object().map(|c| c.len()), "{n}");
            }
        }
        assert_eq!(l.device["solve/2/turn/small/chipev/exact/lowmem"], "gpu");
        assert_eq!(l.device["solve/2/turn/small/icm/exact/lowmem"], "gpu");
        assert_eq!(l.device["solve/2/river/small/chipev/none/f32"], "cpu");
        assert!(!l.knobs.contains_key("postflop.device") && !l.knobs.contains_key("batch.device"));
        // Its batch.device was not measured: no report class.
        assert!(!l.device.contains_key("report/2/flop/*"));
        assert!(l.knobs.contains_key("threads.mc"));
    }

    /// Observed samples under format-2 keys count for their format-3 classes.
    #[test]
    fn format_2_observed_samples_are_read_under_the_new_classes() {
        let m: Map<String, Value> = [("turn/small/exact|gpu".to_string(), json!([1.0])), ("solve/2/turn/small/chipev/exact/f32|gpu".to_string(), json!([2.0]))].into_iter().collect();
        let n = legacy_samples(&m);
        assert_eq!(n["solve/2/turn/small/chipev/exact/f32|gpu"], json!([2.0]), "the format-3 key's own samples first");
        assert_eq!(n["solve/2/turn/small/icm/exact/f32|gpu"], json!([1.0]));
    }

    /// A file from before a tree's size was its own: a medium turn on Linux may have been raced on a small one, and counts as not measured; nothing else goes,
    /// nothing goes elsewhere or from a thorough file, and what was measured since stays wherever it is.
    #[test]
    fn an_older_files_medium_turns_are_raced_again_on_linux() {
        let (turn, new, river, three) = ("solve/2/turn/medium/chipev/none/f32", "solve/2/turn/medium/icm/none/f32", "solve/2/river/small/chipev/none/f32", "solve/3/turn/medium/chipev/none/16bit");
        let doc = |profile: &str| json!({"format": FORMAT, "profile": profile, "device_plan": 3, "knobs": {"device": {"value": {turn: "gpu", new: "gpu", river: "gpu", three: "gpu"},
            "costs": {turn: {"cpu": 2.0, "gpu": 1.0}, new: {"cpu": 2.0, "gpu": 1.0, PER.0: PER.1}, river: {"cpu": 2.0, "gpu": 1.0}}}}});
        for (profile, linux, stays) in [("default", true, false), ("quick", true, false), ("thorough", true, true), ("default", false, true)] {
            let l = parse_on(&doc(profile), linux);
            assert_eq!((l.device.contains_key(turn), l.device_costs.contains_key(turn)), (stays, stays), "{profile}, Linux {linux}");
            assert!([new, river, three].iter().all(|c| l.device.contains_key(*c)), "{profile}: {:?}", l.device);
            assert_eq!(l.per_tree.iter().collect::<Vec<_>>(), [new], "{profile}");
            assert_eq!(l.device_costs[new].len(), 2, "the mark is no path");
        }
    }

    /// Samples from before the mark are dropped with the first new one: they are per GB of something else.
    #[test]
    fn older_observed_samples_are_dropped() {
        let dir = crate::tempdir::TempDir::new("observed-old");
        let (p, fp) = (dir.join("observed.json"), json!({"cpu": "test"}));
        std::fs::write(&p, json!({"fingerprint": fp, "samples": {"a|gpu": [0.4, 0.4], "b|cpu": [1.0]}}).to_string()).unwrap();
        assert_eq!(Value::Object(observe_at(&p, &fp, "a|gpu", 1.0)), json!({"a|gpu": [1.0]}));
        assert_eq!(Value::Object(observe_at(&p, &fp, "a|gpu", 1.1)), json!({"a|gpu": [1.0, 1.1]}));
    }

    #[test]
    fn observed_samples_of_other_writers_are_kept() {
        let dir = crate::tempdir::TempDir::new("observed");
        let p = dir.join("observed.json");
        let fp = json!({"cpu": "test"});
        observe_at(&p, &fp, "river/small/chipev|cpu", 1.0);
        // Another process adds a sample meanwhile (its own copy of the file plus one).
        let mut d: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        d["samples"]["river/small/chipev|gpu"] = json!([0.5]);
        std::fs::write(&p, d.to_string()).unwrap();
        let m = observe_at(&p, &fp, "river/small/chipev|cpu", 2.0);
        assert_eq!(m["river/small/chipev|gpu"], json!([0.5]));
        assert_eq!(m["river/small/chipev|cpu"], json!([1.0, 2.0]));
        // Threads of one process: every sample lands, the file stays JSON.
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..5 {
                        observe_at(&p, &fp, "turn/small/exact|gpu", 3.0);
                    }
                });
            }
        });
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(d["samples"]["turn/small/exact|gpu"].as_array().unwrap().len(), OBSERVED_KEPT);
        // Another machine's file is not merged.
        let m = observe_at(&p, &json!({"cpu": "other"}), "river/small/chipev|cpu", 4.0);
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn a_malformed_variable_does_not_hide_the_next_one() {
        let (bad, good) = ("x".to_string(), "6".to_string());
        let envs = [("THETA_THREADS_MC", Some(&bad)), ("THETA_THREADS", Some(&good))];
        assert_eq!(first_number(None, &envs, Some(&Value::from(4))), Some((6, Source::Environment)));
        let envs = [("THETA_THREADS_MC", Some(&bad)), ("THETA_THREADS", None)];
        assert_eq!(first_number(None, &envs, Some(&Value::from(4))), Some((4, Source::Tuned)), "the tuned value");
        assert_eq!(first_number(Some(&Value::from(3)), &envs, None), Some((3, Source::Calibration)));
        assert_eq!(first_number(None, &envs, None), None);
    }

    /// The take-over of a lock seen stale: a fresh lock found in its place (another process took it over in
    /// between) is left alone.
    #[test]
    fn a_fresh_lock_is_never_taken_over() {
        let dir = crate::tempdir::TempDir::new("tunelock-race");
        let lp = dir.join("tuning.json.lock");
        std::fs::write(&lp, "123 4 5\n").unwrap();
        assert!(!take_over_stale(&lp));
        assert_eq!(std::fs::read_to_string(&lp).unwrap(), "123 4 5\n", "the fresh lock is back in place");
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1, "nothing left aside");
        let f = std::fs::OpenOptions::new().write(true).open(&lp).unwrap();
        f.set_modified(std::time::SystemTime::now() - LOCK_STALE * 2).unwrap();
        assert!(take_over_stale(&lp));
        assert!(!lp.exists());
    }

    #[test]
    fn a_held_lock_is_kept_fresh_and_only_its_holder_removes_it() {
        let dir = crate::tempdir::TempDir::new("tunelock");
        let lp = dir.join("tuning.json.lock");
        let held = lock_at(&lp, std::time::Duration::from_millis(50)).unwrap();
        assert!(lock_at(&lp, LOCK_HEARTBEAT).is_none());
        // Backdated past LOCK_STALE (as a long calibration would be without the heartbeat): the holder touches it again.
        let old = std::time::SystemTime::now() - LOCK_STALE - std::time::Duration::from_secs(60);
        std::fs::OpenOptions::new().write(true).open(&lp).unwrap().set_modified(old).unwrap();
        // Poll (at most 20 s) until the holder's heartbeat has touched it: a slow runner starts the thread late.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while std::fs::metadata(&lp).and_then(|m| m.modified()).is_ok_and(|t| t < old + std::time::Duration::from_secs(30)) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(lock_at(&lp, LOCK_HEARTBEAT).is_none(), "a live holder's lock was taken over");
        // A lock another process took over (stale holder): the old holder's drop leaves it in place.
        std::fs::write(&lp, "999999 1 1\n").unwrap();
        drop(held);
        assert!(lp.exists());
        std::fs::remove_file(&lp).unwrap();
        let again = lock_at(&lp, LOCK_HEARTBEAT).unwrap();
        drop(again);
        assert!(!lp.exists());
    }

    #[test]
    fn real_solves_overrule_the_calibration_only_beyond_the_noise() {
        let costs: HashMap<String, f64> = [("cpu".to_string(), 1.0), ("gpu".to_string(), 0.8)].into_iter().collect();
        let samples = |v: &[f64]| json!(v);
        // The GPU chosen; 5 real GPU solves at 1.2 (slower than the CPU's calibrated 1.0 by more than 5 %): the CPU.
        let m: Map<String, Value> = [("turn/small/chipev|gpu".to_string(), samples(&[1.2, 1.21, 1.19, 1.2, 1.2]))].into_iter().collect();
        assert_eq!(learned_from(&costs, &m, "turn/small/chipev", TunedDevice::Gpu).unwrap().0, TunedDevice::Cpu);
        // Within the margin (1.02 vs 1.0): the calibration stands.
        let m: Map<String, Value> = [("turn/small/chipev|gpu".to_string(), samples(&[1.02, 1.02, 1.02, 1.02, 1.02]))].into_iter().collect();
        assert!(learned_from(&costs, &m, "turn/small/chipev", TunedDevice::Gpu).is_none());
        // Noisy solves (spread 0.6..1.6: noise 0.5, margin 100 %): no switch.
        let m: Map<String, Value> = [("turn/small/chipev|gpu".to_string(), samples(&[0.6, 1.6, 1.2, 1.3, 1.25]))].into_iter().collect();
        assert!(learned_from(&costs, &m, "turn/small/chipev", TunedDevice::Gpu).is_none());
        // Too few solves (4): no switch.
        let m: Map<String, Value> = [("turn/small/chipev|gpu".to_string(), samples(&[2.0, 2.0, 2.0, 2.0]))].into_iter().collect();
        assert!(learned_from(&costs, &m, "turn/small/chipev", TunedDevice::Gpu).is_none());
        // The CPU chosen, the GPU's real solves faster than the CPU's real ones: the GPU (observed beats calibrated).
        let m: Map<String, Value> = [
            ("turn/small/chipev|cpu".to_string(), samples(&[1.0; 5])),
            ("turn/small/chipev|gpu".to_string(), samples(&[0.5; 5])),
        ].into_iter().collect();
        assert_eq!(learned_from(&costs, &m, "turn/small/chipev", TunedDevice::Cpu).unwrap().0, TunedDevice::Gpu);
    }

    #[test]
    fn devices_round_trip_and_batch_reads_its_street() {
        let _serial = device_test_guard();
        for d in [TunedDevice::Cpu, TunedDevice::Gpu, TunedDevice::Both(0.25)] {
            assert_eq!(TunedDevice::parse(&d.to_json()), Some(d));
        }
        assert_eq!(TunedDevice::parse(&json!("both")), None);
        assert_eq!(TunedDevice::parse(&json!({"both": 0})), None);
        with_override("batch.device", json!({"flop": "both"}), || {
            assert_eq!(batch_device("flop", false), Some(("both".into(), Source::Calibration)));
            assert_eq!(batch_device("flop", true), None);
            assert_eq!(batch_device("turn", false), None);
        });
        with_override("batch.device", json!({"flop": "gpu"}), || assert_eq!(batch_device("flop", false), None));
    }

    #[test]
    fn check_rejects_other_machines_and_formats() {
        let good = json!({"format": FORMAT, "fingerprint": fingerprint(), "knobs": {}});
        assert!(check(&good).is_ok());
        let mut other = good.clone();
        other["fingerprint"]["cpu"] = json!("Some Other CPU");
        assert!(check(&other).unwrap_err().contains("cpu"));
        let mut old = good.clone();
        old["fingerprint"]["theta_version"] = json!("0.0.1 release 0");
        assert!(check(&old).unwrap_err().contains("theta_version"));
        let mut fmt = good.clone();
        fmt["format"] = json!(FORMAT + 1);
        assert!(check(&fmt).is_err());
        // A format-1 file measured only the CPU and the GPU: never read, so auto never picks "both" from it.
        fmt["format"] = json!(1);
        assert!(check(&fmt).unwrap_err().contains("format 1"));
        assert!(check(&json!({"format": FORMAT, "fingerprint": fingerprint()})).is_err());
    }
}
