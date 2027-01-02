//! Stopping work that has nothing to return yet: the building of a tree,
//! of the equity tables of the enumerated engine, the reading of a saved
//! hand. HRC runs these in a job whose cancel button ends them.
//!
//! Whoever starts such work puts a [`Watch`] on the thread ([`set`]): a
//! flag, and a function that is told which phase begins. The work calls
//! [`check`] as it goes, and fails with [`STOPPED`] once the flag is set.
//! Without a watch nothing is looked at and nothing can stop.

use crate::error::Error;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The error of work that was stopped through its [`Watch`].
pub const STOPPED: &str = "stopped before there was a result";

/// Told the name of a phase when it begins: `"tree"`, `"equities"`, `"loading"`.
pub type PhaseFn = Arc<dyn Fn(&'static str) + Send + Sync>;

#[derive(Clone)]
pub struct Watch {
    /// Set it to end the work at its next [`check`].
    pub stop: Arc<AtomicBool>,
    pub phase: Option<PhaseFn>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// Takes the watch off the work of this thread.
pub fn clear() {
    WATCH.with(|w| w.replace(None));
}

/// Puts a watch on the work of this thread (None: takes it off) until the guard is dropped.
pub fn for_now(watch: Option<Watch>) -> crate::scoped::ForNow<RefCell<Option<Watch>>> {
    crate::scoped::for_now(&WATCH, watch)
}

/// This thread's watch.
pub(crate) fn current() -> Option<Watch> {
    WATCH.with(|w| w.borrow().clone())
}

/// Whether the work of this thread has been asked to stop.
pub fn stopped() -> bool {
    WATCH.with(|w| w.borrow().as_ref().is_some_and(|w| w.stop.load(Ordering::Relaxed)))
}

/// The flag of this thread's watch, for work that goes on on other threads (a Future Game
/// Simulation values the next hands in parallel; the watch is this thread's only).
pub fn flag() -> Option<Arc<AtomicBool>> {
    WATCH.with(|w| w.borrow().as_ref().map(|w| w.stop.clone()))
}

/// [`stopped`] as a question that other threads can ask for the work of this one.
pub fn asker() -> impl Fn() -> bool + Clone + Send + Sync {
    let flag = flag();
    move || flag.as_ref().is_some_and(|stop| stop.load(Ordering::Relaxed))
}

/// What work that was stopped fails with: [`STOPPED`], and its code.
#[track_caller]
pub fn stop_error() -> Error {
    crate::fault::said::stopped().error(STOPPED)
}

/// Fails with [`STOPPED`] when the work of this thread has been asked to stop.
pub fn check() -> Result<(), Error> {
    if stopped() {
        Err(stop_error())
    } else {
        Ok(())
    }
}

/// Says that a phase of the work begins, and stops like [`check`].
pub fn phase(name: &'static str) -> Result<(), Error> {
    let report = WATCH.with(|w| w.borrow().as_ref().and_then(|w| w.phase.clone()));
    if let Some(report) = report {
        report(name);
    }
    check()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn a_watch_stops_the_work_and_hears_its_phases() {
        assert!(check().is_ok() && phase("tree").is_ok());
        let seen: Arc<Mutex<Vec<&str>>> = Arc::default();
        let heard = seen.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let watched = for_now(Some(Watch { stop: stop.clone(), phase: Some(Arc::new(move |name| heard.lock().unwrap().push(name))) }));
        assert!(phase("tree").is_ok() && check().is_ok());
        stop.store(true, Ordering::Relaxed);
        assert_eq!(check().unwrap_err().to_string(), STOPPED);
        assert_eq!(phase("equities").unwrap_err().to_string(), STOPPED);
        drop(watched);
        assert!(check().is_ok());
        assert_eq!(*seen.lock().unwrap(), ["tree", "equities"]);
    }
}
