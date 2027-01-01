//! The device decision every solving path shares (GPU everywhere, phase 1, 2026-12-22; plan:
//! handoff GPU_EVERYWHERE_PLAN.md section 2): which device runs a piece of work (the CPU, the GPU, both on one solve,
//! or a GPU worker beside the CPU workers of a batch), and why not the one asked for.
//!
//! The pure parts live here so every path calls the same code: 2-way `postflop_solve` (theta-study), flop
//! reports, leaf-net labels, the realization rounds' flop solves, later theta-play (which never uses theta-api) and
//! preflop. The engines give what only they know (whether the GPU is there, and why a spot cannot run on it) as a
//! [`Refusals`]; the tuning file gives the measurements ([`crate::tuning::tuned`]). Called once per solve or batch,
//! never in a solve loop: no cost worth measuring.
//!
//! **Class key** ([`Class::key`]): `path/players/street/size/payoff/bunching/storage[+extras]`, one string so the file
//! stays readable, e.g. `solve/2/turn/small/chipev/none/16bit` or `realize/2/flop/small/icm/none/f32`. A measurement
//! stands only for its own class and the same class at bigger sizes (the nearest **smaller** size measured stands in; the CPU's win only where no
//! default says GPU; the GPU's not on a Mac, [`win_carries`]);
//! never across another field: exact bunching says nothing of chip EV, 2 players nothing of 3.
//!
//! **Missing measurement = the CPU, loudly**: a class a valid tuning file lacks runs on the CPU with a note naming the
//! class and what measures it ([`crate::tuning_plan`]; and a background measurement where the program starts one). Nodelocks and
//! marginal bunching go by the same tree without them (`stand_in`). Two callers pass something else: Metal with exact bunching under `THETA_TUNE=off` ([`Context::builtin`]) and 3-way
//! trees on NVIDIA ([`Context::unmeasured`], a default with its reason in the note).
//!
//! **Every rule of `auto` goes through [`decide`]**, with a class of [`crate::tuning_plan::AXES`]: a feature that a kernel
//! runs but nobody timed is an unmeasured class, never a fixed "the CPU" beside this module (the owner 2026-12-25).

use crate::err;
use crate::error::Error;
use crate::environment::{self, CubeclRuntime, GpuKernel};
use serde_json::{json, Map, Value};

/// The tree sizes of a class, smallest first (the full tree's bytes: [`size_bucket`]).
pub const SIZES: [&str; 3] = ["small", "medium", "large"];

/// The size bucket of a tree by its full tree's bytes (under 64 MB small, under 1 GB medium, else large).
pub fn size_bucket(full_tree_bytes: u64) -> &'static str {
    match full_tree_bytes {
        b if b < 64 << 20 => "small",
        b if b < 1 << 30 => "medium",
        _ => "large",
    }
}

/// Decisions from which a 3-way tree is `medium` and `large` ([`Class::multiway`]): there the crossover goes with the decisions, not
/// with the bytes (results/gpu_crossover_2026-12-24: 65 to 10,410 decisions).
pub const MULTIWAY_SIZES: [usize; 2] = [600, 3_000];

/// The size class of a tree of three or more players by its decisions.
pub fn decisions_bucket(decisions: usize) -> &'static str {
    SIZES[MULTIWAY_SIZES.iter().filter(|&&n| decisions >= n).count()]
}

/// The street of a board of `cards` cards.
pub fn street(cards: usize) -> &'static str {
    match cards {
        0..=3 => "flop",
        4 => "turn",
        _ => "river",
    }
}

/// A class of work for the device choice ([`Class::key`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    /// `solve` (postflop_solve), `report` (a batch of flops), `label` (leaf-net data), `realize` (the realization
    /// rounds' flop solves), `play` (theta-play), `preflop.mc`, `preflop.nash`, `preflop.fgs`.
    pub path: String,
    /// 2 or more (4 stays on the CPU).
    pub players: u8,
    /// flop, turn, river (preflop paths: the table size).
    pub street: String,
    /// small, medium, large ([`size_bucket`]).
    pub size: String,
    /// chipev, or icm for every tournament payoff (ICM, an FGS curve, bounties).
    pub payoff: String,
    /// none, marginal, exact, separable (no GPU kernel); the enumerated preflop engine's folded.
    pub bunching: String,
    /// f32, 16bit, lowmem, compact.
    pub storage: String,
    /// `locked` (nodelocks of any kind, a player model's too), `tree=`, `alg=`, `depth=`, `target=`: sorted, only when present;
    /// the ones a path has are in `tuning_plan::AXES`.
    pub extras: Vec<String>,
}

impl Class {
    /// A postflop class: the street from the board's cards, the size from the full tree's bytes.
    pub fn postflop(path: &str, players: u8, board_cards: usize, full_tree_bytes: u64, payoff: &str, bunching: &str, storage: &str) -> Class {
        Class {
            path: path.into(),
            players,
            street: street(board_cards).into(),
            size: size_bucket(full_tree_bytes).into(),
            payoff: payoff.into(),
            bunching: bunching.into(),
            storage: storage.into(),
            extras: Vec::new(),
        }
    }

    /// A postflop solve of `players` (three or more), without bunching: the size from its decisions ([`decisions_bucket`]).
    pub fn multiway(players: usize, board_cards: usize, decisions: usize, payoff: &str, storage: &str) -> Class {
        Class { size: decisions_bucket(decisions).into(), ..Class::postflop("solve", players.min(255) as u8, board_cards, 0, payoff, "none", storage) }
    }

    /// With this bunching.
    pub fn with_bunching(self, bunching: &str) -> Class {
        Class { bunching: bunching.into(), ..self }
    }

    /// A preflop class (`path` one of [`PREFLOP_PATHS`]): street `preflop`, the size from the work's bytes (sample
    /// tables, ICM / FGS states), no bunching, f32.
    pub fn preflop(path: &str, players: u8, work_bytes: u64, payoff: &str) -> Class {
        Class {
            path: path.into(),
            players,
            street: "preflop".into(),
            size: size_bucket(work_bytes).into(),
            payoff: payoff.into(),
            bunching: "none".into(),
            storage: "f32".into(),
            extras: Vec::new(),
        }
    }

    /// The path-wide wildcard key (`preflop.mc/*`): one value for every class of the path.
    pub fn path_wildcard(&self) -> String {
        format!("{}/*", self.path)
    }

    /// With one more extra (kept sorted, no duplicates).
    pub fn with_extra(mut self, extra: &str) -> Class {
        if !self.extras.iter().any(|e| e == extra) {
            self.extras.push(extra.into());
            self.extras.sort();
        }
        self
    }

    /// The class at another size.
    pub fn at_size(&self, size: &str) -> Class {
        Class { size: size.into(), ..self.clone() }
    }

    /// The classes that stand in for this one where it was not raced, nearest first: without its nodelocks, without its marginal weights,
    /// without either. The kernels walk the same tree with one table read more.
    fn plainer(&self) -> Vec<Class> {
        let locked = self.extras.iter().any(|e| e == "locked");
        let open = Class { extras: self.extras.iter().filter(|e| *e != "locked").cloned().collect(), ..self.clone() };
        let mut out = if locked { vec![open.clone()] } else { vec![] };
        if self.bunching == "marginal" {
            out.push(Class { bunching: "none".into(), ..self.clone() });
            if locked {
                out.push(Class { bunching: "none".into(), ..open });
            }
        }
        out
    }

    /// `path/players/street/size/payoff/bunching/storage[+extra+extra]`.
    pub fn key(&self) -> String {
        let mut k = format!("{}/{}/{}/{}/{}/{}/{}", self.path, self.players, self.street, self.size, self.payoff, self.bunching, self.storage);
        for e in &self.extras {
            k.push('+');
            k.push_str(e);
        }
        k
    }

