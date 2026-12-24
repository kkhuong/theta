//! theta's storage layout for the solver state: one arena per tree.
//!
//! Every decision's regrets and strategy sums (`actions x hands` of the acting player,
//! action-major) are rows of two arenas, one for regrets and one for strategy sums (or, with
//! 16-bit storage, one `i16` and one `u16` arena), allocated once from the tree's exact entry
//! count (`Builder::count`). The builder hands the rows out in depth-first pre-order, so a
//! decision's row comes right before its subtree's rows: a rayon task walking one subtree streams
//! one contiguous region of each arena, and the regret row and the strategy-sum row of a decision
//! sit at the same offset of their two arenas. A row is a [`Row`]: a slice handle (pointer,
//! length) that keeps its arena alive, so node types read and write `&[f32]` / `&mut [f32]` as
//! before, with no per-node allocation (the system allocator rounded each of the ~1.1 M per-node
//! vectors of a K72r flop up to its size class: +9.9 %, results/pf_perf_2026-12-15) and no
//! per-node allocator header.
//!
//! Portable: a tree's arena is mapped from the OS (`mmap` on Unix, the system heap elsewhere) and
//! returned to it when the tree is dropped, so no allocator's caching (or lack of it) matters; the
//! OS's zero pages are the zero fill. Small blocks use the global allocator (see `Block`).
//!
//! Safety: an arena hands out disjoint rows and never a second handle to a row (no `Clone` of
//! the handle: [`Row::clone`] copies the numbers into a row of its own), so `&mut Row` is the only
//! way to the row's numbers, as with a `Vec`. The arena's block lives until its last row is
//! dropped.
//!
//! The unsafe gate (safety/unsafe_sites.toml): every `unsafe` site here has its `SAFETY` note, one unsafe operation
//! per block (clippy's `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`, denied below), a safe
//! variant (`crate::arena_checked`: every row and list in a heap block of its own, the same API; the
//! `checked-kernels` feature makes it `crate::arena`), a differential test on random operation sequences
//! (`arenas_match_on_random_operations`, also under Miri), Kani proofs of the bump allocators' offsets
//! (`proofs`), and AddressSanitizer runs: built with `--cfg theta_asan` (scripts/unsafe-checks.sh), every block
//! comes from the global allocator, which ASan tracks, instead of being mapped from the OS.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]
//!
//! The tree's node metadata (stream W33) is in one more arena, a [`NodeArena`]: node bodies
//! ([`NodeBox`], owned like a `Box`), child lists, action lists and chance cards ([`Seq`], owned
//! like a `Vec`), sized from the builder's exact count (`TreeCount::meta_bytes`) and filled in the
//! same depth-first order (a decision's body, its actions, its children's slots, then each child's
//! subtree). Its chunks hold bytes only: each value is dropped by its handle, and a chunk is freed
//! (unmapped) when the last handle into it is gone, so a node moved out of its tree stays valid.

use std::marker::PhantomData;
use std::ptr::NonNull;
use std::sync::Arc;

/// Element types an arena block may hold: plain numbers whose all-zero bit pattern is a valid value (the zero), as
/// [`Block::zeroed`] hands them out from zeroed memory. Sealed: implemented here for exactly these types.
pub trait Zeroable: Copy + Default + sealed::Sealed {}
mod sealed {
    pub trait Sealed {}
}
macro_rules! zeroable {
    ($($t:ty),*) => {$(impl sealed::Sealed for $t {} impl Zeroable for $t {})*};
}
zeroable!(f32, f64, i16, u16, i32, u32, u8, i8, u64, i64);

/// Blocks and chunks are mapped from the OS from this size on, except under AddressSanitizer (`--cfg theta_asan`)
/// and Kani, where every block comes from the global allocator so the tool tracks it.
const fn mapped_from_os(bytes: usize, threshold: usize) -> bool {
    bytes >= threshold && !cfg!(any(theta_asan, kani))
}

/// One zero-filled allocation of `len` entries, freed when the last row in it is dropped.
///
/// A large block ([`Block::OS`] bytes or more: a tree's arena) is mapped from the OS and given
/// back to it when dropped, whatever the program's global allocator is: `mmap` / `munmap`
/// (anonymous, private) on Unix, the system heap on other platforms (Windows serves blocks of
/// this size with `VirtualAlloc` / `VirtualFree`). The pages are the OS's zero pages, untouched
/// until used, page-aligned, and the size is padded to whole [`Block::PAGE`]s (so a GPU API can
/// wrap the block without a copy; `gpu.rs` checks the alignment and copies otherwise). Why not
/// the allocator: allocators keep a freed large block for reuse (mimalloc, theta's binaries'
/// global allocator, and macOS's malloc both did), and the next tree's arena, of another size,
/// cannot reuse it, so a run of solves (a 13-flop report) held each freed arena as well: 1.49 GB
/// peak with mimalloc and 2.8 GB with the system malloc, vs 1.21 GB with per-node vectors
/// (results/layout_2026-12-15). A smaller block comes from the global allocator: from one `PAGE`
/// up page-aligned whole pages, below that cache-line aligned.
struct Block<T> {
    ptr: NonNull<T>,
    len: usize,
    layout: std::alloc::Layout,
    /// Mapped from the OS (`Block::OS` and up).
    os: bool,
}

// SAFETY: a `Block` owns its allocation (like a `Box<[T]>`): moving it to another thread moves the only owner, so it
// is Send when `T` is.
unsafe impl<T: Send> Send for Block<T> {}
// SAFETY: `&Block` gives only the pointer, length and layout (no access to the `T`s; rows do that, under their own
// rules), so sharing it is as safe as sharing `T`s.
unsafe impl<T: Sync> Sync for Block<T> {}

/// Zeroed pages from the OS (null on failure).
#[cfg(unix)]
fn os_map(bytes: usize) -> *mut u8 {
    // SAFETY: a new private anonymous mapping (no file, no fixed address) touches no existing memory; the kernel
    // returns fresh zero pages or MAP_FAILED.
    let p = unsafe { libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
    if p == libc::MAP_FAILED {
        std::ptr::null_mut()
    } else {
        #[cfg(all(target_os = "linux", not(miri)))]
        ask_huge_pages(p as *mut u8, bytes);
        p as *mut u8
    }
}

/// Asks Linux to back a new mapping of [`os_map`] with 2 MiB pages (`madvise(MADV_HUGEPAGE)`): most distributions give
/// them only to programs that ask. A tree's arena is written whole in the first iteration, so it takes the same
/// memory either way, in 512 times fewer page faults: that iteration runs 1.4-6x faster and a flop solve about 7 % faster in all
/// (results/cpu_micro_2026-12-23). Only advice: a kernel without them (or set to `never`) says no and nothing changes.
#[cfg(all(target_os = "linux", not(miri)))] // Miri has no `madvise`
fn ask_huge_pages(p: *mut u8, bytes: usize) {
    const HUGE: usize = 2 << 20;
    if bytes >= HUGE {
        // SAFETY: the caller's fresh mapping of exactly `bytes` bytes; the advice changes how the kernel backs it, not
        // its contents or its protection.
        unsafe { libc::madvise(p as *mut libc::c_void, bytes, libc::MADV_HUGEPAGE) };
    }
}

/// Unmaps a block of [`os_map`].
///
/// # Safety
/// `p` and `bytes` are a mapping [`os_map`] returned (non-null), not unmapped before, and nothing reads or writes
/// it afterwards.
#[cfg(unix)]
unsafe fn os_unmap(p: *mut u8, bytes: usize) {
    // SAFETY: the caller's contract: `p` / `bytes` are exactly one live mapping of ours.
    unsafe { libc::munmap(p as *mut libc::c_void, bytes) };
}

#[cfg(not(unix))]
fn os_map(bytes: usize) -> *mut u8 {
    use std::alloc::GlobalAlloc;
    let layout = std::alloc::Layout::from_size_align(bytes, 16).expect("arena block layout");
    // SAFETY: `layout` has a non-zero size (blocks are at least one page; callers pass `bytes > 0`).
    unsafe { std::alloc::System.alloc_zeroed(layout) }
}

/// Frees a block of [`os_map`].
///
/// # Safety
/// As on Unix: `p` / `bytes` are one live block [`os_map`] returned, not used afterwards.
#[cfg(not(unix))]
unsafe fn os_unmap(p: *mut u8, bytes: usize) {
    use std::alloc::GlobalAlloc;
    let layout = std::alloc::Layout::from_size_align(bytes, 16).expect("arena block layout");
    // SAFETY: the caller's contract: `p` came from `System.alloc_zeroed` with this same layout.
    unsafe { std::alloc::System.dealloc(p, layout) }
}

impl<T: Zeroable> Block<T> {
    /// Page granularity the sizes are padded to: a multiple of the page size of every supported OS
    /// and CPU (4 KiB x86_64, 16 KiB Apple silicon, 4-64 KiB aarch64 Linux).
    const PAGE: usize = 16 << 10;
    /// Blocks from this size on are mapped from the OS.
    const OS: usize = 1 << 20;

    /// `len` zero entries (`T`'s all-zero bit pattern is its zero: f32, i16, u16).
    fn zeroed(len: usize) -> Block<T> {
        use std::alloc::Layout;
        const { assert!(std::mem::size_of::<T>() > 0) };
        let bytes = len.max(1).checked_mul(std::mem::size_of::<T>()).expect("arena block size");
        let os = mapped_from_os(bytes, Self::OS);
        let layout = if bytes >= Self::PAGE {
            Layout::from_size_align(bytes.div_ceil(Self::PAGE) * Self::PAGE, Self::PAGE)
        } else {
            Layout::from_size_align(bytes, 64usize.max(std::mem::align_of::<T>()))
        }
        .expect("arena layout");
        let p = if os {
            os_map(layout.size())
        } else {
            // SAFETY: `layout` has a non-zero size (`len.max(1)` entries of a non-zero-sized `T`).
            unsafe { std::alloc::alloc_zeroed(layout) }
        } as *mut T;
        let ptr = NonNull::new(p).unwrap_or_else(|| std::alloc::handle_alloc_error(layout));
        Block { ptr, len, layout, os }
    }

    fn from_slice(v: &[T]) -> Block<T> {
        let b = Block::zeroed(v.len());
        // SAFETY: the new block holds `v.len()` entries (more when padded), is ours alone and cannot overlap `v`;
        // `T: Copy`, so copying the bits is a copy of the values.
        unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), b.ptr.as_ptr(), v.len()) };
        b
    }
}

