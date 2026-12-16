//! Scratch vectors of the 3-player walks from a per-thread free list, so an iteration does not call the
//! allocator per node (as the heads-up kernel's `fast::Buf`). Refactor phase 2: the walks used to allocate the
//! dealt reaches of every chance child, the acting player's reach of every action child, the strategy, the
//! children's value rows and the decoded 16-bit rows at every node they visited.

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};

/// Buffers kept per thread.
const POOL_MAX: usize = 8;

thread_local! {
    static POOL: RefCell<Vec<Vec<f32>>> = const { RefCell::new(Vec::new()) };
}

/// A `[f32]` of a given length from the pool, returned to it when dropped.
pub struct Buf(Vec<f32>, usize);

impl Buf {
    /// `len` entries of stale contents: the caller writes every one before reading it.
    pub fn uninit(len: usize) -> Buf {
        let mut v = POOL.with(|p| p.borrow_mut().pop()).unwrap_or_default();
        if v.len() < len {
            v.resize(len, 0.0);
        }
        Buf(v, len)
    }

    /// `len` zeros.
    pub fn zeroed(len: usize) -> Buf {
        let mut b = Buf::uninit(len);
        b.fill(0.0);
        b
    }

    /// A copy of `src`.
    pub fn copy_of(src: &[f32]) -> Buf {
        let mut b = Buf::uninit(src.len());
        b.copy_from_slice(src);
        b
    }

    pub fn into_vec(self) -> Vec<f32> {
        self.to_vec()
    }
}

impl Deref for Buf {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        &self.0[..self.1]
    }
}

impl DerefMut for Buf {
    fn deref_mut(&mut self) -> &mut [f32] {
        &mut self.0[..self.1]
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        let v = std::mem::take(&mut self.0);
        // Keep the free list short (a walk holds a few buffers per level of the tree).
        POOL.with(|p| {
            let mut p = p.borrow_mut();
            if p.len() < POOL_MAX {
                p.push(v);
            }
        });
    }
}
