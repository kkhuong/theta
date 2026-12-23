//! Solver-quality regression suite (results/quality_suite_2026-12-22, docs/USAGE.md "Quality suite"). About fifty fixed
//! spots (`spots.json` beside this file: 2 players to the flop in single-raised and 3-bet pots, 100bb and 40bb, turns,
//! rivers, 3 players to the flop, ICM with real payout ladders, nodelocked spots, preflop), each solved to its target
//! through the API (`theta_api::call`, the operations users and agents run), in a fresh process per spot. Each records
//! exploitability (% of the pot; the largest player's gain for 3 players and preflop), iterations, solve time, peak
//! memory and strategy fingerprints (game values and the first decision's frequencies).
//!
//!   cargo run --release -p theta-api --example quality_suite -- list
//!   cargo run --release -p theta-api --example quality_suite -- run OUT_DIR [--only a,b] [--group g] [--reps N]
//!   cargo run --release -p theta-api --example quality_suite -- compare BASELINE.json NEW_DIR [--cross-platform]
//!   cargo run --release -p theta-api --example quality_suite -- baseline NEW_DIR BASELINE.json
//!
//! `run` writes OUT_DIR/results.jsonl (one line per spot and repeat), OUT_DIR/summary.json (medians per spot) and
//! OUT_DIR/summary.md. Timings count only when the run holds the benchmark lock on a quiet machine
//! (`scripts/bench.sh lock --quiet -- ...`: BENCH_LOCK_OWNER set, BENCH_NOISY unset); otherwise every row is marked
//! `timing: noisy` and `compare` reports times without judging them.
//!
//! `compare` flags, per spot (exit 1 when anything is flagged):
//!   ACCURACY     exploitability above the baseline's by more than the noise (relative 2 %, plus 0.002 % of the pot;
//!                cross-platform (--cross-platform, or a baseline from another processor): only above the spot's own
//!                target as well, by more than 10 %)
//!   CONVERGENCE  more iterations than the baseline's plus one check interval (10 %, at least 20)
//!   ANSWER       a fingerprint number moved by more than 0.005 absolute plus 0.2 % relative
//!   Cross-platform, CONVERGENCE and ANSWER are reported as notes, not flagged (another processor stops at other
//!   checkpoints); commit a baseline from the same processor for the strict checks.
//!   SPEED        median solve time above the baseline's by more than its noise band (both quiet only): the band is
//!                three times the baseline repeats' spread (max - min over median), at least 5 %
//!   MEMORY       peak memory 5 % + 32 MB above the baseline (same platform only)
//!   FAILED / MISSING  a spot that errored, or is on one side only
//! Settings are fixed so answers do not depend on the machine: THETA_THREADS=4, THETA_CACHE=off, THETA_TUNE=off,
//! THETA_MEMORY_MB=6144, temporary model / play / tuning folders.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde_json::{json, Map, Value};

fn spots_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/quality_suite/spots.json")
}

fn load_spots() -> Vec<Value> {
    let text = std::fs::read_to_string(spots_file()).expect("spots.json");
    let v: Value = serde_json::from_str(&text).expect("spots.json is JSON");
    v["spots"]
        .as_array()
        .expect("spots.json: {\"spots\": [...]}")
        .clone()
}

/// Values at a JSON pointer where a `*` part stands for every element of an array (or value of an object).
fn select<'a>(v: &'a Value, pointer: &str, out: &mut Vec<&'a Value>) {
    let parts: Vec<&str> = pointer.split('/').skip(1).collect();
    fn go<'a>(v: &'a Value, parts: &[&str], out: &mut Vec<&'a Value>) {
        let Some((first, rest)) = parts.split_first() else {
            out.push(v);
            return;
        };
        match (*first, v) {
            ("*", Value::Array(a)) => a.iter().for_each(|x| go(x, rest, out)),
            ("*", Value::Object(o)) => o.values().for_each(|x| go(x, rest, out)),
            (k, Value::Array(a)) => {
                if let Some(x) = k.parse::<usize>().ok().and_then(|i| a.get(i)) {
                    go(x, rest, out)
                }
            }
            (k, Value::Object(o)) => {
                if let Some(x) = o.get(k) {
                    go(x, rest, out)
                }
            }
            _ => {}
        }
    }
    go(v, &parts, out);
}

