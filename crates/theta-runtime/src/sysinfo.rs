//! What the machine offers: memory (total and available now) and cores, on every platform theta
//! builds for, without dependencies (each OS through its own system call or file; the calls are in
//! [`crate::os`]).
//!
//! | OS | total | available | cores |
//! |---|---|---|---|
//! | Linux | `/proc/meminfo` `MemTotal`, capped by the tightest cgroup limit on the path to the root | `MemAvailable`, capped by the least cgroup room on that path ([`cgroup_memory`]: v2 each level's `min(memory.max, memory.high)` - (`memory.current` - `inactive_file`), a parent's limit too; v1 `memory.limit_in_bytes` / `hierarchical_memory_limit` - (`usage_in_bytes` - `total_inactive_file`)): a container sees its own limit, its page cache not counted as used | `available_parallelism` (affinity and cgroup CPU quota) |
//! | macOS | `sysctl hw.memsize` | what the kernel gives without swapping ([`mac_available`]): free (with speculative) + purgeable + the file cache above `vm.vm_page_filecache_min` + the other inactive pages x (1 - 1/r) at the compressor's ratio r (at most 2), as far as the compressor stays under 40 % of the RAM in core (`host_statistics64`) | performance cores: `hw.perflevel0.logicalcpu` |
//! | FreeBSD | `sysctl hw.physmem` | `vm.stats.vm.v_free_count` + `v_inactive_count` + `v_cache_count` pages | |
//! | Windows | `GlobalMemoryStatusEx` `ullTotalPhys` | `ullAvailPhys` | |
//! | other | None | None | |
//!
//! Estimates before a solve (how much memory a tree may take, how many jobs fit) should use
//! [`available_memory`], not [`total_memory`]: other programs and the OS's file cache are already
//! in the total. Values are bytes.

/// Physical memory of the machine (or the container's limit on Linux, when lower: the tightest cgroup limit on the
/// path to the root, [`cgroup_memory`]), in bytes.
pub fn total_memory() -> Option<u64> {
    let total = os::total();
    #[cfg(target_os = "linux")]
    {
        if let (Some(t), Some(cg)) = (total, os::cgroup()) {
            return Some(t.min(cg.limit));
        }
    }
    total
}

/// Memory that can be used now without swapping, in bytes.
pub fn available_memory() -> Option<u64> {
    let available = os::available();
    #[cfg(target_os = "linux")]
    {
        if let Some(cg) = os::cgroup() {
            return Some(available.map_or(cg.room, |a| a.min(cg.room)));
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

/// Pages macOS can give a new allocation without swapping (2026-12-18; the owner: compressing other programs' idle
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

/// The 1-minute load average of the machine (Unix's; on Windows the processors' busy time, averaged the same way; None elsewhere): about how many cores other work keeps busy
/// when this process is idle.
pub fn load_average() -> Option<f64> {
    crate::os::load_average()
}

/// What other programs add to the load: the load average less this process's own share of it, kept from the CPU time it used since the last
/// look. A calibration is busy itself, so the load average alone calls every machine busy after a minute of it (an M3 Pro, 2026-12-25).
pub struct OthersLoad {
    at: std::time::Instant,
    cpu: f64,
    own: f64,
}

impl OthersLoad {
    /// Before the work whose load is to be left out. `own`: what is in the average already and is not others' either (a calibration that
    /// just ended), as [`OthersLoad::own`] gives it.
    pub fn start(own: f64) -> OthersLoad {
        OthersLoad { at: std::time::Instant::now(), cpu: process_cpu_seconds(), own }
    }

    /// This process's own part of the load average now.
    pub fn own(&mut self) -> f64 {
        let (at, cpu) = (std::time::Instant::now(), process_cpu_seconds());
        self.own = own_load(self.own, cpu - self.cpu, (at - self.at).as_secs_f64());
        (self.at, self.cpu) = (at, cpu);
        self.own
    }

    /// Cores other programs keep busy, by the 1-minute load average. None where the system gives none.
    pub fn now(&mut self) -> Option<f64> {
        let own = self.own();
        load_average().map(|l| (l - own).max(0.0))
    }
}

/// A 1-minute load average made of the processors' busy time, where the system keeps none (Windows).
pub struct BusyAverage {
    at: std::time::Instant,
    busy: f64,
    /// Processors busy, averaged with a time constant of a minute.
    pub load: f64,
}

impl BusyAverage {
    /// From two looks (`busy`: seconds all processors were busy until then): the average starts at what they show.
    pub fn between(from: std::time::Instant, busy_from: f64, at: std::time::Instant, busy: f64) -> BusyAverage {
        let seconds = (at - from).as_secs_f64();
        BusyAverage { at, busy, load: if seconds > 0.0 { ((busy - busy_from) / seconds).max(0.0) } else { 0.0 } }
    }

    /// Another look.
    pub fn look(&mut self, at: std::time::Instant, busy: f64) {
        self.load = own_load(self.load, (busy - self.busy).max(0.0), (at - self.at).as_secs_f64());
        (self.at, self.busy) = (at, busy);
    }
}

/// What is left of `own` in the 1-minute load average `seconds` later.
pub fn faded_load(own: f64, seconds: f64) -> f64 {
    own_load(own, 0.0, seconds)
}

/// This process's part of the 1-minute load average after `seconds` in which it used `cpu` seconds of CPU time: the average forgets with a
/// time constant of a minute.
fn own_load(own: f64, cpu: f64, seconds: f64) -> f64 {
    if seconds <= 0.0 {
        return own;
    }
    let keep = (-seconds / 60.0).exp();
    own * keep + cpu / seconds * (1.0 - keep)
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

/// The GPU's core count where the system tells it (Apple silicon, from [`gpu`]'s text). Read once a process.
pub fn gpu_cores() -> Option<usize> {
    static CORES: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *CORES.get_or_init(|| gpu().as_deref().and_then(cores_in))
}

/// The core count in [`gpu`]'s text ("Apple M3 Pro, 14 cores").
fn cores_in(gpu: &str) -> Option<usize> {
    gpu.rsplit_once(", ")?.1.strip_suffix(" cores")?.parse().ok().filter(|&n| n > 0)
}

/// A GPU found in the machine's hardware, usable or not (2026-12-19: a cloud machine had an NVIDIA L4 with driver
/// 595.112.13 but no Vulkan driver, so wgpu found no adapter and every GPU solve silently ran on the CPU).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuHardware {
    /// "NVIDIA", "AMD", "Intel", "Apple" or "other".
    pub vendor: &'static str,
    pub name: String,
    pub driver: Option<String>,
}

/// The vendor of a PCI vendor id (`/sys/class/drm/card*/device/vendor`).
pub fn gpu_vendor(pci_id: u32) -> Option<&'static str> {
    match pci_id {
        0x10de => Some("NVIDIA"),
        0x1002 | 0x1022 => Some("AMD"),
        0x8086 => Some("Intel"),
        _ => None,
    }
}

/// The NVIDIA kernel driver's version from `/proc/driver/nvidia/version` ("NVRM version: NVIDIA UNIX x86_64 Kernel
/// Module  595.112.13  ...").
pub fn parse_nvidia_version(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("NVRM version"))?;
    line.split_whitespace().find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()) && w.contains('.')).map(str::to_string)
}