impl<T> Block<T> {
    /// Bytes of the allocation (a whole number of `PAGE`s for a large block).
    fn bytes(&self) -> usize {
        self.layout.size()
    }
}

impl<T> Drop for Block<T> {
    fn drop(&mut self) {
        // No row is alive any more (each holds an `Arc` of the block). Freed where it came from.
        if self.os {
            // SAFETY: mapped by `os_map` with this size in `zeroed`, freed once (here), unused after.
            unsafe { os_unmap(self.ptr.as_ptr() as *mut u8, self.layout.size()) }
        } else {
            // SAFETY: allocated by `alloc_zeroed` with this layout in `zeroed`, freed once (here), unused after.
            unsafe { std::alloc::dealloc(self.ptr.as_ptr() as *mut u8, self.layout) }
        }
    }
}

/// A decision's row of regrets, strategy sums or 16-bit storage: a slice in an arena (or in a
/// block of its own: `From<Vec<T>>`, `Row::zeros`). Derefs to `[T]`.
///
/// 16 bytes (2026-12-18, results/arena_storage_2026-12-18): the block it keeps alive, its offset in the block and its
/// length, both in entries and 32-bit (a block holds at most [`MAX_BLOCK`] entries); the address is the block's
/// base plus the offset. A pointer, a `usize` length and the block made 24, and a decision holds two rows (and a
/// 16-bit or 8-bit body two more): 5.3 M river decisions of a GTO Wizard flop paid 250 MB for the difference.
pub struct Row<T> {
    owner: Option<Arc<Block<T>>>,
    off: u32,
    len: u32,
}

/// Most entries in one row block (offsets and lengths are 32-bit, [`Row`]): a larger arena takes several blocks.
pub const MAX_BLOCK: usize = u32::MAX as usize;

// SAFETY: a row is the unique handle to its numbers (like a `Vec<T>`; the arena hands each range out once and
// `Row::clone` copies), so moving it moves the only access; it also moves an `Arc<Block<T>>`, which needs `T: Send +
// Sync` (the block is shared with the other rows).
unsafe impl<T: Send + Sync> Send for Row<T> {}
// SAFETY: `&Row` gives only `&[T]` (shared reads), as `&Vec<T>` does.
unsafe impl<T: Send + Sync> Sync for Row<T> {}

impl<T> Row<T> {
    /// An empty row (no storage).
    pub const fn new() -> Row<T> {
        Row { owner: None, off: 0, len: 0 }
    }

    /// Shorten the row to `n` entries (the rest stays in the arena, unused).
    pub fn truncate(&mut self, n: usize) {
        if n < self.len as usize {
            self.len = n as u32;
        }
        if self.len == 0 {
            *self = Row::new();
        }
    }

    /// Where the row sits: its arena block's address and its offset in entries, or `None`
    /// for an empty row. Rows of one arena share the block address.
    pub fn placement(&self) -> Option<(usize, usize)> {
        let b = self.owner.as_ref()?;
        Some((b.ptr.as_ptr() as usize, self.off as usize))
    }

    /// The first entry's address: the block's base plus the offset (inside the block: `Arena::row` and the block
    /// constructors keep `off + len <= block length`), dangling for an empty row.
    #[inline]
    fn start(&self) -> *mut T {
        match &self.owner {
            Some(b) => b.ptr.as_ptr().wrapping_add(self.off as usize),
            None => NonNull::dangling().as_ptr(),
        }
    }

    /// The block's entry count (the whole arena the row lives in), 0 for an empty row.
    pub fn block_len(&self) -> usize {
        self.owner.as_ref().map_or(0, |b| b.len)
    }

    /// The block the row lives in, as (base pointer, allocated bytes): for wrapping a whole
    /// arena (e.g. as a GPU buffer). Writing through it while a row is borrowed is the caller's
    /// responsibility.
    pub fn block_raw(&self) -> Option<(*mut T, usize)> {
        self.owner.as_ref().map(|b| (b.ptr.as_ptr(), b.bytes()))
    }

    /// A handle that keeps the row's whole block allocated (even after every row in it is
    /// dropped): what a GPU buffer wrapping the block without a copy holds on to.
    pub fn block_ref(&self) -> Option<BlockRef<T>> {
        self.owner.clone().map(BlockRef)
    }
}

/// Keeps an arena block allocated ([`Row::block_ref`]); gives its base pointer and size.
pub struct BlockRef<T>(Arc<Block<T>>);

impl<T> BlockRef<T> {
    pub fn ptr(&self) -> *mut T {
        self.0.ptr.as_ptr()
    }
    /// Allocated bytes (whole 16 KiB pages for a block of 16 KiB or more).
    pub fn bytes(&self) -> usize {
        self.0.bytes()
    }
    /// Entries in the block.
    pub fn len(&self) -> usize {
        self.0.len
    }
    pub fn is_empty(&self) -> bool {
        self.0.len == 0
    }
}

impl<T: Zeroable> Row<T> {
    /// A zero row of `n` entries in a block of its own.
    pub fn zeros(n: usize) -> Row<T> {
        if n == 0 {
            return Row::new();
        }
        assert!(n <= MAX_BLOCK, "a row of more than 2^32 entries");
        Row { owner: Some(Arc::new(Block::zeroed(n))), off: 0, len: n as u32 }
    }
}

impl<T: Zeroable> Row<T> {
    /// Put `src` in the row: in place when the lengths agree (the row stays in its arena), else
    /// as a row of its own.
    pub fn assign(&mut self, src: &[T]) {
        if self.len as usize == src.len() {
            self.copy_from_slice(src);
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

impl<T: Zeroable> From<Vec<T>> for Row<T> {
    fn from(v: Vec<T>) -> Row<T> {
        if v.is_empty() {
            return Row::new();
        }
        Row::from(&v[..])
    }
}

impl<T: Zeroable> From<&[T]> for Row<T> {
    fn from(v: &[T]) -> Row<T> {
        if v.is_empty() {
            return Row::new();
        }
        assert!(v.len() <= MAX_BLOCK, "a row of more than 2^32 entries");
        Row { owner: Some(Arc::new(Block::from_slice(v))), off: 0, len: v.len() as u32 }
    }
}

impl<T> std::ops::Deref for Row<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        // SAFETY: `start()` is `len` initialised entries inside the block `owner` keeps alive (`Arena::row` checked
        // `off + len <= block len`, the block constructors set `off` 0 and `len` the block's; zeroed `Zeroable`s
        // or copied values), or dangling with `len` 0 (no owner: `Row::new`, `truncate` to 0); no `&mut` to them
        // exists while `&self` is borrowed (rows are disjoint and never cloned as handles).
        unsafe { std::slice::from_raw_parts(self.start(), self.len as usize) }
    }
}

impl<T> std::ops::DerefMut for Row<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as in `deref`; `&mut self` is the only handle to these entries (no other row overlaps them), so
        // this is the only reference.
        unsafe { std::slice::from_raw_parts_mut(self.start(), self.len as usize) }
    }
}

