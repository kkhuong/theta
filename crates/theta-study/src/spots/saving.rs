//! Writing a spot to a file, and what must be known of the file before a solve that ends in one.

use super::{get, said, sidecar, weight, Deserialize, Output, SolveArgs, Spot};
use serde_json::{json, Value};

/// The key of the decisions that commands of PioSolver's locked, in a `.theta`'s settings.
pub(super) const RAW: &str = "locked_by_commands";
/// The player model whose nodelocks the file holds: {"player", "fit", "name"}, null for none. Files from before 2026-12-28 do not say.
pub(super) const MODEL: &str = "played_as_model";

/// The model by its name, where it has one.
fn called(model: &serde_json::Map<String, Value>) -> String {
    match model.get("name").and_then(Value::as_str) {
        Some(name) if name != crate::models::IN_A_FILE => format!("the player model \"{}\"", crate::models::name_in_a_file(&json!(name))),
        _ => "a player model".into(),
    }
}

/// What whoever opens a file is told of the nodelocks of a player model in it: they are held as they are saved, by whichever fit.
pub(super) fn model_note(meta: &Value) -> Option<String> {
    let locks = meta[RAW].as_array().map_or(0, Vec::len);
    match (&meta[MODEL], meta.get(MODEL).is_some()) {
        (Value::Object(m), _) => {
            let how = match m["fit"].as_str() {
                Some("scale") => "scaled, every hand by one factor (fit scale)",
                Some("ev") => "fitted by the smallest EV loss (fit ev)",
                _ => "fitted so that the hands that lose least by it fold first (fit folds)",
            };
            Some(format!("{} plays as {} here, its frequencies {how}: they are held as saved, also when the spot is solved on", m["player"].as_str().unwrap_or("one player"), called(m)))
        }
        (_, false) if locks > 0 => Some(format!("{locks} decision(s) are held as saved, by a player model or by PioSolver commands, also when the spot is solved on. A model of a file from before 2026-12-28 was scaled, every hand by one factor (fit scale); put it on again for the hands that lose least to fold first")),
        _ => None,
    }
}

/// Whether a save path asks for theta's native format: `.theta` or no extension (Pio's `.cfr` otherwise).
pub(super) fn native_path(path: &str) -> bool {
    theta_save::native::wants_theta(path)
}

/// `save` and `save_precision` of a solve, before it runs: what is wrong with them must not be found out once the tree is solved.
pub(super) fn check_save(a: &SolveArgs) -> Result<(), String> {
    let Some(path) = a.save.as_deref().filter(|_| !a.estimate_only) else { return Ok(()) };
    super::cfr_parked::saves(path)?;
    super::blinds::for_a_file(a.ante)?;
    let strategy16 = strategy16("save_precision", a.save_precision.as_deref())?;
    if native_path(path) {
        // (A .cfr makes the folders it needs, `dump_tree`.)
        return theta_runtime::files::check_writable(std::path::Path::new(path)).map_err(|e| said::file(path, &e).text(format!("saving {path}: {e}")));
    }
    if strategy16 {
        return Err(ONLY_THETA.into());
    }
    Ok(())
}

const ONLY_THETA: &str = "precision applies to .theta files; a .cfr always has 16-bit strategies";

pub(super) fn strategy16(name: &str, precision: Option<&str>) -> Result<bool, String> {
    match precision {
        None | Some("f32") => Ok(false),
        Some("strategy16") => Ok(true),
        Some(other) => Err(format!("{name} {other:?}: f32 or strategy16")),
    }
}

/// Settings of a spot that belong to the machine it was solved on, not to the spot.
const MACHINE: [&str; 4] = ["device", "gpu_share", "threads", "memory_mb"];

