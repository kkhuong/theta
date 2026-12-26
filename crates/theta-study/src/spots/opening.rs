//! Opening a `.theta` file of a heads-up spot: the one way in, for `postflop_load`, a spot read back after it was set aside (`Spot::reload`),
//! a ladder's copy and the solve cache's answers (packs and reports among them).
//!
//! **The order** (docs/reference/saves.md): read what the file says of how it was built ([`theta_postflop::save::Built`]); build that; put
//! the numbers in, every decision's shape checked; only then what today's settings ask for. Nothing of the tree or the storage is guessed
//! from the settings, the device, the tuning file or the memory of this machine: until 2026-12-25 they were, and a 16-bit spot solved on the
//! CPU did not open where its settings led to a GPU.
//!
//! What may still differ from the file: the storage, where the file's does not fit the memory limit and another holds its numbers (f32
//! averages into 16 bits, a last iterate into compact): every answer on the spot says so (`storage_note`), and its next file (`changes`). The device: a kernel that needs the full tree writes it out when a solve goes on,
//! or the CPU goes on where both trees do not fit.
//!
//! A refusal is one of the list in `round_trip_tests.rs`; a new one fails that test until it is on the list with its reason.

use super::notes::file_info;
use super::*;

/// `device`: where the reader wants a solve that goes on to run (None: as a new solve that names none). What the writer's settings said of a
/// device is not read: the file may come from another person's computer.
#[cfg(test)]
pub(super) fn load_native(path: &str, resolve_again: bool, device: Option<&str>) -> Result<Spot, String> {
    open(path, resolve_again, false, json!({"device": device}), false, false)
}

/// A file's strategies alone, to study: in the smallest memory there is for them, whatever the file holds.
fn load_for_study(path: &str, device: Option<&str>) -> Result<Spot, String> {
    open(path, false, false, json!({"device": device}), false, true)
}

/// `spot`'s own file, written in this session (set aside, a ladder's copy), as this user's spot: with what they asked of their machine when they
/// solved or opened it. The file does not say it (docs/reference/saves.md); the open spot does.
pub(super) fn read_back(spot: &Spot, path: &str) -> Result<Spot, String> {
    let threads = (spot.threads > 0).then_some(spot.threads);
    let copy = open(path, false, false, json!({"device": spot.spec["device"], "gpu_share": spot.spec["gpu_share"], "threads": threads, "memory_mb": spot.memory_mb}), true, false)?;
    // (An answer of the solve cache goes on from the start by itself, and so does its copy.)
    Ok(Spot { from_cache: spot.from_cache, ..copy })
}