/// A copy of the numbers in a row of its own (not in the arena).
impl<T: Zeroable> Clone for Row<T> {
    fn clone(&self) -> Row<T> {
        Row::from(&self[..])
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Row<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Row<T> {
    fn eq(&self, o: &Row<T>) -> bool {
        **self == **o
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for Row<T> {
    fn eq(&self, o: &Vec<T>) -> bool {
        **self == o[..]
    }
}

impl<T: PartialEq> PartialEq<[T]> for Row<T> {
    fn eq(&self, o: &[T]) -> bool {
        **self == *o
    }
}

impl<'a, T> IntoIterator for &'a Row<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Row<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// Bump allocator of rows: one block sized for the whole tree, a further block only if the
/// estimate was short (each further block is at least [`Arena::SPILL`] entries) or the tree needs more than
/// [`MAX_BLOCK`] entries (the next block then takes the rest of the count, up to that size).
pub struct Arena<T> {
    block: Option<Arc<Block<T>>>,
    used: usize,
    /// Entries handed out in all blocks.
    total: usize,
    blocks: usize,
    /// The entries the arena was sized for (`with_capacity`): a further block takes what is left of them.
    planned: usize,
    /// Most entries per block ([`MAX_BLOCK`]; smaller in tests of the split).
    max_block: usize,
}

impl<T: Zeroable> Arena<T> {
    /// Entries of a further block when the first one is full.
    pub const SPILL: usize = 1 << 20;

    /// An arena whose first block holds `entries` (allocated now, zero-filled).
    pub fn with_capacity(entries: usize) -> Arena<T> {
        Arena::with_block_limit(entries, MAX_BLOCK)
    }

    /// `with_capacity` with blocks of at most `max_block` entries (at most [`MAX_BLOCK`]): what a tree larger than
    /// one block gets, at a size tests can reach.
    pub fn with_block_limit(entries: usize, max_block: usize) -> Arena<T> {
        let max_block = max_block.clamp(1, MAX_BLOCK);
        let mut a = Arena { block: None, used: 0, total: 0, blocks: 0, planned: entries, max_block };
        if entries > 0 {
            a.grow(entries.min(max_block));
        }
        a
    }

    fn grow(&mut self, entries: usize) {
        self.block = Some(Arc::new(Block::zeroed(entries)));
        self.used = 0;
        self.blocks += 1;
    }

    /// The next `n` entries (zero) as a row.
    pub fn row(&mut self, n: usize) -> Row<T> {
        if n == 0 {
            return Row::new();
        }
        assert!(n <= self.max_block, "a row of more than one block");
        let room = self.block.as_ref().map_or(0, |b| b.len - self.used);
        if room < n {
            // The rest of the planned count (a tree past one block), else a spill block for a short count.
            let rest = self.planned.saturating_sub(self.total);
            self.grow(n.max(rest).max(Self::SPILL).min(self.max_block));
        }
        let b = self.block.as_ref().expect("block");
        // In bounds: `used + n <= len <= MAX_BLOCK` after the check above, so the offset and length fit 32 bits (the
        // address is formed in `Row::start`).
        assert!(self.used + n <= b.len && b.len <= MAX_BLOCK);
        let off = self.used as u32;
        self.used += n;
        self.total += n;
        Row { owner: Some(b.clone()), off, len: n as u32 }
    }

    /// Blocks allocated so far (1 when the count was exact).
    pub fn blocks(&self) -> usize {
        self.blocks
    }

    /// Entries handed out.
    pub fn used(&self) -> usize {
        self.total
    }
}

// -------------------------------------------------------------------------------------------------
// Node metadata (stream W33, results/memory2_2026-12-15): the tree's node bodies, child lists,
// action lists and chance cards live in one more arena per tree, in the builder's depth-first
// order: a decision's body, its actions, its children's slots, then each child's subtree in turn.
// A subtree is one contiguous stretch of it, like its rows in the regret and sum arenas.

/// Page granularity of large metadata chunks (the same as [`Block`]'s).
const META_PAGE: usize = 16 << 10;
/// Metadata chunks from this size on are mapped from the OS (the same as [`Block`]'s).
const META_OS: usize = 1 << 20;

/// One raw allocation of node metadata. It holds bytes only: the values in it are owned, and
/// dropped, by their handles ([`NodeBox`], [`Seq`]); the chunk is freed when the last handle into
/// it is dropped. Mapped from the OS from 1 MiB up (as [`Block`]), else from the global allocator.
struct Chunk {
    ptr: NonNull<u8>,
    layout: std::alloc::Layout,
    os: bool,
}

// SAFETY: bytes only, owned like a `Box<[u8]>`; the handles into it (NodeBox, Seq) carry their element types' Send.
unsafe impl Send for Chunk {}
// SAFETY: `&Chunk` gives only its pointer and layout; access to the values goes through the handles, which carry
// their element types' Sync.
unsafe impl Sync for Chunk {}

impl Chunk {
    /// Largest alignment a value in a chunk may need.
    const ALIGN: usize = 64;

    fn new(bytes: usize) -> Chunk {
        use std::alloc::Layout;
        let os = mapped_from_os(bytes, META_OS);
        let layout = if bytes >= META_PAGE {
            Layout::from_size_align(bytes.div_ceil(META_PAGE) * META_PAGE, META_PAGE)
        } else {
            Layout::from_size_align(bytes.max(1), Self::ALIGN)
        }
        .expect("metadata chunk layout");
        let p = if os {
            os_map(layout.size())
        } else {
            // SAFETY: `layout` has a non-zero size (`bytes.max(1)`, or whole pages).
            unsafe { std::alloc::alloc(layout) }
        };
        let ptr = NonNull::new(p).unwrap_or_else(|| std::alloc::handle_alloc_error(layout));
        Chunk { ptr, layout, os }
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        // Every handle into the chunk is gone (each holds an `Arc` of it) and dropped its values.
        if self.os {
            // SAFETY: mapped by `os_map` with this size in `Chunk::new`, freed once (here), unused after.
            unsafe { os_unmap(self.ptr.as_ptr(), self.layout.size()) }
        } else {
            // SAFETY: allocated by `alloc` with this layout in `Chunk::new`, freed once (here), unused after.
            unsafe { std::alloc::dealloc(self.ptr.as_ptr(), self.layout) }
        }
    }
}

/// Bump allocator of node metadata: one chunk sized for the whole tree from the builder's exact
/// count (`TreeCount::meta_bytes`), a further chunk only if that was short (at least
/// [`NodeArena::SPILL`] bytes each). Values of any type up to 64-byte alignment, each at the
/// next aligned offset.
pub struct NodeArena {
    chunk: Option<Arc<Chunk>>,
    used: usize,
    cap: usize,
    chunks: usize,
    /// Bytes handed out, alignment padding included.
    bytes: usize,
    /// The bytes the arena was sized for: a further chunk takes what is left of them (a tree past [`MAX_CHUNK`]).
    planned: usize,
}

/// Most bytes in one metadata chunk: a list's offset in its chunk is 32-bit ([`Seq`], [`SharedSeq`]).
pub const MAX_CHUNK: usize = u32::MAX as usize;

impl NodeArena {
    /// Bytes of a further chunk when the first one is full.
    pub const SPILL: usize = 1 << 20;

    /// An arena whose first chunk holds `bytes` (allocated now; at most [`MAX_CHUNK`], a further chunk takes the
    /// rest).
    pub fn with_capacity(bytes: usize) -> NodeArena {
        let mut a = NodeArena { chunk: None, used: 0, cap: 0, chunks: 0, bytes: 0, planned: bytes };
        if bytes > 0 {
            a.grow(bytes.min(MAX_CHUNK));
        }
        a
    }

    fn grow(&mut self, bytes: usize) {
        self.chunk = Some(Arc::new(Chunk::new(bytes)));
        self.used = 0;
        self.cap = bytes;
        self.chunks += 1;
    }

    /// Room for `n` values of `T` (uninitialised): its address and the chunk it is in (`None`
    /// for zero bytes).
    fn take<T>(&mut self, n: usize) -> (NonNull<T>, Option<Arc<Chunk>>) {
        let size = std::mem::size_of::<T>().checked_mul(n).expect("metadata size");
        if size == 0 {
            return (NonNull::dangling(), None);
        }
        let align = std::mem::align_of::<T>();
        assert!(align <= Chunk::ALIGN, "metadata alignment");
        let mut at = self.used.next_multiple_of(align);
        if self.chunk.is_none() || at + size > self.cap {
            assert!(size <= MAX_CHUNK, "metadata of more than one chunk");
            // The rest of the planned bytes (a tree past one chunk), else a spill chunk for a short count.
            let rest = self.planned.saturating_sub(self.bytes);
            self.grow(size.max(rest).max(Self::SPILL).min(MAX_CHUNK));
            at = 0;
        }
        let c = self.chunk.as_ref().expect("chunk");
        // In bounds: `at + size <= cap`, the chunk's size; `at` is aligned and so is the base (64 bytes or whole
        // pages). Safe code since the unsafe gate's burn-down (a wrapping offset and a null check, at build time).
        debug_assert!(at + size <= c.layout.size() && (c.ptr.as_ptr() as usize + at) % align == 0);
        let ptr = NonNull::new(c.ptr.as_ptr().wrapping_add(at) as *mut T).expect("arena place");
        self.bytes += at + size - self.used;
        self.used = at + size;
        (ptr, Some(c.clone()))
    }

    /// The place of one value, to be written later ([`Reserved::init`]): the builder reserves a
    /// node's body before building its subtree, so the body comes first (pre-order).
    pub fn reserve<T>(&mut self) -> Reserved<T> {
        let (ptr, owner) = self.take::<T>(1);
        Reserved { ptr, owner }
    }

    /// `v` in the arena.
    pub fn boxed<T>(&mut self, v: T) -> NodeBox<T> {
        self.reserve().init(v)
    }

    /// The places of `n` values, filled one by one ([`SeqBuilder::push`]).
    pub fn reserve_seq<T>(&mut self, n: usize) -> SeqBuilder<T> {
        assert!(n <= u32::MAX as usize, "a list of more than 2^32 values");
        let (ptr, owner) = self.take::<T>(n);
        SeqBuilder { ptr, cap: n, filled: 0, owner }
    }

    /// The values of `items` in the arena.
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

    /// The values of `items` as a list several nodes may share ([`SharedSeq`]: a heap block of its own, not in the
    /// arena; nothing of the arena is used).
    pub fn shared<T, I>(&mut self, items: I) -> SharedSeq<T>
    where
        T: Copy,
        I: IntoIterator<Item = T>,
        I::IntoIter: ExactSizeIterator,
    {
        items.into_iter().collect()
    }

    /// Chunks allocated so far (1 when the count was exact).
    pub fn chunks(&self) -> usize {
        self.chunks
    }

    /// Bytes handed out (alignment padding included).
    pub fn used(&self) -> usize {
        self.bytes
    }
}

/// A reserved place for one `T` in a [`NodeArena`]; nothing is dropped if it is never written.
pub struct Reserved<T> {
    ptr: NonNull<T>,
    owner: Option<Arc<Chunk>>,
}

impl<T> Reserved<T> {
    /// Write the value: the handle that owns it.
    pub fn init(self, v: T) -> NodeBox<T> {
        // SAFETY: the place is unused, aligned for `T` and big enough (`NodeArena::take`), inside a chunk `owner`
        // keeps alive (or dangling for a zero-sized `T`, where a write touches no memory); `self` is consumed, so it
        // is written once.
        unsafe { self.ptr.as_ptr().write(v) };
        NodeBox { ptr: self.ptr, owner: self.owner }
    }
}

/// `n` reserved places in a [`NodeArena`], filled in order; the values written are dropped if
/// it is never finished.
pub struct SeqBuilder<T> {
    ptr: NonNull<T>,
    cap: usize,
    filled: usize,
    owner: Option<Arc<Chunk>>,
}

impl<T> SeqBuilder<T> {
    pub fn push(&mut self, v: T) {
        assert!(self.filled < self.cap, "more values than reserved");
        let place = self.ptr.as_ptr().wrapping_add(self.filled);
        // SAFETY: place `filled` < `cap` is in the reserved range (aligned, inside the chunk `owner` keeps alive) and
        // not written yet (`filled` only grows).
        unsafe { place.write(v) };
        self.filled += 1;
    }

    /// The list, once every place is written.
    pub fn finish(mut self) -> Seq<T> {
        assert_eq!(self.filled, self.cap, "fewer values than reserved");
        let owner = self.owner.take();
        // The places' byte offset in their chunk (below MAX_CHUNK: `NodeArena::take`), 0 without a chunk.
        let off = owner.as_ref().map_or(0, |c| self.ptr.as_ptr() as usize - c.ptr.as_ptr() as usize);
        let s = Seq { owner, off: u32::try_from(off).expect("chunk offset"), len: self.cap as u32, _values: PhantomData };
        self.filled = 0;
        s
    }
}

impl<T> Drop for SeqBuilder<T> {
    fn drop(&mut self) {
        // Only on an unfinished list (a panic while building): drop what was written.
        // SAFETY: the first `filled` places hold values written by `push` and owned by nobody else (`finish` sets
        // `filled` to 0 when it hands them to the `Seq`); each is dropped once.
        unsafe { std::ptr::drop_in_place(std::ptr::slice_from_raw_parts_mut(self.ptr.as_ptr(), self.filled)) };
    }
}

/// A node's body (a decision or a chance node) in its tree's [`NodeArena`], or in a heap box of
/// its own ([`NodeBox::new`]). Owns the value like a `Box`; derefs to it.
pub struct NodeBox<T> {
    ptr: NonNull<T>,
    /// `None`: a heap box of its own.
    owner: Option<Arc<Chunk>>,
}

// SAFETY: the unique owner of its value, like `Box<T>` (the chunk it may sit in holds bytes only, `Chunk` is Send).
unsafe impl<T: Send> Send for NodeBox<T> {}
// SAFETY: `&NodeBox` gives only `&T`, like `&Box<T>`.
unsafe impl<T: Sync> Sync for NodeBox<T> {}

impl<T> NodeBox<T> {
    /// `v` in a heap box of its own (not in an arena).
    pub fn new(v: T) -> NodeBox<T> {
        NodeBox { ptr: NonNull::from(Box::leak(Box::new(v))), owner: None }
    }

    /// Where the value sits: its chunk's address and its byte offset in it, `None` in a heap box.
    pub fn placement(&self) -> Option<(usize, usize)> {
        let c = self.owner.as_ref()?;
        Some((c.ptr.as_ptr() as usize, self.ptr.as_ptr() as usize - c.ptr.as_ptr() as usize))
    }

    /// Allocated bytes of the chunk the value is in (`None` in a heap box), for memory reports.
    pub fn chunk_bytes(&self) -> Option<usize> {
        self.owner.as_ref().map(|c| c.layout.size())
    }
}

impl<T> Drop for NodeBox<T> {
    fn drop(&mut self) {
        if self.owner.is_some() {
            // SAFETY: the value was written by `Reserved::init` and is owned by this handle alone; dropped once. The
            // chunk's memory is freed later, with the last handle into it.
            unsafe { std::ptr::drop_in_place(self.ptr.as_ptr()) };
        } else {
            // SAFETY: a heap box of its own: `ptr` came from `Box::leak` in `NodeBox::new`, freed once (here).
            drop(unsafe { Box::from_raw(self.ptr.as_ptr()) });
        }
    }
}

impl<T> std::ops::Deref for NodeBox<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        // SAFETY: `ptr` is an initialised `T` owned by this handle (in a chunk `owner` keeps alive, or its own
        // box); no `&mut` to it exists while `&self` is borrowed.
        unsafe { self.ptr.as_ref() }
    }
}

impl<T> std::ops::DerefMut for NodeBox<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as in `deref`; `&mut self` is the only way to the value.
        unsafe { self.ptr.as_mut() }
    }
}

