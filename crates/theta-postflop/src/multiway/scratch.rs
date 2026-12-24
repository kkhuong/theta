//! Scratch vectors of the 3-player walks: one allocation per scratch (the dealt reaches of every player of a
//! chance child in one buffer instead of a vector each, the 16-bit rows decoded without a second copy).
//!
//! A per-thread free list (as the heads-up kernel's `fast::Buf`) was measured in refactor phase 2
//! (results/refactor_phase2_2026-12-16): at most 1 % less CPU on the standard 3-way spots and 2-3 MB more peak
//! memory on the small ones (the buffers each rayon thread keeps), so it is not used: the program's allocator
//! (mimalloc) serves these sizes from its own per-thread caches.

use std::ops::{Deref, DerefMut};

/// A `[f32]` of a given length.
pub struct Buf(Vec<f32>);

impl Buf {
    /// `len` entries the caller writes before reading (zeros here).
    pub fn uninit(len: usize) -> Buf {
        Buf(vec![0.0; len])
    }

    /// `len` zeros.
    pub fn zeroed(len: usize) -> Buf {
        Buf(vec![0.0; len])
    }

    /// A copy of `src`.
    pub fn copy_of(src: &[f32]) -> Buf {
        Buf(src.to_vec())
    }

    /// `v` as a buffer.
    pub fn of(v: Vec<f32>) -> Buf {
        Buf(v)
    }

    pub fn into_vec(self) -> Vec<f32> {
        self.0
    }
}

impl Deref for Buf {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        &self.0
    }
}

impl DerefMut for Buf {
    fn deref_mut(&mut self) -> &mut [f32] {
        &mut self.0
    }
}
