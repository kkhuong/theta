//! One setting for the threads and the memory a solve may use.
//!
//! **Threads.** Every parallel part of theta (enumerated and Monte Carlo preflop, FGS, end
//! valuation, DE-ICM, hand reviews, the postflop kernels, multiway) asks [`threads`] how many
//! threads it may start. The answer, first match wins:
//!
//! 1. the budget set on this thread by [`with_threads`] (an operation's `threads` argument; the
//!    JSON API sets it for the whole call, so a call with `threads: 4` never starts more than 4
//!    threads anywhere inside);
//! 2. the environment variable `THETA_THREADS` (a positive number);
//! 3. every core ([`crate::sysinfo::cores`]).
//!
//! A part that knows its workload asks [`threads_for`] instead: the budget, then
//! `THETA_THREADS_<PART>` / `THETA_THREADS`, then the value measured for that part on this
//! machine (the tuning file, [`crate::tuning`]), then every core.
//!
//! A worker thread of a parallel part runs with a budget of 1 ([`as_worker`]): what it calls
//! (FGS inside an end valuation, DE-ICM inside FGS) then runs on that worker alone instead of
//! starting threads of its own on top of the others.
//!
//! **Memory.** [`memory_limit`]: an operation's `memory_mb`, else `THETA_MEMORY_MB`, else the
//! memory available now without swapping ([`crate::sysinfo::available_memory`]), at least RAM / 8. Solves whose predicted size is
//! above the limit are refused with the estimate in the message ([`check_memory`]).

use std::cell::Cell;

/// The environment variable that sets the default number of threads (0 or unset: every core).
pub const THREADS_ENV: &str = "THETA_THREADS";
/// The environment variable that sets the default memory limit in MiB (0 or unset: the
/// memory available).
pub const MEMORY_ENV: &str = "THETA_MEMORY_MB";

const MB: u64 = 1 << 20;

thread_local! {
    /// The thread budget of the work running on this thread; 0: none set.
    static BUDGET: Cell<usize> = const { Cell::new(0) };
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse::<u64>().ok().filter(|&n| n > 0)
}

/// `THETA_MEMORY_MB` in bytes, also a fraction (41.5 was passed over without a word until 2026-12-26). None: unset, 0 or no number.
fn env_memory() -> Option<u64> {
    megabytes(&std::env::var(MEMORY_ENV).ok()?)
}

fn megabytes(text: &str) -> Option<u64> {
    text.trim().parse::<f64>().ok().filter(|mb| mb.is_finite() && *mb > 0.0).map(|mb| (mb * MB as f64) as u64)
}

/// The default number of threads: `THETA_THREADS`, else every core.
pub fn default_threads() -> usize {
    env_number(THREADS_ENV).map_or_else(crate::sysinfo::cores, |n| n as usize)
}

/// How many threads the work on this thread may use (at least 1): the budget of
/// [`with_threads`], else [`default_threads`].
pub fn threads() -> usize {
    match BUDGET.with(Cell::get) {
        0 => default_threads(),
        n => n,
    }
}

/// The threads an argument `threads` stands for: 0 is [`threads`], anything else itself.
pub fn resolve_threads(requested: usize) -> usize {
    match requested {
        0 => threads(),
        n => n,
    }
}

/// The thread budget set on this thread by [`with_threads`]; 0: none (each part then takes
/// [`threads_for`] its workload).
pub fn budget() -> usize {
    BUDGET.with(Cell::get)
}

/// How many threads workload `w` may use: the budget of [`with_threads`] (an explicit `threads`),
/// else `THETA_THREADS_<W>` / `THETA_THREADS`, else the tuned value of this machine, else every core.
pub fn threads_for(w: crate::tuning::Workload) -> usize {
    match budget() {
        0 => crate::tuning::threads(w),
        n => n,
    }
}

/// The threads an argument `threads` of workload `w` stands for: 0 is [`threads_for`], anything
/// else itself.
pub fn resolve_threads_for(w: crate::tuning::Workload, requested: usize) -> usize {
    match requested {
        0 => threads_for(w),
        n => n,
    }
}

/// Runs `f` on this thread with a budget of `requested` threads (0: no new budget, so an outer
/// budget stays in force, and without one each part takes its own default, [`threads_for`]).
pub fn with_threads<R>(requested: usize, f: impl FnOnce() -> R) -> R {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            BUDGET.with(|b| b.set(self.0));
        }
    }
    let n = if requested == 0 { budget() } else { requested };
    let _restore = Restore(BUDGET.with(|b| b.replace(n)));
    f()
}

/// Runs `f` on this thread with no thread budget, whatever the caller's (the calibration of
/// `theta tune`, which tries thread counts itself).
pub fn without_budget<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            BUDGET.with(|b| b.set(self.0));
        }
    }
    let _restore = Restore(BUDGET.with(|b| b.replace(0)));
    f()
}

