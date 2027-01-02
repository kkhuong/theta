//! The study mode around the solve cache (theta-study's `mode`: Fast or Default, the owner's spec 2026-12-17). Only the
//! orchestration is here: which arguments run, the Fast question's look-up of the Default answer in the cache, and
//! the schema. What each mode means is theta-study's.

use crate::{cache, Output};
use serde_json::Value;
use theta_study::mode::{self, DefaultStops, Mode, Source};

/// A call of `postflop_solve` or `nash` that names a mode.
pub(crate) fn call(name: &str, args: &Value, m: Mode) -> Result<Output, String> {
    let dflt = mode::default_args(args);
    // (Its fault is told after the operation has read the call: what is wrong with the arguments, the operation says.)
    let stops = DefaultStops::of(&dflt);
    let run = match m {
        Mode::Default => dflt.clone(),
        Mode::Fast => mode::fast_args(name, args)?,
    };
    // Solved before in Default mode (a fast pack): that exact answer, at once. Where the call itself says how far to solve, both modes ask the same: what is
    // kept is this call's own answer then, and says so as a solve does.
    if run != dflt {
        if let Some(mut hit) = cache::Cache::from_env().and_then(|kept| kept.answer(name, &dflt)) {
            mode::describe(name, m, Source::DefaultFromCache, &stops?, &mut hit.json, &mut hit.text)?;
            return Ok(hit);
        }
    }
    let mut out = cache::through(name, &run, |a| crate::call_uncached(name, a))?;
    mode::describe(name, m, Source::Asked, &stops?, &mut out.json, &mut out.text)?;
    Ok(out)
}

/// Adds `mode` to the schema of `nash` (postflop_solve's own schema has it).
pub(crate) fn document(list: &mut [crate::Operation]) {
    for op in list.iter_mut().filter(|o| o.name == "nash") {
        if let Some(props) = op.input_schema.get_mut("properties").and_then(Value::as_object_mut) {
            props.insert("mode".into(), mode::schema());
        }
    }
}