    /// The wildcard key of the class's path, players and street (`report/2/flop/*`): one value for every class there with the
    /// same extras (`report/2/flop/*+locked`: reports against a player model). (Format 2's `batch.device` measured the flop
    /// report as a whole.)
    pub fn wildcard(&self) -> String {
        self.extras.iter().fold(format!("{}/{}/{}/*", self.path, self.players, self.street), |k, e| k + "+" + e)
    }

    /// Reads a [`key`](Class::key) back.
    pub fn parse(key: &str) -> Option<Class> {
        let mut parts = key.split('+');
        let head: Vec<&str> = parts.next()?.split('/').collect();
        let [path, players, street, size, payoff, bunching, storage] = head.as_slice() else { return None };
        let mut extras: Vec<String> = parts.map(str::to_string).collect();
        extras.sort();
        Some(Class {
            path: path.to_string(),
            players: players.parse().ok()?,
            street: street.to_string(),
            size: size.to_string(),
            payoff: payoff.to_string(),
            bunching: bunching.to_string(),
            storage: storage.to_string(),
            extras,
        })
    }
}

/// The preflop paths (GPU everywhere plan item 9: preflop Monte Carlo, the Nash solver, FGS). `preflop.nash` has a GPU
/// kernel since 2026-12-22 (theta-preflop `nash_gpu`: the enumerated engine's three-way updates on Metal; its caller
/// decides with its own refusals); `preflop.mc` has one since 2026-12-23 (theta-preflop `mc_gpu`, its own decision there); `preflop.fgs` since
/// 2026-12-24 (theta-preflop `fgs::gpu`, the same).
pub const PREFLOP_PATHS: [&str; 3] = ["preflop.mc", "preflop.nash", "preflop.fgs"];

/// The format-3 classes a format-2 `postflop.device` key (`street/size/feature[-storage]`, feature chipev | payoffs |
/// exact) stands for: 2-way `postflop_solve` (`solve/2/...`). `chipev` → chipev/none, `payoffs` → icm/none,
/// `exact` → exact bunching with **either** payoff (format 2's exact class was chosen for exact bunching whatever the
/// payoff, so both keep the choice); no suffix → f32. Empty: not a format-2 key.
pub fn legacy_classes(key2: &str) -> Vec<String> {
    let parts: Vec<&str> = key2.split('/').collect();
    let [st, size, feature] = parts.as_slice() else { return Vec::new() };
    if !["flop", "turn", "river"].contains(st) || !SIZES.contains(size) {
        return Vec::new();
    }
    let (base, storage) = match feature.split_once('-') {
        Some((b, s)) if ["lowmem", "compact", "16bit"].contains(&s) => (b, s),
        Some(_) => return Vec::new(),
        None => (*feature, "f32"),
    };
    let pairs: &[(&str, &str)] = match base {
        "chipev" => &[("chipev", "none")],
        "payoffs" => &[("icm", "none")],
        "exact" => &[("chipev", "exact"), ("icm", "exact")],
        _ => return Vec::new(),
    };
    pairs.iter().map(|(payoff, bunching)| format!("solve/2/{st}/{size}/{payoff}/{bunching}/{storage}")).collect()
}

/// A GPU kernel a measurement or a test can name (`THETA_GPU_KERNEL`, `{"gpu": "<kernel>"}` in the tuning file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// Native Metal, breadth-first (`gpu::GpuSolver`).
    MetalBf,
    /// Native Metal, subtree-major (`gpu_subtree::SubtreeSolver`).
    MetalSubtree,
    /// CubeCL (CUDA, or its wgpu runtime: Vulkan; on macOS its own Metal runtime).
    Cubecl,
}

impl Kernel {
    pub const ALL: [Kernel; 3] = [Kernel::MetalBf, Kernel::MetalSubtree, Kernel::Cubecl];

    pub fn name(self) -> &'static str {
        match self {
            Kernel::MetalBf => "metal-bf",
            Kernel::MetalSubtree => "metal-subtree",
            Kernel::Cubecl => "cubecl",
        }
    }

    pub fn parse(s: &str) -> Option<Kernel> {
        let s = s.trim().to_ascii_lowercase();
        Kernel::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// Why a Mac refuses CubeCL's WGSL route (the owner 2026-12-24: native Metal and CubeCL's Metal runtime only; the route
/// missed three bars there, results/mac_no_wgsl_2026-12-24), naming the two routes that exist.
pub const NO_WGPU_ON_MACOS: &str = "CubeCL's WGSL route (wgpu) is not offered on macOS; Theta's two GPU routes there are its \
    native Metal kernels (THETA_GPU_KERNEL=metal, the default with feature gpu) and CubeCL's own Metal runtime \
    (THETA_GPU_KERNEL=cubecl with THETA_CUBECL_RUNTIME unset or metal, feature gpu-cubecl)";

/// Whether a GPU left alone is told of ([`environment::DEVICE_WARNINGS`]).
pub fn warnings_on() -> bool {
    environment::DEVICE_WARNINGS.or(true)
}

/// [`NO_WGPU_ON_MACOS`] with the variable that asked for the route. None off macOS, or where neither names it.
pub fn wgpu_refusal(kernel: Option<GpuKernel>, runtime: Option<CubeclRuntime>, macos: bool) -> Option<String> {
    let var = match (kernel, runtime) {
        (Some(GpuKernel::Wgsl), _) => "THETA_GPU_KERNEL=wgsl",
        (_, Some(CubeclRuntime::Wgpu)) => "THETA_CUBECL_RUNTIME=wgpu",
        _ => return None,
    };
    macos.then(|| format!("{var}: {NO_WGPU_ON_MACOS}"))
}

/// [`wgpu_refusal`] for this process: the request is refused on every path ([`decide`], the postflop kernels' own
/// choice), whichever kernel the path would have run, never answered with another route.
pub fn wgpu_refused_here() -> Option<String> {
    wgpu_refusal(environment::GPU_KERNEL.get(), environment::CUBECL_RUNTIME.get(), cfg!(target_os = "macos"))
}

/// What a class runs on, as the tuning file names it (format 3): `"cpu"`, `"gpu"`, `{"gpu": "<kernel>"}`,
/// `{"both": share}` (the CPU and the GPU on one solve, the GPU's share of each iteration), or
/// `{"workers": {"gpu": n, "cpu_threads": t}}` (a batch: n GPU workers beside the CPU workers, which get t threads;
/// 0: the rest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Cpu,
    Gpu,
    GpuKernel(Kernel),
    Both(f32),
    Workers { gpu: u32, cpu_threads: u32 },
}

