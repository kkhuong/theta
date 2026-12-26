//! Decoded tables shared between processes (stream W33, results/memory2_2026-12-15).
//!
//! The preflop tables theta reads all the time (the three-way all-in table, 85 MB of doubles, and
//! FGS's range table, 92 MB) are decoded once into a cache file in theta's cache directory and
//! then memory-mapped read-only: every theta process running preflop solves at the same time
//! reads the same physical pages (the OS page cache) instead of decoding its own copy into its
//! heap, and a warm start maps the file instead of decompressing and summing.
//!
//! A cache file (`<cache dir>/tables/<name>.tmap`):
//!
//! ```text
//! magic "THETAMAP" | format u32 | byte-order tag u32 (0x01020304 as written) | value size u32 (8)
//! | 0 u32 | values u64 | key u64 | checksum u32 (CRC-32 of the values) | 0 u32 | name (UTF-8, up
//! to 64 bytes, zero padded) | zeros up to byte 4096 | values (f64, the writer's byte order)
//! ```
//!
//! The values start at byte 4096, so they are aligned for `f64` in a mapping (page aligned) on
//! every platform. The file is in the machine's own byte order: a file written on a machine of the
//! other order fails the tag check and is rebuilt. The key identifies what the values were made
//! from (the source file or the data built into the program, the HRC / theta numbers, the
//! derivation's version); a file whose magic, format, tag, size, key or checksum does not match is
//! stale or corrupt and is rebuilt. Rebuilding writes a temporary file beside it and renames it
//! over the old one, so a reader never sees a half-written file and processes that still map the
//! old one keep it (Unix; on Windows a mapped file cannot be replaced, and the new numbers are
//! then used from the heap until the old mappings are gone).
//!
//! Where: `THETA_TABLE_CACHE_DIR`, else `tables/` in theta's cache directory ([`cache_dir`]).
//! `THETA_TABLE_CACHE=off` (or no cache directory, or any failure to write or map the file) keeps
//! the decoded values in the process's heap, as before. Nothing else changes: the values are the
//! same bits either way (`mapped_tables_are_bit_identical`).
//!
//! Portable: `memmap2` maps with `mmap` on Unix (Linux, macOS, the BSDs) and the file-mapping API
//! (`CreateFileMappingW` / `MapViewOfFile`) on Windows; x86_64 and aarch64 alike. The `unsafe`
//! here is the mapping (another process truncating the file while it is mapped would fault: the
//! cache never writes a file in place) and the view of the values as `f64`s (checked aligned and sized
//! at load), each site with its `SAFETY` note and its entry in safety/unsafe_sites.toml (the unsafe gate).
//! The `checked-kernels` feature reads the file into the heap instead ([`read_heap`]: safe reads, the same
//! checks, the same bits; `mapped_and_heap_reads_agree`).
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::path::{Path, PathBuf};

/// Byte offset of the values in a cache file.
const HEADER: usize = 4096;
const MAGIC: &[u8; 8] = b"THETAMAP";
/// Layout of the file; a change makes older files stale.
const FORMAT: u32 = 1;
const ORDER_TAG: u32 = 0x0102_0304;

/// A table of doubles, mapped from a cache file or in the heap. Derefs to `[f64]` (a pointer and
/// a length: no branch on where the values are, for the solvers' inner loops).
pub struct Doubles {
    ptr: std::ptr::NonNull<f64>,
    len: usize,
    /// Owns the values; never changed while `ptr` points into it.
    inner: Inner,
}

// SAFETY: `ptr` only reads the values `inner` owns (a vector or a read-only mapping, both Send), never written
// through and never freed before `inner`; moving the owner to another thread moves the values with it.
unsafe impl Send for Doubles {}
// SAFETY: shared access only reads (`Deref` to `[f64]`); nothing writes the values after construction.
unsafe impl Sync for Doubles {}

enum Inner {
    Heap(Vec<f64>),
    /// The mapping the values are in (kept for as long as they are used).
    Mapped { _map: memmap2::Mmap, len: usize },
}

impl Doubles {
    /// Values in the process's heap.
    pub fn heap(v: Vec<f64>) -> Doubles {
        let ptr = std::ptr::NonNull::new(v.as_ptr() as *mut f64).expect("vector pointer");
        Doubles { ptr, len: v.len(), inner: Inner::Heap(v) }
    }

