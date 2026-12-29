//! **One kernel so far.** `nash_gpu/nash3.metal` (native Metal) has no CubeCL twin: elsewhere the CPU solves, with the reason. A change to it is made in
//! `reference` too, which the tests hold it to bit for bit; a CubeCL kernel, when there is one, takes the same batch and the same tests.
//!
//! The enumerated engine's three-way updates on the GPU (class `preflop.nash`; GPU everywhere plan item 9, the first
//! preflop kernel, 2026-12-22).
//!
//! **What moves.** Each iteration of [`crate::nash::Solver`] ends with `flush`: a batch of independent tasks, the
//! three-way showdown tables (`table_rows`, 55 % of the 6-max benchmark) and the card-removal weights of three players
//! who all put chips in (`triple_changes`, 36 %; results/preflop_speed_2026-12-20). Everything else (the tree walks,
//! the algorithm, the checks) stays on the CPU, which applies the results exactly as before. So the GPU sees one dense
//! batch per iteration and the solver's logic is untouched.
//!
//! **Precision: double-float.** The engine adds these results into running sums for thousands of iterations and checks
//! that every weight stays in `[-1e-12, 1 + 1e-12]` (`add_checked`); the table's entries are small probabilities
//! (about 1e-9 each). An f32 kernel would leave errors near 1e-10 on weights that must cancel to 0, so the kernel works
//! in double-float (a pair of f32, about 48 bits of mantissa: Dekker / Knuth two-sum and an fma two-product), on every
//! input (the table, the reaches, the changes) and every sum. Its answers differ from the CPU's f64 ones by rounding
//! only, about 1e-13 relative per result ([`AGREEMENT`]); the solves stay within the engine's own checks.
//!
//! **Shared host code.** This module packs the tasks into one flat batch ([`Batch`]), checks every index the kernel
//! will read before anything is launched ([`Batch::check`]), and reads the results back ([`Batch::unpack`]). A backend
//! only moves the arrays and runs the kernel: Metal (`metal`, feature `gpu`, macOS). [`reference`] is the kernel
//! written again in Rust, operation for operation (the checked twin: the Metal results must match it bit for bit), and
//! runs on any machine, so the CI checks the arithmetic against the f64 CPU path on Linux too.
//!
//! **Refused**: HRC's compatibility mode (it promises HRC's own bits; the owner's decision 2026-12-22: Pio's and HRC's
//! modes stay on the CPU); no Metal device; a build without the kernel. Device both: no split form.

use crate::preflop3;
use theta_runtime::device::{Class, Context, Decision, Refusals};

/// Hand classes.
pub const N: usize = crate::hands::NUM_CLASSES;
/// Outcomes of a three-way showdown.
pub const OUT: usize = preflop3::OUTCOMES;
/// Unordered triples of hand classes: the rows of the three-way table.
pub const ROWS: usize = N * (N + 1) * (N + 2) / 6;

/// How close a GPU result comes to the CPU's: per task output, relative to the sum of the magnitudes of its terms
/// (double-float rounding: about 2^-44 per operation, a few hundred operations deep; measured below 1e-14 in the
/// tests). A whole solve's strategies and EVs then track the CPU's as a second CPU run with another summation order
/// would; the solve tests hold EVs to [`SOLVE_EV_TOLERANCE`].
pub const AGREEMENT: f64 = 1e-12;

/// The bar of the whole-solve tests: every class's EV of every action, GPU vs CPU, in the model's unit (chips for chip
/// EV, the prize pool's share for ICM), relative to the largest EV of the spot. Fictitious play is deterministic but a
/// near tie between two actions can resolve the other way after a rounding difference, which moves that class's mix
/// for a while; a solve of a few hundred iterations keeps such moves below 1e-6 (measured, results/preflop_gpu_2026-12-22).
pub const SOLVE_EV_TOLERANCE: f64 = 1e-6;

/// A task of one flush, as the engine gives it: a three-way showdown table to update, or a triple's weights.
pub(crate) enum Job<'a> {
    /// `out[x][k] = sum over a, b of delta[a] * other[b] * results(a, x, b)[k]`, skipping products that are 0.
    Table { delta: &'a [f64], other: &'a [f64] },
    /// `weight_c[x] = sum over a, y of delta[a] * freq(a, x, y) * reach_d[y]`, `weight_d` the same with `reach_c`,
    /// both over the pairs where one of the four reaches is positive, and `total = sum_x reach_c[x] * weight_c[x]`.
    Triple {
        delta: &'a [f64],
        reach_c: &'a [f64],
        reach_d: &'a [f64],
    },
}

