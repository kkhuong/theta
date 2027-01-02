//! The operating-system calls of the UPI session: memory of the machine and of this process, the
//! CPU's cycle counter, and the C library's text for an error number. They answer `show_memory`,
//! `show_tree_memory`, the memory checks before a tree is built or loaded, the timing lines and the
//! "couldn't open" messages, with what Pio prints on Windows and the nearest equivalent elsewhere.
//!
//! Every `unsafe` block of theta-pio lives here (docs/ARCHITECTURE.md, "Guardrails"; checked by
//! `scripts/check-arch.sh`). Each is a call into the OS or the C library with buffers this module
//! owns, or one instruction that reads a counter; each has its `SAFETY` note. The tests call each
//! function once on this machine; Miri cannot run foreign calls or inline assembly, so they are
//! skipped under Miri.
#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

/// Bytes of physical RAM and of memory that can be used now: Theta's own figures, those a solve plans with (0: this system does not say).
/// Windows' are Pio's (`GlobalMemoryStatusEx`: `ullTotalPhys`, `ullAvailPhys`). In a container with a memory limit they are the container's: by the
/// machine's, `rebuild_tree` and `add_all_flops` start what does not fit in the container.
pub(crate) fn host_memory() -> (u64, u64) {
    (
        theta_runtime::sysinfo::total_memory().unwrap_or(0),
        theta_runtime::sysinfo::available_memory().unwrap_or(0),
    )
}

/// Resident, peak, and non-resident commit, in bytes.
///
/// Windows is `K32GetProcessMemoryInfo`: working set, peak working set, and
/// `max(0, private usage - working set)`, which is what `show_tree_memory` prints.
/// Linux is `VmRSS`, `VmHWM`, and `VmSwap` from `/proc/self/status`. macOS is
/// `proc_pid_rusage`: resident size, lifetime peak footprint, and
/// `max(0, footprint - resident)`.
// One `cfg` block per platform: the `return` keeps each correct whichever block follows it.
#[allow(clippy::needless_return)]
pub(crate) fn process_memory() -> Option<(u64, u64, u64)> {
    #[cfg(target_os = "windows")]
    {
        return windows_process_memory();
    }
    #[cfg(target_os = "macos")]
    {
        #[link(name = "proc")]
        // SAFETY: libproc's `proc_pid_rusage(int pid, int flavor, rusage_info_t *buffer) -> int` (libproc.h).
        extern "C" {
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut std::ffi::c_void) -> i32;
        }
        let mut buf = [0u8; 512];
        // SAFETY: flavor 4 (RUSAGE_INFO_V4) writes a `rusage_info_v4` (296 bytes) into the buffer,
        // which has 512; the pid is this process's own.
        let rc = unsafe {
            proc_pid_rusage(
                std::process::id() as i32,
                4,
                buf.as_mut_ptr() as *mut std::ffi::c_void,
            )
        };
        if rc != 0 {
            return None;
        }
        let u64_at = |index: usize| -> u64 {
            let start = 16 + index * 8;
            u64::from_le_bytes(buf[start..start + 8].try_into().unwrap())
        };
        let resident = u64_at(6);
        let footprint = u64_at(7);
        let peak = u64_at(28);
        return Some((
            resident,
            peak.max(resident),
            footprint.saturating_sub(resident),
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        let mut resident = 0u64;
        let mut peak = 0u64;
        let mut swapped = 0u64;
        for line in text.lines() {
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let Some(kb) = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            match key {
                "VmRSS" => resident = kb.saturating_mul(1024),
                "VmHWM" => peak = kb.saturating_mul(1024),
                "VmSwap" => swapped = kb.saturating_mul(1024),
                _ => {}
            }
        }
        return Some((resident, peak, swapped));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    None
}

/// `K32GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX` (`cb == 0x50`
/// on 64-bit). Resident, peak, then private commit that is not resident.
#[cfg(target_os = "windows")]
fn windows_process_memory() -> Option<(u64, u64, u64)> {
    #[repr(C)]
    struct ProcessMemoryCountersEx {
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
        private_usage: usize,
    }
    #[link(name = "kernel32")]
    // SAFETY: kernel32's `GetCurrentProcess() -> HANDLE` and `K32GetProcessMemoryInfo(HANDLE, PPROCESS_MEMORY_COUNTERS, DWORD) -> BOOL`.
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }
    const _: () = assert!(
        cfg!(target_pointer_width = "32") || std::mem::size_of::<ProcessMemoryCountersEx>() == 0x50
    );
    let mut counters = ProcessMemoryCountersEx {
        cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
        private_usage: 0,
    };
    // SAFETY: `GetCurrentProcess` takes nothing and returns a pseudo-handle that needs no closing.
    let process = unsafe { GetCurrentProcess() };
    let cb = counters.cb;
    // SAFETY: `counters` is a `PROCESS_MEMORY_COUNTERS_EX` (size asserted above) and `cb` is its size, so the
    // call writes inside it.
    let ok = unsafe { K32GetProcessMemoryInfo(process, &mut counters, cb) };
    if ok == 0 {
        return None;
    }
    let resident = counters.working_set_size as u64;
    let peak = counters.peak_working_set_size as u64;
    let private_usage = counters.private_usage as u64;
    Some((resident, peak, private_usage.saturating_sub(resident)))
}

// One `cfg` block per platform: the `return` keeps each correct whichever block follows it.
#[allow(clippy::needless_return)]
pub(crate) fn cpu_cycles() -> u64 {
    // SAFETY: reading the virtual counter `cntvct_el0` is allowed at EL0 on every aarch64 OS theta builds for
    // (macOS, Linux, Windows); the instruction touches no memory and writes only the output register.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let n: u64;
        std::arch::asm!("mrs {n}, cntvct_el0", n = out(reg) n);
        return n;
    }
    // SAFETY: `rdtsc` exists on every x86_64 processor and touches no memory.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        return std::arch::x86_64::_rdtsc();
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    0
}

