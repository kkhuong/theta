//! By which rule the solves of an open spot stop (`accuracy_of`, `theta_runtime::gains::Rule`), and what of a call only says when to stop.

use super::*;

/// An open spot's solves stop by `rule` from now on (the solve cache: an answer solved by the other rule).
pub fn stop_by(handle: &str, rule: Rule) -> Result<(), String> {
    get(handle)?.lock().unwrap().stop_by(Some(rule));
    Ok(())
}

impl Spot {
    /// The number its solves hold their accuracy against. Pio's algorithms stop by the average of the two gains, as Pio does, whatever was asked.
    pub(crate) fn stops_by(&self) -> Rule {
        if self.fast { self.rule } else { Rule::Average }
    }

    /// What is solved from here on stops by `rule`; None: as before. For a copy, and an answer of the cache that is as exact as `rule` asks; a call on an
    /// open spot goes through [`Spot::solve_by`].
    pub(crate) fn stop_by(&mut self, rule: Option<Rule>) {
        self.rule = rule.unwrap_or(self.rule);
    }

    /// `solve` by the rule a call names (`accuracy_of`; None: as before). The spot, and so its file, says that rule from then on only where the call
    /// iterated: a nodelock without a solve leaves the strategies as another rule left them.
    pub(crate) fn solve_by<T>(&mut self, rule: Option<Rule>, solve: impl FnOnce(&mut Spot) -> Result<T, String>) -> Result<T, String> {
        let (before, done) = (self.rule, self.iterations);
        self.stop_by(rule);
        let out = solve(self);
        if self.iterations == done {
            self.rule = before;
        }
        out
    }
}

/// Whether the call asks for Fast mode (crate::mode).
pub(super) fn is_fast(a: &SolveArgs) -> Result<bool, String> {
    Ok(match a.mode.as_deref() {
        None => false,
        Some(m) => crate::mode::Mode::parse(m)? == crate::mode::Mode::Fast,
    })
}

/// A spec without what only the mode decides: the question a Default call of the same spot asks.
pub(super) fn fast_question(spec: &Value) -> Value {
    let mut q = spec.clone();
    if let Some(m) = q.as_object_mut() {
        for k in ["mode", "accuracy", Rule::KEY, "time_limit", "check_every"] {
            m.remove(k);
        }
    }
    q
}