/// Runs `f` as one worker of a parallel part: with a budget of one thread.
pub fn as_worker<R>(f: impl FnOnce() -> R) -> R {
    with_threads(1, f)
}

/// The default limit is never below the RAM / this (2.25 GB on an 18 GB Mac): while builds and test suites run, the
/// figure without swapping can fall to a few hundred MB for a moment (integrate gates on 2026-12-18 refused 389-432 MB
/// Monte Carlo trees), and a solve that small must still run; the machine makes room by compressing idle pages.
pub const MEMORY_FLOOR_DIVISOR: u64 = 8;

/// The default memory limit in bytes: `THETA_MEMORY_MB`, else the memory available now, at least RAM / 8 (what the machine gives
/// without swapping, `crate::sysinfo::available_memory`; half of it before 2026-12-18, a second margin on a figure
/// that is already that, which pushed `storage: "auto"` to slower storages for trees that fit).
/// None when neither is known.
pub fn default_memory_limit() -> Option<u64> {
    env_memory().or_else(|| {
        let floor = crate::sysinfo::total_memory().map(|t| t / MEMORY_FLOOR_DIVISOR);
        match (crate::sysinfo::available_memory(), floor) {
            (Some(a), Some(f)) => Some(a.max(f)),
            (a, f) => a.or(f),
        }
    })
}

/// The limit for reading a file that is there: `THETA_MEMORY_MB`, else at least half of this machine's memory. What is available is of the moment, and
/// a file that opened yesterday is not refused because other programs are busy today.
pub fn file_memory_limit() -> Option<u64> {
    let limit = default_memory_limit()?;
    match env_memory() {
        Some(_) => Some(limit),
        None => Some(limit.max(crate::sysinfo::total_memory().unwrap_or(0) / 2)),
    }
}

/// The memory limit in bytes for an argument `memory_mb` (None or 0: [`default_memory_limit`], as `THETA_MEMORY_MB=0`
/// and `threads: 0`; a limit of 0 bytes refused every solve).
pub fn memory_limit(requested_mb: Option<u64>) -> Option<u64> {
    match requested_mb {
        Some(mb) if mb > 0 => Some(mb.saturating_mul(MB)),
        _ => default_memory_limit(),
    }
}

/// Refuses a solve that needs `need` bytes when that is above the limit for `requested_mb`.
/// `what` names the solve in the message.
pub fn check_memory(what: &str, need: u64, requested_mb: Option<u64>) -> Result<(), String> {
    match memory_limit(requested_mb) {
        Some(limit) if need > limit => Err(crate::fault::said::memory_preflop(need as f64 / 1e6, limit as f64 / 1e6).text(format!(
            "{what} needs about {:.0} MB, above the memory limit of {:.0} MB (memory_mb, {MEMORY_ENV}, or the \
             memory available): raise the limit, or make the tree smaller",
            need as f64 / MB as f64,
            limit as f64 / MB as f64
        ))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `memory_mb: 0` was a limit of 0 bytes: every solve refused (the environment's 0 means "not set").
    #[test]
    fn a_memory_limit_of_zero_is_the_default() {
        assert!(memory_limit(Some(0)).is_none_or(|limit| limit > 0));
        assert!(check_memory("x", 1, Some(0)).is_ok());
        assert_eq!(memory_limit(Some(3)), Some(3 << 20));
    }

    #[test]
    fn a_limit_may_be_a_fraction() {
        assert_eq!([" 41.5", "3", "0", "-2", "much", "inf"].map(megabytes), [Some(83 << 19), Some(3 << 20), None, None, None, None]);
    }

    #[test]
    fn budgets_nest_and_restore() {
        let outer = threads();
        assert!(outer >= 1);
        with_threads(3, || {
            assert_eq!(threads(), 3);
            assert_eq!(resolve_threads(0), 3);
            assert_eq!(resolve_threads(5), 5);
            with_threads(0, || assert_eq!(threads(), 3));
            as_worker(|| assert_eq!(threads(), 1));
            assert_eq!(threads(), 3);
        });
        assert_eq!(threads(), outer);
        // No budget: a part takes its own default; an explicit budget wins over it.
        with_threads(0, || assert_eq!(budget(), 0));
        let w = crate::tuning::Workload::Fgs;
        crate::tuning::with_override(w.knob(), serde_json::json!(2), || {
            assert_eq!(threads_for(w), 2);
            with_threads(5, || assert_eq!(threads_for(w), 5));
            assert_eq!(resolve_threads_for(w, 3), 3);
        });
        // Another thread does not see this thread's budget.
        with_threads(2, || std::thread::scope(|s| s.spawn(|| assert_eq!(threads(), default_threads())).join().unwrap()));
    }

    #[test]
    fn memory_limit_from_argument() {
        assert_eq!(memory_limit(Some(100)), Some(100 * MB));
        assert!(check_memory("x", 101 * MB, Some(100)).unwrap_err().contains("101 MB"));
        assert!(check_memory("x", 99 * MB, Some(100)).is_ok());
    }
}
