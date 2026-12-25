//! Writing a spot to a file, and what must be known of the file before a solve that ends in one.

use super::{said, sidecar, weight, SolveArgs, Spot};
use serde_json::{json, Value};

/// Whether a save path asks for theta's native format: `.theta` or no extension (Pio's `.cfr` otherwise).
pub(super) fn native_path(path: &str) -> bool {
    theta_save::native::wants_theta(path)
}

/// `save` and `save_precision` of a solve, before it runs: what is wrong with them must not be found out once the tree is solved.
pub(super) fn check_save(a: &SolveArgs) -> Result<(), String> {
    let Some(path) = a.save.as_deref().filter(|_| !a.estimate_only) else { return Ok(()) };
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
const MACHINE: [&str; 2] = ["device", "gpu_share"];

/// Takes [`MACHINE`]'s settings out: of a file being written, and of an older file being opened.
pub(super) fn without_machine(spec: &mut Value) {
    if let Some(m) = spec.as_object_mut() {
        MACHINE.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
}

/// Writes the spot. An error leaves it open as it was.
///
/// The file may be opened on another person's computer (docs/reference/saves.md): nothing of this machine goes into it.
pub(super) fn save_spot(spot: &mut Spot, path: &str, strategy16: bool) -> Result<Value, String> {
    let mut spec = spot.spec.clone();
    without_machine(&mut spec);
    let meta = json!({
        "format": "theta postflop 1", "spot": &spec, "pot": spot.pot, "stack": spot.stack, "board": spot.board,
        "iterations": spot.iterations, "results": {"ev": spot.results.ev, "mes": spot.results.mes, "exploitability": spot.results.exploitability},
        "locked": spot.locked,
    });
    let mut meta = meta;
    if let Some(p) = &spot.payoffs {
        meta["payoffs"] = p.in_words();
    }
    let theirs = |k: &str| spec.get(k).filter(|v| !v.is_null()).cloned();
    meta["target"] = json!({
        "accuracy_pct": theirs("accuracy").unwrap_or_else(|| json!(crate::mode::default_accuracy_pct(crate::mode::board_cards(&spot.board)))),
        "max_iterations": theirs("max_iterations").unwrap_or_else(|| json!(crate::mode::default_max_iterations(crate::mode::board_cards(&spot.board)))),
    });
    if !spot.nodelocks.held.is_empty() {
        // Only when there are some, as ladders: a save without them stays byte for byte as before.
        meta["held"] = json!(spot.nodelocks.held);
    }
    if !spot.ladders.is_empty() {
        // Only when there are some: a save without ladders stays byte for byte as before.
        meta["ladders"] = json!(spot.ladders);
    }
    if native_path(path) {
        // The settings travel inside the file; no sidecar.
        if !spot.spec.is_object() {
            return Err("only a spot solved by theta (postflop_solve) can be saved as .theta; save it as .cfr".into());
        }
        spot.engine.save_native(path, &meta.to_string(), strategy16).map_err(|e| format!("saving {path}: {e}"))?;
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        return Ok(json!({"file": path, "format": "theta", "precision": if strategy16 { "strategy16" } else { "f32" }, "bytes": bytes}));
    }
    if strategy16 {
        return Err(ONLY_THETA.into());
    }
    if let Some(why) = spot.engine.with_game(|g| theta_pio::cfr_refusal(g))? {
        return Err(why.into());
    }
    spot.engine.cmd(&format!("dump_tree {path}")).map_err(|e| format!("saving {path}: {e}"))?;
    weight::note(&mut meta, spot)?;
    let settings = sidecar(path);
    theta_runtime::files::write_over(settings.as_ref(), serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| {
        // The tree is the new one already: the settings of the file before it would be read as its own.
        let _ = std::fs::remove_file(&settings);
        format!("writing {settings}: {e}")
    })?;
    Ok(json!({"file": path, "settings": sidecar(path)}))
}
