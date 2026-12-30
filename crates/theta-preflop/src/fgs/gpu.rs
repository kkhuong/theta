//! **One of two kernels.** `fgs/gpu/fgs.metal` (native Metal) and `fgs/gpu/cubecl_backend.rs` (CubeCL): a change to one is made in the other too, or
//! refused there with the reason; what both share goes into this file or `bounds.rs`. The reference is the CPU's `ThresholdSolver`; the tests
//! hold both to it.
//!
//! FGS's threshold solver on the GPU (class `preflop.fgs`; results/fgs_gpu_2026-12-24).
//!
//! **What moves.** A breadth-first valuation ([`Calculator::prepare`]) solves the different future hands of each depth as
//! one batch. The CPU still settles every hand's end states (ICM or the next hands' values: [`EndEquities`]); the device
//! runs the threshold rounds ([`ThresholdSolver::iterate`]) of all of them side by side, and gives back every player's
//! value. Within a round the searches of a hand read the round's thresholds and change none of them, so they are
//! independent: one element of a launch is one search of one hand.
//!
//! **Precision.** With f64 on the device the kernel does the CPU's operations in the CPU's order with no contraction, so
//! its values have the CPU's bits. Without f64 it works in double-float (pairs of f32, about 48 bits).
//!
//! **Bounds.** No device checks an index: `bounds` proves on the host, before every batch on every runtime, that none leaves its
//! buffer. A batch that fails is not launched, and the CPU solves the rest (an error under gpu_only).

// A build without a kernel decides (always the CPU) and packs nothing.
#![cfg_attr(
    not(any(
        test,
        feature = "gpu-cubecl",
        all(feature = "gpu", target_os = "macos")
    )),
    allow(dead_code)
)]

use super::*;
use theta_runtime::gpu_fault::DeviceError;
use theta_runtime::device::{Class, Context, Decision, Refusals, RunDevice};

mod bounds;
#[cfg(feature = "gpu-cubecl")]
pub mod cubecl_backend;
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod metal;

/// Hands side by side in the end equities' layout.
pub const LANES: u32 = 32;
/// Numbers of the pair table, before the cumulative weights and the triple table in the device's one table.
pub const TAB_CUM: u32 = (4 * (N * (N + 1) / 2)) as u32;
pub const TAB_TRIPLE: u32 = TAB_CUM + N as u32;
/// Bit of a threshold word: it is forced and never searched.
const FIXED: u32 = 256;

/// The number format of a kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// IEEE doubles: the CPU's bits.
    F64,
    /// Pairs of f32.
    DoubleFloat,
}

/// A number as the two words the device reads: a double's low and high word, or a double-float's two floats.
#[inline]
pub fn words(x: f64, precision: Precision) -> [u32; 2] {
    match precision {
        Precision::F64 => [x.to_bits() as u32, (x.to_bits() >> 32) as u32],
        Precision::DoubleFloat => {
            let d = crate::nash_gpu::split(x);
            [d[0].to_bits(), d[1].to_bits()]
        }
    }
}

/// [`words`] read back.
#[inline]
pub fn unwords(w: [u32; 2], precision: Precision) -> f64 {
    match precision {
        Precision::F64 => f64::from_bits(w[0] as u64 | (w[1] as u64) << 32),
        Precision::DoubleFloat => f32::from_bits(w[0]) as f64 + f32::from_bits(w[1]) as f64,
    }
}

/// Sizes and index tables every hand with the same number of players shares.
#[derive(Clone, Debug)]
pub struct Shape {
    pub n: usize,
    /// Pairs of seats (calls).
    pub pairs: usize,
    /// Searches of a round: a push per seat, a call per pair, an overcall per triple.
    pub searches: usize,
    /// End equities of a hand: `players x (1, 3 or 13 outcomes)` per set of all-in players.
    pub size: usize,
    /// The kernel's index table: the search of the call `(i, jj)` at `i * n + jj`; the first search of the overcalls after
    /// it at `n * n + i * n + jj`; the six outcome orders of [`preflop3::PERMS`]; each search as `kind | i << 2 | jj << 6 | kk << 10`.
    pub ix: Vec<u32>,
}