/// The results of a [`Job`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum JobOut {
    Table(Vec<[f64; OUT]>),
    Triple {
        weight_c: Vec<f64>,
        weight_d: Vec<f64>,
        total: f64,
    },
}

/// One task of a batch as the kernel reads it (`repr(C)`: the shader's `Head`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// 0: a table task; 1: a triple task.
    pub kind: u32,
    /// The changing player's classes with a change (`delta != 0`): `idx[changed..changed + n_changed]`.
    pub changed: u32,
    pub n_changed: u32,
    /// Table tasks: the other player's classes present (`other != 0`); triple tasks: the classes where reach_c or
    /// reach_d is positive (the engine's skip rule). `idx[present..present + n_present]`, ascending.
    pub present: u32,
    pub n_present: u32,
    /// The task's hands in `hands` (double-float pairs): delta, then other (table) or reach_c, reach_d (triple),
    /// [`N`] each.
    pub hands: u32,
    /// The task's results in `out` (double-float pairs): [`N`] x [`OUT`] (table) or [`N`] x 2 (triple: weight_c,
    /// weight_d per class).
    pub out: u32,
    /// Triple tasks: [`N`] flags in `idx` (1: the class is in the present list); table tasks: 0, unused.
    pub member: u32,
}

/// The kinds of [`Head`].
pub const TABLE: u32 = 0;
pub const TRIPLE: u32 = 1;

/// A double-float: `hi + lo`, `|lo| <= ulp(hi) / 2`.
pub type Df = [f32; 2];

/// An f64 as a double-float (exact to about 48 bits; values under f32's smallest normal number, 1.2e-38, lose their
/// low part, which is far below every bar here).
#[inline]
pub fn split(x: f64) -> Df {
    let hi = x as f32;
    [hi, (x - hi as f64) as f32]
}

/// A double-float as an f64 (exact).
#[inline]
pub fn join(d: Df) -> f64 {
    d[0] as f64 + d[1] as f64
}

/// One flush packed for the kernel: what every backend uploads.
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub heads: Vec<Head>,
    pub idx: Vec<u32>,
    pub hands: Vec<Df>,
    /// Length of the results array (double-float pairs).
    pub out_len: usize,
    /// Triple tasks: reach_c in f64, for the total (`unpack`).
    reach_c: Vec<Option<Vec<f64>>>,
}

impl Batch {
    /// Packs `jobs` (each hands slice has [`N`] entries).
    pub(crate) fn pack(jobs: &[Job]) -> Batch {
        let mut b = Batch::default();
        for job in jobs {
            let (kind, lists, out, reach_c): (u32, &[&[f64]], usize, Option<Vec<f64>>) = match job {
                Job::Table { delta, other } => (TABLE, &[*delta, *other][..], N * OUT, None),
                Job::Triple {
                    delta,
                    reach_c,
                    reach_d,
                } => (
                    TRIPLE,
                    &[*delta, *reach_c, *reach_d][..],
                    N * 2,
                    Some(reach_c.to_vec()),
                ),
            };
            let changed = b.idx.len() as u32;
            b.idx
                .extend((0..N).filter(|&h| lists[0][h] != 0.0).map(|h| h as u32));
            let n_changed = b.idx.len() as u32 - changed;
            let present = b.idx.len() as u32;
            let member = if kind == TABLE {
                b.idx
                    .extend((0..N).filter(|&h| lists[1][h] != 0.0).map(|h| h as u32));
                0
            } else {
                // The engine's skip rule in f64: a pair (x, y) counts when one of reach_c / reach_d at x or y is positive.
                let pos: Vec<bool> = (0..N)
                    .map(|h| lists[1][h] > 0.0 || lists[2][h] > 0.0)
                    .collect();
                b.idx.extend((0..N).filter(|&h| pos[h]).map(|h| h as u32));
                let member = b.idx.len() as u32;
                b.idx.extend(pos.iter().map(|&p| u32::from(p)));
                member
            };
            let n_present = if kind == TABLE {
                b.idx.len() as u32 - present
            } else {
                member - present
            };
            let hands = b.hands.len() as u32;
            for list in lists {
                debug_assert_eq!(list.len(), N);
                b.hands.extend(list[..N].iter().map(|&x| split(x)));
            }
            b.heads.push(Head {
                kind,
                changed,
                n_changed,
                present,
                n_present,
                hands,
                out: b.out_len as u32,
                member,
            });
            b.out_len += out;
            b.reach_c.push(reach_c);
        }
        b
    }

