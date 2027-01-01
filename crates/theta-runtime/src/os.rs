//! theta's calls into the operating system and the C library, in one place: the memory and CPU
//! figures of [`crate::sysinfo`] (sysctl, Mach, `getrusage`, `/proc`, kernel32), the working set of
//! a process on Windows, and the stop requests from outside the program ([`on_stop`]: Unix signals,
//! Windows console events).
//!
//! Every `unsafe` block of theta-runtime lives here, each with its `SAFETY` note (docs/ARCHITECTURE.md,
//! "Guardrails"; checked by `scripts/check-arch.sh`). Callers get safe functions. The tests run each
//! call on this machine; Miri cannot run foreign calls, so those tests are skipped under Miri, and
//! the plain-Rust parts (signal and event names) run there too.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

/// `getrusage(RUSAGE_SELF)` on Unix.
#[cfg(unix)]
mod rusage {
    #[repr(C)]
    pub(super) struct Timeval {
        pub sec: i64,
        // suseconds_t: 32-bit on macOS (padded to 8 bytes), 64-bit on Linux.
        #[cfg(target_os = "macos")]
        pub usec: i32,
        #[cfg(target_os = "macos")]
        _pad: i32,
        #[cfg(not(target_os = "macos"))]
        pub usec: i64,
    }
    #[repr(C)]
    pub(super) struct Rusage {
        pub utime: Timeval,
        pub stime: Timeval,
        /// `ru_maxrss` first (bytes on macOS, KiB on Linux and the BSDs), then the other thirteen longs.
        pub rest: [i64; 14],
    }
    // SAFETY: the C library's `getrusage(int, struct rusage *)`; `Rusage` has `struct rusage`'s size and
    // fields on 64-bit Unix.
    extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }

    /// `RUSAGE_SELF` (0) and `RUSAGE_CHILDREN` (-1), the same on Linux, macOS and the BSDs.
    pub(super) const SELF: i32 = 0;
    pub(super) const CHILDREN: i32 = -1;

    pub(super) fn get(who: i32) -> Option<Rusage> {
        // SAFETY: `Rusage` is plain integers, so all-zero is a valid value.
        let mut r: Rusage = unsafe { std::mem::zeroed() };
        // SAFETY: `getrusage(RUSAGE_SELF or RUSAGE_CHILDREN)` writes a `struct rusage` (two timevals and fourteen
        // longs, the size of `Rusage` on 64-bit Unix) into the live local `r`.
        (unsafe { getrusage(who, &mut r) } == 0).then_some(r)
    }

    /// `ru_maxrss` in bytes (bytes on macOS, KiB on Linux and the BSDs).
    pub(super) fn max_rss_bytes(r: &Rusage) -> u64 {
        let raw = r.rest[0].max(0) as u64;
        if cfg!(target_os = "macos") {
            raw
        } else {
            raw * 1024
        }
    }
}

/// CPU time of this process (user + system), seconds; 0 where unavailable (`getrusage` on Unix, `GetProcessTimes` on Windows).
pub fn process_cpu_seconds() -> f64 {
    #[cfg(unix)]
    {
        if let Some(r) = rusage::get(rusage::SELF) {
            return r.utime.sec as f64 + r.utime.usec as f64 * 1e-6 + r.stime.sec as f64 + r.stime.usec as f64 * 1e-6;
        }
        0.0
    }
    #[cfg(windows)]
    {
        platform::process_seconds().unwrap_or(0.0)
    }
    #[cfg(not(any(unix, windows)))]
    {
        0.0
    }
}

