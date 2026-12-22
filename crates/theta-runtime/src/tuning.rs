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
pub const FORMAT: u64 = 2;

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

/// The size bucket of a postflop tree for the device choice, by its full tree's bytes.
pub fn size_bucket(full_tree_bytes: u64) -> &'static str {
    match full_tree_bytes {
        b if b < 64 << 20 => "small",
        b if b < 1 << 30 => "medium",
        _ => "large",
    }
}

/// The street of a board of `cards` cards.
pub fn street(cards: usize) -> &'static str {
    match cards {
        0..=3 => "flop",
        4 => "turn",
        _ => "river",
    }
}

/// The tree class of the device choice: "street/size/feature", feature one of chipev, payoffs,
/// exact (exact bunching), with `-lowmem` or `-compact` for the last-iterate modes (low_memory, storage compact).
pub fn device_class(board_cards: usize, full_tree_bytes: u64, feature: &str) -> String {
    format!("{}/{}/{}", street(board_cards), size_bucket(full_tree_bytes), feature)
}

/// A device as the tuning file names it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TunedDevice {
    Cpu,
    Gpu,
    /// The CPU and the GPU on one solve; the GPU's share of the work per iteration.
    Both(f32),
}

impl TunedDevice {
    /// "cpu", "gpu", or `{"both": share}` (share in (0, 1)); anything else is not a device.
    pub fn parse(v: &Value) -> Option<TunedDevice> {
        match v {
            Value::String(s) if s == "cpu" => Some(TunedDevice::Cpu),
            Value::String(s) if s == "gpu" => Some(TunedDevice::Gpu),
            Value::Object(m) => {
                let share = m.get("both")?.as_f64()? as f32;
                (share > 0.0 && share < 1.0).then_some(TunedDevice::Both(share))
            }
            _ => None,
        }
    }

    pub fn to_json(self) -> Value {
        match self {
            TunedDevice::Cpu => json!("cpu"),
            TunedDevice::Gpu => json!("gpu"),
            TunedDevice::Both(share) => json!({"both": (share as f64 * 1000.0).round() / 1000.0}),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TunedDevice::Cpu => "cpu",
            TunedDevice::Gpu => "gpu",
            TunedDevice::Both(_) => "both",
        }
    }
}

/// The tuned device of a tree class: Some((device, class measured)) from a calibration override or the tuning file:
/// the class itself, else the same street and feature at the nearest **smaller** size measured (a smaller tree is
/// harder for the GPU and both, whose fixed costs weigh more there: a win there carries to bigger trees, a win on a
/// bigger tree says nothing about a smaller one). None: not measured; the caller then takes the CPU when the tuning file
/// is valid ([`file_valid`]), never a guess. A value that is not a device (another format's) is skipped.
pub fn tuned_device(board_cards: usize, full_tree_bytes: u64, feature: &str) -> Option<(TunedDevice, String)> {
    let table = match overrides().read().unwrap().get("postflop.device") {
        Some(v) => v.clone(),
        None => loaded().knobs.get("postflop.device")?.clone(),
    };
    let table = table.as_object()?;
    let want = device_class(board_cards, full_tree_bytes, feature);
    let st = street(board_cards);
    let sizes = ["small", "medium", "large"];
    let at = sizes.iter().position(|s| *s == size_bucket(full_tree_bytes)).unwrap_or(0);
    for i in (0..=at).rev() {
        let class = format!("{st}/{}/{feature}", sizes[i]);
        if let Some(d) = table.get(&class).and_then(TunedDevice::parse) {
            return Some((d, if class == want { class } else { format!("{class} (the nearest smaller class measured, for {want})") }));
        }
    }
    None
}