impl<T> AsRef<T> for NodeBox<T> {
    fn as_ref(&self) -> &T {
        self
    }
}

impl<T> AsMut<T> for NodeBox<T> {
    fn as_mut(&mut self) -> &mut T {
        self
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for NodeBox<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// A node's list (children, a chance node's cards) in its tree's [`NodeArena`], or in a chunk of its
/// own (`From<Vec<T>>`, `collect`, `clone`). Owns its values like a `Vec`; derefs to `[T]`. 16 bytes
/// (2026-12-18; 24 before, like a `Vec`): the chunk it keeps alive, the byte offset of its first value
/// in it and its length, both 32-bit; no allocation and no allocator rounding of its own in a built tree.
pub struct Seq<T> {
    /// `None`: empty, or values of a zero-sized type (no bytes).
    owner: Option<Arc<Chunk>>,
    off: u32,
    len: u32,
    /// Owns `T`s (drop check, variance), as `Vec<T>`.
    _values: PhantomData<T>,
}

// SAFETY: the unique owner of its values, like `Vec<T>` (the chunk it may sit in holds bytes only).
unsafe impl<T: Send> Send for Seq<T> {}
// SAFETY: `&Seq` gives only `&[T]`, like `&Vec<T>`.
unsafe impl<T: Sync> Sync for Seq<T> {}

impl<T> Seq<T> {
    /// An empty list.
    pub const fn new() -> Seq<T> {
        Seq { owner: None, off: 0, len: 0, _values: PhantomData }
    }

    /// The first value's address: the chunk's base plus the offset (the places `NodeArena::take` handed out, inside
    /// the chunk and aligned for `T`), dangling without a chunk (empty, or zero-sized values).
    #[inline]
    fn start(&self) -> *mut T {
        match &self.owner {
            Some(c) => c.ptr.as_ptr().wrapping_add(self.off as usize) as *mut T,
            None => NonNull::dangling().as_ptr(),
        }
    }

    /// Where the list sits: its chunk's address and its byte offset in it, `None` without a chunk (empty).
    pub fn placement(&self) -> Option<(usize, usize)> {
        let c = self.owner.as_ref()?;
        Some((c.ptr.as_ptr() as usize, self.off as usize))
    }

    /// Allocated bytes of the chunk the list is in (`None` outside an arena), for memory reports.
    pub fn chunk_bytes(&self) -> Option<usize> {
        self.owner.as_ref().map(|c| c.layout.size())
    }

    /// Shorten the list to `n` values, dropping the rest.
    pub fn truncate(&mut self, n: usize) {
        if n >= self.len as usize {
            return;
        }
        // Drop the tail in place; its room stays in the chunk, unused.
        let tail = std::ptr::slice_from_raw_parts_mut(self.start().wrapping_add(n), self.len as usize - n);
        self.len = n as u32;
        // SAFETY: `n < len`, so the tail is the list's last `len - n` initialised values, owned by this handle alone;
        // `len` is shortened first, so they are dropped once, also if a drop panics.
        unsafe { std::ptr::drop_in_place(tail) };
    }

    /// The values as a vector (moved out; the list's room stays where it was).
    pub fn into_vec(mut self) -> Vec<T> {
        let len = self.len as usize;
        let mut v = Vec::with_capacity(len);
        // SAFETY: the list's `len` initialised values move into `v`'s new buffer (room for `len`, cannot overlap);
        // the list stops owning them below (`len = 0`), so each is dropped once, by `v`.
        unsafe { std::ptr::copy_nonoverlapping(self.start(), v.as_mut_ptr(), len) };
        // SAFETY: the first `len` entries of `v` were just initialised.
        unsafe { v.set_len(len) };
        // Nothing left to drop; the chunk reference (if any) goes with `self`.
        self.len = 0;
        v
    }
}

impl<T: Copy> Seq<T> {
    /// The values as an immutable list that several nodes may share ([`SharedSeq`], a heap block of its own).
    pub fn share(self) -> SharedSeq<T> {
        SharedSeq::from(&self[..])
    }
}

impl<T> Drop for Seq<T> {
    fn drop(&mut self) {
        let s = std::ptr::slice_from_raw_parts_mut(self.start(), self.len as usize);
        // SAFETY: the list's `len` initialised values (in the chunk `owner` keeps alive, or zero-sized), owned by this
        // handle alone; dropped once. The chunk is freed with its last handle.
        unsafe { std::ptr::drop_in_place(s) };
    }
}

impl<T> Default for Seq<T> {
    fn default() -> Seq<T> {
        Seq::new()
    }
}

/// The values in a chunk of their own (a one-list node arena).
impl<T> From<Vec<T>> for Seq<T> {
    fn from(v: Vec<T>) -> Seq<T> {
        if v.is_empty() {
            return Seq::new();
        }
        assert!(v.len() <= u32::MAX as usize, "a list of more than 2^32 values");
        let bytes = std::mem::size_of::<T>() * v.len();
        NodeArena::with_capacity(bytes).seq(v)
    }
}

impl<T: Clone> From<&[T]> for Seq<T> {
    fn from(v: &[T]) -> Seq<T> {
        Seq::from(v.to_vec())
    }
}

impl<T> FromIterator<T> for Seq<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> Seq<T> {
        Seq::from(it.into_iter().collect::<Vec<T>>())
    }
}

impl<T> std::ops::Deref for Seq<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        // SAFETY: `start()` is `len` initialised values owned by this handle (places `NodeArena::take` handed out
        // once, aligned and inside the chunk `owner` keeps alive), or dangling with `len` 0 or zero-sized values; no
        // `&mut` to them exists while `&self` is borrowed.
        unsafe { std::slice::from_raw_parts(self.start(), self.len as usize) }
    }
}

