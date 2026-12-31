//! Every `THETA_` variable Theta reads: one table ([`TABLE`]), one row each, and the only place that reads them (scripts/check-repeats.sh).
//!
//! A row says the type, the values, who it is for, when it is read and what happens without it. A read gives the typed value, or None where the
//! variable is not set, is empty or says "auto". A value nobody knows is never taken for the default: a program refuses it at its start
//! ([`start`]) with those there are, and code that runs without a program (a test, an example) stops at the read. A `THETA_` name that is in no row
//! is told once, at the start: a typo, or a script's own. docs/reference/environment.md is made from the table ([`markdown`]).
//!
//! Not here: what the build puts in (`env!`), the names scripts, examples and tests/ have for themselves, and other programs' (`HF_TOKEN`).

use crate::error::{Context, Error};
use crate::choice::Choice;
use crate::compat::Compat;
use crate::device::Wanted;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Who a setting is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    /// Tests and the tools that check Theta.
    Test,
    /// Measurements: the other way of an A/B, a tuning by hand.
    Measuring,
}

/// When a variable is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// At the first use; that value stands for the process.
    Once,
    /// At every use (a caller may keep what it made of it).
    Each,
}

/// How a value is read, and the values there are in words.
pub struct Kind<T> {
    read: fn(&OsStr) -> Result<Option<T>, Error>,
    values: fn() -> String,
}

/// A row of the table.
pub struct Var<T: 'static> {
    pub name: &'static str,
    pub who: Who,
    pub when: When,
    /// What happens without it, in words.
    pub default: &'static str,
    pub what: &'static str,
    kind: Kind<T>,
    once: OnceLock<Result<Option<T>, Error>>,
}

impl<T: Clone> Var<T> {
    /// `value` as this variable takes it.
    pub fn read(&self, value: impl AsRef<OsStr>) -> Result<Option<T>, Error> {
        let v = value.as_ref();
        (self.kind.read)(v).context(format_args!("{}={}", self.name, v.to_string_lossy().trim()))
    }

    /// `value` as [`Row::word`] gives it.
    fn word_of(&self, value: impl AsRef<OsStr>) -> Result<Option<String>, Error> {
        let v = value.as_ref();
        Ok(self.read(v)?.map(|_| v.to_string_lossy().trim().to_ascii_lowercase()).filter(|w| w != "0"))
    }

    fn now(&self) -> Result<Option<T>, Error> {
        std::env::var_os(self.name).map_or(Ok(None), |v| self.read(v))
    }

    /// The value, for a caller that hands an error on.
    pub fn asked(&self) -> Result<Option<T>, Error> {
        match self.when {
            When::Once => self.once.get_or_init(|| self.now()).clone(),
            When::Each => self.now(),
        }
    }

    /// The value; None: not set. (No program gets as far with a value that cannot be read: [`start`].)
    pub fn get(&self) -> Option<T> {
        self.asked().unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn or(&self, default: T) -> T {
        self.get().unwrap_or(default)
    }
}

impl Var<bool> {
    /// Turned on; a switch that is off by default.
    pub fn on(&self) -> bool {
        self.or(false)
    }

    /// Turned off; a switch that is on by default.
    pub fn off(&self) -> bool {
        !self.or(true)
    }
}

impl Var<u64> {
    /// A count: 0 is "not set".
    pub fn count(&self) -> Option<usize> {
        self.get().filter(|&n| n > 0).map(|n| n as usize)
    }
}

/// A row, whatever its type.
pub trait Row: Sync {
    fn name(&self) -> &'static str;
    /// Why its value now cannot be read.
    fn check(&self) -> Result<(), Error>;
    /// Its value as a knob of the tuning takes it ([`crate::tuning`]): the number or the word, as it is written; None where it is not set or 0.
    fn word(&self) -> Option<String>;
    /// Its line of the documentation.
    fn line(&self) -> (Who, String);
}

impl<T: Clone + Send + Sync> Row for Var<T> {
    fn name(&self) -> &'static str {
        self.name
    }

    fn check(&self) -> Result<(), Error> {
        self.now().map(|_| ())
    }

    fn word(&self) -> Option<String> {
        std::env::var_os(self.name).and_then(|v| self.word_of(v).unwrap_or_else(|e| panic!("{e}")))
    }

    fn line(&self) -> (Who, String) {
        let when = match self.when {
            When::Once => "once",
            When::Each => "each time",
        };
        (self.who, format!("| `{}` | {} | {} | {} | {when} |", self.name, (self.kind.values)(), self.default, self.what))
    }
}

// ------------------------------------------------------------------ kinds

