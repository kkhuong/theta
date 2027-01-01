//! API golden tests: every operation of `theta_api::operations()` on small fixture inputs, the
//! output JSON (and text) normalised and compared with the recorded `tests/golden/expected/*.json`.
//! The refactor's safety net (docs/REFACTOR_2026-12.md, phase 0): phases 1-6 must leave every
//! one of them identical.
//!
//! Run:      cargo test --release -p theta-api --test golden_api   (four shards of consecutive cases, `api_golden_<k>`)
//! One case: GOLDEN_FILTER=postflop cargo test --release -p theta-api --test golden_api -- --nocapture
//! Record:   GOLDEN_UPDATE=1 cargo test --release -p theta-api --test golden_api
//!           (only for a deliberate change of an operation's output, with the owner's OK; see
//!           docs/agents.md, "Golden tests and the refactor safety net").
//!
//! A case (`tests/golden/cases/<name>.json`) is a list of steps run in one process, in order:
//!
//!     {"about": "...", "steps": [
//!         {"op": "postflop_solve", "args": {...}, "keep": {"h": "/handle"}},
//!         {"op": "postflop_node", "args": {"handle": "{h}", "line": ""}},
//!         {"op": "report_queue", "args": {...}, "until": {"pointer": "/state", "equals": "done"}},
//!         {"op": "...", "args": {...}, "error": true}
//!     ], "mask": ["key", "/json/pointer"]}
//!
//! In args, strings are substituted: `{TMP}` (a fresh directory per case), `{FIX}` (theta's
//! `fixtures/`), `{DATA}` (`tests/data/`), `{GOLD}` (`tests/golden/`) and `{name}` for a value
//! kept by an earlier step (`keep`: name -> JSON pointer into that step's output). A string that
//! is exactly `"{name}"` is replaced by the kept value itself (any JSON). `until` repeats the step
//! (every 50 ms, at most 120 s) until the pointer equals the value; only the last answer is
//! recorded. `error: true` expects the call to fail and records the message.
//! `"quiet": true` runs the step without recording its output (setup). `"background": "b"`
//! starts the call on another thread (nothing recorded); a later step `{"op": .., "join": "b"}`
//! waits for it and records its answer. `"only": ["/pointer", ..]` records only those parts
//! (for answers whose rest depends on timing, such as a sampling stopped by another call).
//!
//! Beside its answers a case records their shapes (`shapes/<name>.json`, `shape/mod.rs`): a field or kind no recorded answer had fails too. The app's
//! types are made from them (`app_types.rs`).
//!
//! Normalisation (what is masked and why) is in [`normalise`]: timings, memory readings, paths
//! and per-run ids are masked; numbers are rounded to 9 significant digits (so a phase that
//! reorders an addition still passes, a real change does not); arrays longer than 48, objects
//! with more than 64 keys and strings over 1500 characters are stored as their length, a hash of
//! the normalised content and a few sampled values.
//!
//! Settings fixed for every case: THETA_THREADS=4 (results that depend on the thread count are
//! the same on every machine), THETA_CACHE=off, THETA_TUNE=off, THETA_REPORT_QUEUE=off, and
//! THETA_PLAY_DIR / THETA_MODELS_DIR / THETA_TUNING_FILE in a temporary directory.

mod shape;

use theta_runtime::tempdir::TempDir;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// Whether this build can solve on a GPU.
const GPU_PATH: bool = cfg!(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"));

const MAX_ARRAY: usize = 48;
const MAX_KEYS: usize = 64;
const MAX_STRING: usize = 1500;

/// Keys whose values vary from run to run by nature: wall-clock times, memory readings of this
/// process or machine, random per-run ids, dates and the machine's own capacities.
const MASK_KEYS: &[&str] = &[
    "elapsed", "elapsed_s", "elapsed_ms", "check_times", "iterate_ms", "seconds", "secs", "ms", "time_ms_used", "solve_s", "build_s", "total_s",
    "save_s", "load_s", "time_s", "seconds_per_flop", "est_seconds", "took", "took_s", "took_ms", "duration", "duration_s", "duration_ms", "wall",
    "wall_s", "speed", "rate", "per_second", "iterations_per_second", "eta", "eta_s", "started", "finished_at",
    "started_at", "created", "created_at", "modified", "modified_at", "updated", "updated_at",
    "process_memory", "rss", "rss_mb", "peak_rss", "peak_rss_mb", "memory_now", "available_mb", "available_memory",
    "ram_bytes", "machine", "solved_with", "not_on_the_gpu", "cores", "cpu", "system", "think_ms", "thinking_ms", "session", "job", "job_id", "solve_id",
];

/// The recorded output with today's masks applied (idempotent): a key masked since it was recorded ([`machine_fact`],
/// 2026-12-18) compares as masked without recording the files again.
fn remask(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter().map(|(k, x)| (k.clone(), if is_masked(k, &[]) || size_of_a_file(k, o) { json!("<masked>") } else { remask(x) })).collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(remask).collect()),
        _ => v.clone(),
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn golden_dir() -> PathBuf {
    root().join("tests/golden")
}

fn fixtures() -> PathBuf {
    theta_runtime::tempdir::canonical(&root().join("../../fixtures")).unwrap()
}

struct Ctx {
    tmp: PathBuf,
    kept: BTreeMap<String, Value>,
    /// (text, placeholder) replaced in every string of the output.
    paths: Vec<(String, String)>,
    /// Hand and tournament numbers and dates taken from the clock (Play's hand histories).
    scrub_clock: bool,
}

impl Ctx {
    fn subst_str(&self, s: &str) -> Value {
        if let Some(name) = s.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
            if let Some(v) = self.kept.get(name) {
                return v.clone();
            }
        }
        let mut s = s.replace("{TMP}", &self.tmp.display().to_string());
        s = s.replace("{FIX}", &fixtures().display().to_string());
        s = s.replace("{DATA}", &root().join("tests/data").display().to_string());
        s = s.replace("{GOLD}", &golden_dir().display().to_string());
        for (k, v) in &self.kept {
            let pat = format!("{{{k}}}");
            if s.contains(&pat) {
                let rep = match v {
                    Value::String(x) => x.clone(),
                    other => other.to_string(),
                };
                s = s.replace(&pat, &rep);
            }
        }
        Value::String(s)
    }

    fn subst(&self, v: &Value) -> Value {
        match v {
            Value::String(s) => self.subst_str(s),
            Value::Array(a) => Value::Array(a.iter().map(|x| self.subst(x)).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), self.subst(x))).collect()),
            other => other.clone(),
        }
    }

    fn strip_paths(&self, s: &str) -> String {
        // Windows: `\` in paths compared as `/`, as recorded (the placeholders' own paths too; 2026-12-18).
        let slash = |t: &str| if cfg!(windows) { t.replace('\\', "/") } else { t.to_string() };
        let mut s = slash(s);
        for (from, to) in &self.paths {
            if !from.is_empty() {
                s = s.replace(&slash(from), to);
            }
        }
        if self.scrub_clock {
            s = scrub_clock(&s);
        }
        s
    }
}