/// How a [`Choice`] is written.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Written {
    Word(Word),
    With(With),
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Word {
    Cpu,
    Gpu,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum With {
    Gpu(String),
    Both(f64),
    Workers {
        gpu: u32,
        #[serde(default)]
        cpu_threads: u32,
    },
}

/// The most GPU workers a tuning file may ask for.
const GPU_WORKERS_MAX: u32 = 16;

impl Choice {
    /// One of the forms above; anything else (another format's value, a share outside (0, 1)) is not a device.
    pub fn parse(v: &Value) -> Option<Choice> {
        match serde::Deserialize::deserialize(v).ok()? {
            Written::Word(Word::Cpu) => Some(Choice::Cpu),
            Written::Word(Word::Gpu) => Some(Choice::Gpu),
            Written::With(With::Gpu(k)) => Kernel::parse(&k).map(Choice::GpuKernel),
            Written::With(With::Both(share)) => Some(share as f32).filter(|s| *s > 0.0 && *s < 1.0).map(Choice::Both),
            Written::With(With::Workers { gpu, cpu_threads }) => (1..=GPU_WORKERS_MAX).contains(&gpu).then_some(Choice::Workers { gpu, cpu_threads }),
        }
    }

    pub fn to_json(self) -> Value {
        json!(match self {
            Choice::Cpu => Written::Word(Word::Cpu),
            Choice::Gpu => Written::Word(Word::Gpu),
            Choice::GpuKernel(k) => Written::With(With::Gpu(k.name().into())),
            Choice::Both(share) => Written::With(With::Both((share as f64 * 1000.0).round() / 1000.0)),
            Choice::Workers { gpu, cpu_threads } => Written::With(With::Workers { gpu, cpu_threads }),
        })
    }

    /// "cpu", "gpu", "both" or "workers".
    pub fn name(self) -> &'static str {
        match self {
            Choice::Cpu => "cpu",
            Choice::Gpu | Choice::GpuKernel(_) => "gpu",
            Choice::Both(_) => "both",
            Choice::Workers { .. } => "workers",
        }
    }

    /// The GPU takes part.
    pub fn uses_gpu(self) -> bool {
        self != Choice::Cpu
    }

    /// The name a cost is recorded under (the calibration's `costs`, observed.json): "cpu", "gpu", "gpu:<kernel>",
    /// "both:0.3", "workers".
    pub fn cost_name(self) -> String {
        match self {
            Choice::Both(x) => format!("both:{x:.1}"),
            Choice::GpuKernel(k) => format!("gpu:{}", k.name()),
            d => d.name().to_string(),
        }
    }

    /// [`cost_name`](Choice::cost_name) read back ("both:0.3", "gpu:metal-bf", "cpu", ...).
    pub fn from_cost_name(s: &str) -> Option<Choice> {
        match s.split_once(':') {
            Some(("both", x)) => x.parse::<f32>().ok().filter(|x| *x > 0.0 && *x < 1.0).map(Choice::Both),
            Some(("gpu", k)) => Kernel::parse(k).map(Choice::GpuKernel),
            Some(_) => None,
            None if s == "workers" => Some(Choice::Workers { gpu: 1, cpu_threads: 0 }),
            None => Choice::parse(&json!(s)),
        }
    }
}

/// Where a decision came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The device was asked for (`device` argument, `THETA_DEVICE`).
    Argument,
    /// The tuning file (or a calibration's override) measured the class.
    Tuned,
    /// Real solves of the class overruled the calibration (observed.json).
    Learned,
    /// Not measured: the CPU (missing measurement = the CPU, loudly), or the caller's stated default ([`Context::unmeasured`]).
    Unmeasured,
    /// `THETA_TUNE=off`: the built-in rule.
    BuiltIn,
    /// The device was refused (no GPU, a feature the GPU lacks, memory): the CPU with the reason.
    Refused,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Argument => "argument",
            Source::Tuned => "tuned",
            Source::Learned => "learned",
            Source::Unmeasured => "unmeasured",
            Source::BuiltIn => "built-in",
            Source::Refused => "refused",
        }
    }
}

/// The device a solve asks for. (What it runs on is a [`Choice`], which knows no "auto".)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Auto,
    Cpu,
    Gpu,
    /// The GPU or an error, never the CPU (benchmarks, scripts).
    GpuOnly,
    Both,
}

impl Wanted {
    pub fn name(self) -> &'static str {
        match self {
            Wanted::Auto => "auto",
            Wanted::Cpu => "cpu",
            Wanted::Gpu => "gpu",
            Wanted::GpuOnly => "gpu_only",
            Wanted::Both => "both",
        }
    }

    /// Whether it names the GPU, alone or beside the CPU.
    pub fn names_gpu(self) -> bool {
        match self {
            Wanted::Gpu | Wanted::GpuOnly | Wanted::Both => true,
            Wanted::Auto | Wanted::Cpu => false,
        }
    }
}

impl crate::choice::Choice for Wanted {
    const ALL: &'static [Wanted] = &[Wanted::Auto, Wanted::Cpu, Wanted::Gpu, Wanted::GpuOnly, Wanted::Both];

    fn name(self) -> &'static str {
        Wanted::name(self)
    }

    fn unknown(word: &str) -> Error {
        err!("device {word:?}: auto, cpu, gpu, gpu_only or both")
    }
}

impl serde::Serialize for Wanted {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::choice::write(self, s)
    }
}

impl<'de> serde::Deserialize<'de> for Wanted {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Wanted, D::Error> {
        crate::choice::take(d)
    }
}

/// The device asked for: the argument, else `THETA_DEVICE` (the `postflop.device` knob's variable), else "auto".
/// "auto" as an argument is not a request. The one place that resolves it. An error: the variable names none.
pub fn requested(argument: Option<Wanted>) -> Result<Wanted, Error> {
    match argument.filter(|w| *w != Wanted::Auto) {
        Some(w) => Ok(w),
        // (A calibration's own device stands before the variable, and is no request.)
        None if crate::tuning::is_overridden("postflop.device") => Ok(Wanted::Auto),
        None => Ok(environment::DEVICE.asked()?.unwrap_or(Wanted::Auto)),
    }
}

/// Why each form cannot run this piece of work (None: it can). From the engine: the GPU's absence, a feature its
/// kernels lack, memory; the split engine's own refusals.
#[derive(Clone, Debug, Default)]
pub struct Refusals {
    /// Why the GPU cannot run it (also refuses both and workers).
    pub gpu: Option<String>,
    /// Why the CPU+GPU split cannot run it (device both).
    pub split: Option<String>,
}

/// What the caller knows of the machine and the request beyond the class and the refusals.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// A GPU is there and device warnings are on: a CPU solve for a reason other than a measurement gets a warning.
    pub gpu_worth_telling: bool,
    /// This build has a GPU path (a note on an auto CPU choice even when no GPU was found).
    pub gpu_built: bool,
    /// A refusal under auto gives a warning (false where the user chose a CPU-only algorithm: Pio's).
    pub warn_on_refusal: bool,
    /// The device asked for must run, or the decision is an error (`gpu_only`, a batch's GPU worker).
    pub required: bool,
    /// `THETA_TUNE=off` without a measurement: the built-in choice (Metal with exact bunching for 2-way; None:
    /// the CPU).
    pub builtin: Option<Choice>,
    /// What auto takes for a class nobody measured on this machine, and why, for the note; None: the CPU. Only where
    /// measurements of other machines or the owner's decision stand behind it.
    pub unmeasured: Option<(Choice, String)>,
    /// The share of device both when asked for by name (None: measured in the solve).
    pub share: Option<f32>,
}

/// The device of a piece of work.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub choice: Choice,
    pub note: Option<String>,
    /// A GPU is there and this work runs on the CPU for a reason other than a measurement: said in the answer
    /// (`run.device_warning`), on stderr once, and in the app's badge.
    pub warning: Option<String>,
    pub source: Source,
    /// The class's key (what a real solve's cost is recorded under).
    pub class: String,
    /// auto chose (nothing asked for the GPU by name, or device both was refused and auto chose instead).
    pub auto: bool,
    /// `gpu_only`: refuse rather than fall back.
    pub strict: bool,
}

/// The start of the error of a required device that cannot be used.
pub const DEVICE_REFUSED: &str = "device refused: ";

/// The loud form of a reason the GPU was not used (Some only when a GPU is there and warnings are on).
pub fn loud(cx: &Context, why: &str) -> Option<String> {
    cx.gpu_worth_telling.then(|| format!("GPU not used, solved on the CPU: {why}"))
}

/// This machine's measurement of a class: the device, the class measured, and whether real solves overruled the race. Not the path-wide
/// "cpu" (`preflop.mc/*`), which the tuner writes for the classes it did not time.
fn on_record(class: &Class) -> Option<(Choice, String, Source)> {
    let (d, measured) = crate::tuning::tuned(class).filter(|(d, m)| !(*d == Choice::Cpu && *m == class.path_wildcard()))?;
    // Real solves of this class that disagree with the calibration by more than the noise overrule it.
    Some(match crate::tuning::learned_device(&class.key(), d).filter(|_| measured == class.key()) {
        Some((learned, why)) => (learned, why, Source::Learned),
        None => (d, measured, Source::Tuned),
    })
}