/// The text; None: empty or "auto".
fn said(v: &OsStr) -> Result<Option<&str>, Error> {
    let t = v.to_str().ok_or("no text")?.trim();
    Ok((!t.is_empty() && !t.eq_ignore_ascii_case("auto")).then_some(t))
}

fn read_switch(v: &OsStr) -> Result<Option<bool>, Error> {
    let Some(t) = said(v)? else { return Ok(None) };
    match t.to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Ok(Some(true)),
        "0" | "off" | "false" | "no" => Ok(Some(false)),
        _ => Err("on (1, true, yes) or off (0, false, no)".into()),
    }
}

fn read_number<T: std::str::FromStr>(v: &OsStr, what: &str, good: fn(&T) -> bool) -> Result<Option<T>, Error> {
    said(v)?.map(|t| t.parse().ok().filter(good).ok_or_else(|| Error::new(what))).transpose()
}

fn read_word<T: Choice>(v: &OsStr) -> Result<Option<T>, Error> {
    said(v)?.map(|t| T::read(&t.to_ascii_lowercase()).map_err(|_| Error::new(T::unknown(t)))).transpose()
}

fn read_path(v: &OsStr) -> Option<PathBuf> {
    (!v.is_empty()).then(|| v.into())
}

const SWITCH: Kind<bool> = Kind { read: read_switch, values: || "`on`, `off` (`1`, `0`)".into() };
/// On whenever the variable is there, whatever it says.
const SET: Kind<bool> = Kind { read: |_| Ok(Some(true)), values: || "set to anything: on".into() };
const WHOLE: Kind<u64> = Kind { read: |v| read_number(v, "a whole number", |_| true), values: || "a whole number".into() };
const NUMBER: Kind<f64> = Kind { read: |v| read_number(v, "a number, 0 or more", |x: &f64| x.is_finite() && *x >= 0.0), values: || "a number".into() };
const DOLLARS: Kind<f64> = Kind { read: |v| read_number(v, "a number from 0 to 100", |x| (0.0..=100.0).contains(x)), values: || "a number from 0 to 100".into() };
const PATH: Kind<PathBuf> = Kind { read: |v| Ok(read_path(v)), values: || "a path".into() };
const TEXT: Kind<String> = Kind { read: |v| Ok(said(v)?.map(str::to_string)), values: || "text".into() };
const TWO: Kind<(usize, usize)> = Kind {
    read: |v| {
        let two = |t: &str| t.split_once(',').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
        said(v)?.map(|t| two(t).ok_or_else(|| Error::new("two whole numbers, `T,F`"))).transpose()
    },
    values: || "two whole numbers, `T,F`".into(),
};
const QUEUE: Kind<ReportQueue> = Kind {
    read: |v| Ok(if v.eq_ignore_ascii_case("off") { Some(ReportQueue::Off) } else { read_path(v).map(ReportQueue::At) }),
    values: || "`off`, or a path".into(),
};
/// (The word its results are named by is one of its values.)
const DITHER: Kind<bool> = Kind { read: |v| if said(v)? == Some("exact") { Ok(Some(true)) } else { read_switch(v) }, values: || "`on`, `off` (`1`, `0`), `exact`: on".into() };

/// One of the words of a [`Choice`].
const fn word<T: Choice>() -> Kind<T> {
    Kind { read: read_word::<T>, values: || T::names().iter().filter(|n| **n != "auto").map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ") }
}

// ------------------------------------------------------------------ choices

/// Enums whose words a variable takes.
macro_rules! choices {
    ($($(#[$doc:meta])* $name:ident { $($(#[$of:meta])* $v:ident = $word:literal),+ $(; $($more:literal = $to:ident),+)? })+) => { $(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($(#[$of])* $v),+ }

        impl Choice for $name {
            const ALL: &'static [Self] = &[$($name::$v),+];
            $(const ALSO: &'static [(&'static str, Self)] = &[$(($more, $name::$to)),+];)?

            fn name(self) -> &'static str {
                match self { $($name::$v => $word),+ }
            }

            fn unknown(_: &str) -> String {
                format!("one of {}", Self::names().join(", "))
            }
        }
    )+ };
}