/// Peak resident set size of this process, bytes (`getrusage`'s `ru_maxrss` on Unix: bytes on macOS, KiB on Linux and
/// the BSDs; Windows: `PeakWorkingSetSize`, since 2026-12-19); None elsewhere. For the benchmark examples.
pub fn peak_rss_bytes() -> Option<u64> {
    #[cfg(unix)]
    {
        rusage::get(rusage::SELF).map(|r| rusage::max_rss_bytes(&r))
    }
    #[cfg(windows)]
    {
        platform::process_counters(platform::current_process()).map(|c| c.peak_working_set_size as u64)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// Peak resident memory of a child process that has been waited for, bytes: on Unix the largest `ru_maxrss` of the
/// children this process waited for (`getrusage(RUSAGE_CHILDREN)`, so with one child, that child's peak RSS; the
/// figure GNU `time -v` and BSD `time -l` print); on Windows the child's `PeakWorkingSetSize` (`K32GetProcessMemoryInfo`
/// on its handle, which `Child` keeps open after the wait). None elsewhere or when the call fails. The memory
/// measurement of `examples/mem_probe.rs` (results/mem_xplat_2026-12-19).
pub fn child_peak_memory(child: &std::process::Child) -> Option<u64> {
    #[cfg(unix)]
    {
        let _ = child;
        rusage::get(rusage::CHILDREN).map(|r| rusage::max_rss_bytes(&r))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        platform::process_counters(child.as_raw_handle() as isize).map(|c| c.peak_working_set_size as u64)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = child;
        None
    }
}

/// Bytes the system allocator holds for the heap block at `ptr` (macOS `malloc_size`: 0 for a pointer no malloc
/// zone owns); None on other systems. For the memory examples (`pf_mem`).
pub fn malloc_size(ptr: *const u8) -> Option<usize> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: libmalloc's `size_t malloc_size(const void *)` (malloc/malloc.h).
        extern "C" {
            fn malloc_size(ptr: *const std::ffi::c_void) -> usize;
        }
        // SAFETY: `malloc_size` only looks the address up in the malloc zones (it never dereferences a pointer
        // no zone owns) and returns 0 for one it does not know.
        Some(unsafe { malloc_size(ptr.cast()) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ptr;
        None
    }
}

/// This process's physical footprint, bytes, after asking every malloc zone to give its free pages back
/// (`malloc_zone_pressure_relief`, then `proc_pid_rusage`'s `ri_phys_footprint`): what the process still holds,
/// without the allocator's caches. macOS only (None elsewhere); the soak test's measure.
pub fn footprint_after_relief() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: libmalloc's `size_t malloc_zone_pressure_relief(malloc_zone_t *, size_t)` and libproc's
        // `int proc_pid_rusage(int, int, rusage_info_t *)`.
        extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut std::ffi::c_void) -> i32;
        }
        // SAFETY: a null zone means every zone, goal 0 as much as possible; it only returns free pages.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
        // rusage_info_v2: a 16-byte uuid, then u64 fields; ri_phys_footprint is the 8th (byte offset 72).
        let mut info = [0u64; 64];
        // SAFETY: flavor 2 (RUSAGE_INFO_V2) writes a `rusage_info_v2` (160 bytes) into the buffer, which has 512;
        // the pid is this process's own.
        let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 2, info.as_mut_ptr().cast()) };
        (rc == 0).then_some(info[9])
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The 1-minute load average (threads running or waiting for a core, averaged), where the OS reports it
/// (`getloadavg` on Unix). Windows keeps none: there it is made of the system's CPU times between two looks
/// ([`crate::sysinfo::BusyAverage`]; the first look takes a quarter of a second). `theta tune` reads it to tell a busy machine.
pub fn load_average() -> Option<f64> {
    #[cfg(unix)]
    {
        let mut l = [0f64; 3];
        // SAFETY: getloadavg writes at most `nelem` (here 1) doubles into the buffer it is given; the buffer
        // holds 3, lives across the call and is not aliased.
        let n = unsafe { libc::getloadavg(l.as_mut_ptr(), 1) };
        (n >= 1 && l[0].is_finite() && l[0] >= 0.0).then_some(l[0])
    }
    #[cfg(windows)]
    {
        use crate::sysinfo::BusyAverage;
        use std::time::Instant;
        static KEPT: std::sync::Mutex<Option<BusyAverage>> = std::sync::Mutex::new(None);
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if kept.is_none() {
            let (at, busy) = (Instant::now(), platform::busy_seconds()?);
            let _ = FIRST_LOOK.set(at);
            std::thread::sleep(std::time::Duration::from_millis(250));
            *kept = Some(BusyAverage::between(at, busy, Instant::now(), platform::busy_seconds()?));
        }
        let average = kept.as_mut()?;
        average.look(Instant::now(), platform::busy_seconds()?);
        Some(average.load)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// When what [`load_average`] averages began, in seconds before now: on Windows this process's first look (0: none yet), elsewhere the
/// system's own average, which was always there (infinite). What ended before it is not in the average.
pub fn load_average_age() -> f64 {
    #[cfg(windows)]
    {
        FIRST_LOOK.get().map_or(0.0, |at| at.elapsed().as_secs_f64())
    }
    #[cfg(not(windows))]
    {
        f64::INFINITY
    }
}

#[cfg(windows)]
static FIRST_LOOK: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

// ---------------------------------------------------------------------------------------------
// Memory of the machine, per OS (the table in crate::sysinfo).

#[cfg(target_os = "linux")]
pub mod platform {
    use std::fs::read_to_string;

    pub fn total() -> Option<u64> {
        crate::sysinfo::parse_meminfo(&read_to_string("/proc/meminfo").ok()?).0
    }

    pub fn available() -> Option<u64> {
        crate::sysinfo::parse_meminfo(&read_to_string("/proc/meminfo").ok()?).1
    }

    /// This process's cgroup memory (the tightest limit and the least room on the path to the root), when a cgroup
    /// on the path has a limit ([`crate::sysinfo::cgroup_memory`] reads the files).
    pub fn cgroup() -> Option<crate::sysinfo::CgroupMemory> {
        let groups = read_to_string("/proc/self/cgroup").ok()?;
        let root = std::path::Path::new("/sys/fs/cgroup");
        crate::sysinfo::cgroup_memory(&groups, |rel| read_to_string(root.join(rel)).ok())
    }
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
pub mod platform {
    use std::ffi::{c_char, c_int, c_void, CString};

    // SAFETY: the C library's `sysctlbyname` (sys/sysctl.h), argument for argument.
    extern "C" {
        fn sysctlbyname(name: *const c_char, oldp: *mut c_void, oldlenp: *mut usize, newp: *mut c_void, newlen: usize) -> c_int;
    }

    /// An integer sysctl of 4 or 8 bytes.
    pub fn sysctl_u64(name: &str) -> Option<u64> {
        let name = CString::new(name).ok()?;
        let mut buf = [0u8; 8];
        let mut len = buf.len();
        // SAFETY: `name` is NUL-terminated; the kernel writes at most `len` (8) bytes into `buf`, or fails.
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
        // SAFETY: `name` is NUL-terminated; a null buffer only asks for the size.
        let rc = unsafe { sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) };
        if rc != 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u8; len];
        // SAFETY: as above; the kernel writes at most `len` bytes, the buffer's size.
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

    /// What macOS can give without swapping (`crate::sysinfo::mac_available`, the formula and why).
    #[cfg(target_os = "macos")]
    pub fn available() -> Option<u64> {
        // `vm_statistics64` as 32-bit words (HOST_VM_INFO64_COUNT = 38): free_count at word 0
        // (includes speculative pages), inactive_count at byte 8, purgeable_count at byte 88,
        // compressor_page_count at byte 128, external_page_count (file-backed pages) at byte 136,
        // total_uncompressed_pages_in_compressor (u64) at byte 144. The floor is `vm.vm_page_filecache_min` (pages).
        // SAFETY: Mach's `mach_host_self() -> mach_port_t` (u32) and `host_statistics64(host, flavor, info, count)` (mach/mach_host.h).
        extern "C" {
            fn mach_host_self() -> u32;
            fn host_statistics64(host: u32, flavor: c_int, info: *mut c_int, count: *mut u32) -> c_int;
        }
        const HOST_VM_INFO64: c_int = 4;
        let mut words = [0u32; 38];
        let mut count = words.len() as u32;
        // SAFETY: `count` is the buffer's size in 32-bit words (38 = HOST_VM_INFO64_COUNT); the kernel writes at
        // most that many and returns how many it wrote. `mach_host_self` returns this host's port (a send right
        // we do not release, as every caller of it does).
        let host = unsafe { mach_host_self() };
        // SAFETY: as above.
        let rc = unsafe { host_statistics64(host, HOST_VM_INFO64, words.as_mut_ptr().cast(), &mut count) };
        if rc != 0 || count < 36 {
            return None;
        }
        let page = sysctl_u64("hw.pagesize")?;
        let w = |byte: usize| words[byte / 4] as u64;
        let pages = crate::sysinfo::MacPages {
            free: w(0),
            purgeable: w(88),
            inactive: w(8),
            external: w(136),
            filecache_min: sysctl_u64("vm.vm_page_filecache_min"),
            compressor_occupied: w(128),
            // total_uncompressed_pages_in_compressor: a u64 at byte 144 (words 36 and 37, native order).
            compressor_stored: if count >= 38 { w(144) | (w(148) << 32) } else { 0 },
            total: sysctl_u64("hw.memsize")? / page,
        };
        Some(crate::sysinfo::mac_available(pages) * page)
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
pub mod platform {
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
    // SAFETY: kernel32's `GlobalMemoryStatusEx(LPMEMORYSTATUSEX) -> BOOL`; `MemoryStatusEx` is `MEMORYSTATUSEX`, field for field.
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
        // SAFETY: `s` is a `MEMORYSTATUSEX` with its `dwLength` set, as the call requires; it writes only into it.
        (unsafe { GlobalMemoryStatusEx(&mut s) } != 0).then_some(s)
    }

    pub fn total() -> Option<u64> {
        status().map(|s| s.total_phys)
    }

    /// Total and available physical memory from one call.
    pub fn memory_status() -> Option<(u64, u64)> {
        status().map(|s| (s.total_phys, s.avail_phys))
    }

    #[repr(C)]
    pub(crate) struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        pub(crate) peak_working_set_size: usize,
        pub(crate) working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    // SAFETY: kernel32's `GetCurrentProcess() -> HANDLE` and `K32GetProcessMemoryInfo(HANDLE, PPROCESS_MEMORY_COUNTERS, DWORD) -> BOOL`.
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
    }

    /// This process's pseudo-handle (needs no closing).
    pub(crate) fn current_process() -> isize {
        // SAFETY: `GetCurrentProcess` takes nothing and returns a pseudo-handle that needs no closing.
        unsafe { GetCurrentProcess() }
    }

    /// `FILETIME`: 100-nanosecond units in two halves.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn seconds(self) -> f64 {
            ((u64::from(self.high) << 32) | u64::from(self.low)) as f64 * 1e-7
        }
    }

    #[link(name = "kernel32")]
    // SAFETY: kernel32's `GetSystemTimes(PFILETIME, PFILETIME, PFILETIME) -> BOOL` (idle, kernel, user) and
    // `GetProcessTimes(HANDLE, LPFILETIME, LPFILETIME, LPFILETIME, LPFILETIME) -> BOOL` (creation, exit, kernel, user).
    extern "system" {
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn GetProcessTimes(process: isize, creation: *mut FileTime, exit: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }

    /// Seconds all processors together were busy since the start (the kernel's time has the idle time in it).
    pub(crate) fn busy_seconds() -> Option<f64> {
        let [mut idle, mut kernel, mut user] = [FileTime::default(); 3];
        // SAFETY: three `FILETIME`s of this frame, each written once by the call.
        (unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0).then(|| (kernel.seconds() + user.seconds() - idle.seconds()).max(0.0))
    }

    /// This process's kernel and user time, seconds.
    pub(crate) fn process_seconds() -> Option<f64> {
        let [mut creation, mut exit, mut kernel, mut user] = [FileTime::default(); 4];
        // SAFETY: the pseudo-handle of this process and four `FILETIME`s of this frame.
        (unsafe { GetProcessTimes(current_process(), &mut creation, &mut exit, &mut kernel, &mut user) } != 0).then(|| kernel.seconds() + user.seconds())
    }

    /// The memory counters of a process: this one ([`current_process`]) or a child whose handle (with
    /// PROCESS_QUERY_INFORMATION, as `CreateProcess` gives it) is still open; None when the call fails.
    pub(crate) fn process_counters(process: isize) -> Option<ProcessMemoryCounters> {
        let cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        let mut counters = ProcessMemoryCounters {
            cb,
            page_fault_count: 0,
            peak_working_set_size: 0,
            working_set_size: 0,
            quota_peak_paged_pool_usage: 0,
            quota_paged_pool_usage: 0,
            quota_peak_non_paged_pool_usage: 0,
            quota_non_paged_pool_usage: 0,
            pagefile_usage: 0,
            peak_pagefile_usage: 0,
        };
        // SAFETY: `counters` is a `PROCESS_MEMORY_COUNTERS` and `cb` its size, so the call writes inside it; an
        // invalid or closed handle makes the call fail (returns 0), it does not write.
        (unsafe { K32GetProcessMemoryInfo(process, &mut counters, cb) } != 0).then_some(counters)
    }

    /// The working set of this process: what Task Manager shows, as resident memory is on Unix.
    pub fn process_working_set() -> Option<u64> {
        process_counters(current_process()).map(|c| c.working_set_size as u64)
    }

    pub fn available() -> Option<u64> {
        status().map(|s| s.avail_phys)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", windows)))]
pub mod platform {
    pub fn total() -> Option<u64> {
        None
    }

    pub fn available() -> Option<u64> {
        None
    }
}

#[cfg(windows)]
pub use platform::{memory_status, process_working_set};

// ---------------------------------------------------------------------------------------------
// Stop requests from outside the program.

/// What [`on_stop`] runs, with the name of the request: "SIGINT", "SIGTERM", "SIGHUP" (Unix), or
/// "Ctrl+C", "Ctrl+Break", "the window closed", "logging off", "shutting down" (Windows console).
pub type StopHandler = Box<dyn FnOnce(&'static str) + Send>;

/// Catches SIGINT, SIGTERM and SIGHUP (Windows: the console's Ctrl+C, Ctrl+Break, close, log-off
/// and shutdown) and runs `handler` once, with the name of the request.
///
/// Unix: the signal handler only writes the signal's number to a pipe (all a handler may safely
/// do); a thread named `theta-signals` reads it and runs `handler`. A signal the program was
/// started to ignore (nohup, a background job) stays ignored. Windows runs the console handler on
/// a thread of its own and `handler` runs there; when it returns, the event counts as handled
/// (Windows gives a closing console about 5 seconds and a shutdown about 20 before it ends the
/// process). Either way a second request while `handler` runs ends the process at once (exit code
/// 128 + the signal on Unix, 130 on Windows). Only the first call installs anything; later calls
/// drop their handler and return `Ok`. Elsewhere nothing is caught. `Err` says why nothing could be
/// caught ("cannot catch signals: ...", "cannot catch Ctrl+C: ...").
pub fn on_stop(handler: StopHandler) -> Result<(), crate::error::Error> {
    #[cfg(unix)]
    return stop::install(handler);
    #[cfg(windows)]
    return stop::install(handler);
    #[cfg(not(any(unix, windows)))]
    {
        drop(handler);
        Ok(())
    }
}

#[cfg(unix)]
mod stop {
    use crate::error::{Context, Error};
    use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

    static PIPE: AtomicI32 = AtomicI32::new(-1);
    static CAUGHT: AtomicUsize = AtomicUsize::new(0);

    /// The name of a caught signal, as the messages say it.
    pub(super) fn signal_name(signal: libc::c_int) -> &'static str {
        match signal {
            libc::SIGINT => "SIGINT",
            libc::SIGTERM => "SIGTERM",
            libc::SIGHUP => "SIGHUP",
            _ => "a signal",
        }
    }

    extern "C" fn caught(signal: libc::c_int) {
        if CAUGHT.fetch_add(1, Ordering::SeqCst) > 0 {
            // Asked again while the handler runs: now.
            // SAFETY: `_exit` is async-signal-safe and ends the process.
            unsafe { libc::_exit(128 + signal) };
        }
        let byte = signal as u8;
        let fd = PIPE.load(Ordering::SeqCst);
        if fd >= 0 {
            // SAFETY: `write` is async-signal-safe; it reads one byte from a local, and `fd` is the pipe's
            // write end, which is never closed once stored in PIPE.
            unsafe { libc::write(fd, (&byte as *const u8).cast(), 1) };
        }
    }

    pub(super) fn install(handler: super::StopHandler) -> Result<(), Error> {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `pipe` writes two descriptors into the two-element array.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error()).context("cannot catch signals");
        }
        let (read, write) = (fds[0], fds[1]);
        // Not handed to the programs started from here (the restart after an update, builds).
        // SAFETY: both are descriptors just made by `pipe`; F_SETFD only sets their close-on-exec flag.
        unsafe { libc::fcntl(read, libc::F_SETFD, libc::FD_CLOEXEC) };
        // SAFETY: as above.
        unsafe { libc::fcntl(write, libc::F_SETFD, libc::FD_CLOEXEC) };
        if PIPE.compare_exchange(-1, write, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            // Installed already.
            // SAFETY: the two descriptors are ours, stored nowhere, and not used after this.
            unsafe { libc::close(read) };
            // SAFETY: as above.
            unsafe { libc::close(write) };
            return Ok(());
        }
        let spawned = std::thread::Builder::new().name("theta-signals".into()).spawn(move || {
            let mut byte = 0u8;
            loop {
                // SAFETY: reads at most one byte into a local; `read` is the pipe's read end, used by this
                // thread only.
                let n = unsafe { libc::read(read, (&mut byte as *mut u8).cast(), 1) };
                if n == 1 {
                    break;
                }
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            handler(signal_name(byte as libc::c_int));
        });
        if let Err(error) = spawned {
            return Err(error).context("cannot catch signals");
        }
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // A signal the program was started to ignore (nohup, a background job) stays ignored.
            // SAFETY: `sigaction` is plain data (integers, a handler word and a signal set), so all-zero is a valid
            // value to fill.
            let mut before: libc::sigaction = unsafe { std::mem::zeroed() };
            // SAFETY: a null new action only reads the current one into the local `before`.
            if unsafe { libc::sigaction(signal, std::ptr::null(), &mut before) } == 0 && before.sa_sigaction == libc::SIG_IGN {
                continue;
            }
            // SAFETY: as for `before`.
            let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
            action.sa_sigaction = caught as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            // SAFETY: empties the local signal set.
            unsafe { libc::sigemptyset(&mut action.sa_mask) };
            // SAFETY: installs `caught`, which does only async-signal-safe work (an atomic, `write`, `_exit`); the
            // old action is not asked for (null).
            unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) };
        }
        Ok(())
    }
}