impl<T> std::ops::DerefMut for Seq<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as in `deref`; `&mut self` is the only way to the values.
        unsafe { std::slice::from_raw_parts_mut(self.start(), self.len as usize) }
    }
}

/// A copy of the values in a chunk of their own (not in the tree's arena).
impl<T: Clone> Clone for Seq<T> {
    fn clone(&self) -> Seq<T> {
        Seq::from(&self[..])
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Seq<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Seq<T> {
    fn eq(&self, o: &Seq<T>) -> bool {
        **self == **o
    }
}

impl<T: Eq> Eq for Seq<T> {}

impl<T: PartialEq> PartialEq<Vec<T>> for Seq<T> {
    fn eq(&self, o: &Vec<T>) -> bool {
        **self == o[..]
    }
}

impl<T: PartialEq> PartialEq<Seq<T>> for Vec<T> {
    fn eq(&self, o: &Seq<T>) -> bool {
        self[..] == **o
    }
}

impl<T: PartialEq> PartialEq<[T]> for Seq<T> {
    fn eq(&self, o: &[T]) -> bool {
        **self == *o
    }
}

impl<T: PartialEq, const N: usize> PartialEq<[T; N]> for Seq<T> {
    fn eq(&self, o: &[T; N]) -> bool {
        **self == o[..]
    }
}

/// The values, moved out (through a vector).
impl<T> IntoIterator for Seq<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Seq<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Seq<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// An immutable list of `Copy` values that several nodes may hold (2026-12-18: the decisions' action lists, one per
/// distinct menu instead of one per decision; a GTO Wizard flop tree's 13 M actions took 210 MB, its distinct menus a
/// few kilobytes; results/arena_storage_2026-12-18). An `Arc<[T]>`: a heap block per distinct list (a tree has few),
/// 16 bytes per handle like [`Seq`], `clone` another handle to the same values, derefs to `[T]` and never to
/// `&mut [T]`. Safe code: no address arithmetic, so it is the same type in the safe variant (`crate::arena_checked`).
pub struct SharedSeq<T: Copy>(Arc<[T]>);

impl<T: Copy> SharedSeq<T> {
    /// An empty list.
    pub fn new() -> SharedSeq<T> {
        SharedSeq(Arc::new([]))
    }

    /// Lists are not in a node arena: always `None` (as for a heap `Seq`); two handles to one list have the same
    /// `as_ptr()`.
    pub fn placement(&self) -> Option<(usize, usize)> {
        None
    }
}

impl<T: Copy> Clone for SharedSeq<T> {
    /// Another handle to the same values.
    fn clone(&self) -> SharedSeq<T> {
        SharedSeq(self.0.clone())
    }
}

impl<T: Copy> std::ops::Deref for SharedSeq<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T: Copy> Default for SharedSeq<T> {
    fn default() -> SharedSeq<T> {
        SharedSeq::new()
    }
}

impl<T: Copy> From<Vec<T>> for SharedSeq<T> {
    fn from(v: Vec<T>) -> SharedSeq<T> {
        SharedSeq(v.into())
    }
}

impl<T: Copy> From<&[T]> for SharedSeq<T> {
    fn from(v: &[T]) -> SharedSeq<T> {
        SharedSeq(v.into())
    }
}

impl<T: Copy> FromIterator<T> for SharedSeq<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> SharedSeq<T> {
        SharedSeq(it.into_iter().collect())
    }
}

impl<T: Copy + std::fmt::Debug> std::fmt::Debug for SharedSeq<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: Copy + PartialEq> PartialEq for SharedSeq<T> {
    fn eq(&self, o: &SharedSeq<T>) -> bool {
        self.0[..] == o.0[..]
    }
}

impl<T: Copy + Eq> Eq for SharedSeq<T> {}

impl<T: Copy + PartialEq> PartialEq<Vec<T>> for SharedSeq<T> {
    fn eq(&self, o: &Vec<T>) -> bool {
        self.0[..] == o[..]
    }
}

impl<T: Copy + PartialEq> PartialEq<SharedSeq<T>> for Vec<T> {
    fn eq(&self, o: &SharedSeq<T>) -> bool {
        self[..] == o.0[..]
    }
}

impl<T: Copy + PartialEq> PartialEq<[T]> for SharedSeq<T> {
    fn eq(&self, o: &[T]) -> bool {
        self.0[..] == *o
    }
}

impl<T: Copy + PartialEq, const N: usize> PartialEq<[T; N]> for SharedSeq<T> {
    fn eq(&self, o: &[T; N]) -> bool {
        self.0[..] == o[..]
    }
}

impl<'a, T: Copy> IntoIterator for &'a SharedSeq<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One random operation sequence on an arena module (`arena_fast` or `arena_checked`), returning a log of every
    /// value read and every count; the differential test compares the two logs.
    macro_rules! scenario {
        ($m:path, $seed:expr) => {{
            use $m as m;
            let mut seed: u64 = $seed;
            let mut next = move |k: u64| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 33) % k.max(1)
            };
            let mut log: Vec<String> = Vec::new();
            let mut a = m::Arena::<f32>::with_capacity(next(64) as usize);
            let mut b = m::Arena::<u16>::with_capacity(next(64) as usize);
            let mut rows: Vec<m::Row<f32>> = Vec::new();
            let mut shorts: Vec<m::Row<u16>> = Vec::new();
            let mut nodes = m::NodeArena::with_capacity(next(512) as usize);
            let mut lists: Vec<m::Seq<String>> = Vec::new();
            let mut boxes: Vec<m::NodeBox<String>> = Vec::new();
            let mut shared: Vec<m::SharedSeq<u64>> = Vec::new();
            let steps = if cfg!(miri) { 60 } else { 600 };
            for step in 0..steps {
                match next(13) {
                    0 | 1 => {
                        let n = next(40) as usize;
                        let mut r = a.row(n);
                        for (i, x) in r.iter_mut().enumerate() {
                            *x = (step * 100 + i) as f32 * 0.5;
                        }
                        rows.push(r);
                    }
                    2 => {
                        let mut r = b.row(next(20) as usize);
                        r.iter_mut().for_each(|x| *x = step as u16);
                        shorts.push(r);
                    }
                    3 if !rows.is_empty() => {
                        let k = next(rows.len() as u64) as usize;
                        let n = next(50) as usize;
                        rows[k].truncate(n);
                    }
                    4 if !rows.is_empty() => {
                        let k = next(rows.len() as u64) as usize;
                        let c = rows[k].clone();
                        let src: Vec<f32> = (0..next(30)).map(|i| i as f32 - 3.0).collect();
                        rows[k].assign(&src);
                        rows.push(c);
                    }
                    5 => {
                        let v: Vec<String> = (0..next(6)).map(|i| format!("s{step}-{i}")).collect();
                        lists.push(nodes.seq(v));
                    }
                    6 => {
                        let n = next(5) as usize;
                        let mut sb = nodes.reserve_seq::<String>(n);
                        let fill = if next(4) == 0 { next(n as u64 + 1) as usize } else { n };
                        for i in 0..fill {
                            sb.push(format!("p{step}-{i}"));
                        }
                        // An unfinished builder drops what it holds.
                        if fill == n {
                            lists.push(sb.finish());
                        }
                    }
                    7 => boxes.push(if next(2) == 0 { nodes.boxed(format!("b{step}")) } else { m::NodeBox::new(format!("h{step}")) }),
                    8 if !lists.is_empty() => {
                        let k = next(lists.len() as u64) as usize;
                        let n = next(6) as usize;
                        lists[k].truncate(n);
                        if next(3) == 0 {
                            let v = lists.swap_remove(k).into_vec();
                            log.push(format!("into_vec {v:?}"));
                            lists.push(m::Seq::from(v));
                        }
                    }
                    9 if !lists.is_empty() => {
                        let k = next(lists.len() as u64) as usize;
                        let c = lists[k].clone();
                        lists.push(c);
                        if !boxes.is_empty() {
                            let j = next(boxes.len() as u64) as usize;
                            boxes[j].push('!');
                        }
                    }
                    10 => {
                        // A shared list (a decision's actions): in the node arena, from a vector, or a unique list
                        // made shared; then held by one more handle or two.
                        let v: Vec<u64> = (0..next(5)).map(|i| step as u64 * 10 + i).collect();
                        let l = match next(3) {
                            0 => nodes.shared(v),
                            1 => m::SharedSeq::from(v),
                            _ => nodes.seq(v).share(),
                        };
                        for _ in 0..next(3) {
                            shared.push(l.clone());
                        }
                        shared.push(l);
                    }
                    11 if !shared.is_empty() => {
                        let k = next(shared.len() as u64) as usize;
                        log.push(format!("shared {:?} {}", &shared[k][..], shared[k] == shared[k].to_vec()));
                        if next(2) == 0 {
                            shared.swap_remove(k);
                        }
                    }
                    _ => {
                        // Drop some handles (an arena's block outlives its handle until the last row goes).
                        if next(2) == 0 && !rows.is_empty() {
                            let k = next(rows.len() as u64) as usize;
                            rows.swap_remove(k);
                        }
                        if next(2) == 0 && !lists.is_empty() {
                            let k = next(lists.len() as u64) as usize;
                            lists.swap_remove(k);
                        }
                        if next(8) == 0 {
                            // Every other time an arena of small blocks (a tree past one block, scaled down; rows
                            // are at most 39 entries).
                            a = if next(2) == 0 {
                                m::Arena::<f32>::with_capacity(next(64) as usize)
                            } else {
                                m::Arena::<f32>::with_block_limit(next(200) as usize, 40 + next(24) as usize)
                            };
                            nodes = m::NodeArena::with_capacity(next(512) as usize);
                        }
                    }
                }
                if step % 25 == 0 {
                    log.push(format!("{step}: a {} {} b {} {} nodes {} {}", a.blocks(), a.used(), b.blocks(), b.used(), nodes.chunks(), nodes.used()));
                }
            }
            for r in &rows {
                log.push(format!("{:?}", r.iter().map(|x| x.to_bits()).collect::<Vec<_>>()));
            }
            for r in &shorts {
                log.push(format!("{:?}", &r[..]));
            }
            for l in &lists {
                log.push(format!("{:?}", &l[..]));
            }
            for x in &boxes {
                log.push(format!("{:?}", &**x));
            }
            for l in &shared {
                log.push(format!("{:?}", &l[..]));
            }
            log
        }};
    }

    /// The unsafe gate's differential test of the arena (safety/unsafe_sites.toml): random sequences of rows, node
    /// lists and boxes (written, truncated, cloned, assigned, moved out, dropped in any order, arenas replaced while
    /// their rows live) on theta's arena and on its safe variant (`arena_checked`), every value read and every
    /// count compared. Under Miri (fewer steps) it also checks the arena's pointer use against the aliasing rules.
    /// The safe variant's handles have the same sizes, so node sizes and memory figures match (the goldens pass on
    /// `checked-kernels` too).
    #[test]
    fn checked_handles_have_the_arena_sizes() {
        use std::mem::size_of;
        assert_eq!(size_of::<Row<f32>>(), size_of::<crate::arena_checked::Row<f32>>());
        assert_eq!(size_of::<Seq<u64>>(), size_of::<crate::arena_checked::Seq<u64>>());
        assert_eq!(size_of::<NodeBox<[u64; 4]>>(), size_of::<crate::arena_checked::NodeBox<[u64; 4]>>());
        assert_eq!(size_of::<SharedSeq<u64>>(), size_of::<crate::arena_checked::SharedSeq<u64>>());
        // The handles' own sizes (2026-12-18): a row, a list and a shared list 16 bytes (owner, 32-bit offset and
        // length), a node body's box 16.
        assert_eq!([size_of::<Row<f32>>(), size_of::<Seq<u64>>(), size_of::<SharedSeq<u64>>(), size_of::<NodeBox<u64>>()], [16; 4]);
    }

    /// An arena larger than one block ([`MAX_BLOCK`], scaled down by `with_block_limit`): further blocks take the
    /// rest of the count, rows never cross a block, offsets start again at 0 in each, every row reads back.
    #[test]
    fn an_arena_past_one_block_takes_the_rest_in_further_blocks() {
        let mut a = Arena::<u16>::with_block_limit(25, 10);
        let mut rows: Vec<Row<u16>> = (0..8).map(|k| a.row(3 + k % 2)).collect();
        // 3 + 4 + 3 = 10 fills the first block; the next ones go to blocks of the rest (at most 10).
        assert_eq!(a.used(), 28);
        assert_eq!(a.blocks(), 4, "25 planned in blocks of 10, then a spill for the 3 over the count");
        for (k, r) in rows.iter_mut().enumerate() {
            r.iter_mut().for_each(|x| *x = k as u16 + 1);
        }
        for (k, r) in rows.iter().enumerate() {
            assert!(r.iter().all(|&x| x == k as u16 + 1));
            let (_, off) = r.placement().unwrap();
            assert!(off + r.len() <= r.block_len() && r.block_len() <= 10);
        }
        assert_eq!(rows[3].placement().unwrap().1, 0, "the fourth row starts the second block");
        let checked = {
            let mut c = crate::arena_checked::Arena::<u16>::with_block_limit(25, 10);
            (0..8).for_each(|k| drop(c.row(3 + k % 2)));
            (c.blocks(), c.used())
        };
        assert_eq!(checked, (a.blocks(), a.used()));
    }

    /// Shared lists: one menu's actions held by many decisions, values readable through every handle (one heap
    /// block, the same address), kept while any handle lives, equal to the same values in a list of their own; the
    /// node arena gives none of its bytes to them.
    #[test]
    fn shared_lists_are_read_through_every_handle() {
        let mut a = NodeArena::with_capacity(64);
        let s = a.shared([1u64, 2, 3]);
        assert_eq!(a.used(), 0, "a shared list takes nothing of the node arena");
        let t = s.clone();
        let u: SharedSeq<u64> = vec![1u64, 2, 3].into();
        drop(a);
        assert_eq!((&s[..], s.as_ptr(), s == t, s == u), (&[1u64, 2, 3][..], t.as_ptr(), true, true));
        assert!(u.as_ptr() != s.as_ptr() && s.placement().is_none());
        drop(s);
        assert_eq!(t, vec![1u64, 2, 3]);
        let e: SharedSeq<u64> = SharedSeq::new();
        assert!(e.is_empty() && e.placement().is_none());
        let z: SharedSeq<()> = vec![(); 3].into();
        assert_eq!(z.len(), 3);
    }

    #[test]
    fn arenas_match_on_random_operations() {
        for seed in 1..=if cfg!(miri) { 3 } else { 40 } {
            let fast = scenario!(crate::arena_fast, seed);
            let checked = scenario!(crate::arena_checked, seed);
            assert_eq!(fast, checked, "seed {seed}");
        }
    }

    /// The kernel marks a big arena's mapping for huge pages (`hg` in its `VmFlags`), where it has them, and the arena is
    /// zero and writable from end to end.
    #[test]
    #[cfg(target_os = "linux")]
    #[cfg_attr(miri, ignore = "reads /proc/self/smaps; Miri has no madvise")]
    #[cfg_attr(theta_asan, ignore = "under AddressSanitizer blocks come from the global allocator")]
    #[cfg_attr(feature = "checked-kernels", ignore = "the checked arena's rows are heap blocks")]
    fn a_big_arena_asks_for_huge_pages() {
        let n = (8 << 20) / 4 + 5;
        let mut row = Arena::<f32>::with_capacity(n).row(n);
        assert!(row.iter().all(|&x| x == 0.0));
        row.iter_mut().enumerate().for_each(|(i, x)| *x = i as f32);
        assert!(row.iter().enumerate().all(|(i, &x)| x == i as f32));
        if !std::path::Path::new("/sys/kernel/mm/transparent_hugepage/enabled").exists() {
            return; // a kernel without them
        }
        let at = row.as_ptr() as usize;
        let maps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        let mut ours = false;
        for line in maps.lines() {
            if let Some((a, b)) = line.split_whitespace().next().and_then(|r| r.split_once('-')) {
                if let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) {
                    ours = (a..b).contains(&at);
                }
            }
            if ours && line.starts_with("VmFlags:") {
                assert!(line.split_whitespace().any(|f| f == "hg"), "{line}");
                return;
            }
        }
        panic!("the arena's mapping is not in /proc/self/smaps");
    }

    #[test]
    fn rows_are_disjoint_contiguous_and_outlive_the_arena() {
        let mut a = Arena::<f32>::with_capacity(10);
        let mut r1 = a.row(4);
        let mut r2 = a.row(6);
        assert_eq!(a.blocks(), 1);
        let (b1, o1) = r1.placement().unwrap();
        let (b2, o2) = r2.placement().unwrap();
        assert_eq!((b1, o1, o2), (b2, 0, 4));
        r1.iter_mut().for_each(|x| *x = 1.0);
        r2.iter_mut().for_each(|x| *x = 2.0);
        drop(a);
        assert_eq!(&r1[..], &[1.0; 4]);
        assert_eq!(&r2[..], &[2.0; 6]);
        // Past the capacity: a further block.
        let mut a = Arena::<i16>::with_capacity(3);
        let x = a.row(2);
        let y = a.row(2);
        assert_eq!(a.blocks(), 2);
        assert_eq!(a.used(), 4);
        assert!(x.iter().chain(y.iter()).all(|&v| v == 0));
        assert_ne!(x.placement().unwrap().0, y.placement().unwrap().0);
    }

    #[test]
    fn clone_copies_and_conversions_round_trip() {
        let mut a = Arena::<f32>::with_capacity(8);
        let mut r = a.row(3);
        r.copy_from_slice(&[1.0, 2.0, 3.0]);
        let mut c = r.clone();
        c[0] = 9.0;
        assert_eq!(r, vec![1.0, 2.0, 3.0]);
        assert_ne!(c.placement().unwrap().0, r.placement().unwrap().0);
        let v: Row<f32> = vec![4.0, 5.0].into();
        assert_eq!(v.len(), 2);
        let mut t = r;
        t.truncate(1);
        assert_eq!(&t[..], &[1.0]);
        t.truncate(0);
        assert!(t.is_empty() && t.placement().is_none());
        assert!(Row::<u16>::zeros(5).iter().all(|&x| x == 0));
        assert!(Row::<f32>::new().is_empty());
    }

    type Place = Option<(usize, usize)>;

    /// Every decision's rows, depth-first pre-order: (regret placement, sum placement, length),
    /// or the 16-bit pair's.
    fn layout(n: &crate::tree::Node, out: &mut Vec<(Place, Place, usize)>) {
        use crate::tree::Node;
        match n {
            Node::Action(a) => {
                match a.packed.as_deref() {
                    Some(pk) => out.push((pk.regrets.placement(), pk.strat.placement(), pk.regrets.len())),
                    None => out.push((a.regrets.placement(), a.strat_sum.placement(), a.regrets.len())),
                }
                a.children.iter().for_each(|c| layout(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| layout(c, out)),
            _ => {}
        }
    }

    /// One block per arena, rows back to back in depth-first pre-order, a decision's regret
    /// and sum rows at the same offset.
    fn assert_one_arena(g: &crate::solver::Game, sums: bool) {
        let mut rows = vec![];
        layout(&g.root, &mut rows);
        assert!(rows.len() > 10);
        let (rb, _) = rows[0].0.unwrap();
        let sb = rows[0].1.map(|x| x.0);
        let mut next = 0;
        for &(r, s, len) in &rows {
            let (b, off) = r.unwrap();
            assert_eq!((b, off), (rb, next), "regret rows not contiguous in one block");
            if sums {
                assert_eq!(s, Some((sb.unwrap(), off)), "sum row not beside its regret row");
            } else {
                assert!(s.is_none());
            }
            next += len;
        }
    }

    fn turn_game(opts: crate::solver::BuildOptions) -> crate::solver::Game {
        use crate::tree::{StreetSizes, TreeConfig};
        let board = crate::cards::parse_board("Qh Jh 2c 8d").unwrap();
        let mut cfg = TreeConfig { board, pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![50.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
            }
        }
        let r = crate::range::Range::parse("AA,KK,QQ,AK,AQ,KQ,JT,T9s,22").unwrap();
        crate::solver::Game::with_options(cfg, [&r, &r], opts).unwrap()
    }

    /// A river tree small enough for Miri: the build's arenas (regrets, strategy sums, node
    /// metadata) and an iteration, compression and back, as `a_built_tree_is_one_arena_in_depth_first_order`
    /// checks them on a turn tree.
    #[test]
    #[cfg_attr(feature = "checked-kernels", ignore = "checks where the arena puts rows; checked-kernels has no arena")]
    fn a_small_river_tree_is_one_arena() {
        use crate::solver::BuildOptions;
        use crate::tree::{StreetSizes, TreeConfig};
        let board = crate::cards::parse_board("Qh Jh 2c 8d 3s").unwrap();
        let mut cfg = TreeConfig { board, pot: 100.0, eff_stack: 1000.0, cap: 3, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![33.0, 75.0], raise: vec![50.0, 100.0], reraise: vec![], donk: None, allin: true };
            }
        }
        let r = crate::range::Range::parse("AA,KK,AK").unwrap();
        let mut g = crate::solver::Game::with_options(cfg, [&r, &r], BuildOptions { compressed: false, isomorphic: false }).unwrap();
        assert_one_arena(&g, true);
        assert_meta_one_chunk(&g);
        g.iterate();
        g.set_compression(true);
        assert_one_arena(&g, true);
        g.set_compression(false);
        assert_one_arena(&g, true);
    }

    /// The node metadata of a built tree: one chunk; in depth-first order a decision's body, its children's slots,
    /// then each child's subtree (a chance node: body, cards, mirrors, slots); decision ids 0, 1, 2, ... in the same
    /// order; a decision's action list shared by every decision with an equal menu (one heap block per menu).
    fn assert_meta_one_chunk(g: &crate::solver::Game) {
        use crate::tree::Node;
        type Menus = std::collections::HashMap<String, usize>;
        fn walk(n: &Node, base: &mut Option<usize>, at: &mut usize, id: &mut u32, menus: &mut Menus) {
            let mut next = |p: Option<(usize, usize)>, len: usize| {
                let Some((b, off)) = p else {
                    assert_eq!(len, 0, "a list outside the node arena");
                    return;
                };
                assert_eq!(*base.get_or_insert(b), b, "node metadata in more than one chunk");
                assert!(off >= *at, "not depth-first: {off} < {at}");
                *at = off;
            };
            match n {
                Node::Action(a) => {
                    next(a.placement(), 1);
                    assert_eq!(a.id, *id, "decision ids are depth-first");
                    *id += 1;
                    // The action list is shared (a heap block per distinct menu, not in the node arena): every
                    // decision with an equal menu holds the same one.
                    let key = format!("{:?}", &a.actions[..]);
                    let at_list = a.actions.as_ptr() as usize;
                    assert_eq!(*menus.entry(key).or_insert(at_list), at_list, "an equal menu with a list of its own");
                    assert!(a.actions.placement().is_none());
                    next(a.children.placement(), a.children.len());
                    a.children.iter().for_each(|c| walk(c, base, at, id, menus));
                }
                Node::Chance(c) => {
                    next(c.placement(), 1);
                    next(c.cards.placement(), c.cards.len());
                    next(c.mirrors.placement(), c.mirrors.len());
                    next(c.children().placement(), c.children().len());
                    c.children().iter().for_each(|x| walk(x, base, at, id, menus));
                }
                _ => {}
            }
        }
        let (mut base, mut at, mut id, mut menus) = (None, 0, 0, Menus::new());
        walk(&g.root, &mut base, &mut at, &mut id, &mut menus);
        assert!(id > 10);
        assert!(menus.len() < id as usize, "menus are shared");
    }

    #[test]
    fn node_lists_and_boxes_own_their_values() {
        use std::rc::Rc;
        let probe = Rc::new(());
        let mut a = NodeArena::with_capacity(32);
        // In the arena, in a heap block, truncated, moved out, spilled past the capacity.
        let mut s = a.seq((0..5).map(|_| probe.clone()));
        let h: Seq<Rc<()>> = (0..3).map(|_| probe.clone()).collect();
        let b = a.boxed(probe.clone());
        assert_eq!(Rc::strong_count(&probe), 10);
        assert_eq!(a.chunks(), 2, "a further chunk when the first is full");
        s.truncate(2);
        assert_eq!(Rc::strong_count(&probe), 7);
        let mut h2 = h.clone();
        h2.truncate(1);
        assert_eq!(Rc::strong_count(&probe), 8);
        let v = s.into_vec();
        assert_eq!(v.len(), 2);
        drop(a);
        assert_eq!(Rc::strong_count(&probe), 8, "values outlive the arena handle");
        drop((v, h, h2, b));
        assert_eq!(Rc::strong_count(&probe), 1);
        // An unfinished list drops what it holds.
        let mut a = NodeArena::with_capacity(1 << 10);
        let mut part = a.reserve_seq::<Rc<()>>(3);
        part.push(probe.clone());
        drop(part);
        assert_eq!(Rc::strong_count(&probe), 1);
        let nb = NodeBox::new(vec![1, 2]);
        assert!(nb.placement().is_none() && nb.len() == 2);
        let e: Seq<u8> = Seq::new();
        assert!(e.is_empty() && e.placement().is_none());
        assert_eq!(a.seq([1u8, 2, 3]), vec![1u8, 2, 3]);
    }

    #[test]
    #[cfg_attr(feature = "checked-kernels", ignore = "checks where the arena puts rows; checked-kernels has no arena")]
    #[cfg_attr(miri, ignore = "builds and solves turn trees: hours under Miri (a_small_river_tree_is_one_arena runs the same build there)")]
    fn a_built_tree_is_one_arena_in_depth_first_order() {
        use crate::solver::BuildOptions;
        for (compressed, isomorphic) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut g = turn_game(BuildOptions { compressed, isomorphic });
            assert_one_arena(&g, true);
            assert_meta_one_chunk(&g);
            for _ in 0..3 {
                g.iterate();
            }
            // Expanded, compressed or decompressed: fresh arenas in the same order.
            g.expand_isomorphic();
            assert_one_arena(&g, true);
            assert_meta_one_chunk(&g);
            g.set_compression(!compressed);
            assert_one_arena(&g, true);
            g.set_compression(compressed);
            assert_one_arena(&g, true);
        }
        let opts = BuildOptions { compressed: false, isomorphic: false };
        let g = crate::tree::build_without_sums(|| turn_game(opts));
        assert_one_arena(&g, false);
    }

    #[test]
    #[cfg_attr(feature = "checked-kernels", ignore = "checks where the arena puts rows; checked-kernels has no arena")]
    #[cfg_attr(miri, ignore = "builds and solves turn trees: hours under Miri (a_small_river_tree_is_one_arena runs the same build there)")]
    fn a_loaded_game_keeps_its_arena_and_bits() {
        use crate::solver::BuildOptions;
        let opts = BuildOptions { compressed: false, isomorphic: true };
        let mut g = turn_game(opts);
        for _ in 0..20 {
            g.iterate();
        }
        let mut file = std::io::Cursor::new(Vec::new());
        crate::save::save(&g, "{}", &mut file, crate::save::Options::default()).unwrap();
        let mut fresh = turn_game(opts);
        file.set_position(0);
        crate::save::install(&mut fresh, &mut file).unwrap();
        assert_one_arena(&fresh, true);
        assert_eq!(fresh.exploitability().0.to_bits(), g.exploitability().0.to_bits());
    }
}