/// How far a measurement speaks for a class, best first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    /// Raced (or learned from solves) at its own size.
    Own,
    /// The GPU won a smaller tree: it gains with the size.
    GpuFromSmaller,
    /// The CPU won a smaller tree, or the GPU did where that does not carry ([`win_carries`]): that says little of a big one.
    CpuFromSmaller,
}

thread_local! {
    static MAC: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Tests: `f` with the rule of a Mac, or of the other systems ([`win_carries`]), on this thread.
#[doc(hidden)]
pub fn as_on_a_mac<R>(mac: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<bool>);
    impl Drop for Restore {
        fn drop(&mut self) {
            MAC.set(self.0);
        }
    }
    let _restore = Restore(MAC.replace(Some(mac)));
    f()
}

/// Whether the GPU's win on a smaller tree (alone, beside the CPU's workers or on one solve with it) stands for a bigger one of the class. On NVIDIA and
/// Vulkan: a GPU gains with the size. On a Mac it falls behind: an M3 Pro's took 1.3x the CPU's time on small flops and 2.1 to 2.2x on 100bb ones
/// (results/device_choice_2026-12-25). Exact bunching keeps the rule there: its work is another, the GPU wins it by more on turns than on rivers, and no
/// profile times a bigger tree. So does preflop: a Mac's GPU wins raise trees clearly (9.0 s for the CPU's 25.2, results/preflop_gpu_2026-12-22), which are
/// timed at the small size only.
fn win_carries(class: &Class) -> bool {
    let postflop = ["solve", "realize", "label"].contains(&class.path.as_str());
    !postflop || class.bunching == "exact" || !MAC.get().unwrap_or(cfg!(target_os = "macos"))
}

/// Why the CPU has a class although `winner` won on `tree`, a smaller one ([`win_carries`]).
fn falls_behind(winner: Choice, tree: &str) -> String {
    let who = match winner {
        Choice::Both(_) => "the CPU and the GPU together were",
        Choice::Workers { .. } => "a GPU worker beside the CPU was",
        _ => "the GPU was",
    };
    format!("{who} faster on {tree}, but on a Mac the GPU falls behind as trees grow (timed on an M3 Pro)")
}

fn reach(class: &Class, (d, measured, source): &(Choice, String, Source)) -> Reach {
    match d {
        _ if *source == Source::Learned || *measured == class.key() || *measured == class.wildcard() => Reach::Own,
        d if *d == Choice::Cpu || !win_carries(class) => Reach::CpuFromSmaller,
        _ => Reach::GpuFromSmaller,
    }
}

/// [`stand_in`]'s answer: the device, why, how far it reaches, and the tree it was timed on in words.
struct StandIn {
    choice: Choice,
    why: String,
    reach: Reach,
    tree: String,
}

/// What the same tree without its nodelocks or marginal weights says of a class that was not raced at its size: the device, why (for the
/// note), and how far it reaches; the first of the best reach.
fn stand_in(class: &Class) -> Option<StandIn> {
    let (reach, c, (d, measured, source)) = class.plainer().into_iter().filter_map(|c| on_record(&c).map(|r| (reach(&c, &r), c, r))).min_by_key(|x| x.0)?;
    let locked = |c: &Class| c.extras.iter().any(|e| e == "locked");
    let without = match (locked(class) && !locked(&c), class.bunching != c.bunching) {
        (true, true) => "nodelocks and bunching",
        (true, false) => "nodelocks",
        _ => "bunching",
    };
    let tree = format!("{} without {without}", if reach == Reach::Own { "the same tree" } else { "a smaller tree" });
    let failed = crate::tuning::class_gpu_failure(measured.split(' ').next().unwrap_or("")).filter(|_| source == Source::Tuned);
    let (choice, why) = match d {
        // Nothing was found faster.
        Choice::Cpu if failed.is_some() => (d, format!("the GPU failed when {tree} was measured here: {}", failed.unwrap_or_default())),
        // The split takes no nodelocks.
        Choice::Both(_) if locked(class) => (Choice::Cpu, format!("the CPU and the GPU together were faster on {tree}, but that takes no nodelocks")),
        d => (d, format!("{} faster on {tree}", if matches!(d, Choice::Both(_)) { "they were" } else { "it was" })),
    };
    Some(StandIn { choice, why, reach, tree })
}

/// The note of a class that is the CPU's because the GPU failed when `theta tune` raced it: nothing was found faster.
fn failed_race(why: &str, measured: &str) -> String {
    format!("CPU: the GPU failed when it was measured here: {why} (`theta tune` measures it again; {measured})")
}

