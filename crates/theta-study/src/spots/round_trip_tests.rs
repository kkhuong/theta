//! (docs/reference/saves.md, for the rules. A file is opened on another person's computer.)
//!
//! Saved and opened again, every way a 2-way spot can be (docs/reference/saves.md): each storage x tree x bunching method, solved on the CPU or a
//! GPU, opened for every device, read, and solved on. A new storage, tree shape, bunching method or default adds its row here.
//!
//! - **Read:** the answers of the open spot, to the bit.
//! - **Solved on, on the CPU:** what the spot gives that was never closed, to the bit.
//! - **Solved on, on a GPU:** each player's EV within both gains of the CPU's, and no left-out card walked on its own.
//! - **Refused:** only what [`REFUSED`] lists; an entry nothing meets any more fails too.
//!
//! Without a GPU the GPU's cells open and go on on the CPU, as they do for a user. Vulkan: `--features gpu-cubecl`; a Mac:
//! `--features gpu`.

use super::*;

const STORAGES: [&str; 5] = ["f32", "low_memory", "16bit", "compact", "compact_avg"];
/// Suit-isomorphic, written out, and merged dead-card rivers on a rainbow board.
const TREES: [&str; 3] = ["reduced", "full", "dead rivers"];
const BUNCHING: [&str; 4] = ["none", "marginal", "separable", "exact"];
/// Whether the spot's last solve ran on the GPU. A nodelocked one may have another device than the spot (`Device::current`): opened for
/// both, which takes no nodelocks, it goes on where `auto` says.
fn on_the_gpu_now(s: &Spot) -> bool {
    s.device.current().gpu && s.device.solve_note.is_none()
}

const DEVICES: [&str; 5] = ["cpu", "gpu", "gpu_only", "auto", "both"];

/// What may be refused: when, storage, bunching, device ("*": any), whether it takes a GPU here to meet it (None: either way), words of
/// the message, and why it is right.
type Refused = (&'static str, &'static str, &'static str, &'static str, Option<bool>, &'static str, &'static str);
const REFUSED: &[Refused] = &[
    ("solve on", "*", "*", "gpu_only", Some(false), "gpu_only", "the spot opens and reads without a GPU; a solve that was to run on one does not fall back"),
    ("solve on", "*", "separable", "gpu_only", Some(true), "separable bunching is not on the GPU", "as a new solve with gpu_only: no kernel has the separable sweep"),
    ("solve on", "16bit", "exact", "gpu_only", Some(true), "16bit with exact bunching runs on the CPU", "as a new solve with gpu_only: untested together on any kernel"),
    ("solve on", "compact_avg", "*", "gpu_only", Some(true), "compact_avg runs on the CPU only", "as a new solve with gpu_only: no kernel keeps its sums"),
];

fn refusal(when: &str, cell: [&str; 3], gpu: bool, message: &str) -> Option<usize> {
    let is = |want: &str, have: &str| want == "*" || want == have;
    REFUSED.iter().position(|r| r.0 == when && is(r.1, cell[0]) && is(r.2, cell[1]) && is(r.3, cell[2]) && r.4.is_none_or(|g| g == gpu) && message.contains(r.5))
}

/// A solve as a person asks for it, but for its settle rule and spike guard, which would stop or steer it.
fn request(storage: &str, tree: &str, bunching: &str, device: &str) -> SolveArgs {
    let board = if tree == "dead rivers" { "Ks7d2c4h" } else { "Kh9h5d2d" };
    let folds = json!([{"seat": "HJ", "range": "22+,A2s+,KTs+,ATo+"}]);
    let mut a: SolveArgs = crate::parse(&json!({
        "board": board, "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,A5s,JTs", "ip_range": "QQ+,AKs,T9s",
        "bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}},
        "storage": if storage == "low_memory" { "f32" } else { storage }, "low_memory": storage == "low_memory",
        "bunching": if bunching == "none" { Value::Null } else { json!({"folded": folds, "method": bunching}) },
        "isomorphic": tree != "full", "device": device, "threads": 1, "max_iterations": 20, "accuracy": 0.0, "settle": false, "spike_guard": false,
    }))
    .unwrap();
    a.saved = true;
    a
}

/// Everything read of a spot: the root by hand, the next player's node, the results.
fn read(spot: &mut Spot) -> String {
    let nodes = ["r:0", "r:0:c"].map(|p| node_report(spot, p, vec![], true).unwrap().to_string());
    format!("{} {} {:?}", nodes[0], nodes[1], spot_results(spot).unwrap())
}

fn measured(spot: &Spot) -> ([f64; 2], f64, u64) {
    spot.engine.game(|g| (g.ev_fast(), g.exploitability_per_player().iter().sum::<f64>(), g.left_out_walks())).unwrap()
}

/// Where the file's storage does not fit the memory here: another that can hold its numbers, never one that cannot, else the refusal that names the
/// memory.
#[test]
fn a_file_too_large_for_the_memory_opens_smaller_or_says_so() {
    let limits = |storage: &str| {
        let mut a = request(storage, "reduced", "none", "cpu");
        a.estimate_only = true;
        json!(build_and_solve(&a, None).unwrap().1)["estimate"]["memory_bytes"].as_f64().unwrap() / 1e6
    };
    let open = |storage: &str, averages: bool, limit: f64| {
        let mut a = request(storage, "reduced", "none", "cpu");
        (a.build_only, a.opened, a.memory_mb) = (true, Some(averages), Some(limit));
        build_and_solve(&a, None).map(|(s, _)| s.engine.game(|g| g.storage().name()).unwrap())
    };
    let (f32, sixteen) = (limits("f32"), limits("16bit"));
    assert!(sixteen < f32 && limits("compact") < limits("low_memory"));
    assert_eq!(open("f32", true, f32), Ok("f32"));
    assert_eq!(open("f32", true, (f32 + sixteen) / 2.0), Ok("16bit"));
    assert!(open("f32", true, 1.0).unwrap_err().contains("memory limit"));
    assert!(open("16bit", true, 1.0).unwrap_err().contains("memory limit"));
    assert_eq!(open("low_memory", false, (limits("compact") + limits("low_memory")) / 2.0), Ok("compact"));
}

/// A file says nothing of the machine or the person that wrote it, and one that does (they did until 2026-12-25) tells the reader's machine nothing.
#[test]
fn a_file_carries_nothing_of_its_writers_machine() {
    let mut a = request("f32", "reduced", "none", "cpu");
    (a.threads, a.memory_mb, a.time_limit, a.gpu_share) = (Some(1), Some(4000.0), Some(1e6), Some(0.5));
    let d = theta_runtime::tempdir::TempDir::new("writers-machine");
    a.save = Some(d.join("mine.theta").to_string_lossy().into_owned());
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    for ext in ["theta", "cfr"] {
        let file = d.join(format!("spot.{ext}")).to_string_lossy().into_owned();
        save_spot(&mut spot, &file, false).unwrap();
        let settings = if ext == "theta" {
            // (The note of the machine, `solved_with`, is no setting: nothing reads it.)
            let mut meta = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap().meta;
            meta.as_object_mut().unwrap().remove("solved_with").unwrap();
            meta
        } else {
            serde_json::from_slice(&std::fs::read(sidecar(&file)).unwrap()).unwrap()
        };
        let text = settings.to_string();
        for word in ["device", "gpu_share", "threads", "memory_mb", "handle", "mine.theta", &*d.to_string_lossy()] {
            assert!(!text.contains(word), "{ext}: {word} in {text}");
        }
        let open = load_spot(&file, false, false, None).unwrap();
        assert!(!open.device.strict && open.kept.typed.unwrap().device.is_none(), "{ext}");
    }
    // What a program that writes them would put there.
    let file = d.join("older.theta").to_string_lossy().into_owned();
    let good = d.join("spot.theta");
    let mut meta = theta_postflop::save::Index::read(&mut std::fs::File::open(good).unwrap()).unwrap().settings().clone();
    (meta["spot"]["device"], meta["spot"]["gpu_share"]) = (json!("gpu_only"), json!(0.5));
    spot.engine.save_native(&file, &meta.to_string(), false).unwrap();
    let e = load_spot(&file, false, false, None).map(drop).unwrap_err();
    assert!(e.contains("a setting this Theta does not know (device)"), "{e}");
}

/// A ladder's copy goes through a file, and is this user's spot all the same: what they asked of their machine comes with it, which the file does not say.
#[test]
fn a_copy_made_in_the_session_keeps_what_its_user_asked_of_the_machine() {
    for device in ["cpu", "gpu_only", "both"] {
        let mut a = request("f32", "reduced", "none", "cpu");
        (a.threads, a.memory_mb, a.low_memory) = (Some(3), Some(4000.0), Some(false));
        let (mut spot, _) = build_and_solve(&a, None).unwrap();
        // (As asked where there is a GPU.)
        let typed = spot.kept.typed.as_mut().unwrap();
        (typed.device, typed.gpu_share) = (Some(Choice::read(device).unwrap()), Some(0.25));
        let (copy, ..) = ladder::private_copy(&mut spot).unwrap();
        for k in ["device", "gpu_share", "low_memory", "storage"] {
            assert_eq!(copy.kept.typed.as_ref().unwrap().said().get(k), spot.kept.typed.as_ref().unwrap().said().get(k), "{device}: {k}");
        }
        assert_eq!((copy.threads, copy.memory_mb, copy.device.strict), (3, Some(4000.0), device == "gpu_only"), "{device}");
    }
}

/// A spot set aside whose file holds another one by now says so, and stays as it was.
#[test]
fn a_spot_set_aside_is_never_read_back_as_another() {
    let set_aside = |device: &str, pot: f64| {
        let (mut spot, _) = build_and_solve(&SolveArgs { pot, ..request("f32", "reduced", "none", device) }, None).unwrap();
        let before = read(&mut spot);
        spot.spill().unwrap();
        (spot, before)
    };
    let ((mut one, before), (other, _)) = (set_aside("cpu", 100.0), set_aside("cpu", 120.0));
    let file = |s: &Spot| s.spilled.as_ref().unwrap().file.clone();
    assert_ne!(file(&one), file(&other));
    let own = std::fs::read(file(&one)).unwrap();
    std::fs::copy(file(&other), file(&one)).unwrap();
    assert!(one.reload().unwrap_err().contains("holds another spot"));
    std::fs::write(file(&one), own).unwrap();
    one.reload().unwrap();
    assert_eq!(read(&mut one), before);
}

/// The memory limit a call gave holds for the device of a spot read back; its tree, in memory until then, comes back also where it is larger by now.
#[test]
fn a_tree_grown_since_comes_back_under_its_calls_memory_limit() {
    let (mut spot, _) = build_and_solve(&request("f32", "full", "none", "cpu"), None).unwrap();
    spot.memory_mb = Some(1.0);
    spot.spill().unwrap();
    spot.reload().unwrap();
    assert_eq!((spot.engine.with_game(|g| g.storage().name()).unwrap(), spot.exact.is_none()), ("f32", true));
}

