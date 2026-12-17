//! The safe variant of [`crate::arena_fast`] (the unsafe gate, safety/unsafe_sites.toml): the same types and methods,
//! each row, node body and node list in a heap block of its own (`Vec`, `Box`), with no `unsafe`. The
//! `checked-kernels` feature makes it `crate::arena`, so the whole solver runs on it; answers are the same, bit for
//! bit (only where values live changes), memory is higher and building slower (the per-node allocations the arena
//! replaced: +9.9 % on a K72r flop, results/pf_perf_2026-12-15). `arena_fast::tests::arenas_match_on_random_operations`
//! runs random operation sequences on both and compares every value read.
//!
//! The accounting (`blocks`, `used`, `chunks`) follows the arena's rules and the handles have the arena's sizes
//! (asserted in `arena_fast`'s tests), so memory reports read the same; nothing
//! here has a place in a block (`placement`, `block_raw`, `block_ref` and `chunk_bytes` are `None`), so the GPU path
//! copies instead of wrapping the arena.

use std::marker::PhantomData;

/// A decision's row: a vector of its own. Derefs to `[T]`.
pub struct Row<T>(Vec<T>);

impl<T> Row<T> {
    pub const fn new() -> Row<T> {
        Row(Vec::new())
    }

    pub fn truncate(&mut self, n: usize) {
        self.0.truncate(n);
        if self.0.is_empty() {
            self.0 = Vec::new();
        }
    }

    /// Always `None` here (no arena).
    pub fn placement(&self) -> Option<(usize, usize)> {
        None
    }

    pub fn block_len(&self) -> usize {
        0
    }

    pub fn block_raw(&self) -> Option<(*mut T, usize)> {
        None
    }

    pub fn block_ref(&self) -> Option<BlockRef<T>> {
        None
    }
}

/// Never made here ([`Row::block_ref`] is `None`); the type exists so callers compile unchanged.
pub struct BlockRef<T>(PhantomData<T>);

impl<T> BlockRef<T> {
    pub fn ptr(&self) -> *mut T {
        std::ptr::null_mut()
    }
    pub fn bytes(&self) -> usize {
        0
    }
    pub fn len(&self) -> usize {
        0
    }
    pub fn is_empty(&self) -> bool {
        true
    }
}

impl<T: Copy + Default> Row<T> {
    pub fn zeros(n: usize) -> Row<T> {
        Row(vec![T::default(); n])
    }

    pub fn assign(&mut self, src: &[T]) {
        if self.0.len() == src.len() {
            self.0.copy_from_slice(src);
        } else {
            *self = Row::from(src);
        }
    }
}

impl<T> Default for Row<T> {
    fn default() -> Row<T> {
        Row::new()
    }
}

impl<T: Copy + Default> From<Vec<T>> for Row<T> {
    fn from(v: Vec<T>) -> Row<T> {
        Row(v)
    }
}

impl<T: Copy + Default> From<&[T]> for Row<T> {
    fn from(v: &[T]) -> Row<T> {
        Row(v.to_vec())
    }
}

impl<T> std::ops::Deref for Row<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T> std::ops::DerefMut for Row<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

