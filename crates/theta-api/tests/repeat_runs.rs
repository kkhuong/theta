//! The same request gives the same answer, bit for bit, however often and in whatever state theta runs it: again in
//! the same process, from a cold or a warm solve cache, in a new process, after and beside other requests, after a
//! cancelled or killed run, with damaged cache files, after a save and a load (results/repeat_runs_2026-12-21).
//!
//! The table is [`cases`]: small scripts of operations. `every_operation_is_in_the_table` fails until a new operation
//! is either in a script or in [`NOT_SOLVING`] with its reason. Every scenario runs the scripts in child processes of
//! this test program ([`child`]) with folders of their own, so nothing touches the user's cache, and the processes
//! have users' settings. All spots are synthetic; each says its ante, or has none.
//!
//! Compared: the whole JSON of every step, numbers exactly, but for times, memory readings and what the cache adds.
//! Order-dependent sums: Monte Carlo on several threads is repeatable per thread count (tested here with 3), not
//! across counts; the enumerated and postflop solvers give the same bits on any number (`one_thread_or_many`).

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use theta_runtime::tempdir::TempDir;

/// Operations that solve nothing and keep nothing between calls that could change an answer, with the reason.
const NOT_SOLVING: &[(&str, &str)] = &[
    ("range", "parses text"),
    ("convert", "copies one file format into another"),
    ("load", "reads a saved hand"),
    ("subtree_from", "covered by branch.rs; the Monte Carlo engine of the nash cases"),
    ("import_hands", "parses hand histories"),
    ("structures", "lists files"),
    ("structure", "reads or edits one payout structure"),
    ("saved_ranges", "lists files"),
    ("pio_export", "writes a script"),
    ("line_stats", "samples a saved hand, seeded; soak.rs and linestats.rs"),
    ("line_stats_control", "stops a line_stats"),
    ("json_export", "writes a solved hand as JSON"),
    ("tracker_import", "reads a tracker's export"),
    ("gtow_range", "parses a range"),
    ("hand_config", "reads or writes a settings file"),
    ("rename_hand", "renames a file"),
    ("duplicate_hand", "copies a file"),
    ("add_postflop_data", "edits a saved file"),
    ("change_abstraction", "edits a saved file"),
    ("bubble_export", "writes bubble_factors as text"),
    ("library_edit", "edits a library file"),
    ("sizing_notation", "parses text"),
    ("tree_preview", "builds a tree, solves nothing"),
    ("library_spots", "lists the library; a file is read again when its size or time changes"),
    ("library_spot", "reads one library spot"),
    ("library_mark", "marks a library spot"),
    ("hand_categories", "a table"),
    ("report_queue", "queues postflop_report calls; study_report_queue.rs"),
    ("postflop_report_save", "parked: refused"),
    ("postflop_report_load", "parked: refused"),
    ("file_kind", "reads a file's header"),
    ("fast_pack", "postflop_solve and nash through the cache; fast_pack.rs"),
    ("spot_fingerprint", "the cache key's normal form; cache.rs"),
    ("preflop_memory", "an estimate"),
    ("tune", "measures this machine"),
    ("postflop_ladders", "lists the ladders of a spot"),
    ("play_new", "a game against the bot: random by design; play_api.rs"),
    ("play_act", "as play_new"),
    ("play_state", "as play_new"),
    ("play_review", "as play_new"),
    ("play_end", "as play_new"),
    ("play_structures", "a list"),
    ("model_list", "lists models"),
    ("model_get", "reads a model"),
    ("model_save", "writes a model"),
    ("model_copy", "copies a model"),
    ("model_delete", "deletes a model"),
    ("model_from_vault", "counts hands in a database"),
    ("my_hands", "postflop_solve of an imported hand; my_hands.rs"),
    ("practice_round", "deals a round from a my_hands result; nothing is solved"),
    ("practice_grade", "grades a pick with a my_hands result's EVs; nothing is solved"),
    ("practice_score", "sums practice_grade answers"),
    ("postflop_incentives", "sets or lists a spot's incentives without solving (postflop_resolve solves on)"),
    ("review_hands", "fixed push/fold solves of imported hands; the nash cases' engine"),
    ("hand_histories", "deals from a saved hand, seeded; selfplay.rs"),
    ("badugi_study", "answers from tables this computer has, or from one being trained beside it: what is ready goes by the time; theta-draw's own tests"),
    ("badugi_tables", "what the web and this computer have; no solve"),
    ("badugi_table_get", "fetches a file; no solve"),
    ("badugi_play_new", "a game against the bot, who plays as far as it is trained; theta-play's badugi tests"),
    ("badugi_play_act", "as badugi_play_new"),
    ("badugi_play_draw", "as badugi_play_new"),
    ("badugi_play_next", "as badugi_play_new"),
    ("badugi_play_state", "as badugi_play_new"),
    ("badugi_play_review", "as badugi_play_new"),
];

