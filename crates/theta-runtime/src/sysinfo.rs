//! What the machine offers: memory (total and available now) and cores, on every platform theta
//! builds for, without dependencies (each OS through its own system call or file; the calls are in
//! [`crate::os`]).
//!
//! | OS | total | available | cores |
//! |---|---|---|---|
//! | Linux | `/proc/meminfo` `MemTotal` | `MemAvailable`, capped by the cgroup limit (v2 `memory.max` - `memory.current`, v1 `memory.limit_in_bytes` - `memory.usage_in_bytes`): a container sees its own limit | `available_parallelism` (affinity and cgroup CPU quota) |
//! | macOS | `sysctl hw.memsize` | what the kernel gives without compressing or swapping ([`mac_available`]): free pages (with speculative) + purgeable + the file-backed pages above the kernel's file-cache floor (`host_statistics64` `external_page_count` - `sysctl vm.vm_page_filecache_min`) | performance cores: `hw.perflevel0.logicalcpu` |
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

/// Page counts of macOS's `host_statistics64` (`HOST_VM_INFO64`) and the file-cache floor, for [`mac_available`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacPages {
    /// `free_count`: free pages, speculative (read-ahead) pages included.
    pub free: u64,
    /// `purgeable_count`: pages programs marked as droppable (caches).
    pub purgeable: u64,
    /// `external_page_count`: file-backed pages (file cache and mapped files), active or inactive.
    pub external: u64,
    /// `sysctl vm.vm_page_filecache_min`: the file-backed pages the kernel keeps (None: unknown).
    pub filecache_min: Option<u64>,
}

/// Pages macOS can give a new allocation without compressing or swapping (2026-12-18): free (with speculative) +
/// purgeable + the file-backed pages above `vm.vm_page_filecache_min`.
///
/// Why the floor: XNU's page-out daemon reclaims file-backed pages only while there are more than
/// `vm_page_filecache_min` of them; below it, it compresses anonymous memory (other programs' and the solver's own),
/// and a full compressor swaps. So file-backed pages count only above the floor; with the floor unknown, none count.
/// The formula before (free + purgeable + every file-backed page) counted the file cache the kernel keeps, and
/// theta-pio's (`kern.memorystatus_level`, "memory free percentage") counted inactive anonymous memory as well: on
/// 2026-12-18 at 10:06 they said 7.1 and 13.7 GB of this 18 GB Mac (VS Code and Claude Code open, 3.2 GB in swap),
/// while a solve that grew past about 7.5 GB made it compress and swap; this formula said 3.3 GB
/// (results/arena_storage_2026-12-18).
pub fn mac_available(p: MacPages) -> u64 {
    let file = p.filecache_min.map_or(0, |floor| p.external.saturating_sub(floor));
    p.free + p.purgeable + file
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

    /// macOS's available pages from the counts (the 2026-12-18 10:06 snapshot of results/arena_storage_2026-12-18:
    /// 16 KiB pages, file cache under the floor).
    #[test]
    fn mac_available_counts_file_pages_above_the_floor_only() {
        let at_1006 = MacPages { free: 179_525 + 10_510, purgeable: 9_290, external: 233_283, filecache_min: Some(292_171) };
        assert_eq!(mac_available(at_1006), 199_325);
        assert_eq!(mac_available(at_1006) * 16384 / 1_000_000, 3_265);
        let big_cache = MacPages { external: 400_000, ..at_1006 };
        assert_eq!(mac_available(big_cache), 199_325 + 400_000 - 292_171);
        assert_eq!(mac_available(MacPages { filecache_min: None, ..big_cache }), 199_325);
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