    /// Every index the kernel reads, checked before a launch: each task's lists inside `idx`, each class index below
    /// [`N`], its hands and results inside their arrays, every array addressable in 32 bits. The table rows the kernel
    /// reads are `row(a, x, b)` with `a, x, b < N`: below [`ROWS`] by construction (`row_of`), checked in the tests
    /// over every triple.
    pub fn check(&self) -> Result<(), String> {
        let fits = |n: usize, what: &str| {
            if n < u32::MAX as usize {
                Ok(())
            } else {
                Err(format!("preflop GPU batch: {what} past 32-bit indices"))
            }
        };
        fits(self.idx.len(), "class lists")?;
        fits(self.hands.len(), "hands")?;
        fits(self.out_len, "results")?;
        let mut out_end = 0usize;
        for (t, h) in self.heads.iter().enumerate() {
            let bad = |what: &str| Err(format!("preflop GPU batch: task {t}: {what}"));
            let (lists, out) = match h.kind {
                TABLE => (2, N * OUT),
                TRIPLE => (3, N * 2),
                _ => return bad("unknown kind"),
            };
            for (at, n) in [(h.changed, h.n_changed), (h.present, h.n_present)] {
                let (at, n) = (at as usize, n as usize);
                if n > N || at + n > self.idx.len() {
                    return bad("class list outside the batch");
                }
                if self.idx[at..at + n].iter().any(|&c| c as usize >= N) {
                    return bad("class index past 168");
                }
            }
            if h.kind == TRIPLE {
                let at = h.member as usize;
                if at + N > self.idx.len() || self.idx[at..at + N].iter().any(|&f| f > 1) {
                    return bad("membership flags outside the batch or not 0 / 1");
                }
            }
            if h.hands as usize + lists * N > self.hands.len() {
                return bad("hands outside the batch");
            }
            if h.out as usize != out_end || out_end + out > self.out_len {
                return bad("results outside the batch or overlapping");
            }
            out_end += out;
        }
        if out_end != self.out_len {
            return Err("preflop GPU batch: results length does not match the tasks".into());
        }
        Ok(())
    }

    /// The results of each task from the kernel's double-float results (`out`, [`Batch::out_len`] pairs, every one
    /// written: checked first).
    pub(crate) fn unpack(&self, out: &[Df]) -> Result<Vec<JobOut>, String> {
        if out.len() < self.out_len {
            return Err(format!(
                "preflop GPU batch: {} results for {}",
                out.len(),
                self.out_len
            ));
        }
        let hi: Vec<f32> = out[..self.out_len].iter().map(|d| d[0]).collect();
        theta_runtime::gpu_fault::written(&hi, "the preflop three-way results")?;
        if let Some(d) = out[..self.out_len].iter().find(|d| !d[1].is_finite()) {
            return Err(format!(
                "the GPU gave preflop three-way results that are not numbers ({d:?})"
            ));
        }
        Ok(self
            .heads
            .iter()
            .zip(&self.reach_c)
            .map(|(h, rc)| {
                let o = &out[h.out as usize..];
                match h.kind {
                    TABLE => JobOut::Table(
                        (0..N)
                            .map(|x| std::array::from_fn(|k| join(o[x * OUT + k])))
                            .collect(),
                    ),
                    _ => {
                        let weight_c: Vec<f64> = (0..N).map(|x| join(o[x * 2])).collect();
                        let weight_d: Vec<f64> = (0..N).map(|x| join(o[x * 2 + 1])).collect();
                        let rc = rc.as_ref().expect("a triple task keeps its reach");
                        let total = (0..N).map(|x| rc[x] * weight_c[x]).sum();
                        JobOut::Triple {
                            weight_c,
                            weight_d,
                            total,
                        }
                    }
                }
            })
            .collect())
    }
}