/// Numbers after "Hand #", "Tournament #" and "Table '" become N, and dates
/// (YYYY/MM/DD HH:MM:SS) become <date>: Play numbers its hands and tournaments from the clock.
fn scrub_clock(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let date_at = |i: usize| -> bool {
        let pat = b"dddd/dd/dd dd:dd:dd";
        i + pat.len() <= b.len()
            && pat.iter().enumerate().all(|(k, &p)| if p == b'd' { b[i + k].is_ascii_digit() } else { b[i + k] == p })
    };
    while i < b.len() {
        if date_at(i) {
            out.push_str("<date>");
            i += 19;
            continue;
        }
        let mut matched = false;
        for pre in ["Hand #", "Tournament #", "Table '"] {
            if s[i..].starts_with(pre) {
                out.push_str(pre);
                i += pre.len();
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if i > start {
                    out.push('N');
                }
                matched = true;
                break;
            }
        }
        if !matched {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn hash(v: &Value) -> String {
    let mut h = Sha256::new();
    h.update(serde_json::to_string(v).unwrap().as_bytes());
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// 9 significant digits: the same for every bit-identical or merely re-associated result.
fn round(x: f64) -> Value {
    if !x.is_finite() {
        return json!(format!("{x}"));
    }
    if x == 0.0 {
        return json!(0.0);
    }
    let r: f64 = format!("{x:.8e}").parse().unwrap();
    json!(r)
}

/// A fact of the machine or the clock, by the shape of its key (a rule, so a new field is covered without a list
/// entry; 2026-12-18, after the public CI's first run failed on `ram_bytes` recorded on the 18 GB Mac): wall-clock
/// times and time estimates (`*_ms`, `*_s`, `*second*`, `elapsed*`, `time*`, `est_*`), the machine's memory
/// (`ram*`, `available*`, `*rss*`) and its processors and threads (`cpu*`, `*_cpu`, `gpu`, `cores`, `threads`,
/// `machine`, `system`). Solver answers and tree sizes (`memory_bytes`, `nodes`, EVs) never match it.
fn machine_fact(k: &str) -> bool {
    k.ends_with("_ms")
        || k.ends_with("_s")
        || k.contains("second")
        || k.starts_with("elapsed")
        || k.starts_with("time")
        || k.starts_with("est_")
        || k == "ram"
        || k.starts_with("ram_")
        || k.starts_with("available")
        || k.contains("rss")
        || k.starts_with("cpu")
        || k.ends_with("_cpu")
        || matches!(k, "gpu" | "cores" | "threads" | "machine" | "system")
}

/// The size of a `.theta` file, which holds a note of the machine that solved it (`solved_with`) and an id of its own.
fn size_of_a_file(key: &str, of: &Map<String, Value>) -> bool {
    let theta = |k: &str| of.get(k).and_then(Value::as_str).is_some_and(|p| p.ends_with(".theta"));
    key == "bytes" && of.get("format").is_some_and(|f| f == "theta") || key == "output_bytes" && theta("output") || key == "input_bytes" && theta("input")
}

fn is_masked(key: &str, extra: &[String]) -> bool {
    MASK_KEYS.contains(&key) || machine_fact(key) || extra.iter().any(|m| m == key)
}

fn normalise(v: &Value, ctx: &Ctx, extra: &[String], pointer: &str) -> Value {
    if extra.iter().any(|m| m.starts_with('/') && m == pointer) {
        return json!("<masked>");
    }
    match v {
        Value::Number(n) => {
            if n.is_f64() {
                round(n.as_f64().unwrap())
            } else {
                v.clone()
            }
        }
        Value::String(s) => {
            let s = ctx.strip_paths(s);
            if s.len() > MAX_STRING {
                let head: String = s.chars().take(300).collect();
                json!({"$string_len": s.len(), "$sha": hash(&json!(s)), "$head": head})
            } else {
                json!(s)
            }
        }
        Value::Array(a) => {
            let items: Vec<Value> =
                a.iter().enumerate().map(|(i, x)| normalise(x, ctx, extra, &format!("{pointer}/{i}"))).collect();
            if items.len() > MAX_ARRAY {
                let n = items.len();
                let picks = [0, 1, n / 2, n - 1];
                let sample: Vec<Value> = picks.iter().map(|&i| json!({"i": i, "v": summarise(&items[i])})).collect();
                json!({"$array_len": n, "$sha": hash(&Value::Array(items)), "$sample": sample})
            } else {
                Value::Array(items)
            }
        }
        Value::Object(o) => {
            let mut m = Map::new();
            for (k, x) in o {
                let p = format!("{pointer}/{k}");
                // The report queue's estimate ("Takes about 2 s") is its masked `seconds` as text: wall-clock.
                let estimate = k == "text" && x.as_str().is_some_and(|s| s.starts_with("Takes about ") || s.starts_with("Takes roughly "));
                if is_masked(k, extra) || size_of_a_file(k, o) || estimate {
                    m.insert(k.clone(), json!("<masked>"));
                } else {
                    m.insert(ctx.strip_paths(k), normalise(x, ctx, extra, &p));
                }
            }
            if m.len() > MAX_KEYS {
                let n = m.len();
                let keys: Vec<&String> = m.keys().collect();
                let sample: Map<String, Value> =
                    [0, 1, n / 2, n - 1].iter().map(|&i| (keys[i].clone(), summarise(&m[keys[i].as_str()]))).collect();
                json!({"$object_len": n, "$sha": hash(&Value::Object(m.clone())), "$sample": sample})
            } else {
                Value::Object(m)
            }
        }
        other => other.clone(),
    }
}

/// A sampled value, itself kept small.
fn summarise(v: &Value) -> Value {
    let s = serde_json::to_string(v).unwrap();
    if s.len() > 400 {
        json!({"$sha": hash(v), "$json_len": s.len()})
    } else {
        v.clone()
    }
}

/// Wall-clock times inside a text line: milliseconds ("read 0 ms, wrote 1 ms") become `<n> ms`, and whole seconds closed by a
/// semicolon ("0.26% pot; 0 s; handle g-auto", postflop_auto_sizing) become `<n> s;`.
fn mask_times(line: &str) -> String {
    let words: Vec<&str> = line.split(' ').collect();
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or("");
        let time = next.trim_end_matches([',', ';', '.', ')']) == "ms" || next == "s;";
        if time && !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()) {
            out.push("<n>");
        } else {
            out.push(w);
        }
    }
    out.join(" ")
}

fn normalise_text(text: &str, ctx: &Ctx, text_mask: &[String], mask: &[String]) -> Value {
    // Operations whose text is their JSON: normalised as JSON (timings masked).
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            return json!({"$json_text": normalise(&v, ctx, mask, "")});
        }
    }
    let t = ctx.strip_paths(text);
    let lines: Vec<String> = t
        .lines()
        .map(|l| if text_mask.iter().any(|m| l.contains(m.as_str())) { "<masked line>".to_string() } else { mask_times(l) })
        .collect();
    let joined = lines.join("\n");
    if std::env::var_os("GOLDEN_FULL_TEXT").is_some() {
        return Value::Array(lines.into_iter().map(Value::String).collect());
    }
    if lines.len() > 120 || joined.len() > 12000 {
        let head: Vec<&String> = lines.iter().take(15).collect();
        json!({"$text_lines": lines.len(), "$sha": hash(&json!(joined)), "$head": head})
    } else {
        Value::Array(lines.into_iter().map(Value::String).collect())
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The recorded form of a case's answers, and their shapes.
/// Operations whose next answer depends on their last call (a hand that is played on, a list that grows, a spot that is changed): each is told to stop in
/// a run of its own, after the steps before it and when the case itself is over.
const GOES_ON: [&str; 13] = [
    "play_", "model_delete", "rename_hand", "saved_ranges", "library_edit", "structure", "library_mark", "postflop_lock", "postflop_trust", "postflop_play_as_model",
    "postflop_ladder", "postflop_load", "postflop_why",
];

/// The whole program's, and nothing is solved in the call.
const SHARED: [&str; 2] = ["postflop_close", "report_queue"];

/// When an operation is told to stop: before it begins, and when it first says how far it is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Told {
    Never,
    Before,
    OnTheWay,
}

const TOLD: [Told; 2] = [Told::Before, Told::OnTheWay];

fn told_to_stop(op: &str, args: &Value, when: Told) -> Result<theta_api::Output, String> {
    use theta_api::control::{call_with, Control};
    let mut control = Control::default();
    control.cancel.store(when == Told::Before, Ordering::Relaxed);
    let cancel = control.cancel.clone();
    control.progress = Some(Arc::new(move |_| cancel.store(when != Told::Never, Ordering::Relaxed)));
    call_with(op, args, control)
}

fn overwrites(op: &str) -> bool {
    theta_api::operations().iter().any(|o| o.name == op && o.input_schema["properties"].get("overwrite").is_some())
}

/// A step's whole answer, and those it gave when it was told to stop (None: [`GOES_ON`], not asked yet).
struct Stopped {
    step: usize,
    op: String,
    answers: Option<(Value, Vec<(Told, Value)>)>,
}

/// What a run of a case does beside the steps.
enum Also<'a> {
    Nothing,
    /// Each step is told to stop too.
    Stop(&'a mut Vec<Stopped>),
    /// This step is told to stop, and the run ends with its answer.
    StopAt(usize, Told, &'a mut Option<Value>),
}

fn run_case(name: &str, case: &Value) -> (Value, shape::Answers) {
    run_case_as(name, case, Also::Nothing)
}

fn run_case_as(name: &str, case: &Value, mut also: Also) -> (Value, shape::Answers) {
    let guard = TempDir::new(&format!("golden-api-{name}"));
    let tmp = theta_runtime::tempdir::canonical(&guard).unwrap();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut paths = vec![
        (tmp.display().to_string(), "{TMP}".to_string()),
        (root().join("tests/golden").display().to_string(), "{GOLD}".to_string()),
        (root().join("tests/data").display().to_string(), "{DATA}".to_string()),
        (fixtures().display().to_string(), "{FIX}".to_string()),
        (env_dir().display().to_string(), "{ENV}".to_string()),
        // windows: the folder itself, masked in the answers
        (std::env::temp_dir().display().to_string().trim_end_matches('/').to_string(), "{SYSTMP}".to_string()),
    ];
    if home.len() > 1 {
        paths.push((home, "{HOME}".to_string()));
    }
    let scrub_clock = case.get("scrub_clock").and_then(Value::as_bool).unwrap_or(false);
    let mut ctx = Ctx { tmp: tmp.clone(), kept: BTreeMap::new(), paths, scrub_clock };
    let mut mask = strings(case.get("mask"));
    let text_mask = strings(case.get("text_mask"));
    let mut out = vec![];
    let mut shapes = shape::Answers::new();
    let mut background: BTreeMap<String, std::thread::JoinHandle<Result<theta_api::Output, String>>> = BTreeMap::new();
    for (i, step) in case["steps"].as_array().expect("steps").iter().enumerate() {
        let op = step["op"].as_str().expect("op");
        let mut args = ctx.subst(step.get("args").unwrap_or(&json!({})));
        // Setup steps of the runner itself, not operations: "$copy" {from, to} copies a file
        // (operations that change a file work on a copy, never on a fixture), "$write" {path, text},
        // "$sqlite" {db, sql}: a database made by the sqlite3 program from SQL text.
        let a = |k: &str| args[k].as_str().unwrap_or_else(|| panic!("{name} step {i}: {op} needs {k}")).to_string();
        match op {
            "$copy" => {
                std::fs::copy(a("from"), a("to")).unwrap_or_else(|e| panic!("{name}: $copy: {e}"));
                continue;
            }
            "$write" => {
                std::fs::write(a("path"), a("text")).unwrap();
                continue;
            }
            "$sqlite" => {
                use std::io::Write;
                let mut child = std::process::Command::new("sqlite3")
                    .arg(a("db"))
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                    .expect("the sqlite3 program");
                child.stdin.take().unwrap().write_all(a("sql").as_bytes()).unwrap();
                assert!(child.wait().unwrap().success(), "{name}: sqlite3 failed");
                continue;
            }
            _ => {}
        }
        let mut step_mask = mask.clone();
        step_mask.extend(strings(step.get("mask")));
        if let Some(name) = step.get("background").and_then(Value::as_str) {
            let (op, args) = (op.to_string(), args.clone());
            background.insert(name.to_string(), std::thread::spawn(move || theta_api::call(&op, &args)));
            continue;
        }
        let until = step.get("until");
        // An answer as it is compared; None: refused, or it says that it was stopped.
        let plain = |r: &Result<theta_api::Output, String>| r.as_ref().ok().filter(|o| o.json["cancelled"] != true).map(|o| normalise(&o.json, &ctx, &step_mask, ""));
        if !matches!(also, Also::Nothing) && overwrites(op) && step["error"] != true {
            args["overwrite"] = json!(true);
        }
        let mut stopped = None;
        match &mut also {
            Also::StopAt(at, when, answer) if *at == i => {
                **answer = plain(&told_to_stop(op, &args, *when));
                return (json!(out), shapes);
            }
            Also::Stop(_) if until.is_none() && step.get("join").is_none() && step["error"] != true && !SHARED.contains(&op) => {
                let now = !GOES_ON.iter().any(|o| op.starts_with(o));
                stopped = Some(now.then(|| TOLD.into_iter().filter_map(|when| Some((when, plain(&told_to_stop(op, &args, when))?))).collect()));
            }
            _ => {}
        }
        let start = Instant::now();
        let joined = step.get("join").and_then(Value::as_str).map(|j| background.remove(j).expect("join: no such background step").join().unwrap());
        let res = if let Some(r) = joined { r } else { loop {
            let r = theta_api::call(op, &args);
            let Some(u) = until else { break r };
            let p = u["pointer"].as_str().unwrap();
            if let Ok(o) = &r {
                if o.json.pointer(p) == Some(&u["equals"]) {
                    break r;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(120), "{name} step {i}: {op} never reached {u}");
            std::thread::sleep(Duration::from_millis(50));
        } };
        if start.elapsed() > Duration::from_secs(2) {
            eprintln!("  slow step: {name} step {i} ({op}) {:.1} s", start.elapsed().as_secs_f64());
        }
        if let (Also::Stop(all), Some(whole), Some(answers)) = (&mut also, plain(&res), stopped) {
            all.push(Stopped { step: i, op: op.into(), answers: answers.map(|a| (whole, a)) });
        }
        let quiet = step.get("quiet").and_then(Value::as_bool).unwrap_or(false);
        let want_error = step.get("error").and_then(Value::as_bool).unwrap_or(false);
        match res {
            Ok(o) => {
                assert!(!want_error, "{name} step {i}: {op} should have failed");
                shape::add(&mut shapes, op, &o.json);
                for knows in [true, false] {
                    let mut elsewhere = o.json.clone();
                    on_a_machine_that(knows, None, &mut elsewhere);
                    shape::add(&mut shapes, op, &elsewhere);
                }
                if let Some(keep) = step.get("keep").and_then(Value::as_object) {
                    for (k, p) in keep {
                        let v = o.json.pointer(p.as_str().unwrap()).unwrap_or_else(|| panic!("{name} step {i}: no {p}")).clone();
                        // Kept per-run values (session ids) are not part of the comparison.
                        if let Value::String(s) = &v {
                            if step.get("keep_mask").and_then(Value::as_bool).unwrap_or(false) && s.len() > 3 {
                                ctx.paths.push((s.clone(), format!("{{{k}}}")));
                            }
                        }
                        ctx.kept.insert(k.clone(), v);
                    }
                }
                if quiet {
                    continue;
                }
                let tm: Vec<String> = text_mask.iter().cloned().chain(strings(step.get("text_mask"))).collect();
                if let Some(only) = step.get("only") {
                    // Only these parts (the rest depends on timing, e.g. how many hands a stopped sampling took).
                    let parts: Map<String, Value> = strings(Some(only))
                        .iter()
                        .map(|p| (p.clone(), normalise(o.json.pointer(p).unwrap_or(&Value::Null), &ctx, &step_mask, p)))
                        .collect();
                    out.push(json!({"op": op, "only": parts}));
                    continue;
                }
                out.push(json!({
                    "op": op,
                    "json": normalise(&o.json, &ctx, &step_mask, ""),
                    "text": normalise_text(&o.text, &ctx, &tm, &step_mask),
                }));
            }
            Err(e) => {
                assert!(want_error, "{name} step {i}: {op} failed: {e}");
                if !quiet {
                    out.push(json!({"op": op, "error": normalise(&json!(e), &ctx, &step_mask, "")}));
                }
            }
        }
        mask.extend(strings(step.get("mask_after")));
    }
    (json!({"case": name, "about": case.get("about").cloned().unwrap_or(Value::Null), "steps": out}), shapes)
}

/// Something an answer tells of the machine or the build: one has it and another does not (a cloud ARM has no name for its processor, a computer without
/// a graphics card no adapter).
struct MachineFact {
    /// The object it is in, where its name alone says too little.
    inside: Option<&'static str>,
    name: &'static str,
    /// An example of it, and what stands there without it.
    known: Value,
    unknown: Value,
}

fn machine_facts() -> Vec<MachineFact> {
    let fact = |inside, name, known, unknown| MachineFact { inside, name, known, unknown };
    let or_null = |name, known| fact(None, name, known, Value::Null);
    let card = |driver: Value| json!([{"vendor": "", "name": "", "driver": driver}]);
    vec![
        or_null("cpu", json!("")),
        or_null("performance_cores", json!(0)),
        or_null("gpus", json!([""])),
        or_null("gpu_kernel", json!("")),
        or_null("not_on_the_gpu", json!("")),
        or_null("gpu_adapter", json!("")),
        or_null("adapter", json!("")),
        or_null("software", json!(false)),
        or_null("why_unused", json!("")),
        or_null("commit", json!("")),
        fact(Some("gpu"), "name", json!(""), Value::Null),
        fact(Some("gpu"), "memory_bytes", json!(0), Value::Null),
        fact(None, "features", json!([""]), json!([])),
        fact(None, "hardware", card(json!("")), card(Value::Null)),
    ]
}

/// The same answer on a machine that has all of its [`machine_facts`], or none: the shapes hold wherever they were recorded. `inside`: the name of
/// `answer` in the object around it. (A field of that name with something else in it, `cpu` as a number of flops, is left alone.)
fn on_a_machine_that(knows: bool, inside: Option<&str>, answer: &mut Value) {
    match answer {
        Value::Array(items) => items.iter_mut().for_each(|v| on_a_machine_that(knows, None, v)),
        Value::Object(fields) => {
            for fact in machine_facts().into_iter().filter(|f| f.inside.is_none() || f.inside == inside) {
                let same_kind = |v: &Value| v.is_null() || std::mem::discriminant(v) == std::mem::discriminant(&fact.known);
                if let Some(v) = fields.get_mut(fact.name).filter(|v| same_kind(v)) {
                    *v = if knows { fact.known } else { fact.unknown };
                }
            }
            fields.iter_mut().for_each(|(name, v)| on_a_machine_that(knows, Some(name), v));
        }
        _ => {}
    }
}

/// What of a case's answers the recorded shapes do not have. (Fields that are missing now are among the differences of the answers.)
fn new_shapes(name: &str, got: &shape::Answers) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(shape_file(name)) else { return vec!["no recorded shapes (record with GOLDEN_UPDATE=1)".into()] };
    let known = shape::from_json(&serde_json::from_str(&text).unwrap());
    let is_new = |op: &str, s: &shape::Shape| !known.get(op).is_some_and(|k| s.is_in(k));
    got.iter().filter(|(op, s)| is_new(op, s)).map(|(op, s)| format!("{op}: a field or a kind that is new: {}", s.to_json())).collect()
}

fn shape_file(name: &str) -> PathBuf {
    golden_dir().join("shapes").join(format!("{name}.json"))
}

/// What a solve notes in `run.device_note` when this build has a GPU path and finds no device for it. The goldens are
/// recorded without a GPU path, where there is nothing to note (null). None: the build has no GPU path, or has a device.
fn no_device_note() -> Option<String> {
    let built = GPU_PATH;
    if built { theta_study::spots::gpu_unready_reason().map(|why| format!("auto chose the CPU: {why}")) } else { None }
}

/// The `run` blocks a preflop answer has only in a build with a preflop GPU kernel, where `auto` says why it chose the CPU.
/// Without a kernel, as the goldens were recorded, there is nothing to say and no block. Each is the whole block: the CPU
/// and one of the notes the cases bring up, word for word (a kernel that says it otherwise, or says something else, fails).
fn preflop_cpu_runs() -> Vec<Value> {
    let metal = cfg!(all(feature = "gpu", target_os = "macos"));
    let mut whys = vec![];
    if metal {
        // The enumerated engine's kernel (`nash_gpu`): no Metal device. (Not its note on bunching: no case brings it up since
        // bunching alone is no refusal, so a refusal that comes back shows here.)
        whys.extend(theta_preflop::nash_gpu::ready().err());
    }
    if metal || cfg!(feature = "gpu-cubecl") {
        // The Monte Carlo engine's (`mc_gpu`): a run repeated from a saved generator, a hand with realization (the leaf
        // net), a saved flop calculation. Whether there is a device is not asked before one of these.
        whys.extend(MC_ON_CPU.map(String::from));
    }
    whys.iter().map(|why| json!({"device": "cpu", "device_note": format!("auto chose the CPU: {why}")})).collect()
}

/// Whether a build with a GPU path says this where `auto` keeps the CPU because nothing was measured (THETA_TUNE=off, as
/// here): word for word, with the class it names and what measures that class.
fn unmeasured_note(note: &Value) -> bool {
    use theta_runtime::{device::Class, tuning_plan};
    let key = note.as_str().and_then(|n| n.strip_suffix(" is not measured on this machine)")?.rsplit_once(" (")).map(|(_, key)| key);
    key.and_then(Class::parse).is_some_and(|c| {
        tuning_plan::known(&c)
            && *note == format!("auto chose the CPU: the measurements are switched off; {} ({} is not measured on this machine)", tuning_plan::how(&c), c.key())
    })
}

/// What the Monte Carlo engine's GPU kernel says of the cases' hands that it does not run.
const MC_ON_CPU: [&str; 3] = [
    "rng_state is a state of the CPU's generator, to repeat a run of the CPU",
    "this hand is outside the kernel: equity realization at the flop",
    "this hand is outside the kernel: a calculation that starts after the flop (ranges and a given board)",
];

/// What this build says about its GPU that a build without one does not.
#[derive(Default)]
struct GpuNotes {
    /// [`no_device_note`]: in a `run.device_note` recorded as null.
    no_device: Option<String>,
    /// [`preflop_cpu_runs`]: a `run` where none was recorded.
    preflop_runs: Vec<Value>,
    /// The build has a GPU path: [`unmeasured_note`] in a `run.device_note` recorded as null, as the `device_note` of a
    /// report's flop, and in a preflop answer's `run` (its `fgs` too) where none was recorded.
    unmeasured: bool,
}

impl GpuNotes {
    /// The whole `run` of a preflop answer: the CPU with one of the notes, FGS's device beside it or alone.
    fn preflop_run(&self, run: &Value) -> bool {
        let unmeasured = |v: &Value| self.unmeasured && unmeasured_note(&v["device_note"]) && *v == json!({"device": "cpu", "device_note": v["device_note"]});
        let mut own = run.clone();
        match own.as_object_mut().and_then(|o| o.remove("fgs")) {
            Some(fgs) => unmeasured(&fgs) && (own == json!({"device": "cpu"}) || self.preflop_runs.contains(&own) || unmeasured(&own)),
            None => self.preflop_runs.contains(run) || unmeasured(run),
        }
    }

    /// Whether `p` is `/…/flops/N`, a flop of a report.
    fn a_flop(p: &str) -> bool {
        let mut parts = p.rsplit('/');
        parts.next().is_some_and(|n| n.parse::<usize>().is_ok()) && parts.next() == Some("flops")
    }
}

/// Every place where two values differ, as a JSON pointer, with both sides. The build's own `notes`, whole and in
/// their places, are no difference; any other note, device or value is.
fn diffs(a: &Value, b: &Value, p: &str, notes: &GpuNotes, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(v)) => diffs(u, v, &format!("{p}/{k}"), notes, out),
                    (Some(u), None) if k == "run" && notes.preflop_run(u) => {}
                    (Some(u), None) if k == "device_note" && notes.unmeasured && GpuNotes::a_flop(p) && unmeasured_note(u) => {}
                    // What a run on this build's kernel needs (masked, as all that the machine's GPU decides).
                    (Some(u), None) if k == "gpu" && p.ends_with("/estimate") && notes.unmeasured && *u == "<masked>" => {}
                    (u, v) => out.push(format!("{p}/{k}: got {u:?}, want {v:?}")),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                diffs(u, v, &format!("{p}/{i}"), notes, out);
            }
            if x.len() != y.len() {
                out.push(format!("{p}: got {} items, want {}", x.len(), y.len()));
            }
        }
        (Value::String(note), Value::Null) if p.ends_with("/run/device_note") && (notes.no_device.as_ref() == Some(note) || notes.unmeasured && unmeasured_note(a)) => {}
        _ if a == b => {}
        _ => {
            let s = |v: &Value| v.to_string().chars().take(300).collect::<String>();
            out.push(format!("{p}: got {}, want {}", s(a), s(b)));
        }
    }
}