choices! {
    /// Work done as it was first written, or many pieces side by side: the same bits.
    Way { Classic = "classic", Batched = "batched" }
    /// The device of a report's flops: the CPU workers alone, or a GPU worker beside them.
    BatchDevice { Cpu = "cpu", Both = "both" }
    /// The window of DE-ICM's integral: the paper's whole one, or cut where the smallest stack has nothing left.
    DeicmWindow { Paper = "paper", Cut = "cut" }
    /// The memory estimates: the model's alone, on every system.
    MemoryOverhead { None = "none" }
    /// How the 2-way 16-bit rows round.
    Rounding { Nearest = "nearest", Sums = "strategy", All = "all"; "0" = Nearest, "off" = Nearest, "false" = Nearest, "1" = All, "on" = All, "true" = All }
    /// The memory levers of a compact tree (theta-postflop `CompactLevers`).
    Levers { Off = "off", Trim = "trim", Share = "share", On = "on"; "both" = On }
    /// When a solve looks how exact it is: at every grid point, or not before the predicted target (theta-postflop `check_timing`).
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    CheckTiming { Fixed = "fixed", Predict = "predict" }
    /// The GPU's terminal sums.
    GpuSums { F32 = "f32", Split = "split" }
    /// The arithmetic of FGS on CubeCL.
    FgsPrecision { F64 = "f64", Df = "df" }
    /// Which spots the GPU's tests solve: rivers, one board a kind, or every one.
    TestSpots { Small = "small", Medium = "medium", All = "all" }
    /// The build that runs on x86-64: this one, whatever stands beside it.
    X86Level { Baseline = "baseline"; "v1" = Baseline, "off" = Baseline }
}

/// The GPU kernels asked for by hand. (`Wgsl` is known to be refused with what took its place.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuKernel {
    Metal,
    MetalBf,
    MetalSubtree,
    Cubecl,
    Wgsl,
}

impl Choice for GpuKernel {
    const ALL: &'static [Self] = &[Self::Metal, Self::MetalBf, Self::MetalSubtree, Self::Cubecl, Self::Wgsl];
    const ALSO: &'static [(&'static str, Self)] = &[("wgpu", Self::Wgsl)];

    fn name(self) -> &'static str {
        match self {
            Self::Metal => "metal",
            Self::MetalBf => "metal-bf",
            Self::MetalSubtree => "metal-subtree",
            Self::Cubecl => "cubecl",
            Self::Wgsl => "wgsl",
        }
    }

    fn unknown(_: &str) -> String {
        "not a GPU kernel (metal or cubecl; metal-bf or metal-subtree forces one Metal kernel)".into()
    }
}

/// CubeCL's runtimes. (A build has some of them; `Wgpu` is Vulkan, and refused on a Mac.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CubeclRuntime {
    Cuda,
    Metal,
    Wgpu,
}

impl Choice for CubeclRuntime {
    const ALL: &'static [Self] = &[Self::Cuda, Self::Metal, Self::Wgpu];

    fn name(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::Metal => "metal",
            Self::Wgpu => "wgpu",
        }
    }

    fn unknown(_: &str) -> String {
        "not a runtime of CubeCL (cuda, wgpu: on Vulkan, or on a Mac metal)".into()
    }
}

/// Where the queue of reports is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportQueue {
    Off,
    At(PathBuf),
}

// ------------------------------------------------------------------ the table

macro_rules! table {
    ($($id:ident: $t:ty = $kind:expr, $who:ident, $when:ident, $default:literal, $what:literal;)+) => {
        $(#[doc = $what] pub static $id: Var<$t> = Var {
            name: concat!("THETA_", stringify!($id)), who: Who::$who, when: When::$when, default: $default, what: $what, kind: $kind, once: OnceLock::new(),
        };)+
        /// Every variable Theta reads.
        pub static TABLE: &[&dyn Row] = &[$(&$id),+];
    };
}

