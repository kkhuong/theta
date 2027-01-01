//! When a solve looks at its accuracy and what it does where a last iterate spikes at the end, everything filled in: a file's `settings.target` says it, and
//! a solve that goes on goes by it, not by what the program of the day fills in.

use super::{CheckTiming, RunLimits};
use serde::{Deserialize, Serialize};

/// Iterations between two looks.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged, expecting = "a number of iterations, or {part_of_those_done, least, most}")]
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
    pub check_timing: CheckTiming,
    pub spike_guard: bool,
    pub spike_grace: f64,
}

impl Pace {
    /// Of a file.
    pub fn check(&self) -> Result<(), String> {
        let possible = match self.check_every {
            Every::Iterations(n) => n > 0,
            Every::Growing { part_of_those_done, least, most } => (0.0..=1.0).contains(&part_of_those_done) && least > 0 && least <= most,
        };
        if !possible {
            return Err(format!("check_every: {:?} cannot be", self.check_every));
        }
        if self.spike_grace.is_finite() && self.spike_grace >= 0.0 { Ok(()) } else { Err(format!("spike_grace: {} is below 0", self.spike_grace)) }
    }

    /// By what was typed (`asked`), else as `file`'s solve ran, else by the program. `last_iterate`: the answer is one.
    pub fn of(asked: &RunLimits, file: Option<&Pace>, last_iterate: bool) -> Result<Pace, String> {
        let guard = crate::spike_guard::config(last_iterate, asked.spike_guard.or(file.map(|p| p.spike_guard)), asked.spike_grace.or(file.map(|p| p.spike_grace)))?;
        let every = asked.check_every.filter(|n| *n > 0).map(Every::Iterations);
        let timing = asked.check_timing.or(file.map(|p| p.check_timing));
        Ok(Pace {
            check_every: every.or(file.map(|p| p.check_every)).unwrap_or(Every::Growing { part_of_those_done: 0.25, least: 10, most: theta_postflop::settle::MOST_BETWEEN_CHECKS }),
            check_timing: timing.unwrap_or_else(|| theta_runtime::environment::CHECK_TIMING.or(CheckTiming::Predict)),
            spike_guard: guard.on,
            spike_grace: guard.grace,
        })
    }

    /// Of a file that opened in another storage than it was solved in: its answer may be a last iterate where it was none, and the guard is that storage's.
    pub fn in_another_storage(self, last_iterate: bool) -> Result<Pace, String> {
        Ok(Pace { spike_guard: Pace::of(&RunLimits::default(), None, last_iterate)?.spike_guard, ..self })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the default pace the iterations between two checks fit one command of a GPU (`gpu_commands::MOST_IN_A_COMMAND`) and the spacing theta-postflop
    /// plans checks by.
    #[test]
    fn the_default_pace_is_one_command_between_checks() {
        for last_iterate in [false, true] {
            let pace = Pace::of(&RunLimits::default(), None, last_iterate).unwrap();
            for done in 0..2000 {
                let next = pace.check_every.after(done);
                assert!(next <= theta_postflop::gpu_commands::MOST_IN_A_COMMAND as u64, "after {done}: {next}");
                assert_eq!(next, theta_postflop::settle::spacing(done), "after {done}");
            }
        }
    }
}
