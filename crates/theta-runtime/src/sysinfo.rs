//! What the machine offers: memory (total and available now) and cores, on every platform theta
//! builds for, without dependencies (each OS through its own system call or file; the calls are in
//! [`crate::os`]).
//!
//! | OS | total | available | cores |
//! |---|---|---|---|
//! | Linux | `/proc/meminfo` `MemTotal` | `MemAvailable`, capped by the cgroup limit (v2 `memory.max` - `memory.current`, v1 `memory.limit_in_bytes` - `memory.usage_in_bytes`): a container sees its own limit | `available_parallelism` (affinity and cgroup CPU quota) |
//! | macOS | `sysctl hw.memsize` | what the kernel gives without swapping ([`mac_available`]): free (with speculative) + purgeable + the file cache above `vm.vm_page_filecache_min` + the other inactive pages x (1 - 1/r) at the compressor's ratio r (at most 2), as far as the compressor stays under 40 % of the RAM in core (`host_statistics64`) | performance cores: `hw.perflevel0.logicalcpu` |
//! | FreeBSD | `sysctl hw.physmem` | `vm.stats.vm.v_free_count` + `v_inactive_count` + `v_cache_count` pages | |
//! | Windows | `GlobalMemoryStatusEx` `ullTotalPhys` | `ullAvailPhys` | |
//! | other | None | None | |
//!
//! Estimates before a solve (how much memory a tree may take, how many jobs fit) should use
//! [`available_memory`], not [`total_memory`]: other programs and the OS's file cache are already
//! in the total. Values are bytes.

/// Physical memory of the machine (or the container's limit on Linux, when lower), in bytes.
pub fn total_memory() -> Option<u64> {
    let total = os::total();
    #[cfg(target_os = "linux")]
    {
        if let (Some(t), Some((limit, _))) = (total, os::cgroup()) {
            return Some(t.min(limit));
        }
    }
    total
}

/// Memory that can be used now without swapping, in bytes.
pub fn available_memory() -> Option<u64> {
    let available = os::available();
    #[cfg(target_os = "linux")]
    {
        if let Some((limit, used)) = os::cgroup() {
            let room = limit.saturating_sub(used);
            return Some(available.map_or(room, |a| a.min(room)));
        }
    }
    available
}

/// Page counts of macOS's `host_statistics64` (`HOST_VM_INFO64`), the file-cache floor and the RAM, for
/// [`mac_available`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacPages {
    /// `free_count`: free pages, speculative (read-ahead) pages included.
    pub free: u64,
    /// `purgeable_count`: pages programs marked as droppable (caches).
    pub purgeable: u64,
    /// `inactive_count`: pages not used lately: file-backed ones the kernel drops, anonymous ones it compresses.
    pub inactive: u64,
    /// `external_page_count`: file-backed pages (file cache and mapped files), active or inactive.
    pub external: u64,
    /// `sysctl vm.vm_page_filecache_min`: the file-backed pages the kernel keeps (None: unknown).
    pub filecache_min: Option<u64>,
    /// `compressor_page_count`: pages the compressor occupies, and `total_uncompressed_pages_in_compressor`: the
    /// pages it holds (their ratio is how well memory compresses now).
    pub compressor_occupied: u64,
    pub compressor_stored: u64,
    /// Physical pages (`hw.memsize` / page size).
    pub total: u64,
}

/// The compressor's in-core share of the RAM above which taking more memory swaps: on this Mac the compressor
/// occupied 6 % of the RAM when a solver got about 7.5-8 GB without swap (2026-12-18 10:06) and 44 % when 256 MB
/// more already swapped (14:05, `results/arena_storage_2026-12-18/grow`).
pub const MAC_COMPRESSOR_SWAP_SHARE: f64 = 0.4;
/// The compression ratio counted at most: compressing a page of ratio r frees 1 - 1/r of it. The compressor's
/// overall ratio (6-7 on this Mac) includes long-idle pages that compress best; the pages it compressed to make room
/// for a growing allocation went at 1.3-1.5 (14:36 run), and at 2 a compressed idle page frees half of itself.
pub const MAC_MAX_RATIO: f64 = 2.0;