/// Every number under the values a pointer selects, flattened with its path.
fn numbers(v: &Value, pointer: &str) -> Vec<(String, f64)> {
    fn flat(v: &Value, path: String, out: &mut Vec<(String, f64)>) {
        match v {
            Value::Number(n) => out.push((path, n.as_f64().unwrap_or(f64::NAN))),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .for_each(|(i, x)| flat(x, format!("{path}/{i}"), out)),
            Value::Object(o) => o
                .iter()
                .for_each(|(k, x)| flat(x, format!("{path}/{k}"), out)),
            _ => {}
        }
    }
    let mut sel = vec![];
    select(v, pointer, &mut sel);
    let mut out = vec![];
    for (i, x) in sel.iter().enumerate() {
        flat(
            x,
            if sel.len() > 1 {
                format!("{pointer}#{i}")
            } else {
                pointer.to_string()
            },
            &mut out,
        );
    }
    out
}

/// The default metrics of each solving operation: (exploitability pointer, how to reduce it, iterations pointer,
/// fingerprint pointers).
fn defaults(op: &str) -> (&'static str, &'static str, &'static str, Vec<&'static str>) {
    match op {
        "postflop_solve" => (
            "/exploitability_pct",
            "one",
            "/run/iterations",
            vec!["/game_value", "/root/actions/*/frequency"],
        ),
        "postflop_lock" => (
            "/after/exploitability_pct",
            "one",
            "/run/iterations",
            vec!["/after/game_value"],
        ),
        "postflop_resolve" => (
            "/results/exploitability_pct",
            "one",
            "/run/iterations",
            vec!["/results/game_value"],
        ),
        "postflop_solve_multiway" => (
            "/players/*/best_response_gain_pct_pot",
            "max",
            "/iterations",
            vec!["/players/*/ev", "/nodes/0/frequencies"],
        ),
        "nash" => (
            "/exploitability",
            "max",
            "/iterations",
            vec!["/ev", "/nodes/0/actions/*/frequency"],
        ),
        _ => ("/exploitability_pct", "one", "/iterations", vec![]),
    }
}

