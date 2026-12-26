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

/// Bytes of physical RAM and memory the OS can hand out.
///
/// The edge build calls `GlobalMemoryStatusEx` and reads `ullTotalPhys` and
/// `ullAvailPhys` (standby cache included). Windows does that. Linux reads
/// `MemAvailable`, or `MemFree` when that key is absent. macOS cannot use the
/// free-page list alone (the kernel keeps it near `vm.page_free_target`, under Pio's
/// 142 MB margin): it reads theta's figure, free + purgeable + the file-backed pages
/// above the kernel's file-cache floor (`theta_runtime::sysinfo::mac_available`, since
/// 2026-12-18; hiros read the "memory free percentage" `kern.memorystatus_level`,
/// which counts inactive anonymous memory that the kernel would compress first).
// One `cfg` block per platform: the `return` keeps each correct whichever block follows it.
#[allow(clippy::needless_return)]
pub(crate) fn host_memory() -> (u64, u64) {
    #[cfg(target_os = "windows")]
    {
        return windows_memory_status().unwrap_or((0, 0));
    }
    #[cfg(target_os = "macos")]
    {
        // Available: theta's own figure (theta_runtime::sysinfo::mac_available, 2026-12-18): what macOS gives without
        // compressing or swapping. hiros's `kern.memorystatus_level` share of the total counted inactive anonymous
        // memory too (13.7 GB "available" when a solve past 7.5 GB already compressed and swapped,
        // results/arena_storage_2026-12-18).
        let total = sysctl_uint(c"hw.memsize").unwrap_or(0);
        let page = sysctl_uint(c"hw.pagesize").unwrap_or(4096);
        let avail = theta_runtime::sysinfo::available_memory().unwrap_or_else(|| {
            sysctl_uint(c"vm.page_free_count")
                .unwrap_or(0)
                .saturating_mul(page)
        });
        return (total, avail);
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mut total = 0u64;
        let mut avail = 0u64;
        let mut free = 0u64;
        let mut saw_avail = false;
        for line in text.lines() {
            let (key, rest) = line.split_once(':').unwrap_or(("", ""));
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0);
            match key {
                "MemTotal" => total = kb.saturating_mul(1024),
                "MemAvailable" => {
                    avail = kb.saturating_mul(1024);
                    saw_avail = true;
                }
                "MemFree" => free = kb.saturating_mul(1024),
                _ => {}
            }
        }
        if !saw_avail {
            avail = free;
        }
        return (total, avail);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        (0, 0)
    }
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

/// `GlobalMemoryStatusEx`. `(ullTotalPhys, ullAvailPhys)`.
#[cfg(target_os = "windows")]
fn windows_memory_status() -> Option<(u64, u64)> {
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
    // SAFETY: kernel32's `GlobalMemoryStatusEx(LPMEMORYSTATUSEX) -> BOOL`; `MemoryStatusEx` is `MEMORYSTATUSEX` (size asserted).
    extern "system" {
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
    }
    const _: () = assert!(std::mem::size_of::<MemoryStatusEx>() == 0x40);
    let mut status = MemoryStatusEx {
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
    // SAFETY: `status` is a `MEMORYSTATUSEX` (layout and size asserted above) with its `dwLength` set, as the
    // call requires; it writes only into that struct.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return None;
    }
    Some((status.total_phys, status.avail_phys))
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

#[cfg(target_os = "macos")]
fn sysctl_uint(name: &std::ffi::CStr) -> Option<u64> {
    // SAFETY: the C library's `sysctlbyname` (sys/sysctl.h), argument for argument.
    extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            oldp: *mut std::ffi::c_void,
            oldlenp: *mut usize,
            newp: *mut std::ffi::c_void,
            newlen: usize,
        ) -> i32;
    }
    let mut len = 0usize;
    // SAFETY: `name` is NUL-terminated (a `CStr`); a null buffer only asks for the size, written to `len`.
    if unsafe {
        sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    if len == 8 {
        let mut v = 0u64;
        // SAFETY: as above; the buffer is a live `u64` and `len` is its size, so the kernel writes at most 8 bytes.
        if unsafe {
            sysctlbyname(
                name.as_ptr(),
                &mut v as *mut u64 as *mut std::ffi::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } != 0
        {
            return None;
        }
        Some(v)
    } else if len == 4 {
        let mut v = 0u32;
        // SAFETY: as above with a live `u32` and `len` = 4.
        if unsafe {
            sysctlbyname(
                name.as_ptr(),
                &mut v as *mut u32 as *mut std::ffi::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } != 0
        {
            return None;
        }
        Some(v as u64)
    } else {
        None
    }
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
        ignore = "calls into the OS (sysctl, /proc, kernel32), which Miri cannot run"
    )]
    fn machine_and_process_memory() {
        let (total, available) = host_memory();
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