/// `own`: the reader's settings of [`saving::MACHINE`], null where they gave none. `held`: it was in memory in this session. `study`: the
/// strategies alone. `plain`: solved again without the file's nodelocks, bonuses and trusted read.
pub(super) fn open(path: &str, resolve_again: bool, plain: bool, own: Value, held: bool, study: bool) -> Result<Spot, String> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| said::file(path, &e).text(format!("{path}: {e}")))?);
    let mut index = theta_postflop::save::Index::read(&mut file).map_err(|e| format!("{path}: {e}"))?;
    let meta = saved_meta(index.settings().clone());
    let mut spec = meta["spot"].clone();
    bunching::of_a_save(&mut spec);
    // A solve goes on, or is solved again, with the averaging weight it was started with, whatever is automatic now.
    weight::keep(&mut spec, index.averaging(&mut file).map_err(|e| format!("{path}: {e}"))?);
    without_machine(&mut spec);
    for (k, v) in own.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        spec[k] = v.clone();
    }
    if resolve_again {
        // (A slower machine would stop earlier.)
        spec.as_object_mut().map(|m| m.shift_remove("time_limit"));
        spec["max_iterations"] = meta["iterations"].clone();
        spec["accuracy"] = json!(0);
        let (a, passed_over) = known(&mut spec, &index.meta)?;
        let trusted = index.trusted_read().map_err(|e| format!("{path}: {e}"))?.filter(|_| !plain);
        // What the file has put on the game, read in the least memory (a trusted read's walk and Pio's algorithms need the rows as they are).
        let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
        let (again, lost) = if plain {
            (None, None)
        } else {
            let from = |study: bool| open(path, false, false, json!({"device": "cpu", "memory_mb": own["memory_mb"]}), false, study);
            let mut file = from(fast && trusted.is_none());
            if fast && trusted.is_none() && file.as_ref().is_ok_and(|f| f.engine.may_edit_locks().is_err()) {
                // (A lock of a raw command has its row in the strategies only, which are rounded there.)
                file = from(false);
            }
            resolve::of_file(file, || {
                let bonuses: Vec<&str> = index.meta["incentives"].as_array().into_iter().flatten().filter_map(|x| x["path"].as_str().or(x.as_str())).collect();
                let bonuses = (index.meta["incentives"].as_array().is_some_and(|l| !l.is_empty())).then(|| format!("the bonuses on actions ({})", bonuses.join(", ")));
                let trust = trusted.map(|(hero, p)| format!("the trusted read ({}, {} %)", ["OOP", "IP"][hero], (p * 1000.0).round() / 10.0));
                resolve::named(&meta).into_iter().chain(bonuses).chain(trust).collect()
            })?
        };
        let a = SolveArgs { saved: true, again, ..a };
        let after = trusted.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
        let mut spot = with_storage_for(after, || build_and_solve(&a, None))?.0;
        let said = theta_runtime::file_notes::Notes::read(&index.meta).tournament;
        tournament(&mut spot, said)?;
        spot.file_notes.extend(passed_over);
        spot.file_notes.extend(lost);
        return Ok(spot);
    }
    let (a, passed_over) = known(&mut spec, &index.meta)?;
    let settings = spec_of(&a);
    let full = !index.strategies_only();
    let mut built = index.built(&mut file).map_err(|e| format!("{path}: {e}"))?;
    let studied = |b: theta_postflop::save::Built| theta_postflop::save::Built { storage: None, averages: false, anywhere: true, ..b };
    if study {
        built = studied(built);
    }
    // A trusted read is walked in f32 with sums, and has rows of its own beside the tree.
    let after = index.trusted_read().map_err(|e| format!("{path}: {e}"))?.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
    let args = SolveArgs { held, ..as_built(a.clone(), built) };
    let was = solved_in(&args);
    let (mut spot, _) = with_storage_for(after, || build_and_solve(&args, None)).map_err(|e| {
        let smaller = (full && !study).then(|| SolveArgs { held, ..as_built(a, studied(built)) });
        too_large(path, &args, smaller.as_ref(), after, e)
    })?;
    // The settings are the caller's still: what this file was built as is no wish for the next solve.
    spot.spec = settings;
    if study { spot.engine.load_strategies(path) } else { spot.engine.load_native(path) }.map_err(|e| format!("loading {path}: {e}"))?;
    if spot.fast {
        // (A file of before 2026-12-26 may hold a lock of Pio's beside a last iterate.)
        spot.engine.look_for_raw_locks()?;
        let storage = spot.engine.with_game(|g| g.storage_name())?;
        if ["16bit", "compact", "compact_avg"].contains(&storage) && spot.engine.holds_hands()? {
            spot.file_notes.push(format!("some hands are held by a PioSolver command (combo_lock_node), which storage {storage} keeps only roughly while the spot solves on: solve it again in f32 with postflop_lock"));
        }
    } else {
        // (theta's own kernel reads the held hands from the tree, and its spots keep no state of Pio's.)
        spot.engine.take_frozen_hands();
    }
    if study && full {
        spot.study_of = theta_runtime::tempdir::canonical(path.as_ref()).ok();
        spot.file_notes.push(format!("opened to study: the strategies alone, held in {}; the file itself has the full solve", spot.engine.with_game(|g| g.storage_name())?));
    }
    // Another storage than the file's: only for want of memory, and never without a word.
    let now = spot.engine.with_game(|g| g.storage_name())?;
    if !built.anywhere && was != now {
        let why = "it does not fit the memory limit here";
        spot.engine.with_game(|g| g.notes.changed(u64::from(g.iteration), "storage", was, now, why))?;
        spot.storage_note = Some(format!("solved in storage {was} and opened in {now}, as {was} does not fit the memory limit: the numbers are rounded, the file keeps the exact ones"));
    }
    spot.file_notes.extend(passed_over);
    spot.file_notes.extend(theta_runtime::file_notes::mode_note(&index.meta["game"]["mode"], theta_runtime::compat::name()));
    let said = spot.engine.with_game(|g| std::mem::take(&mut g.notes.tournament))?;
    tournament(&mut spot, said)?;
    spot.iterations = meta["iterations"].as_u64().unwrap_or(0);
    spot.locked = serde_json::from_value(meta["locked"].clone()).unwrap_or_default();
    spot.nodelocks.held = serde_json::from_value(meta["held"].clone()).unwrap_or_default();
    spot.nodelocks.stale = meta["stale"].as_str().map(String::from);
    spot.nodelocks.incentives = spot.engine.with_game(|g| g.incentives_set())?;
    spot.ladders = meta["ladders"].as_array().into_iter().flatten().cloned().map(saving::ladder_of_a_file).collect();
    spot.results = spot_results(&mut spot)?;
    if let Some(note) = spot.storage_note.as_mut().filter(|_| now == "16bit" && !spot.locked.is_empty()) {
        note.push_str(". Its nodelocks hold, and the CPU solves on with them; a new nodelock, and a GPU, need f32 (raise memory_mb)");
    }
    spot.engine.release_pool();
    Ok(spot)
}