/// A display device on the PCI bus.
#[derive(Clone, Debug, PartialEq)]
pub struct PciCard {
    pub vendor_id: u32,
    pub device_id: u32,
    /// "0000:01:00.0".
    pub slot: String,
    /// "NVIDIA GeForce RTX 4090" where NVIDIA's driver says it, else "AMD GPU at 0000:03:00.0".
    pub name: String,
}

/// NVIDIA's, AMD's and Intel's GPUs on this machine's PCI bus, whatever drivers there are: a few small files, no program started. A
/// container sees its host's. Empty off Linux.
pub fn pci_cards() -> Vec<PciCard> {
    if cfg!(target_os = "linux") {
        pci_cards_in(std::path::Path::new("/sys/bus/pci/devices"), std::path::Path::new("/proc/driver/nvidia/gpus"))
    } else {
        Vec::new()
    }
}

/// [`pci_cards`] of a `/sys/bus/pci/devices` and a `/proc/driver/nvidia/gpus`. Without a card handed to a virtual machine.
fn pci_cards_in(devices: &std::path::Path, nvidia: &std::path::Path) -> Vec<PciCard> {
    let mut out: Vec<PciCard> = std::fs::read_dir(devices)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let hex = |file: &str| {
                let text = std::fs::read_to_string(e.path().join(file)).ok()?;
                u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
            };
            // Class 0x03: display (VGA, 3D, other).
            let vendor = gpu_vendor(hex("vendor")?).filter(|_| hex("class").is_some_and(|c| c >> 16 == 3))?;
            let driver = std::fs::read_link(e.path().join("driver")).ok();
            if driver.is_some_and(|d| d.ends_with("vfio-pci") || d.ends_with("pci-stub")) {
                return None;
            }
            let slot = e.file_name().to_string_lossy().to_string();
            let model = std::fs::read_to_string(nvidia.join(&slot).join("information")).ok().and_then(|t| {
                let line = t.lines().find_map(|l| l.strip_prefix("Model:"))?;
                Some(line.trim().to_string()).filter(|m| !m.is_empty())
            });
            let name = model.unwrap_or_else(|| format!("{vendor} GPU at {slot}"));
            Some(PciCard { vendor_id: hex("vendor")?, device_id: hex("device")?, slot, name })
        })
        .collect();
    out.sort_by(|a, b| a.slot.cmp(&b.slot));
    out
}

