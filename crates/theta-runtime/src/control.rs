//! The control of a running operation: a cancel flag and a progress function, installed on the thread
//! that runs it (refactor phase 4: was theta-api's `control`, so that the services, theta-study and
//! theta-play, can look at it without the API).
//!
//! theta-api's `control::call_with` installs one for an operation ([`under`]); the work inside asks for it
//! with [`current`] (a Monte Carlo sampling for its cancel flag, a flop report to report each flop done).
//! theta-api's background jobs (`control::start`) are built on it.
//!
//! [`building`]: while an operation builds what it will show (a tree, equity tables, a saved hand), the control reaches
//! that work through [`crate::interrupt`] (moved here from theta-api in refactor phase 6, for the postflop sessions of
//! theta-study).

use serde_json::{json, Value};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Called with the progress of the work, a JSON object (the operation decides its fields).
pub type ProgressFn = Arc<dyn Fn(&Value) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Control {
    /// Set it to stop the work at its next check.
    pub cancel: Arc<AtomicBool>,
    pub progress: Option<ProgressFn>,
}

impl Control {
    /// Whether the work was told to stop, as a question a sampler can keep and ask from any thread.
    pub fn stopped(self) -> Arc<dyn Fn() -> bool + Send + Sync> {
        Arc::new(move || self.cancel.load(Ordering::Relaxed))
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Control>> = const { RefCell::new(None) };
}

struct Installed(Option<Control>);

impl Drop for Installed {
    fn drop(&mut self) {
        CURRENT.with(|c| *c.borrow_mut() = self.0.take());
    }
}

/// Runs `f` on this thread under `control`; the control that was there before comes back afterwards.
pub fn under<R>(control: Control, f: impl FnOnce() -> R) -> R {
    let _restore = Installed(CURRENT.with(|c| c.borrow_mut().replace(control)));
    f()
}

/// The control of the work running on this thread.
pub fn current() -> Option<Control> {
    CURRENT.with(|c| c.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_and_restored() {
        assert!(current().is_none());
        let outer = Control::default();
        outer.cancel.store(true, Ordering::Relaxed);
        under(outer, || {
            assert!(current().unwrap().cancel.load(Ordering::Relaxed));
            under(Control::default(), || assert!(!current().unwrap().cancel.load(Ordering::Relaxed)));
            assert!(current().unwrap().cancel.load(Ordering::Relaxed));
        });
        assert!(current().is_none());
    }
}

/// What an operation does before it has anything to show: it builds a tree
/// (`"tree"`), the equity tables of the enumerated engine (`"equities"`), or
/// reads a saved hand and its tables (`"loading"`). While the value returned
/// lives, or until [`building_done`], the control of this thread reaches that
/// work (`crate::interrupt`; a Future Game Simulation looks at it too):
/// its phases are reported as progress `{"phase", "status", "building": true}`
/// (with the counters of a sampling at 0), and a cancel ends the operation
/// with the error [`crate::interrupt::STOPPED`], since there is no result
/// yet to return.
pub fn building() -> Building {
    let Some(control) = current() else { return Building(None) };
    let started = std::time::Instant::now();
    let progress = control.progress.clone();
    let phase: Option<crate::interrupt::PhaseFn> = progress.map(|progress| {
        Arc::new(move |name: &'static str| {
            let status = match name {
                "tree" => "Building the tree",
                "equities" => "Calculating the equity tables",
                "loading" => "Loading",
                "results" => "Preparing the results",
                other => other,
            };
            progress(&json!({
                "phase": name, "status": status, "building": true, "deals": 0, "total": 0, "fraction": 0.0,
                "elapsed_ms": started.elapsed().as_millis() as u64, "deals_per_second": 0.0, "done": false, "cancelled": false,
            }));
        }) as crate::interrupt::PhaseFn
    });
    let watch = crate::interrupt::Watch { stop: control.cancel.clone(), phase };
    Building(Some(crate::interrupt::set(Some(watch))))
}

/// [`building`] for the making of the result of an operation that calculated
/// nothing: a hand that was only built or loaded takes its time to show (the
/// EVs of every decision), and giving that up loses nothing. Phase `"results"`.
pub fn results() -> Building {
    let watch = building();
    // A cancel that came before is found by the first check of the work itself.
    let _ = crate::interrupt::phase("results");
    watch
}

/// Holds the watch that was there before [`building`], and puts it back.
pub struct Building(Option<Option<crate::interrupt::Watch>>);

impl Drop for Building {
    fn drop(&mut self) {
        if let Some(before) = self.0.take() {
            crate::interrupt::set(before);
        }
    }
}

/// The building is over and something can be shown from here on: a cancel
/// now stops the sampling, which returns what it has.
pub fn building_done() {
    crate::interrupt::set(None);
}
