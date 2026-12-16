//! What the server process uses of its machine, for the GUI's memory monitor
//! (`GET /api/server`): HRC shows the heap of its Java process in the status bar and
//! compares the size of a hand with the memory it has before loading it.
//!
//! `{"version", "release", "pid", "cores", "memory": {"process", "total", "available"}, "live": {"count",
//! "bytes", "max_sessions", "idle_seconds"}}`; `release` is the program's version (`version.txt`
//! when it was built; README.md, "Updates"), the
//! memory figures are bytes, or null where this system does not tell them. Linux is
//! read from `/proc`, macOS is asked through `ps`, `sysctl` and `vm_stat`, FreeBSD through
//! `ps` and `sysctl`, and Windows through `GlobalMemoryStatusEx` and `K32GetProcessMemoryInfo`.

use serde_json::{json, Value};
use std::process::Command;

pub fn status() -> Value {
    let (total, available) = machine_memory();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "release": crate::update::built_version(),
        "compat": theta_preflop::compat::name(),
        "pid": std::process::id(),
        "cores": std::thread::available_parallelism().map(|n| n.get()).ok(),
        "memory": {"process": process_memory(), "total": total, "available": available},
        "live": live_sessions(),
        "started": started_unix(),
        // The program on disk was rebuilt or updated after this server started: the GUI asks for
        // a restart (its pages may need what only the new program has).
        "binary_newer": binary_newer(),
    })
}

fn start_time() -> std::time::SystemTime {
    static STARTED: std::sync::OnceLock<std::time::SystemTime> = std::sync::OnceLock::new();
    *STARTED.get_or_init(std::time::SystemTime::now)
}

/// Note when the server started (call early in `main`; else the first status call does).
pub fn mark_started() {
    start_time();
}

fn started_unix() -> Option<u64> {
    start_time().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

fn binary_newer() -> bool {
    let modified = std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified());
    modified.is_ok_and(|m| m > start_time())
}

/// The hands the server keeps in memory (`/api/live`): how many, the memory of their trees
/// (part of `memory.process`) and the limits.
fn live_sessions() -> Value {
    let mut summary = theta_api::live::summary();
    summary.as_object_mut().unwrap().remove("sessions");
    summary
}

/// The memory the trees of the live sessions may take together: `THETA_LIVE_MAX_BYTES`, or else
/// `THETA_LIVE_MEMORY_PERCENT` (default 50) of the machine's memory.
pub fn limit_live_memory() {
    if std::env::var("THETA_LIVE_MAX_BYTES").is_ok() {
        return;
    }
    let percent = std::env::var("THETA_LIVE_MEMORY_PERCENT").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(50).min(100);
    if let (Some(total), _) = machine_memory() {
        let limits = theta_api::live::limits();
        theta_api::live::set_limits(theta_api::live::Limits { max_bytes: total / 100 * percent, ..limits });
    }
}

fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The value of a "Name:   123 kB" line of a /proc file, in bytes.
fn proc_kilobytes(text: &str, name: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with(name))?;
    line[name.len()..].split_whitespace().next()?.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// Resident memory of this process, in bytes.
pub fn process_memory() -> Option<u64> {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        return proc_kilobytes(&status, "VmRSS:");
    }
    if cfg!(unix) {
        let kilobytes = output_of("ps", &["-o", "rss=", "-p", &std::process::id().to_string()])?;
        return kilobytes.trim().parse::<u64>().ok().map(|kb| kb * 1024);
    }
    #[cfg(windows)]
    let other = windows::process_memory();
    #[cfg(not(windows))]
    let other = None;
    other
}

/// Memory of the machine and what of it is free for a process to take, in bytes.
pub fn machine_memory() -> (Option<u64>, Option<u64>) {
    if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
        return (proc_kilobytes(&info, "MemTotal:"), proc_kilobytes(&info, "MemAvailable:"));
    }
    if cfg!(unix) {
        let number = |name: &str| output_of("sysctl", &["-n", name]).and_then(|t| t.trim().parse::<u64>().ok());
        // hw.memsize and vm_stat: macOS; hw.physmem and the vm.stats pages: FreeBSD.
        let total = number("hw.memsize").or_else(|| number("hw.physmem"));
        let available = output_of("vm_stat", &[]).and_then(|text| vm_stat_available(&text)).or_else(|| {
            let pages = number("vm.stats.vm.v_free_count")? + number("vm.stats.vm.v_inactive_count").unwrap_or(0);
            Some(pages * number("hw.pagesize")?)
        });
        return (total, available);
    }
    #[cfg(windows)]
    let other = windows::machine_memory();
    #[cfg(not(windows))]
    let other = (None, None);
    other
}

#[cfg(windows)]
mod windows {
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

    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
    }

    pub(super) fn machine_memory() -> (Option<u64>, Option<u64>) {
        let mut status: MemoryStatusEx = unsafe { std::mem::zeroed() };
        status.length = std::mem::size_of::<MemoryStatusEx>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return (None, None);
        }
        (Some(status.total_phys), Some(status.avail_phys))
    }

    /// The working set: what Task Manager shows, as resident memory is on Unix.
    pub(super) fn process_memory() -> Option<u64> {
        let mut counters: ProcessMemoryCounters = unsafe { std::mem::zeroed() };
        let cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        counters.cb = cb;
        (unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, cb) } != 0).then_some(counters.working_set_size as u64)
    }
}

/// From the output of macOS's `vm_stat`: the pages that are free or given up on demand
/// (inactive, speculative, purgeable), times the page size of its first line.
fn vm_stat_available(text: &str) -> Option<u64> {
    let page = text.lines().next()?.split("page size of ").nth(1)?.split_whitespace().next()?.parse::<u64>().ok()?;
    let pages = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.trim().trim_end_matches('.').parse::<u64>().ok())
            .unwrap_or(0)
    };
    let free = pages("Pages free:") + pages("Pages inactive:") + pages("Pages speculative:") + pages("Pages purgeable:");
    (free > 0).then_some(free * page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_proc_and_vm_stat() {
        assert_eq!(proc_kilobytes("VmPeak:\t  100 kB\nVmRSS:\t    2048 kB\n", "VmRSS:"), Some(2048 * 1024));
        assert_eq!(proc_kilobytes("VmPeak: 100 kB\n", "VmRSS:"), None);
        let vm = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:                               10.\n\
                  Pages active:                            500.\nPages inactive:                           20.\n\
                  Pages speculative:                         5.\nPages purgeable:                           1.\n";
        assert_eq!(vm_stat_available(vm), Some(36 * 16384));
        assert_eq!(vm_stat_available("nonsense"), None);
    }

    #[test]
    fn reports_this_process() {
        let status = status();
        assert_eq!(status["pid"], std::process::id());
        if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            assert!(status["memory"]["process"].as_u64().unwrap() > 100_000, "{status}");
            assert!(status["memory"]["total"].as_u64().unwrap() > status["memory"]["process"].as_u64().unwrap());
        }
    }
}