/// The GPUs in the machine, found without a GPU API (so also when no driver theta can use is installed): Linux from
/// `nvidia-smi`, `/proc/driver/nvidia/version` and `/sys/class/drm` (vendor ids), names from `lspci` where present;
/// macOS the Apple GPU (I/O registry); Windows the video controllers (`wmic`, else PowerShell). Spawns programs: call it
/// when tuning or explaining, not per solve.
pub fn gpu_hardware() -> Vec<GpuHardware> {
    #[allow(unused_mut)]
    let mut out: Vec<GpuHardware> = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(g) = gpu() {
        out.push(GpuHardware { vendor: "Apple", name: g, driver: None });
    }
    #[cfg(target_os = "linux")]
    {
        let run = |cmd: &str, args: &[&str]| {
            std::process::Command::new(cmd).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        };
        let nv_driver = std::fs::read_to_string("/proc/driver/nvidia/version").ok().and_then(|t| parse_nvidia_version(&t));
        if let Some(t) = run("nvidia-smi", &["--query-gpu=name,driver_version", "--format=csv,noheader"]) {
            for l in t.lines().filter(|l| !l.trim().is_empty()) {
                let mut it = l.split(',').map(str::trim);
                let name = it.next().unwrap_or("NVIDIA GPU").to_string();
                out.push(GpuHardware { vendor: "NVIDIA", name, driver: it.next().map(str::to_string).or_else(|| nv_driver.clone()) });
            }
        }
        // Display devices by vendor id; NVIDIA ones already named by nvidia-smi are not repeated.
        let lspci = run("lspci", &["-mm"]).unwrap_or_default();
        let mut seen = std::collections::BTreeSet::new();
        if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if !n.starts_with("card") || n.contains('-') {
                    continue;
                }
                let dev = e.path().join("device");
                let Some(id) = std::fs::read_to_string(dev.join("vendor")).ok().and_then(|v| u32::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()) else { continue };
                let Some(vendor) = gpu_vendor(id) else { continue };
                let slot = std::fs::canonicalize(&dev).ok().and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string())).unwrap_or(n.clone());
                if !seen.insert(slot.clone()) || (vendor == "NVIDIA" && out.iter().any(|g| g.vendor == "NVIDIA")) {
                    continue;
                }
                let short = slot.trim_start_matches("0000:").to_string();
                let name = lspci.lines().find(|l| l.starts_with(&short)).map(|l| l.split('"').filter(|x| !x.trim().is_empty()).skip(2).take(2).collect::<Vec<_>>().join(" "))
                    .filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{vendor} GPU"));
                out.push(GpuHardware { vendor, name, driver: if vendor == "NVIDIA" { nv_driver.clone() } else { None } });
            }
        }
        if out.is_empty() {
            if let Some(d) = nv_driver {
                out.push(GpuHardware { vendor: "NVIDIA", name: "NVIDIA GPU".into(), driver: Some(d) });
            }
        }
    }
    #[cfg(windows)]
    {
        // `wmic` is gone from Windows 11 24H2 and Server 2025 on (an optional feature there): PowerShell answers the same
        // question, in the same `node,driver,name` lines; it takes about a second to start, so only where wmic is missing.
        let list = program_text("wmic", &["path", "win32_VideoController", "get", "name,driverversion", "/format:csv"])
            .map(|t| parse_video_controllers(&t))
            .filter(|l| !l.is_empty());
        out.extend(list.unwrap_or_else(|| controllers_from_powershell().map(|t| parse_video_controllers(&t)).unwrap_or_default()));
    }
    out
}

/// What a program that ends well prints.
#[cfg(windows)]
fn program_text(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(windows)]
fn controllers_from_powershell() -> Option<String> {
    let query = "Get-CimInstance Win32_VideoController | ForEach-Object { 'pc,' + $_.DriverVersion + ',' + $_.Name }";
    program_text("powershell", &["-NoProfile", "-NonInteractive", "-Command", query])
}

/// Windows' display adapters from lines `node,driver version,name` (wmic's CSV, whose lines end in `\r\r\n` and whose
/// first is a header; PowerShell's of [`gpu_hardware`]), without its own software ones.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_video_controllers(text: &str) -> Vec<GpuHardware> {
    let mut out = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.trim().splitn(3, ',').collect();
        let [_, driver, name] = f[..] else { continue };
        let low = name.to_ascii_lowercase();
        if name.is_empty() || low == "name" || low.contains("basic render") || low.contains("basic display") {
            continue;
        }
        let vendor = if low.contains("nvidia") { "NVIDIA" } else if low.contains("amd") || low.contains("radeon") { "AMD" } else if low.contains("intel") { "Intel" } else { "other" };
        out.push(GpuHardware { vendor, name: name.to_string(), driver: Some(driver.to_string()).filter(|d| !d.is_empty()) });
    }
    out
}

