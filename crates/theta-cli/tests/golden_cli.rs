//! CLI golden tests: the `theta` program's help texts and main commands, run as a user runs them,
//! stdout / stderr / exit status normalised and compared with `tests/golden/<case>.txt`. Part of the
//! refactor's safety net (docs/REFACTOR_2026-12.md, phase 0; the API itself is pinned by
//! theta-api's `golden_api`).
//!
//! Run:    cargo test --release -p theta-cli --test golden_cli
//! Record: GOLDEN_UPDATE=1 cargo test --release -p theta-cli --test golden_cli
//!         (only for a deliberate change of a command's output, with the owner's OK; docs/agents.md,
//!         "Golden tests and the refactor safety net").
//!
//! Cases are `tests/golden/cases.json`: [{"name", "args": [..], "stdin"?, "env"?: {..}}]. `{TMP}`
//! in args is a fresh directory per case, `{FIX}` theta's fixtures/. Every subcommand listed by
//! `theta --help` must have a `help_<command>` case (checked).
//!
//! `theta ops --json` is held to `tests/golden/ops/<operation>.json`, a file for each operation, so that two branches that change two operations
//! do not meet. Their order is in `ops_list.txt`.
//!
//! Normalisation: paths become {TMP} / {FIX}; JSON output has timings, memory readings and
//! machine data masked and numbers rounded to 9 significant digits (as theta-api's goldens); text
//! lines that carry a time or a machine reading (listed in MASK_LINES) are masked. Settings:
//! THETA_THREADS=4, THETA_CACHE=off, THETA_TUNE=off, THETA_MEMORY_MB=4096, models / play / tuning
//! in a temporary directory.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Map, Value};

const MASK_KEYS: &[&str] = &[
    "elapsed", "elapsed_s", "elapsed_ms", "check_times", "iterate_ms", "seconds", "secs", "ms", "solve_s", "build_s", "total_s", "save_s", "load_s",
    "time_s", "seconds_per_flop", "est_seconds", "took", "wall", "speed", "rate", "created", "updated", "session",
    "process_memory", "rss", "available_memory", "available_bytes", "free_bytes", "ram_bytes", "fingerprint", "machine",
    "cpu", "cores", "why_cpu", "gpu", "solved_with",
];

/// Text lines that hold a time or this machine's memory / cores.
const MASK_LINES: &[&str] = &["resume with:", " ms", "seconds", "solved in", "took", "process memory", "machine:", "limits now:", "GB free", "of RAM", "postflop.split"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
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

fn masked(k: &str) -> bool {
    MASK_KEYS.contains(&k) || machine_fact(k)
}

fn norm(v: &Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            if x == 0.0 || !x.is_finite() {
                v.clone()
            } else {
                json!(format!("{x:.8e}").parse::<f64>().unwrap())
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, x)| (k.clone(), if masked(k) { json!("<masked>") } else { norm(x) })).collect::<Map<_, _>>())
        }
        _ => v.clone(),
    }
}

/// A recorded case (`$ theta ...`, `exit:`, `--- stdout`, `--- stderr`) with today's masks applied to its JSON
/// stdout / stderr (idempotent: numbers already have 9 digits, masked values stay masked).
fn remask(recorded: &str) -> String {
    let json_part = |body: &str| -> String {
        let t = body.trim();
        if t.starts_with('{') || t.starts_with('[') {
            if let Ok(v) = serde_json::from_str::<Value>(t) {
                return serde_json::to_string_pretty(&norm(&v)).unwrap() + "\n";
            }
        }
        body.to_string()
    };
    let Some((head, rest)) = recorded.split_once("--- stdout\n") else { return recorded.to_string() };
    let Some((stdout, stderr)) = rest.split_once("--- stderr\n") else { return recorded.to_string() };
    format!("{head}--- stdout\n{}--- stderr\n{}", json_part(stdout), json_part(stderr))
}