/// The decision for `class`: see the module documentation. `requested` is [`requested`]'s answer: auto, cpu, gpu,
/// gpu_only or both. Error: a required device that cannot run (message starts with
/// [`DEVICE_REFUSED`]).
pub fn decide(requested: Wanted, class: &Class, refusals: &Refusals, cx: &Context) -> Result<Decision, Error> {
    let strict = requested == Wanted::GpuOnly;
    let requested = if strict { Wanted::Gpu } else { requested };
    let key = class.key();
    debug_assert!(crate::tuning_plan::known(class), "{key}: not in tuning_plan::AXES, so no profile measures it and no list says why");
    let base = Decision { choice: Choice::Cpu, note: None, warning: None, source: Source::Argument, class: key.clone(), auto: false, strict };
    if requested == Wanted::Cpu {
        return Ok(base);
    }
    let required = cx.required || strict;
    let why_not = wgpu_refused_here().or_else(|| refusals.gpu.clone());
    let both_why = why_not.clone().or_else(|| refusals.split.clone());
    if required && requested != Wanted::Auto {
        let why = if requested == Wanted::Both { &both_why } else { &why_not };
        if let Some(why) = why {
            return Err(crate::fault::said::gpu().error(format!("{DEVICE_REFUSED}{}: {why}", requested.name())));
        }
    }
    // auto between the CPU and the GPU (and both or workers where measured and possible); `prefix` goes before its note.
    let auto = |prefix: Option<String>| -> Decision {
        let with = |note: String| Some(match &prefix {
            Some(p) => format!("{p}; {note}"),
            None => note,
        });
        let cpu = |note: Option<String>, source: Source| Decision { note, source, ..base.clone() };
        if let Some(why) = &why_not {
            let mut d = cpu(if cx.gpu_built || prefix.is_some() || cx.gpu_worth_telling { with(format!("auto chose the CPU: {why}")) } else { None }, Source::Refused);
            if cx.warn_on_refusal || prefix.is_some() {
                d.warning = loud(cx, &match &prefix {
                    Some(p) => format!("{p}; {why}"),
                    None => why.clone(),
                });
            }
            return d;
        }
        // What stands for a class that was not raced here at its size, best first: the same tree without nodelocks or bunching at this size, a
        // GPU win on a smaller tree (its own class's before the plainer one's), the caller's default where that is the GPU, a CPU win on a
        // smaller tree (or the GPU's where it does not carry: `win_carries`), the caller's default.
        let own = on_record(class).map(|t| (reach(class, &t), t));
        let gpu_default = cx.unmeasured.as_ref().is_some_and(|(c, _)| c.uses_gpu());
        let behind = own.as_ref().filter(|(r, (d, ..))| *r == Reach::CpuFromSmaller && d.uses_gpu())
            .map(|(_, (d, measured, _))| (Choice::Cpu, falls_behind(*d, &format!("a smaller tree ({})", measured.split(' ').next().unwrap_or("")))));
        // (The plainer tree's win where it does not carry: `stand_in` says on which tree it was.)
        let plainer = stand_in(class).map(|s| match s.choice.uses_gpu() && s.reach == Reach::CpuFromSmaller {
            true => (Choice::Cpu, falls_behind(s.choice, &s.tree), s.reach),
            false => (s.choice, s.why, s.reach),
        });
        let default = match plainer {
            None | Some((_, _, Reach::CpuFromSmaller)) if gpu_default => cx.unmeasured.clone(),
            None | Some((_, _, Reach::CpuFromSmaller)) if behind.is_some() => behind,
            Some((Choice::Both(_), why, _)) if both_why.is_some() => Some((Choice::Cpu, format!("{why}, which cannot run here"))),
            Some((choice, why, _)) => Some((choice, why)),
            None => cx.unmeasured.clone(),
        };
        let tuned = own.filter(|(mine, (d, ..))| match (mine, stand_in(class).map(|s| s.reach)) {
            (Reach::Own, _) => true,
            (_, Some(Reach::Own)) => false,
            (Reach::GpuFromSmaller, _) => true,
            (Reach::CpuFromSmaller, _) if d.uses_gpu() => false,
            (Reach::CpuFromSmaller, other) => !(gpu_default || other == Some(Reach::GpuFromSmaller)),
        }).map(|x| x.1);
        // The default for a class not measured here: a sentence for the reader, the class after it. Never without a word.
        let stated = |(choice, why): (Choice, String), then: String| -> Decision {
            let what = match choice {
                Choice::Cpu => "the CPU",
                Choice::Both(_) => "the CPU and the GPU together",
                Choice::Workers { .. } => "a GPU worker beside the CPU",
                _ => "the GPU",
            };
            Decision { choice, note: with(format!("auto chose {what}: {why}; {then} ({key} is not measured on this machine)")), source: Source::Unmeasured, ..base.clone() }
        };
        let untimed = || (Choice::Cpu, if crate::tuning::disabled() && !crate::tuning::file_valid() { "the measurements are switched off" } else { "there is no measurement of the GPU for this kind of solve" }.to_string());
        match tuned {
            Some((d, measured, source)) => {
                let raced = measured.split(' ').next().unwrap_or("");
                // Used all the same: `theta tune` by hand on a quiet machine renews it.
                let low = if crate::tuning::class_low_confidence(raced) { "; low confidence: measured on a busy or throttled machine" } else { "" };
                let note = |what: &str| with(match source {
                    Source::Learned => format!("auto chose {what}: by the solves on this machine it is faster ({key})"),
                    _ => format!("auto chose {what} as measured on this machine (theta tune{low}; {measured})"),
                });
                let gpu = |choice: Choice, note: Option<String>| Decision { choice, note, source, ..base.clone() };
                match d {
                    Choice::Cpu => {
                        // The CPU won on a smaller tree: this size's own race, where a profile has one.
                        let race = crate::tuning_plan::measured_at(class).filter(|_| source == Source::Tuned && measured != key);
                        let bigger = match race {
                            Some(_) if crate::tuning::request_background(&key) => "; this size is being measured in the background".to_string(),
                            Some(l) => format!("; `{}` measures this size", crate::tuning::to_run(l).command()),
                            None => String::new(),
                        };
                        let failed = crate::tuning::class_gpu_failure(raced).filter(|_| source == Source::Tuned);
                        cpu(with(match crate::tuning::measured_margin(&key) {
                            _ if failed.is_some() => failed_race(&failed.unwrap_or_default(), &measured),
                            _ if source == Source::Learned => format!("CPU: measured on this machine, and by its solves the faster ({key})"),
                            // Near, or cheaper per iteration and not at the target first: the CPU keeps it.
                            Some((ratio, _)) if ratio < 1.05 => format!("CPU: measured the better choice on this machine (theta tune{low}; {measured}){bigger}"),
                            Some((ratio, other)) => format!("CPU: measured {ratio:.1}x faster than the {other} on this machine (theta tune{low}; {measured}){bigger}"),
                            None => format!("CPU: measured fastest on this machine (theta tune{low}; {measured}){bigger}"),
                        }), source)
                    }
                    Choice::Gpu => gpu(d, note("the GPU")),
                    Choice::GpuKernel(k) => gpu(d, note(&format!("the GPU ({} kernel)", k.name()))),
                    Choice::Workers { gpu: n, .. } => gpu(d, note(&format!("a GPU worker{} beside the CPU workers", if n > 1 { "s" } else { "" }))),
                    Choice::Both(share) => match &both_why {
                        None => gpu(d, note(&format!("both (the GPU's share {share:.2})"))),
                        // Measured, but not possible here: the CPU (never a mode not measured faster).
                        Some(why) => {
                            let mut c = cpu(with(format!("auto chose the CPU: both was measured fastest but {why} ({measured})")), source);
                            c.warning = loud(cx, &format!("both was measured fastest but {why}"));
                            c
                        }
                    },
                }
            }
            // A valid tuning file without this class (nor a smaller one): the CPU, never a guess, and a background
            // measurement where the program starts one.
            None if crate::tuning::file_valid() => {
                let started = crate::tuning::request_background(&key);
                stated(default.clone().unwrap_or_else(untimed), if started { "it is being measured in the background".into() } else { crate::tuning_plan::how(class) })
            }
            None if default.is_some() => stated(default.clone().unwrap(), crate::tuning_plan::how(class)),
            // Not measured yet (the calibration runs in the background): the CPU, never a guess.
            None if !crate::tuning::disabled() => cpu(with(match crate::tuning::stale_reason() {
                Some(why) => format!("CPU while the GPU is being measured (the tuning file was not used: {why})"),
                None => "CPU while the GPU is being measured (first run on this machine; theta tune to do it now)".into(),
            }), Source::Unmeasured),
            // THETA_TUNE=off (tests, benchmarks): the caller's built-in rule.
            None => {
                let note = match crate::tuning::stale_reason() {
                    Some(why) => with(format!("the tuning file was not used ({why}): the built-in rule")),
                    None if cx.builtin.is_none_or(|c| !c.uses_gpu()) => stated(untimed(), crate::tuning_plan::how(class)).note,
                    None => prefix.clone(),
                };
                Decision { choice: cx.builtin.unwrap_or(Choice::Cpu), note, source: Source::BuiltIn, ..base.clone() }
            }
        }
    };
    let mut d = match requested {
        Wanted::Gpu | Wanted::GpuOnly => match &why_not {
            None => Decision { choice: Choice::Gpu, ..base.clone() },
            Some(why) => Decision { warning: loud(cx, why), note: Some(format!("solved on the CPU: {why}")), source: Source::Refused, ..base.clone() },
        },
        Wanted::Both => match &both_why {
            None => Decision { choice: cx.share.map_or(Choice::Both(f32::NAN), Choice::Both), ..base.clone() },
            Some(why) => {
                let mut d = auto(Some(format!("device both refused: {why}")));
                if !d.choice.uses_gpu() && d.warning.is_none() {
                    d.warning = loud(cx, &format!("device both refused: {why}"));
                }
                d
            }
        },
        Wanted::Auto | Wanted::Cpu => auto(None),
    };
    d.auto = requested == Wanted::Auto || (requested == Wanted::Both && !matches!(d.choice, Choice::Both(_)));
    Ok(d)
}

impl Decision {
    /// Device both: Some(the share, or None when asked for by name without one: measured in the solve).
    pub fn both_share(&self) -> Option<Option<f32>> {
        match self.choice {
            Choice::Both(x) if x.is_nan() => Some(None),
            Choice::Both(x) => Some(Some(x)),
            _ => None,
        }
    }
}