/// A file names what it was solved with, also where the call named nothing.
#[test]
fn a_file_names_every_setting() {
    let a: SolveArgs = crate::parse(&json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+", "ip_range": "QQ+", "max_iterations": 10})).unwrap();
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    let d = theta_runtime::tempdir::TempDir::new("names-all");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    save_spot(&mut spot, &file, false).unwrap();
    let meta = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap().meta;
    let said = |v: &Value, keys: &[&str]| keys.iter().filter(|k| v[**k].is_null()).map(|k| k.to_string()).collect::<Vec<_>>();
    assert_eq!(said(&meta, &["kind", "contents", "layout", "solved_with", "changes", "storage", "written_as", "precision", "isomorphic", "dead_rivers", "averaging", "iteration", "writer"]), [""; 0], "{meta}");
    let game = ["players", "board", "pot", "effective_stack", "table", "bets", "runout_rules", "bets_and_raises_per_street", "chip_unit", "allin_threshold", "allin_commit", "caps", "rake", "payoffs",
                "bunching"];
    assert_eq!(said(&meta["method"], &["algorithm", "pruning", "answer"]), [""; 0], "{meta}");
    assert_eq!(said(&meta["game"], &game), [""; 0], "{meta}");
    assert_eq!((&meta["game"]["bunching"], &meta["game"]["payoffs"]["model"]), (&json!("none"), &json!("chip_ev")));
    assert_eq!(said(&meta["settings"]["target"], &["accuracy_pct", "max_iterations"]), [""; 0]);
    assert!(meta["settings"]["results"]["exploitability"].is_number());
}

/// A file saved small is for study: it says so on opening, and what needs regrets is refused with the way out, which works.
#[test]
fn a_strategy_file_is_read_and_solved_from_the_start() {
    let d = theta_runtime::tempdir::TempDir::new("strategies");
    let (mut spot, _) = build_and_solve(&request("f32", "reduced", "none", "cpu"), None).unwrap();
    let (small, full) = (d.join("small.theta").to_string_lossy().into_owned(), d.join("full.theta").to_string_lossy().into_owned());
    save_spot(&mut spot, &small, true).unwrap();
    save_spot(&mut spot, &full, false).unwrap();
    let open = |file: &str| load(&json!({"file": file, "handle": "contents"})).unwrap().json;
    let info = open(&full)["file_info"].clone();
    assert_eq!((&info["contents"], &info["solved_with"][0]["device"], &info["solved_with"][0]["iterations_to"]), (&json!("full"), &json!("cpu"), &json!(20)), "{info}");
    assert_eq!(open(&small)["file_info"]["contents"], "strategy");
    let on = |extra: Value| {
        let mut a = json!({"handle": "contents", "max_iterations": 20, "accuracy": 0});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        exploit::call("postflop_resolve", &a).unwrap()
    };
    let e = on(json!({})).unwrap_err();
    assert!(e.contains("strategies only") && e.contains("from_start"), "{e}");
    let e = lock(&json!({"handle": "contents", "line": "r:0", "strategy": {"0": "QQ+"}, "partial": true})).unwrap_err();
    assert!(e.contains("strategies only"), "{e}");
    assert!(get("contents").unwrap().lock().unwrap().kept.nodelocks.locked().is_empty(), "refused before anything changed");
    // Saved again in full numbers it is still the strategies.
    let again = d.join("again.theta").to_string_lossy().into_owned();
    save(&json!({"handle": "contents", "save": again})).unwrap();
    assert_eq!(theta_postflop::save::Index::read(&mut std::fs::File::open(&again).unwrap()).unwrap().meta["contents"], "strategy");
    // From the start: the solve of the spot, and a file of it is full again.
    let r = on(json!({"from_start": true})).unwrap();
    assert_eq!(r.json["results"]["exploitability"], json!(spot.results.exploitability));
    save(&json!({"handle": "contents", "save": again})).unwrap();
    assert_eq!(open(&again)["file_info"]["contents"], "full");
    // The solve cache's own small file (a fast pack) is an answer, no file of a person: it goes on from the start by itself.
    load_cached(&json!({"file": small, "handle": "contents"})).unwrap();
    assert!(on(json!({})).unwrap().json["run"]["solved_from_the_start"].is_string());
    // So does a ladder, which solves on a private copy of it; on a person's small file it is refused.
    let climb = |file: &str, cached: bool| {
        let open = json!({"file": file, "handle": "contents"});
        if cached { load_cached(&open) } else { load(&open) }.unwrap();
        ladder::call("postflop_ladder", &json!({"handle": "contents", "line": "check, bet 66", "leak": "overfold", "steps": [0.1], "accuracy": 0, "max_iterations": 20})).unwrap()
    };
    let answer = climb(&small, true).unwrap().json;
    assert_eq!(answer["rows"].as_array().map(Vec::len), Some(1), "{answer}");
    assert!(climb(&small, false).unwrap_err().contains("strategies only"));
    close(&json!({"handle": "contents"})).unwrap();
}

/// Tournament payoffs: the table and the prizes by name, the depth as used, and a file whose words were changed says so.
#[test]
fn a_file_names_its_tournament() {
    let a: SolveArgs = crate::parse(&json!({"board": "Kh9h5d2d", "pot": 100, "stack": 200, "oop_range": "QQ+", "ip_range": "QQ+", "max_iterations": 10,
        "equity": {"model": "fgs", "payouts": [50, 30, 20]},
        "table": {"table_stacks": [200, 200, 500], "seats": [1, 0]}, "ante": 1, "ante_type": "regular", "big_blind": 10, "small_blind": 5})).unwrap();
    let (mut spot, _) = build_and_solve(&a, None).unwrap();
    let d = theta_runtime::tempdir::TempDir::new("tournament");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    save_spot(&mut spot, &file, false).unwrap();
    let meta = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap().meta;
    let t = &meta["tournament"];
    assert_eq!((&t["players_left"], &t["prize_pool"], &t["places_paid"], &t["big_blind"]), (&json!(3), &json!(100.0), &json!(3), &json!(10.0)), "{t}");
    assert_eq!(t["fgs"]["depth_from"], "the automatic rule (players left)");
    assert_eq!(meta["game"]["payoffs"]["depth"], t["fgs"]["depth"]);
    assert!(t["entries"].is_null() && t.get("entries").is_some());
    let open = load_spot(&file, false, false, None).unwrap();
    assert_eq!((&open.engine.with_game(|g| g.notes.tournament.clone()).unwrap(), &open.file_notes), (t, &vec![]));
    assert_eq!(measured(&open), measured(&spot));
}

/// What a file names is what ran: files are never written again.
#[test]
fn a_file_names_what_ran() {
    let d = theta_runtime::tempdir::TempDir::new("names-true");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let meta = |more: Value| {
        let mut a = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+", "ip_range": "QQ+", "max_iterations": 10});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let (mut spot, _) = build_and_solve(&crate::parse(&a).unwrap(), None).unwrap();
        save_spot(&mut spot, &file, false).unwrap();
        theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap().meta
    };
    // Averages of no power of t name none: Pio's algorithms and the predictive variants.
    for (more, name) in [(json!({"algorithm": "pio_cfr"}), "pio_cfr"), (json!({"algorithm": "original_pio"}), "original_pio"), (json!({"cfr_variant": "pcfr+"}), "pcfr+")] {
        let m = meta(more);
        assert_eq!((&m["method"]["algorithm"], &m["averaging"]), (&json!(name), &Value::Null));
    }
    let target = |m: Value| {
        let mut t = m["settings"]["target"].clone();
        // (Where the solve ended.)
        assert!(t.as_object_mut().unwrap().remove("reached_pct").unwrap().as_f64() > Some(0.0));
        t
    };
    assert_eq!(target(meta(json!({"mode": "fast"}))), json!({"accuracy_pct": crate::mode::FAST_ACCURACY_PCT, "max_iterations": 10, "accuracy_of": Rule::default(), "time_limit_s": crate::mode::FAST_TIME_LIMIT_S,
        "check_every": {"part_of_those_done": 0.25, "least": 10, "most": 50}, "check_timing": "predict", "spike_guard": false, "spike_grace": 0.25}));
    assert_eq!(target(meta(json!({})))["time_limit_s"], Value::Null);
    let icm = meta(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 900], "other_stacks": [400]}}));
    assert_eq!((&icm["game"]["effective_stack"], &icm["game"]["table"]["stacks"]), (&json!(200.0), &json!([200.0, 900.0, 400.0])));
}

/// A file says by which rule its solve stopped, an opened spot goes on by it until a call names the other, and the rule is no part of the game: the
/// fingerprint is the same. A file from before the setting says the mean. Pio's algorithms stop by the mean whatever was asked, and say so.
#[test]
fn a_file_says_by_which_rule_it_stopped() {
    let d = theta_runtime::tempdir::TempDir::new("stop-rule");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let index = || theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap().meta;
    let mut games = vec![];
    for (asked, algorithm, told) in [(Rule::Average, "theta", Rule::Average), (Rule::Worst, "theta", Rule::Worst), (Rule::Worst, "pio_cfr", Rule::Average)] {
        let a = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+", "ip_range": "QQ+", "max_iterations": 10, "accuracy_of": asked, "algorithm": algorithm});
        let (mut spot, info) = build_and_solve(&crate::parse(&a).unwrap(), None).unwrap();
        assert_eq!(json!(info)["run"]["accuracy_of"], json!(told), "{algorithm}");
        save_spot(&mut spot, &file, false).unwrap();
        let meta = index();
        assert_eq!(meta["settings"]["target"]["accuracy_of"], json!(told), "{algorithm}");
        assert_eq!(meta["settings"]["spot"].get("accuracy_of"), None, "{algorithm}: Theta before the setting refuses a file with a name it does not know there");
        if algorithm == "theta" {
            games.push((meta["game"].clone(), meta["fingerprint"].clone()));
        }
        let mut open = load_spot(&file, false, false, None).unwrap();
        assert_eq!((open.stops_by(), notes::file_info(&open).unwrap()["accuracy_of"].clone()), (told, json!(told)));
        let run = |s: &mut Spot| run_solver(s, 0.5, 10, None, None).unwrap().accuracy_of;
        assert_eq!(run(&mut open), told, "goes on as before");
        // The other rule by name, and the next file says that one.
        let other = if asked == Rule::Worst { Rule::Average } else { Rule::Worst };
        open.stop_by(Some(other));
        let now = if algorithm == "theta" { other } else { Rule::Average };
        assert_eq!(run(&mut open), now);
        save_spot(&mut open, &file, false).unwrap();
        assert_eq!(index()["settings"]["target"]["accuracy_of"], json!(now));
        assert_eq!(index()["settings"]["spot"].get("accuracy_of"), None, "{algorithm}, solved on");
    }
    assert!(games[0] == games[1] && games[0].1.is_string(), "the game does not know the rule: {games:?}");
}

/// The rule in a spot and its file changes with a solve, not with a call that names another one and iterates nothing: every operation that takes it.
#[test]
fn a_file_changes_its_rule_only_with_a_solve() {
    let d = theta_runtime::tempdir::TempDir::new("stop-rule-kept");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let a = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+", "ip_range": "QQ+", "max_iterations": 10, "accuracy_of": "mean gain"});
    let (mut spot, _) = build_and_solve(&crate::parse(&a).unwrap(), None).unwrap();
    save_spot(&mut spot, &file, false).unwrap();
    let says = |h: &str| {
        let again = d.join("again.theta").to_string_lossy().into_owned();
        save_spot(&mut get(h).unwrap().lock().unwrap(), &again, false).unwrap();
        file_rule(&again)
    };
    let model = json!({"name": "robot", "postflop": {"any": {"stab": 0.5, "cbet": 0.5, "lead": 0.5, "fold_to_bet": 0.4, "raise_vs_bet": 0.1, "fold_to_raise": 0.5, "reraise": 0.1}}});
    let nodelock = |n: u32| json!({"line": "check", "frequency": {"action": "check", "frequency": 0.5}, "max_iterations": n});
    type Op = fn(&Value) -> Result<Output, String>;
    let (lock, model_on): (Op, Op) = (lock::lock, as_model::run);
    let trust: Op = |a| exploit::call("postflop_trust", a).unwrap();
    let resolve: Op = |a| exploit::call("postflop_resolve", a).unwrap();
    for (what, op, args, solves) in [
        ("unlock, not solved", lock, json!({"line": "check", "unlock": true, "max_iterations": 0}), false),
        ("nodelock, not solved", lock, nodelock(0), false),
        ("undo, not solved", lock, json!({"undo": true, "max_iterations": 0}), false),
        ("trust off", trust, json!({}), false),
        ("solve on by nothing", resolve, json!({"max_iterations": 0}), false),
        ("a model, not solved", model_on, json!({"model": model, "player": "ip", "max_iterations": 0}), false),
        ("nodelock", lock, nodelock(5), true),
        ("solve on", resolve, json!({"max_iterations": 5}), true),
    ] {
        let h = register(None, load_spot(&file, false, false, None).unwrap());
        if what.starts_with("undo") {
            let mut first = nodelock(0);
            first["handle"] = json!(h);
            lock(&first).unwrap();
        }
        let mut args = args;
        (args["handle"], args["accuracy_of"]) = (json!(h), json!("largest gain"));
        op(&args).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(says(&h), if solves { "largest gain" } else { "mean gain" }, "{what}");
        spots().remove(&h);
    }
}