/// [`diffs`] of two whole values.
fn all_diffs(a: &Value, b: &Value, notes: &GpuNotes) -> Vec<String> {
    let mut out = vec![];
    diffs(a, b, "", notes, &mut out);
    out
}

/// The temporary folder of the settings files (play sessions, models, tuning) of the shard that runs.
static ENV_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

fn env_dir() -> PathBuf {
    ENV_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone().expect("setup_env ran first")
}

fn setup_env() -> TempDir {
    let base = TempDir::new("golden-api-env");
    *ENV_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(base.to_path_buf());
    // The decoded tables (170 MB) where every other test and program has them, built once and mapped, not once a
    // process: a new file is written beside and renamed, so several may start at once (theta-preflop's native::mapped).
    if let Some(tables) = theta_preflop::native::mapped::tables_dir() {
        std::env::set_var("THETA_TABLE_CACHE_DIR", tables);
    }
    std::env::set_var("THETA_THREADS", "4");
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
    // The default memory limit is the memory available now: fixed here, so the answers that
    // report it (estimates, multiway's memory_limit_mb) are the same on every run and machine.
    std::env::set_var("THETA_MEMORY_MB", "4096");
    std::env::set_var("THETA_MEMORY_OVERHEAD", "none");
    std::env::set_var("THETA_REPORT_QUEUE", "off");
    std::env::set_var("THETA_PLAY_DIR", base.join("play"));
    std::env::set_var("THETA_MODELS_DIR", base.join("models"));
    std::env::set_var("THETA_TUNING_FILE", base.join("tuning.json"));
    std::env::set_var("THETA_CACHE_DIR", base.join("cache"));
    for k in ["THETA_COMPAT", "THETA_FGS", "THETA_ICM", "THETA_ENDS", "RAYON_NUM_THREADS", "THETA_LIVE_MC_SEED"] {
        std::env::remove_var(k);
    }
    base
}

