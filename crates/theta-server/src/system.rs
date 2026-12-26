//! What the server process uses of its machine, for the GUI's memory monitor
//! (`GET /api/server`): HRC shows the heap of its Java process in the status bar and
//! compares the size of a hand with the memory it has before loading it.
//!
//! `{"version", "release", "pid", "cores", "memory": {"process", "total", "available"}, "live": {"count",
//! "bytes", "max_sessions", "idle_seconds"}}`; `release` is the program's version (`version.txt`
//! when it was built; README.md, "Updates"), the
//! memory figures are bytes, or null where this system does not tell them. The machine's total and available
//! memory are `theta_runtime::sysinfo`'s, the figures the solvers budget with (Linux: capped by the container's
//! cgroup limit; since 2026-12-18, before which this file had its own copy without that cap, through `sysctl` and
//! `vm_stat` subprocesses on macOS). The process's resident memory: Linux `/proc/self/status`, macOS and FreeBSD
//! `ps`, Windows `K32GetProcessMemoryInfo` (`theta_runtime::os`).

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
    theta_runtime::run_id::mark();
}

fn started_unix() -> Option<u64> {
    start_time()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn binary_newer() -> bool {
    let modified = std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|m| m.modified());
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
    let percent = std::env::var("THETA_LIVE_MEMORY_PERCENT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(50)
        .min(100);
    if let (Some(total), _) = machine_memory() {
        let limits = theta_api::live::limits();
        theta_api::live::set_limits(theta_api::live::Limits {
            max_bytes: total / 100 * percent,
            ..limits
        });
    }
}

fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The value of a "Name:   123 kB" line of a /proc file, in bytes.
fn proc_kilobytes(text: &str, name: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with(name))?;
    line[name.len()..]
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()
        .map(|kb| kb * 1024)
}

/// Resident memory of this process, in bytes.
pub fn process_memory() -> Option<u64> {
    // windows: not there, so the call below answers
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        return proc_kilobytes(&status, "VmRSS:");
    }
    if cfg!(unix) {
        let kilobytes = output_of("ps", &["-o", "rss=", "-p", &std::process::id().to_string()])?;
        return kilobytes.trim().parse::<u64>().ok().map(|kb| kb * 1024);
    }
    #[cfg(windows)]
    let other = theta_runtime::os::process_working_set();
    #[cfg(not(windows))]
    let other = None;
    other
}

/// Memory of the machine and what of it is free for a process to take, in bytes
/// (`theta_runtime::sysinfo::total_memory` / `available_memory`).
pub fn machine_memory() -> (Option<u64>, Option<u64>) {
    (
        theta_runtime::sysinfo::total_memory(),
        theta_runtime::sysinfo::available_memory(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_proc() {
        assert_eq!(
            proc_kilobytes("VmPeak:\t  100 kB\nVmRSS:\t    2048 kB\n", "VmRSS:"),
            Some(2048 * 1024)
        );
        assert_eq!(proc_kilobytes("VmPeak: 100 kB\n", "VmRSS:"), None);
    }

    #[test]
    fn reports_this_process() {
        let status = status();
        assert_eq!(status["pid"], std::process::id());
        if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            assert!(
                status["memory"]["process"].as_u64().unwrap() > 100_000,
                "{status}"
            );
            assert!(
                status["memory"]["total"].as_u64().unwrap()
                    > status["memory"]["process"].as_u64().unwrap()
            );
            assert_eq!(
                status["memory"]["total"].as_u64(),
                theta_runtime::sysinfo::total_memory()
            );
        }
    }
}