/// `MemTotal` and `MemAvailable` (`MemFree` where a kernel from before 2014 has no such line) of a `/proc/meminfo` text, in bytes.
pub fn parse_meminfo(text: &str) -> (Option<u64>, Option<u64>) {
    let field = |name: &str| {
        text.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
            Some(kb * 1024)
        })
    };
    (field("MemTotal"), field("MemAvailable").or_else(|| field("MemFree")))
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

/// A cgroup's memory as theta counts it: the tightest limit on the way to the root and the least room under any
/// of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CgroupMemory {
    /// The tightest limit (bytes) of this process's cgroup and its ancestors: what `total_memory` reports.
    pub limit: u64,
    /// The least `limit - (usage - reclaimable file cache)` along the same path: what a new allocation can take
    /// before some cgroup on the way reclaims hard or kills.
    pub room: u64,
}

/// A `memory.stat` field (bytes), e.g. `inactive_file` (v2) or `total_inactive_file` (v1).
pub fn parse_memory_stat(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once(' ')?;
        (k == key).then(|| v.trim().parse().ok()).flatten()
    })
}

/// The reclaimable file cache of a cgroup's `memory.stat`, bytes: v2 `inactive_file`, v1 `total_inactive_file`
/// (the group and its children, as `memory.usage_in_bytes` counts them; `inactive_file` without children).
///
/// The rule is Kubernetes' (the kubelet's working set, by which it evicts a pod: usage - inactive file pages) and
/// cAdvisor's, also what `docker stats` subtracts: inactive file pages are clean cache the kernel drops before
/// anything else when the group nears its limit. Active file pages are not counted: they were used lately (often
/// the program's own binary and mapped files), the kernel reclaims them only after demoting them to the inactive
/// list, and the kubelet would evict the pod at a working set that counted them as free. `/proc/meminfo`'s
/// `MemAvailable` counts the active ones too (all file pages less a low-watermark floor), so outside a cgroup limit
/// theta still follows the kernel there; inside one it stays on the side the container's manager enforces.
pub fn cgroup_reclaimable(stat: &str) -> u64 {
    parse_memory_stat(stat, "total_inactive_file").or_else(|| parse_memory_stat(stat, "inactive_file")).unwrap_or(0)
}

/// This process's cgroup memory from `/proc/self/cgroup` (`proc_cgroup`) and a reader of files under
/// `/sys/fs/cgroup` (`read("memory.max")` style paths relative to that mount, e.g. `"a/b/memory.max"`; `""` is the
/// mount itself). None when no cgroup on the path has a limit.
///
/// cgroup v2 (the line `0::/PATH`): every directory from `PATH` up to the mount counts (a limit set on a parent,
/// such as a systemd slice or a container's outer group, binds the children although the leaf's `memory.max` says
/// `max`); each level's limit is the lower of `memory.max` and `memory.high` (above `memory.high` the kernel
/// throttles the group and reclaims hard, which a solver feels as a stall), and its room is that limit less
/// `memory.current` less the level's reclaimable cache ([`cgroup_reclaimable`]). A level without a `memory.max`
/// file (the root cgroup, or the controller not enabled there) is skipped. When `PATH` does not exist under the
/// mount (a container with its own cgroup namespace mounts its group at the root, while `/proc/self/cgroup` may
/// still name the host's path), only the mount itself is read.
///
/// cgroup v1 (a line naming the `memory` controller): the group's `memory.limit_in_bytes`, lowered to
/// `hierarchical_memory_limit` from its `memory.stat` (the kernel's own tightest limit of the hierarchy), and
/// `memory.usage_in_bytes` less `total_inactive_file`; at `memory/PATH`, else at `memory/` (inside a container the
/// path is usually `/` and the files are at the root). v1 gives no ancestor's usage, so the room is the group's own.
pub fn cgroup_memory(proc_cgroup: &str, read: impl Fn(&str) -> Option<String>) -> Option<CgroupMemory> {
    let join = |dir: &str, file: &str| if dir.is_empty() { file.to_string() } else { format!("{dir}/{file}") };
    for line in proc_cgroup.lines() {
        let mut parts = line.splitn(3, ':');
        let (Some(_), Some(controllers), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let path = path.trim().trim_matches('/');
        if controllers.is_empty() {
            // cgroup v2: the leaf, then each parent, up to the mount.
            let mut dir = path.to_string();
            if !dir.is_empty() && read(&join(&dir, "cgroup.controllers")).is_none() && read(&join(&dir, "memory.current")).is_none() {
                dir.clear();
            }
            let mut best: Option<CgroupMemory> = None;
            loop {
                if let Some(max) = read(&join(&dir, "memory.max")) {
                    let high = read(&join(&dir, "memory.high")).and_then(|t| parse_cgroup_limit(&t));
                    let limit = match (parse_cgroup_limit(&max), high) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    };
                    let used = read(&join(&dir, "memory.current")).and_then(|t| t.trim().parse::<u64>().ok());
                    if let (Some(limit), Some(used)) = (limit, used) {
                        let cache = read(&join(&dir, "memory.stat")).map_or(0, |t| cgroup_reclaimable(&t));
                        let room = limit.saturating_sub(used.saturating_sub(cache));
                        best = Some(match best {
                            Some(b) => CgroupMemory { limit: b.limit.min(limit), room: b.room.min(room) },
                            None => CgroupMemory { limit, room },
                        });
                    }
                }
                if dir.is_empty() {
                    break;
                }
                dir = dir.rsplit_once('/').map_or(String::new(), |(parent, _)| parent.to_string());
            }
            if best.is_some() {
                return best;
            }
            // No limit on the unified hierarchy (or a hybrid system whose memory controller is v1): the other lines.
            continue;
        }
        if controllers.split(',').any(|c| c == "memory") {
            let own = if path.is_empty() { "memory".to_string() } else { format!("memory/{path}") };
            for dir in [own, "memory".to_string()] {
                let Some(text) = read(&join(&dir, "memory.limit_in_bytes")) else { continue };
                let stat = read(&join(&dir, "memory.stat")).unwrap_or_default();
                let limit = match (parse_cgroup_limit(&text), parse_memory_stat(&stat, "hierarchical_memory_limit").and_then(|l| parse_cgroup_limit(&l.to_string()))) {
                    (Some(a), Some(b)) => a.min(b),
                    (a, b) => a.or(b)?,
                };
                let used: u64 = read(&join(&dir, "memory.usage_in_bytes"))?.trim().parse().ok()?;
                let room = limit.saturating_sub(used.saturating_sub(cgroup_reclaimable(&stat)));
                return Some(CgroupMemory { limit, room });
            }
        }
    }
    None
}