/// Takes [`MACHINE`]'s settings out: of a file being written, and of one being opened (it may be another person's).
pub(super) fn without_machine(spec: &mut Value) {
    if let Some(m) = spec.as_object_mut() {
        MACHINE.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
}

/// Every line a ladder names, by `f`: its own, the decisions nodelocked on the way, the replies measured.
pub(super) fn ladder_lines(l: &mut Value, f: &dyn Fn(&str) -> Result<String, String>) -> Result<(), String> {
    match l {
        Value::Object(m) => {
            for (k, v) in m.iter_mut() {
                match v {
                    Value::String(s) if k == "path" => *s = f(s)?,
                    Value::Array(a) if k == "earlier_locked" => a.iter_mut().filter_map(|x| match x { Value::String(s) => Some(s), _ => None }).try_for_each(|s| f(s).map(|n| *s = n))?,
                    _ => ladder_lines(v, f)?,
                }
            }
            Ok(())
        }
        Value::Array(a) => a.iter_mut().try_for_each(|x| ladder_lines(x, f)),
        _ => Ok(()),
    }
}

/// The two players' values of a ladder: a list by player in a file, as every value there; by "oop" and "ip" in the operations' answers.
pub(super) fn ladder_players(l: &mut Value, in_a_file: bool) {
    const TWO: [&str; 2] = ["oop", "ip"];
    match l {
        Value::Object(m) => {
            for (k, v) in m.iter_mut() {
                // (An action's own "change" is one number.)
                let of_players = ["game_value", "change", "node_ev", "node_ev_change"].contains(&k.as_str());
                if of_players && in_a_file && v.is_object() {
                    *v = TWO.iter().map(|p| v[*p].clone()).collect();
                } else if of_players && !in_a_file && v.is_array() {
                    *v = json!({TWO[0]: v[0], TWO[1]: v[1]});
                } else {
                    ladder_players(v, in_a_file);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| ladder_players(x, in_a_file)),
        _ => (),
    }
}

/// A ladder as a file keeps it: without the folder and the files of its steps' trees, and with the day it was made.
pub(super) fn ladder_of_a_file(mut l: Value) -> Value {
    if let Some(m) = l.as_object_mut() {
        m.shift_remove("save_to");
        if let Some(t) = m.get("created").and_then(Value::as_u64) {
            m.insert("created".into(), json!(t / 86_400 * 86_400));
        }
    }
    for row in l.get_mut("rows").and_then(Value::as_array_mut).into_iter().flatten().filter(|r| r.is_object()) {
        row["file"] = Value::Null;
    }
    l
}

/// What changes the answers of the spot and is not in its file, each to be read after "not in the file:". docs/reference/saves.md has the whole list.
fn left_out(spot: &Spot, path: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    if spot.fast && !native_path(path) && !spot.engine.with_game(|g| g.incentives_set())?.is_empty() {
        out.push("the bonuses on actions (postflop_incentives): a solve that goes on from a .cfr goes without them. A .theta file keeps them".to_string());
    }
    if spot.fast && !native_path(path) && spot.engine.trust()?.is_some() {
        out.push("the trusted read (postflop_trust): a solve that goes on from a .cfr goes without it. A .theta file keeps it".into());
    }
    if spot.spec["algorithm"].as_str().is_some_and(|a| a == "auto" || a.starts_with("v4")) {
        out.push("the inner counters of Pio's v4 algorithms: a solve that goes on from the file does so with fresh ones, and gets there by another way".into());
    }
    if spot.fast {
        out.extend(spot.engine.with_game(|g| g.notes.not_carried_over())?);
    }
    if spot.upi_touched {
        out.push("what upi commands set on this spot beside nodelocks, bonuses and trust".into());
    }
    Ok(out)
}

/// The ante of a spot in memory that does not say one, for the files it goes into; what it says already is never changed.
pub(super) fn say_ante(spot: &mut Spot, ante: Option<f64>, kind: Option<crate::equity::AnteKind>) -> Result<(), String> {
    let Some(inputs) = spot.inputs.as_ref() else { return Ok(()) };
    if ante.is_none() && kind.is_none() {
        return Ok(());
    }
    let now = inputs.blinds()?;
    let given = super::blinds::Blinds { ante: None, ante_type: None, ..now }.with_ante(ante, kind)?;
    if now.ante.is_some() {
        let same = now.ante == given.ante && (now.ante == Some(0.0) || now.ante_type == given.ante_type);
        return if same { Ok(()) } else { Err(said::ante("ante").text(format!("the spot says its ante, {}: a save does not change it", now.ante.unwrap_or_default()))) };
    }
    spot.inputs = Some(std::sync::Arc::new(inputs.with_ante(given)));
    given.put_back(&mut spot.spec);
    Ok(())
}

/// Writes the spot. An error leaves it open as it was.
///
/// The file may be opened on another person's computer (docs/reference/saves.md): nothing of this machine goes into it.
pub(super) fn save_spot(spot: &mut Spot, path: &str, strategy16: bool) -> Result<Value, String> {
    if spot.study_of.is_some() && spot.study_of == theta_runtime::tempdir::canonical(path.as_ref()).ok() && spot.engine.with_game(|g| g.notes.strategy_only)? {
        return Err(format!("{path} holds the full solve, and this spot was opened from it to study, with the strategies alone: writing it would lose the rest. Save it under another name"));
    }
    let mut spec = spot.spec.clone();
    without_machine(&mut spec);
    crate::inputs::without_paths(&mut spec);
    let meta = json!({
        "format": "theta postflop 1", "spot": &spec, "pot": spot.pot, "stack": spot.stack, "board": spot.board,
        "iterations": spot.iterations, "results": {"ev": spot.results.ev, "mes": spot.results.mes, "exploitability": spot.results.exploitability},
        "locked": spot.locked,
    });
    let mut meta = meta;
    if let Some(p) = &spot.payoffs {
        meta["payoffs"] = p.in_words();
    }
    // (A file opened from a program with the other rules keeps its own.)
    meta["mode"] = json!(spot.inputs.as_ref().map_or(theta_runtime::compat::name(), |i| i.rules()));
    let theirs = |k: &str| spec.get(k).filter(|v| !v.is_null()).cloned();
    let (cards, fast) = (crate::mode::board_cards(&spot.board), spec["mode"].as_str().and_then(|m| crate::mode::Mode::parse(m).ok()) == Some(crate::mode::Mode::Fast));
    let accuracy = if fast { crate::mode::FAST_ACCURACY_PCT } else { crate::mode::default_accuracy_pct(cards) };
    meta["target"] = json!({
        "accuracy_pct": theirs("accuracy").unwrap_or_else(|| json!(accuracy)),
        "max_iterations": theirs("max_iterations").unwrap_or_else(|| json!(crate::mode::default_max_iterations(cards))),
        // What the last solve held it against (`Rule`).
        "accuracy_of": spot.stops_by(),
        "time_limit_s": theirs("time_limit").or(fast.then(|| json!(crate::mode::FAST_TIME_LIMIT_S))),
    });
    if let Some(p) = &spot.payoffs {
        meta["table"] = p.table_in_words();
    }
    // Named also where there is none (docs/reference/saves.md).
    meta["held"] = json!(spot.nodelocks.held);
    // Nodelocks changed and nothing solved them yet: what the file shows is the play before them.
    meta["stale"] = spot.nodelocks.stale.as_ref().map_or(json!(false), |why| json!(why));
    meta["ladders"] = json!(spot.ladders.iter().cloned().map(ladder_of_a_file).collect::<Vec<_>>());
    let left_out = left_out(spot, path)?;
    if !left_out.is_empty() && !native_path(path) {
        // For whoever opens the .cfr: said then too.
        meta[super::resolve::LEFT_OUT] = json!(left_out);
    }
    let said = |mut saved: Value| {
        if !left_out.is_empty() {
            saved["warnings"] = json!(left_out);
        }
        saved
    };
    if native_path(path) {
        // The settings travel inside the file; no sidecar.
        if !spot.spec.is_object() {
            return Err("only a spot solved by theta (postflop_solve) can be saved: one made by upi commands has no settings to open it with".into());
        }
        let last_iterate = spot.fast && spot.engine.last_iterate();
        let pace = json!(super::pace::Pace::of(&spec, spot.pace.as_ref(), last_iterate)?);
        meta["target"].as_object_mut().into_iter().for_each(|t| t.extend(pace.as_object().unwrap().clone()));
        meta["summary"] = super::summary::of_spot(spot, &spec);
        // What the ends pay is not in the fingerprint (the last bit differs between machines): said, and compared on opening.
        meta["pot_worth"] = spot.payoffs.as_ref().map(|p| p.pot_worth(spot.pot)).transpose()?.unwrap_or_default();
        // What opening builds the spot from (`resolved`); "spot" is what was typed, to fill the form again.
        if let Some(i) = spot.inputs.clone() {
            super::blinds::for_a_file(i.ante)?;
            if spot.upi_touched {
                i.still(&mut spot.engine)?;
            }
            meta["inputs"] = json!(*i);
        }
        // Lines as every file writes them (`theta_postflop::line`; the sidecar of a .cfr has Pio's).
        // Decisions locked otherwise than by Theta's nodelock (PioSolver's commands): their locks are in the records; the names, for whoever cannot use those.
        meta[RAW] = json!(spot.engine.locked_paths()?.into_iter().filter(|p| !spot.locked.contains(p)).collect::<Vec<_>>());
        // A player model's nodelocks are among those: who plays as one and how its numbers were fitted (never its name: it may be somebody's).
        meta[MODEL] = spot.nodelocks.model.clone().unwrap_or(Value::Null);
        for k in ["locked", "held", RAW] {
            let list: Vec<String> = serde_json::from_value(meta[k].take()).map_err(|e| format!("{k}: {e}"))?;
            meta[k] = json!(list.iter().map(|p| theta_postflop::line::to_file(p)).collect::<Result<Vec<_>, _>>()?);
        }
        ladder_lines(&mut meta["ladders"], &theta_postflop::line::to_file)?;
        ladder_players(&mut meta["ladders"], true);
        // (In `inputs`.)
        ["pot", "stack", "board", "format"].iter().for_each(|k| drop(meta.as_object_mut().and_then(|m| m.shift_remove(*k))));
        spot.engine.save_native(path, &meta.to_string(), strategy16).map_err(|e| format!("saving {path}: {e}"))?;
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        return Ok(said(json!({"file": path, "format": "theta", "precision": if strategy16 { "strategy16" } else { "f32" }, "bytes": bytes})));
    }
    if strategy16 {
        return Err(ONLY_THETA.into());
    }
    if let Some(why) = spot.engine.with_game(|g| theta_pio::cfr_refusal(g))? {
        return Err(why.into());
    }
    spot.engine.cfr(&format!("dump_tree {path}")).map_err(|e| format!("saving {path}: {e}"))?;
    weight::note(&mut meta, spot)?;
    if spot.fast {
        // A lock of Pio's commands opens as Theta's nodelock: on the list, or no unlock_all would find it.
        let mut listed = spot.locked.clone();
        for path in spot.engine.locked_paths()? {
            if spot.engine.has_pios_lock(&path)? && !listed.contains(&path) {
                listed.push(path);
            }
        }
        meta["locked"] = json!(listed);
    }
    if spec.is_object() {
        meta[super::cfr_tree::KEY] = json!(super::cfr_tree::digest(&spot.engine)?);
    }
    if let Some(hands) = super::cfr_locks::written(spot)? {
        meta[super::cfr_locks::KEY] = hands;
    }
    let settings = sidecar(path);
    theta_runtime::files::write_over(settings.as_ref(), serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| {
        // The tree is the new one already: the settings of the file before it would be read as its own.
        let _ = std::fs::remove_file(&settings);
        format!("writing {settings}: {e}")
    })?;
    Ok(said(json!({"file": path, "settings": sidecar(path)})))
}

// ---------------------------------------------------------------- postflop_save

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SaveArgs {
    handle: String,
    save: String,
    #[serde(default)]
    precision: Option<String>,
    #[serde(default)]
    ante: Option<f64>,
    #[serde(default)]
    ante_type: Option<crate::equity::AnteKind>,
}

pub fn save_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle", "save"], "properties": {
        "handle": {"type": "string"},
        "save": {"type": "string", "description": "The file to write: .theta (or no extension) for theta's own format (settings, every regret and strategy sum, locks; compressed, exact on load)."},
        "precision": {"type": "string", "enum": ["f32", "strategy16"], "description": "For .theta: f32 (default, exact) or strategy16 (average strategies in 16 bits, smaller, for viewing)."},
        "ante": {"type": "number", "minimum": 0, "description": "The ante of the hand, in the spot's chips (0: none), for a spot that was solved without saying it: every file says it. What the spot says already is not changed."},
        "ante_type": {"type": "string", "enum": ["regular", "bb_ante_first", "bb_blind_first"], "description": "Who posts it, with an ante above 0 (as in postflop_solve)."},
    }})
}

pub fn save(args: &Value) -> Result<Output, String> {
    let a: SaveArgs = crate::parse(args)?;
    super::cfr_parked::saves(&a.save)?;
    save_any(a)
}

pub(super) fn save_any(a: SaveArgs) -> Result<Output, String> {
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    let strategy16 = strategy16("precision", a.precision.as_deref())?;
    // (No file, no word about the ante either: the next save may give another.)
    let own = (spot.inputs.clone(), spot.spec.clone());
    let saved = match say_ante(&mut spot, a.ante, a.ante_type).and_then(|()| save_spot(&mut spot, &a.save, strategy16)) {
        Ok(saved) => saved,
        Err(e) => {
            (spot.inputs, spot.spec) = own;
            return Err(e);
        }
    };
    let warned: String = saved["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|w| format!("\nnot in the file: {w}")).collect();
    Ok(Output { text: format!("saved {} to {}{warned}", a.handle, a.save), json: saved })
}