impl Shape {
    pub fn new(n: usize) -> Shape {
        assert!((2..=15).contains(&n), "{n} players");
        let pairs = n * (n - 1) / 2;
        let triples = n * (n - 1) * (n - 2) / 6;
        let searches = n + pairs + triples;
        let mut ix = vec![0u32; 2 * n * n + 78 + searches];
        let defs = 2 * n * n + 78;
        for (p, map) in preflop3::PERMS.iter().enumerate() {
            for (k, &m) in map.iter().enumerate() {
                ix[2 * n * n + p * 13 + k] = m as u32;
            }
        }
        let (mut call, mut over) = (n, n + pairs);
        for i in 0..n {
            ix[defs + i] = (i as u32) << 2;
            for jj in 0..n - i - 1 {
                ix[i * n + jj] = call as u32;
                ix[defs + call] = 1 | (i as u32) << 2 | (jj as u32) << 6;
                call += 1;
                ix[n * n + i * n + jj] = over as u32;
                for kk in 0..n - i - jj - 2 {
                    ix[defs + over] = 2 | (i as u32) << 2 | (jj as u32) << 6 | (kk as u32) << 10;
                    over += 1;
                }
            }
        }
        debug_assert_eq!((call, over), (n + pairs, searches));
        Shape {
            n,
            pairs,
            searches,
            size: n * (n + 3 * pairs + 13 * triples),
            ix,
        }
    }
}

/// Up to [`LANES`] hands of one shape, packed: their end equities `[number * LANES + lane]` and first thresholds
/// `[search][lane]`.
pub(super) struct Group {
    eq: Vec<f64>,
    thr: Vec<u32>,
    lanes: usize,
}

impl Group {
    pub(super) fn new(shape: &Shape) -> Group {
        let l = LANES as usize;
        Group {
            eq: vec![0.0; shape.size * l],
            thr: vec![FIXED; shape.searches * l],
            lanes: 0,
        }
    }

    /// Adds the hand of a new solver.
    pub(super) fn push(&mut self, shape: &Shape, s: &ThresholdSolver) {
        let (n, l, lane) = (shape.n, LANES as usize, self.lanes);
        assert!(s.n == n && lane < l && s.iteration == 0);
        let word = |t: i32, fixed: bool| t as u32 | if fixed { FIXED } else { 0 };
        let (mut two, mut three) = (0, 0);
        let mut put = |at: usize, block: (usize, usize), outcomes: usize| {
            for p in 0..n {
                for (o, &e) in s.end.outcomes_of(block, p, outcomes).iter().enumerate() {
                    self.eq[(at * n + p * outcomes + o) * l + lane] = e;
                }
            }
        };
        for i in 0..n {
            // The last seat never pushes: nobody is left to fold to.
            self.thr[i * l + lane] = word(s.push[i], s.push_fixed[i] || i == n - 1);
            put(i, s.end.one[i], 1);
            for jj in 0..n - i - 1 {
                self.thr[(n + two) * l + lane] = word(s.call[i][jj], s.call_fixed[i][jj]);
                put(n + 3 * two, s.end.two[i * n + jj], 3);
                two += 1;
                for kk in 0..n - i - jj - 2 {
                    self.thr[(n + shape.pairs + three) * l + lane] =
                        word(s.over[i][jj][kk], s.over_fixed[i][jj][kk]);
                    put(
                        n + 3 * shape.pairs + 13 * three,
                        s.end.three[(i * n + jj) * n + kk],
                        13,
                    );
                    three += 1;
                }
            }
        }
        self.lanes += 1;
    }
}

/// Hands of one shape for one run of the kernel. Every group is full but the last.
pub(super) struct Batch<'a> {
    pub(super) shape: &'a Shape,
    pub(super) groups: &'a [Group],
}

impl Batch<'_> {
    fn hands(&self) -> usize {
        self.groups.iter().map(|g| g.lanes).sum()
    }

    /// First threshold of search `s` of hand `h`.
    fn threshold(&self, s: usize, h: usize) -> u32 {
        self.groups[h / LANES as usize].thr[s * LANES as usize + h % LANES as usize]
    }
}

/// What a round needs besides the thresholds: the search windows (a byte per kind of search) and the weights of the new
/// and the old threshold in the running averages ([`ThresholdSolver::iterate`]).
#[derive(Clone, Copy, Debug)]
pub struct Round {
    /// Bits 24 to 26: the kinds whose window is the last round's.
    pub windows: u32,
    pub step: f32,
    pub keep: f32,
}

/// The rounds of a hand solved with `count` of them.
pub fn rounds(count: usize) -> Vec<Round> {
    let width = |it: i32, minimum: i32| (169 / (1 + it)).max(minimum) as u32;
    let mut damping = 1.0f32;
    (0..count as i32)
        .map(|it| {
            damping = (damping as f64 + 0.11f32 as f64 * jmath::ln((it + 10) as f64)) as f32;
            let step = 1.0f32 / damping;
            let mut windows = 0;
            for (kind, minimum) in [
                ThresholdSolver::PUSH_WINDOW,
                ThresholdSolver::CALL_WINDOW,
                ThresholdSolver::OVER_WINDOW,
            ]
            .into_iter()
            .enumerate()
            {
                let same = it > 0 && width(it, minimum) == width(it - 1, minimum);
                windows |= width(it, minimum) << (8 * kind) | u32::from(same) << (24 + kind);
            }
            Round {
                windows,
                step,
                keep: 1.0 - step,
            }
        })
        .collect()
}