/// The cases in name order.
fn case_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(golden_dir().join("cases"))
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".json").map(str::to_string))
        .collect();
    names.sort();
    names
}

fn read_case(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(golden_dir().join("cases").join(format!("{name}.json"))).unwrap())
        .unwrap_or_else(|e| panic!("case {name}: {e}"))
}

/// The cases run in [`SHARDS`] tests of consecutive cases (in name order, so related cases such as `models_*` or
/// `play_*` stay in one), each a process of its own under nextest: side by side they take a quarter of the time the one
/// test took (the suite's longest, over 6 minutes on a busy Mac). Under `cargo test` (one process) they take turns.
const SHARDS: usize = 4;

/// The cases of shard `k` (0-based): consecutive, the shards' sizes differing by at most one.
fn shard_names(k: usize) -> Vec<String> {
    let names = case_names();
    let (n, per, extra) = (names.len(), names.len() / SHARDS, names.len() % SHARDS);
    let start = k * per + k.min(extra);
    let end = (start + per + usize::from(k < extra)).min(n);
    names[start..end].to_vec()
}

/// One shard at a time in a process (the cases set process-wide variables and registries).
static ONE_SHARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn api_golden(shard: usize) {
    let _alone = ONE_SHARD.lock().unwrap_or_else(|e| e.into_inner());
    // Goes with the shard. (Until 2026-12-26 a static held it, and what a static holds is never dropped: each process left its folder
    // behind, 30 GB of them on one machine.)
    let _env = setup_env();
    let update = std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1");
    let filter = std::env::var("GOLDEN_FILTER").ok();
    let expected_dir = golden_dir().join("expected");
    let notes = GpuNotes { no_device: no_device_note(), preflop_runs: preflop_cpu_runs(), unmeasured: GPU_PATH };
    std::fs::create_dir_all(&expected_dir).unwrap();
    std::fs::create_dir_all(golden_dir().join("shapes")).unwrap();
    let mut bad = vec![];
    let mut times = vec![];
    for name in &shard_names(shard) {
        if filter.as_ref().is_some_and(|f| !name.contains(f.as_str())) {
            continue;
        }
        let case = read_case(name);
        let t = Instant::now();
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_case(name, &case)));
        let Ok((got, shapes)) = ran else {
            bad.push(format!("{name}: the case did not run (see the panic above)"));
            continue;
        };
        times.push((t.elapsed().as_secs_f64(), name.clone()));
        let path = expected_dir.join(format!("{name}.json"));
        let text = serde_json::to_string_pretty(&got).unwrap() + "\n";
        if update {
            std::fs::write(&path, &text).unwrap();
            std::fs::write(shape_file(name), serde_json::to_string_pretty(&shape::to_json(&shapes)).unwrap() + "\n").unwrap();
            continue;
        }
        // (A build with a GPU path notes more about the device: `notes` lets that through in the answers.)
        if !GPU_PATH {
            bad.extend(new_shapes(name, &shapes).into_iter().map(|s| format!("{name}: {s}")));
        }
        match std::fs::read_to_string(&path) {
            Err(_) => bad.push(format!("{name}: no expected output (record with GOLDEN_UPDATE=1)")),
            Ok(want) => {
                let want: Value = remask(&serde_json::from_str(&want).unwrap());
                let all = all_diffs(&got, &want, &notes);
                if !all.is_empty() {
                    // windows: the output of a case that failed, kept for a person to read
                    let dump = std::env::temp_dir().join(format!("theta_golden_api_{name}.got.json"));
                    let _ = std::fs::write(&dump, &text);
                    bad.push(format!("{name}: {} differences\n    {}\n    (whole output: {})", all.len(), all.join("\n    "), dump.display()));
                }
            }
        }
    }
    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    let total: f64 = times.iter().map(|t| t.0).sum();
    eprintln!("api golden, shard {shard}: {} cases in {total:.1} s; slowest:", times.len());
    for (s, n) in times.iter().take(8) {
        eprintln!("  {s:7.2} s  {n}");
    }
    assert!(bad.is_empty(), "{} golden case(s) differ:\n{}", bad.len(), bad.join("\n"));
}