    fn mapped(map: memmap2::Mmap, len: usize) -> Doubles {
        // `open` checked the size and the alignment of the values.
        let ptr = std::ptr::NonNull::new(map[HEADER..].as_ptr() as *mut f64).expect("mapping pointer");
        Doubles { ptr, len, inner: Inner::Mapped { _map: map, len } }
    }

    /// The values' vector when they are in the heap (`None` when mapped).
    pub fn into_heap(self) -> Option<Vec<f64>> {
        match self.inner {
            Inner::Heap(v) => Some(v),
            Inner::Mapped { .. } => None,
        }
    }

    /// Whether the values are mapped from a cache file (shared with other processes).
    pub fn is_mapped(&self) -> bool {
        matches!(self.inner, Inner::Mapped { .. })
    }

    /// Bytes of the process's heap the values take (0 when mapped).
    pub fn heap_bytes(&self) -> usize {
        match &self.inner {
            Inner::Heap(v) => v.capacity() * std::mem::size_of::<f64>(),
            Inner::Mapped { .. } => 0,
        }
    }

    /// Bytes of the values mapped from the cache file (0 in the heap).
    pub fn mapped_bytes(&self) -> usize {
        match &self.inner {
            Inner::Heap(_) => 0,
            Inner::Mapped { len, .. } => len * std::mem::size_of::<f64>(),
        }
    }
}

impl std::ops::Deref for Doubles {
    type Target = [f64];
    #[inline]
    fn deref(&self) -> &[f64] {
        // SAFETY: `ptr` points at `len` values owned by `inner` (a vector never changed after it was
        // made, or a read-only mapping checked at load to hold HEADER + 8 * len bytes with the values 8-aligned;
        // any bit pattern is an f64), which lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl std::fmt::Debug for Doubles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Doubles({} values, {})", self.len(), if self.is_mapped() { "mapped" } else { "heap" })
    }
}

/// theta's cache directory (moved to theta-runtime, which owns it; re-exported for the old path).
pub use theta_runtime::cache::cache_dir;

