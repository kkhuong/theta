//! When a solve looks at its accuracy and what it does where a last iterate spikes at the end, everything filled in: a file's `settings.target` says it, and
//! a solve that goes on goes by it, not by what the program of the day fills in.

use super::{said, CheckTiming};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Iterations between two looks.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub(super) enum Every {
    Iterations(u64),
    /// A share of those done, within bounds.
    Growing { part_of_those_done: f64, least: u64, most: u64 },
}

impl Every {
    pub fn after(self, done: u64) -> u64 {
        match self {
            Every::Iterations(n) => n.max(1),
            Every::Growing { part_of_those_done, least, most } => ((done as f64 * part_of_those_done) as u64).max(least).min(most).max(1),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Pace {
    pub check_every: Every,
    /// "predict": looks that cannot meet the target yet are left out; "fixed": none is.
    pub check_timing: String,
    pub spike_guard: bool,
    pub spike_grace: f64,
}

impl Pace {
    /// By what was typed (`spec`), else as `file`'s solve ran, else by the program. `last_iterate`: the answer is one.
    pub fn of(spec: &Value, file: Option<&Pace>, last_iterate: bool) -> Result<Pace, String> {
        let (on, grace) = crate::spike_guard::args_of(spec);
        let guard = crate::spike_guard::config(last_iterate, on.or(file.map(|p| p.spike_guard)), grace.or(file.map(|p| p.spike_grace)))?;
        let every = spec.get("check_every").and_then(Value::as_u64).filter(|n| *n > 0).map(Every::Iterations);
        let timing = match spec.get("check_timing").and_then(Value::as_str).or(file.map(|p| p.check_timing.as_str())) {
            Some(v) => CheckTiming::parse(Some(v)).map_err(|_| format!("check_timing \"{v}\": predict or fixed"))?,
            None => CheckTiming::from_env()?,
        };
        Ok(Pace {
            check_every: every.or(file.map(|p| p.check_every)).unwrap_or(Every::Growing { part_of_those_done: 0.25, least: 10, most: 50 }),
            check_timing: timing.name().into(),
            spike_guard: guard.on,
            spike_grace: guard.grace,
        })
    }

    /// From a file's `settings.target`. `same`: opened in the storage it was solved in; in another its answer may be a last iterate where it was none, and
    /// the guard is that storage's.
    pub fn of_file(target: &Value, path: &str, same: bool, last_iterate: bool) -> Result<Pace, String> {
        let p: Pace = serde_json::from_value(target.clone()).map_err(|e| said::file_unreadable(path).text(format!("{path}: the file does not say how its solve ran (settings.target): {e}")))?;
        match same {
            true => Ok(p),
            false => Ok(Pace { spike_guard: Pace::of(&json!({}), None, last_iterate)?.spike_guard, ..p }),
        }
    }
}