/// Replaces `{name}` strings with values kept by earlier steps.
fn substitute(v: &Value, kept: &Map<String, Value>) -> Value {
    match v {
        Value::String(s)
            if s.starts_with('{') && s.ends_with('}') && kept.contains_key(&s[1..s.len() - 1]) =>
        {
            kept[&s[1..s.len() - 1]].clone()
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| substitute(x, kept)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), substitute(x, kept)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// One spot in this process: its steps in order, the measured step timed; prints one JSON line.
fn one(name: &str) {
    let spots = load_spots();
    let spot = spots
        .iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("no spot {name}"));
    let steps = spot["steps"].as_array().expect("steps");
    let measure = spot["measure"]
        .as_u64()
        .map(|x| x as usize)
        .unwrap_or(steps.len() - 1);
    let mut kept = Map::new();
    let mut row = json!({"name": name, "group": spot["group"]});
    for (i, step) in steps.iter().enumerate() {
        let op = step["op"].as_str().expect("op");
        let args = substitute(&step["args"], &kept);
        let t0 = Instant::now();
        let r = theta_api::call(op, &args);
        let secs = t0.elapsed().as_secs_f64();
        let out = match r {
            Ok(o) => o.json,
            Err(e) => {
                row["error"] = json!(format!("step {i} ({op}): {e}"));
                println!("{row}");
                return;
            }
        };
        if let Some(keep) = step["keep"].as_object() {
            for (k, p) in keep {
                kept.insert(
                    k.clone(),
                    out.pointer(p.as_str().unwrap_or(""))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
            }
        }
        if i == measure {
            let (ep, reduce, ip, fp) = defaults(op);
            let ep = spot["exploitability"].as_str().unwrap_or(ep);
            let ip = spot["iterations"].as_str().unwrap_or(ip);
            let ex: Vec<f64> = numbers(&out, ep).into_iter().map(|x| x.1).collect();
            let expl = match reduce {
                "max" => ex.iter().copied().fold(f64::NAN, f64::max),
                _ => ex.first().copied().unwrap_or(f64::NAN),
            };
            let fps: Vec<String> = match spot["fingerprint"].as_array() {
                Some(a) => a
                    .iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect(),
                None => fp.iter().map(|s| s.to_string()).collect(),
            };
            let mut fpm = Map::new();
            for p in &fps {
                for (k, x) in numbers(&out, p) {
                    fpm.insert(k, json!(x));
                }
            }
            row["op"] = json!(op);
            row["exploitability"] = json!(expl);
            row["exploitability_unit"] = json!(if op == "nash" {
                "chips (largest player's gain)"
            } else {
                "% of the pot"
            });
            row["target"] = spot["target"].clone();
            row["iterations"] = numbers(&out, ip)
                .first()
                .map(|x| json!(x.1))
                .unwrap_or(Value::Null);
            row["solve_s"] = json!(secs);
            row["fingerprint"] = Value::Object(fpm);
        }
    }
    row["peak_rss_bytes"] = json!(theta_runtime::os::peak_rss_bytes().unwrap_or(0));
    println!("{row}");
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn run(args: &[String]) {
    let out_dir = PathBuf::from(&args[0]);
    std::fs::create_dir_all(&out_dir).unwrap();
    let (mut only, mut group, mut reps): (Option<Vec<String>>, Option<String>, usize) =
        (None, None, 1);
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--only" => only = Some(args[i + 1].split(',').map(String::from).collect()),
            "--group" => group = Some(args[i + 1].clone()),
            "--reps" => reps = args[i + 1].parse().unwrap(),
            o => panic!("unknown option {o}"),
        }
        i += 2;
    }
    let quiet = std::env::var_os("BENCH_LOCK_OWNER").is_some()
        && std::env::var_os("BENCH_NOISY").is_none()
        && std::env::var_os("CI").is_none();
    let timing = if quiet { "quiet" } else { "noisy" };
    let tmp = theta_runtime::tempdir::TempDir::new("quality-suite");
    let exe = std::env::current_exe().unwrap();
    let spots: Vec<Value> = load_spots()
        .into_iter()
        .filter(|s| {
            only.as_ref()
                .is_none_or(|o| o.iter().any(|n| s["name"] == n.as_str()))
        })
        .filter(|s| group.as_ref().is_none_or(|g| s["group"] == g.as_str()))
        .collect();
    let results = out_dir.join("results.jsonl");
    let mut lines = String::new();
    let mut by: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for rep in 0..reps {
        for s in &spots {
            let name = s["name"].as_str().unwrap();
            let t0 = Instant::now();
            let o = Command::new(&exe)
                .args(["one", name])
                .env("THETA_THREADS", "4")
                .env("RAYON_NUM_THREADS", "4")
                .env("THETA_CACHE", "off")
                .env("THETA_TUNE", "off")
                .env("THETA_REPORT_QUEUE", "off")
                .env("THETA_MEMORY_MB", "6144")
                .env("THETA_PLAY_DIR", tmp.path().join("play"))
                .env("THETA_MODELS_DIR", tmp.path().join("models"))
                .env("THETA_TUNING_FILE", tmp.path().join("tuning.json"))
                .output()
                .expect("spawn");
            let wall = t0.elapsed().as_secs_f64();
            let text = String::from_utf8_lossy(&o.stdout);
            let mut row: Value = text.lines().last().and_then(|l| serde_json::from_str(l).ok()).unwrap_or_else(|| {
                json!({"name": name, "group": s["group"], "error": format!("exit {:?}: {}", o.status.code(), String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or(""))})
            });
            row["rep"] = json!(rep);
            row["wall_s"] = json!(wall);
            row["timing"] = json!(timing);
            row["platform"] = json!(platform());
            eprintln!(
                "{name:28} {:>9} expl {:>10} it {:>6} {:7.2}s {}",
                s["group"].as_str().unwrap_or(""),
                row["exploitability"]
                    .as_f64()
                    .map(|x| format!("{x:.4}"))
                    .unwrap_or("-".into()),
                row["iterations"]
                    .as_f64()
                    .map(|x| format!("{x}"))
                    .unwrap_or("-".into()),
                row["solve_s"].as_f64().unwrap_or(f64::NAN),
                row["error"].as_str().unwrap_or("")
            );
            lines.push_str(&format!("{row}\n"));
            std::fs::write(&results, &lines).unwrap();
            by.entry(name.to_string()).or_default().push(row);
        }
    }
    let mut summary = Map::new();
    let mut md = format!(
        "# Quality suite run\n\nplatform {}, timing {timing}, repeats {reps}, threads 4\n\n| spot | group | exploitability | iterations | solve s (median) | spread | peak MB |\n|---|---|---|---|---|---|---|\n",
        platform()
    );
    for (name, rows) in &by {
        let first = &rows[0];
        let mut times: Vec<f64> = rows.iter().filter_map(|r| r["solve_s"].as_f64()).collect();
        let spread = if times.len() > 1 {
            let (lo, hi) = (
                times.iter().copied().fold(f64::MAX, f64::min),
                times.iter().copied().fold(0.0, f64::max),
            );
            (hi - lo) / median(&mut times.clone())
        } else {
            f64::NAN
        };
        let mut mem: Vec<f64> = rows
            .iter()
            .filter_map(|r| r["peak_rss_bytes"].as_f64())
            .collect();
        let med = median(&mut times);
        let mut s = first.clone();
        s["solve_s"] = json!(med);
        s["solve_s_all"] = json!(rows
            .iter()
            .filter_map(|r| r["solve_s"].as_f64())
            .collect::<Vec<_>>());
        s["time_spread"] = if spread.is_finite() {
            json!(spread)
        } else {
            Value::Null
        };
        s["peak_rss_bytes"] = json!(median(&mut mem));
        s.as_object_mut().unwrap().remove("rep");
        s.as_object_mut().unwrap().remove("wall_s");
        md.push_str(&format!(
            "| {name} | {} | {} | {} | {:.2} | {} | {:.0} |\n",
            first["group"].as_str().unwrap_or(""),
            first["exploitability"]
                .as_f64()
                .map(|x| format!("{x:.4}"))
                .unwrap_or_else(|| format!("FAILED: {}", first["error"].as_str().unwrap_or(""))),
            first["iterations"],
            med,
            if spread.is_finite() {
                format!("{:.1} %", spread * 100.0)
            } else {
                "-".into()
            },
            s["peak_rss_bytes"].as_f64().unwrap_or(0.0) / 1e6
        ));
        summary.insert(name.clone(), s);
    }
    let doc = json!({"platform": platform(), "timing": timing, "repeats": reps, "spots": summary});
    std::fs::write(
        out_dir.join("summary.json"),
        serde_json::to_string_pretty(&doc).unwrap(),
    )
    .unwrap();
    std::fs::write(out_dir.join("summary.md"), md).unwrap();
}

/// Problems of `new` against `base` for one spot.
/// Prefix of a verdict that is reported but not flagged.
const NOTE: &str = "note: ";

/// Against a baseline from another processor, iteration counts and answers are reported, not flagged: the solve stops
/// at other checkpoints there, so they differ without a regression. Commit a baseline from the same processor
/// (`quality.yml` with `rebaseline`, or `quality_suite baseline`) for the strict checks.
fn note(cross: bool) -> &'static str {
    if cross {
        NOTE
    } else {
        ""
    }
}