/// The directory of the table cache, `None` when it is off (`THETA_TABLE_CACHE=off`, `0`,
/// `false`, `no`) or there is no cache directory.
pub fn tables_dir() -> Option<PathBuf> {
    let off = std::env::var("THETA_TABLE_CACHE").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false" | "no"));
    if off {
        return None;
    }
    if let Some(d) = std::env::var_os("THETA_TABLE_CACHE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    cache_dir().map(|d| d.join("tables"))
}

/// A 64-bit key of `parts` (FNV-1a over each part and its length): stable across runs, builds
/// and platforms.
pub fn key(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for p in parts {
        eat(&(p.len() as u64).to_le_bytes());
        eat(p);
    }
    h
}

/// The table `name` (a file name without extension, e.g. `3wh-theta`): mapped from the cache file
/// when it holds `len` values made from `key`, else `build()` and the result written to the cache
/// for the next process (then mapped, so this process shares it too). Any failure of the cache
/// keeps the built values in the heap. [`tables_dir`] says where.
pub fn cached(name: &str, key: u64, len: usize, build: impl FnOnce() -> Result<Vec<f64>, String>) -> Result<Doubles, String> {
    cached_in(tables_dir().as_deref(), name, key, len, build)
}

/// [`cached`] in `dir` (`None`: no cache, the heap).
pub fn cached_in(dir: Option<&Path>, name: &str, key: u64, len: usize, build: impl FnOnce() -> Result<Vec<f64>, String>) -> Result<Doubles, String> {
    let Some(dir) = dir else {
        return build().map(Doubles::heap);
    };
    let path = dir.join(format!("{name}.tmap"));
    if let Ok(d) = open(&path, key, len, true) {
        return Ok(d);
    }
    let values = build()?;
    if values.len() != len {
        return Ok(Doubles::heap(values));
    }
    if write(dir, &path, name, key, &values).is_ok() {
        // Just written from `values`: the checksum is ours, skip reading it back.
        if let Ok(d) = open(&path, key, len, false) {
            return Ok(d);
        }
    }
    Ok(Doubles::heap(values))
}

/// The header of a cache file.
fn header(name: &str, key: u64, values: &[f64]) -> Vec<u8> {
    let mut h = vec![0u8; HEADER];
    h[..8].copy_from_slice(MAGIC);
    h[8..12].copy_from_slice(&FORMAT.to_ne_bytes());
    h[12..16].copy_from_slice(&ORDER_TAG.to_ne_bytes());
    h[16..20].copy_from_slice(&(std::mem::size_of::<f64>() as u32).to_ne_bytes());
    h[24..32].copy_from_slice(&(values.len() as u64).to_ne_bytes());
    h[32..40].copy_from_slice(&key.to_ne_bytes());
    h[40..44].copy_from_slice(&checksum(values).to_ne_bytes());
    let n = name.len().min(64);
    h[48..48 + n].copy_from_slice(&name.as_bytes()[..n]);
    h
}

/// The values' bytes in this machine's order, `CHUNK` values at a time (safe code: the unsafe gate's burn-down
/// replaced a byte view of the slice; this runs only when a cache file is written).
fn byte_chunks(v: &[f64], mut each: impl FnMut(&[u8])) {
    const CHUNK: usize = 8192;
    let mut buf = Vec::with_capacity(8 * CHUNK.min(v.len()));
    for part in v.chunks(CHUNK) {
        buf.clear();
        for x in part {
            buf.extend_from_slice(&x.to_ne_bytes());
        }
        each(&buf);
    }
}

/// CRC-32 of the values' bytes (the header's checksum).
fn checksum(v: &[f64]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    byte_chunks(v, |b| h.update(b));
    h.finalize()
}

/// Map `path` if it is a valid cache file of `len` values made from `key` (`verify`: and its
/// checksum matches).
fn open(path: &Path, key: u64, len: usize, verify: bool) -> Result<Doubles, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let want = HEADER + len * std::mem::size_of::<f64>();
    if file.metadata().map_err(|e| e.to_string())?.len() != want as u64 {
        return Err("size".into());
    }
    #[cfg(feature = "checked-kernels")]
    {
        drop(file);
        read_heap(path, key, len, verify)
    }
    #[cfg(not(feature = "checked-kernels"))]
    {
        // SAFETY: read-only, private to the cache: the file is only ever replaced (renamed over), never written
        // in place or truncated, so the mapped bytes do not change while mapped; everything below checks the
        // mapping's size, header, alignment and (when asked) checksum before a value is read.
        let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| e.to_string())?;
        check(&map, key, len, verify, true)?;
        Ok(Doubles::mapped(map, len))
    }
}

/// The checks at load (the mapped file's validation): size, magic, format, byte order, value size, length, key,
/// the values' alignment in memory (`aligned`: the mapping is read in place as `f64`s), and the checksum when
/// `verify`.
fn check(map: &[u8], key: u64, len: usize, verify: bool, aligned: bool) -> Result<(), String> {
    let want = HEADER + len * std::mem::size_of::<f64>();
    if map.len() != want {
        return Err("size".into());
    }
    let word = |at: usize| u32::from_ne_bytes(map[at..at + 4].try_into().unwrap());
    let qword = |at: usize| u64::from_ne_bytes(map[at..at + 8].try_into().unwrap());
    if &map[..8] != MAGIC || word(8) != FORMAT || word(12) != ORDER_TAG || word(16) != 8 || qword(24) != len as u64 || qword(32) != key {
        return Err("stale".into());
    }
    if aligned && (map.as_ptr() as usize + HEADER) % std::mem::align_of::<f64>() != 0 {
        return Err("alignment".into());
    }
    if verify && crc32fast::hash(&map[HEADER..]) != word(40) {
        return Err("checksum".into());
    }
    Ok(())
}

/// The safe variant of the mapping (`checked-kernels`): the file read into the heap, the same checks, the same
/// values.
#[cfg_attr(not(feature = "checked-kernels"), allow(dead_code))]
fn read_heap(path: &Path, key: u64, len: usize, verify: bool) -> Result<Doubles, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    // The values are decoded (copied), so their place in memory needs no alignment.
    check(&bytes, key, len, verify, false)?;
    let values = bytes[HEADER..].chunks_exact(8).map(|c| f64::from_ne_bytes(c.try_into().expect("8 bytes"))).collect();
    Ok(Doubles::heap(values))
}