/// The device fields of an answer's `run` block, the same on every path: `device`, `device_note`, `device_warning`,
/// `gpu_kernel`, `gpu_failure`, `gpu_share`, `workers` (2-way `postflop_solve` writes the same names). Each is
/// written only when it has a value, as 2-way does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunDevice {
    /// "cpu", "gpu", "both" or "workers".
    pub device: String,
    pub device_note: Option<String>,
    pub device_warning: Option<String>,
    pub gpu_kernel: Option<String>,
    /// Why the GPU failed during the work, which the CPU then did; written `{"device": "gpu", "error"}`.
    pub gpu_failure: Option<String>,
    pub gpu_share: Option<f32>,
    /// A batch's workers: `{"cpu": {...}, "gpu": {...}}` and what each did.
    pub workers: Option<Value>,
}

/// The names [`RunDevice`] writes.
pub const RUN_FIELDS: [&str; 7] = ["device", "device_note", "device_warning", "gpu_kernel", "gpu_failure", "gpu_share", "workers"];

impl RunDevice {
    /// From a decision: its device, note and warning.
    pub fn of(d: &Decision) -> RunDevice {
        RunDevice { device: d.choice.name().into(), device_note: d.note.clone(), device_warning: d.warning.clone(), gpu_share: d.both_share().flatten(), ..RunDevice::default() }
    }