struct Case {
    name: &'static str,
    steps: Vec<(&'static str, Value)>,
}

fn with(mut a: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn river() -> Value {
    json!({"board": "Kh7d2c5s9h", "pot": 20, "ante": 0, "stack": 40, "threads": 2, "accuracy": 0, "max_iterations": 60, "handle": "h",
        "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
        "bets": {"river": {"bet": "50,100", "raise": "100"}}})
}

fn turn() -> Value {
    json!({"board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 200, "threads": 3, "accuracy": 0, "max_iterations": 40, "handle": "h",
        "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
        "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}})
}

fn three() -> Value {
    json!({"board": "KcQd7h4s2c", "pot": 30, "ante": 0, "iterations": 60, "device": "cpu", "threads": 3, "bets": {"bet": [50, "a"], "raise": []}, "lines": ["x-x"],
        "players": [{"name": "A", "stack": 40, "range": "KK,QQ,AK,65s"}, {"name": "B", "stack": 100, "range": "AA,KK,AK,KQ"},
                    {"name": "C", "stack": 70, "range": "QQ,TT,AQ,KJ"}]})
}

/// Blinds 0.5/1, big-blind ante 1bb posted before the blind, unless a case says otherwise.
fn preflop(extra: Value) -> Value {
    with(json!({"stacks": [15, 12, 8], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first", "iterations": 60}), extra)
}

fn sampled(extra: Value) -> Value {
    with(preflop(json!({"stacks": [20, 20, 20], "engine": "monte_carlo", "iterations": 6000, "seed": 7, "threads": 1, "tree": {"type": "general"}})), extra)
}

const ICM: &str = r#"{"model": "icm", "payouts": [50, 30, 20]}"#;

fn cases() -> Vec<Case> {
    let icm: Value = serde_json::from_str(ICM).unwrap();
    // Per-hand-class EVs for filter_by_edge and ev_graph: 169 classes, a few without a value.
    let class_evs: Vec<Option<f64>> = (0..169).map(|i| (i % 13 != 7).then(|| (i as f64 - 84.0) / 20.0)).collect();
    let case = |name, steps| Case { name, steps };
    let node = |line: &str| ("postflop_node", json!({"handle": "h", "line": line, "hands": true}));
    vec![
        case("push/fold ICM", vec![("nash", preflop(json!({"equity": icm})))]),
        case("push/fold FGS", vec![("nash", preflop(json!({"equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}, "iterations": 20})))]),
        case("tournament ICM", vec![("nash", preflop(json!({"equity": {"model": "mtt_icm", "payouts": [50, 30, 20, 10, 5], "other_stacks": [12, 20, 9, 31, 14, 10], "method": "de"}})))]),
        case("Monte Carlo, 1 thread", vec![("nash", sampled(json!({})))]),
        case("Monte Carlo, 3 threads", vec![("nash", sampled(json!({"threads": 3, "equity": icm})))]),
        case("preflop against a model", vec![("preflop_trust", json!({"hand": {"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
            "equity": {"model": "chip_ev"}, "iterations": 60, "models": {"seats": {"SB": "nit"}, "hero": "BB"}}, "sweep": [1.0, 0.5]}))]),
        case("river", vec![("postflop_solve", river()), node("check"), node("bet 50"), ("postflop_study", json!({"handle": "h", "line": ""})),
            ("postflop_quiz", json!({"handle": "h", "line": "", "seed": 5}))]),
        case("turn", vec![("postflop_solve", turn()), node("check, check, Ac"), ("postflop_resolve", json!({"handle": "h", "accuracy": 0, "max_iterations": 10})), node("")]),
        case("one decision", vec![("postflop_solve", turn()), ("postflop_accuracy_at", json!({"handle": "h", "line": "check, check, Ac"})),
            ("postflop_other_sizes", json!({"handle": "h", "line": "check, check, Ac", "sizes": [30]})), ("postflop_solve_on", json!({"handle": "h", "line": "check, check, Ac"})), node("check, check, Ac")]),
        case("turn, 16 bit", vec![("postflop_solve", with(turn(), json!({"storage": "16bit"}))), node("bet 50, call, 3d")]),
        case("turn, compact", vec![("postflop_solve", with(turn(), json!({"storage": "compact"}))), node("bet 50, call, 3d")]),
        case("turn, sums dropped", vec![("postflop_solve", with(turn(), json!({"low_memory": true}))), node("check")]),
        case("turn, ICM and folded players", vec![
            ("postflop_solve", with(turn(), json!({"max_iterations": 15, "equity": icm, "table": {"stacks": [200, 260], "other_stacks": [150]},
                "bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "marginal", "counting": {"samples": 20000}}}))), node("check")]),
        case("nodelock, exploit, trust, why", vec![
            ("postflop_solve", with(river(), json!({"max_iterations": 200}))),
            ("postflop_why", json!({"handle": "h", "line": "bet 50", "aside": false})),
            ("postflop_lock", json!({"handle": "h", "line": "check", "frequency": {"action": "b20", "frequency": 0.9}, "fit": "scale", "max_iterations": 20})),
            ("postflop_locks", json!({"handle": "h"})),
            ("postflop_exploit", json!({"handle": "h", "line": ""})),
            ("postflop_trust", json!({"handle": "h", "sweep": [1, 0.5], "accuracy": 0, "max_iterations": 40})),
            ("postflop_trust", json!({"handle": "h", "trust": null})), node("check")]),
        case("ladder", vec![("postflop_solve", with(river(), json!({"max_iterations": 200}))),
            ("postflop_ladder", json!({"handle": "h", "line": "check, bet 50", "leak": "overfold", "steps": [5, 20], "max_iterations": 40}))]),
        // One handle, one spot after another with other settings: nothing of the first may stay.
        case("a handle used again", vec![
            ("postflop_solve", river()),
            ("postflop_play_as_model", json!({"handle": "h", "model": "station", "player": "ip", "max_iterations": 20})),
            ("postflop_solve", with(river(), json!({"stack": 60}))), node("check"),
            ("postflop_locks", json!({"handle": "h"})),
            ("postflop_solve", turn()), node("check")]),
        case("three players", vec![("postflop_solve_multiway", three())]),
        case("three players, saved and continued", vec![
            ("postflop_solve_multiway", with(three(), json!({"iterations": 30, "save": "{TMP}/three.theta"}))),
            ("postflop_load_multiway", json!({"file": "{TMP}/three.theta", "device": "cpu", "iterations": 30, "lines": ["x-x"]}))]),
        case("reports", vec![
            ("postflop_report", json!({"spot": report_spot(), "flops": ["Kh7d2c", "As8s3d"]})),
            ("postflop_best_size", json!({"spot": report_spot(), "sizes": [33, 75], "flops": ["Kh7d2c"]}))]),
        case("auto sizing", vec![
            ("postflop_auto_sizing", json!({"spot": with(river(), json!({"max_iterations": 30})), "bets": "33,75,a", "raises": "55,a", "rounds": 1, "handle": "h"})),
            node("")]),
        case("patterns", vec![
            ("postflop_patterns", json!({"spot": report_spot(), "flops": ["Kh7d2c", "As8s3d"]})),
            ("postflop_patterns", json!({"spot": report_spot(), "flops": ["Kh7d2c", "As8s3d"], "level": "turn", "flop_class": "K-high", "line": "check, check"}))]),
        case("turn cards", vec![
            ("postflop_solve", json!({"board": "9h8h4c", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,99,AhKh,QhJh,T7s", "ip_range": "AA,QQ,TT,AK,76s", "threads": 3,
                "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "", "raise": ""}}, "accuracy": 0, "max_iterations": 6, "handle": "h"})),
            ("postflop_turn_cards", json!({"handle": "h", "line": "check, check"})),
            ("postflop_river_cards", json!({"handle": "h", "line": "check, check, Ac, check, check"}))]),
        case("saved and loaded", vec![
            ("postflop_solve", with(turn(), json!({"max_iterations": 20}))),
            ("postflop_save", json!({"handle": "h", "save": "{TMP}/spot.theta"})),
            ("postflop_close", json!({"handle": "h"})),
            ("postflop_load", json!({"file": "{TMP}/spot.theta", "handle": "h"})), node("check, check, Ac")]),
        case("UPI", vec![("upi", json!({"commands": ["set_range OOP AA,KK,QJs", "set_range IP QQ,AK,JTs", "set_board Kh 7d 2c 5s 9h", "set_pot 0 0 20", "set_eff_stack 40",
            "set_bet_sizes OOP,river,bet,50", "set_bet_sizes IP,river,bet,50", "build_tree", "go 20 steps", "wait_for_solver", "calc_results", "show_strategy r:0"]}))]),
        case("badugi", vec![
            ("badugi_hand", json!({"cards": "As2h3d4c"})), ("badugi_deal", json!({"seed": 1, "hands": 2})),
            ("badugi_draw", json!({"cards": "As2h3dKc", "discard": "Kc", "seed": 7, "other": "4c5d6s7h", "other_discard": "6s7h"})),
            ("badugi_showdown", json!({"hero": "As2h3d4c", "villain": "KsQhJdTc"})),
            ("badugi_solve_last_round", json!({"cards": "As2h3d4c", "iterations": 3}))]),
        case("tables", vec![
            ("equity", json!({"hero": "AKs", "villain": "22+", "by_hand": true})), ("eval", json!({"cards": "AsKsQsJsTs2d3c"})),
            ("icm", json!({"stacks": [20, 15, 10, 5], "payouts": [50, 30, 20]})),
            ("icm_bust_outs", json!({"stacks": [20, 15, 10, 5], "payouts": [50, 30, 20], "player": 2})), ("quiz_grade", json!({"strategy": [0.6, 0.4], "evs": [1.5, 1.495], "action": 1, "pot_swing": 2.5})),
            ("payout_ladder", json!({"prizes": [{"first": 1, "prize": 1000}, {"first": 2, "prize": 600}, {"first": 3, "last": 4, "prize": 200}]})),
            ("mtt_stacks", json!({"stacks": [30000, 20000, 15000], "average": 20000, "players": 12, "randomize": true, "seed": 5})),
            ("fgs_depth", json!({"players": 5})),
            ("bubble_factors", json!({"stacks": [20, 15, 10], "big_blind": 1, "ante": 0, "equity": icm.clone()})),
            ("bunching", json!({"path": "{FIX}/selfplay_3way_pko.hrcz", "node": "1", "action": 0, "samples": 20000, "rng_state": [1, 2, 3, 4]})),
            ("filter_by_edge", json!({"ev": class_evs.clone(), "edge": 0.5})),
            ("ev_graph", json!({"ev": class_evs.clone()}))]),
    ]
}

fn report_spot() -> Value {
    json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK,AK,KQs,98s", "ip_range": "QQ,JJ,AK,AQs,T9s", "accuracy": 0, "max_iterations": 8, "settle": false, "threads": 3,
        "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}}})
}

/// The cases whose main call the solve cache answers.
fn cached_case(name: &str) -> bool {
    // auto sizing and badugi solve their trees themselves, not through the solve cache.
    !matches!(name, "preflop against a model" | "UPI" | "tables" | "auto sizing" | "badugi")
}

#[test]
fn every_operation_is_in_the_table() {
    let solving: BTreeSet<&str> = cases().iter().flat_map(|c| c.steps.iter().map(|s| s.0).collect::<Vec<_>>()).collect();
    let other: BTreeSet<&str> = NOT_SOLVING.iter().map(|x| x.0).collect();
    let known: BTreeSet<&str> = theta_api::operations().iter().map(|o| o.name).collect();
    let both: Vec<_> = solving.intersection(&other).collect();
    assert!(both.is_empty(), "in a case and in NOT_SOLVING: {both:?}");
    let missing: Vec<_> = known.iter().filter(|n| !solving.contains(*n) && !other.contains(*n)).collect();
    assert!(missing.is_empty(), "new operations: add a case to `cases`, or a reason to NOT_SOLVING: {missing:?}");
    let gone: Vec<_> = solving.union(&other).filter(|n| !known.contains(*n)).collect();
    assert!(gone.is_empty(), "no such operations: {gone:?}");
}

// ---------------------------------------------------------------- the child process

/// Runs a script in a process of its own (`THETA_REPEAT_JOB`): `lanes`, each a list of runs, side by side on a thread
/// each. A run is one case: `{case, tag, threads?, cancel?}`; its steps' answers go to `out` under its tag.
#[test]
fn child() {
    let Ok(job) = std::env::var("THETA_REPEAT_JOB") else { return };
    let job: Value = serde_json::from_str(&job).unwrap();
    let dir = PathBuf::from(job["dir"].as_str().unwrap());
    let lanes = job["lanes"].as_array().unwrap();
    let start = std::sync::Barrier::new(lanes.len());
    let out: Vec<(String, Value)> = std::thread::scope(|scope| {
        let running: Vec<_> = lanes
            .iter()
            .map(|lane| {
                scope.spawn(|| {
                    start.wait();
                    lane.as_array().unwrap().iter().map(|r| (r["tag"].as_str().unwrap().to_string(), run_case(r, &dir))).collect::<Vec<_>>()
                })
            })
            .collect();
        running.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    std::fs::write(dir.join("out.json"), Value::Object(out.into_iter().collect()).to_string()).unwrap();
}

fn run_case(run: &Value, dir: &Path) -> Value {
    let (name, tag) = (run["case"].as_str().unwrap(), run["tag"].as_str().unwrap());
    let case = cases().into_iter().find(|c| c.name == name).unwrap();
    let tmp = dir.join(format!("files-{}", tag.replace(|c: char| !c.is_ascii_alphanumeric(), "-")));
    std::fs::create_dir_all(&tmp).unwrap();
    let handle = format!("h/{tag}");
    let mut out = vec![];
    for (op, args) in &case.steps {
        let mut args = place(args, &tmp, &handle);
        if let Some(t) = run["threads"].as_u64() {
            if args.get("threads").is_some() {
                args["threads"] = json!(t);
            }
        }
        if run["cache"] == false && theta_api::cache::OPERATIONS.contains(op) {
            args["cache"] = json!(false);
        }
        let result = if run["cancel"] == true {
            // Stopped at its first progress report.
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = cancel.clone();
            let progress = std::sync::Arc::new(move |_: &Value| flag.store(true, std::sync::atomic::Ordering::Relaxed));
            theta_api::control::call_with(op, &args, theta_api::control::Control { cancel, progress: Some(progress) })
        } else {
            theta_api::call(op, &args)
        };
        match result {
            Ok(o) => {
                // For the parent: which steps the cache answered.
                let hit = o.json["cached"] == true && !o.json["cache"].is_null();
                out.push(json!({"op": op, "hit": hit, "json": plain(&o.json, &tmp, &handle)}));
            }
            Err(e) => out.push(json!({"op": op, "error": e.replace(&handle, "h").replace(&*tmp.to_string_lossy(), "{TMP}")})),
        }
    }
    let _ = theta_api::call("postflop_close", &json!({"handle": handle}));
    Value::Array(out)
}

fn place(v: &Value, tmp: &Path, handle: &str) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), if k == "handle" { json!(handle) } else { place(x, tmp, handle) })).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|x| place(x, tmp, handle)).collect()),
        Value::String(s) => json!(s.replace("{TMP}", &tmp.to_string_lossy()).replace("{FIX}", concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures"))),
        _ => v.clone(),
    }
}

/// A ladder's cache folder is named by the time it was made ("h_ladder-1797944123"): the number goes.
fn unstamp(s: &str) -> String {
    // Windows paths: one separator, so the ladder folder below is found there too.
    let s = &s.replace('\\', "/");
    // A ladder's step files live under its own cache folder, whatever the run's temporary folder is called.
    if let Some(at) = s.find("/cache/ladders/") {
        return format!("{{LADDERS}}/{}", s[at..].rsplit('/').next().unwrap_or(""));
    }
    match s.find("_ladder-") {
        Some(at) => {
            let start = at + "_ladder-".len();
            let end = s[start..].find(|c: char| !c.is_ascii_digit()).map_or(s.len(), |n| start + n);
            format!("{}N{}", &s[..start], &s[end..])
        }
        None => s.to_string(),
    }
}

/// What a fresh run must repeat exactly: a Monte Carlo run on several threads samples differently each time
/// (cache.rs: only a cache hit repeats it), so it is compared only where the cache answers.
fn repeatable(mut all: BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    all.retain(|k, _| !k.ends_with("Monte Carlo, 3 threads"));
    all
}

/// An answer without what may differ between two runs: a solve's own id, times, readings of the machine, what the cache adds, and how
/// the solve started (`run.head_start`: whether the handle's old spot was still open, which a cache hit, a cancelled
/// run or a new process changes; the answer is solved to the same target either way).
fn plain(v: &Value, tmp: &Path, handle: &str) -> Value {
    let timing = |k: &str| {
        k.ends_with("_ms") || k.ends_with("_s") || k.contains("second") || k.starts_with("elapsed") || k.starts_with("time") || k.starts_with("est_") || k.starts_with("available")
            || k.starts_with("memory_limit") || k.starts_with("cpu") || k.contains("rss")
            || matches!(k, "ms" | "speed" | "rate" | "threads" | "text" | "cached" | "cache" | "saved" | "solve_id" | "storage_reason" | "estimate" | "free_bytes" | "check_times" | "device_reason" | "from_cache" | "bytes" | "save_to" | "created" | "updated" | "open" | "head_start" | "solved_with")
    };
    match v {
        Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| !timing(k)).map(|(k, x)| (k.clone(), plain(x, tmp, handle))).collect::<Map<_, _>>()),
        Value::Array(a) => Value::Array(a.iter().map(|x| plain(x, tmp, handle)).collect()),
        Value::String(s) => json!(unstamp(&s.replace(handle, "h").replace(&*tmp.to_string_lossy(), "{TMP}"))),
        _ => v.clone(),
    }
}

// ---------------------------------------------------------------- the scenarios

struct Place {
    dir: TempDir,
}

impl Place {
    fn new(tag: &str) -> Place {
        Place { dir: TempDir::new(&format!("repeat-{tag}")) }
    }

    fn cache(&self) -> PathBuf {
        self.dir.join("cache")
    }

    fn start(&self, lanes: Value) -> Child {
        let _ = std::fs::remove_file(self.dir.join("out.json"));
        // Preflop tables are the same for every scenario: built once per build of the tests.
        let tables = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("repeat-tables");
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["child", "--exact", "--nocapture", "--test-threads=1"]).stdout(Stdio::null()).stderr(Stdio::piped());
        for k in ["THETA_THREADS", "RAYON_NUM_THREADS", "THETA_OPEN_SOLVES_MB", "THETA_CACHE_MB"] {
            c.env_remove(k);
        }
        for (k, v) in [("THETA_CACHE", "on"), ("THETA_TUNE", "off"), ("THETA_MEMORY_MB", "4096"), ("THETA_DEVICE_WARNINGS", "off"), ("THETA_REPORT_QUEUE", "off")] {
            c.env(k, v);
        }
        for (k, name) in [("THETA_PLAY_DIR", "play"), ("THETA_MODELS_DIR", "models"), ("THETA_TUNING_FILE", "tuning.json"), ("THETA_CACHE_DIR", "cache")] {
            c.env(k, self.dir.join(name));
        }
        c.env("THETA_TABLE_CACHE_DIR", tables);
        c.env("THETA_REPEAT_JOB", json!({"dir": &*self.dir, "lanes": lanes}).to_string());
        c.spawn().unwrap()
    }

    fn run(&self, lanes: Value) -> BTreeMap<String, Value> {
        let o = self.start(lanes).wait_with_output().unwrap();
        assert!(o.status.success(), "the child failed: {}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("out.json")).unwrap()).unwrap()
    }

    /// Every case once, one after another, with `extra` in each run.
    fn all(&self, extra: Value) -> BTreeMap<String, Value> {
        self.run(json!([lane("", &extra, false)]))
    }
}

/// Every case, tagged `<prefix><case>`; `back` in the opposite order.
fn lane(prefix: &str, extra: &Value, back: bool) -> Value {
    let mut runs: Vec<Value> = cases().iter().map(|c| with(json!({"case": c.name, "tag": format!("{prefix}{}", c.name)}), extra.clone())).collect();
    if back {
        runs.reverse();
    }
    Value::Array(runs)
}

fn first_diff(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys()).find_map(|k| match (x.get(k), y.get(k)) {
            (Some(u), Some(v)) => first_diff(u, v, &format!("{at}/{k}")),
            (u, v) => Some(format!("{at}/{k}: {u:?} against {v:?}").chars().take(300).collect()),
        }),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (u, v))| first_diff(u, v, &format!("{at}/{i}"))),
        _ => (a != b).then(|| format!("{at}: {a} against {b}").chars().take(300).collect()),
    }
}

/// The answers alone (whether the cache gave them is not part of one).
fn answers(v: &Value) -> Value {
    Value::Array(v.as_array().unwrap().iter().map(|s| json!({"op": s["op"], "json": s["json"], "error": s["error"]})).collect())
}

fn hits(v: &Value) -> usize {
    v.as_array().unwrap().iter().filter(|s| s["hit"] == true).count()
}

fn same(what: &str, want: &BTreeMap<String, Value>, got: &BTreeMap<String, Value>, prefix: &str) -> Vec<String> {
    want.iter()
        .filter_map(|(case, w)| {
            let g = got.get(&format!("{prefix}{case}")).unwrap_or_else(|| panic!("{what}: no {case}"));
            // A step that failed says why, not only that its answer is missing.
            let errors: Vec<&str> = g.as_array().into_iter().flatten().filter_map(|s| s["error"].as_str()).collect();
            first_diff(&answers(g), &answers(w), "").map(|d| format!("{what}: {case}: {d}{}", if errors.is_empty() { String::new() } else { format!(" (errors: {errors:?})") }))
        })
        .collect()
}

/// The answers without any cache, each case in a fresh state of the session registries.
fn reference() -> BTreeMap<String, Value> {
    let r = Place::new("reference").all(json!({"cache": false}));
    for (case, v) in &r {
        for s in v.as_array().unwrap() {
            assert!(s["error"].is_null(), "{case}: {} failed: {}", s["op"], s["error"]);
        }
    }
    r
}

#[test]
fn cold_again_warm_and_in_a_new_process() {
    let want = reference();
    let p = Place::new("warm");
    let nothing = json!({});
    let (mut first, back) = (lane("1 ", &nothing, false), lane("2 ", &nothing, true));
    first.as_array_mut().unwrap().extend(back.as_array().unwrap().clone());
    let cold = p.run(json!([first]));
    let got = repeatable(cold.clone());
    let fresh = repeatable(want.clone());
    // The warm cache answers what this place's own cold run solved: a 3-thread Monte Carlo run is compared with that.
    let mut warm_want = want.clone();
    for (k, v) in cold.iter().filter(|(k, _)| k.starts_with("1 ") && !repeatable(BTreeMap::from([(k.to_string(), Value::Null)])).contains_key(*k)) {
        warm_want.insert(k["1 ".len()..].to_string(), v.clone());
    }
    let mut bad = same("cold", &fresh, &got, "1 ");
    bad.extend(same("again, the other way round", &fresh, &got, "2 "));
    let new = p.all(nothing);
    bad.extend(same("a new process, warm cache", &warm_want, &new, ""));
    for case in want.keys().filter(|c| cached_case(c)) {
        if hits(&new[case]) == 0 {
            bad.push(format!("{case}: the warm cache answered nothing, so this proves nothing"));
        }
    }
    // Off again, everything twice in one process: what one solve leaves in reused buffers.
    let off = json!({"cache": false});
    let (mut a, b) = (lane("1 ", &off, true), lane("2 ", &off, false));
    a.as_array_mut().unwrap().extend(b.as_array().unwrap().clone());
    let got = repeatable(p.run(json!([a])));
    bad.extend(same("no cache, first", &fresh, &got, "1 "));
    bad.extend(same("no cache, second", &fresh, &got, "2 "));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn side_by_side() {
    let want = repeatable(reference());
    let mut bad = vec![];
    for (what, cache) in [("without the cache", json!({"cache": false})), ("one cold cache", json!({}))] {
        let p = Place::new("lanes");
        // The same requests at once in two lanes, others in a third.
        let got = repeatable(p.run(json!([lane("1 ", &cache, false), lane("2 ", &cache, false), lane("3 ", &cache, true)])));
        for lane in ["1 ", "2 ", "3 "] {
            bad.extend(same(&format!("side by side, {what}, lane {lane}"), &want, &got, lane));
        }
        bad.extend(same(&format!("after side by side, {what}"), &want, &repeatable(p.all(json!({}))), ""));
        let left: Vec<_> = std::fs::read_dir(p.cache()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).filter(|n| n.contains("tmp")).collect();
        assert!(left.is_empty(), "temporary files left in the cache: {left:?}");
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn after_a_cancelled_or_killed_run() {
    let want = reference();
    let p = Place::new("stopped");
    p.all(json!({"cancel": true}));
    let want = repeatable(want);
    let mut bad = same("after cancelled runs", &want, &repeatable(p.all(json!({}))), "");
    // Killed at several moments of a cold run, then run again on what each left behind.
    for wait in [150, 400, 900] {
        let p = Place::new("killed");
        let mut c = p.start(json!([lane("", &json!({}), false), lane("b ", &json!({}), true)]));
        std::thread::sleep(std::time::Duration::from_millis(wait));
        let _ = c.kill();
        let _ = c.wait();
        bad.extend(same(&format!("after a run killed at {wait} ms"), &want, &repeatable(p.all(json!({}))), ""));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every file of a warm cache cut short, emptied, or with one bit flipped in the middle: read as missing, never as an
/// answer.
#[test]
fn damaged_cache_files() {
    let want = repeatable(reference());
    let mut bad = vec![];
    for (what, damage) in [
        ("cut in half", (|b: &mut Vec<u8>| b.truncate(b.len() / 2)) as fn(&mut Vec<u8>)),
        ("empty", |b| b.clear()),
        ("a bit flipped", |b| {
            // A digit where the file is text (a flipped digit is still JSON).
            let half = b.len() / 2;
            let at = (half..b.len()).find(|&i| b[0] != b'{' || b[i].is_ascii_digit()).unwrap_or(half);
            b[at] ^= 1;
        }),
    ] {
        let p = Place::new("damaged");
        p.all(json!({}));
        let mut n = 0;
        for e in std::fs::read_dir(p.cache()).unwrap().flatten().filter(|e| e.path().is_file()) {
            let mut b = std::fs::read(e.path()).unwrap();
            damage(&mut b);
            std::fs::write(e.path(), b).unwrap();
            n += 1;
        }
        assert!(n > 20, "{n} files");
        bad.extend(same(&format!("cache files {what}"), &want, &repeatable(p.all(json!({}))), ""));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The enumerated and postflop solvers: the same bits on 1, 2 and 5 threads. Monte Carlo is left out: its threads
/// sample different deals, so another count is another sample of the same game.
#[test]
fn one_thread_or_many() {
    let p = Place::new("threads");
    let run = |t: u64| {
        let mut r = p.all(json!({"cache": false, "threads": t}));
        r.retain(|k, _| !k.starts_with("Monte Carlo"));
        r
    };
    let one = run(1);
    let mut bad = same("2 threads", &one, &run(2), "");
    bad.extend(same("5 threads", &one, &run(5), ""));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