/// Write the cache file: a temporary file beside it, renamed over it. Old temporary files (a
/// process that died while writing) are removed.
fn write(dir: &Path, path: &Path, name: &str, key: u64, values: &[f64]) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = dir.join(format!("{name}.tmap.{}.{stamp}.tmp", std::process::id()));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&header(name, key, values))?;
        let mut w = std::io::BufWriter::with_capacity(1 << 16, &mut f);
        let mut res = Ok(());
        byte_chunks(values, |b| {
            if res.is_ok() {
                res = w.write_all(b);
            }
        });
        res?;
        w.flush()?;
        drop(w);
        drop(f);
        theta_runtime::files::replace(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    // Temporary files of this table older than an hour are left over from a crash.
    if let Ok(entries) = std::fs::read_dir(dir) {
        let prefix = format!("{name}.tmap.");
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 3600);
            if n.starts_with(&prefix) && n.ends_with(".tmp") && old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> (theta_runtime::tempdir::TempDir, PathBuf) {
        let td = theta_runtime::tempdir::TempDir::new(&format!("tmap-{tag}"));
        let d = td.join("cache");
        (td, d)
    }

    fn values(n: usize) -> Vec<f64> {
        (0..n).map(|i| (i as f64).sqrt() / 7.0 + if i % 5 == 0 { -0.0 } else { 1e-300 }).collect()
    }

    fn bits(v: &[f64]) -> Vec<u64> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    #[test]
    #[cfg_attr(miri, ignore = "maps a file (memmap2) and writes the cache directory, which Miri cannot run")]
    fn built_once_then_mapped_with_the_same_bits() {
        let (_td, d) = dir("once");
        let want = values(10_000);
        let mut builds = 0;
        let a = cached_in(Some(&d), "t", 7, want.len(), || {
            builds += 1;
            Ok(want.clone())
        })
        .unwrap();
        let mapped = !cfg!(feature = "checked-kernels");
        assert_eq!(a.is_mapped(), mapped);
        assert!(!mapped || (a.heap_bytes() == 0 && a.mapped_bytes() == 80_000));
        let b = cached_in(Some(&d), "t", 7, want.len(), || {
            builds += 1;
            Ok(vec![])
        })
        .unwrap();
        assert_eq!(builds, 1, "the second load maps the file");
        assert_eq!(b.is_mapped(), mapped);
        assert_eq!(bits(&a), bits(&want));
        assert_eq!(bits(&b), bits(&want));
        assert_eq!(b.as_ptr() as usize % 8, 0);
        // No cache directory: the heap, same numbers.
        let c = cached_in(None, "t", 7, want.len(), || Ok(want.clone())).unwrap();
        assert!(!c.is_mapped() && c.heap_bytes() >= 80_000);
        assert_eq!(bits(&c), bits(&want));
    }

    #[test]
    #[cfg_attr(miri, ignore = "maps a file (memmap2) and writes the cache directory, which Miri cannot run")]
    fn stale_or_corrupt_files_are_rebuilt() {
        let (_td, d) = dir("stale");
        let want = values(3000);
        let path = d.join("t.tmap");
        cached_in(Some(&d), "t", 1, want.len(), || Ok(want.clone())).unwrap();
        let rebuilt = |key: u64, len: usize| {
            let mut built = false;
            let v = cached_in(Some(&d), "t", key, len, || {
                built = true;
                Ok(values(len))
            })
            .unwrap();
            assert_eq!(bits(&v), bits(&values(len)));
            built
        };
        assert!(!rebuilt(1, 3000));
        // Another key (source or mode changed): rebuilt, and the new file is used after.
        assert!(rebuilt(2, 3000));
        assert!(!rebuilt(2, 3000));
        // Another length.
        assert!(rebuilt(2, 2000));
        // A flipped bit in the values: the checksum.
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[HEADER + 77] ^= 4;
        std::fs::write(&path, &bytes).unwrap();
        assert!(rebuilt(2, 2000));
        // Truncated.
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 8]).unwrap();
        assert!(rebuilt(2, 2000));
        // Another format or the other byte order.
        for at in [8, 12] {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[at] ^= 0x40;
            std::fs::write(&path, &bytes).unwrap();
            assert!(rebuilt(2, 2000));
        }
        // Garbage.
        std::fs::write(&path, b"not a table").unwrap();
        assert!(rebuilt(2, 2000));
        assert!(!rebuilt(2, 2000));
        // No temporary file is left behind.
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }

    #[test]
    #[cfg_attr(miri, ignore = "writes to the file system, which Miri cannot run")]
    fn a_cache_that_cannot_be_written_falls_back_to_the_heap() {
        // A file where the directory should be.
        let (_td, d) = dir("blocked");
        std::fs::write(&d, b"x").unwrap();
        let want = values(100);
        let v = cached_in(Some(&d), "t", 1, want.len(), || Ok(want.clone())).unwrap();
        assert!(!v.is_mapped());
        assert_eq!(bits(&v), bits(&want));
        // A build error is the caller's error.
        assert!(cached_in(Some(&d), "t", 1, 5, || Err("no data".into())).is_err());
    }

    /// The heap side under Miri: the `f64` view of the values and the bytes the checksum and the
    /// file writer read (`byte_chunks`), and `Doubles` shared between threads.
    #[test]
    fn heap_values_and_their_byte_view() {
        let want = values(257);
        let v = cached_in(None, "t", 3, want.len(), || Ok(want.clone())).unwrap();
        assert!(!v.is_mapped());
        assert_eq!(bits(&v), bits(&want));
        let mut bytes = Vec::new();
        byte_chunks(&v, |b| bytes.extend_from_slice(b));
        assert_eq!(bytes.len(), 8 * want.len());
        assert_eq!(checksum(&v), crc32fast::hash(&bytes));
        assert_eq!(f64::from_ne_bytes(bytes[8 * 13..8 * 14].try_into().unwrap()).to_bits(), want[13].to_bits());
        let v = std::sync::Arc::new(v);
        let w = std::sync::Arc::clone(&v);
        let sum = std::thread::spawn(move || w.iter().map(|x| x.to_bits() as u128).sum::<u128>()).join().unwrap();
        assert_eq!(sum, want.iter().map(|x| x.to_bits() as u128).sum::<u128>());
    }

    /// The unsafe gate's differential test of the mapping (safety/unsafe_sites.toml): random tables written to the
    /// cache and loaded both ways, mapped (`open`, the fast path) and read into the heap (`read_heap`, the safe
    /// variant the `checked-kernels` feature uses), bit for bit; and both reject the same corrupt files.
    #[test]
    #[cfg_attr(miri, ignore = "maps a file (memmap2) and writes the cache directory, which Miri cannot run")]
    fn mapped_and_heap_reads_agree() {
        let (_td, d) = dir("agree");
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for (round, len) in [1usize, 7, 1000, 8193, 20_000].into_iter().enumerate() {
            let want: Vec<f64> = (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    // Any bit pattern: NaNs, infinities, subnormals, negative zero.
                    f64::from_bits(seed)
                })
                .collect();
            let name = format!("t{round}");
            let path = d.join(format!("{name}.tmap"));
            std::fs::create_dir_all(&d).unwrap();
            write(&d, &path, &name, 5, &want).unwrap();
            let heap = read_heap(&path, 5, len, true).unwrap();
            assert!(!heap.is_mapped());
            assert_eq!(bits(&heap), bits(&want));
            let fast = open(&path, 5, len, true).unwrap();
            assert_eq!(fast.is_mapped(), !cfg!(feature = "checked-kernels"));
            assert_eq!(bits(&fast), bits(&want));
            // A wrong key, a wrong length and a flipped value bit are rejected by both.
            assert!(read_heap(&path, 6, len, true).is_err() && open(&path, 6, len, true).is_err());
            assert!(read_heap(&path, 5, len + 1, true).is_err() && open(&path, 5, len + 1, true).is_err());
            // Unmapped first: Windows cannot write a file while a view of it is mapped (error 1224).
            drop(fast);
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[HEADER + 8 * (seed as usize % len)] ^= 1;
            std::fs::write(&path, &bytes).unwrap();
            assert!(read_heap(&path, 5, len, true).is_err() && open(&path, 5, len, true).is_err());
        }
    }

    #[test]
    fn keys_are_stable() {
        assert_eq!(key(&[]), 0xcbf2_9ce4_8422_2325);
        assert_ne!(key(&[b"ab", b"c"]), key(&[b"a", b"bc"]));
        assert_eq!(key(&[b"3wh", b"hrc"]), key(&[b"3wh", b"hrc"]));
    }
}