/// The renumbering of a triple's 13 outcomes for its seat order, by number ([`preflop3::PERMS`]): the shader's table.
pub const PERMS: [[usize; OUT]; 6] = preflop3::PERMS;

/// The row of the triple `(a, x, b)` (classes below [`N`]) in the sorted table, and its renumbering's number: the same
/// as `preflop3::Table::row_id`, which the shader computes too.
#[inline]
pub fn row_of(a: usize, x: usize, b: usize) -> (usize, usize) {
    let ([h, m, l], perm) = preflop3::sorted_id(a, x, b);
    (h * (h + 1) * (h + 2) / 6 + m * (m + 1) / 2 + l, perm)
}

/// The three-way table as the kernel reads it: each row's 13 outcomes and its frequency (their sum, as
/// `preflop3::Table::frequency` adds them), double-float. 92 MB; a backend builds it once per process.
pub struct DfTables {
    /// `ROWS * OUT` pairs.
    pub results: Vec<Df>,
    /// `ROWS` pairs.
    pub freq: Vec<Df>,
}

/// Fills `results` (`ROWS * OUT` pairs) and `freq` (`ROWS` pairs) from the engine's table (theta's numbers; HRC mode is
/// refused before this).
pub fn fill_tables(table: &preflop3::Table, results: &mut [Df], freq: &mut [Df]) {
    assert!(
        results.len() >= ROWS * OUT && freq.len() >= ROWS,
        "preflop GPU tables too short"
    );
    for h in 0..N {
        for m in 0..=h {
            for l in 0..=m {
                let (row, _) = row_of(h, m, l);
                let (r, perm) = table.row(h, m, l);
                debug_assert_eq!(perm, &preflop3::PERMS[0]);
                for k in 0..OUT {
                    results[row * OUT + k] = split(r[k]);
                }
                freq[row] = split(table.frequency(h, m, l));
            }
        }
    }
}

impl DfTables {
    pub fn new(table: &preflop3::Table) -> DfTables {
        let mut t = DfTables {
            results: vec![[0.0; 2]; ROWS * OUT],
            freq: vec![[0.0; 2]; ROWS],
        };
        fill_tables(table, &mut t.results, &mut t.freq);
        t
    }
}

/// Double-float arithmetic, exactly as the shader writes it (same operations, same order, fma where the shader has
/// one), so [`reference`] gives the shader's bits.
pub mod df {
    use super::Df;

    #[inline]
    pub fn two_sum(a: f32, b: f32) -> Df {
        let s = a + b;
        let v = s - a;
        [s, (a - (s - v)) + (b - v)]
    }

    #[inline]
    pub fn quick_two_sum(a: f32, b: f32) -> Df {
        let s = a + b;
        [s, b - (s - a)]
    }

    #[inline]
    pub fn mul(a: Df, b: Df) -> Df {
        let p = a[0] * b[0];
        let mut e = a[0].mul_add(b[0], -p);
        e = a[0].mul_add(b[1], e);
        e = a[1].mul_add(b[0], e);
        quick_two_sum(p, e)
    }

    /// The accurate addition (both parts two-summed): sums of terms of either sign cancel without losing the low part.
    #[inline]
    pub fn add(a: Df, b: Df) -> Df {
        let s = two_sum(a[0], b[0]);
        let t = two_sum(a[1], b[1]);
        let r = quick_two_sum(s[0], s[1] + t[0]);
        quick_two_sum(r[0], r[1] + t[1])
    }

    #[inline]
    pub fn is_zero(a: Df) -> bool {
        a[0] == 0.0 && a[1] == 0.0
    }
}

/// The kernel in Rust (the checked twin): every result of `batch` from `tables`, in the shader's order of operations.
/// Slow (one thread); for the tests, and as the reference a GPU result must match bit for bit.
pub fn reference(batch: &Batch, tables: &DfTables) -> Vec<Df> {
    let mut out = vec![[0.0f32; 2]; batch.out_len];
    for h in &batch.heads {
        for x in 0..N {
            task_row(batch, tables, h, x, &mut out);
        }
    }
    out
}

