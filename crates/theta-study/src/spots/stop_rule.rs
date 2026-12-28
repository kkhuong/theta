//! By which rule the solves of an open spot stop (`accuracy_of`, `theta_runtime::gains::Rule`).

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

    /// A solve that goes on by another rule than the one before (`accuracy_of`); None: as before.
    pub(crate) fn stop_by(&mut self, rule: Option<Rule>) {
        if let Some(r) = rule {
            self.rule = r;
            if self.spec.is_object() {
                self.spec[Rule::KEY] = json!(r);
            }
        }
    }
}