/// Kani proofs of the bump allocators (safety/unsafe_sites.toml; `cargo kani -p theta-postflop --harness NAME`,
/// results/unsafe_gate_2026-12-17, split 2026-12-22). Under Kani every block comes from the global allocator
/// (`mapped_from_os`), whose every byte Kani tracks: a row or a place outside its block, or two overlapping rows, fails
/// the proof, and so does a read of a place never written.
///
/// Split from two larger harnesses (2026-12-17) that ran out of memory or time: the row arena's spill block is
/// 2^20 entries, so `arena_rows_*` use `Arena::with_block_limit` (blocks of at most 4 entries: the same `row` code,
/// the further block of the limit's size) and only `arena_spill_block_holds_its_row` takes the real 2^20-entry spill;
/// the node arena's harnesses each place one kind of value after a 1-byte one (to misalign the next offset).
#[cfg(kani)]
mod proofs {
    use super::*;

    /// One row: any first-block capacity up to 4, block limit 1-4 and row length up to the limit (a row longer than
    /// the room left opens a further block): the row has its length, lies inside its block, and writing every entry
    /// and reading it back through `DerefMut` / `Deref` stays in bounds.
    #[kani::proof]
    #[kani::unwind(6)]
    fn arena_row_stays_in_its_block() {
        let (cap, limit, n): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        kani::assume(cap <= 4 && (1..=4).contains(&limit) && n <= limit);
        let mut a = Arena::<u16>::with_block_limit(cap, limit);
        let mut r = a.row(n);
        assert_eq!(r.len(), n);
        r.iter_mut().for_each(|x| *x = 7);
        assert!(r.iter().all(|&x| x == 7));
        if let Some((_, off)) = r.placement() {
            assert!(off + r.len() <= r.block_len());
        }
    }