/// The device's table: the pair table, the cumulative weights, the triple table.
fn table_number(t: &Tables, i: usize) -> f64 {
    let (cum, triple) = (TAB_CUM as usize, TAB_TRIPLE as usize);
    if i < cum {
        t.pair.data[i]
    } else if i < triple {
        t.pair.cumulative[i - cum]
    } else {
        t.triple.data[i - triple]
    }
}

const TABLE_LEN: usize = TAB_TRIPLE as usize + 14 * (N * (N + 1) * (N + 2) / 6);

/// A device that runs [`Batch`]es: it only moves the arrays and runs the kernel.
pub(super) trait Backend: Send {
    fn name(&self) -> String;
    /// Uploads a batch and queues its work, without waiting for it where the device can (the next batch is then uploaded
    /// while this one is solved).
    fn start(&mut self, tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<(), DeviceError>;
    /// Every player's value of every hand of the oldest batch started, `[hand * n + player]`.
    fn finish(&mut self) -> Result<Vec<f64>, DeviceError>;
    /// Forgets the batches started (after a failure).
    fn clear(&mut self);
    /// Gives device memory that no buffer is in back: all of it, or what is over the little that may stay for the next solve.
    fn give_back(&mut self, _all: bool) {}
    /// The most bytes one buffer may have: a batch's end equities have to fit.
    fn largest(&self) -> usize;

    #[cfg(any(test, feature = "gpu-cubecl"))]
    fn run(
        &mut self,
        tables: &Tables,
        batch: &Batch,
        rounds: &[Round],
    ) -> Result<Vec<f64>, DeviceError> {
        self.start(tables, batch, rounds)?;
        self.finish()
    }
}

/// [`backend`]'s device.
static DEVICE: Mutex<Option<Box<dyn Backend>>> = Mutex::new(None);

/// The process's device for FGS: kept, so that its tables and compiled kernels serve every later solve. A new one first has to
/// pass [`self_check`]. One that computes something else is refused for good; one that could not run the check (out of memory while
/// another program uses the card) is an error now and tried again by the next solve.
fn backend() -> Result<std::sync::MutexGuard<'static, Option<Box<dyn Backend>>>, DeviceError> {
    static REFUSED: OnceLock<String> = OnceLock::new();
    let mut d = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
    checked_device(&mut d, &REFUSED, new_backend)?;
    Ok(d)
}

/// Puts a device made by `make` that passed [`self_check`] into `device`, unless one is there or `refused` says why not.
fn checked_device(
    device: &mut Option<Box<dyn Backend>>,
    refused: &OnceLock<String>,
    make: impl FnOnce() -> Result<Box<dyn Backend>, DeviceError>,
) -> Result<(), DeviceError> {
    if let Some(why) = refused.get() {
        return Err(why.clone().into());
    }
    if device.is_none() {
        let mut new = make()?;
        let mut checked = self_check(&mut *new);
        if matches!(checked, Err(DeviceError::NoMemory(_))) {
            new.clear();
            new.give_back(true);
            checked = self_check(&mut *new);
        }
        if let Some(why) = checked? {
            return Err(refused.get_or_init(|| why).clone().into());
        }
        *device = Some(new);
    }
    Ok(())
}

/// The largest gap to the CPU, as a share of the prize pool, a device may have in [`self_check`] (the kernels: under 1e-14).
const CHECK_GAP: f64 = 1e-11;

/// A round for [`self_check`]: with windows of 0 every search answers its own threshold, and the weights put the average of a push
/// at 50 on a half. Its two products and their sum, each rounded, make 36; with either product fused into the sum it is 35.
const HALF: Round = Round {
    windows: 0,
    step: f32::from_bits(0x3e4e_70ae),
    keep: f32::from_bits(0x3f02_2663),
};