/// The twin's results of one task of `batch` (its [`Head::out`] slice), for tests that check a sample of a big batch.
pub fn reference_task(batch: &Batch, tables: &DfTables, task: usize) -> Vec<Df> {
    let h = &batch.heads[task];
    let len = if h.kind == TABLE { N * OUT } else { N * 2 };
    let mut out = vec![[0.0f32; 2]; batch.out_len];
    for x in 0..N {
        task_row(batch, tables, h, x, &mut out);
    }
    out[h.out as usize..][..len].to_vec()
}

/// One thread of the shader: task `h`, class `x`.
fn task_row(batch: &Batch, tables: &DfTables, h: &Head, x: usize, out: &mut [Df]) {
    let hands = &batch.hands[h.hands as usize..];
    let changed = &batch.idx[h.changed as usize..][..h.n_changed as usize];
    if h.kind == TABLE {
        let present = &batch.idx[h.present as usize..][..h.n_present as usize];
        let mut acc = [[0.0f32; 2]; OUT];
        for &a in changed {
            let da = hands[a as usize];
            for &b in present {
                let w = df::mul(da, hands[N + b as usize]);
                if df::is_zero(w) {
                    continue;
                }
                let (row, perm) = row_of(a as usize, x, b as usize);
                let r = &tables.results[row * OUT..][..OUT];
                for k in 0..OUT {
                    acc[k] = df::add(acc[k], df::mul(w, r[PERMS[perm][k]]));
                }
            }
        }
        out[h.out as usize + x * OUT..][..OUT].copy_from_slice(&acc);
    } else {
        let (rc, rd) = (&hands[N..2 * N], &hands[2 * N..3 * N]);
        let present = &batch.idx[h.present as usize..][..h.n_present as usize];
        // x present: every y counts; else only the present y (ascending either way, as the engine adds them).
        let every = batch.idx[h.member as usize + x] != 0;
        let (mut wc, mut wd) = ([0.0f32; 2], [0.0f32; 2]);
        for &a in changed {
            let da = hands[a as usize];
            let ys: Box<dyn Iterator<Item = usize>> = if every {
                Box::new(0..N)
            } else {
                Box::new(present.iter().map(|&y| y as usize))
            };
            for y in ys {
                let (row, _) = row_of(a as usize, x, y);
                let w = df::mul(da, tables.freq[row]);
                wc = df::add(wc, df::mul(w, rd[y]));
                wd = df::add(wd, df::mul(w, rc[y]));
            }
        }
        out[h.out as usize + x * 2] = wc;
        out[h.out as usize + x * 2 + 1] = wd;
    }
}

/// A GPU backend: uploads a checked batch, runs the kernel, gives the raw double-float results.
pub(crate) trait Backend: Send {
    /// The results of `batch` ([`Batch::check`] passed), [`Batch::out_len`] pairs.
    fn run(&mut self, batch: &Batch) -> Result<Vec<Df>, String>;
}

/// Why the GPU cannot run the three-way updates of a solve in mode `compat` (None: it can).
pub fn refusal(compat: theta_runtime::compat::Compat) -> Option<String> {
    if compat.is_hrc() {
        return Some(
            "HRC's compatibility mode promises HRC's own bits: the preflop solve stays on the CPU"
                .into(),
        );
    }
    ready().err()
}

/// Whether this build and machine can run the kernel.
pub fn ready() -> Result<(), String> {
    #[cfg(test)]
    if tests::twin_stands_in() {
        return Ok(());
    }
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    {
        metal::ready()
    }
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    {
        Err("this build has no preflop GPU kernel (Metal: feature gpu, macOS)".into())
    }
}

/// A new backend for this machine (Metal).
pub(crate) fn backend() -> Result<Box<dyn Backend>, String> {
    #[cfg(test)]
    if tests::twin_stands_in() {
        return Ok(Box::new(tests::Twin));
    }
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    {
        Ok(Box::new(metal::MetalBackend::new()?))
    }
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    {
        Err(ready().unwrap_err())
    }
}