    /// Two rows of one arena (capacity up to 4, block limit 1-4, lengths up to the limit; the second may spill into a
    /// further block): each inside its block, and writing one never changes the other (no overlap).
    #[kani::proof]
    #[kani::unwind(6)]
    // MiniSat: 23 s on CI against CaDiCaL's 94 and Kissat's 63 (results/kani_speed_2026-12-22).
    #[kani::solver(minisat)]
    fn arena_rows_do_not_overlap() {
        let (cap, limit, n0, n1): (usize, usize, usize, usize) = (kani::any(), kani::any(), kani::any(), kani::any());
        kani::assume(cap <= 4 && (1..=4).contains(&limit) && n0 <= limit && n1 <= limit);
        let mut a = Arena::<u16>::with_block_limit(cap, limit);
        let mut r0 = a.row(n0);
        r0.iter_mut().for_each(|x| *x = 1);
        let mut r1 = a.row(n1);
        r1.iter_mut().for_each(|x| *x = 2);
        assert!(r0.iter().all(|&x| x == 1), "a row was overwritten by another");
        assert!(r1.iter().all(|&x| x == 2));
        for r in [&r0, &r1] {
            if let Some((_, off)) = r.placement() {
                assert!(off + r.len() <= r.block_len());
            }
        }
    }

