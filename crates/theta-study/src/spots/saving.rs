//! Writing a spot to a file, and what must be known of the file before a solve that ends in one.

use super::contents::Contents;
use super::{get, said, sidecar, weight, Deserialize, Output, SolveArgs, Spot};
use serde::Serialize;
use serde_json::{json, Value};
use theta_runtime::choice::Choice;
use theta_runtime::stored::Precision;

/// Whether a save path asks for theta's native format: `.theta` or no extension (Pio's `.cfr` otherwise).
pub(super) fn native_path(path: &str) -> bool {
    theta_save::native::wants_theta(path)
}

/// `save` and `save_precision` of a solve, before it runs: what is wrong with them must not be found out once the tree is solved.
pub(super) fn check_save(a: &SolveArgs) -> Result<(), String> {
    let Some(path) = a.save.as_deref().filter(|_| !a.estimate_only) else { return Ok(()) };
    super::cfr_parked::saves(path)?;
    super::blinds::for_a_file(a.ante)?;
    if native_path(path) {
        // (A .cfr makes the folders it needs, `dump_tree`.)
        return theta_runtime::files::check_writable(std::path::Path::new(path)).map_err(|e| said::file(path, &e).text(format!("saving {path}: {e}")));
    }
    if a.save_precision == Some(Precision::Strategy16) {
        return Err(ONLY_THETA.into());
    }
    Ok(())
}

const ONLY_THETA: &str = "precision applies to .theta files; a .cfr always has 16-bit strategies";

/// `save_precision`, by which name a wrong one is refused.
pub(super) fn save_precision<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Precision>, D::Error> {
    let word = Option::<String>::deserialize(d)?;
    word.map(|w| Precision::read(&w)).transpose().map_err(|e| serde::de::Error::custom(format!("save_{e}")))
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
    if spot.kept.typed.as_ref().and_then(|a| a.pio()).is_some_and(|p| p.keeps_counters()) {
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
    let Some(inputs) = spot.kept.inputs.as_ref() else { return Ok(()) };
    if ante.is_none() && kind.is_none() {
        return Ok(());
    }
    let now = inputs.blinds()?;
    let given = super::blinds::Blinds { ante: None, ante_type: None, ..now }.with_ante(ante, kind)?;
    if now.ante.is_some() {
        let same = now.ante == given.ante && (now.ante == Some(0.0) || now.ante_type == given.ante_type);
        return if same { Ok(()) } else { Err(said::ante("ante").text(format!("the spot says its ante, {}: a save does not change it", now.ante.unwrap_or_default()))) };
    }
    spot.kept.inputs = Some(std::sync::Arc::new(inputs.with_ante(given)));
    if let Some(a) = &mut spot.kept.typed {
        given.say(&mut a.small_blind, &mut a.big_blind, &mut a.ante, &mut a.ante_type, a.equity.as_ref());
    }
    Ok(())
}

/// A file that was written.
#[derive(Debug, Serialize)]
pub(super) struct Saved {
    file: String,
    /// Of a `.theta` file, as `precision` and `bytes`; of a `.cfr` its `settings`' file.
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    precision: Option<Precision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<String>,
    /// What of the spot is not in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
}

/// Writes the spot. An error leaves it open as it was.
///
/// The file may be opened on another person's computer (docs/reference/saves.md): nothing of this machine goes into it.
pub(super) fn save_spot(spot: &mut Spot, path: &str, strategy16: bool) -> Result<Saved, String> {
    if spot.study_of.is_some() && spot.study_of == theta_runtime::tempdir::canonical(path.as_ref()).ok() && spot.engine.with_game(|g| g.notes.strategy_only)? {
        return Err(format!("{path} holds the full solve, and this spot was opened from it to study, with the strategies alone: writing it would lose the rest. Save it under another name"));
    }
    let contents = Contents::of(spot)?;
    let left_out = left_out(spot, path)?;
    let warnings = Some(left_out.clone()).filter(|l| !l.is_empty());
    if native_path(path) {
        // The settings travel inside the file; no sidecar.
        if spot.kept.typed.is_none() {
            return Err("only a spot solved by theta (postflop_solve) can be saved: one made by upi commands has no settings to open it with".into());
        }
        if let Some(i) = spot.kept.inputs.clone() {
            super::blinds::for_a_file(i.ante)?;
            if spot.upi_touched {
                i.still(&mut spot.engine)?;
            }
        }
        spot.engine.save_native(path, &contents.for_the_writer(spot).to_string(), strategy16).map_err(|e| format!("saving {path}: {e}"))?;
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        return Ok(Saved { file: path.into(), format: Some("theta"), precision: Some(if strategy16 { Precision::Strategy16 } else { Precision::F32 }), bytes: Some(bytes), settings: None, warnings });
    }
    if strategy16 {
        return Err(ONLY_THETA.into());
    }
    if let Some(why) = spot.engine.with_game(|g| theta_pio::cfr_refusal(g))? {
        return Err(why.into());
    }
    spot.engine.cfr(&format!("dump_tree {path}")).map_err(|e| format!("saving {path}: {e}"))?;
    let mut contents = contents;
    if spot.fast {
        // A lock of Pio's commands opens as Theta's nodelock: on the list, or no unlock_all would find it.
        for path in spot.engine.locked_paths()? {
            if spot.engine.has_pios_lock(&path)? && !contents.kept.locked.contains(&path) {
                contents.kept.locked.push(path);
            }
        }
    }
    let mut meta = json!(contents);
    if !left_out.is_empty() {
        // For whoever opens the .cfr: said then too.
        meta[super::resolve::LEFT_OUT] = json!(left_out);
    }
    weight::note(&mut meta, spot)?;
    if spot.kept.typed.is_some() {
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
    Ok(Saved { file: path.into(), format: None, precision: None, bytes: None, settings: Some(sidecar(path)), warnings })
}

// ---------------------------------------------------------------- postflop_save

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SaveArgs {
    handle: String,
    save: String,
    #[serde(default)]
    precision: Option<Precision>,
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
    let strategy16 = a.precision == Some(Precision::Strategy16);
    // (No file, no word about the ante either: the next save may give another.)
    let own = (spot.kept.inputs.clone(), spot.kept.typed.clone());
    let saved = match say_ante(&mut spot, a.ante, a.ante_type).and_then(|()| save_spot(&mut spot, &a.save, strategy16)) {
        Ok(saved) => saved,
        Err(e) => {
            (spot.kept.inputs, spot.kept.typed) = own;
            return Err(e);
        }
    };
    let warned: String = saved.warnings.iter().flatten().map(|w| format!("\nnot in the file: {w}")).collect();
    Ok(Output { text: format!("saved {} to {}{warned}", a.handle, a.save), json: json!(saved) })
}
