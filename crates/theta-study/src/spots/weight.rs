//! The averaging weight (`cfr_variant`) of a 2-way solve whose call names none, and the one a saved solve goes on with.
//!
//! The rule itself is theta-postflop's `CfrVariant::automatic` (turns, and flops with one pot or more behind, average with
//! t^4). It reads the call's own `pot` and `stack`: `stack` is the effective stack (with uneven stacks the shorter one; the
//! two stacks of `table` only price the payouts), and no rounding of bet sizes (`chip_unit`) touches either.

use super::SolveArgs;
use serde_json::{json, Value};
use theta_postflop::kernel::{CfrVariant, KernelOptions};

/// What `cfr_variant` auto runs in a solve with averages. HRC mode keeps t^2 on every flop, as before 2026-12-24.
fn automatic(board: &str, pot: f64, stack: f64) -> CfrVariant {
    let cards = crate::mode::board_cards(board);
    if cards == 3 && theta_runtime::compat::hrc() {
        return CfrVariant::Dcfr;
    }
    CfrVariant::automatic(cards, pot, stack)
}

/// `cfr_variant` / `prune` of a solve (CPU kernel only); `compact`: the solve is in the compact storage.
pub(super) fn kernel_options(a: &SolveArgs, compact: bool) -> Result<KernelOptions, String> {
    let low = a.low_memory.unwrap_or(false) || compact;
    let variant = match a.cfr_variant.as_deref().filter(|v| *v != "auto") {
        Some(v) => CfrVariant::parse(v)?,
        // Low memory: DCFR+ has the best last iterate (results/experiments_2026-12-14.md, E3).
        None if low => CfrVariant::DcfrPlus,
        None if a.algorithm.as_deref().is_none_or(|x| x == "theta") => automatic(&a.board, a.pot, a.stack),
        None => Default::default(),
    };
    if variant == CfrVariant::IregPrmPlus {
        return Err("cfr_variant ireg-prm+ is not offered: it does not converge on turns (results/experiments_2026-12-14.md, E2); iro-prm+ is the scale-invariant variant".into());
    }
    if low && !variant.clips_regrets() {
        return Err(format!("low_memory (and storage compact) needs a variant that keeps regrets at or above 0 (dcfr+, the default with low_memory; pcfr+, sapcfr+, ...), not {}", variant.name()));
    }
    Ok(KernelOptions {
        variant,
        prune: a.prune.unwrap_or(false).then(Default::default),
        last_iterate: low || variant.last_iterate_only(),
    })
}

/// The weight a spot's settings run (`cfr_variant`, else the automatic one); None: another variant, no averages, or Pio's
/// algorithms.
pub(super) fn of(spec: &Value) -> Option<CfrVariant> {
    let theta = spec["algorithm"].as_str().is_none_or(|x| x == "theta");
    let sums = spec["low_memory"] != true && !spec["storage"].as_str().is_some_and(|s| s.starts_with("compact"));
    if !theta || !sums {
        return None;
    }
    let v = match spec["cfr_variant"].as_str().filter(|v| *v != "auto") {
        Some(name) => CfrVariant::parse(name).ok()?,
        None => automatic(spec["board"].as_str()?, spec["pot"].as_f64()?, spec["stack"].as_f64()?),
    };
    v.averaging().is_some().then_some(v)
}

/// A saved solve's settings `spec` with the weight its averages were `built` with (None: it has none). Where that is not
/// what the settings would run today (a t^2 flop saved before flops averaged with t^4), they name it from now on, so that
/// going on neither starts the averages again nor passes for the new default.
pub(super) fn keep(spec: &mut Value, built: Option<u8>) {
    let Some(now) = of(spec) else { return };
    if spec["cfr_variant"].as_str().is_some_and(|v| v != "auto") || now.averaging() == built {
        return;
    }
    if let Some(v) = built.and_then(CfrVariant::of_averaging) {
        spec["cfr_variant"] = json!(v.name());
    }
}

/// Notes in a `.cfr`'s settings file the weight of its averages, where it is not t^2 (a `.theta` file says it itself); 0:
/// it holds a last iterate (low memory, the compact storage), no averages.
pub(super) fn note(meta: &mut Value, averaging: u8, last_iterate: bool) {
    let g = if last_iterate { 0 } else { averaging };
    if g != 2 {
        meta["averaging"] = json!(g);
    }
}

/// The weight [`note`] left in a settings file (None: nothing was solved, or a last iterate).
pub(super) fn noted(meta: &Value) -> Option<u8> {
    let g = meta["averaging"].as_u64().map_or(2, |g| g as u8);
    (meta["iterations"].as_u64().unwrap_or(0) > 0 && g > 0).then_some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a saved spot runs when it is opened again: the weight it was built with, named only where today's rule differs.
    /// (Turns and rivers here: flops depend on the process-wide HRC mode, theta-api's tests/flop_default_weight*.rs.)
    #[test]
    fn a_saved_solve_keeps_its_weight() {
        let spec = |board: &str, more: Value| {
            let mut s = json!({"board": board, "pot": 10, "stack": 20, "oop_range": "AA", "ip_range": "KK"});
            s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            s
        };
        let kept = |mut s: Value, built: Option<u8>| {
            keep(&mut s, built);
            s["cfr_variant"].as_str().map(str::to_string)
        };
        // An old t^2 turn, one of today, one with nothing solved or a last iterate.
        for board in ["Ks7d2c5h", "Ks 7d 2c 5h"] {
            assert_eq!(kept(spec(board, json!({})), Some(2)).as_deref(), Some("dcfr"));
            assert_eq!(kept(spec(board, json!({"cfr_variant": "auto"})), Some(2)).as_deref(), Some("dcfr"));
            assert_eq!(kept(spec(board, json!({})), Some(4)), None);
            assert_eq!(kept(spec(board, json!({})), None), None);
        }
        assert_eq!(kept(spec("Ks7d2c5h9s", json!({})), Some(2)), None, "a river: t^2 is today's too");
        // A choice stays, whatever the file holds; the storages without averages and Pio's algorithms name nothing.
        assert_eq!(kept(spec("Ks7d2c5h", json!({"cfr_variant": "dcfr-g3"})), Some(2)).as_deref(), Some("dcfr-g3"));
        for more in [json!({"low_memory": true}), json!({"storage": "compact"}), json!({"storage": "compact_avg"}), json!({"algorithm": "pio_cfr"})] {
            assert_eq!(kept(spec("Ks7d2c5h", more), Some(2)), None);
        }
        // The settings file beside a .cfr.
        let mut meta = json!({"iterations": 40});
        assert_eq!(noted(&meta), Some(2));
        note(&mut meta, 4, false);
        assert_eq!(noted(&meta), Some(4));
        note(&mut meta, 2, true);
        assert_eq!(noted(&meta), None);
        assert_eq!(noted(&json!({"iterations": 0})), None);
    }
}
