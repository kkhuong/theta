//! The control of a running operation: a cancel flag and a progress function, installed on the thread
//! that runs it (refactor phase 4: was theta-api's `control`, so that the services, theta-study and
//! theta-play, can look at it without the API).
//!
//! theta-api's `control::call_with` installs one for an operation ([`under`]); the work inside asks for it
//! with [`current`] (a Monte Carlo sampling for its cancel flag, a flop report to report each flop done).
//! theta-api's background jobs (`control::start`) are built on it.

use serde_json::Value;
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Called with the progress of the work, a JSON object (the operation decides its fields).
pub type ProgressFn = Arc<dyn Fn(&Value) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Control {
    /// Set it to stop the work at its next check.
    pub cancel: Arc<AtomicBool>,
    pub progress: Option<ProgressFn>,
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
    use std::sync::atomic::Ordering;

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
