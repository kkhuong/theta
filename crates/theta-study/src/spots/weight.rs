//! The averaging weight (`cfr_variant`) of a 2-way solve whose call names none, and the one a saved solve goes on with.
//!
//! The rule itself is theta-postflop's `CfrVariant::automatic` (turns, and flops with one pot or more behind, average with
//! t^4). It reads the call's own `pot` and `stack`: `stack` is the effective stack (with uneven stacks the shorter one; the
//! two stacks of `table` only price the payouts), and no rounding of bet sizes (`chip_unit`) touches either.

use super::SolveArgs;
use serde_json::{json, Value};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::support::{refusal, Ask, Method, Solver};

/// What `cfr_variant` auto runs in a solve with averages. HRC mode keeps t^2 on every flop, as before 2026-12-24.
fn automatic(board: &str, pot: f64, stack: f64) -> CfrVariant {
    let cards = crate::mode::board_cards(board);
    if cards == 3 && theta_runtime::compat::hrc() {
        return CfrVariant::Dcfr;
    }
    CfrVariant::automatic(cards, pot, stack)
}

/// Said where linear averaging was asked to prune, by a call or by a file solved so before 2026-12-28.
pub(crate) const LINEAR_NEVER_PRUNES: &str = "prune is off for linear: with it a solve converges far more slowly";

/// Whether `variant` (by name) was asked to prune and does not: the engine's rule (`KernelOptions::as_run`).
fn prunes_in_vain(variant: Option<&str>, prune: Option<bool>) -> bool {
    let asked = |v| KernelOptions { variant: v, prune: Some(Default::default()), last_iterate: false };
    prune == Some(true) && variant.and_then(|v| CfrVariant::parse(v).ok()).is_some_and(|v| asked(v).as_run().prune.is_none())
}

/// A call's `prune` as it runs, for the spot's settings.
pub(super) fn prune_of(a: &SolveArgs) -> Option<bool> {
    a.prune.map(|p| p && !prunes_in_vain(a.cfr_variant.as_deref(), a.prune))
}