/// Only the whole note, only at `run.device_note`, only against null, only where the build finds no device.
#[test]
fn only_the_note_of_a_missing_device_is_let_through() {
    let none = || GpuNotes { no_device: Some("auto chose the CPU: no adapter".into()), ..GpuNotes::default() };
    let run = |note: Value, ev: f64| json!({"json": {"run": {"device_note": note}, "ev": ev}});
    let diff = |got: Value, want: Value, notes: GpuNotes| !all_diffs(&got, &want, &notes).is_empty();
    let note = || json!("auto chose the CPU: no adapter");
    assert!(!diff(run(note(), 1.5), run(Value::Null, 1.5), none()));
    assert!(diff(run(note(), 1.5), run(Value::Null, 1.5), GpuNotes::default()), "a build without a GPU path, or with a device");
    assert!(diff(run(note(), 1.6), run(Value::Null, 1.5), none()), "a number beside it");
    assert!(diff(run(json!("auto chose the CPU: no adapter, and more"), 1.5), run(Value::Null, 1.5), none()), "another note");
    assert!(diff(run(note(), 1.5), run(json!("another note"), 1.5), none()), "a note was recorded");
    assert!(diff(run(Value::Null, 1.5), run(note(), 1.5), none()), "the recorded note is gone");
    assert!(diff(json!({"note": note()}), json!({"note": null}), none()), "another key");
}

