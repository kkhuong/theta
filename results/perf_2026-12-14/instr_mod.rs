//! Scratch profiling counters (perf_2026-12-14). Per-thread padded slots, summed on read.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

pub const NCAT: usize = 10;
pub const NAMES: [&str; NCAT] = ["fold", "showdown", "deal/chance-reach", "regret_match", "own_update", "child_reach", "reduce/add", "alloc_misc", "c8", "c9"];
#[repr(align(128))]
pub struct Slot([AtomicU64; 2 * NCAT]);
const Z: AtomicU64 = AtomicU64::new(0);
const S: Slot = Slot([Z; 2 * NCAT]);
pub static SLOTS: [Slot; 65] = [S; 65];

#[inline(always)]
fn slot() -> &'static Slot {
    let i = rayon::current_thread_index().map(|i| i.min(63)).unwrap_or(64);
    &SLOTS[i]
}
pub struct T(usize, Instant);
#[inline(always)]
pub fn start(cat: usize) -> T { T(cat, Instant::now()) }
impl Drop for T {
    #[inline(always)]
    fn drop(&mut self) {
        let ns = self.1.elapsed().as_nanos() as u64;
        let s = slot();
        s.0[self.0].fetch_add(ns, Relaxed);
        s.0[NCAT + self.0].fetch_add(1, Relaxed);
    }
}
pub fn take() -> [(u64, u64); NCAT] {
    let mut out = [(0, 0); NCAT];
    for s in SLOTS.iter() {
        for c in 0..NCAT {
            out[c].0 += s.0[c].swap(0, Relaxed);
            out[c].1 += s.0[NCAT + c].swap(0, Relaxed);
        }
    }
    out
}