/// Pages macOS can give a new allocation without swapping (2026-12-18; Kevin: compressing other programs' idle
/// pages is fine, growing swap is not): free (with speculative) + purgeable + the file-backed pages above
/// `vm.vm_page_filecache_min` (dropped) + the other inactive pages x (1 - 1/r) (compressed at the compressor's ratio
/// r, at most `MAC_MAX_RATIO`), as many as the compressor has room for in core (up to `MAC_COMPRESSOR_SWAP_SHARE` of
/// the RAM; past it the kernel swaps compressed segments out).
///
/// Checked against this 18 GB Mac (results/arena_storage_2026-12-18): 10:06 (compressor at 6 % of the RAM) says
/// 5.8 GB, where a solve reached 7.5-8.2 GB before swap grew; 14:05 (compressor at 44 %, 22 GB compressed in 8.5 GB)
/// says 0.12 GB, where an incompressible allocation swapped after 256 MB; 14:15 (compressor at 12 %) says 3.6 GB,
/// where an allocation swapped after 1.8 GB while other slots' test suites grew too (the compressor took 6.5 GB in
/// that time); 14:36 (compressor at 9 %) says 5.4 GB, where an allocation swapped after 5.1 GB, the compressor then at
/// 43 % of the RAM. The figures before: free + purgeable + every file-backed page (7.1 GB at 10:06), theta-pio's
/// `kern.memorystatus_level` share of the RAM (13.7 GB), and, on the morning of 2026-12-18, free + purgeable + the
/// file cache above the floor (3.3 GB), of which the default memory limit took half.
pub fn mac_available(p: MacPages) -> u64 {
    let file = p.filecache_min.map_or(0, |floor| p.external.saturating_sub(floor));
    let strict = p.free + p.purgeable + file;
    let ratio = if p.compressor_occupied > 0 { (p.compressor_stored as f64 / p.compressor_occupied as f64).clamp(1.0, MAC_MAX_RATIO) } else { 2.0 };
    let headroom = (MAC_COMPRESSOR_SWAP_SHARE * p.total as f64 - p.compressor_occupied as f64).max(0.0);
    let compressible = (p.inactive.saturating_sub(file) as f64).min(headroom * ratio);
    strict + (compressible * (1.0 - 1.0 / ratio)) as u64
}