impl<T: Copy + Default> Clone for Row<T> {
    fn clone(&self) -> Row<T> {
        Row(self.0.clone())
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Row<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Row<T> {
    fn eq(&self, o: &Row<T>) -> bool {
        self.0 == o.0
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for Row<T> {
    fn eq(&self, o: &Vec<T>) -> bool {
        self.0 == *o
    }
}

impl<T: PartialEq> PartialEq<[T]> for Row<T> {
    fn eq(&self, o: &[T]) -> bool {
        self.0[..] == *o
    }
}

impl<'a, T> IntoIterator for &'a Row<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Row<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}

/// Hands out rows of their own; counts blocks and entries as the arena would.
pub struct Arena<T> {
    room: usize,
    total: usize,
    blocks: usize,
    _t: PhantomData<T>,
}

impl<T: Copy + Default> Arena<T> {
    pub const SPILL: usize = 1 << 20;

    pub fn with_capacity(entries: usize) -> Arena<T> {
        Arena { room: entries, total: 0, blocks: usize::from(entries > 0), _t: PhantomData }
    }

    pub fn row(&mut self, n: usize) -> Row<T> {
        if n == 0 {
            return Row::new();
        }
        if self.room < n {
            self.room = n.max(Self::SPILL);
            self.blocks += 1;
        }
        self.room -= n;
        self.total += n;
        Row::zeros(n)
    }

    pub fn blocks(&self) -> usize {
        self.blocks
    }

    pub fn used(&self) -> usize {
        self.total
    }
}

/// Hands out node bodies and lists of their own; counts chunks and bytes (alignment padding included) as the arena
/// would.
pub struct NodeArena {
    used: usize,
    cap: usize,
    chunks: usize,
    bytes: usize,
}

impl NodeArena {
    pub const SPILL: usize = 1 << 20;
    const ALIGN: usize = 64;

    pub fn with_capacity(bytes: usize) -> NodeArena {
        NodeArena { used: 0, cap: bytes, chunks: usize::from(bytes > 0), bytes: 0 }
    }

    /// The arena's accounting of `n` values of `T`.
    fn take<T>(&mut self, n: usize) {
        let size = std::mem::size_of::<T>().checked_mul(n).expect("metadata size");
        if size == 0 {
            return;
        }
        let align = std::mem::align_of::<T>();
        assert!(align <= Self::ALIGN, "metadata alignment");
        let mut at = self.used.next_multiple_of(align);
        if self.chunks == 0 || at + size > self.cap {
            let cap = size.max(Self::SPILL);
            self.cap = cap;
            self.used = 0;
            self.chunks += 1;
            at = 0;
        }
        self.bytes += at + size - self.used;
        self.used = at + size;
    }

    pub fn reserve<T>(&mut self) -> Reserved<T> {
        self.take::<T>(1);
        Reserved(PhantomData)
    }

    pub fn boxed<T>(&mut self, v: T) -> NodeBox<T> {
        self.reserve().init(v)
    }

    pub fn reserve_seq<T>(&mut self, n: usize) -> SeqBuilder<T> {
        assert!(n <= u32::MAX as usize, "a list of more than 2^32 values");
        self.take::<T>(n);
        SeqBuilder { v: Vec::with_capacity(n), cap: n }
    }

    pub fn seq<T, I>(&mut self, items: I) -> Seq<T>
    where
        I: IntoIterator<Item = T>,
        I::IntoIter: ExactSizeIterator,
    {
        let it = items.into_iter();
        let mut s = self.reserve_seq(it.len());
        for v in it {
            s.push(v);
        }
        s.finish()
    }

    pub fn chunks(&self) -> usize {
        self.chunks
    }

    pub fn used(&self) -> usize {
        self.bytes
    }
}

/// A place for one value, written later.
pub struct Reserved<T>(PhantomData<T>);

impl<T> Reserved<T> {
    pub fn init(self, v: T) -> NodeBox<T> {
        NodeBox::new(v)
    }
}

/// `n` places filled in order.
pub struct SeqBuilder<T> {
    v: Vec<T>,
    cap: usize,
}

impl<T> SeqBuilder<T> {
    pub fn push(&mut self, v: T) {
        assert!(self.v.len() < self.cap, "more values than reserved");
        self.v.push(v);
    }

    pub fn finish(self) -> Seq<T> {
        assert_eq!(self.v.len(), self.cap, "fewer values than reserved");
        Seq(self.v)
    }
}

/// A node's body in a box of its own. The padding word gives it the arena handle's size (16 bytes), so node sizes,
/// and with them every memory figure, are the same as with the arena.
pub struct NodeBox<T>(Box<T>, #[allow(dead_code)] usize);

impl<T> NodeBox<T> {
    pub fn new(v: T) -> NodeBox<T> {
        NodeBox(Box::new(v), 0)
    }

    pub fn placement(&self) -> Option<(usize, usize)> {
        None
    }

    pub fn chunk_bytes(&self) -> Option<usize> {
        None
    }
}

impl<T> std::ops::Deref for NodeBox<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> std::ops::DerefMut for NodeBox<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T> AsRef<T> for NodeBox<T> {
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T> AsMut<T> for NodeBox<T> {
    fn as_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for NodeBox<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A node's list in a vector of its own.
pub struct Seq<T>(Vec<T>);

impl<T> Seq<T> {
    pub const fn new() -> Seq<T> {
        Seq(Vec::new())
    }

    pub fn placement(&self) -> Option<(usize, usize)> {
        None
    }

    pub fn chunk_bytes(&self) -> Option<usize> {
        None
    }

    pub fn truncate(&mut self, n: usize) {
        self.0.truncate(n);
    }

    pub fn into_vec(self) -> Vec<T> {
        self.0
    }
}

impl<T> Default for Seq<T> {
    fn default() -> Seq<T> {
        Seq::new()
    }
}

impl<T> From<Vec<T>> for Seq<T> {
    fn from(v: Vec<T>) -> Seq<T> {
        assert!(v.len() <= u32::MAX as usize, "a list of more than 2^32 values");
        Seq(v)
    }
}

impl<T: Clone> From<&[T]> for Seq<T> {
    fn from(v: &[T]) -> Seq<T> {
        Seq(v.to_vec())
    }
}

impl<T> FromIterator<T> for Seq<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> Seq<T> {
        Seq(it.into_iter().collect())
    }
}

impl<T> std::ops::Deref for Seq<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T> std::ops::DerefMut for Seq<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

impl<T: Clone> Clone for Seq<T> {
    fn clone(&self) -> Seq<T> {
        Seq(self.0.clone())
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Seq<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Seq<T> {
    fn eq(&self, o: &Seq<T>) -> bool {
        self.0 == o.0
    }
}

impl<T: Eq> Eq for Seq<T> {}

impl<T: PartialEq> PartialEq<Vec<T>> for Seq<T> {
    fn eq(&self, o: &Vec<T>) -> bool {
        self.0 == *o
    }
}

impl<T: PartialEq> PartialEq<Seq<T>> for Vec<T> {
    fn eq(&self, o: &Seq<T>) -> bool {
        *self == o.0
    }
}

impl<T: PartialEq> PartialEq<[T]> for Seq<T> {
    fn eq(&self, o: &[T]) -> bool {
        self.0[..] == *o
    }
}

impl<T: PartialEq, const N: usize> PartialEq<[T; N]> for Seq<T> {
    fn eq(&self, o: &[T; N]) -> bool {
        self.0[..] == o[..]
    }
}

impl<T> IntoIterator for Seq<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Seq<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Seq<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}
