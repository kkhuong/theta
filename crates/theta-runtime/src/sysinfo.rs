//! What the machine offers: memory (total and available now) and cores, on every platform theta
//! builds for, without dependencies (each OS through its own system call or file).
//!
//! | OS | total | available | cores |
//! |---|---|---|---|
//! | Linux | `/proc/meminfo` `MemTotal` | `MemAvailable`, capped by the cgroup limit (v2 `memory.max` - `memory.current`, v1 `memory.limit_in_bytes` - `memory.usage_in_bytes`): a container sees its own limit | `available_parallelism` (affinity and cgroup CPU quota) |
//! | macOS | `sysctl hw.memsize` | `host_statistics64`: free + file-backed (`external`) + purgeable pages, what Activity Monitor calls available without swapping | performance cores: `hw.perflevel0.logicalcpu` |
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

/// CPU time of this process (user + system), seconds; 0 where unavailable (`getrusage` on Unix).
/// Was theta-multiway's `json::cpu_seconds` (refactor phase 2).
pub fn process_cpu_seconds() -> f64 {
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Timeval {
            sec: i64,
            // suseconds_t: 32-bit on macOS (padded to 8 bytes), 64-bit on Linux.
            #[cfg(target_os = "macos")]
            usec: i32,
            #[cfg(target_os = "macos")]
            _pad: i32,
            #[cfg(not(target_os = "macos"))]
            usec: i64,
        }
        #[repr(C)]
        struct Rusage {
            utime: Timeval,
            stime: Timeval,
            rest: [i64; 14],
        }
        extern "C" {
            fn getrusage(who: i32, usage: *mut Rusage) -> i32;
        }
        let mut r: Rusage = unsafe { std::mem::zeroed() };
        if unsafe { getrusage(0, &mut r) } == 0 {
            return r.utime.sec as f64 + r.utime.usec as f64 * 1e-6 + r.stime.sec as f64 + r.stime.usec as f64 * 1e-6;
        }
        0.0
    }
    #[cfg(not(unix))]
    {
        0.0
    }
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

#[cfg(target_os = "linux")]
mod os {
    use std::fs::read_to_string;

    pub fn total() -> Option<u64> {
        super::parse_meminfo(&read_to_string("/proc/meminfo").ok()?).0
    }

    pub fn available() -> Option<u64> {
        super::parse_meminfo(&read_to_string("/proc/meminfo").ok()?).1
    }

    /// (limit, in use) of this process's memory cgroup, when it has a limit.
    pub fn cgroup() -> Option<(u64, u64)> {
        let groups = read_to_string("/proc/self/cgroup").ok()?;
        for line in groups.lines() {
            let mut parts = line.splitn(3, ':');
            let (_, controllers, path) = (parts.next()?, parts.next()?, parts.next()?);
            let path = path.trim_start_matches('/');
            if controllers.is_empty() {
                // cgroup v2.
                let dir = std::path::Path::new("/sys/fs/cgroup").join(path);
                let limit = super::parse_cgroup_limit(&read_to_string(dir.join("memory.max")).ok()?)?;
                let used = read_to_string(dir.join("memory.current")).ok()?.trim().parse().ok()?;
                return Some((limit, used));
            }
            if controllers.split(',').any(|c| c == "memory") {
                // cgroup v1; inside a container the path is usually "/" and the files are at the root.
                for dir in [format!("/sys/fs/cgroup/memory/{path}"), "/sys/fs/cgroup/memory".to_string()] {
                    let dir = std::path::Path::new(&dir);
                    if let Ok(text) = read_to_string(dir.join("memory.limit_in_bytes")) {
                        let limit = super::parse_cgroup_limit(&text)?;
                        let used = read_to_string(dir.join("memory.usage_in_bytes")).ok()?.trim().parse().ok()?;
                        return Some((limit, used));
                    }
                }
            }
        }
        None
    }
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
mod os {
    use std::ffi::{c_char, c_int, c_void, CString};

    extern "C" {
        fn sysctlbyname(name: *const c_char, oldp: *mut c_void, oldlenp: *mut usize, newp: *mut c_void, newlen: usize) -> c_int;
    }

    /// An integer sysctl of 4 or 8 bytes.
    pub fn sysctl_u64(name: &str) -> Option<u64> {
        let name = CString::new(name).ok()?;
        let mut buf = [0u8; 8];
        let mut len = buf.len();
        let rc = unsafe { sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
        match (rc, len) {
            (0, 8) => Some(u64::from_ne_bytes(buf)),
            (0, 4) => Some(u32::from_ne_bytes(buf[..4].try_into().unwrap()) as u64),
            _ => None,
        }
    }

    /// A string sysctl.
    #[cfg(target_os = "macos")]
    pub fn sysctl_string(name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        let mut len = 0usize;
        let rc = unsafe { sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) };
        if rc != 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u8; len];
        let rc = unsafe { sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
        if rc != 0 {
            return None;
        }
        buf.truncate(len);
        let text = String::from_utf8_lossy(&buf).trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    #[cfg(target_os = "macos")]
    pub fn total() -> Option<u64> {
        sysctl_u64("hw.memsize")
    }

    #[cfg(target_os = "freebsd")]
    pub fn total() -> Option<u64> {
        sysctl_u64("hw.physmem")
    }

    #[cfg(target_os = "macos")]
    pub fn available() -> Option<u64> {
        // `vm_statistics64` as 32-bit words (HOST_VM_INFO64_COUNT = 38): free_count at word 0
        // (includes speculative pages), purgeable_count at byte 88, external_page_count (file-backed
        // pages the kernel drops when memory is needed) at byte 136.
        extern "C" {
            fn mach_host_self() -> u32;
            fn host_statistics64(host: u32, flavor: c_int, info: *mut c_int, count: *mut u32) -> c_int;
        }
        const HOST_VM_INFO64: c_int = 4;
        let mut words = [0u32; 38];
        let mut count = words.len() as u32;
        let rc = unsafe { host_statistics64(mach_host_self(), HOST_VM_INFO64, words.as_mut_ptr().cast(), &mut count) };
        if rc != 0 || count < 36 {
            return None;
        }
        let page = sysctl_u64("hw.pagesize")?;
        let (free, purgeable, external) = (words[0] as u64, words[88 / 4] as u64, words[136 / 4] as u64);
        Some((free + purgeable + external) * page)
    }

    #[cfg(target_os = "freebsd")]
    pub fn available() -> Option<u64> {
        let page = sysctl_u64("hw.pagesize")?;
        let pages = ["vm.stats.vm.v_free_count", "vm.stats.vm.v_inactive_count", "vm.stats.vm.v_cache_count"]
            .iter()
            .filter_map(|n| sysctl_u64(n))
            .sum::<u64>();
        Some(pages * page)
    }
}

#[cfg(windows)]
mod os {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
    }

    fn status() -> Option<MemoryStatusEx> {
        let mut s = MemoryStatusEx {
            length: std::mem::size_of::<MemoryStatusEx>() as u32,
            memory_load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page_file: 0,
            avail_page_file: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_extended_virtual: 0,
        };
        (unsafe { GlobalMemoryStatusEx(&mut s) } != 0).then_some(s)
    }

    pub fn total() -> Option<u64> {
        status().map(|s| s.total_phys)
    }

    pub fn available() -> Option<u64> {
        status().map(|s| s.avail_phys)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", windows)))]
mod os {
    pub fn total() -> Option<u64> {
        None
    }

    pub fn available() -> Option<u64> {
        None
    }
}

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
