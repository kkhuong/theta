//! Work of the solvers on several threads. What comes of it never depends on how many.

use std::sync::atomic::{AtomicUsize, Ordering};
use theta_runtime::resources::threads;

/// Everything `work` gives on `threads` threads, and at least one.
fn on_threads<T: Send>(threads: usize, work: impl Fn() -> Vec<T> + Sync) -> Vec<T> {
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads.max(1)).map(|_| sc.spawn(&work)).collect();
        hs.into_iter()
            .flat_map(|h| h.join().expect("a solver's thread"))
            .collect()
    })
}

/// `work` of every number below `count`, in order. Each thread takes the next number once it is free.
pub(super) fn numbered<T: Send>(
    count: usize,
    threads: usize,
    work: impl Fn(usize) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let take = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&x| x < count);
    let mut got: Vec<(usize, T)> = on_threads(threads.min(count), || {
        std::iter::from_fn(take).map(|x| (x, work(x))).collect()
    });
    got.sort_unstable_by_key(|x| x.0);
    got.into_iter().map(|x| x.1).collect()
}

/// `work` of each of `all`, in order: of a few large things of one size, such as what follows each number of cards drawn.
/// On a thread each, unless told not to `split` or this is one of several workers already.
pub(super) fn each<A: Send, T: Send>(
    split: bool,
    all: impl Iterator<Item = A>,
    work: impl Fn(A) -> T + Sync,
) -> Vec<T> {
    if !split || threads() < 2 {
        return all.map(work).collect();
    }
    std::thread::scope(|sc| {
        let work = &work;
        let running: Vec<_> = all.map(|a| sc.spawn(move || work(a))).collect();
        let done = running
            .into_iter()
            .map(|x| x.join().expect("a solver's thread"));
        done.collect()
    })
}