/// Hardware threads this process may use (`std::thread::available_parallelism`, 1 if unknown).
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Performance cores, where the processor has two kinds (Apple silicon: P cores, the rest are
/// efficiency cores). None where all cores are alike or the OS does not say.
pub fn performance_cores() -> Option<usize> {
    #[cfg(target_os = "macos")]
    {
        let p = os::sysctl_u64("hw.perflevel0.logicalcpu")? as usize;
        let all = os::sysctl_u64("hw.logicalcpu").map(|n| n as usize);
        // One level only (Intel Macs report perflevel0 = every core): no split.
        if all == Some(p) {
            None
        } else {
            Some(p)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The 1-minute load average of the machine (Unix; None elsewhere): about how many cores other work keeps busy
/// when this process is idle.
pub fn load_average() -> Option<f64> {
    crate::os::load_average()
}

/// CPU time of this process (user + system), seconds; 0 where unavailable (`getrusage` on Unix).
/// Was theta-multiway's `json::cpu_seconds` (refactor phase 2).
pub fn process_cpu_seconds() -> f64 {
    crate::os::process_cpu_seconds()
}

/// The processor's name (`machdep.cpu.brand_string` on macOS, `model name` of `/proc/cpuinfo` on
/// Linux, `PROCESSOR_IDENTIFIER` on Windows). None where the OS does not say.
pub fn cpu_model() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        os::sysctl_string("machdep.cpu.brand_string")
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/cpuinfo").ok()?;
        text.lines()
            .find_map(|l| l.strip_prefix("model name").or_else(|| l.strip_prefix("Model")))
            .and_then(|rest| rest.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
    }
    #[cfg(windows)]
    {
        std::env::var("PROCESSOR_IDENTIFIER").ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        None
    }
}

/// The GPU, where theta can use one (Apple silicon: the model and its core count from the I/O
/// registry, e.g. "Apple M3 Pro, 14 cores"). None elsewhere. Spawns `ioreg` (about 30 ms):
/// call it when tuning, not per solve.
pub fn gpu() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/sbin/ioreg").args(["-rc", "AGXAccelerator", "-d1"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let field = |key: &str| {
            text.lines().find_map(|l| {
                let (k, v) = l.split_once(" = ")?;
                (k.trim().trim_matches('"') == key).then(|| v.trim().trim_matches('"').to_string())
            })
        };
        let model = field("model")?;
        Some(match field("gpu-core-count") {
            Some(c) => format!("{model}, {c} cores"),
            None => model,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// `MemTotal` and `MemAvailable` of a `/proc/meminfo` text, in bytes.
pub fn parse_meminfo(text: &str) -> (Option<u64>, Option<u64>) {
    let field = |name: &str| {
        text.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
            Some(kb * 1024)
        })
    };
    (field("MemTotal"), field("MemAvailable"))
}

/// A cgroup memory limit file (`memory.max` or `memory.limit_in_bytes`): None for no limit
/// (`max`, or v1's huge "unlimited" value).
pub fn parse_cgroup_limit(text: &str) -> Option<u64> {
    let text = text.trim();
    if text == "max" {
        return None;
    }
    let limit: u64 = text.parse().ok()?;
    // cgroup v1 reports "no limit" as a page-rounded i64::MAX.
    (limit < (1u64 << 62)).then_some(limit)
}

use crate::os::platform as os;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo() {
        let text = "MemTotal:       16303428 kB\nMemFree:         1234 kB\nMemAvailable:    8151714 kB\n";
        assert_eq!(parse_meminfo(text), (Some(16303428 * 1024), Some(8151714 * 1024)));
        assert_eq!(parse_meminfo("MemFree: 1 kB\n"), (None, None));
    }

    #[test]
    fn cgroup_limits() {
        assert_eq!(parse_cgroup_limit("max\n"), None);
        assert_eq!(parse_cgroup_limit("4294967296\n"), Some(4 << 30));
        assert_eq!(parse_cgroup_limit("9223372036854771712\n"), None);
        assert_eq!(parse_cgroup_limit("junk"), None);
    }

    /// macOS's available pages from the counts: the states measured on 2026-12-18 (16 KiB pages,
    /// results/arena_storage_2026-12-18): 10:06, compressor small, a solver got 7.5-8.2 GB before swap; 14:05,
    /// compressor at 44 % of the RAM, 256 MB more swapped; 14:15, compressor at 12 %, 1.8 GB while other work grew;
    /// 14:36, compressor at 9 %, 5.1 GB.
    #[test]
    fn mac_available_matches_what_the_machine_gave() {
        let gb = |pages: u64| pages as f64 * 16384.0 / 1e9;
        let at_1006 = MacPages {
            free: 179_525 + 10_510,
            purgeable: 9_290,
            inactive: 311_504,
            external: 233_283,
            filecache_min: Some(292_171),
            compressor_occupied: 74_597,
            compressor_stored: 458_273,
            total: 1_179_648,
        };
        let a = gb(mac_available(at_1006));
        assert!((5.6..6.0).contains(&a), "{a}");
        let at_1405 = MacPages {
            free: 4_458 + 2_667,
            purgeable: 2,
            inactive: 184_938,
            external: 132_060,
            filecache_min: Some(139_471),
            compressor_occupied: 517_809,
            compressor_stored: 1_365_291,
            total: 1_179_648,
        };
        let b = gb(mac_available(at_1405));
        assert!(b < 0.256, "{b}");
        let at_1415 = MacPages {
            free: 31_162 + 1_470,
            purgeable: 557,
            inactive: 368_409,
            external: 143_168,
            filecache_min: Some(277_364),
            compressor_occupied: 136_461,
            compressor_stored: 927_441,
            total: 1_179_648,
        };
        let c = gb(mac_available(at_1415));
        assert!((3.4..3.8).contains(&c), "{c}");
        let at_1436 = MacPages {
            free: 156_904 + 11_471,
            purgeable: 5_259,
            inactive: 309_592,
            external: 122_972,
            filecache_min: Some(289_629),
            compressor_occupied: 108_303,
            compressor_stored: 830_292,
            total: 1_179_648,
        };
        let d = gb(mac_available(at_1436));
        assert!((5.2..5.6).contains(&d), "{d}: the run got 5.1 GB");
        // With the compressor full, what comes without compressing: free + purgeable + file cache above the floor.
        let big_cache = MacPages { external: 500_000, ..at_1405 };
        assert_eq!(mac_available(big_cache), 4_458 + 2_667 + 2 + 500_000 - 139_471);
        assert_eq!(mac_available(MacPages { filecache_min: None, ..at_1405 }), mac_available(at_1405));
    }

    #[test]
    fn this_machine() {
        assert!(cores() >= 1);
        let supported = cfg!(any(target_os = "linux", target_os = "macos", target_os = "freebsd", windows));
        let (total, available) = (total_memory(), available_memory());
        eprintln!("cores {}, performance cores {:?}, total {total:?}, available {available:?}", cores(), performance_cores());
        assert_eq!(total.is_some(), supported);
        assert_eq!(available.is_some(), supported);
        if let (Some(t), Some(a)) = (total, available) {
            assert!(t >= 64 << 20, "total {t}");
            assert!(a <= t, "available {a} > total {t}");
            assert!(a > 0);
        }
        if let Some(p) = performance_cores() {
            assert!(p >= 1 && p < cores().max(2));
        }
    }
}