#[cfg(windows)]
mod stop {
    use crate::error::{Context, Error};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    type Bool = i32;
    type Handler = unsafe extern "system" fn(u32) -> Bool;

    #[link(name = "kernel32")]
    // SAFETY: kernel32's `SetConsoleCtrlHandler(PHANDLER_ROUTINE, BOOL) -> BOOL`; `Handler` is `PHANDLER_ROUTINE`.
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<Handler>, add: Bool) -> Bool;
    }

    const CTRL_C_EVENT: u32 = 0;
    const CTRL_BREAK_EVENT: u32 = 1;
    const CTRL_CLOSE_EVENT: u32 = 2;
    const CTRL_LOGOFF_EVENT: u32 = 5;
    const CTRL_SHUTDOWN_EVENT: u32 = 6;

    static CAUGHT: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED: AtomicUsize = AtomicUsize::new(0);
    static HANDLER: Mutex<Option<super::StopHandler>> = Mutex::new(None);

    /// What the console asked for, as the message says it.
    pub(super) fn event_name(event: u32) -> &'static str {
        match event {
            CTRL_C_EVENT => "Ctrl+C",
            CTRL_BREAK_EVENT => "Ctrl+Break",
            CTRL_CLOSE_EVENT => "the window closed",
            CTRL_LOGOFF_EVENT => "logging off",
            CTRL_SHUTDOWN_EVENT => "shutting down",
            _ => "a console event",
        }
    }

    extern "system" fn caught(event: u32) -> Bool {
        if CAUGHT.fetch_add(1, Ordering::SeqCst) > 0 {
            // Asked again while the handler runs: now (130 like Ctrl+C on Unix).
            std::process::exit(130);
        }
        let handler = HANDLER.lock().ok().and_then(|mut handler| handler.take());
        if let Some(handler) = handler {
            handler(event_name(event));
        }
        // The handler returned without ending the process: the event is handled.
        1
    }

    pub(super) fn install(handler: super::StopHandler) -> Result<(), Error> {
        if INSTALLED.fetch_add(1, Ordering::SeqCst) > 0 {
            return Ok(());
        }
        if let Ok(mut slot) = HANDLER.lock() {
            *slot = Some(handler);
        }
        // SAFETY: `caught` has the signature the console calls (a `HANDLER_ROUTINE`) and, a plain function,
        // stays valid for the life of the program.
        if unsafe { SetConsoleCtrlHandler(Some(caught as Handler), 1) } == 0 {
            return Err(std::io::Error::last_os_error()).context("cannot catch Ctrl+C");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(miri, ignore = "getrusage, sysctl, /proc and kernel32 are foreign calls Miri cannot run")]
    fn machine_figures() {
        let cpu = process_cpu_seconds();
        assert!(cpu >= 0.0);
        if cfg!(unix) {
            // Burn a little CPU so the figure moves.
            let mut x = 0u64;
            for i in 0..20_000_000u64 {
                x = x.wrapping_mul(31).wrapping_add(i);
            }
            std::hint::black_box(x);
            assert!(process_cpu_seconds() > cpu);
        }
        assert_eq!(load_average().is_some(), cfg!(any(unix, windows)));
        // A sanity floor, not a size: GitHub's macos-15-intel runner reports a test process peaking at 1,011,712 bytes
        // (2026-12-18), under the 1 MiB this used to ask for; any real reading is well above 64 KiB.
        let rss = peak_rss_bytes();
        assert_eq!(rss.is_some_and(|b| b > 1 << 16), cfg!(any(unix, windows)), "peak RSS {rss:?}");
        let block = vec![7u8; 1000];
        assert_eq!(malloc_size(block.as_ptr()).is_some(), cfg!(target_os = "macos"));
        #[cfg(target_os = "macos")]
        {
            // The test harness's global allocator is the system one: the block is malloc's, at least 1000 bytes;
            // a stack address belongs to no zone.
            assert!(malloc_size(block.as_ptr()).unwrap() >= 1000);
            let local = 5u64;
            assert_eq!(malloc_size((&local as *const u64).cast()), Some(0));
            // The same sanity floor as the peak RSS above (GitHub's Intel runner is just under 1 MiB).
            assert!(footprint_after_relief().unwrap() > 1 << 16);
        }
        let supported = cfg!(any(target_os = "linux", target_os = "macos", target_os = "freebsd", windows));
        assert_eq!(platform::total().is_some(), supported);
        assert_eq!(platform::available().is_some(), supported);
        #[cfg(target_os = "macos")]
        {
            assert!(platform::sysctl_u64("hw.memsize").unwrap() >= 64 << 20);
            assert!(platform::sysctl_u64("hw.pagesize").unwrap() >= 4096);
            // The file-cache floor `available` subtracts (crate::sysinfo::mac_available).
            assert!(platform::sysctl_u64("vm.vm_page_filecache_min").is_some());
            assert!(platform::sysctl_string("kern.ostype").unwrap() == "Darwin");
            assert_eq!(platform::sysctl_u64("no.such.sysctl"), None);
            assert_eq!(platform::sysctl_string("no.such.sysctl"), None);
        }
        #[cfg(windows)]
        {
            let (total, available) = memory_status().unwrap();
            assert!(available <= total);
            assert!(process_working_set().unwrap() > 0);
        }
    }

    /// The child of `a_child_s_peak_memory`: touches THETA_TEST_ALLOC_MB megabytes when that is set, else nothing.
    #[test]
    fn allocating_child() {
        if let Some(mb) = crate::environment::TEST_ALLOC_MB.count() {
            let block = vec![1u8; mb << 20];
            std::hint::black_box(&block);
        }
    }

    /// `child_peak_memory` sees a child's own peak: the test binary run again as a child that touches 96 MB.
    #[test]
    #[cfg_attr(miri, ignore = "spawns a process and calls getrusage / kernel32, which Miri cannot run")]
    fn a_child_s_peak_memory() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::tests::allocating_child", "--nocapture", "--test-threads", "1"])
            .env("THETA_TEST_ALLOC_MB", "96")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert!(child.wait().unwrap().success());
        let peak = child_peak_memory(&child);
        if cfg!(any(unix, windows)) {
            let p = peak.unwrap();
            assert!((96 << 20..4 << 30).contains(&p), "child peak {p}");
        } else {
            assert_eq!(peak, None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn signal_names() {
        assert_eq!(stop::signal_name(libc::SIGINT), "SIGINT");
        assert_eq!(stop::signal_name(libc::SIGTERM), "SIGTERM");
        assert_eq!(stop::signal_name(libc::SIGHUP), "SIGHUP");
        assert_eq!(stop::signal_name(libc::SIGUSR1), "a signal");
    }

    #[cfg(windows)]
    #[test]
    fn event_names() {
        assert_eq!(stop::event_name(0), "Ctrl+C");
        assert_eq!(stop::event_name(2), "the window closed");
        assert_eq!(stop::event_name(6), "shutting down");
        assert_eq!(stop::event_name(9), "a console event");
    }

    /// The whole path on Unix: install, a SIGHUP from outside (`kill`), the handler on its thread
    /// with the signal's name; a second install is a no-op.
    #[cfg(unix)]
    #[test]
    #[cfg_attr(miri, ignore = "pipe, sigaction and kill are foreign calls Miri cannot run")]
    fn a_signal_reaches_the_handler() {
        let (tx, rx) = std::sync::mpsc::channel();
        on_stop(Box::new(move |name| tx.send(name).unwrap())).unwrap();
        on_stop(Box::new(|_| panic!("a second install must not run"))).unwrap();
        let status = std::process::Command::new("kill").args(["-HUP", &std::process::id().to_string()]).status().unwrap();
        assert!(status.success());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap(), "SIGHUP");
    }
}