/// `e`, where it says that the tree of `path` does not fit, in the words of somebody who opens a file: its bets are what they are. What each
/// storage that holds its numbers takes, and `smaller`, the strategies alone, where they fit.
fn too_large(path: &str, args: &SolveArgs, smaller: Option<&SolveArgs>, after: After, e: String) -> String {
    use theta_runtime::fault;
    if !fault::of(&e).is_some_and(|f| f.code == fault::Code::Memory) {
        return e;
    }
    let size = |a: &SolveArgs| {
        let est = with_storage_for(after, || build_and_solve(&SolveArgs { estimate_only: true, build_only: false, ..a.clone() }, None)).ok()?.1["estimate"].take();
        Some((est["memory_bytes"].as_f64()? / 1e6, est["memory_limit"].as_f64()? / 1e6, est["storage"].as_str().unwrap_or("f32").to_string()))
    };
    let Some((_, limit, _)) = size(args) else { return e };
    // (f32, 16 bits and compact by name: which of them hold this file is `build_and_solve`'s to say.)
    let mut sizes: Vec<(f64, String)> = ["f32", "16bit", "compact"].iter()
        .filter_map(|s| {
            let (mb, _, got) = size(&SolveArgs { storage: Some(s.to_string()), low_memory: args.low_memory.filter(|_| *s == "f32"), memory_mb: Some(1e9), ..args.clone() })?;
            (got == *s && !(*s == "compact" && args.opened == Some(true))).then_some((mb, got))
        })
        .collect();
    sizes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let least = sizes.last().map_or(0.0, |s| s.0);
    let list: Vec<String> = sizes.iter().map(|(mb, s)| format!("{mb:.0} MB in {s}")).collect();
    let study = smaller.and_then(size).filter(|(mb, limit, _)| mb <= limit);
    let instead = match &study {
        Some((mb, _, storage)) => format!("; its strategies alone, to study, fit ({mb:.0} MB in {storage}): postflop_load with contents \"strategy\""),
        None => String::new(),
    };
    let said = fault::said::memory_file(least, limit);
    // (The field: the app then asks whether to open it so.)
    if study.is_some() { said.field("contents") } else { said }.text(format!(
        "{path}: its tree needs {}, more than the memory limit {limit:.0} MB (THETA_MEMORY_MB, or the memory available){instead}. Else close other spots, or open it on a computer with more memory",
        list.join(" or ")
    ))
}