fn judge(
    base: &Value,
    new: &Value,
    cross: bool,
    same_platform: bool,
    both_quiet: bool,
) -> Vec<String> {
    let mut why = vec![];
    if let Some(e) = new["error"].as_str() {
        return vec![format!("FAILED {e}")];
    }
    let (rel, abs) = if cross { (0.10, 0.01) } else { (0.02, 0.002) };
    let (be, ne) = (
        base["exploitability"].as_f64().unwrap_or(f64::NAN),
        new["exploitability"].as_f64().unwrap_or(f64::NAN),
    );
    if !ne.is_finite() {
        why.push(format!("ACCURACY exploitability is {ne}"));
    } else if be.is_finite()
        && ne > be * (1.0 + rel) + abs
        // Another processor stops at other checkpoints: only above the spot's own target is a regression there.
        && !(cross && new["target"].as_f64().is_some_and(|t| ne <= t * (1.0 + rel)))
    {
        why.push(format!(
            "ACCURACY exploitability {ne:.5} > baseline {be:.5}"
        ));
    }
    if let (Some(bi), Some(ni)) = (base["iterations"].as_f64(), new["iterations"].as_f64()) {
        if ni > bi + (bi * 0.1).max(20.0) {
            why.push(format!(
                "{}CONVERGENCE {ni} iterations > baseline {bi}",
                note(cross)
            ));
        }
    }
    let (fa, fr) = if cross { (0.02, 0.01) } else { (0.005, 0.002) };
    let empty = Map::new();
    let bf = base["fingerprint"].as_object().unwrap_or(&empty);
    let nf = new["fingerprint"].as_object().unwrap_or(&empty);
    let mut moved = vec![];
    for (k, b) in bf {
        match (b.as_f64(), nf.get(k).and_then(Value::as_f64)) {
            (Some(b), Some(n)) if (n - b).abs() > fa + fr * b.abs() => {
                moved.push(format!("{k} {b:.5} -> {n:.5}"))
            }
            (Some(_), None) => moved.push(format!("{k} missing")),
            _ => {}
        }
    }
    if !moved.is_empty() {
        why.push(format!(
            "{}ANSWER {} moved: {}",
            note(cross),
            moved.len(),
            moved.into_iter().take(4).collect::<Vec<_>>().join("; ")
        ));
    }
    if both_quiet && same_platform {
        if let (Some(bt), Some(nt)) = (base["solve_s"].as_f64(), new["solve_s"].as_f64()) {
            let band = (3.0 * base["time_spread"].as_f64().unwrap_or(0.0)).max(0.05);
            if nt > bt * (1.0 + band) {
                why.push(format!(
                    "SPEED {nt:.2}s > baseline {bt:.2}s + {:.0} % band",
                    band * 100.0
                ));
            }
        }
    }
    if same_platform {
        if let (Some(bm), Some(nm)) = (
            base["peak_rss_bytes"].as_f64(),
            new["peak_rss_bytes"].as_f64(),
        ) {
            if bm > 0.0 && nm > bm * 1.05 + 32e6 {
                why.push(format!(
                    "MEMORY {:.0} MB > baseline {:.0} MB",
                    nm / 1e6,
                    bm / 1e6
                ));
            }
        }
    }
    why
}