/// Why the device's arithmetic is not what the kernels need (`None`: it is), tried before its first solve: 33 hands of 4 players
/// against the CPU, solved with 50 rounds, and with the one round [`HALF`]. No standard promises it: WGSL and Vulkan let a compiler
/// reorder sums (the kernels hide them from it, `fixed`) and leave open how one is rounded, and double-float falls back to f32's
/// seven digits, in silence, where either goes wrong. A fused average (NVIDIA's Vulkan driver did it) shows in one hand of many
/// thousands, so the hands alone would let it pass: hence [`HALF`]. An error: the check could not run.
fn self_check(device: &mut dyn Backend) -> Result<Option<String>, DeviceError> {
    const PLAYERS: usize = 4;
    const BB: i64 = 200_000;
    let table = tables(Compat::Fixed)?;
    let shape = Shape::new(PLAYERS);
    let mut groups: Vec<Group> = Vec::new();
    let (mut solved, mut settled) = (Vec::new(), Vec::new());
    for h in 0..LANES as i64 + 1 {
        let stacks = (0..PLAYERS as i64)
            .map(|i| BB * (2 + (h * 7 + i * 5) % 20) + h * 1_310 + i * 70)
            .collect();
        let mut setup = HandSetup::new(stacks, BB, BB / 2, BB).with_compat(Compat::Fixed);
        setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
        let calc = Calculator::new(&setup, vec![0.5, 0.3, 0.2], 1, 1, None)?;
        let solver = || -> Result<ThresholdSolver<'static>, String> {
            let end = calc.end_equities_batched(&setup, 1, None)?;
            Ok(ThresholdSolver::new(&setup, end, table))
        };
        if h % LANES as i64 == 0 {
            groups.push(Group::new(&shape));
        }
        groups.last_mut().expect("pushed").push(&shape, &solver()?);
        let mut s = solver()?.with_memo();
        for _ in 0..50 {
            s.iterate();
        }
        solved.extend((0..PLAYERS).map(|p| s.value(p, 0)));
        let mut s = solver()?;
        let settle = |t: &mut i32| {
            let (new, old) = (*t as f32 * HALF.step, *t as f32 * HALF.keep);
            *t = round_half_up(new + old);
        };
        s.push.iter_mut().for_each(settle);
        s.call.iter_mut().flatten().for_each(settle);
        s.over.iter_mut().flatten().flatten().for_each(settle);
        settled.extend((0..PLAYERS).map(|p| s.value(p, 0)));
    }
    let batch = Batch {
        shape: &shape,
        groups: &groups,
    };
    for (what, rounds, want) in [
        ("50 rounds", rounds(50), solved),
        ("the threshold averages", vec![HALF], settled),
    ] {
        let ran = device
            .start(table, &batch, &rounds)
            .and_then(|()| device.finish());
        let got = match ran {
            Ok(got) => got,
            // Not a passing failure: a device that writes past its buffers is refused for good.
            Err(e @ DeviceError::PastEnd(_)) => {
                return Ok(Some(format!(
                    "{}: failed FGS's check ({what}: {e})",
                    device.name()
                )))
            }
            Err(e) => return Err(e),
        };
        if got.len() != want.len() {
            return Ok(Some(format!(
                "{}: failed FGS's check against the CPU ({what}: {} values for {})",
                device.name(),
                got.len(),
                want.len()
            )));
        }
        // A NaN is no gap: counted by itself.
        let broken = got.iter().filter(|x| !x.is_finite()).count();
        let gap = (want.iter().zip(&got))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        if broken > 0 || gap > CHECK_GAP {
            return Ok(Some(format!(
                "{}: its arithmetic failed FGS's check against the CPU ({what}: off by up to {gap:.1e} of the prizes, {CHECK_GAP:.0e} is allowed; {broken} of {} values are no numbers)",
                device.name(),
                got.len()
            )));
        }
    }
    Ok(None)
}

/// The most bytes the process's device takes in one buffer.
fn largest() -> Result<usize, String> {
    static LARGEST: OnceLock<usize> = OnceLock::new();
    if let Some(&bytes) = LARGEST.get() {
        return Ok(bytes);
    }
    let bytes = backend()?.as_ref().expect("made above").largest();
    Ok(*LARGEST.get_or_init(|| bytes))
}

/// Native Metal on a Mac (feature `gpu`; `THETA_GPU_KERNEL=cubecl` takes CubeCL there), else CubeCL (CUDA, Vulkan).
#[allow(unreachable_code)]
fn new_backend() -> Result<Box<dyn Backend>, DeviceError> {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if !cfg!(feature = "gpu-cubecl")
        || std::env::var("THETA_GPU_KERNEL").map_or(true, |k| !k.eq_ignore_ascii_case("cubecl"))
    {
        return Ok(Box::new(metal::MetalBackend::new()?));
    }
    #[cfg(feature = "gpu-cubecl")]
    return Ok(Box::new(cubecl_backend::CubeclBackend::best()?));
    Err(
        "this build has no FGS kernel (Metal: feature gpu, macOS; CubeCL: feature gpu-cubecl)"
            .into(),
    )
}

/// Why this build or mode cannot run FGS on the GPU at all.
pub fn refusal(compat: Compat) -> Option<String> {
    if compat.is_hrc() {
        return Some("HRC's compatibility mode stays on the CPU (it promises HRC's own bits and order of work)".into());
    }
    if mode() == FgsMode::Classic {
        return Some("THETA_FGS=classic values one hand at a time: no batches for a GPU".into());
    }
    (!built()).then(|| "this build has no FGS GPU kernel (Metal: feature gpu, macOS; CubeCL: feature gpu-cubecl)".into())
}

/// Whether this build has a kernel.
fn built() -> bool {
    cfg!(any(
        feature = "gpu-cubecl",
        all(feature = "gpu", target_os = "macos")
    ))
}