/// The same where a call starts the spot's count again: a solve against a model that iterates as often as the spot's own did, in every storage, for prizes
/// and with a variant of its own, and a trusted read with no iterations at all.
#[test]
fn a_count_that_starts_again_hides_no_solve_and_makes_none() {
    let d = theta_runtime::tempdir::TempDir::new("stop-rule-count");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    // (It leaves decisions free, so the answer to it is a solve.)
    let model = json!({"name": "b", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}});
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [40, 60], "other_stacks": [30]}});
    for more in [json!({}), json!({"low_memory": true}), json!({"storage": "compact"}), json!({"storage": "compact_avg"}), icm, json!({"cfr_variant": "pcfr+"})] {
        for (what, solves) in [("model", true), ("trust", false)] {
            // (A trusted read needs the averages in f32.)
            if what == "trust" && (more["low_memory"] == true || more["storage"].is_string()) {
                continue;
            }
            let mut a = json!({"board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40, "oop_range": "AA,KQ,JT,98s", "ip_range": "KK,99,QJs,A5s",
                               "bets": {"river": {"bet": [50, 100], "raise": [100]}}, "accuracy": 0, "max_iterations": 10, "threads": 1, "accuracy_of": "mean gain"});
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let (spot, _) = build_and_solve(&crate::parse(&a).unwrap(), None).unwrap();
            assert_eq!(spot.kept.iterations, 10);
            let h = register(None, spot);
            let run = if solves {
                let out = as_model::run(&json!({"handle": h, "player": "ip", "accuracy": 0, "max_iterations": 10, "accuracy_of": "largest gain", "model": model})).unwrap();
                out.json["run"].clone()
            } else {
                lock::lock(&json!({"handle": h, "line": "check", "frequency": {"action": "check", "frequency": 0.5}, "max_iterations": 0})).unwrap();
                exploit::call("postflop_trust", &json!({"handle": h, "trust": 0.5, "max_iterations": 0, "accuracy_of": "largest gain"})).unwrap().unwrap().json
            };
            let spot = get(&h).unwrap();
            let mut spot = spot.lock().unwrap();
            // What makes the case: the count says nothing of what ran.
            assert_eq!(spot.kept.iterations, if solves { 10 } else { 0 }, "{what} {more}: {run}");
            save_spot(&mut spot, &file, false).unwrap();
            assert_eq!(file_rule(&file), if solves { "largest gain" } else { "mean gain" }, "{what} {more}");
            drop(spot);
            spots().remove(&h);
        }
    }
}

fn file_rule(file: &str) -> Value {
    theta_postflop::save::Index::read(&mut std::fs::File::open(file).unwrap()).unwrap().meta["settings"]["target"]["accuracy_of"].clone()
}

/// A file of strategies goes into every storage, also the only one that fits, whatever storage they were solved in (fast packs are such files).
#[test]
fn strategies_open_where_only_compact_fits() {
    let d = theta_runtime::tempdir::TempDir::new("strategies-small");
    let bytes = |storage: &str| {
        let mut a = request(storage, "reduced", "none", "cpu");
        a.estimate_only = true;
        json!(build_and_solve(&a, None).unwrap().1)["estimate"]["memory_bytes"].as_f64().unwrap() / 1e6
    };
    let limit = (bytes("compact") + bytes("low_memory").min(bytes("16bit"))) / 2.0;
    for storage in STORAGES {
        let (mut spot, _) = build_and_solve(&request(storage, "reduced", "none", "cpu"), None).unwrap();
        let file = d.join(format!("{storage}.theta")).to_string_lossy().into_owned();
        save_spot(&mut spot, &file, true).unwrap();
        let index = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap();
        let built = index.built().unwrap();
        for (memory, want) in [(limit, "compact"), (1e6, if storage == "low_memory" { "low_memory" } else { "f32" })] {
            let mut a = opening::as_built(crate::parse(&index.settings()["spot"]).unwrap(), built);
            // (A storage the person asked for is kept where it fits.)
            a.storage = a.storage.map(|_| Asked::Named(Storage::F32));
            (a.memory_mb, a.threads) = (Some(memory), Some(1));
            let (mut open, _) = build_and_solve(&a, None).unwrap_or_else(|e| panic!("{storage}, {memory} MB: {e}"));
            open.engine.load_native(&file).unwrap_or_else(|e| panic!("{storage}, {memory} MB: {e}"));
            assert_eq!(open.engine.game(|g| g.storage().name()).unwrap(), want, "{storage}");
            let (then, now) = (measured(&spot), measured(&open));
            assert!((0..2).all(|p| (then.0[p] - now.0[p]).abs() < 0.5), "{storage} in {want}: {then:?}, {now:?}");
            // Saved exact from there, the file names the solve the strategies came from, not the one that opened them; twice over.
            let again = d.join("again.theta").to_string_lossy().into_owned();
            let names = |m: &Value| json!([m["storage"], m["averaging"], m["method"]["algorithm"], m["method"]["answer"]]);
            for _ in 0..2 {
                save_spot(&mut open, &again, false).unwrap();
                let i = theta_postflop::save::Index::read(&mut std::fs::File::open(&again).unwrap()).unwrap();
                assert_eq!((names(&i.meta), i.strategies_only()), (names(&index.meta), true), "{storage} in {want}");
                open.engine.load_native(&again).unwrap();
                assert_eq!(measured(&open), now, "{storage} in {want}");
            }
        }
    }
}

#[test]
fn every_spot_opens_as_it_was_saved_on_every_device() {
    let gpu = device::gpu_for_tests();
    let dir = theta_runtime::tempdir::TempDir::new("round-trip");
    let (mut wrong, mut met, mut cells) = (vec![], std::collections::BTreeSet::new(), 0);
    let mut note = |when: &str, cell: [&str; 3], what: &str, e: &str| match refusal(when, cell, gpu, e) {
        Some(i) => drop(met.insert(i)),
        None => wrong.push(format!("{what}, {when}: {e}")),
    };
    for storage in STORAGES {
        for tree in TREES {
            for bunching in BUNCHING {
                for solved_on in if gpu { &["cpu", "gpu"][..] } else { &["cpu"][..] } {
                    let from = format!("{storage}, {tree}, bunching {bunching}, solved on the {solved_on}");
                    let (mut spot, _) = match build_and_solve(&request(storage, tree, bunching, solved_on), None) {
                        Ok(s) => s,
                        Err(e) => {
                            note("solve", [storage, bunching, solved_on], &from, &e);
                            continue;
                        }
                    };
                    let want = read(&mut spot);
                    let shape = |s: &Spot| s.engine.game(|g| (g.storage().name(), g.is_isomorphic(), g.has_dead_rivers())).unwrap();
                    let built = shape(&spot);
                    assert_eq!(built.0, storage, "{from}");
                    let file = dir.join("spot.theta").to_string_lossy().into_owned();
                    save_spot(&mut spot, &file, false).unwrap();
                    // The spot that stays open, solved on by the CPU.
                    spot.device = Device::default();
                    let went_on = run_solver(&mut spot, 0.0, 10, None, None).map(|_| (read(&mut spot), measured(&spot)));
                    let went_on = went_on.unwrap_or_else(|e| panic!("{from}, never closed: {e}"));
                    for device in DEVICES {
                        let what = format!("{from}, opened for {device}");
                        let cell = [storage, bunching, device];
                        cells += 1;
                        let mut open = match load_native(&file, Some(Choice::read(device).unwrap())) {
                            Ok(s) => s,
                            Err(e) => {
                                note("open", cell, &what, &e);
                                continue;
                            }
                        };
                        if shape(&open) != built {
                            note("open", cell, &what, &format!("built {:?}, the file's was {built:?}", shape(&open)));
                        }
                        if read(&mut open) != want {
                            note("read", cell, &what, "other answers");
                        }
                        if let Err(e) = run_solver(&mut open, 0.0, 10, None, None) {
                            note("solve on", cell, &what, &e);
                            continue;
                        }
                        let (on_gpu, now) = (on_the_gpu_now(&open), measured(&open));
                        if !on_gpu && read(&mut open) != went_on.0 {
                            note("solve on", cell, &what, &format!("other answers than the spot never closed: {now:?} for {:?}", went_on.1));
                        }
                        let (ev, gain, _) = went_on.1;
                        if on_gpu && ((0..2).any(|p| (now.0[p] - ev[p]).abs() > gain + now.1) || now.1 > 2.0 * gain + 1.0 || now.2 != 0) {
                            note("solve on", cell, &what, &format!("too far from the CPU: {now:?} for {:?}", went_on.1));
                        }
                    }
                }
            }
        }
    }
    eprintln!("{cells} cells, GPU {gpu}");
    let stale: Vec<_> = (0..REFUSED.len()).filter(|i| !met.contains(i) && REFUSED[*i].4.is_none_or(|g| g == gpu)).map(|i| REFUSED[i]).collect();
    assert!(wrong.is_empty() && stale.is_empty(), "{} not on the list:\n{}\nlisted, not met: {stale:?}", wrong.len(), wrong.join("\n"));
}

/// A spot solved, nodelocked and solved again (0 iterations: not yet), by its handle.
fn nodelocked(storage: &str, tree: &str, solved_on: &str, how: &Value, iterations: u64) -> String {
    let (spot, _) = build_and_solve(&request(storage, tree, "none", solved_on), None).unwrap_or_else(|e| panic!("{storage}, {tree}, {solved_on}: {e}"));
    let handle = register(None, spot);
    let mut a = how.clone();
    a.as_object_mut().unwrap().extend(json!({"handle": handle, "max_iterations": iterations, "accuracy": 0.0}).as_object().unwrap().clone());
    lock(&a).unwrap_or_else(|e| panic!("{storage}, {tree}, {solved_on}, {how}: {e}"));
    handle
}