table! {
    // Threads and memory. (The knobs of `crate::tuning` keep what they read, THETA_THREADS too.)
    THREADS: u64 = WHOLE, User, Each, "every core", "threads of a call that names none; 0: every core";
    THREADS_MC: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of Monte Carlo before the flop";
    THREADS_NASH: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of the enumerated solver before the flop";
    THREADS_FGS: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of Future Game Simulation";
    THREADS_ICM: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of the ICM of large fields (DE-ICM)";
    THREADS_POSTFLOP: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of the 2-way solver after the flop";
    THREADS_PIO: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of solves with Pio's algorithms";
    THREADS_MULTIWAY: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of the multiway solver after the flop";
    THREADS_REALIZE: u64 = WHOLE, User, Once, "`THETA_THREADS`", "threads of the flop solves of equity realization";
    BATCH_GPU_THREADS: u64 = WHOLE, User, Each, "2", "CPU threads kept for a report's GPU worker";
    MEMORY_MB: f64 = NUMBER, User, Each, "what is available", "the most memory of a solve, in MB; 0: as if not set";
    MEMORY_OVERHEAD: MemoryOverhead = word(), Test, Each, "the system's, as measured", "`none`: memory estimates are the model's alone, the same on every system";
    BUNCHING_EXACT_MB: u64 = WHOLE, User, Each, "2048", "the most memory of exact bunching weights, in MB";
    // Speed.
    TUNE: bool = SWITCH, User, Each, "on", "`off`: no tuning file is read and the machine is never measured";
    TUNING_FILE: PathBuf = PATH, User, Each, "`tuning.json` in the user's settings folder", "the file of this machine's measured settings";
    TUNE_THREADS: u64 = WHOLE, User, Each, "every core", "the most threads a calibration uses";
    TUNE_BUSY: bool = SWITCH, Test, Each, "as measured", "says that other programs keep the machine busy, or don't, instead of looking";
    TUNE_BACKGROUND: crate::tuning_plan::Level = word(), Test, Each, "not set", "set by Theta for the calibration it starts in the background: its profile";
    TUNE_BACKGROUND_WAIT: u64 = WHOLE, User, Each, "600", "seconds a calibration in the background waits for a quiet machine";
    MC_DEAL_BATCH: u64 = WHOLE, Measuring, Once, "1024", "deals a Monte Carlo thread takes at a time";
    FGS_CHUNK: u64 = WHOLE, Measuring, Once, "64", "the most FGS hands a thread takes at a time";
    ICM_LANES: u64 = WHOLE, Measuring, Once, "8", "ICM states valued side by side: 4, 8 or 16";
    DEICM_LANES: u64 = WHOLE, Measuring, Once, "4", "DE-ICM tables worked on side by side: 2, 4 or 8";
    POSTFLOP_SPLIT: u64 = WHOLE, Measuring, Once, "5", "decisions are split over the threads while the board has fewer cards: 4, 5 or 6";
    CHECK_TIMING: CheckTiming = word(), Measuring, Each, "`predict`", "when a solve looks how exact it is: `fixed`, at even distances; `predict`, fewer times where the target is far";
    HEAD_START: bool = SWITCH, Measuring, Each, "on", "`off`: a changed spot starts from nothing, not from the old solve";
    RIVER_PHASES: bool = SWITCH, Measuring, Once, "on", "rivers are walked in phases on the CPU (the same bits)";
    ICM: Way = word(), Measuring, Once, "`batched`", "`classic`: the ICM as first written (the same numbers, slower)";
    ENDS: Way = word(), Measuring, Once, "`batched`", "`classic`: every end of a hand valued by itself (the same numbers, slower)";
    FGS: Way = word(), Measuring, Each, "`batched`", "`classic`: Future Game Simulation as first written (the same numbers, slower)";
    // The rules, and settings that change an answer's last digits.
    COMPAT: Compat = word(), User, Each, "`fixed`", "`hrc`: HRC's bugs are reproduced, to compare with it; the first use decides for the process";
    DEICM_WINDOW: DeicmWindow = word(), Measuring, Once, "`cut`", "`paper`: DE-ICM integrates over the paper's whole window";
    STOCHASTIC_ROUNDING: Rounding = word(), Measuring, Once, "`strategy`", "what rounds by chance in a 2-way solve at 16 bits: nothing, the strategy sums, or everything";
    MULTIWAY_STOCHASTIC: bool = SWITCH, Measuring, Once, "on", "`off`: a multiway solve at 16 bits rounds to the nearest";
    EXACT_DITHER: bool = DITHER, Measuring, Once, "off", "rounding by chance at 16 bits uses every bit of the chance";
    COMPACT_LEVERS: Levers = word(), Measuring, Each, "what the memory needs", "what a compact solve does to be smaller";
    DEAD_RIVERS: bool = SWITCH, Measuring, Each, "by the device", "rivers that differ in a dead card only are solved once";
    // Devices.
    DEVICE: Wanted = word(), User, Once, "`auto`: as measured on this machine", "the device of a solve that names none";
    BATCH_DEVICE: BatchDevice = word(), User, Once, "as measured on this machine", "the device of a report's flops: `both`, a GPU worker beside the CPU's";
    DEVICE_WARNINGS: bool = SWITCH, User, Each, "on", "`off`: nothing is said where a GPU is there and the CPU solved";
    GPU_KERNEL: GpuKernel = word(), User, Each, "metal on a Mac, else cubecl", "the GPU kernels used (`wgsl` was retired and is refused)";
    CUBECL_RUNTIME: CubeclRuntime = word(), User, Each, "the first that starts", "the runtime of the CubeCL kernels (`wgpu`: Vulkan)";
    GPU_ADAPTER: String = TEXT, User, Each, "the best card", "a part of the name of the graphics card to use, on Vulkan";
    GPU_FALLBACK: bool = SWITCH, Test, Each, "off", "a software Vulkan device may be used";
    GPU_SUMS: GpuSums = word(), Measuring, Each, "`split` where the device can", "the GPU's sums at the end of a hand: `split` is required, or `f32`";
    GPU_TIERS: (usize, usize) = TWO, Measuring, Each, "by the device", "the most ends of a GPU unit and the most cost of an upper walk";
    METAL_TIERS: u64 = WHOLE, Measuring, Each, "the GPU's cores", "the workgroups side by side a Metal plan is cut for; 0: cut in one";
    GPU_SUBTREE_UNITS: u64 = WHOLE, Measuring, Each, "by the device", "the number of units a GPU solve is cut into";
    GPU_SUBTREE_NB: u64 = WHOLE, Measuring, Each, "2 where they fit", "1: one set of rows in a CubeCL workgroup";
    GPU3_DF: bool = SWITCH, Measuring, Each, "on", "`off`: the multiway kernel sums in compensated f32, not in double-float";
    GPU3_FUSE: bool = SWITCH, Measuring, Each, "on", "`off`: the multiway kernel launches each depth by itself";
    CUBECL_TG: u64 = WHOLE, Measuring, Each, "by the device", "threads of a CubeCL workgroup";
    CUBECL_PLANE: bool = SWITCH, Measuring, Each, "off", "the CubeCL kernel uses subgroup operations where they are 32 wide";
    CUBECL_CACHE: bool = SWITCH, Measuring, Each, "off", "the CubeCL kernel keeps nodes in workgroup memory";
    CUBECL_FLAT: bool = SWITCH, Measuring, Each, "by the tree's size", "the CubeCL kernel's flat form of the ends";
    CUBECL_UNCHECKED: bool = SWITCH, Measuring, Each, "off", "the CubeCL kernel runs without bounds checks, where that is offered";
    CUBECL_BITS: bool = SWITCH, Test, Each, "by the device", "CubeCL's kernel must give native Metal's bits in the tests";
    MC_GPU_BATCH: u64 = WHOLE, Measuring, Each, "the kernel's", "deals of a Monte Carlo launch on the GPU, 64 or more";
    FGS_PRECISION: FgsPrecision = word(), Measuring, Each, "`f64` where the device has it", "the arithmetic of FGS on CubeCL";
    X86_LEVEL: X86Level = word(), User, Each, "the faster build where it runs", "`baseline`: the build for every x86-64 processor runs";
    X86_UNCHECKED: bool = SWITCH, User, Each, "off", "the x86-64-v3 build runs although the processor (an emulator) does not list what it needs";
    // Folders and files.
    DATA_DIR: PathBuf = PATH, User, Each, "what is built in", "a folder of data files looked in first";
    CACHE: bool = SWITCH, User, Each, "on", "`off`: answers are neither kept nor given again";
    CACHE_DIR: PathBuf = PATH, User, Each, "the system's cache folder", "the folder of everything Theta keeps to be faster";
    CACHE_MB: u64 = WHOLE, User, Each, "2048", "the most disk the kept answers take, in MB";
    TABLE_CACHE: bool = SWITCH, User, Each, "on", "`off`: the tables of the solver before the flop are not kept on disk";
    TABLE_CACHE_DIR: PathBuf = PATH, User, Each, "`tables` in the cache folder", "the folder of those tables";
    MODELS_DIR: PathBuf = PATH, User, Each, "`models` in the user's settings folder", "the folder of the player models";
    PLAY_DIR: PathBuf = PATH, User, Each, "`play` in the cache folder", "the folder of Play's sessions and blueprints";
    SIMS_DIR: PathBuf = PATH, User, Each, "the folder chosen in the app", "the desktop app's folder of solves";
    WORK_DIR: PathBuf = PATH, User, Each, "`theta-work` in the temporary folder", "where the website keeps open hands when it has no folder of its own";
    WEB_DIR: PathBuf = PATH, Test, Each, "the pages built in", "the pages are read from this folder at each request";
    REPORT_QUEUE: ReportQueue = QUEUE, User, Each, "`report_queue.json` in the cache folder", "the file of the queue of reports; `off`: it is not kept";
    LEAFNET: PathBuf = PATH, Measuring, Once, "the one built in", "the net of chip values at the flop";
    LEAFNET_ICM: PathBuf = PATH, Measuring, Once, "the one built in", "the ICM net";
    LEAFNET_TOUR: PathBuf = PATH, Measuring, Once, "the one built in", "the tournament net";
    LEAFNET3: PathBuf = PATH, Measuring, Once, "the one built in", "the three-player net";
    // Limits of what a running program keeps (`crate::registry::setting`: the tuning file's `limits` come after these).
    OPEN_SOLVES_MB: u64 = WHOLE, User, Each, "a quarter of the memory, at least 1024", "memory of the open spots, in MB";
    REPORT_CACHE: u64 = WHOLE, User, Each, "64", "finished reports kept in memory";
    REPORT_CACHE_MB: u64 = WHOLE, User, Each, "256", "memory of the finished reports, in MB";
    PLAY_BLUEPRINTS: u64 = WHOLE, User, Each, "8", "strategies before the flop Play keeps in memory";
    PLAY_LOCK_IDLE_S: u64 = WHOLE, User, Each, "600", "seconds after which Play forgets the lock of a session nobody uses";
    JOBS_KEEP_S: u64 = WHOLE, User, Each, "3600", "seconds a finished job is kept for whoever asks";
    LIVE_SESSIONS: u64 = WHOLE, User, Each, "8", "live sessions open at once";
    LIVE_IDLE_SECONDS: u64 = WHOLE, User, Each, "3600", "seconds after which a live session nobody asks is closed";
    LIVE_MAX_BYTES: u64 = WHOLE, User, Each, "`THETA_LIVE_MEMORY_PERCENT`", "memory of the live sessions together, in bytes; 0: no limit";
    LIVE_MEMORY_PERCENT: u64 = WHOLE, User, Each, "50", "the same as a share of the machine's memory, for the website";
    LIVE_AUTOSAVE_SECONDS: u64 = WHOLE, User, Each, "300", "seconds between two saves of a live session; 0: none";
    // Updates, the website and the desktop app.
    NO_UPDATE_CHECK: bool = SWITCH, User, Each, "off", "Theta does not look for a newer version";
    UPDATE_MANUAL: bool = SWITCH, User, Each, "off", "this copy is updated by hand";
    UPDATE_ROOT: PathBuf = PATH, Test, Each, "the folder the program is in", "the copy an update changes";
    VERSION_URL: String = TEXT, Test, Each, "release.json's", "the address of the version file";
    RELEASE_DIR: PathBuf = PATH, Test, Each, "`~/.theta-release`", "where a release is put together";
    RESTARTED: bool = SET, Test, Each, "not set", "set by Theta for the program it starts after an update";
    DEBUG: bool = SET, Test, Each, "not set", "an internal error is told with its place in the program, and the way of every error (its contexts, places and cause) is printed";
    DESKTOP_ADDR: String = TEXT, Test, Each, "a free port", "set by the desktop app for its restart: the address it had";
    DESKTOP_WORKSPACE: PathBuf = PATH, User, Each, "the user's Theta folder", "the desktop app's folder of files";
    DESKTOP_CONFIG: PathBuf = PATH, Test, Each, "`desktop.json` in the app's settings folder", "the desktop app's settings";
    DESKTOP_LOG: bool = SET, Test, Each, "not set", "the desktop app prints its requests";
    DESKTOP_SCRIPT: PathBuf = PATH, Test, Each, "none", "JavaScript the desktop app's page runs once";
    DESKTOP_PANEL_ANSWERS: PathBuf = PATH, Test, Each, "the system's panels", "answers given in place of the file panels";
    // Data for the nets.
    DATAGEN_LISTS: PathBuf = PATH, Measuring, Each, "none", "the folder of the lists of spots a recipe draws from";
    DATAGEN_MIXES: PathBuf = PATH, Measuring, Once, "those built in", "a file of more recipes";
    DATAGEN_USD_PER_HOUR: f64 = DOLLARS, Measuring, Each, "not told", "what the machine costs an hour, for the worker's reports";
    // Tests, and the tools that check Theta.
    GPU_TEST: bool = SWITCH, Test, Each, "off", "a GPU test fails where it finds no GPU, instead of passing over";
    GPU_TEST_DEVICE: String = TEXT, Test, Each, "any", "words the name of the tests' GPU must have";
    GPU_TEST_SPOTS: TestSpots = word(), Test, Each, "`all`", "the spots of the GPU tests";
    GPU_GAP_LOG: PathBuf = PATH, Test, Each, "none", "a file the GPU tests add their distances from the CPU to";
    MC_GPU_SPOTS: TestSpots = word(), Test, Each, "`small`", "`all`: every spot of the Monte Carlo kernel's tests";
    MC_GPU_DEALS: u64 = WHOLE, Test, Each, "393216", "deals of the test of the GPU's estimates";
    CODES_DUMP: PathBuf = PATH, Test, Each, "none", "a folder for the sums of a failed bunching test";
    TWIN_DUMP: PathBuf = PATH, Test, Each, "none", "a file for the multiway kernel's test spots";
    CXX: String = TEXT, Test, Each, "`c++`", "the compiler that reads the kernels' C++ in the tests";
    EVERY_COMBINATION: bool = SWITCH, Test, Each, "off", "the test of what works together tries every combination";
    FUZZ_SEEDS: u64 = WHOLE, Test, Each, "the test's", "how many random trees";
    FUZZ_FROM: u64 = WHOLE, Test, Each, "0", "the first of them";
    LIVE_MC_SEED: u64 = WHOLE, Test, Each, "the test's", "the seed of the live sessions' random test";
    BUILD_REQUEST: PathBuf = PATH, Test, Each, "none", "a call whose build is timed";
    TEST_ALLOC_MB: u64 = WHOLE, Test, Each, "none", "set by a test for its child: memory to take";
    TEST_STICKY: PathBuf = PATH, Test, Each, "none", "set by a test for its child: another user's file";
    FLOP_REPS: u64 = WHOLE, Measuring, Each, "3", "the flop paths' measurement: runs of each";
    FLOP_TARGET: f64 = NUMBER, Measuring, Each, "the solver's", "the same: % of the pot to stop at";
    FLOP_MAX_IT: u64 = WHOLE, Measuring, Each, "the solver's", "the same: the most iterations";
    FLOP_PATHS: String = TEXT, Measuring, Each, "`cpu,workers,gpu`", "the same: which paths";
    FLOP_CLASSES: String = TEXT, Measuring, Each, "every one", "the same: which classes";
    CHECK_COMPRESS: bool = SWITCH, Test, Each, "off", "theta-check: both solvers at 16 bits";
    CHECK_FULL: bool = SWITCH, Test, Each, "off", "theta-check: the tree with every suit written out";
    CHECK_GPU: bool = SWITCH, Test, Each, "off", "theta-check: Theta solves on the GPU";
    CHECK_VARIANT: String = TEXT, Test, Each, "the default", "theta-check: the variant of CFR";
    CHECK_PRUNE: bool = SWITCH, Test, Each, "off", "theta-check: with pruning";
    CHECK_LAST_ITERATE: bool = SWITCH, Test, Each, "off", "theta-check: the last iterate, no average";
    BUNCHING_CHECKDOWN: bool = SWITCH, Test, Each, "off", "bunching_check: no bets";
    MEM_GB: f64 = NUMBER, Test, Each, "10", "the referee's memory, in GB";
    COMPRESS: bool = SWITCH, Test, Each, "where the memory needs it", "the referee solves at 16 bits";
}