    /// Writes the fields that have a value into `run`.
    pub fn write_into(&self, run: &mut Value) {
        let Some(m) = run.as_object_mut() else { return };
        m.insert("device".into(), json!(self.device));
        let mut opt = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                m.insert(k.into(), v);
            }
        };
        opt("device_note", self.device_note.clone().map(Value::from));
        opt("device_warning", self.device_warning.clone().map(Value::from));
        opt("gpu_kernel", self.gpu_kernel.clone().map(Value::from));
        opt("gpu_failure", self.gpu_failure.as_ref().map(|why| json!({"device": "gpu", "error": why})));
        opt("gpu_share", self.gpu_share.map(|s| json!((s as f64 * 1000.0).round() / 1000.0)));
        opt("workers", self.workers.clone());
    }

    pub fn to_json(&self) -> Value {
        let mut v = Value::Object(Map::new());
        self.write_into(&mut v);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::with_override;

    fn class(street_cards: usize, bytes: u64, payoff: &str, bunching: &str, storage: &str) -> Class {
        Class::postflop("solve", 2, street_cards, bytes, payoff, bunching, storage)
    }

    /// The preflop paths' keys: each kernel decides with its own refusals (theta-preflop `nash_gpu`, `mc_gpu`, `fgs::gpu`).
    #[test]
    fn preflop_classes_have_keys() {
        for path in PREFLOP_PATHS {
            let c = Class::preflop(path, 6, 1 << 20, "icm");
            assert_eq!(c.key(), format!("{path}/6/preflop/small/icm/none/f32"));
            assert_eq!(Class::parse(&c.key()).unwrap(), c);
            assert_eq!(c.path_wildcard(), format!("{path}/*"));
        }
    }

    #[test]
    fn keys_round_trip_and_sort_their_extras() {
        let c = class(4, 1 << 20, "chipev", "none", "16bit");
        assert_eq!(c.key(), "solve/2/turn/small/chipev/none/16bit");
        let l = c.clone().with_extra("prune").with_extra("locked").with_extra("locked");
        assert_eq!(l.key(), "solve/2/turn/small/chipev/none/16bit+locked+prune");
        assert_eq!(Class::parse(&l.key()), Some(l));
        assert_eq!(Class::parse("solve/2/turn"), None);
        assert_eq!(class(3, 2 << 30, "icm", "exact", "f32").key(), "solve/2/flop/large/icm/exact/f32");
        assert_eq!(Class::postflop("report", 2, 3, 0, "chipev", "none", "f32").wildcard(), "report/2/flop/*");
    }

    #[test]
    fn format_2_keys_map_one_to_one() {
        assert_eq!(legacy_classes("river/small/chipev"), ["solve/2/river/small/chipev/none/f32"]);
        assert_eq!(legacy_classes("turn/medium/payoffs-16bit"), ["solve/2/turn/medium/icm/none/16bit"]);
        assert_eq!(legacy_classes("turn/small/exact-lowmem"), ["solve/2/turn/small/chipev/exact/lowmem", "solve/2/turn/small/icm/exact/lowmem"]);
        assert_eq!(legacy_classes("flop/large/chipev-compact"), ["solve/2/flop/large/chipev/none/compact"]);
        assert!(legacy_classes("river/small/fast").is_empty());
        assert!(legacy_classes("river/tiny/chipev").is_empty());
        assert!(legacy_classes("solve/2/river/small/chipev/none/f32").is_empty());
    }

    #[test]
    fn choices_round_trip() {
        for d in [Choice::Cpu, Choice::Gpu, Choice::Both(0.25), Choice::GpuKernel(Kernel::MetalBf), Choice::Workers { gpu: 1, cpu_threads: 9 }] {
            assert_eq!(Choice::parse(&d.to_json()), Some(d), "{d:?}");
            assert_eq!(Choice::from_cost_name(&d.cost_name()).map(|x| x.name()), Some(d.name()));
        }
        assert_eq!(Choice::parse(&json!("both")), None);
        assert_eq!(Choice::parse(&json!({"both": 0})), None);
        assert_eq!(Choice::parse(&json!({"gpu": "wgsl"})), None);
        assert_eq!(Choice::parse(&json!({"gpu": "wgpu"})), None);
        assert_eq!(Choice::parse(&json!({"workers": {"gpu": 0}})), None);
        // (A misspelled name was the default without a word.)
        assert_eq!(Choice::parse(&json!({"workers": {"gpu": 1, "cpu_thread": 4}})), None);
        assert_eq!(Choice::parse(&json!({"both": 0.5, "gpu": "metal-bf"})), None);
        assert_eq!(Choice::parse(&json!({"workers": {"gpu": 1}})), Some(Choice::Workers { gpu: 1, cpu_threads: 0 }));
        assert_eq!(Kernel::parse("Metal-Subtree"), Some(Kernel::MetalSubtree));
    }

    fn cx() -> Context {
        Context { gpu_worth_telling: true, gpu_built: true, warn_on_refusal: true, ..Context::default() }
    }

    /// Every row of the decision table (plan 2.4): measured, nearest smaller, missing with a valid file; refusals
    /// under auto / gpu / gpu_only / both; an unknown device. (Learned: tuning's tests; no file and a stale file:
    /// theta-api's tests, which own the process's tuning state.)
    #[test]
    fn the_decision_table() {
        let _serial = crate::tuning::device_test_guard();
        let none = Refusals::default();
        let river = class(5, 1 << 20, "chipev", "none", "f32");
        let river_med = class(5, 100 << 20, "chipev", "none", "f32");
        let table = json!({"solve/2/river/small/chipev/none/f32": "gpu", "solve/2/turn/small/chipev/none/f32": {"both": 0.4},
                           "solve/2/turn/small/icm/none/f32": "cpu", "realize/2/flop/small/chipev/none/f32+target=2": {"workers": {"gpu": 1, "cpu_threads": 8}}});
        with_override("device", table, || {
            // Measured.
            let d = decide(Wanted::Auto, &river, &none, &cx()).unwrap();
            assert_eq!((d.choice, d.source, d.auto), (Choice::Gpu, Source::Tuned, true));
            assert!(d.note.as_deref().unwrap().contains("; solve/2/river/small/chipev/none/f32)"), "{d:?}");
            // Nearest smaller size, named in the note (a Mac: `a_win_on_a_small_tree_stays_there_on_a_mac`).
            let d = as_on_a_mac(false, || decide(Wanted::Auto, &river_med, &none, &cx())).unwrap();
            assert_eq!(d.choice, Choice::Gpu);
            assert!(d.note.as_deref().unwrap().contains("nearest smaller class measured"), "{d:?}");
            // Never across another field: 3 players, exact bunching, another storage. (Nodelocks and marginal bunching: the next test.)
            for other in [Class { players: 3, ..river.clone() }, class(5, 1 << 20, "chipev", "exact", "f32"), class(5, 1 << 20, "chipev", "none", "16bit")] {
                let d = decide(Wanted::Auto, &other, &none, &cx()).unwrap();
                assert_eq!((d.choice, d.source), (Choice::Cpu, Source::Unmeasured), "{}", other.key());
                assert!(d.note.as_deref().unwrap().contains(&other.key()), "the note names the class: {d:?}");
                assert!(d.warning.is_none(), "unmeasured is a note (the app's badge), not a refusal warning");
            }
            // CPU measured on a small tree, a big one with a GPU default: the small tree's result says nothing against it. With a CPU default,
            // or none, it is the best there is.
            let big = class(4, 3 << 30, "icm", "none", "f32");
            let d = decide(Wanted::Auto, &big, &none, &Context { unmeasured: Some((Choice::Gpu, "it goes by a default".into())), ..cx() }).unwrap();
            assert_eq!((d.choice, d.source), (Choice::Gpu, Source::Unmeasured), "{d:?}");
            for unmeasured in [None, Some((Choice::Cpu, "it goes by a default".to_string()))] {
                let d = decide(Wanted::Auto, &big, &none, &Context { unmeasured, ..cx() }).unwrap();
                assert!(d.choice == Choice::Cpu && d.note.as_deref().unwrap().contains("nearest smaller"), "{d:?}");
            }
            // CPU measured.
            let d = decide(Wanted::Auto, &class(4, 1 << 20, "icm", "none", "f32"), &none, &cx()).unwrap();
            assert_eq!(d.choice, Choice::Cpu);
            assert!(d.note.as_deref().unwrap().starts_with("CPU: measured"), "{d:?}");
            // Both measured; split refused here: the CPU with the reason, loudly.
            let turn = class(4, 1 << 20, "chipev", "none", "f32");
            assert_eq!(decide(Wanted::Auto, &turn, &none, &cx()).unwrap().choice, Choice::Both(0.4));
            let r = Refusals { gpu: None, split: Some("no split here".into()) };
            let d = decide(Wanted::Auto, &turn, &r, &cx()).unwrap();
            assert_eq!(d.choice, Choice::Cpu);
            assert!(d.note.as_deref().unwrap().contains("both was measured fastest") && d.warning.is_some(), "{d:?}");
            // Workers.
            let rc = Class::postflop("realize", 2, 3, 1 << 20, "chipev", "none", "f32").with_extra("target=2");
            assert_eq!(decide(Wanted::Auto, &rc, &none, &cx()).unwrap().choice, Choice::Workers { gpu: 1, cpu_threads: 8 });
            // A refusal under auto: the CPU, the reason, a warning; none without a GPU worth telling.
            let r = Refusals { gpu: Some("no Metal device".into()), split: None };
            let d = decide(Wanted::Auto, &river, &r, &cx()).unwrap();
            assert_eq!((d.choice, d.source), (Choice::Cpu, Source::Refused));
            assert_eq!(d.note.as_deref(), Some("auto chose the CPU: no Metal device"));
            assert_eq!(d.warning.as_deref(), Some("GPU not used, solved on the CPU: no Metal device"));
            assert!(decide(Wanted::Auto, &river, &r, &Context { gpu_worth_telling: false, ..cx() }).unwrap().warning.is_none());
            // Under gpu: the CPU with the reason; gpu_only and a required device: an error.
            let d = decide(Wanted::Gpu, &river, &r, &cx()).unwrap();
            assert_eq!((d.choice, d.note.as_deref()), (Choice::Cpu, Some("solved on the CPU: no Metal device")));
            assert!(decide(Wanted::GpuOnly, &river, &r, &cx()).unwrap_err().to_string().starts_with(DEVICE_REFUSED));
            assert!(decide(Wanted::Gpu, &river, &r, &Context { required: true, ..cx() }).unwrap_err().to_string().starts_with(DEVICE_REFUSED));
            let d = decide(Wanted::GpuOnly, &river, &none, &cx()).unwrap();
            assert!(d.strict && d.choice == Choice::Gpu && !d.auto);
            // Both refused: auto decides, prefixed with the refusal.
            let r = Refusals { gpu: None, split: Some("one unit".into()) };
            let d = decide(Wanted::Both, &river, &r, &cx()).unwrap();
            assert_eq!(d.choice, Choice::Gpu);
            assert!(d.note.as_deref().unwrap().starts_with("device both refused: one unit; auto chose the GPU"), "{d:?}");
            assert!(d.auto);
            let d = decide(Wanted::Both, &river, &none, &Context { share: Some(0.3), ..cx() }).unwrap();
            assert_eq!((d.choice, d.both_share(), d.auto), (Choice::Both(0.3), Some(Some(0.3)), false));
            assert_eq!(decide(Wanted::Both, &river, &none, &cx()).unwrap().both_share(), Some(None));
            // cpu asked for: the CPU, no note; an unknown device: an error.
            let d = decide(Wanted::Cpu, &river, &r, &cx()).unwrap();
            assert_eq!((d.choice, d.note.clone(), d.source), (Choice::Cpu, None, Source::Argument));
            crate::choice::check_words::<Wanted>(&[]);
        });
    }

    /// Nodelocks and marginal bunching without a race of their own go by the same tree without them: a win at its own size, or the GPU's from a
    /// smaller one; a small nodelocked tree's CPU win does not stand against the open big tree's GPU win.
    #[test]
    fn a_class_without_its_race_goes_by_the_plain_tree() {
        let _serial = crate::tuning::device_test_guard();
        let none = Refusals::default();
        let of = |mb: u64, bunching: &str, locked: bool| {
            let c = class(4, mb << 20, "chipev", bunching, "f32");
            if locked { c.with_extra("locked") } else { c }
        };
        let choose = |c: &Class| as_on_a_mac(false, || decide(Wanted::Auto, c, &none, &cx())).unwrap();
        let table = json!({"solve/2/turn/small/chipev/none/f32+locked": "cpu", "solve/2/turn/small/chipev/none/f32": "cpu", "solve/2/turn/medium/chipev/none/f32": "gpu"});
        with_override("device", table, || {
            assert_eq!(choose(&of(1, "none", true)).choice, Choice::Cpu, "its own race");
            let d = choose(&of(100, "none", true));
            assert!(d.choice == Choice::Gpu && d.note.as_deref().unwrap().contains("the same tree without nodelocks"), "{d:?}");
            // Two steps away, and at a size only the plain tree has.
            for c in [of(100, "marginal", false), of(100, "marginal", true), of(3000, "marginal", false)] {
                let d = choose(&c);
                assert!(d.choice == Choice::Gpu && d.note.as_deref().unwrap().contains("not measured on this machine"), "{}: {d:?}", c.key());
            }
            assert_eq!(choose(&of(1, "marginal", false)).choice, Choice::Cpu);
        });
        // The open tree's race at this size, before the locked one's on a smaller tree, both ways round; with only smaller ones, a GPU win.
        for (small_locked, medium_open) in [("gpu", "cpu"), ("cpu", "gpu")] {
            let table = json!({"solve/2/turn/small/chipev/none/f32+locked": small_locked, "solve/2/turn/small/chipev/none/f32": small_locked, "solve/2/turn/medium/chipev/none/f32": medium_open});
            with_override("device", table, || {
                assert_eq!(choose(&of(100, "none", true)).choice.name(), medium_open);
                assert_eq!(choose(&of(3000, "none", true)).choice, Choice::Gpu, "both smaller: the GPU's win carries up, the CPU's does not");
            });
        }
        with_override("device", json!({"solve/2/turn/small/chipev/none/f32+locked": "gpu", "solve/2/turn/small/chipev/none/f32": "cpu"}), || {
            let d = choose(&of(100, "none", true));
            assert!(d.choice == Choice::Gpu && d.source == Source::Tuned, "{d:?}");
        });
        // Its own race decides, whatever the plain tree did; 3-way the same.
        let table = json!({"solve/2/turn/small/chipev/marginal/f32": "gpu", "solve/2/turn/small/chipev/none/f32": "cpu", "solve/3/turn/large/chipev/marginal/16bit": "gpu", "solve/3/turn/large/chipev/none/16bit": "cpu"});
        with_override("device", table, || {
            assert_eq!(choose(&of(1, "marginal", false)).choice, Choice::Gpu);
            assert_eq!(choose(&of(1, "none", false)).choice, Choice::Cpu);
            let three = |bunching: &str| Class::multiway(3, 4, 5_000, "chipev", "16bit").with_bunching(bunching);
            assert_eq!((choose(&three("marginal")).choice, choose(&three("none")).choice), (Choice::Gpu, Choice::Cpu));
        });
    }

    /// On a Mac a win of the GPU, alone or shared, stands for its own size only, and the note says why the CPU has the bigger tree; elsewhere it carries up.
    /// A race at the class's own size counts everywhere, and so does exact bunching's win.
    #[test]
    fn a_win_on_a_small_tree_stays_there_on_a_mac() {
        let _serial = crate::tuning::device_test_guard();
        let none = Refusals::default();
        let flop = |mb: u64| class(3, mb << 20, "chipev", "none", "lowmem");
        let on = |mac: bool, c: &Class, cx: &Context| as_on_a_mac(mac, || decide(Wanted::Auto, c, &none, cx)).unwrap();
        let key = "solve/2/flop/medium/chipev/none/lowmem";
        for (won, choice, who) in [
            (json!("gpu"), Choice::Gpu, "the GPU was faster"),
            (json!({"both": 0.3}), Choice::Both(0.3), "the CPU and the GPU together were faster"),
            (json!({"workers": {"gpu": 1}}), Choice::Workers { gpu: 1, cpu_threads: 0 }, "a GPU worker beside the CPU was faster"),
        ] {
            with_override("device", json!({key: won}), || {
                for mac in [true, false] {
                    assert_eq!((on(mac, &flop(500), &cx()).choice, on(mac, &flop(500), &cx()).source), (choice, Source::Tuned), "its own size");
                }
                assert_eq!(on(false, &flop(3000), &cx()).choice, choice);
                let d = on(true, &flop(3000), &cx());
                assert_eq!((d.choice, d.source, d.warning.is_none()), (Choice::Cpu, Source::Unmeasured, true), "{d:?}");
                let note = d.note.as_deref().unwrap();
                assert!(note.starts_with(&format!("auto chose the CPU: {who} on a smaller tree ({key}), but on a Mac the GPU falls behind")), "{note}");
                assert!(note.contains("measures smaller trees only") && note.contains(&format!("{} is not measured on this machine", flop(3000).key())), "{note}");
                assert!(!note.contains("measured fastest"), "{note}");
                // A tree with nodelocks or cheap bunching goes by the plain one the same way.
                let locked = flop(3000).with_extra("locked");
                let d = on(true, &locked, &cx());
                assert!(d.choice == Choice::Cpu && d.note.as_deref().unwrap().contains(&format!("{who} on a smaller tree without nodelocks, but {}", if matches!(choice, Choice::Both(_)) { "that takes no nodelocks" } else { "on a Mac" })), "{d:?}");
                // A default of the caller's for the GPU stands: it was not made from this win.
                let gpu = Context { unmeasured: Some((Choice::Gpu, "it goes by a default".into())), ..cx() };
                assert_eq!(on(true, &flop(3000), &gpu).choice, Choice::Gpu);
            });
        }
        // The plain tree's race at the size itself goes before a smaller win; the class's own at its size before all.
        let locked = class(4, 100 << 20, "chipev", "none", "f32").with_extra("locked");
        let table = json!({"solve/2/turn/small/chipev/none/f32+locked": "gpu", "solve/2/turn/medium/chipev/none/f32": "gpu"});
        with_override("device", table, || {
            let d = on(true, &locked, &cx());
            assert!(d.choice == Choice::Gpu && d.note.as_deref().unwrap().contains("the same tree without nodelocks"), "{d:?}");
        });
        with_override("device", json!({"solve/2/turn/small/chipev/exact/f32": "gpu"}), || {
            assert_eq!(on(true, &class(4, 100 << 20, "chipev", "exact", "f32"), &cx()).choice, Choice::Gpu, "exact bunching");
        });
        // The other postflop paths as `solve`; preflop's wins carry up on a Mac too.
        for path in ["realize", "label"] {
            let at = |mb: u64| Class::postflop(path, 2, 3, mb << 20, "chipev", "none", "f32").with_extra("target=2");
            with_override("device", json!({at(500).key(): {"workers": {"gpu": 1}}}), || {
                assert!(on(true, &at(500), &cx()).choice.uses_gpu() && !on(true, &at(3000), &cx()).choice.uses_gpu() && on(false, &at(3000), &cx()).choice.uses_gpu(), "{path}");
            });
        }
        let raises = |mb: u64| Class::preflop("preflop.nash", 6, mb << 20, "chipev").with_bunching("folded").with_extra("alg=cfrplus").with_extra("tree=raise");
        with_override("device", json!({raises(1).key(): "gpu"}), || {
            for mb in [1, 100, 3000] {
                let d = on(true, &raises(mb), &cx());
                assert!(d.choice == Choice::Gpu && d.source == Source::Tuned && !d.note.as_deref().unwrap().contains("falls behind"), "{mb} MB: {d:?}");
            }
        });
    }

    /// CubeCL's WGSL route on a Mac: refused by the variable that names it, with both routes that exist in the reason;
    /// Linux and Windows keep it, and nothing else is refused.
    #[test]
    fn a_mac_refuses_the_wgsl_route_by_name() {
        let (kernel, runtime) = (|w: &str| environment::GPU_KERNEL.read(w).unwrap(), |w: &str| environment::CUBECL_RUNTIME.read(w).unwrap());
        for (k, r, var) in [
            ("wgpu", "", "THETA_GPU_KERNEL=wgsl"),
            (" WGSL ", "", "THETA_GPU_KERNEL=wgsl"),
            ("", "wgpu", "THETA_CUBECL_RUNTIME=wgpu"),
            ("cubecl", "Wgpu", "THETA_CUBECL_RUNTIME=wgpu"),
            ("metal", "wgpu", "THETA_CUBECL_RUNTIME=wgpu"),
        ] {
            let why = wgpu_refusal(kernel(k), runtime(r), true)
                .unwrap_or_else(|| panic!("{k:?} {r:?}: accepted on a Mac"));
            assert!(why.starts_with(&format!("{var}: ")), "{why}");
            assert!(
                why.contains("native Metal") && why.contains("CubeCL's own Metal runtime"),
                "{why}"
            );
            assert_eq!(wgpu_refusal(kernel(k), runtime(r), false), None);
        }
        for (k, r) in [
            ("", ""),
            ("metal", ""),
            ("metal-bf", ""),
            ("cubecl", "metal"),
            ("cubecl", ""),
            ("metal", "cuda"),
        ] {
            assert_eq!(
                wgpu_refusal(kernel(k), runtime(r), true),
                None,
                "{k:?} {r:?}"
            );
        }
    }

    #[test]
    fn run_fields_are_written_only_with_a_value() {
        let r = RunDevice { device: "gpu".into(), gpu_kernel: Some("cubecl".into()), gpu_share: Some(0.3333), ..RunDevice::default() };
        let v = r.to_json();
        assert_eq!(v, json!({"device": "gpu", "gpu_kernel": "cubecl", "gpu_share": 0.333}));
        assert!(v.as_object().unwrap().keys().all(|k| RUN_FIELDS.contains(&k.as_str())));
    }
}
