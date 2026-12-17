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
//! cache never writes a file in place) and the view of the mapped bytes as `f64`s (checked aligned).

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

// Read-only values owned by `inner` (a vector or a read-only mapping).
unsafe impl Send for Doubles {}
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
        let ptr = std::ptr::NonNull::new(unsafe { map.as_ptr().add(HEADER) } as *mut f64).expect("mapping pointer");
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
        // `ptr` points at `len` values owned by `inner` (a vector never changed after it was
        // made, or a read-only mapping checked to hold them, aligned), which lives as long as
        // `self`.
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
    h[40..44].copy_from_slice(&crc32fast::hash(as_bytes(values)).to_ne_bytes());
    let n = name.len().min(64);
    h[48..48 + n].copy_from_slice(&name.as_bytes()[..n]);
    h
}

/// The values' bytes in this machine's order.
fn as_bytes(v: &[f64]) -> &[u8] {
    // f64 has no padding and every byte pattern is a valid u8.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// Map `path` if it is a valid cache file of `len` values made from `key` (`verify`: and its
/// checksum matches).
fn open(path: &Path, key: u64, len: usize, verify: bool) -> Result<Doubles, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let want = HEADER + len * std::mem::size_of::<f64>();
    if file.metadata().map_err(|e| e.to_string())?.len() != want as u64 {
        return Err("size".into());
    }
    // Read-only, private to the cache: the file is only ever replaced (renamed over), never
    // written in place.
    let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| e.to_string())?;
    if map.len() != want {
        return Err("size".into());
    }
    let word = |at: usize| u32::from_ne_bytes(map[at..at + 4].try_into().unwrap());
    let qword = |at: usize| u64::from_ne_bytes(map[at..at + 8].try_into().unwrap());
    if &map[..8] != MAGIC || word(8) != FORMAT || word(12) != ORDER_TAG || word(16) != 8 || qword(24) != len as u64 || qword(32) != key {
        return Err("stale".into());
    }
    if (map.as_ptr() as usize + HEADER) % std::mem::align_of::<f64>() != 0 {
        return Err("alignment".into());
    }
    if verify && crc32fast::hash(&map[HEADER..]) != word(40) {
        return Err("checksum".into());
    }
    Ok(Doubles::mapped(map, len))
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
        f.write_all(as_bytes(values))?;
        drop(f);
        std::fs::rename(&tmp, path)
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

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("theta-tmap-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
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
        let d = dir("once");
        let want = values(10_000);
        let mut builds = 0;
        let a = cached_in(Some(&d), "t", 7, want.len(), || {
            builds += 1;
            Ok(want.clone())
        })
        .unwrap();
        assert!(a.is_mapped() && a.heap_bytes() == 0 && a.mapped_bytes() == 80_000);
        let b = cached_in(Some(&d), "t", 7, want.len(), || {
            builds += 1;
            Ok(vec![])
        })
        .unwrap();
        assert_eq!(builds, 1, "the second load maps the file");
        assert!(b.is_mapped());
        assert_eq!(bits(&a), bits(&want));
        assert_eq!(bits(&b), bits(&want));
        assert_eq!(b.as_ptr() as usize % 8, 0);
        // No cache directory: the heap, same numbers.
        let c = cached_in(None, "t", 7, want.len(), || Ok(want.clone())).unwrap();
        assert!(!c.is_mapped() && c.heap_bytes() >= 80_000);
        assert_eq!(bits(&c), bits(&want));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg_attr(miri, ignore = "maps a file (memmap2) and writes the cache directory, which Miri cannot run")]
    fn stale_or_corrupt_files_are_rebuilt() {
        let d = dir("stale");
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
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg_attr(miri, ignore = "writes to the file system, which Miri cannot run")]
    fn a_cache_that_cannot_be_written_falls_back_to_the_heap() {
        // A file where the directory should be.
        let d = dir("blocked");
        std::fs::write(&d, b"x").unwrap();
        let want = values(100);
        let v = cached_in(Some(&d), "t", 1, want.len(), || Ok(want.clone())).unwrap();
        assert!(!v.is_mapped());
        assert_eq!(bits(&v), bits(&want));
        // A build error is the caller's error.
        assert!(cached_in(Some(&d), "t", 1, 5, || Err("no data".into())).is_err());
        let _ = std::fs::remove_file(&d);
    }

    /// The heap side under Miri: the `f64` view of the values and the byte view the checksum and the
    /// file writer read (`as_bytes`), and `Doubles` shared between threads.
    #[test]
    fn heap_values_and_their_byte_view() {
        let want = values(257);
        let v = cached_in(None, "t", 3, want.len(), || Ok(want.clone())).unwrap();
        assert!(!v.is_mapped());
        assert_eq!(bits(&v), bits(&want));
        let bytes = as_bytes(&v);
        assert_eq!(bytes.len(), 8 * want.len());
        assert_eq!(f64::from_ne_bytes(bytes[8 * 13..8 * 14].try_into().unwrap()).to_bits(), want[13].to_bits());
        let v = std::sync::Arc::new(v);
        let w = std::sync::Arc::clone(&v);
        let sum = std::thread::spawn(move || w.iter().map(|x| x.to_bits() as u128).sum::<u128>()).join().unwrap();
        assert_eq!(sum, want.iter().map(|x| x.to_bits() as u128).sum::<u128>());
    }

    #[test]
    fn keys_are_stable() {
        assert_eq!(key(&[]), 0xcbf2_9ce4_8422_2325);
        assert_ne!(key(&[b"ab", b"c"]), key(&[b"a", b"bc"]));
        assert_eq!(key(&[b"3wh", b"hrc"]), key(&[b"3wh", b"hrc"]));
    }
}