/// Whether this build and machine have a device for the kernel.
pub fn ready() -> Result<(), String> {
    drop(backend()?);
    Ok(())
}

/// The class of a calculation, for the tuned device table: `preflop.fgs/<players>/preflop/small/icm/none/f32+depth=<1|2|3>`.
/// The depth says how much work there is (each one has 15 to 60 times the hands of the one before), so the size is always
/// `small`; depths past 3 count as 3. Bounties and blind levels change the numbers, not the work: the same class.
pub fn class(players: usize, depth: usize) -> Class {
    Class::preflop("preflop.fgs", players.min(255) as u8, 0, "icm")
        .with_extra(&format!("depth={}", depth.min(3)))
}

/// The device of the FGS valuation of a hand of `players` to `depth`: the shared decision with this kernel's refusals.
/// `requested` as [`theta_runtime::device::requested`] gives it; `auto` takes the tuning file's measured pick, the CPU
/// without one.
pub fn decide(
    requested: theta_runtime::device::Wanted,
    players: usize,
    depth: usize,
    compat: Compat,
) -> Result<Decision, String> {
    let warnings =
        !std::env::var("THETA_DEVICE_WARNINGS").is_ok_and(|v| v.eq_ignore_ascii_case("off"));
    decide_on(
        requested,
        players,
        depth,
        refusal(compat),
        compat,
        warnings,
        ready,
    )
}

/// [`decide`], given why this build or mode cannot (`never`) and how to look for the device. It is looked for once at most: one that
/// fails does so after a whole [`self_check`].
fn decide_on(
    requested: theta_runtime::device::Wanted,
    players: usize,
    depth: usize,
    never: Option<String>,
    compat: Compat,
    warnings: bool,
    ready: impl Fn() -> Result<(), String>,
) -> Result<Decision, String> {
    let class = class(players, depth);
    let found = std::cell::OnceCell::new();
    let ready = || found.get_or_init(&ready).clone();
    let asked = requested != theta_runtime::device::Wanted::Cpu;
    // The device is looked for only when it matters: starting one takes time.
    let tuned = || theta_runtime::tuning::tuned(&class).is_some_and(|(c, _)| c.uses_gpu());
    let why = never.or_else(|| {
        if asked && (requested != theta_runtime::device::Wanted::Auto || tuned()) {
            ready().err()
        } else {
            None
        }
    });
    let cx = Context {
        gpu_worth_telling: warnings && asked && requested != theta_runtime::device::Wanted::Auto && ready().is_ok(),
        gpu_built: built(),
        warn_on_refusal: !compat.is_hrc(),
        ..Context::default()
    };
    let split = "FGS has no CPU+GPU split (device gpu already works out the end states on the CPU)";
    theta_runtime::device::decide(
        requested,
        &class,
        &Refusals {
            gpu: why,
            split: Some(split.into()),
        },
        &cx,
    )
}

/// What the device did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Future hands solved on the device, and in how many batches.
    pub hands: u64,
    pub batches: u64,
    /// Hands of batches too small for the device ([`Run::min_hands`]), left to the CPU.
    pub small: u64,
    /// Seconds the device's calls took (uploads and reading back included).
    pub seconds: f64,
    /// Seconds of the breadth-first valuation spent on batches for the device (the CPU's end states side by side).
    pub wall: f64,
    /// The device that ran them.
    pub device: Option<String>,
    /// The first failure: the CPU valued every hand after it.
    pub failed: Option<String>,
}

/// The device decision of some calculations and what came of it.
#[derive(Debug, Default)]
pub struct Run {
    decision: Option<RunDevice>,
    on_device: bool,
    /// `gpu_only`: a failure is an error.
    strict: bool,
    /// Hands of one number of players a batch needs to go to the device.
    pub min_hands: usize,
    /// Bytes of end equities per batch: the device is busier with more hands at once.
    pub batch_bytes: usize,
    stats: Mutex<Stats>,
    /// Tests: a device in place of the process's own.
    #[cfg(test)]
    test_device: tests::Stand,
}

/// Hands per CPU thread a batch needs before the device is the faster one (results/fgs_gpu_2026-12-24): a round costs a
/// device the same time for a few hands as for hundreds.
pub const MIN_HANDS_PER_THREAD: usize = 64;

/// The hands a batch needs under `gpu` and `auto` ([`MIN_HANDS_PER_THREAD`] for each thread FGS runs on).
pub fn hands_that_pay() -> usize {
    MIN_HANDS_PER_THREAD * crate::resources::threads_for(crate::tuning::Workload::Fgs)
}

impl Run {
    /// The device for every batch of at least `min_hands` hands.
    pub fn new(min_hands: usize) -> Run {
        Run {
            on_device: true,
            min_hands,
            batch_bytes: BATCH_BYTES,
            ..Run::default()
        }
    }