/// Whether device warnings are on (`THETA_DEVICE_WARNINGS` not `off`: the test suite's setting).
fn warnings_on() -> bool {
    !std::env::var("THETA_DEVICE_WARNINGS").is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

/// The tree of an enumerated solve, as its device class names it (extra `tree=`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    /// [`crate::tree::TreeRules::PushFold`]: every raise is all-in.
    PushFold,
    /// Any other rules: raise sizes, limps, flat calls (a raise tree whose sizes all end up all-in still counts here:
    /// the conservative side).
    Raise,
}

impl TreeKind {
    pub fn name(self) -> &'static str {
        match self {
            TreeKind::PushFold => "pushfold",
            TreeKind::Raise => "raise",
        }
    }
}

/// The class of an enumerated solve: `preflop.nash/<players>/preflop/<size>/<payoff>/<bunching>/f32+alg=<fp|cfrplus>
/// +tree=<pushfold|raise>`: the size from the tree's bytes (`Solver::memory_bytes`), `payoff` chipev or icm (every
/// tournament model), bunching `none` or `folded` ([`crate::bunching::Bunching::name`]). The algorithm and the tree are
/// in the key because they decide whether the GPU is exact ([`exact`]) and how dense the flushes are.
pub fn class(
    players: usize,
    tree_bytes: usize,
    tournament: bool,
    tree: TreeKind,
    algorithm: crate::nash::AlgorithmKind,
    bunching: crate::bunching::Bunching,
) -> Class {
    let mut c = Class::preflop(
        "preflop.nash",
        players.min(255) as u8,
        tree_bytes as u64,
        if tournament { "icm" } else { "chipev" },
    );
    c.bunching = bunching.name().into();
    c.with_extra(&format!("alg={}", algorithm_name(algorithm)))
        .with_extra(&format!("tree={}", tree.name()))
}

/// `fp` or `cfrplus` (a class key's `alg=` extra; `+` separates extras, so not `cfr+`).
pub fn algorithm_name(algorithm: crate::nash::AlgorithmKind) -> &'static str {
    match algorithm {
        crate::nash::AlgorithmKind::FictitiousPlay => "fp",
        crate::nash::AlgorithmKind::CfrPlus { .. } => "cfrplus",
    }
}

/// Whether the GPU gives the CPU's answer (to rounding, within [`SOLVE_EV_TOLERANCE`]) on solves of this algorithm and
/// tree: CFR+ on any tree (no best response, so no near tie to break), fictitious play on push/fold trees (measured:
/// strategies identical to the bit, results/preflop_gpu_2026-12-22 and _23). Fictitious play on a raise tree is not:
/// its best response can break a near tie the other way once the last bits differ (nash6: EVs 6.8e-4 apart after
/// 100 iterations), so `auto` never chooses the GPU there; `device: "gpu"` still opts in.
pub fn exact(tree: TreeKind, algorithm: crate::nash::AlgorithmKind) -> bool {
    matches!(algorithm, crate::nash::AlgorithmKind::CfrPlus { .. }) || tree == TreeKind::PushFold
}

/// Why `auto` keeps a solve of a class that is not [`exact`] on the CPU.
pub const NOT_EXACT: &str = "fictitious play on a raise tree: the GPU's rounding can break a near tie the other way, so auto keeps the CPU (device gpu opts in)";

/// The device of an enumerated solve of `class` in mode `compat`: the shared decision with this kernel's refusals
/// (`requested` as `theta_runtime::device::requested` gives it). No split form: device both is refused with the
/// reason and auto decides. `exact` ([`exact`]): false keeps `auto` on the CPU whatever the tuning file says
/// ([`NOT_EXACT`]); an explicit `gpu` / `gpu_only` still runs on the GPU.
///
/// `solver_refusal` is what the solver itself says ([`crate::nash::Solver::gpu_refusal`]; `None`: it can run). The
/// bunching effect alone is no refusal (since 2026-12-23): it changes the two-way showdowns, which the CPU updates during
/// the walk, never in a flush. A solve with a bunched end that also has three-way updates is refused
/// ([`BUNCHED_FLUSH_REFUSAL`]): `gpu` and `auto` run it on the CPU with the reason, `gpu_only` is an error.
pub fn decide(
    requested: theta_runtime::device::Wanted,
    class: &Class,
    compat: theta_runtime::compat::Compat,
    exact: bool,
    solver_refusal: Option<String>,
) -> Result<Decision, String> {
    // The build's or the mode's refusal first: the solver's only matters where the GPU could run.
    decide_refused(
        requested,
        class,
        compat,
        exact,
        refusal(compat).or(solver_refusal),
    )
}