fn compare(args: &[String]) -> i32 {
    let base: Value = serde_json::from_str(&std::fs::read_to_string(&args[0]).expect("baseline"))
        .expect("baseline JSON");
    let new: Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(&args[1]).join("summary.json")).expect("summary.json"),
    )
    .expect("summary JSON");
    let same_platform = base["platform"] == new["platform"];
    let cross = args.iter().any(|a| a == "--cross-platform") || !same_platform;
    let both_quiet = base["timing"] == "quiet" && new["timing"] == "quiet";
    let empty = Map::new();
    let (bs, ns) = (
        base["spots"].as_object().unwrap_or(&empty),
        new["spots"].as_object().unwrap_or(&empty),
    );
    println!(
        "baseline {} ({}), new {} ({}){}{}",
        base["platform"].as_str().unwrap_or("?"),
        base["timing"].as_str().unwrap_or("?"),
        new["platform"].as_str().unwrap_or("?"),
        new["timing"].as_str().unwrap_or("?"),
        if cross {
            "; cross-platform tolerances"
        } else {
            ""
        },
        if both_quiet && same_platform {
            ""
        } else {
            "; times reported, not judged (noisy or another platform)"
        }
    );
    println!("| spot | exploitability base -> new | iterations | solve s base -> new | verdict |\n|---|---|---|---|---|");
    let mut flagged = 0;
    for (name, n) in ns {
        let Some(b) = bs.get(name) else {
            println!("| {name} | | | | NEW (not in the baseline) |");
            continue;
        };
        let why = judge(b, n, cross, same_platform, both_quiet);
        if why.iter().any(|w| !w.starts_with(NOTE)) {
            flagged += 1;
        }
        println!(
            "| {name} | {:.4} -> {:.4} | {} -> {} | {:.2} -> {:.2} | {} |",
            b["exploitability"].as_f64().unwrap_or(f64::NAN),
            n["exploitability"].as_f64().unwrap_or(f64::NAN),
            b["iterations"],
            n["iterations"],
            b["solve_s"].as_f64().unwrap_or(f64::NAN),
            n["solve_s"].as_f64().unwrap_or(f64::NAN),
            if why.is_empty() {
                "ok".to_string()
            } else {
                why.join("; ")
            }
        );
    }
    let missing: Vec<&String> = bs.keys().filter(|k| !ns.contains_key(*k)).collect();
    if !missing.is_empty() && !args.iter().any(|a| a == "--subset") {
        flagged += missing.len();
        println!(
            "MISSING in the new run: {}",
            missing
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    println!("{flagged} spot(s) flagged");
    i32::from(flagged > 0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => {
            for s in load_spots() {
                println!(
                    "{:28} {:10} {}",
                    s["name"].as_str().unwrap_or(""),
                    s["group"].as_str().unwrap_or(""),
                    s["about"].as_str().unwrap_or("")
                );
            }
        }
        Some("one") => one(&args[1]),
        Some("run") => run(&args[1..]),
        Some("compare") => std::process::exit(compare(&args[1..])),
        Some("baseline") => {
            // The summary of a run becomes the baseline file (copied as it is; commit it with the reason).
            std::fs::copy(Path::new(&args[1]).join("summary.json"), &args[2]).expect("copy");
        }
        _ => {
            eprintln!("usage: quality_suite list | run OUT_DIR [--only a,b] [--group g] [--reps N] | compare BASELINE.json NEW_DIR [--cross-platform] [--subset] | baseline RUN_DIR BASELINE.json");
            std::process::exit(2);
        }
    }
}