    /// As decided; `shown`: the answer says so ([`Self::block`]). `gpu_only` sends every batch, however small: the size from
    /// which the device is faster is no reason to leave the one asked for.
    pub fn of(d: &Decision, shown: bool) -> Run {
        Run {
            decision: shown.then(|| RunDevice::of(d)),
            on_device: d.choice.uses_gpu(),
            strict: d.strict,
            min_hands: if d.strict { 1 } else { hands_that_pay() },
            batch_bytes: BATCH_BYTES,
            ..Run::default()
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Stats> {
        self.stats.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stats(&self) -> Stats {
        self.lock().clone()
    }

    /// The most bytes its device takes in one buffer.
    fn largest_buffer(&self) -> Result<usize, String> {
        #[cfg(test)]
        if let Some(d) = self.test_device.0.lock().unwrap().as_ref() {
            return Ok(d.largest());
        }
        largest()
    }

    /// The error of a calculation that may not leave its device.
    pub(super) fn strict_failure(&self) -> Option<String> {
        let why = self.strict.then(|| self.lock().failed.clone()).flatten()?;
        Some(theta_runtime::fault::said::gpu().text(format!(
            "{}gpu_only: FGS on the GPU failed: {why}",
            theta_runtime::device::DEVICE_REFUSED
        )))
    }

    /// The answer's `run.fgs`: the decision and what the device did, a failure included (the CPU valued the rest).
    pub fn block(&self) -> Option<serde_json::Value> {
        let mut run = self.decision.clone()?;
        let s = self.stats();
        if let Some(why) = &s.failed {
            run.gpu_failure = Some(serde_json::json!({"device": "gpu", "error": why}));
        }
        if self.on_device && s.hands == 0 {
            run.device = "cpu".into();
            if s.failed.is_none() {
                run.device_note.get_or_insert_with(|| {
                    format!("solved on the CPU: no batch of future hands reached the {} the GPU needs to pay", self.min_hands)
                });
            }
        }
        run.gpu_kernel = s.device.clone();
        let mut v = run.to_json();
        if self.on_device {
            v["gpu_hands"] = s.hands.into();
            v["cpu_small_batch_hands"] = s.small.into();
        }
        Some(v)
    }
}

thread_local! {
    static CURRENT: std::cell::RefCell<Option<std::sync::Arc<Run>>> = const { std::cell::RefCell::new(None) };
}

/// [`Backend::give_back`] of the process's device, if it is made and no other solve is on it (that one asks when it ends).
fn give_back(all: bool) {
    if let Ok(mut device) = DEVICE.try_lock() {
        if let Some(d) = device.as_mut() {
            d.give_back(all);
        }
    }
}

/// The calculators `f` makes on this thread go by `run`. Before it and after it the device's free memory goes back.
pub fn with<T>(run: &std::sync::Arc<Run>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<std::sync::Arc<Run>>);
    impl Drop for Back {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = self.0.take());
            give_back(false);
        }
    }
    let _back = Back(CURRENT.with(|c| c.replace(Some(run.clone()))));
    if run.on_device {
        give_back(true);
    }
    f()
}

pub(super) fn current() -> Option<std::sync::Arc<Run>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// The threshold step alone, for measurements: `hands` future hands of `n` players (ICM after them), solved with 50
/// rounds by the CPU on one thread (the default order of work) and by the device. Returns the CPU's seconds, the
/// device's seconds (its second run), those of the same batch without any round (its transfers), and the largest gap.
#[cfg(feature = "gpu-cubecl")]
pub fn threshold_probe(
    n: usize,
    hands: usize,
    precision: Precision,
) -> Result<(f64, f64, f64, f64), String> {
    let mut device = cubecl_backend::CubeclBackend::new(precision)?;
    let bb = 200_000i64;
    let payouts: Vec<f64> = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0][..n].to_vec();
    let table = tables(Compat::Fixed)?;
    let distinct = hands.min(256);
    let shape = Shape::new(n);
    let make = |h: usize| -> Result<ThresholdSolver<'static>, String> {
        let stacks = (0..n)
            .map(|i| bb * (6 + ((h * 7 + i * 5) % 20) as i64) + (h * 131 + i) as i64)
            .collect();
        let mut setup = HandSetup::new(stacks, bb, bb / 2, bb);
        setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
        let calc = Calculator::new(&setup, payouts.clone(), 1, 1, None)?;
        Ok(ThresholdSolver::new(
            &setup,
            calc.end_equities_batched(&setup, 1, None)?,
            table,
        ))
    };
    let (mut values, mut cpu) = (Vec::new(), 0.0);
    let mut groups: Vec<Group> = Vec::new();
    for h in 0..distinct {
        let s = make(h)?;
        if h % LANES as usize == 0 {
            groups.push(Group::new(&shape));
        }
        groups.last_mut().expect("pushed").push(&shape, &s);
        if h < 64 {
            let t = std::time::Instant::now();
            let mut s = s.with_memo();
            for _ in 0..50 {
                s.iterate();
            }
            values.extend((0..n).map(|p| s.value(p, 0)));
            cpu += t.elapsed().as_secs_f64() / 64.0f64.min(distinct as f64);
        }
    }
    while groups.len() * (LANES as usize) < hands {
        let k = groups.len() % (distinct / LANES as usize);
        let again = Group {
            eq: groups[k].eq.clone(),
            thr: groups[k].thr.clone(),
            lanes: groups[k].lanes,
        };
        groups.push(again);
    }
    let batch = Batch {
        shape: &shape,
        groups: &groups,
    };
    device.run(table, &batch, &rounds(50))?;
    let t = std::time::Instant::now();
    let out = device.run(table, &batch, &rounds(50))?;
    let seconds = t.elapsed().as_secs_f64();
    let gap = values
        .iter()
        .zip(&out)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    let t = std::time::Instant::now();
    device.run(table, &batch, &[])?;
    Ok((cpu * hands as f64, seconds, t.elapsed().as_secs_f64(), gap))
}