/// [`decide`] once every refusal of the GPU is known (`why`; `None`: it can run).
fn decide_refused(
    requested: theta_runtime::device::Wanted,
    class: &Class,
    compat: theta_runtime::compat::Compat,
    exact: bool,
    why: Option<String>,
) -> Result<Decision, String> {
    let cx = Context {
        gpu_worth_telling: ready().is_ok() && warnings_on(),
        gpu_built: cfg!(all(feature = "gpu", target_os = "macos")),
        warn_on_refusal: !compat.is_hrc(),
        ..Context::default()
    };
    let refusals = Refusals { gpu: why, split: Some("the CPU+GPU split is not on preflop solves (device gpu runs the three-way updates on the GPU)".into()) };
    let mut d = theta_runtime::device::decide(requested, class, &refusals, &cx)?;
    // auto chose the GPU (a tuning file says so) for a class where it is not exact: the CPU, with the reason. Only the
    // auto choice: everything else of the decision is as the shared rule gives it.
    if d.auto && d.choice.uses_gpu() && !exact {
        d.choice = theta_runtime::device::Choice::Cpu;
        d.note = Some(format!("auto chose the CPU: {NOT_EXACT}"));
        d.source = theta_runtime::device::Source::Refused;
    }
    Ok(d)
}

/// Why the GPU refuses a solve with a bunched end that has three-way updates of its own: the kernel knows the plain
/// three-way table only. Such ends are the two-way showdowns after a third player put chips in and folded (raise
/// trees; the bunching effect covers them since 2026-12-22). Their flushed part (the triple's weights) reads the plain
/// table on the CPU too, so the refusal is a precaution until that agreement is measured on Metal.
pub const BUNCHED_FLUSH_REFUSAL: &str = "bunching: a two-way showdown after a third player put chips in and folded has bunched and three-way updates, and the GPU kernel knows the plain three-way table only: the solve stays on the CPU";

/// The density threshold: a flush runs on the GPU only when its work ([`flush_ops`]) is at least
/// `GPU_MIN_WORK + GPU_WORK_PER_TASK * tasks`; sparser flushes stay on the CPU, where the launch, the copies and the
/// per-task set-up of the GPU (one thread per task and class, whatever the work) would cost more than the work.
/// Fitted to the cost of single flushes by shape (`flush_cost_by_work`, 60 shapes: the GPU costs about
/// 240 us + 3.7 us per task + 0.0062 us per op, the CPU about 90 us + 0.3 us per task + 0.0155 us per op;
/// results/preflop_gpu_2026-12-23, measured on a loaded machine). `Solver::set_gpu_min_work` changes it per solve.
pub const GPU_MIN_WORK: u64 = 16_000;
/// See [`GPU_MIN_WORK`].
pub const GPU_WORK_PER_TASK: u64 = 360;

/// A flush's work in multiply-adds per class `x` of the updated player: 13 outcomes per (changed, present) class pair
/// of a table task, 2 weights per (changed, any) pair of a triple task ([`GPU_MIN_WORK`]).
pub fn flush_ops(table_pairs: u64, triple_pairs: u64) -> u64 {
    table_pairs * OUT as u64 + triple_pairs * 2
}

/// Whether a flush of `ops` work ([`flush_ops`]) in `tasks` tasks goes to the GPU under the threshold `min_work`,
/// `per_task` ([`GPU_MIN_WORK`]; `min_work` 0: every flush).
pub fn dense_enough(ops: u64, tasks: u64, min_work: u64, per_task: u64) -> bool {
    min_work == 0 || ops >= min_work.saturating_add(per_task.saturating_mul(tasks))
}

/// A flush's (changed x present) class pairs (triple tasks: x every class).
pub fn work(batch: &Batch) -> u64 {
    batch
        .heads
        .iter()
        .map(|h| {
            h.n_changed as u64
                * if h.kind == TABLE {
                    h.n_present as u64
                } else {
                    N as u64
                }
        })
        .sum()
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
pub(crate) mod metal;

#[cfg(test)]
mod tests;