/// Whether a tuning file valid for this machine and build is loaded (or a calibration is running with a device
/// table): an unmeasured class then runs on the CPU rather than the built-in rule.
pub fn file_valid() -> bool {
    overrides().read().unwrap().contains_key("postflop.device") || loaded().valid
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
/// `tune::start_background_fill`). Returns whether one was started (or is running); false without a starter.
static BACKGROUND: OnceLock<fn(&str) -> bool> = OnceLock::new();

pub fn set_background_starter(f: fn(&str) -> bool) {
    let _ = BACKGROUND.set(f);
}

pub fn request_background(why: &str) -> bool {
    BACKGROUND.get().is_some_and(|f| f(why))
}

// ------------------------------------------------------------- learning from solves

/// The file of costs observed in real solves (`observed.json` beside the tuning file): per tree class and device, the
/// last [`OBSERVED_KEPT`] costs (seconds per iteration per GB of the full tree), for this machine and build only.
pub fn observed_path() -> Option<PathBuf> {
    path().map(|p| p.with_file_name("observed.json"))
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
        .filter(|d| d.get("fingerprint") == Some(&fingerprint()))
        .and_then(|d| d.get("samples").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    *observed().write().unwrap() = Some(m.clone());
    m
}

/// Records a real solve's cost (seconds per iteration per GB of the full tree) for `class` on `device` ("cpu", "gpu",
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
    *observed().write().unwrap() = Some(m);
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
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let _g = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut m = std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|d| d.get("fingerprint") == Some(fp))
        .and_then(|d| d.get("samples").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    push_sample(&mut m, key, cost);
    let doc = json!({"fingerprint": fp, "samples": m});
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = p.with_extension(format!("json.tmp{}.{seq}", std::process::id()));
    if std::fs::write(&tmp, doc.to_string()).is_ok() && std::fs::rename(&tmp, p).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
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
/// no disagreement (or too few solves).
pub fn learned_device(class: &str, chosen: TunedDevice) -> Option<(TunedDevice, String)> {
    let costs = loaded().device_costs.get(class).cloned()?;
    learned_from(&costs, &observed_load(), class, chosen)
}

/// [`learned_device`] on given calibration costs and observed samples.
pub fn learned_from(costs: &HashMap<String, f64>, m: &Map<String, Value>, class: &str, chosen: TunedDevice) -> Option<(TunedDevice, String)> {
    let name = |d: TunedDevice| match d {
        TunedDevice::Both(x) => format!("both:{x:.1}"),
        d => d.name().to_string(),
    };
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
    let d = match path.split_once(':') {
        Some((_, x)) => TunedDevice::Both(x.parse().ok()?),
        None => TunedDevice::parse(&json!(path))?,
    };
    Some((d, format!("{class}: {n} real solves on the {} took {mine:.4} s per iteration per GB, the {path} {cost:.4} ({src}): learned", name(chosen))))
}

/// The batch device of `street` ("flop": postflop_report's flops): Some(("cpu" or "both", where it came from)) from
/// `THETA_BATCH_DEVICE` (one value for every street), a calibration override or the tuning file (`{"flop": "both"}`);
/// None: not measured (CPU workers only).
pub fn batch_device(street: &str) -> Option<(String, Source)> {
    let (v, src) = value("batch.device")?;
    let d = match &v {
        Value::String(s) => s.clone(),
        Value::Object(m) => m.get(street)?.as_str()?.to_string(),
        _ => return None,
    };
    ["cpu", "both"].contains(&d.as_str()).then_some((d, src))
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
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for k in KNOBS {
        for b in k.name.bytes().chain([0u8]) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// The fields of the fingerprint that must match for a file to be used (with the fields of [`set_fingerprint_extra`]).
pub const COMPARED: &[&str] = &["cpu", "cores", "performance_cores", "memory_gb", "os", "arch", "theta_version", "knobs"];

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
    if doc.get("format").and_then(Value::as_u64) != Some(FORMAT) {
        return Err(format!("format {} (this theta reads {FORMAT})", doc.get("format").unwrap_or(&Value::Null)));
    }
    if !doc.get("knobs").is_some_and(Value::is_object) {
        return Err("no knobs".into());
    }
    let here = fingerprint();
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
    knobs: HashMap<String, Value>,
    speeds: HashMap<String, f64>,
    /// Resource limits (`limits`: open solves' memory budget, cache sizes, idle times;
    /// [`crate::registry::setting`]). Not knobs: they decide what stays in memory, not how fast.
    limits: HashMap<String, u64>,
    /// [`stale_reason`].
    stale: Option<String>,
    /// [`low_confidence`].
    low_confidence: bool,
    /// [`file_valid`].
    valid: bool,
    /// The calibration's cost per class and path (seconds per iteration per GB of the full tree): `knobs.postflop.device.costs`.
    device_costs: HashMap<String, HashMap<String, f64>>,
}

fn cell() -> &'static RwLock<Option<Arc<Loaded>>> {
    static L: OnceLock<RwLock<Option<Arc<Loaded>>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

fn loaded() -> Arc<Loaded> {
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
    let mut out = Loaded { low_confidence: doc["confidence"] == "low", valid: true, ..Loaded::default() };
    if let Some(knobs) = doc["knobs"].as_object() {
        for (name, entry) in knobs {
            if knob(name).is_some() {
                if let Some(v) = entry.get("value").filter(|v| !v.is_null()) {
                    out.knobs.insert(name.clone(), v.clone());
                }
            }
        }
    }
    if let Some(c) = doc["knobs"]["postflop.device"]["costs"].as_object() {
        for (class, paths) in c {
            let m: HashMap<String, f64> = paths.as_object().into_iter().flatten().filter_map(|(p, v)| Some((p.clone(), v.as_f64()?))).collect();
            out.device_costs.insert(class.clone(), m);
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

/// A resource limit from the tuning file's `limits` object (e.g. `open_solves_mb`), when the file is
/// valid for this machine; see [`crate::registry::setting`].
pub fn limit(name: &str) -> Option<u64> {
    loaded().limits.get(name).copied()
}

/// Reads the file again (after a calibration wrote it, or a reset).
pub fn reload() {
    *cell().write().unwrap() = None;
    *observed().write().unwrap() = None;
}

/// Writes a tuning document (whole, through a temporary file and a rename) and loads it.
pub fn store(doc: &Value) -> Result<PathBuf, String> {
    let p = path().ok_or("no place for the tuning file (set THETA_TUNING_FILE)")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = p.with_extension(format!("json.tmp{}", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(doc).map_err(|e| e.to_string())? + "\n")
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", p.display())
    })?;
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
        "busy": load.is_some_and(|l| l >= 0.5 * cores as f64),
    })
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
        "limits": limits(),
        "excluded": EXCLUDED.iter().map(|(n, why)| json!({"setting": n, "why": why})).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn device_classes_fall_back_to_the_nearest_size() {
        assert_eq!(device_class(5, 1 << 20, "chipev"), "river/small/chipev");
        assert_eq!(device_class(3, 2 << 30, "exact"), "flop/large/exact");
        let table = json!({"turn/small/exact": "gpu", "turn/large/chipev": "cpu", "turn/small/chipev": "gpu"});
        with_override("postflop.device", table, || {
            assert_eq!(tuned_device(4, 1 << 20, "exact").unwrap().0, TunedDevice::Gpu);
            // medium, not measured: the smaller class (small) stands for it.
            assert_eq!(tuned_device(4, 100 << 20, "chipev").unwrap().0, TunedDevice::Gpu);
            assert_eq!(tuned_device(4, 3 << 30, "chipev").unwrap().0, TunedDevice::Cpu);
            assert!(tuned_device(5, 1 << 20, "exact").is_none());
            // A last-iterate mode is a class of its own: f32's measurement does not stand in for it.
            assert!(tuned_device(4, 1 << 20, "exact-compact").is_none());
        });
        with_override("postflop.device", json!({"turn/small/exact-compact": "cpu", "turn/small/exact": "gpu"}), || {
            assert_eq!(tuned_device(4, 1 << 20, "exact-compact").unwrap().0, TunedDevice::Cpu);
            assert_eq!(tuned_device(4, 100 << 20, "exact-lowmem"), None);
        });
        // Both, with its share; a value that is not a device is not a measurement.
        with_override("postflop.device", json!({"flop/medium/chipev": {"both": 0.4}, "turn/small/chipev": "fast", "turn/large/chipev": {"both": 1.5}}), || {
            assert_eq!(tuned_device(3, 100 << 20, "chipev").unwrap().0, TunedDevice::Both(0.4));
            assert!(tuned_device(4, 1 << 20, "chipev").is_none());
        });
    }

    #[test]
    fn an_unmeasured_class_never_borrows_from_a_bigger_one() {
        with_override("postflop.device", json!({"turn/large/chipev": "gpu", "turn/medium/exact": {"both": 0.3}}), || {
            assert_eq!(tuned_device(4, 1 << 20, "chipev"), None);
            assert_eq!(tuned_device(4, 100 << 20, "chipev"), None);
            assert_eq!(tuned_device(4, 1 << 20, "exact"), None);
            assert_eq!(tuned_device(4, 3 << 30, "exact").unwrap().0, TunedDevice::Both(0.3));
            assert!(file_valid());
        });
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
        std::thread::sleep(std::time::Duration::from_millis(600));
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
        for d in [TunedDevice::Cpu, TunedDevice::Gpu, TunedDevice::Both(0.25)] {
            assert_eq!(TunedDevice::parse(&d.to_json()), Some(d));
        }
        assert_eq!(TunedDevice::parse(&json!("both")), None);
        assert_eq!(TunedDevice::parse(&json!({"both": 0})), None);
        with_override("batch.device", json!({"flop": "both"}), || {
            assert_eq!(batch_device("flop"), Some(("both".into(), Source::Calibration)));
            assert_eq!(batch_device("turn"), None);
        });
        with_override("batch.device", json!({"flop": "gpu"}), || assert_eq!(batch_device("flop"), None));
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