/// The settings of a file, and what of them was passed over (`file_notes::unknown_setting`).
fn known(spec: &mut Value, meta: &Value) -> Result<(SolveArgs, Vec<String>), String> {
    let mut notes = vec![];
    loop {
        let e = match crate::parse(spec) {
            Ok(a) => return Ok((a, notes)),
            Err(e) => e,
        };
        let name = e.split("unknown field `").nth(1).and_then(|r| r.split('`').next()).map(String::from);
        let Some(name) = name else { return Err(e) };
        if spec.get(&name).is_none() {
            // (Inside another setting: nothing there can be passed over.)
            return Err(theta_runtime::file_notes::unknown_setting(&Value::Null, &name).unwrap_err());
        }
        notes.push(theta_runtime::file_notes::unknown_setting(meta, &name)?);
        spec.as_object_mut().map(|m| m.shift_remove(&name));
    }
}

/// The tournament in words as the settings give it; `said`, the file's own, adds what only it knows. Where the two differ, a note.
fn tournament(spot: &mut Spot, said: Value) -> Result<(), String> {
    let built = spot.payoffs.as_ref().map_or(Value::Null, |p| p.tournament(false, &said));
    if !said.is_null() {
        spot.file_notes.extend(theta_preflop::named::differs(&said, &built));
    }
    spot.engine.with_game(|g| g.notes.tournament = built)
}

/// The storage a file with the settings `a` ([`as_built`]) was solved in. (An old file may name compact and low_memory both: the storage is compact. Pio's
/// algorithms know neither.)
fn solved_in(a: &SolveArgs) -> &'static str {
    let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
    match Storage::parse(a.storage.as_deref()) {
        Ok(Some(s)) if fast && s != Storage::F32 => s.name(),
        _ if fast && a.low_memory == Some(true) => "low_memory",
        _ => "f32",
    }
}

/// The settings `a` of a file with its tree and storage as `built`.
pub(super) fn as_built(mut a: SolveArgs, built: theta_postflop::save::Built) -> SolveArgs {
    (a.build_only, a.saved, a.opened) = (true, true, Some(built.averages));
    (a.isomorphic, a.dead_rivers) = (Some(built.isomorphic), Some(built.dead_rivers));
    // A file from before 2026-12-25 names no storage: the settings may, and "auto" chose compact where the rows are a last iterate and
    // low_memory was not asked for.
    let asked = a.storage.clone().filter(|s| s != "auto");
    let low = a.low_memory == Some(true);
    let storage = match built.storage {
        Some("low_memory") => {
            a.low_memory = Some(true);
            Some("f32")
        }
        Some(s) => {
            a.low_memory = Some(false);
            Some(s)
        }
        None if asked.is_none() && !low => Some(if built.averages || built.anywhere { "f32" } else { "compact" }),
        None => None,
    };
    if let Some(s) = storage {
        a.storage = Some(s.into());
    }
    a
}

// ---------------------------------------------------------------- postflop_load

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadArgs {
    file: String,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    resolve: bool,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    hands: bool,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    contents: Option<String>,
}