/// Only the whole `run` block of a preflop solve that `auto` kept on the CPU, only where none was recorded, only in a build
/// with that kernel.
#[test]
fn only_a_preflop_run_on_the_cpu_is_let_through() {
    let run = || json!({"device": "cpu", "device_note": "auto chose the CPU: bunching"});
    let notes = || GpuNotes { preflop_runs: vec![run()], ..GpuNotes::default() };
    let got = |run: Value| json!({"json": {"run": run, "ev": 1.5}});
    let want = json!({"json": {"ev": 1.5}});
    let diff = |got: Value, want: &Value, notes: GpuNotes| !all_diffs(&got, want, &notes).is_empty();
    assert!(!diff(got(run()), &want, notes()));
    assert!(diff(got(run()), &want, GpuNotes::default()), "a build without the kernel");
    assert!(diff(got(run()), &json!({"json": {"ev": 1.6}}), notes()), "a number beside it");
    assert!(diff(got(json!({"device": "gpu", "device_note": "auto chose the CPU: bunching"})), &want, notes()), "another device");
    assert!(diff(got(json!({"device": "cpu", "device_note": "auto chose the CPU: bunchin"})), &want, notes()), "another note");
    assert!(diff(got(json!({"device": "cpu"})), &want, notes()), "no note");
    let mut more = run();
    more["gpu_failure"] = json!("x");
    assert!(diff(got(more), &want, notes()), "a field more");
    assert!(diff(want.clone(), &got(run()), notes()), "a recorded run is gone");
    assert!(diff(got(run()), &got(json!({"device": "cpu", "device_note": null})), notes()), "a run was recorded");
    assert!(diff(json!({"ran": run()}), &json!({}), notes()), "another key");
}