// ------------------------------------------------------------------ a program's start

/// The names of `set` that begin with `THETA_` and are in no row.
fn unknown(set: impl Iterator<Item = OsString>) -> Vec<String> {
    let ours = set.filter_map(|n| n.into_string().ok()).filter(|n| n.starts_with("THETA_"));
    let mut v: Vec<String> = ours.filter(|n| TABLE.iter().all(|r| r.name() != n)).collect();
    v.sort();
    v
}

/// The `THETA_` names set here that no row has: what [`start`] tells of. (A test that compares all a program says starts it without them.)
pub fn strangers() -> Vec<String> {
    unknown(std::env::vars_os().map(|(n, _)| n))
}

/// For the first lines of a program's `main`: tells of the `THETA_` names no row has, and ends the program where a value cannot be read.
pub fn start() {
    for name in strangers() {
        eprintln!("theta: {name} is set, but no setting of Theta has that name (docs/reference/environment.md lists them)");
    }
    let wrong: Vec<Error> = TABLE.iter().filter_map(|r| r.check().err()).collect();
    if !wrong.is_empty() {
        wrong.iter().for_each(|w| eprintln!("error: {w}"));
        std::process::exit(2);
    }
}

/// docs/reference/environment.md.
pub fn markdown() -> String {
    let mut out = String::from(
        "# Environment variables\n\n\
         <!-- Made from crates/theta-runtime/src/environment.rs: cargo run -p theta-runtime --example environment > docs/reference/environment.md -->\n\n\
         Every `THETA_` variable the programs read. A variable that is not set, is empty or says `auto` leaves the choice to Theta. A program refuses at\n\
         its start a value it cannot read, and tells of a `THETA_` name that is not listed here. A call's own argument (`threads`, `device`, ...) comes\n\
         before the variable. *Read*: once (the first use decides for the process), or each time it is asked for.\n",
    );
    for (who, title) in [(Who::User, "For users"), (Who::Measuring, "For measurements"), (Who::Test, "For tests, and set by Theta itself")] {
        out += &format!("\n## {title}\n\n| Variable | Values | Without it | What it does | Read |\n|---|---|---|---|---|\n");
        for (_, line) in TABLE.iter().map(|r| r.line()).filter(|(w, _)| *w == who) {
            out += &line;
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_read_as_what_it_is_or_refused_with_those_there_are() {
        for none in ["", " ", "auto", "AUTO"] {
            assert_eq!((CACHE.read(none), CACHE_MB.read(none), FGS.read(none), GPU_TIERS.read(none)), (Ok(None), Ok(None), Ok(None), Ok(None)), "{none:?}");
        }
        for (on, off) in [("1", "0"), (" On ", "OFF"), ("true", "false"), ("yes", "no")] {
            assert_eq!((CACHE.read(on), CACHE.read(off)), (Ok(Some(true)), Ok(Some(false))));
        }
        assert_eq!(CACHE_MB.read(" 12 "), Ok(Some(12)));
        assert_eq!(MEMORY_MB.read("41.5"), Ok(Some(41.5)));
        assert_eq!(GPU_TIERS.read("3, 4"), Ok(Some((3, 4))));
        assert_eq!(COMPAT.read("HRC"), Ok(Some(Compat::Hrc)));
        assert_eq!(DEVICE.read("gpu_only"), Ok(Some(Wanted::GpuOnly)));
        assert_eq!(STOCHASTIC_ROUNDING.read("off"), Ok(Some(Rounding::Nearest)));
        assert_eq!(EXACT_DITHER.read(" exact "), Ok(Some(true)));
        assert_eq!(DEBUG.read("0"), Ok(Some(true)), "there at all");
        assert_eq!(REPORT_QUEUE.read("Off"), Ok(Some(ReportQueue::Off)));
        assert_eq!(REPORT_QUEUE.read("q.json"), Ok(Some(ReportQueue::At("q.json".into()))));
        assert_eq!(CACHE.read("of").unwrap_err().to_string(), "THETA_CACHE=of: on (1, true, yes) or off (0, false, no)");
        assert_eq!(FGS.read("clasic").unwrap_err().to_string(), "THETA_FGS=clasic: one of classic, batched");
        for (e, says) in [
            (CACHE_MB.read("2GB").map(|_| ()), "a whole number"),
            (THREADS.read("-1").map(|_| ()), "a whole number"),
            (MEMORY_MB.read("NaN").map(|_| ()), "a number"),
            (DATAGEN_USD_PER_HOUR.read("101").map(|_| ()), "from 0 to 100"),
            (GPU_TIERS.read("3").map(|_| ()), "two whole numbers"),
            (DEVICE.read("gpuonly").map(|_| ()), "gpu_only"),
            (COMPAT.read("hcr").map(|_| ()), "hrc"),
            (GPU_KERNEL.read("vulkan").map(|_| ()), "metal or cubecl"),
        ] {
            assert!(e.as_ref().is_err_and(|e| e.to_string().starts_with("THETA_") && e.to_string().contains(says)), "{e:?}: {says}");
        }
    }

    #[test]
    fn a_knob_s_word_is_as_it_is_written() {
        assert_eq!(BATCH_DEVICE.word_of(" BOTH ").unwrap().as_deref(), Some(BatchDevice::Both.name()));
        assert_eq!((THREADS_PIO.word_of("6"), THREADS_PIO.word_of("0"), THREADS_PIO.word_of("auto")), (Ok(Some("6".into())), Ok(None), Ok(None)));
        assert!(THREADS_PIO.word_of("six").is_err());
    }

    #[test]
    fn a_name_no_row_has_is_found() {
        let set = ["THETA_CACHE", "THETA_CAHCE", "PATH", "THETA_"].map(OsString::from);
        assert_eq!(unknown(set.into_iter()), ["THETA_", "THETA_CAHCE"]);
        let mut names: Vec<_> = TABLE.iter().map(|r| r.name()).collect();
        names.sort();
        assert!(names.windows(2).all(|w| w[0] != w[1]), "{names:?}");
    }

    #[test]
    fn the_documentation_is_the_table() {
        let written = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/reference/environment.md")).unwrap();
        assert!(written.replace('\r', "") == markdown(), "write it again: cargo run -p theta-runtime --example environment > docs/reference/environment.md");
    }
}
