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

use super::*;

#[cfg(feature = "gpu-cubecl")]
pub mod cubecl_backend;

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
        Shape { n, pairs, searches, size: n * (n + 3 * pairs + 13 * triples), ix }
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
        Group { eq: vec![0.0; shape.size * l], thr: vec![FIXED; shape.searches * l], lanes: 0 }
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
                    self.thr[(n + shape.pairs + three) * l + lane] = word(s.over[i][jj][kk], s.over_fixed[i][jj][kk]);
                    put(n + 3 * shape.pairs + 13 * three, s.end.three[(i * n + jj) * n + kk], 13);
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
            for (kind, minimum) in [ThresholdSolver::PUSH_WINDOW, ThresholdSolver::CALL_WINDOW, ThresholdSolver::OVER_WINDOW].into_iter().enumerate() {
                let same = it > 0 && width(it, minimum) == width(it - 1, minimum);
                windows |= width(it, minimum) << (8 * kind) | u32::from(same) << (24 + kind);
            }
            Round { windows, step, keep: 1.0 - step }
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
    /// Every player's value of every hand, `[hand * n + player]`.
    fn run(&mut self, tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<Vec<f64>, String>;
}

/// The process's device for FGS: kept, so that its tables and compiled kernels serve every later solve.
fn backend() -> Result<std::sync::MutexGuard<'static, Option<Box<dyn Backend>>>, String> {
    static DEVICE: Mutex<Option<Box<dyn Backend>>> = Mutex::new(None);
    let mut d = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
    if d.is_none() {
        #[cfg(feature = "gpu-cubecl")]
        {
            *d = Some(Box::new(cubecl_backend::CubeclBackend::best()?));
        }
        #[cfg(not(feature = "gpu-cubecl"))]
        return Err("this build has no FGS kernel".into());
    }
    Ok(d)
}

/// What the device did in the calculations made under [`with`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Future hands solved on the device, and in how many batches.
    pub hands: u64,
    pub batches: u64,
    /// Seconds the device's calls took (uploads and reading back included).
    pub seconds: f64,
    /// Seconds of the breadth-first valuation spent on batches for the device (the CPU's end states side by side).
    pub wall: f64,
    /// The first failure: the CPU valued every hand after it.
    pub failed: Option<String>,
}

/// The device's part of some calculations.
#[derive(Debug, Default)]
pub struct Run {
    /// Hands of one number of players a batch needs to go to the device.
    pub min_hands: usize,
    stats: Mutex<Stats>,
}

impl Run {
    pub fn new(min_hands: usize) -> Run {
        Run { min_hands, stats: Mutex::default() }
    }

    pub fn stats(&self) -> Stats {
        self.stats.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The threshold step alone, for measurements: `hands` future hands of `n` players (ICM after them), solved with 50
/// rounds by the CPU on one thread (the default order of work) and by the device. Returns the CPU's seconds, the
/// device's seconds (its second run), and the largest gap.
#[cfg(feature = "gpu-cubecl")]
pub fn threshold_probe(n: usize, hands: usize, precision: Precision) -> Result<(f64, f64, f64), String> {
    let mut device = cubecl_backend::CubeclBackend::new(precision)?;
    let bb = 200_000i64;
    let payouts: Vec<f64> = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0][..n].to_vec();
    let table = tables(Compat::Fixed)?;
    let distinct = hands.min(256);
    let shape = Shape::new(n);
    let make = |h: usize| -> Result<ThresholdSolver<'static>, String> {
        let stacks = (0..n).map(|i| bb * (6 + ((h * 7 + i * 5) % 20) as i64) + (h * 131 + i) as i64).collect();
        let mut setup = HandSetup::new(stacks, bb, bb / 2, bb);
        setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
        let calc = Calculator::new(&setup, payouts.clone(), 1, 1, None)?;
        Ok(ThresholdSolver::new(&setup, calc.end_equities_batched(&setup, 1, None)?, table))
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
        let again = Group { eq: groups[k].eq.clone(), thr: groups[k].thr.clone(), lanes: groups[k].lanes };
        groups.push(again);
    }
    let batch = Batch { shape: &shape, groups: &groups };
    device.run(table, &batch, &rounds(50))?;
    let t = std::time::Instant::now();
    let out = device.run(table, &batch, &rounds(50))?;
    let seconds = t.elapsed().as_secs_f64();
    let gap = values.iter().zip(&out).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    Ok((cpu * hands as f64, seconds, gap))
}

thread_local! {
    static CURRENT: std::cell::RefCell<Option<std::sync::Arc<Run>>> = const { std::cell::RefCell::new(None) };
}