/// The note of a class that was not measured: whole, of a real class with what measures it, on the CPU, in its places, only in
/// a build with a GPU path.
#[test]
fn only_the_whole_note_of_an_unmeasured_class_is_let_through() {
    let note = |what: &str, key: &str| json!(format!("auto chose the CPU: the measurements are switched off; {what} ({key} is not measured on this machine)"));
    let river = || note("`theta tune --quick` measures it", "solve/2/river/small/chipev/none/f32");
    let fgs = || note("`theta tune` does not measure it", "preflop.fgs/4/preflop/small/icm/none/f32+depth=1");
    let gpu = || GpuNotes { unmeasured: true, ..GpuNotes::default() };
    let diff = |got: Value, want: Value, notes: GpuNotes| all_diffs(&got, &want, &notes).len();
    // A solve's note, recorded as null.
    let run = |note: Value| json!({"run": {"device": "cpu", "device_note": note}});
    assert_eq!(diff(run(river()), run(Value::Null), gpu()), 0);
    assert_eq!(diff(run(river()), run(Value::Null), GpuNotes::default()), 1, "a build without a GPU path");
    assert_eq!(diff(run(river()), run(json!("another")), gpu()), 1, "a note was recorded");
    assert_eq!(diff(run(note("`theta tune` measures it", "solve/2/river/small/chipev/none/f32")), run(Value::Null), gpu()), 1, "another command");
    assert_eq!(diff(run(note("`theta tune --quick` measures it", "solve/2/river/tiny/chipev/none/f32")), run(Value::Null), gpu()), 1, "no such class");
    let more = json!(format!("{} and more", river().as_str().unwrap()));
    assert_eq!(diff(run(more), run(Value::Null), gpu()), 1, "more than the note");
    let on_gpu = json!({"run": {"device": "gpu", "device_note": river()}});
    assert_eq!(diff(on_gpu, run(Value::Null), gpu()), 1, "another device");
    // A report's flop, where no note was recorded.
    let flop = |key: &str| json!({"flops": [{"ev": 1.5, key: river()}]});
    assert_eq!(diff(flop("device_note"), json!({"flops": [{"ev": 1.5}]}), gpu()), 0);
    assert_eq!(diff(flop("note"), json!({"flops": [{"ev": 1.5}]}), gpu()), 1, "another key");
    assert_eq!(diff(json!({"device_note": river()}), json!({}), gpu()), 1, "another place");
    // A preflop answer's `run`, where none was recorded.
    let cpu = |note: Value| json!({"device": "cpu", "device_note": note});
    let answer = |run: Value| diff(json!({"run": run, "ev": 1.5}), json!({"ev": 1.5}), gpu());
    assert_eq!(answer(cpu(fgs())), 0);
    assert_eq!(answer(json!({"device": "cpu", "fgs": cpu(fgs())})), 0);
    assert_eq!(answer(json!({"device": "cpu"})), 1, "no note");
    assert_eq!(answer(json!({"device": "gpu", "fgs": cpu(fgs())})), 1, "another device");
    assert_eq!(answer(json!({"device": "cpu", "fgs": cpu(json!("another"))})), 1, "another note");
    assert_eq!(answer(json!({"device": "cpu", "device_note": fgs(), "gpu_failure": "x"})), 1, "a field more");
    // What a GPU run needs, beside the estimate of the tree.
    let estimate = |gpu: Value| json!({"estimate": {"nodes": 3, "gpu": gpu}});
    let need = || json!("<masked>");
    let without = || json!({"estimate": {"nodes": 3}});
    assert_eq!(diff(estimate(need()), without(), gpu()), 0);
    assert_eq!(diff(estimate(need()), without(), GpuNotes::default()), 1, "a build without a GPU path");
    assert_eq!(diff(json!({"gpu": need()}), json!({}), gpu()), 1, "another place");
    // Every difference is told, not the first alone.
    assert_eq!(diff(json!({"a": 1, "b": [1, 2], "c": 3}), json!({"a": 2, "b": [1, 3, 4], "d": 3}), gpu()), 5);
}

