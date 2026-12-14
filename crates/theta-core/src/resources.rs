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
//! A worker thread of a parallel part runs with a budget of 1 ([`as_worker`]): what it calls
//! (FGS inside an end valuation, DE-ICM inside FGS) then runs on that worker alone instead of
//! starting threads of its own on top of the others.
//!
//! **Memory.** [`memory_limit`]: an operation's `memory_mb`, else `THETA_MEMORY_MB`, else half
//! the memory available now ([`crate::sysinfo::available_memory`]). Solves whose predicted size is
//! above the limit are refused with the estimate in the message ([`check_memory`]).

use std::cell::Cell;

/// The environment variable that sets the default number of threads (0 or unset: every core).
pub const THREADS_ENV: &str = "THETA_THREADS";
/// The environment variable that sets the default memory limit in MiB (0 or unset: half the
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

/// Runs `f` on this thread with a budget of `requested` threads (0: [`threads`], so an outer
/// budget or `THETA_THREADS` stays in force).
pub fn with_threads<R>(requested: usize, f: impl FnOnce() -> R) -> R {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            BUDGET.with(|b| b.set(self.0));
        }
    }
    let n = resolve_threads(requested);
    let _restore = Restore(BUDGET.with(|b| b.replace(n)));
    f()
}

/// Runs `f` as one worker of a parallel part: with a budget of one thread.
pub fn as_worker<R>(f: impl FnOnce() -> R) -> R {
    with_threads(1, f)
}

/// The default memory limit in bytes: `THETA_MEMORY_MB`, else half the memory available now.
/// None when neither is known.
pub fn default_memory_limit() -> Option<u64> {
    env_number(MEMORY_ENV).map(|mb| mb.saturating_mul(MB)).or_else(|| crate::sysinfo::available_memory().map(|a| a / 2))
}

/// The memory limit in bytes for an argument `memory_mb` (None: [`default_memory_limit`]).
pub fn memory_limit(requested_mb: Option<u64>) -> Option<u64> {
    match requested_mb {
        Some(mb) => Some(mb.saturating_mul(MB)),
        None => default_memory_limit(),
    }
}

/// Refuses a solve that needs `need` bytes when that is above the limit for `requested_mb`.
/// `what` names the solve in the message.
pub fn check_memory(what: &str, need: u64, requested_mb: Option<u64>) -> Result<(), String> {
    match memory_limit(requested_mb) {
        Some(limit) if need > limit => Err(format!(
            "{what} needs about {:.0} MB, above the memory limit of {:.0} MB (memory_mb, {MEMORY_ENV}, or half the \
             memory available): raise the limit, or make the tree smaller",
            need as f64 / MB as f64,
            limit as f64 / MB as f64
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