/// Settings `spec` with `prune` as it runs; what to say where they asked for more.
pub(crate) fn prune_as_run(spec: &mut Value) -> Option<String> {
    prunes_in_vain(spec["cfr_variant"].as_str(), spec["prune"].as_bool()).then(|| {
        spec["prune"] = json!(false);
        LINEAR_NEVER_PRUNES.into()
    })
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
    if let Some(why) = refusal(&Ask { sums: !low, method: Method::Two(variant), ..Ask::PLAIN }, Solver::Cpu) {
        return Err(why.text);
    }
    Ok(KernelOptions {
        variant,
        prune: a.prune.unwrap_or(false).then(Default::default),
        last_iterate: low || variant.last_iterate_only(),
    }
    .as_run())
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

/// The settings `spec` of a `.theta` file with the method its numbers were solved by (`Index::method`), which a solve that goes on keeps: named where
/// they name none, or another, than the file, so that today's automatic choice says nothing. `last_iterate`: the file's storage keeps no averages.
pub(super) fn as_solved(spec: &mut Value, (name, pruning): (&str, bool), last_iterate: bool) -> Result<(), String> {
    const PIOS: [&str; 5] = ["pio_auto", "original_pio", "pio_cfr", "v4_large", "v4_small"];
    let Ok(variant) = CfrVariant::parse(name) else {
        if !PIOS.contains(&name) {
            return Err(theta_runtime::fault::said::file_version(Some(true)).text(format!("the file was solved with an algorithm this Theta does not know ({name}): update Theta")));
        }
        spec["algorithm"] = json!(if name == "pio_auto" { "auto" } else { name });
        return Ok(());
    };
    if spec["algorithm"].as_str().is_some_and(|x| x != "theta") {
        spec["algorithm"] = json!("theta");
    }
    let named = spec["cfr_variant"].as_str().filter(|v| *v != "auto").and_then(|v| CfrVariant::parse(v).ok());
    let now = named.unwrap_or_else(|| match last_iterate {
        true => CfrVariant::DcfrPlus,
        false => automatic(spec["board"].as_str().unwrap_or(""), spec["pot"].as_f64().unwrap_or(0.0), spec["stack"].as_f64().unwrap_or(0.0)),
    });
    if now != variant {
        spec["cfr_variant"] = json!(variant.name());
    }
    if spec["prune"].as_bool().unwrap_or(false) != pruning {
        spec["prune"] = json!(pruning);
    }
    Ok(())
}

/// Notes in a `.cfr`'s settings file the weight of its averages (a `.theta` file says it itself); 0: it holds a last iterate
/// (low memory, the compact storage), no averages. A spot opened from a `.cfr` and not solved since hands on what that file
/// said (`Spot::built`), nothing where it said nothing.
pub(super) fn note(meta: &mut Value, spot: &super::Spot) -> Result<(), String> {
    let e = &spot.engine;
    let g = match e.iteration()? {
        0 => spot.built,
        _ if e.last_iterate() => Some(0),
        // Another variant's averages, or those of Pio's algorithms, are of no power of t: the settings name them.
        _ if !spot.fast || e.cfr_variant()?.averaging().is_none() => None,
        _ => Some(e.averaging()?),
    };
    if let Some(g) = g {
        meta["averaging"] = json!(g);
    }
    Ok(())
}

/// What [`note`] left in a settings file. None: a file from before 2026-12-25, which may hold either weight. Solving on starts
/// the averages again whatever they were (Pio's format keeps no regrets: a loaded `.cfr` is at iteration 0, and iteration 1
/// drops the sums), so such a file is solved with today's automatic weight, and no answer names the one it was built with.
pub(super) fn noted(meta: &Value) -> Option<u8> {
    meta["averaging"].as_u64().map(|g| g as u8)
}

/// What a loaded `.cfr` is solved on with (a nodelock, trust, more iterations). Its tree always holds averages, so where the
/// settings name no variant it is the automatic weight, also for a spot that was solved without averages. None: one of Pio's algorithms.
pub(super) fn after_load(spec: Option<&Value>, board: &str, pot: f64, stack: f64) -> Option<CfrVariant> {
    let Some(s) = spec.filter(|s| s.is_object()) else { return Some(automatic(board, pot, stack)) };
    let unnamed = s["cfr_variant"].as_str().is_none_or(|v| v == "auto") && s["algorithm"].as_str().is_none_or(|x| x == "theta");
    // (A variant of no averaging weight by its name; one with a last iterate only cannot go on from averages.)
    let named = || s["cfr_variant"].as_str().and_then(|v| CfrVariant::parse(v).ok()).filter(|v| v.averaging().is_none() && !v.last_iterate_only());
    of(s).or_else(named).or_else(|| unnamed.then(|| automatic(board, s["pot"].as_f64().unwrap_or(pot), s["stack"].as_f64().unwrap_or(stack))))
}

/// `cfr_variant` as an answer names it: where the settings name one, where the averages are weighted by another power than t^2, and on
/// every flop, whose automatic weight depends on the SPR. A `.cfr` not solved since it was opened: what the file recorded, else none.
pub(super) fn named(spot: &super::Spot) -> Result<Option<&'static str>, String> {
    let chosen = spot.spec.get("cfr_variant").is_some();
    let loaded = spot.engine.iteration()? == 0 && spot.iterations > 0;
    let v = if loaded {
        let settings = || spot.spec["cfr_variant"].as_str().filter(|v| *v != "auto").and_then(|v| CfrVariant::parse(v).ok());
        match spot.built.and_then(CfrVariant::of_averaging).or_else(settings) {
            Some(v) => v,
            None => return Ok(None),
        }
    } else {
        spot.engine.cfr_variant()?
    };
    let on_flop = crate::mode::board_cards(&spot.board) == 3;
    Ok((chosen || spot.fast && v.averaging().is_some_and(|g| g != 2 || on_flop)).then(|| v.name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a saved spot runs when it is opened again: the weight it was built with, named only where today's rule differs.
    /// (Turns and rivers here: flops depend on the process-wide HRC mode, theta-api's tests/flop_default_weight*.rs.)
    #[test]
    fn a_saved_solve_keeps_its_weight() {
        let spec = |board: &str, more: Value| {
            let mut s = json!({"board": board, "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA", "ip_range": "KK"});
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
        // The settings file beside a .cfr: no note is no weight, not t^2.
        assert_eq!([json!({}), json!({"averaging": 2}), json!({"averaging": 0})].map(|m| noted(&m)), [None, Some(2), Some(0)]);
        // Solving on after opening one: the settings' choice, else the automatic weight, also where the storage kept no averages.
        let on = |more: Value, pot: f64, stack: f64| after_load(Some(&spec("Ks7d2c5h", more)), "Ks7d2c5h", pot, stack).map(|v| v.name());
        assert_eq!(on(json!({}), 10.0, 20.0), Some("dcfr-g4"));
        assert_eq!(on(json!({"cfr_variant": "dcfr"}), 10.0, 20.0), Some("dcfr"));
        assert_eq!(on(json!({"storage": "compact"}), 10.0, 20.0), Some("dcfr-g4"));
        assert_eq!(on(json!({"cfr_variant": "pcfr+"}), 10.0, 20.0), Some("pcfr+"));
        assert_eq!(on(json!({"algorithm": "pio_cfr"}), 10.0, 20.0), None);
        // A Pio file without settings.
        assert_eq!([after_load(None, "Ks7d2c5h", 10.0, 20.0), after_load(None, "Ks7d2c5h9s", 10.0, 20.0)], [Some(CfrVariant::DcfrG4), Some(CfrVariant::Dcfr)]);
    }
}