    /// The real spill: an arena of capacity 0-2 (`with_capacity`, no block limit) and a row of 1-3 entries that does
    /// not fit, so it gets a further block of `Arena::SPILL` (2^20) entries, the page-aligned layout: inside it, its
    /// entries written and read back.
    #[kani::proof]
    #[kani::unwind(6)]
    fn arena_spill_block_holds_its_row() {
        let (cap, n): (usize, usize) = (kani::any(), kani::any());
        kani::assume(cap <= 2 && n > cap && n <= 3);
        let mut a = Arena::<u16>::with_capacity(cap);
        let mut r = a.row(n);
        assert_eq!((r.len(), r.block_len()), (n, Arena::<u16>::SPILL));
        r.iter_mut().for_each(|x| *x = 7);
        assert!(r.iter().all(|&x| x == 7));
        if let Some((_, off)) = r.placement() {
            assert!(off + r.len() <= r.block_len());
        }
    }

    /// Single values: any chunk capacity up to 64 bytes (0: the first value opens a spill chunk; a small one may spill
    /// on the second or third), a `u8`, then a `u32` and a `u64` (alignments 4 and 8 after an odd offset): each place
    /// aligned for its type and inside its chunk, and the values read back.
    #[kani::proof]
    #[kani::unwind(6)]
    fn node_boxes_are_aligned_and_in_their_chunk() {
        let cap: usize = kani::any();
        kani::assume(cap <= 64);
        let mut a = NodeArena::with_capacity(cap);
        let v: u8 = kani::any();
        let x = a.boxed(v);
        let y = a.boxed(7u32);
        let z = a.boxed(9u64);
        if let Some((base, off)) = y.placement() {
            assert!((base + off) % 4 == 0 && off + 4 <= y.chunk_bytes().unwrap());
        }
        if let Some((base, off)) = z.placement() {
            assert!((base + off) % 8 == 0 && off + 8 <= z.chunk_bytes().unwrap());
        }
        assert!(*x == v && *y == 7 && *z == 9);
    }

    /// A list: any chunk capacity up to 64 bytes, a `u8`, then a list of `n` `u64`s: the list aligned for `u64` and
    /// inside its chunk, and its values read back. One harness per length 0-3 (split 2026-12-22 from one with a
    /// symbolic length: 84 s on CI, nearly all of it in the SAT solver; results/kani_speed_2026-12-22).
    fn node_seq(n: usize) {
        let cap: usize = kani::any();
        kani::assume(cap <= 64);
        let mut a = NodeArena::with_capacity(cap);
        let x = a.boxed(kani::any::<u8>());
        let s = a.seq((0..n).map(|i| i as u64 * 3));
        assert_eq!(s.len(), n);
        if let Some((base, off)) = s.placement() {
            assert!((base + off) % std::mem::align_of::<u64>() == 0);
            assert!(off + n * 8 <= s.chunk_bytes().unwrap());
        }
        assert!(s.iter().enumerate().all(|(i, &v)| v == i as u64 * 3));
        let _ = *x;
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn node_seq_is_aligned_and_in_its_chunk_0() {
        node_seq(0);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn node_seq_is_aligned_and_in_its_chunk_1() {
        node_seq(1);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn node_seq_is_aligned_and_in_its_chunk_2() {
        node_seq(2);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn node_seq_is_aligned_and_in_its_chunk_3() {
        node_seq(3);
    }
}