use crate::os::platform as os;

#[cfg(test)]
mod tests {
    /// PowerShell gives the lines the parser reads, on a machine with or without `wmic` (every Windows has an adapter, if
    /// only its own basic one, which the parser leaves out).
    #[cfg(windows)]
    #[test]
    fn powershell_names_the_display_adapters() {
        let text = controllers_from_powershell().expect("powershell answers");
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        assert!(!lines.is_empty() && lines.iter().all(|l| l.starts_with("pc,") && l.splitn(3, ',').nth(2).is_some_and(|n| !n.is_empty())), "{text:?}");
        eprintln!("adapters: {lines:?}, read as {:?}", parse_video_controllers(&text).iter().map(|g| g.name.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn windows_display_adapters() {
        let wmic = "\r\r\nNode,DriverVersion,Name\r\r\nPC,32.0.15.6614,NVIDIA GeForce RTX 4090\r\r\nPC,10.0.26100.1,Microsoft Basic Render Driver\r\r\n";
        let shell = "pc,31.0.101.5186,Intel(R) UHD Graphics, 770\r\npc,,AMD Radeon RX 7900\r\n";
        let seen = |t: &str| parse_video_controllers(t).into_iter().map(|g| (g.vendor, g.name, g.driver)).collect::<Vec<_>>();
        assert_eq!(seen(wmic), [("NVIDIA", "NVIDIA GeForce RTX 4090".to_string(), Some("32.0.15.6614".to_string()))]);
        assert_eq!(seen(shell), [
            ("Intel", "Intel(R) UHD Graphics, 770".to_string(), Some("31.0.101.5186".to_string())),
            ("AMD", "AMD Radeon RX 7900".to_string(), None),
        ]);
        assert!(seen("").is_empty());
    }

    #[test]
    fn gpu_vendor_ids_and_nvidia_driver_versions() {
        assert_eq!(super::gpu_vendor(0x10de), Some("NVIDIA"));
        assert_eq!(super::gpu_vendor(0x1002), Some("AMD"));
        assert_eq!(super::gpu_vendor(0x8086), Some("Intel"));
        assert_eq!(super::gpu_vendor(0x1234), None);
        let t = "NVRM version: NVIDIA UNIX x86_64 Kernel Module  595.112.13  Wed Nov 12 00:00:00 UTC 2026\nGCC version:  gcc 13";
        assert_eq!(super::parse_nvidia_version(t).as_deref(), Some("595.112.13"));
        assert_eq!(super::parse_nvidia_version("nothing"), None);
    }

    #[test]
    fn gpu_core_count_from_the_gpus_text() {
        assert_eq!(super::cores_in("Apple M3 Pro, 14 cores"), Some(14));
        assert_eq!(super::cores_in("Apple M2"), None);
        assert_eq!(super::cores_in("Apple M9, 0 cores"), None);
    }

    use super::*;

    /// Eleven threads for ten minutes are the whole load of 11; after a minute's rest e^-1 of it is left; a first minute counts 1 - e^-1.
    #[test]
    fn a_process_knows_its_own_load() {
        assert!((own_load(0.0, 11.0 * 600.0, 600.0) - 11.0).abs() < 0.01);
        assert!((own_load(11.0, 0.0, 60.0) - 11.0 * (-1.0f64).exp()).abs() < 1e-9);
        assert!((own_load(0.0, 60.0, 60.0) - (1.0 - (-1.0f64).exp())).abs() < 1e-9);
        assert_eq!(own_load(3.0, 1.0, 0.0), 3.0);
        // The average made of busy time: starts at the first two looks, then forgets as the load average does.
        let start = std::time::Instant::now();
        let after = |s: f64| start + std::time::Duration::from_secs_f64(s);
        let mut a = BusyAverage::between(start, 100.0, after(0.25), 101.0);
        assert!((a.load - 4.0).abs() < 1e-9);
        a.look(after(0.25), 101.0);
        assert!((a.load - 4.0).abs() < 1e-9, "two looks at once");
        a.look(after(60.25), 101.0);
        assert!((a.load - 4.0 * (-1.0f64).exp()).abs() < 1e-6);
        a.look(after(1260.25), 101.0 + 1200.0 * 2.0);
        assert!((a.load - 2.0).abs() < 1e-3);
    }

    #[test]
    fn meminfo() {
        let text = "MemTotal:       16303428 kB\nMemFree:         1234 kB\nMemAvailable:    8151714 kB\n";
        assert_eq!(parse_meminfo(text), (Some(16303428 * 1024), Some(8151714 * 1024)));
        assert_eq!(parse_meminfo("MemFree: 1 kB\n"), (None, Some(1024)));
    }

    #[test]
    fn free_memory_of_a_kernel_without_mem_available() {
        assert_eq!(parse_meminfo("MemTotal: 8 kB\nMemFree: 2 kB\nBuffers: 1 kB\n"), (Some(8192), Some(2048)));
        assert_eq!(parse_meminfo("MemTotal: 8 kB\nMemFree: 2 kB\nMemAvailable: 5 kB\n").1, Some(5120));
    }

    #[test]
    fn cgroup_limits() {
        assert_eq!(parse_cgroup_limit("max\n"), None);
        assert_eq!(parse_cgroup_limit("4294967296\n"), Some(4 << 30));
        assert_eq!(parse_cgroup_limit("9223372036854771712\n"), None);
        assert_eq!(parse_cgroup_limit("junk"), None);
    }

    /// A reader over fixture files: (path relative to /sys/fs/cgroup, text).
    fn files(list: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: std::collections::HashMap<String, String> = list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |p: &str| map.get(p).cloned()
    }

    const MB: u64 = 1 << 20;

    /// A v2 `memory.stat` (trimmed from a real one) with the given file cache.
    fn stat_v2(active_file: u64, inactive_file: u64) -> String {
        format!("anon 104857600\nfile {}\nkernel 8388608\nactive_anon 0\ninactive_anon 104857600\nactive_file {active_file}\ninactive_file {inactive_file}\nunevictable 0\n", active_file + inactive_file)
    }

    #[test]
    fn memory_stat_fields() {
        let s = stat_v2(30 * MB, 500 * MB);
        assert_eq!(parse_memory_stat(&s, "inactive_file"), Some(500 * MB));
        assert_eq!(parse_memory_stat(&s, "active_file"), Some(30 * MB));
        assert_eq!(parse_memory_stat(&s, "file"), Some(530 * MB));
        assert_eq!(parse_memory_stat(&s, "inactive"), None);
        assert_eq!(cgroup_reclaimable(&s), 500 * MB);
        // v1: the hierarchical total wins over the group's own.
        let v1 = "cache 10\ninactive_file 100\nhierarchical_memory_limit 2147483648\ntotal_inactive_file 300\n";
        assert_eq!(cgroup_reclaimable(v1), 300);
        assert_eq!(cgroup_reclaimable("rss 5\n"), 0);
    }

    /// cgroup v2, limit on the leaf: the page cache in memory.current does not count against the room (Docker
    /// `--memory 2g` after reading a 1.5 GB file: memory.current 1.7 GB, 1.5 GB of it inactive file pages).
    #[test]
    fn cgroup_v2_leaf_limit_without_page_cache() {
        let read = files(&[
            ("cgroup.controllers", "cpuset cpu io memory pids\n"),
            ("memory.max", "2147483648\n"),
            ("memory.high", "max\n"),
            ("memory.current", &(1740 * MB).to_string()),
            ("memory.stat", &stat_v2(40 * MB, 1500 * MB)),
        ]);
        let cg = cgroup_memory("0::/\n", &read).unwrap();
        assert_eq!(cg.limit, 2048 * MB);
        // 2048 - (1740 - 1500): the old reading (limit - current) gave 308 MB.
        assert_eq!(cg.room, 2048 * MB - 240 * MB);
        // No memory.stat: the old rule.
        let bare = files(&[("memory.max", "2147483648\n"), ("memory.current", &(1740 * MB).to_string())]);
        assert_eq!(cgroup_memory("0::/\n", bare).unwrap().room, 308 * MB);
        // Cache larger than the usage figure (counted at different moments): never more room than the limit.
        let odd = files(&[("memory.max", "1048576\n"), ("memory.current", "100\n"), ("memory.stat", "inactive_file 4096\n")]);
        assert_eq!(cgroup_memory("0::/\n", odd).unwrap(), CgroupMemory { limit: 1 << 20, room: 1 << 20 });
    }

    /// cgroup v2, limit on a parent (a systemd slice with MemoryMax=4G, the service's own memory.max "max"): the
    /// walk finds it, and the tightest room may come from another level than the tightest limit.
    #[test]
    fn cgroup_v2_parent_limit() {
        let leaf = "user.slice/user-1000.slice/app.service";
        let read = files(&[
            ("user.slice/user-1000.slice/app.service/cgroup.controllers", "memory pids\n"),
            ("user.slice/user-1000.slice/app.service/memory.max", "max\n"),
            ("user.slice/user-1000.slice/app.service/memory.high", "max\n"),
            ("user.slice/user-1000.slice/app.service/memory.current", &(300 * MB).to_string()),
            ("user.slice/user-1000.slice/app.service/memory.stat", &stat_v2(0, 100 * MB)),
            // The user's slice: 4 GB, 3.5 GB used by its other services, 0.5 GB of that cache.
            ("user.slice/user-1000.slice/memory.max", &(4096 * MB).to_string()),
            ("user.slice/user-1000.slice/memory.current", &(3584 * MB).to_string()),
            ("user.slice/user-1000.slice/memory.stat", &stat_v2(200 * MB, 512 * MB)),
            // user.slice: 6 GB max but memory.high at 5 GB, 3.6 GB used.
            ("user.slice/memory.max", &(6144 * MB).to_string()),
            ("user.slice/memory.high", &(5120 * MB).to_string()),
            ("user.slice/memory.current", &(3686 * MB).to_string()),
            ("user.slice/memory.stat", &stat_v2(0, 512 * MB)),
            // The root cgroup has no memory.max.
            ("memory.current", "1\n"),
        ]);
        let cg = cgroup_memory(&format!("0::/{leaf}\n"), &read).unwrap();
        assert_eq!(cg.limit, 4096 * MB);
        assert_eq!(cg.room, 4096 * MB - (3584 - 512) * MB);
        // A tighter room higher up (user.slice nearly full) wins although its limit is looser.
        let mut list = vec![
            ("user.slice/user-1000.slice/app.service/cgroup.controllers".to_string(), "memory\n".to_string()),
            ("user.slice/user-1000.slice/app.service/memory.max".to_string(), "max\n".to_string()),
            ("user.slice/user-1000.slice/app.service/memory.current".to_string(), "1\n".to_string()),
            ("user.slice/user-1000.slice/memory.max".to_string(), (4096 * MB).to_string()),
            ("user.slice/user-1000.slice/memory.current".to_string(), (1024 * MB).to_string()),
            ("user.slice/memory.max".to_string(), (6144 * MB).to_string()),
            ("user.slice/memory.current".to_string(), (5900 * MB).to_string()),
        ];
        let refs: Vec<(&str, &str)> = list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let cg = cgroup_memory(&format!("0::/{leaf}\n"), files(&refs)).unwrap();
        assert_eq!(cg, CgroupMemory { limit: 4096 * MB, room: 244 * MB });
        // No limit anywhere: None (the plain MemAvailable reading stands).
        list.retain(|(k, _)| !k.ends_with("memory.max") || k.contains("app.service"));
        let refs: Vec<(&str, &str)> = list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(cgroup_memory(&format!("0::/{leaf}\n"), files(&refs)), None);
    }

    /// A container with its own cgroup namespace: /proc/self/cgroup may name a path the mount does not have; the
    /// mount's own files are the container's group.
    #[test]
    fn cgroup_v2_namespace_falls_back_to_the_mount() {
        let read = files(&[
            ("cgroup.controllers", "memory\n"),
            ("memory.max", &(1024 * MB).to_string()),
            ("memory.current", &(600 * MB).to_string()),
            ("memory.stat", &stat_v2(0, 200 * MB)),
        ]);
        let cg = cgroup_memory("0::/system.slice/docker-abc.scope\n", read).unwrap();
        assert_eq!(cg, CgroupMemory { limit: 1024 * MB, room: 624 * MB });
    }

    /// cgroup v1: the hierarchical limit (set on a parent) binds, and total_inactive_file is subtracted; a hybrid
    /// system's empty unified line does not hide the v1 memory controller.
    #[test]
    fn cgroup_v1_limits_and_cache() {
        let unlimited = "9223372036854771712\n";
        let stat = format!("cache 1073741824\nrss 209715200\nhierarchical_memory_limit {}\ninactive_file 10\ntotal_inactive_file {}\n", 3072 * MB, 900 * MB);
        let read = files(&[
            ("memory/docker/abc/memory.limit_in_bytes", unlimited),
            ("memory/docker/abc/memory.usage_in_bytes", &(1300 * MB).to_string()),
            ("memory/docker/abc/memory.stat", &stat),
        ]);
        let groups = "12:pids:/docker/abc\n4:memory:/docker/abc\n1:name=systemd:/docker/abc\n0::/docker/abc\n";
        let cg = cgroup_memory(groups, &read).unwrap();
        assert_eq!(cg, CgroupMemory { limit: 3072 * MB, room: (3072 - 400) * MB });
        // The unified line first (hybrid), with nothing under it: the v1 line still counts.
        let hybrid = "0::/docker/abc\n4:memory:/docker/abc\n";
        assert_eq!(cgroup_memory(hybrid, &read), Some(cg));
        // Inside the container the path is "/" and the files are at the controller's root.
        let inside = files(&[
            ("memory/memory.limit_in_bytes", &(2048 * MB).to_string()),
            ("memory/memory.usage_in_bytes", &(1024 * MB).to_string()),
            ("memory/memory.stat", "total_inactive_file 524288000\nhierarchical_memory_limit 9223372036854771712\n"),
        ]);
        assert_eq!(cgroup_memory("4:memory:/\n", inside), Some(CgroupMemory { limit: 2048 * MB, room: (2048 - 1024 + 500) * MB }));
        // No limit at all.
        let none = files(&[("memory/memory.limit_in_bytes", unlimited), ("memory/memory.usage_in_bytes", "5\n")]);
        assert_eq!(cgroup_memory("4:memory:/\n", none), None);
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

    /// The cards of a made-up bus: GPUs by class and vendor, NVIDIA's name from its driver, none that belongs to a virtual machine.
    #[cfg(target_os = "linux")] // (the bus is Linux', and its names have colons)
    #[test]
    fn pci_cards_of_a_made_up_bus() {
        let d = crate::tempdir::TempDir::new("pci");
        let (bus, nvidia) = (d.path().join("devices"), d.path().join("gpus"));
        let add = |slot: &str, class: &str, vendor: &str, device: &str, driver: &str| {
            let p = bus.join(slot);
            std::fs::create_dir_all(&p).unwrap();
            for (file, text) in [("class", class), ("vendor", vendor), ("device", device)] {
                std::fs::write(p.join(file), format!("{text}\n")).unwrap();
            }
            if !driver.is_empty() {
                std::os::unix::fs::symlink(d.path().join(driver), p.join("driver")).unwrap();
            }
        };
        add("0000:01:00.0", "0x030000", "0x10de", "0x2684", "nvidia");
        add("0000:01:00.1", "0x040300", "0x10de", "0x22ba", "snd_hda_intel");
        add("0000:00:02.0", "0x030000", "0x8086", "0x4680", "i915");
        add("0000:03:00.0", "0x030000", "0x1002", "0x73bf", "vfio-pci");
        add("0000:04:00.0", "0x030000", "0x1a03", "0x2000", "ast");
        add("0000:05:00.0", "0x038000", "0x1002", "0x744c", "");
        std::fs::create_dir_all(nvidia.join("0000:01:00.0")).unwrap();
        std::fs::write(nvidia.join("0000:01:00.0/information"), "Model: \t\t NVIDIA GeForce RTX 4090\nIRQ: 5\n").unwrap();
        let found: Vec<_> = pci_cards_in(&bus, &nvidia).into_iter().map(|c| (c.vendor_id, c.device_id, c.name)).collect();
        let want = [(0x8086, 0x4680, "Intel GPU at 0000:00:02.0"), (0x10de, 0x2684, "NVIDIA GeForce RTX 4090"), (0x1002, 0x744c, "AMD GPU at 0000:05:00.0")];
        assert_eq!(found, want.map(|(v, d, n)| (v, d, n.to_string())));
        assert!(pci_cards_in(&d.path().join("none"), &nvidia).is_empty());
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