/// Nodelocks: a whole decision, half a range, one that treats suits differently (it writes the reduced tree out), solved again on the CPU or a GPU, or
/// saved before anything solved them. Opened for every device they are held, read as they were, and solved on to the bits of the spot never closed that
/// goes on on the same device. (A device against the CPU: `a_nodelocked_file_settles_where_the_cpu_does`. After a few iterations of a last iterate the two may stand
/// anywhere: an exploitability of 1.9 on one and 4.8 on the other, 2026-12-25.)
#[test]
fn nodelocked_spots_open_as_they_were_saved_on_every_device() {
    let gpu = device::gpu_for_tests();
    let dir = theta_runtime::tempdir::TempDir::new("round-trip-locks");
    let whole = json!({"line": "", "ranges": {"check": "QQ+,A5s,JTs", "bet 66": "AKs"}});
    let locks = [
        ("whole", whole.clone(), 20),
        ("partial", json!({"line": "c", "partial": true, "strategy": {"QQ": [0.25, 0.75], "T9s": [1.0, 0.0]}}), 20),
        ("one suit", json!({"line": "", "partial": true, "strategy": {"AcKc": [0.0, 1.0]}}), 20),
        ("not solved", whole, 0),
    ];
    let (mut cells, mut wrong) = (0, vec![]);
    let rows = |s: &Spot| s.kept.nodelocks.locked().iter().map(|p| s.engine.lock_at(p).unwrap().map(|l| format!("{l:?}"))).collect::<Vec<_>>();
    // (16 bits take no new nodelock on any device; one in a file: `a_nodelocked_f32_file_opens_in_16_bits_where_only_they_fit`.)
    for storage in ["f32", "low_memory", "compact", "compact_avg"] {
        for tree in TREES {
            for solved_on in if gpu { &["cpu", "gpu"][..] } else { &["cpu"][..] } {
                for (name, how, iterations) in &locks {
                    let from = format!("{storage}, {tree}, nodelock {name}, solved on the {solved_on}");
                    let handle = nodelocked(storage, tree, solved_on, how, *iterations);
                    let spot = get(&handle).unwrap();
                    let mut spot = spot.lock().unwrap();
                    if *solved_on == "gpu" && storage != "compact_avg" && !(on_the_gpu_now(&spot)) {
                        wrong.push(format!("{from}: not on the GPU: {:?}", spot.device.solve_note));
                    }
                    let (want, held, unsolved) = (read(&mut spot), rows(&spot), spot.kept.stale.clone());
                    assert!(held.len() == 1 && held[0].is_some() && unsolved.is_some() == (*iterations == 0), "{from}");
                    let file = dir.join("spot.theta").to_string_lossy().into_owned();
                    save_spot(&mut spot, &file, false).unwrap();
                    spot.device = Device::default();
                    run_solver(&mut spot, 0.0, 10, None, None).unwrap_or_else(|e| panic!("{from}, never closed: {e}"));
                    let on_the_cpu = (read(&mut spot), measured(&spot));
                    // The same solve once more, never closed, going on on the GPU.
                    let mut on_the_gpu = None;
                    for device in DEVICES {
                        let what = format!("{from}, opened for {device}");
                        cells += 1;
                        let mut open = match load_native(&file, Some(Choice::read(device).unwrap())) {
                            Ok(s) => s,
                            Err(e) => {
                                wrong.push(format!("{what}: {e}"));
                                continue;
                            }
                        };
                        if (&open.kept.nodelocks.locked(), rows(&open), &open.kept.stale) != (&spot.kept.nodelocks.locked(), held.clone(), &unsolved) {
                            wrong.push(format!("{what}: other nodelocks, or another word on whether they are solved: {:?}", open.kept.stale));
                        }
                        if read(&mut open) != want {
                            wrong.push(format!("{what}: other answers"));
                        }
                        if let Err(e) = run_solver(&mut open, 0.0, 10, None, None) {
                            if device != "gpu_only" || (gpu && storage != "compact_avg") {
                                wrong.push(format!("{what}: {e}"));
                            }
                            continue;
                        }
                        if rows(&open) != held {
                            wrong.push(format!("{what}, solved on: other nodelocks"));
                        }
                        let on_gpu = on_the_gpu_now(&open);
                        if !on_gpu && device == "gpu" && gpu && storage != "compact_avg" {
                            wrong.push(format!("{what}: not on the GPU: {:?}", open.device.solve_note));
                        }
                        let never_closed = if on_gpu {
                            on_the_gpu.get_or_insert_with(|| {
                                let handle = nodelocked(storage, tree, solved_on, how, *iterations);
                                let twin = get(&handle).unwrap();
                                let mut twin = twin.lock().unwrap();
                                assert!(read(&mut twin) == want, "{from}: the same solve twice, other answers");
                                twin.device = open.device.clone();
                                run_solver(&mut twin, 0.0, 10, None, None).unwrap_or_else(|e| panic!("{from}, never closed, on the GPU: {e}"));
                                assert!(twin.device.solve_note.is_none(), "{from}: {:?}", twin.device.solve_note);
                                let end = (read(&mut twin), measured(&twin));
                                drop(twin);
                                spots().remove(&handle);
                                end
                            })
                        } else {
                            &on_the_cpu
                        };
                        if read(&mut open) != never_closed.0 {
                            wrong.push(format!("{what}, on the GPU {on_gpu}: solved on to {:?}, never closed {:?}", measured(&open), never_closed.1));
                        }
                    }
                    drop(spot);
                    spots().remove(&handle);
                }
            }
        }
    }
    eprintln!("{cells} nodelocked cells, GPU {gpu}");
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// A 16-bit file of a GPU holds the reduced tree (since 2026-12-25; the full one before), as one of the CPU does. Opened for the CPU and for the GPU it goes on, on each, to the bits of the
/// same spot never closed that goes on there. The matrix above asks the first of the two only; of a GPU it asks that it comes near the CPU. (16 bits take no new nodelock on any device: said so, the spot untouched,
/// before the file and after.)
#[test]
fn a_reduced_16_bit_file_goes_on_to_the_bit_on_the_cpu_and_on_a_gpu() {
    let gpu = device::gpu_for_tests();
    let dir = theta_runtime::tempdir::TempDir::new("round-trip-16bit");
    let file = dir.join("spot.theta").to_string_lossy().into_owned();
    let devices = if gpu { &["cpu", "gpu"][..] } else { &["cpu"][..] };
    let refused = |spot: Spot| {
        let handle = register(None, spot);
        let before = read(&mut get(&handle).unwrap().lock().unwrap());
        let e = lock(&json!({"handle": handle, "line": "", "ranges": {"check": "QQ+,A5s,JTs", "bet 66": "AKs"}, "max_iterations": 10})).map(|_| ()).unwrap_err();
        assert!(e.contains("16bit cannot be nodelocked"), "{e}");
        assert_eq!(read(&mut get(&handle).unwrap().lock().unwrap()), before, "a refused nodelock changed the spot");
        spots().remove(&handle);
    };
    let mut cells = 0;
    for tree in TREES {
        for bunching in ["none", "marginal"] {
            for &solved_on in devices {
                let solve = || {
                    let (spot, _) = build_and_solve(&request("16bit", tree, bunching, solved_on), None).unwrap();
                    assert_eq!(on_the_gpu_now(&spot), solved_on == "gpu", "{:?}", spot.device.solve_note);
                    spot
                };
                let from = format!("{tree}, bunching {bunching}, solved on the {solved_on}");
                let mut spot = solve();
                let shape = |s: &Spot| s.engine.game(|g| (g.storage().name(), g.is_isomorphic(), g.has_dead_rivers())).unwrap();
                let built = shape(&spot);
                // (No suits to tie on the rainbow board: its tree is reduced by its rivers alone, unless `THETA_DEAD_RIVERS` turns that off or bunching builds them out.)
                let dead = tree == "dead rivers";
                assert!(built.0 == "16bit" && (dead || built.1 == (tree == "reduced")) && (dead || !built.2), "{from}: {built:?}");
                if dead && bunching == "none" && theta_runtime::environment::DEAD_RIVERS.get().is_none() {
                    assert!(built.1 && built.2, "{from}: {built:?}");
                }
                save_spot(&mut spot, &file, false).unwrap();
                let index = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap();
                assert_eq!(index.meta["isomorphic"], json!(built.1), "{from}");
                let want = read(&mut spot);
                refused(spot);
                for &device in devices {
                    let what = format!("{from}, opened for the {device}");
                    cells += 1;
                    let mut open = load_native(&file, Some(Choice::read(device).unwrap())).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert_eq!(shape(&open), built, "{what}");
                    assert!(read(&mut open) == want, "{what}: other answers");
                    run_solver(&mut open, 0.0, 10, None, None).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert_eq!(on_the_gpu_now(&open), device == "gpu", "{what}: {:?}", open.device.solve_note);
                    assert_eq!(shape(&open), built, "{what}, solved on");
                    // The same solve, never closed.
                    let mut twin = solve();
                    assert!(read(&mut twin) == want, "{from}: the same solve twice, other answers");
                    twin.device = open.device.clone();
                    run_solver(&mut twin, 0.0, 10, None, None).unwrap_or_else(|e| panic!("{what}, never closed: {e}"));
                    assert!(read(&mut open) == read(&mut twin), "{what}: solved on to {:?}, never closed {:?}", measured(&open), measured(&twin));
                    assert_eq!(measured(&open).2, 0, "{what}: twins apart");
                    refused(open);
                }
            }
        }
    }
    eprintln!("{cells} cells in 16 bits, GPU {gpu}");
}

/// A nodelocked f32 file where f32 does not fit the memory and 16 bits do: it opens in 16 bits with its nodelocks held, the answer says so, and it goes on on the CPU, for `gpu` with the
/// reason and for `gpu_only` not at all. (Until 2026-12-25 nothing said it.)
#[test]
fn a_nodelocked_f32_file_opens_in_16_bits_where_only_they_fit() {
    let gpu = device::gpu_for_tests();
    let dir = theta_runtime::tempdir::TempDir::new("locked-16bit");
    let file = dir.join("spot.theta").to_string_lossy().into_owned();
    let bytes = |storage: &str| {
        let mut a = request(storage, "reduced", "none", "cpu");
        a.estimate_only = true;
        json!(build_and_solve(&a, None).unwrap().1)["estimate"]["memory_bytes"].as_f64().unwrap() / 1e6
    };
    let between = (bytes("f32") + bytes("16bit")) / 2.0;
    let handle = nodelocked("f32", "reduced", "cpu", &json!({"line": "", "ranges": {"check": "QQ+,A5s,JTs", "bet 66": "AKs"}}), 40);
    let spot = get(&handle).unwrap();
    let mut spot = spot.lock().unwrap();
    save_spot(&mut spot, &file, false).unwrap();
    let (held, then) = (format!("{:?}", spot.engine.lock_at("r:0").unwrap().unwrap()), measured(&spot));
    run_solver(&mut spot, 0.0, 100, None, None).unwrap();
    let never_closed = measured(&spot);
    for device in ["cpu", "gpu", "gpu_only"] {
        let mut open = opening::open(&file, own(json!({"device": device, "memory_mb": between, "threads": 1})), opening::Take::All).unwrap_or_else(|e| panic!("{device}: {e}"));
        assert_eq!(open.engine.game(|g| g.storage().name()).unwrap(), "16bit", "{device}");
        let out = results_json(&open);
        let note = out["storage_note"].as_str().unwrap();
        // Saved again it names the change, with the iteration.
        let again = dir.join("again.theta").to_string_lossy().into_owned();
        save_spot(&mut open, &again, false).unwrap();
        let change = theta_postflop::save::Index::read(&mut std::fs::File::open(&again).unwrap()).unwrap().meta["changes"][0].clone();
        assert_eq!((&change["what"], &change["from"], &change["to"], &change["at_iteration"]), (&json!("storage"), &json!("f32"), &json!("16bit"), &json!(open.kept.iterations)), "{change}");
        assert!(results_text(&open, "x").contains(note) && note.contains("solved in storage f32 and opened in 16bit") && note.contains("nodelocks hold"), "{device}: {note}");
        let is_held = |s: &Spot| assert_eq!((&s.kept.nodelocks.locked(), format!("{:?}", s.engine.lock_at("r:0").unwrap().unwrap())), (&spot.kept.nodelocks.locked(), held.clone()), "{device}");
        is_held(&open);
        let now = measured(&open);
        assert!((0..2).all(|p| (now.0[p] - then.0[p]).abs() < 0.01) && (now.1 - then.1).abs() < 0.01, "{device}: {now:?} for {then:?}");
        let went = run_solver(&mut open, 0.0, 100, None, None);
        is_held(&open);
        if device == "gpu_only" {
            let e = went.unwrap_err();
            assert!(e.contains("gpu_only") && (!gpu || e.contains("over the memory limit")), "{e}");
            continue;
        }
        went.unwrap_or_else(|e| panic!("{device}: {e}"));
        let why = open.device.solve_note.clone().or(open.device.note.clone()).unwrap_or_default();
        // (The GPU's working rows do not fit there either, and that is asked first.)
        assert!(device == "cpu" || !gpu || why.contains("over the memory limit"), "{device}: {why}");
        let now = measured(&open);
        assert!((0..2).all(|p| (now.0[p] - never_closed.0[p]).abs() < now.1 + never_closed.1) && now.1 < then.1, "{device}: {now:?}, in f32 never closed {never_closed:?}");
    }
    // With the memory for it the kernel itself refuses the nodelock, and the CPU solves on.
    if gpu {
        let mut open = opening::open(&file, own(json!({"device": "cpu", "memory_mb": between, "threads": 1})), opening::Take::All).unwrap();
        open.device = Device { gpu: true, ..Device::default() };
        run_solver(&mut open, 0.0, 10, None, None).unwrap();
        assert!(open.device.solve_note.as_deref().is_some_and(|n| n.contains("16bit cannot be nodelocked")), "{:?}", open.device.solve_note);
    }
    // Where f32 fits nothing is said.
    let open = load_native(&file, Some(Wanted::Cpu)).unwrap();
    assert!(results_json(&open).get("storage_note").is_none());
    drop(spot);
    spots().remove(&handle);
}

/// Exact bunching needs the full tree on every GPU, so a reduced file is written out in full when it goes on there, the two held for a moment; nodelocked
/// before that, it is counted so (`device::choose_again`, `Again::beside`) and still goes on on the GPU, for who asks for it and where `auto` measured it.
#[test]
fn a_reduced_file_with_exact_bunching_is_nodelocked_and_goes_on_on_the_gpu() {
    let gpu = device::gpu_for_tests();
    let dir = theta_runtime::tempdir::TempDir::new("exact-locked");
    let file = dir.join("spot.theta").to_string_lossy().into_owned();
    let (mut spot, _) = build_and_solve(&request("f32", "reduced", "exact", "cpu"), None).unwrap();
    assert!(spot.engine.is_isomorphic().unwrap());
    save_spot(&mut spot, &file, false).unwrap();
    // Every hand's mix is the same in every suit: the tree may stay reduced.
    let how = json!({"line": "", "strategy": {"all": [0.5, 0.5]}, "max_iterations": 0});
    let solved_on = |device: &str, limit: Option<f64>| {
        let handle = register(None, opening::open(&file, own(json!({"device": device, "threads": 1, "memory_mb": limit})), opening::Take::All).unwrap());
        let mut a = how.clone();
        a["handle"] = json!(handle);
        lock(&a).unwrap();
        let open = get(&handle).unwrap();
        let mut open = open.lock().unwrap();
        assert!(open.engine.is_isomorphic().unwrap(), "{device}: the nodelock wrote the tree out");
        let held = format!("{:?}", open.engine.lock_at("r:0").unwrap().unwrap());
        let beside = open.device.again.beside;
        run_solver(&mut open, 0.0, 200, None, None).unwrap();
        let now = (on_the_gpu_now(&open), open.engine.is_isomorphic().unwrap(), format!("{:?}", open.engine.lock_at("r:0").unwrap().unwrap()) == held);
        let (value, note) = (measured(&open), open.device.solve_note.clone().or(open.device.current().note.clone()).unwrap_or_default());
        drop(open);
        spots().remove(&handle);
        (now, value, beside, note)
    };
    let (now, cpu, ..) = solved_on("cpu", None);
    assert_eq!(now, (false, true, true));
    // (Of these two classes only: other tests run beside this one.)
    let class = |more: &str| format!("solve/2/turn/small/chipev/exact/f32{more}");
    let table = json!({(class("")): "gpu", (class("+locked")): "gpu"});
    for device in ["gpu", "auto"] {
        let (now, there, beside, note) = theta_runtime::tuning::with_override("device", table.clone(), || solved_on(device, None));
        assert_eq!(now, (gpu, !gpu, true), "{device}: on the GPU, reduced, held: {note}");
        assert!(beside > 0 || !gpu, "{device}: the reduced tree is not counted beside the full one");
        assert!((0..2).all(|p| (cpu.0[p] - there.0[p]).abs() < cpu.1 + there.1) && there.1 < 0.5, "{device}: {there:?}, the CPU {cpu:?}");
    }
}

/// A nodelocked file solved on until it is settled, on a GPU and on the CPU: both come to the locked game's value. (Of two solves each EV is within its own gains of
/// it. A last iterate jumps: it may take the first of several checks that is good.)
#[test]
fn a_nodelocked_file_settles_where_the_cpu_does() {
    let gpu = device::gpu_for_tests();
    let dir = theta_runtime::tempdir::TempDir::new("settled-locks");
    let file = dir.join("spot.theta").to_string_lossy().into_owned();
    // (One suit's nodelock would write the reduced tree out.)
    let (one_suit, every_suit) = (json!({"line": "", "partial": true, "strategy": {"AcKc": [0.0, 1.0]}}), json!({"line": "", "partial": true, "strategy": {"AKs": [0.0, 1.0]}}));
    let mut wrong = vec![];
    for (storage, bar) in [("f32", 0.1), ("low_memory", 1.0), ("compact", 1.5)] {
        for tree in TREES {
            let handle = nodelocked(storage, tree, "cpu", if tree == "reduced" { &every_suit } else { &one_suit }, 20);
            save_spot(&mut get(&handle).unwrap().lock().unwrap(), &file, false).unwrap();
            spots().remove(&handle);
            let settle = |device: &str| {
                let mut open = load_native(&file, Some(Choice::read(device).unwrap())).unwrap();
                run_solver(&mut open, 0.0, 300, None, None).unwrap();
                for _ in 0..10 {
                    if measured(&open).1 <= bar {
                        break;
                    }
                    run_solver(&mut open, 0.0, 10, None, None).unwrap();
                }
                assert_eq!(on_the_gpu_now(&open), gpu && device == "gpu", "{storage}, {tree}: {:?}", open.device.solve_note);
                measured(&open)
            };
            let (cpu, there) = (settle("cpu"), settle("gpu"));
            eprintln!("settled {storage}, {tree}: the CPU {cpu:?}, for the GPU {there:?}");
            if cpu.1 > bar || there.1 > bar || (0..2).any(|p| (cpu.0[p] - there.0[p]).abs() > cpu.1 + there.1) {
                wrong.push(format!("{storage}, {tree}: the CPU {cpu:?}, for the GPU {there:?} (bar {bar})"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A trusted read (`postflop_trust`) goes through a file with the free villain's own rows: read and solved on to the bit; a small file keeps
/// it too. A ladder's private copy is such a file: until 2026-12-25 its steps were solved without the read.
#[test]
fn a_trusted_read_is_in_the_file() {
    let d = theta_runtime::tempdir::TempDir::new("trusted-read");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    for (tree, bunching, hero, icm) in [("reduced", "none", "oop", false), ("full", "none", "ip", false), ("dead rivers", "none", "oop", false), ("reduced", "separable", "ip", false), ("reduced", "none", "oop", true)] {
        let what = format!("{tree}, bunching {bunching}, {hero} trusts, icm {icm}");
        let mut a = request("f32", tree, bunching, "cpu");
        if icm {
            let of: SolveArgs = crate::parse(&json!({"board": a.board, "pot": a.pot, "ante": 0, "stack": a.stack, "oop_range": a.oop_range, "ip_range": a.ip_range,
                "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 900], "other_stacks": [400]}})).unwrap();
            (a.equity, a.table) = (of.equity, of.table);
        }
        let (spot, _) = build_and_solve(&a, None).unwrap();
        let handle = register(None, spot);
        let line = if hero == "oop" { "check" } else { "" };
        lock(&json!({"handle": handle, "line": line, "strategy": {"all": [1, 3]}, "max_iterations": 0})).unwrap();
        exploit::call("postflop_trust", &json!({"handle": handle, "trust": 0.3, "hero": hero, "accuracy": 0, "max_iterations": 20})).unwrap().unwrap();
        let spot = get(&handle).unwrap();
        let mut spot = spot.lock().unwrap();
        let all = |s: &mut Spot| (read(s), format!("{:?} {:?}", s.engine.trust().unwrap(), s.engine.trust_readout(1).unwrap()));
        let saved = save_spot(&mut spot, &file, false).unwrap();
        assert!(saved.warnings.is_none() && spot.spillable(), "{what}: {:?}", saved.warnings);
        let mut open = load_native(&file, None).unwrap();
        assert_eq!(all(&mut open), all(&mut spot), "{what}");
        // Whatever the problem is made of (`Game::hash_problem` names every part): a new part that is in no file shows here.
        let problem = |s: &Spot| s.engine.game(|g| g.problem_fingerprint()).unwrap();
        // (It counts bunching weights and payoff tables by where they lie in memory.)
        assert!(icm || bunching != "none" || problem(&open) == problem(&spot), "{what}: something of the spot is not in its file");
        run_solver(&mut spot, 0.0, 10, None, None).unwrap();
        run_solver(&mut open, 0.0, 10, None, None).unwrap();
        assert_eq!(all(&mut open), all(&mut spot), "{what}, solved on");
        run_solver(&mut spot, 0.0, 300, None, None).unwrap();
        // Written small: the same read, and the same accuracy to the file's rounding.
        save_spot(&mut spot, &file, true).unwrap();
        let mut small = load_native(&file, None).unwrap();
        assert_eq!(small.engine.trust().unwrap(), spot.engine.trust().unwrap(), "{what}");
        let pct = |s: &mut Spot| 100.0 * spot_results(s).unwrap().exploitability / s.scale;
        let same = |a: f64, b: f64| assert!((a - b).abs() < 0.01, "{what}: {a} % small, {b} % open");
        same(pct(&mut small), pct(&mut spot));
        drop(spot);
        // A step of a tenth of a point is next to nothing.
        let r = ladder::call("postflop_ladder", &json!({"handle": handle, "line": "check, bet 66", "leak": "overfold", "steps": [0.1], "accuracy": 0, "max_iterations": 100, "save_to": d.join("steps").to_string_lossy()})).unwrap().unwrap();
        let moved = r.json["rows"][0]["change"]["oop"].as_f64().unwrap();
        assert!(moved.abs() < 0.1, "{what}: a step of 0.1 points moved the game value by {moved}");
        assert!(r.json.get("warnings").is_none());
        let step = &r.json["rows"][0];
        same(pct(&mut load_native(step["file"].as_str().unwrap(), None).unwrap()), step["run"]["exploitability_pct"].as_f64().unwrap());
        // A bonus set after the read: the open spot says it is not solved with it, and is measured as its file.
        let set = incentives(&json!({"handle": handle, "line": "", "incentives": {"bet 66": 60}})).unwrap().json;
        assert!(set["stale"].is_string(), "{set}");
        let spot = get(&handle).unwrap();
        let mut spot = spot.lock().unwrap();
        save_spot(&mut spot, &file, false).unwrap();
        let shown = 100.0 * spot.results.exploitability / spot.scale;
        same(pct(&mut load_native(&file, None).unwrap()), shown);
        drop(spot);
        spots().remove(&handle);
    }
}

/// Hands that do not learn (Pio's `combo_lock_node`, kept in a `.cfr`) and a solve by Pio's algorithms, through a `.theta`.
#[test]
fn what_a_cfr_and_pios_algorithms_hold_goes_through_a_file() {
    let d = theta_runtime::tempdir::TempDir::new("frozen");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let (mut spot, _) = build_and_solve(&request("f32", "full", "none", "cpu"), None).unwrap();
    spot.engine.game(|g| {
        let theta_postflop::tree::Node::Action(a) = &mut g.root else { panic!() };
        let hands = g.t.hands[0].len();
        a.set_frozen(Some((0..hands).map(|h| h % 3 == 0).collect()));
        // (As the command does.)
        theta_postflop::locks::play_the_average(g);
    })
    .unwrap();
    save_spot(&mut spot, &at("frozen.theta"), false).unwrap();
    let mut open = load_native(&at("frozen.theta"), None).unwrap();
    assert_eq!(open.engine.game(|g| g.problem_fingerprint()).unwrap(), spot.engine.game(|g| g.problem_fingerprint()).unwrap());
    for s in [&mut spot, &mut open] {
        run_solver(s, 0.0, 10, None, None).unwrap();
    }
    assert_eq!(read(&mut open), read(&mut spot));
    for algorithm in ["pio_cfr", "original_pio", "v4_large", "v4_small", "auto"] {
        let mut a = request("f32", "full", "none", "cpu");
        (a.algorithm, a.storage, a.low_memory, a.isomorphic) = (Some(Choice::read(algorithm).unwrap()), None, None, None);
        let (mut spot, _) = build_and_solve(&a, None).unwrap();
        let saved = save_spot(&mut spot, &at("pio.theta"), false).unwrap();
        let mut open = load_native(&at("pio.theta"), None).unwrap();
        let shown = |s: &Spot| format!("{:?}", s.results);
        assert_eq!(shown(&open), shown(&spot), "{algorithm}");
        // The v4 algorithms go on with counters of their own, which no file holds: said.
        assert_eq!(saved.warnings.is_some(), !algorithm.contains("pio"), "{algorithm}: {:?}", saved.warnings);
        if saved.warnings.is_some() {
            continue;
        }
        for s in [&mut spot, &mut open] {
            run_solver(s, 0.0, 10, None, None).unwrap();
        }
        assert_eq!(shown(&open), shown(&spot), "{algorithm}, solved on");
    }
}

/// Everything a file names by its line comes back to the same decision on a later street that faces a bet, too: the engine's operations count a bet over
/// all streets (river: b62, b92), the actions count it on the street (32, 62), and b62 is in both. Until 2026-12-26 a bonus on the first was a file that did
/// not open, and one on the second came back on the first.
#[test]
fn a_line_names_the_same_decision_on_a_later_street() {
    let d = theta_runtime::tempdir::TempDir::new("later-street");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let a: SolveArgs = crate::parse(&json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 600, "oop_range": "QQ+,AKs,A5s", "ip_range": "QQ+,AKs", "bets": {"turn": {"bet": "30"}, "river": {"bet": "20,38.75"}},
        "max_iterations": 10, "accuracy": 0, "threads": 1, "device": "cpu"})).unwrap();
    for size in ["b62", "b92"] {
        let handle = register(None, build_and_solve(&a, None).unwrap().0);
        let line = format!("r:0:b30:c:3c:{size}");
        incentives(&json!({"handle": handle, "line": line, "incentives": [5, 0, 0]})).unwrap();
        lock(&json!({"handle": handle, "line": format!("{line}:c"), "strategy": {}, "max_iterations": 0})).unwrap_err(); // (A call ends it: no decision.)
        lock(&json!({"handle": handle, "line": "r:0:b30:c:3c", "ranges": {"check": "QQ+"}, "partial": true, "max_iterations": 0})).unwrap();
        let spot = get(&handle).unwrap();
        let mut spot = spot.lock().unwrap();
        save_spot(&mut spot, &file, false).unwrap();
        let open = load_native(&file, None).unwrap();
        assert_eq!((&open.nodelocks.incentives, &open.kept.nodelocks.locked()), (&spot.nodelocks.incentives, &spot.kept.nodelocks.locked()));
        assert_eq!((open.nodelocks.incentives.as_slice(), open.engine.incentives_at(&line).unwrap()), (&[line][..], Some(vec![5.0, 0.0, 0.0])));
        assert_eq!(open.engine.game(|g| g.problem_fingerprint()).unwrap(), spot.engine.game(|g| g.problem_fingerprint()).unwrap());
        let meta = theta_postflop::save::Index::read(&mut std::fs::File::open(&file).unwrap()).unwrap();
        let on_the_street = if size == "b62" { "b32" } else { "b62" };
        assert_eq!((&meta.meta["incentives"][0]["line"], &meta.settings()["locked"]), (&json!(format!("b30-c-/3c-{on_the_street}")), &json!(["b30-c-/3c"])));
        drop(spot);
        spots().remove(&handle);
    }
}

/// Bonuses on actions (`postflop_incentives`) go through a file, a spot set aside and a ladder's copy: listed, and solved on to the bit.
#[test]
fn incentives_are_in_the_file() {
    let d = theta_runtime::tempdir::TempDir::new("incentives");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    for (storage, tree) in [("f32", "reduced"), ("f32", "full"), ("f32", "dead rivers"), ("low_memory", "reduced"), ("compact", "reduced")] {
        for solved in [true, false] {
            let what = format!("{storage}, {tree}, solved with them {solved}");
            let (spot, _) = build_and_solve(&request(storage, tree, "none", "cpu"), None).unwrap();
            let handle = register(None, spot);
            let bonus = |line: &str, all: bool| incentives(&json!({"handle": handle, "line": line, "incentives": {"bet 66": 60}, "all_runouts": all})).unwrap().json["incentives"].clone();
            bonus("", false);
            let set = bonus("check, bet 66, call, 7c, check", true);
            assert!(set.as_array().unwrap().len() > 2, "{what}: {set}");
            let spot = get(&handle).unwrap();
            let mut spot = spot.lock().unwrap();
            if solved {
                run_solver(&mut spot, 0.0, 10, None, None).unwrap();
            }
            let saved = save_spot(&mut spot, &file, false).unwrap();
            assert!(saved.warnings.is_none() && spot.spillable(), "{what}");
            let mut open = load_native(&file, None).unwrap();
            let listed = |s: &Spot| {
                let mut l = lock::incentive_list(s).as_array().unwrap().iter().map(|x| x.to_string()).collect::<Vec<_>>();
                l.sort();
                l
            };
            assert_eq!((listed(&open), &open.kept.stale), (listed(&spot), &spot.kept.stale), "{what}");
            assert_eq!(read(&mut open), read(&mut spot), "{what}");
            assert_eq!(open.engine.game(|g| g.problem_fingerprint()).unwrap(), spot.engine.game(|g| g.problem_fingerprint()).unwrap(), "{what}");
            run_solver(&mut spot, 0.0, 10, None, None).unwrap();
            run_solver(&mut open, 0.0, 10, None, None).unwrap();
            assert_eq!(read(&mut open), read(&mut spot), "{what}: solved on");
            drop(spot);
            spots().remove(&handle);
        }
    }
    // Pio's format has no place for them.
    let (mut spot, _) = build_and_solve(&request("f32", "full", "none", "cpu"), None).unwrap();
    lock::door::bonus(&mut spot, "r:0", Some(vec![0.0, 60.0])).unwrap();
    let saved = save_spot(&mut spot, &d.join("spot.cfr").to_string_lossy(), false).unwrap();
    assert!(saved.warnings.unwrap()[0].contains("bonuses"));
}

/// A small file nodelocked and solved on is a solve again, also where the clock, which goes back at a nodelock, comes to the file's own iteration.
#[test]
fn strategies_solved_on_after_a_nodelock_are_no_longer_strategies_only() {
    let d = theta_runtime::tempdir::TempDir::new("strategies-locked");
    let (small, again) = (d.join("small.theta").to_string_lossy().into_owned(), d.join("again.theta").to_string_lossy().into_owned());
    let (mut spot, _) = build_and_solve(&request("f32", "reduced", "none", "cpu"), None).unwrap();
    save_spot(&mut spot, &small, true).unwrap();
    let handle = register(None, load_native(&small, None).unwrap());
    lock(&json!({"handle": handle, "line": "", "ranges": {"check": "QQ+,A5s,JTs", "bet 66": "AKs"}, "max_iterations": 0})).unwrap();
    let open = get(&handle).unwrap();
    let mut open = open.lock().unwrap();
    let index = |open: &mut Spot| {
        save_spot(open, &again, false).unwrap();
        theta_postflop::save::Index::read(&mut std::fs::File::open(&again).unwrap()).unwrap()
    };
    assert!(index(&mut open).strategies_only(), "nothing solved yet");
    assert!(run_solver(&mut open, 0.0, 20, None, None).unwrap_err().contains("strategies only"));
    // The solve cache's answer goes on from the start by itself, to the file's own count of iterations.
    open.from_cache = true;
    run_solver(&mut open, 0.0, 20, None, None).unwrap();
    let i = index(&mut open);
    assert_eq!((i.meta["iteration"].as_u64(), i.strategies_only()), (Some(20), false), "{}", i.meta);
}

/// A full file whose regrets do not fit: refused with what it takes and what fits, and opened to study it is a file of strategies in every
/// storage, as if it had been saved small. The file stays the full solve.
#[test]
fn a_full_file_opens_to_study_where_its_regrets_do_not_fit() {
    let d = theta_runtime::tempdir::TempDir::new("to-study");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let bytes = |storage: &str| {
        let mut a = request(storage, "reduced", "none", "cpu");
        a.estimate_only = true;
        json!(build_and_solve(&a, None).unwrap().1)["estimate"]["memory_bytes"].as_f64().unwrap() / 1e6
    };
    let little = (bytes("compact") + bytes("16bit").min(bytes("low_memory"))) / 2.0;
    for storage in STORAGES {
        let (mut spot, _) = build_and_solve(&request(storage, "reduced", "marginal", "cpu"), None).unwrap();
        let (full, small) = (at("full.theta"), at("small.theta"));
        save_spot(&mut spot, &full, false).unwrap();
        save_spot(&mut spot, &small, true).unwrap();
        let own = |mb: f64| opening::own(json!({"memory_mb": mb, "threads": 1}));
        if ["f32", "16bit", "compact_avg"].contains(&storage) {
            let e = opening::open(&full, own(little), opening::Take::All).err().unwrap();
            assert!(e.contains(" MB in 16bit, more than the memory limit") && e.contains("contents \"strategy\"") && !e.contains("fewer bet sizes"), "{storage}: {e}");
            let f = theta_runtime::fault::of(&e).unwrap();
            assert_eq!((f.code, f.field.as_deref()), (theta_runtime::fault::Code::Memory, Some("contents")));
            // Not offered where they do not fit either.
            assert!(!opening::open(&full, own(0.5), opening::Take::All).err().unwrap().contains("contents"), "{storage}");
        }
        let before = std::fs::read(&full).unwrap();
        for memory in [little, 1e6] {
            let what = format!("{storage} with {memory} MB");
            let mut study = opening::open(&full, own(memory), opening::Take::Strategies).unwrap_or_else(|e| panic!("{what}: {e}"));
            let mut as_small = opening::open(&small, own(memory), opening::Take::All).unwrap();
            let name = |s: &Spot| s.engine.game(|g| g.storage().name()).unwrap();
            assert_eq!(name(&study), name(&as_small), "{what}");
            // (The 8 bits of compact round the strategies of either once more.)
            let (x, y) = (measured(&study), measured(&as_small));
            assert!((0..2).all(|p| (x.0[p] - y.0[p]).abs() < 0.02) && (x.1 - y.1).abs() < 0.1, "{what}: {x:?}, saved small {y:?}");
            assert_eq!(notes::file_info(&study).unwrap()["contents"], "strategy");
            assert!(notes::file_info(&study).unwrap()["notes"].to_string().contains("opened to study"), "{what}");
            assert!(may_solve_on(&study, 20).unwrap_err().contains("strategies only"), "{what}");
            assert!(read(&mut study).len() > 1000 && read(&mut as_small).len() > 1000);
            assert!(save_spot(&mut study, &full, false).unwrap_err().contains("another name"), "{what}");
            save_spot(&mut study, &at("again.theta"), false).unwrap();
            assert!(theta_postflop::save::Index::read(&mut std::fs::File::open(at("again.theta")).unwrap()).unwrap().strategies_only(), "{what}");
        }
        assert!(before == std::fs::read(&full).unwrap(), "{storage}: the file was changed");
    }
}

/// A file kept open by its name is read again when it was written again; the answer says so once.
#[test]
fn a_file_written_again_is_read_again() {
    let d = theta_runtime::tempdir::TempDir::new("written-again");
    // (A .cfr and the settings beside it: parked, no operation opens one by its name.)
    for name in ["spot.theta"] {
        let file = d.join(name).to_string_lossy().into_owned();
        let look = || {
            let n = node(&json!({"file": file, "line": ""})).unwrap().json;
            (n["results"]["exploitability"].as_f64().unwrap(), n["file_notes"].to_string().contains("read again"))
        };
        let mut a = request("f32", "reduced", "none", "cpu");
        let mut write = |iterations: u64| {
            a.max_iterations = Some(iterations);
            let mut spot = build_and_solve(&a, None).unwrap().0;
            save_spot(&mut spot, &file, false).unwrap();
            spot.results.exploitability
        };
        let first = write(20);
        assert!((look().0 - first).abs() < 0.01 && !look().1, "{name}");
        let second = write(60);
        assert!((first - second).abs() > 0.05, "{first} {second}");
        let (now, said) = look();
        assert!((now - second).abs() < 0.01 && said, "{name}: {now}, the file has {second}, before {first}");
        assert_eq!(look().0, now);
        // Gone: as it was opened.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(look().0, now, "{name}");
        spots().remove(&format!("file:{file}"));
    }
}

/// Nodelocks through a `.cfr`: a whole decision, part of a range, a frequency, below a card. They bind again, the numbers are the spot's to the file's 16 bits, and a solve
/// that goes on keeps them. An older file does not name the hands: the whole decision, said. Pio's own locks come back too.
#[test]
fn nodelocks_come_back_from_a_cfr() {
    let d = theta_runtime::tempdir::TempDir::new("cfr-locks");
    let file = d.join("x.cfr").to_string_lossy().into_owned();
    for (name, how) in [
        ("whole", json!({"line": "", "ranges": {"check": "QQ+,A5s,JTs", "bet 66": "AKs"}})),
        ("partial", json!({"line": "c", "partial": true, "strategy": {"QQ": [0.25, 0.75], "T9s": [1.0, 0.0]}})),
        ("frequency", json!({"line": "", "frequency": {"action": "bet 66", "frequency": 0.3}})),
        ("below a card", json!({"line": "check, check, 7c", "partial": true, "strategy": {"AKs": [0.0, 1.0]}})),
    ] {
        let h = nodelocked("f32", "reduced", "cpu", &how, 200);
        let spot = get(&h).unwrap();
        let mut spot = spot.lock().unwrap();
        save_spot(&mut spot, &file, false).unwrap();
        let mut open = load_spot(&file, false, false, None).unwrap();
        let near = |a: &Spot, b: &Spot, by: f64| (a.results.exploitability - b.results.exploitability).abs() < by;
        let held = |s: &Spot| s.engine.lock_at(&spot.kept.nodelocks.locked()[0]).unwrap().unwrap();
        let (was, is) = (held(&spot), held(&open));
        assert_eq!((&was.1, &open.kept.nodelocks.locked(), &open.nodelocks.guessed), (&is.1, &spot.kept.nodelocks.locked(), &None), "{name}");
        // (The rows of the hands left free say nothing.)
        assert!(was.0.iter().zip(&is.0).all(|(a, b)| (0..NUM_COMBOS).filter(|&i| was.1[i]).all(|i| (a[i] - b[i]).abs() < 1e-3)), "{name}");
        assert!(near(&open, &spot, 0.01), "{name}: {} for {}", open.results.exploitability, spot.results.exploitability);
        run_solver(&mut open, 0.0, 200, None, None).unwrap();
        assert!(near(&open, &spot, 0.2) && held(&open).0 == is.0, "{name}: {} after 200 more", open.results.exploitability);
        if name == "whole" {
            let mut meta: Value = serde_json::from_slice(&std::fs::read(sidecar(&file)).unwrap()).unwrap();
            meta.as_object_mut().unwrap().remove(cfr_locks::KEY).unwrap();
            std::fs::write(sidecar(&file), meta.to_string()).unwrap();
            let older = cfr_parked::load(&json!({"file": file})).unwrap().json;
            assert!(older["warnings"][0].as_str().unwrap().contains("r:0") && (older["exploitability"].as_f64().unwrap() - spot.results.exploitability).abs() < 0.01, "{older}");
            spots().remove(older["handle"].as_str().unwrap());
        }
        drop(spot);
        spots().remove(&h);
    }
    // A spot of Pio's algorithms: `postflop_lock` sets Pio's own locks there. The opened spot says what the saved one said, and goes on with the hands held.
    for (name, how) in [
        ("whole", json!({"line": "", "ranges": {"check": "QQ+,A5s,JTs", "bet 66": "AKs"}})),
        ("partial", json!({"line": "c", "partial": true, "strategy": {"QQ": [0.25, 0.75], "T9s": [1.0, 0.0]}})),
        ("frequency", json!({"line": "", "frequency": {"action": "bet 66", "frequency": 0.3}})),
    ] {
        let mut a = request("f32", "full", "none", "cpu");
        (a.algorithm, a.storage, a.low_memory, a.isomorphic) = (Some(Algorithm::Pio(Pio::PioCfr)), None, None, None);
        let h = register(None, build_and_solve(&a, None).unwrap().0);
        let mut args = how.clone();
        args.as_object_mut().unwrap().extend(json!({"handle": h, "max_iterations": 200, "accuracy": 0}).as_object().unwrap().clone());
        lock(&args).unwrap();
        let spot = get(&h).unwrap();
        let mut spot = spot.lock().unwrap();
        save_spot(&mut spot, &file, false).unwrap();
        let mut open = load_spot(&file, false, false, None).unwrap();
        let (was, now) = (spot.results.exploitability, open.results.exploitability);
        assert!((was - now).abs() < 0.02 && open.nodelocks.guessed.is_none() && open.kept.nodelocks.locked() == spot.kept.nodelocks.locked(), "pio_cfr, {name}: {was} saved, {now} opened");
        assert_eq!(open.engine.locked_paths().unwrap(), spot.kept.nodelocks.locked(), "pio_cfr, {name}");
        let hands: Vec<usize> = if name == "partial" { spot.engine.pio_lock_at(&spot.kept.nodelocks.locked()[0]).unwrap().unwrap() } else { (0..NUM_COMBOS).collect() };
        let (rows, path) = (open.strategy(&spot.kept.nodelocks.locked()[0]).unwrap(), spot.kept.nodelocks.locked()[0].clone());
        for s in [&mut *spot, &mut open] {
            run_solver(s, 0.0, 200, None, None).unwrap();
        }
        let after = open.strategy(&path).unwrap();
        assert!(hands.iter().all(|&i| (0..rows.len()).all(|k| rows[k][i].is_nan() || (rows[k][i] - after[k][i]).abs() < 1e-3)), "pio_cfr, {name}: a held hand moved");
        let (was, now) = (spot.results.exploitability, open.results.exploitability);
        assert!((was - now).abs() < 0.3, "pio_cfr, {name}, solved on: {was} never closed, {now} opened");
        drop(spot);
        spots().remove(&h);
    }
    // Pio's `lock_node` on a spot of Theta's kernel, which `postflop_lock` never listed.
    let (mut spot, _) = build_and_solve(&request("f32", "full", "none", "cpu"), None).unwrap();
    spot.engine.cmd("lock_node r:0").unwrap();
    save_spot(&mut spot, &file, false).unwrap();
    let open = load_spot(&file, false, false, None).unwrap();
    assert_eq!(open.engine.locked_paths().unwrap(), ["r:0"]);
    let (gain, all) = (open.gaps, open.results.exploitability);
    assert!(gain[1] > 0.0 && ((gain[0] + gain[1]) / 2.0 - all).abs() < 1e-3, "the players' gains of a .cfr: {gain:?} for {all}");
}

/// `upi` on an ICM spot leaves Theta's own numbers in payout units (Pio's text beside them counts chips).
#[test]
fn a_upi_command_keeps_the_spots_own_units() {
    let mut a = request("f32", "reduced", "none", "cpu");
    a.equity = serde_json::from_value(json!({"model": "icm", "payouts": [50, 30, 20]})).unwrap();
    a.table = serde_json::from_value(json!({"stacks": [250, 250], "other_stacks": [300]})).unwrap();
    let h = register(None, build_and_solve(&a, None).unwrap().0);
    let own = get(&h).unwrap().lock().unwrap().results;
    upi(&json!({"handle": h, "commands": "calc_results"})).unwrap();
    let now = get(&h).unwrap().lock().unwrap().results;
    assert_eq!(format!("{own:?}"), format!("{now:?}"));
    spots().remove(&h);
}

/// After Pio's `lock_node` a spot shows Theta's own number, which honours that lock as Pio's text does (until 2026-12-26 it did not: 24.0 for 0.81), also solved
/// on. Under ICM it counts payouts.
#[test]
fn thetas_measure_honours_pios_lock() {
    for icm in [false, true] {
        let mut a = request("f32", "full", "none", "cpu");
        if icm {
            a.equity = serde_json::from_value(json!({"model": "icm", "payouts": [50, 30, 20]})).unwrap();
            a.table = serde_json::from_value(json!({"stacks": [250, 250], "other_stacks": [300]})).unwrap();
        }
        let h = register(None, build_and_solve(&a, None).unwrap().0);
        let text = upi(&json!({"handle": h, "commands": "lock_node r:0\ncalc_results"})).unwrap().text;
        let pio: f64 = text.lines().find_map(|l| l.strip_prefix("Exploitable for: ")).unwrap().trim().parse().unwrap();
        let spot = get(&h).unwrap();
        let mut spot = spot.lock().unwrap();
        let shown = results_json(&spot);
        assert_eq!(shown["exploitability"], json!(spot_results(&mut spot).unwrap().exploitability), "ICM {icm}");
        if !icm {
            assert!((shown["exploitability"].as_f64().unwrap() - pio).abs() < 2e-3, "{pio} in Pio's text, {shown}");
            let gain = |p: &str| shown["gain"][p].as_f64().unwrap();
            assert!(((gain("oop") + gain("ip")) / 2.0 - pio).abs() < 2e-3, "{shown}");
        }
        run_solver(&mut spot, 0.01, 2000, None, None).unwrap();
        let left = spot.results.exploitability / spot.scale * 100.0;
        assert!(left < 0.02, "ICM {icm}: a solve that goes on stays at {left} %");
        drop(spot);
        spots().remove(&h);
    }
}

/// A player model on a spot of strategies alone is refused before its nodelocks are on, and so is taking one off.
#[test]
fn a_model_on_a_small_file_changes_nothing_when_it_is_refused() {
    let d = theta_runtime::tempdir::TempDir::new("model-small");
    let small = d.join("small.theta").to_string_lossy().into_owned();
    let (mut spot, _) = build_and_solve(&request("f32", "reduced", "none", "cpu"), None).unwrap();
    save_spot(&mut spot, &small, true).unwrap();
    let handle = register(None, load_native(&small, None).unwrap());
    let state = || get(&handle).unwrap().lock().unwrap().engine.state().unwrap();
    let before = state();
    let model = json!({"name": "m", "postflop": {"any": {"fold_to_bet": 0.9}}});
    let ask = |more: Value| {
        let mut a = json!({"handle": handle, "player": "ip", "model": model, "accuracy": 0});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        as_model::run(&a)
    };
    assert!(ask(json!({"max_iterations": 20})).unwrap_err().contains("strategies only"));
    assert_eq!(state(), before);
    // Nodelocks alone, without a solve, may be put on; to take them off and solve is refused, and they stay.
    ask(json!({"max_iterations": 0})).unwrap();
    let with = state();
    assert!(with != before);
    assert!(ask(json!({"off": true, "max_iterations": 20})).unwrap_err().contains("strategies only"));
    assert_eq!(state(), with);
    close(&json!({"handle": handle})).unwrap();
}

/// Pio's `set_rake` reads 32-bit numbers, so after it the game of Theta's kernel is not the list's any more, though the text was the same: said on saving
/// (until 2026-12-26 it was saved, and the file never opened). Pio's own algorithms are solved with that very number, and their files say it.
#[test]
fn a_file_opens_with_the_rake_its_game_has() {
    let d = theta_runtime::tempdir::TempDir::new("rake-32");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    // (0.03 as Pio reads it, 0.029999999329447746, needs a reader of numbers that is right to the last bit; 0.05 does not.)
    for (algorithm, typed, fraction) in [(None, 0.05, 0.05), (Some("pio_cfr"), 0.05, f64::from(0.05f32)), (None, 0.03, 0.03), (Some("pio_cfr"), 0.03, f64::from(0.03f32))] {
        for cap in [None, Some(3.3)] {
            let mut a = request("f32", "full", "none", "cpu");
            a.rake = Some(serde_json::from_value(json!({"fraction": typed, "cap": cap})).unwrap());
            if let Some(name) = algorithm {
                (a.algorithm, a.device, a.storage) = (Some(Choice::read(name).unwrap()), None, None);
            }
            let h = register(None, build_and_solve(&a, None).unwrap().0);
            let saved = || save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false);
            let opens = || {
                let open = load_spot(&file, false, false, None).unwrap();
                assert_eq!(open.kept.inputs.as_ref().unwrap().rake.as_ref().unwrap().fraction, fraction);
                assert_eq!(open.engine.game(|g| g.rake_fraction).unwrap(), fraction);
            };
            saved().unwrap();
            opens();
            upi(&json!({"handle": h, "commands": format!("set_rake {typed} {}", cap.unwrap_or(1e9))})).unwrap();
            if algorithm.is_none() {
                assert!(saved().unwrap_err().contains("changed this spot's rake"), "{cap:?}");
            } else {
                saved().unwrap();
                opens();
            }
            spots().remove(&h);
        }
    }
}

/// A setting changed by `upi`, the tree built with it, and the setting put back: the game is another than the list says, and is not saved as it (until
/// 2026-12-27 the settings of the next tree were asked, and a file was written that did not open). Changed and put back with no tree built: the same game.
#[test]
fn a_tree_built_by_upi_is_not_saved_as_the_spots() {
    let d = theta_runtime::tempdir::TempDir::new("upi-built");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    for (what, change, back) in [
        ("tree settings", "set_cap 1", "set_cap 4"),
        ("tree settings", "set_eff_stack 100", "set_eff_stack 200"),
        ("ranges", "set_range IP AA", "set_range IP QQ+,AKs,T9s"),
    ] {
        for built in [true, false] {
            let mut a = request("f32", "full", "none", "cpu");
            a.cap = Some(4);
            let h = register(None, build_and_solve(&a, None).unwrap().0);
            for command in [change, "build_tree", back].into_iter().filter(|c| built || *c != "build_tree") {
                upi(&json!({"handle": h, "commands": command})).unwrap();
            }
            let saved = save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false);
            if built {
                assert!(saved.as_ref().is_err_and(|e| e.contains(&format!("changed this spot's {what}"))), "{change}: {:?}", saved.err());
            } else {
                saved.unwrap();
                load_spot(&file, false, false, None).unwrap();
            }
            spots().remove(&h);
        }
    }
}

/// A command that leaves the game as it is leaves the spot as it is: its pot of 10.5 (Pio's text says whole chips), what the prizes make of it, its file. One that
/// only sets the pot of the next tree too (until 2026-12-27 the file had the worth of that pot, and was said to be paid otherwise).
#[test]
fn a_command_that_changes_nothing_leaves_the_spot() {
    let d = theta_runtime::tempdir::TempDir::new("upi-reads");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    for icm in [false, true] {
        for commands in ["show_node r:0", "calc_results", "set_pot 0 0 60", "set_eff_stack 7", "set_board As Kd 2c"] {
            let mut a = request("f32", "full", "none", "cpu");
            (a.pot, a.stack) = (10.5, 20.25);
            if icm {
                a.equity = serde_json::from_value(json!({"model": "icm", "payouts": [50, 30, 20]})).unwrap();
                a.table = serde_json::from_value(json!({"stacks": [20.25, 90], "other_stacks": [40]})).unwrap();
            }
            let h = register(None, build_and_solve(&a, None).unwrap().0);
            let shown = || {
                let spot = get(&h).unwrap();
                let mut spot = spot.lock().unwrap();
                json!([spot.pot, spot.stack, spot.tree_stack, spot.board, results_json(&spot), read(&mut spot)])
            };
            let before = shown();
            upi(&json!({"handle": h, "commands": commands})).unwrap();
            assert_eq!(shown(), before, "{commands}, ICM {icm}");
            save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false).unwrap();
            let open = load_spot(&file, false, false, None).unwrap();
            assert!(open.file_notes.is_empty(), "{commands}, ICM {icm}: {:?}", open.file_notes);
            assert_eq!(open.pot, 10.5);
            spots().remove(&h);
        }
    }
}

/// Whatever commands went before: once the game is the list's again the spot has the list's pot, stack and board; while it is another it has that game's. A tree that
/// `build_tree` put in the place of the spot's pays chips and has no nodelocks: under ICM it is not saved, and the nodelocks are off the spot's list.
#[test]
fn a_spot_shows_the_game_that_is_there() {
    let d = theta_runtime::tempdir::TempDir::new("upi-again");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let made = |icm: bool, pot: f64| {
        let mut a = request("f32", "full", "none", "cpu");
        a.pot = pot;
        if icm {
            a.equity = serde_json::from_value(json!({"model": "icm", "payouts": [50, 30, 20]})).unwrap();
            a.table = serde_json::from_value(json!({"stacks": [200, 900], "other_stacks": [40]})).unwrap();
        }
        register(None, build_and_solve(&a, None).unwrap().0)
    };
    let run = |h: &str, commands: &str| drop(upi(&json!({"handle": h, "commands": commands})).unwrap());
    let shown = |h: &str| {
        let spot = get(h).unwrap();
        let spot = spot.lock().unwrap();
        json!([spot.board, spot.pot, spot.stack, spot.tree_stack])
    };
    let save = |h: &str| save_spot(&mut get(h).unwrap().lock().unwrap(), &file, false).map(|_| ());
    // Another rake and back: the pot of 10.5 is there all the time.
    for icm in [false, true] {
        let h = made(icm, 10.5);
        let before = shown(&h);
        run(&h, "set_rake 0.1 5");
        assert_eq!(shown(&h)[1], 10.5);
        assert!(save(&h).unwrap_err().contains("rake"));
        run(&h, "set_rake 0 0");
        assert_eq!(shown(&h), before);
        save(&h).unwrap();
        assert!(load_spot(&file, false, false, None).unwrap().file_notes.is_empty());
        spots().remove(&h);
    }
    // Another tree and the old one again.
    let h = made(false, 100.0);
    let before = shown(&h);
    run(&h, "set_pot 0 0 60\nbuild_tree");
    assert_eq!(shown(&h)[1], 60.0);
    run(&h, "go 10 steps\nwait_for_solver");
    let now = results_json(&get(&h).unwrap().lock().unwrap());
    let share = now["exploitability"].as_f64().unwrap() / 60.0 * 100.0;
    assert!(now["pot_value"] == 60.0 && (now["exploitability_pct"].as_f64().unwrap() - share).abs() < 1e-9, "{now}");
    run(&h, "set_pot 0 0 100\nbuild_tree");
    assert_eq!(shown(&h), before);
    save(&h).unwrap();
    load_spot(&file, false, false, None).unwrap();
    spots().remove(&h);
    // The same tree, but for chips: they are what its answers count in.
    let h = made(true, 100.0);
    let results = |h: &str| results_json(&get(h).unwrap().lock().unwrap());
    assert_eq!(results(&h)["units"], "payouts");
    run(&h, "set_rake 0.1 5");
    assert_eq!(results(&h)["units"], "payouts");
    run(&h, "build_tree\ngo 10 steps\nwait_for_solver");
    let now = results(&h);
    assert!(now["units"] != "payouts" && now["pot_value"] == 100.0, "{now}");
    let said = save(&h).unwrap_err();
    assert!(said.contains("changed this spot's prizes"), "{said}");
    spots().remove(&h);
    // Nodelocks go with the tree they were on.
    let h = made(false, 100.0);
    lock(&json!({"handle": h, "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 0})).unwrap();
    let locked = |h: &str| get(h).unwrap().lock().unwrap().kept.nodelocks.locked().len();
    run(&h, "show_node r:0");
    assert_eq!(locked(&h), 1);
    run(&h, "build_tree\nlock_node r:0");
    assert_eq!(locked(&h), 0);
    run(&h, "build_tree");
    save(&h).unwrap();
    load_spot(&file, false, false, None).unwrap();
    spots().remove(&h);
}

/// A nodelock on a spot of Pio's algorithms is one of Pio's: a command that only reads leaves it, a tree built anew does not have it.
#[test]
fn a_reading_command_keeps_a_nodelock_of_pios_algorithms() {
    let mut a = request("f32", "full", "none", "cpu");
    (a.algorithm, a.device, a.storage) = (Some(Algorithm::Pio(Pio::PioCfr)), None, None);
    let h = register(None, build_and_solve(&a, None).unwrap().0);
    lock(&json!({"handle": h, "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 0})).unwrap();
    let state = || {
        let spot = get(&h).unwrap();
        let spot = spot.lock().unwrap();
        (spot.kept.nodelocks.locked(), spot.kept.nodelocks.held(), spot.kept.stale.clone())
    };
    let before = state();
    assert_eq!(before.0.len(), 1);
    upi(&json!({"handle": h, "commands": "show_node r:0"})).unwrap();
    assert_eq!(state(), before);
    // One of two unlocked: the other one is still said.
    lock(&json!({"handle": h, "line": "x", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 0})).unwrap();
    let both = state().0;
    assert_eq!(both.len(), 2);
    upi(&json!({"handle": h, "commands": "unlock_node r:0"})).unwrap();
    assert_eq!(state().0, both.iter().filter(|p| *p != "r:0").cloned().collect::<Vec<_>>());
    assert_eq!(state().0.len(), 1);
    upi(&json!({"handle": h, "commands": "build_tree"})).unwrap();
    assert!(state().0.is_empty());
    spots().remove(&h);
}