/// [`Run::batch_bytes`] of a real solve. The host holds up to three batches: one being filled, one waiting, one uploading.
const BATCH_BYTES: usize = 256 << 20;

/// The prize pools (bounties included) a device takes. A pair of f32 overflows above this range, and below it loses its low part to
/// underflow without a sign; f64 needs no more room.
const PRIZES: std::ops::RangeInclusive<f64> = 1e-25..=1e30;

impl Calculator {
    /// An error for prizes outside [`PRIZES`] (none at all is fine: every value is 0).
    fn prizes_fit(&self, items: &[Item]) -> Result<(), String> {
        let bounties = |item: &Item| match &item.bounty {
            None => 0.0,
            Some(Bounty::Knockout(amount)) => amount * item.stacks.len() as f64,
            Some(Bounty::Progressive { bounties, .. }) => bounties.iter().sum(),
        };
        let pool =
            self.payouts.iter().sum::<f64>() + items.iter().map(bounties).fold(0.0, f64::max);
        if pool == 0.0 || PRIZES.contains(&pool) {
            return Ok(());
        }
        Err(format!(
            "the prizes add up to {pool:.1e}: the GPU takes {:.0e} to {:.0e} (give them in another unit)",
            PRIZES.start(),
            PRIZES.end()
        ))
    }

    /// Solves the hands `items` of `depth` on the device, by number of players, and remembers their values. The CPU's
    /// threads work out the next batch's end states while the device solves the one before. Hands it leaves out (a batch
    /// under `min_hands`, everything after a failure) are not in the cache afterwards. A device without memory gives its free pages back
    /// and is asked once more for what is left.
    pub(super) fn solve_on_device(&self, run: &Run, items: &[Item], depth: usize, threads: usize) {
        let start = std::time::Instant::now();
        let mut by_players: std::collections::BTreeMap<usize, Vec<&Item>> =
            std::collections::BTreeMap::new();
        for item in items {
            by_players.entry(item.stacks.len()).or_default().push(item);
        }
        if !run.on_device || run.lock().failed.is_some() {
            return;
        }
        by_players.retain(|_, v| {
            let enough = v.len() >= run.min_hands.max(1);
            if !enough {
                run.lock().small += v.len() as u64;
            }
            enough
        });
        if by_players.is_empty() {
            return;
        }
        let rounds = rounds(Self::iterations(depth));
        let mut shapes: Vec<(Shape, Vec<&Item>)> = by_players
            .into_iter()
            .map(|(n, v)| (Shape::new(n), v))
            .collect();
        let fail = |why: String| {
            run.lock().failed.get_or_insert(why);
        };
        if let Err(e) = self.prizes_fit(items) {
            return fail(e);
        }
        let table = match tables(self.template.compat) {
            Ok(t) => t,
            Err(e) => return fail(e),
        };
        let batch_bytes = match run.largest_buffer() {
            Ok(most) => run.batch_bytes.min(most),
            Err(e) => return fail(e),
        };
        let batches = (table, &rounds[..], batch_bytes);
        let mut done = self.solve_batches(run, &shapes, batches, depth, threads);
        if matches!(done, Err(DeviceError::NoMemory(_))) && !self.stopped() {
            {
                let cache = self.cache[depth].lock().unwrap();
                let left = |i: &&Item| !cache.contains_key(&Self::cache_key(&i.stacks, i.skip_sb, i.bounty.as_ref()));
                shapes.iter_mut().for_each(|(_, items)| items.retain(left));
            }
            done = self.solve_batches(run, &shapes, batches, depth, threads);
        }
        if let Err(e) = done {
            fail(e.into());
        }
        run.lock().wall += start.elapsed().as_secs_f64();
    }