#[test]
fn api_golden_0() {
    api_golden(0);
}

#[test]
fn api_golden_1() {
    api_golden(1);
}

#[test]
fn api_golden_2() {
    api_golden(2);
}

#[test]
fn api_golden_3() {
    api_golden(3);
}

/// Every case is in exactly one shard.
#[test]
fn the_shards_hold_every_case_once() {
    let all: Vec<String> = (0..SHARDS).flat_map(shard_names).collect();
    assert_eq!(all, case_names());
}

/// Every operation has a golden case: a step of some case calls it (the runner's own `$` steps are not operations).
/// An operation that is told to stop says so, or gives what it gives when nobody stops it: never a part as if it were all. Every operation is asked, in
/// each of its cases.
fn stopped_operations_say_so(shard: usize) {
    let _alone = ONE_SHARD.lock().unwrap_or_else(|e| e.into_inner());
    let _env = setup_env();
    let mut unsaid = Vec::new();
    let filter = std::env::var("GOLDEN_FILTER").unwrap_or_default();
    for name in shard_names(shard).into_iter().filter(|name| name.contains(&filter)) {
        let (case, mut steps) = (read_case(&name), Vec::new());
        run_case_as(&name, &case, Also::Stop(&mut steps));
        for Stopped { step, op, answers } in steps {
            let alone = |when| {
                let mut answer = None;
                theta_api::call("postflop_close", &json!({"handle": "all"})).unwrap();
                run_case_as(&name, &case, Also::StopAt(step, when, &mut answer));
                Some((when, answer?))
            };
            let Some((whole, answers)) = answers.or_else(|| Some((alone(Told::Never)?.1, TOLD.into_iter().filter_map(alone).collect()))) else { continue };
            for (when, answer) in answers {
                let first = all_diffs(&answer, &whole, &GpuNotes::default()).into_iter().next();
                unsaid.extend(first.map(|d| format!("{name} step {step}: {op}, told to stop {when:?}: {d}")));
            }
        }
    }
    assert!(unsaid.is_empty(), "{} answers:\n{}", unsaid.len(), unsaid.join("\n"));
}

#[test]
fn stopped_operations_say_so_0() {
    stopped_operations_say_so(0);
}

#[test]
fn stopped_operations_say_so_1() {
    stopped_operations_say_so(1);
}

#[test]
fn stopped_operations_say_so_2() {
    stopped_operations_say_so(2);
}

#[test]
fn stopped_operations_say_so_3() {
    stopped_operations_say_so(3);
}

#[test]
fn every_operation_has_a_golden_case() {
    let covered: std::collections::BTreeSet<String> = case_names()
        .iter()
        .flat_map(|name| {
            read_case(name)["steps"].as_array().expect("steps").iter().filter_map(|s| s["op"].as_str().map(str::to_string)).collect::<Vec<_>>()
        })
        .filter(|op| !op.starts_with('$'))
        .collect();
    let missing: Vec<&str> = theta_api::operations().iter().map(|o| o.name).filter(|n| !covered.contains(*n)).collect();
    assert!(missing.is_empty(), "operations without a golden case: {missing:?}");
}