fn normalise(s: &str, tmp: &str, fix: &str, base: &str, raw: bool) -> String {
    // Windows: paths use `\` (in JSON `\\`); compared with `/`, as recorded (the placeholders' paths too).
    if raw {
        // Help texts and the operation list: fixed text, nothing masked (and their `\` are text, not paths).
        return s.replace(tmp, "{TMP}").replace(fix, "{FIX}").replace(base, "{BASE}");
    }
    let slash = |t: &str| if cfg!(windows) { t.replace("\\\\", "/").replace('\\', "/") } else { t.to_string() };
    let s = slash(s).replace(&slash(tmp), "{TMP}").replace(&slash(fix), "{FIX}").replace(&slash(base), "{BASE}");
    let t = s.trim();
    if (t.starts_with('{') || t.starts_with('[')) && !t.is_empty() {
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            return serde_json::to_string_pretty(&norm(&v)).unwrap() + "\n";
        }
    }
    s.lines().map(|l| if MASK_LINES.iter().any(|m| l.contains(m)) { "<masked line>" } else { l }).collect::<Vec<_>>().join("\n") + "\n"
}

fn run(case: &Value, base: &Path) -> String {
    let name = case["name"].as_str().unwrap();
    let tmp = base.join(name);
    std::fs::create_dir_all(&tmp).unwrap();
    let tmp_s = theta_runtime::tempdir::canonical(&tmp).unwrap().display().to_string();
    let base_s = base.display().to_string();
    let raw = name.starts_with("help_") || name.starts_with("ops_");
    let fix = theta_runtime::tempdir::canonical(&root().join("../../fixtures")).unwrap().display().to_string();
    let args: Vec<String> = case["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().replace("{TMP}", &tmp_s).replace("{FIX}", &fix))
        .collect();
    let mut c = Command::new(env!("CARGO_BIN_EXE_theta"));
    c.args(&args)
        .env("THETA_THREADS", "4")
        .env("THETA_CACHE", "off")
        .env("THETA_TUNE", "off")
        .env("THETA_MEMORY_MB", "4096")
        .env("THETA_MEMORY_OVERHEAD", "none")
        .env("THETA_MODELS_DIR", base.join("models"))
        .env("THETA_PLAY_DIR", base.join("play"))
        .env("THETA_TUNING_FILE", base.join("tuning.json"))
        .env("THETA_REPORT_QUEUE", "off")
        .env("COLUMNS", "100");
    for k in ["THETA_FGS", "THETA_ICM", "THETA_ENDS", "RAYON_NUM_THREADS", "THETA_CACHE_DIR"] {
        c.env_remove(k);
    }
    for k in theta_runtime::environment::strangers() {
        c.env_remove(k);
    }
    if let Some(env) = case.get("env").and_then(Value::as_object) {
        for (k, v) in env {
            c.env(k, v.as_str().unwrap().replace("{TMP}", &tmp_s));
        }
    }
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        if let Some(text) = case.get("stdin").and_then(Value::as_str) {
            stdin.write_all(text.as_bytes()).unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    let shown: Vec<String> = case["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
    format!(
        "$ theta {}\nexit: {}\n--- stdout\n{}--- stderr\n{}",
        shown.join(" "),
        out.status.code().map_or("signal".to_string(), |c| c.to_string()),
        normalise(&String::from_utf8_lossy(&out.stdout), &tmp_s, &fix, &base_s, raw),
        normalise(&String::from_utf8_lossy(&out.stderr), &tmp_s, &fix, &base_s, raw),
    )
}

/// The subcommands `theta --help` lists.
fn subcommands() -> Vec<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_theta")).arg("--help").output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut in_list = false;
    let mut names = vec![];
    for line in text.lines() {
        if line.starts_with("Commands:") {
            in_list = true;
            continue;
        }
        if in_list {
            if !line.starts_with("  ") {
                break;
            }
            let name = line.split_whitespace().next().unwrap().to_string();
            if name != "help" {
                names.push(name);
            }
        }
    }
    names
}

/// What `theta ops --json` says of each operation, as in its file; no operation without a file, no file without an operation.
#[test]
fn every_operation_is_as_recorded() {
    let folder = root().join("tests/golden/ops");
    let base = theta_runtime::tempdir::TempDir::new("golden-cli-ops");
    let said = run(&json!({"name": "ops_json", "args": ["ops", "--json"]}), &base);
    let before = "$ theta ops --json\nexit: 0\n--- stdout\n";
    let line = said.strip_prefix(before).and_then(|rest| rest.strip_suffix("\n--- stderr\n")).unwrap_or_else(|| panic!("{said:.300}"));
    let list: Value = serde_json::from_str(line).unwrap();
    // (So nothing of the output is lost in reading it: its fields stand in the files in their order.)
    assert_eq!(list.to_string(), line, "the list is one line of JSON");
    let now: std::collections::BTreeMap<String, String> = list["operations"].as_array().unwrap().iter()
        .map(|operation| (format!("{}.json", operation["name"].as_str().unwrap()), serde_json::to_string_pretty(operation).unwrap() + "\n"))
        .collect();
    if theta_runtime::recordings::updating() {
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        now.iter().for_each(|(file, text)| std::fs::write(folder.join(file), text).unwrap());
        return;
    }
    let recorded: std::collections::BTreeMap<String, String> = std::fs::read_dir(&folder).unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&path).unwrap()))
        .collect();
    let differ: Vec<String> = now.keys().chain(recorded.keys().filter(|file| !now.contains_key(*file)))
        .filter_map(|file| {
            let (is, was) = (now.get(file), recorded.get(file));
            let line = is.zip(was).and_then(|(is, was)| is.lines().zip(was.lines()).position(|(a, b)| a != b)).map_or(String::new(), |at| format!(", line {}", at + 1));
            (is != was).then(|| format!("{file}{}", match (is, was) {
                (Some(_), None) => ": not recorded".to_string(),
                (None, _) => ": no such operation".to_string(),
                _ => line,
            }))
        })
        .collect();
    assert!(differ.is_empty(), "tests/golden/ops (GOLDEN_UPDATE=1 writes them anew):\n{}", differ.join("\n"));
}