    /// The batches of [`Self::solve_on_device`]: the hands of `shapes` with the tables, rounds and bytes a batch of `batches`. An error is the
    /// device's; what it solved before is in the cache.
    fn solve_batches(
        &self,
        run: &Run,
        shapes: &[(Shape, Vec<&Item>)],
        (table, rounds, batch_bytes): (&'static Tables, &[Round], usize),
        depth: usize,
        threads: usize,
    ) -> Result<(), DeviceError> {
        let failed = Mutex::new(None);
        let fail = |why: DeviceError| {
            failed.lock().unwrap().get_or_insert(why);
        };
        type Work<'w> = (&'w Shape, &'w [&'w Item], Vec<Group>);
        std::thread::scope(|scope| {
            // One batch waits while one runs.
            let (send, receive) = std::sync::mpsc::sync_channel::<Work>(1);
            let fail = &fail;
            scope.spawn(move || {
                #[cfg(test)]
                let mut stand = run.test_device.0.lock().unwrap();
                #[cfg(test)]
                let own = if stand.is_some() {
                    Ok(None)
                } else {
                    backend().map(Some)
                };
                #[cfg(not(test))]
                let own = backend().map(Some);
                let mut own = match own {
                    Ok(d) => d,
                    Err(e) => return fail(e),
                };
                let device = own.as_mut().and_then(|d| d.as_mut());
                #[cfg(test)]
                let device = device.or(stand.as_mut());
                let device = device.expect("made above");
                let store = |out: Vec<f64>, n: usize, items: &[&Item]| -> Result<(), String> {
                    if out.len() != items.len() * n {
                        return Err(format!(
                            "the FGS kernel gave {} values for {} hands",
                            out.len(),
                            items.len()
                        ));
                    }
                    let values: Vec<Vec<f64>> = out
                        .chunks(n)
                        .map(|v| Self::checked(v.to_vec()))
                        .collect::<Result<_, _>>()?;
                    let mut cache = self.cache[depth].lock().unwrap();
                    for (item, v) in items.iter().zip(values) {
                        cache.insert(
                            Self::cache_key(&item.stacks, item.skip_sb, item.bounty.as_ref()),
                            v,
                        );
                    }
                    self.simulated.fetch_add(items.len(), std::sync::atomic::Ordering::Relaxed);
                    let mut s = run.lock();
                    s.hands += items.len() as u64;
                    s.batches += 1;
                    Ok(())
                };
                run.lock().device.get_or_insert_with(|| device.name());
                // Up to two batches on the device.
                let mut started: std::collections::VecDeque<(usize, &[&Item])> =
                    std::collections::VecDeque::new();
                let go = || -> Result<(), DeviceError> {
                    let mut left = receive.into_iter();
                    loop {
                        let next = left.next();
                        let last = next.is_none();
                        let t = std::time::Instant::now();
                        if let Some((shape, items, groups)) = next {
                            device.start(
                                table,
                                &Batch {
                                    shape,
                                    groups: &groups,
                                },
                                rounds,
                            )?;
                            started.push_back((shape.n, items));
                        }
                        while started.len() > usize::from(!last) {
                            let (n, items) = started.pop_front().expect("not empty");
                            store(device.finish()?, n, items)?;
                        }
                        run.lock().seconds += t.elapsed().as_secs_f64();
                        if last {
                            return Ok(());
                        }
                    }
                };
                if let Err(e) = go() {
                    device.clear();
                    if matches!(e, DeviceError::NoMemory(_)) {
                        device.give_back(true);
                    }
                    fail(e);
                }
            });
            for (shape, items) in shapes {
                let lanes = LANES as usize;
                let size = (batch_bytes / (shape.size * 8 * lanes)).max(1) * lanes;
                for batch in items.chunks(size) {
                    let packs: Vec<&[&Item]> = batch.chunks(lanes).collect();
                    let groups = parallel_map(&packs, threads, |pack| {
                        let mut g = Group::new(shape);
                        for item in *pack {
                            if self.stopped() {
                                return Err(self.stopped.to_string());
                            }
                            let setup = self.setup_at(depth, &item.stacks, item.skip_sb);
                            let end =
                                self.end_equities_batched(&setup, depth, item.bounty.as_ref())?;
                            g.push(shape, &ThresholdSolver::new(&setup, end, table));
                        }
                        Ok(g)
                    });
                    // A stop, or an end state that cannot be valued: the CPU's path meets it again and reports it. A
                    // closed channel: the device failed, which is noted.
                    let Ok(groups) = groups.into_iter().collect::<Result<Vec<_>, String>>() else {
                        return;
                    };
                    if send.send((shape, batch, groups)).is_err() {
                        return;
                    }
                }
            }
            drop(send);
        });
        failed.into_inner().unwrap().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod reference;
#[cfg(test)]
mod tests;