pub(crate) fn c_strerror(err: &std::io::Error) -> String {
    let Some(code) = err.raw_os_error() else {
        return err.to_string();
    };
    // SAFETY: the C library's `char *strerror(int)`.
    extern "C" {
        fn strerror(errnum: i32) -> *const std::ffi::c_char;
    }
    // SAFETY: `strerror` takes any integer and returns a NUL-terminated string (or null, checked below).
    let p = unsafe { strerror(code) };
    if p.is_null() {
        return err.to_string();
    }
    // SAFETY: `p` is non-null and NUL-terminated (from `strerror`); it is copied into a `String` at once, before
    // another `strerror` on this thread could reuse the C library's buffer.
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(
        miri,
        ignore = "calls into the OS (libproc, /proc, kernel32), which Miri cannot run"
    )]
    fn machine_and_process_memory() {
        let (total, available) = host_memory();
        assert_eq!(Some(total), theta_runtime::sysinfo::total_memory(), "a solve and Pio's commands see the same machine");
        if cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )) {
            assert!(total >= 64 << 20, "total {total}");
            assert!(
                available > 0 && available <= total,
                "available {available} of {total}"
            );
            let (resident, peak, _) = process_memory().expect("process memory");
            assert!(
                resident > 0 && peak >= resident,
                "resident {resident}, peak {peak}"
            );
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "inline assembly / rdtsc, which Miri cannot run")]
    fn cycle_counter_moves_forward() {
        let a = cpu_cycles();
        // windows: the counter runs at gigahertz: any sleep moves it
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = cpu_cycles();
        if cfg!(any(target_arch = "aarch64", target_arch = "x86_64")) {
            assert!(b > a, "{a} then {b}");
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "calls the C library's strerror, which Miri cannot run")]
    fn error_text_is_the_c_library_s() {
        // windows: a missing folder: the text is taken from the system, not written here
        let missing = std::fs::File::open("/no/such/file/theta-pio-os-test").unwrap_err();
        let text = c_strerror(&missing);
        // windows: no system writes that: it is how Rust shows an error
        assert!(!text.is_empty() && !text.contains("os error"), "{text}");
        if cfg!(unix) {
            assert_eq!(text, "No such file or directory");
        }
        let other = std::io::Error::other("not from the OS");
        assert_eq!(c_strerror(&other), "not from the OS");
    }
}