pub fn load_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["file"], "properties": {
        "file": {"type": "string", "description": "A .theta file (theta's postflop save) or a .cfr file (saved by theta or Pio-compatible)."},
        "handle": {"type": "string", "description": "Name to keep it under (default pf1, pf2, ..., on a server with an end of its own for each start)."},
        "resolve": {"type": "boolean", "default": false, "description": "Instead of reading the saved strategies, solve the spot again from the saved settings (in a .theta file, or <file>.theta.json beside a .cfr) for the same number of iterations, with the averaging weight it was solved with (cfr_variant); a .cfr that does not say it (saved before 2026-12-25) with the default's. The spot is solved as the file has it: its nodelocks (a player model's too), bonuses (postflop_incentives) and trusted read hold; a .cfr holds no bonuses and no trusted read, and the answer's file_info.notes says what it had to leave out. A file whose tree is not the one its settings give today (it is refused on opening) is solved from the settings alone, and the notes name the nodelocks, bonuses and trusted read that were not taken over."},
        "plain": {"type": "boolean", "default": false, "description": "With resolve: solve the game alone, without the file's nodelocks, bonuses and trusted read."},
        "hands": {"type": "boolean", "default": false},
        "contents": {"type": "string", "enum": ["strategy"], "description": "Of a .theta file: open the strategies alone, to study, though it holds the full solve. For a tree that does not fit the memory: strategies take the least (about a quarter of f32). Nothing can be solved on from it but from the start; the file is not changed."},
        "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "gpu_only", "both"], "description": "Where a solve that goes on from the file runs (resolve, a nodelock), as postflop_solve's device; default auto. Reading needs no GPU. The file does not choose: it may come from another computer."},
    }})
}

pub fn load(args: &Value) -> Result<Output, String> {
    let a: LoadArgs = crate::parse(args)?;
    if a.plain && !a.resolve {
        return Err("plain goes with resolve: true (an opened file has what it has; postflop_lock unlock_all takes nodelocks off)".into());
    }
    let spot = match a.contents.as_deref() {
        None => load_spot_as(&a.file, a.resolve, a.plain, a.device.as_deref())?,
        Some("strategy") if a.resolve => return Err("contents \"strategy\" reads the file, resolve solves it again: one of them".into()),
        Some("strategy") if theta_save::native::is_theta_file(&a.file) => load_for_study(&a.file, a.device.as_deref())?,
        Some("strategy") => return Err(format!("{}: contents is for .theta files (a .cfr has strategies only)", a.file)),
        Some(other) => return Err(format!("contents {other:?}: \"strategy\", or leave it out")),
    };
    opened(&a, spot)
}

/// `postflop_load` of a file of the solve cache: the answer of a solve, which goes on from the start where the file is a fast pack's.
pub fn load_cached(args: &Value) -> Result<Output, String> {
    let a: LoadArgs = crate::parse(args)?;
    let mut spot = load_spot(&a.file, a.resolve, a.device.as_deref())?;
    spot.from_cache = true;
    opened(&a, spot)
}

fn opened(a: &LoadArgs, mut spot: Spot) -> Result<Output, String> {
    let handle = a.handle.clone().filter(|h| !h.trim().is_empty()).unwrap_or_else(new_handle);
    let root = node_report(&mut spot, "r:0", vec![], a.hands)?;
    let mut out = results_json(&spot);
    out["handle"] = json!(handle);
    out["pot"] = json!(spot.pot);
    out["stack"] = json!(spot.stack);
    out["board"] = json!(spot.board);
    out["spot"] = spot.spec.clone();
    // The averaging weight of what was read or solved again, as run.cfr_variant of a solve; not where a .cfr does not say it.
    if let Some(v) = weight::named(&spot)? {
        out["cfr_variant"] = json!(v);
    }
    out["file_info"] = file_info(&spot)?;
    let mut text = format!("{}\n\n{}", results_text(&spot, &handle), node_text(&root));
    if let Some(w) = &spot.nodelocks.guessed {
        out["warnings"] = json!([w]);
        text.push_str(&format!("\nwarning: {w}"));
    }
    out["root"] = root;
    register(Some(handle), spot);
    Ok(Output { json: out, text })
}