#[test]
fn cli_golden() {
    let dir = root().join("tests/golden");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(dir.join("cases.json")).unwrap()).unwrap();
    let base = theta_runtime::tempdir::TempDir::new("golden-cli");
    let update = theta_runtime::recordings::updating();
    let filter = std::env::var("GOLDEN_FILTER").ok();
    let mut bad = vec![];
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        if filter.as_ref().is_some_and(|f| !name.contains(f.as_str())) {
            continue;
        }
        let got = run(case, &base);
        let path = dir.join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        // The recorded JSON outputs with today's masks (idempotent): what `machine_fact` masks since 2026-12-18 compares
        // as masked without recording the files again.
        let want = std::fs::read_to_string(&path).unwrap_or_default();
        // Help texts and the operation list are compared raw, as recorded.
        let raw = name.starts_with("help_") || name.starts_with("ops_");
        let want = if raw { want } else { remask(&want) };
        if got != want {
            let line = got.lines().zip(want.lines()).position(|(a, b)| a != b);
            // windows: the output of a case that failed, kept for a person to read
            let dump = std::env::temp_dir().join(format!("theta_golden_cli_{name}.got.txt"));
            let _ = std::fs::write(&dump, &got);
            bad.push(format!("{name}: differs at line {:?} (output in {})", line.map(|l| l + 1), dump.display()));
        }
    }
    let names: Vec<&str> = cases.iter().map(|c| c["name"].as_str().unwrap()).collect();
    let missing: Vec<String> = subcommands().into_iter().filter(|c| !names.contains(&format!("help_{c}").as_str())).collect();
    assert!(missing.is_empty(), "commands without a help_<command> golden case: {missing:?}");
    assert!(bad.is_empty(), "{} CLI golden case(s) differ:\n{}", bad.len(), bad.join("\n"));
}