/// The calculators `f` makes on this thread solve their batches on the device, counted in `run`.
pub fn with<T>(run: &std::sync::Arc<Run>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<std::sync::Arc<Run>>);
    impl Drop for Back {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(CURRENT.with(|c| c.replace(Some(run.clone()))));
    f()
}

pub(super) fn current() -> Option<std::sync::Arc<Run>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Bytes of end equities per batch.
const BATCH_BYTES: usize = 256 << 20;

impl Calculator {
    /// Solves the hands `items` of `depth` on the device, by number of players, and remembers their values. The CPU's
    /// threads work out the next batch's end states while the device solves the one before. Hands it leaves out (a batch
    /// under `min_hands`, everything after a failure) are not in the cache afterwards.
    pub(super) fn solve_on_device(&self, run: &Run, items: &[Item], depth: usize, threads: usize) {
        let start = std::time::Instant::now();
        let mut by_players: std::collections::BTreeMap<usize, Vec<&Item>> = std::collections::BTreeMap::new();
        for item in items {
            by_players.entry(item.stacks.len()).or_default().push(item);
        }
        by_players.retain(|_, v| v.len() >= run.min_hands.max(1));
        if by_players.is_empty() || run.stats().failed.is_some() {
            return;
        }
        let rounds = rounds(Self::iterations(depth));
        let shapes: Vec<(Shape, Vec<&Item>)> = by_players.into_iter().map(|(n, v)| (Shape::new(n), v)).collect();
        let fail = |why: String| {
            run.stats.lock().unwrap_or_else(|e| e.into_inner()).failed.get_or_insert(why);
        };
        let table = match tables(self.template.compat) {
            Ok(t) => t,
            Err(e) => return fail(e),
        };
        type Work<'w> = (&'w Shape, &'w [&'w Item], Vec<Group>);
        std::thread::scope(|scope| {
            // One batch waits while one runs.
            let (send, receive) = std::sync::mpsc::sync_channel::<Work>(1);
            let fail = &fail;
            let rounds = &rounds;
            scope.spawn(move || {
                let mut device = match backend() {
                    Ok(d) => d,
                    Err(e) => return fail(e),
                };
                for (shape, items, groups) in receive {
                    let t = std::time::Instant::now();
                    let out = device.as_mut().expect("made above").run(table, &Batch { shape, groups: &groups }, rounds);
                    let seconds = t.elapsed().as_secs_f64();
                    let stored = out.and_then(|out| {
                        if out.len() != items.len() * shape.n {
                            return Err(format!("the FGS kernel gave {} values for {} hands", out.len(), items.len()));
                        }
                        let values: Vec<Vec<f64>> = out.chunks(shape.n).map(|v| Self::checked(v.to_vec())).collect::<Result<_, _>>()?;
                        let mut cache = self.cache[depth].lock().unwrap();
                        for (item, v) in items.iter().zip(values) {
                            cache.insert(Self::cache_key(&item.stacks, item.skip_sb, item.bounty.as_ref()), v);
                        }
                        Ok(())
                    });
                    if let Err(e) = stored {
                        return fail(e);
                    }
                    let mut s = run.stats.lock().unwrap_or_else(|e| e.into_inner());
                    s.hands += items.len() as u64;
                    s.batches += 1;
                    s.seconds += seconds;
                }
            });
            for (shape, items) in &shapes {
                let lanes = LANES as usize;
                let size = (BATCH_BYTES / (shape.size * 8 * lanes)).max(1) * lanes;
                for batch in items.chunks(size) {
                    let packs: Vec<&[&Item]> = batch.chunks(lanes).collect();
                    let groups = parallel_map(&packs, threads, |pack| {
                        let mut g = Group::new(shape);
                        for item in *pack {
                            if self.stopped() {
                                return Err(self.stopped.to_string());
                            }
                            let setup = self.setup_at(depth, &item.stacks, item.skip_sb);
                            let end = self.end_equities_batched(&setup, depth, item.bounty.as_ref())?;
                            g.push(shape, &ThresholdSolver::new(&setup, end, table));
                        }
                        Ok(g)
                    });
                    // A stop, or an end state that cannot be valued: the CPU's path meets it again and reports it. A
                    // closed channel: the device failed, which is noted.
                    let Ok(groups) = groups.into_iter().collect::<Result<Vec<_>, String>>() else { return };
                    if send.send((shape, batch, groups)).is_err() {
                        return;
                    }
                }
            }
            drop(send);
        });
        run.stats.lock().unwrap_or_else(|e| e.into_inner()).wall += start.elapsed().as_secs_f64();
    }
}

#[cfg(test)]
mod tests;
