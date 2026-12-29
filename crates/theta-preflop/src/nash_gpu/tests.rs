//! The preflop GPU kernel's tests: the layout, the host's bounds checks, the double-float twin against the engine's f64
//! tasks (any machine), Metal against the twin bit for bit, and whole solves on Metal against the CPU (chip EV and
//! ICM, antes, a dead small blind; fictitious play and CFR+).

use super::*;
use crate::betting::{AnteType, HandSetup};
use crate::nash::{AlgorithmKind, EquityModel, Solver};
use theta_runtime::compat::Compat;

/// A push/fold fictitious-play class without bunching (the tests' plain class).
fn pf_class(players: usize, bytes: usize, icm: bool) -> Class {
    class(
        players,
        bytes,
        icm,
        TreeKind::PushFold,
        AlgorithmKind::FictitiousPlay,
        crate::bunching::Bunching::None,
    )
}

fn table() -> &'static preflop3::Table {
    preflop3::table(Compat::Fixed).expect("the three-way table is built into the program")
}

/// A deterministic generator for test inputs.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Hands with `share` of the classes nonzero: reaches in [0, 1], or changes in [-0.5, 0.5] when `signed`.
fn hands(g: &mut Lcg, share: f64, signed: bool) -> Vec<f64> {
    (0..N)
        .map(|_| {
            if g.next() >= share {
                return 0.0;
            }
            let v = g.next();
            if signed { v - 0.5 } else { v }
        })
        .collect()
}

/// The sorted triples in order are rows 0, 1, 2, ...; every seat order of a triple gives its row and the renumbering
/// `preflop3::sorted_id` gives; every row is below `ROWS`.
#[test]
fn rows_follow_the_table_layout() {
    let mut next = 0;
    for h in 0..N {
        for m in 0..=h {
            for l in 0..=m {
                assert_eq!(row_of(h, m, l), (next, 0));
                next += 1;
            }
        }
    }
    assert_eq!(next, ROWS);
    let t = table();
    let mut tables = DfTables {
        results: vec![[0.0; 2]; ROWS * OUT],
        freq: vec![[0.0; 2]; ROWS],
    };
    fill_tables(t, &mut tables.results, &mut tables.freq);
    for (a, x, b) in [
        (0, 0, 0),
        (168, 0, 5),
        (3, 168, 168),
        (12, 7, 99),
        (99, 7, 12),
        (7, 99, 12),
    ] {
        let (row, perm) = row_of(a, x, b);
        assert!(row < ROWS);
        assert_eq!(perm, preflop3::sorted_id(a, x, b).1);
        let (r, id) = t.row_id(a, x, b);
        assert_eq!(id, perm);
        for (k, &want) in r.iter().enumerate().take(OUT) {
            let got = join(tables.results[row * OUT + k]);
            assert!(
                (got - want).abs() <= want.abs() * 2f64.powi(-47),
                "({a}, {x}, {b}) outcome {k}: the double-float table keeps the f64 value to 48 bits"
            );
        }
    }
}

/// Every f64 a solve gives the kernel survives the double-float split to 48 bits.
#[test]
fn split_keeps_48_bits() {
    let mut g = Lcg(7);
    for _ in 0..10_000 {
        let x = (g.next() - 0.5) * 10f64.powi((g.next() * 20.0) as i32 - 15);
        let back = join(split(x));
        assert!((back - x).abs() <= x.abs() * 2f64.powi(-47), "{x} {back}");
    }
    assert_eq!(join(split(0.0)), 0.0);
}

/// Hand lists, and jobs as (kind, indices of their lists).
type SomeJobs = (Vec<Vec<f64>>, Vec<(u32, [usize; 3])>);

fn some_jobs(g: &mut Lcg) -> SomeJobs {
    // (lists, (kind, indices of the lists)): dense, sparse and one-class changes; reaches with zeros.
    let mut lists = Vec::new();
    let mut jobs = Vec::new();
    for (share_d, share_o) in [(1.0, 1.0), (0.05, 0.9), (0.006, 1.0), (0.3, 0.2)] {
        let d = lists.len();
        lists.push(hands(g, share_d, true));
        lists.push(hands(g, share_o, false));
        lists.push(hands(g, share_o, false));
        jobs.push((TABLE, [d, d + 1, 0]));
        jobs.push((TRIPLE, [d, d + 1, d + 2]));
    }
    (lists, jobs)
}

fn as_jobs<'a>(lists: &'a [Vec<f64>], jobs: &[(u32, [usize; 3])]) -> Vec<Job<'a>> {
    jobs.iter()
        .map(|&(kind, [a, b, c])| match kind {
            TABLE => Job::Table {
                delta: &lists[a],
                other: &lists[b],
            },
            _ => Job::Triple {
                delta: &lists[a],
                reach_c: &lists[b],
                reach_d: &lists[c],
            },
        })
        .collect()
}

/// The engine's own f64 results of the jobs, and the same with every input made positive (the sum of the terms'
/// magnitudes, which bounds the rounding).
fn cpu(lists: &[Vec<f64>], jobs: &[(u32, [usize; 3])], abs: bool) -> Vec<JobOut> {
    let f = |v: &Vec<f64>| -> Vec<f64> {
        if abs {
            v.iter().map(|x| x.abs()).collect()
        } else {
            v.clone()
        }
    };
    let freq = crate::nash::three_way_frequency(Compat::Fixed).unwrap();
    jobs.iter()
        .map(|&(kind, [a, b, c])| {
            let (d, o, p) = (f(&lists[a]), f(&lists[b]), f(&lists[c]));
            if kind == TABLE {
                let mut out = vec![[0.0; OUT]; N];
                crate::nash::table_rows(&d, &o, 0, &mut out, table());
                JobOut::Table(out)
            } else {
                let (mut wc, mut wd, mut total) = (vec![0.0; N], vec![0.0; N], 0.0);
                crate::nash::triple_changes(&d, &o, &p, &mut wc, &mut wd, &mut total, freq);
                JobOut::Triple {
                    weight_c: wc,
                    weight_d: wd,
                    total,
                }
            }
        })
        .collect()
}

/// The largest gap of `got` from `want`, relative to the terms' magnitudes (`scale`, floored at the smallest value
/// that matters: 1e-300).
fn worst_gap(got: &[JobOut], want: &[JobOut], scale: &[JobOut]) -> f64 {
    let mut worst = 0.0f64;
    let mut gap = |g: f64, w: f64, s: f64| worst = worst.max((g - w).abs() / s.abs().max(1e-300));
    for ((g, w), s) in got.iter().zip(want).zip(scale) {
        match (g, w, s) {
            (JobOut::Table(g), JobOut::Table(w), JobOut::Table(s)) => {
                for x in 0..N {
                    for k in 0..OUT {
                        gap(g[x][k], w[x][k], s[x][k]);
                    }
                }
            }
            (
                JobOut::Triple {
                    weight_c: gc,
                    weight_d: gd,
                    total: gt,
                },
                JobOut::Triple {
                    weight_c: wc,
                    weight_d: wd,
                    total: wt,
                },
                JobOut::Triple {
                    weight_c: sc,
                    weight_d: sd,
                    total: st,
                },
            ) => {
                for x in 0..N {
                    gap(gc[x], wc[x], sc[x]);
                    gap(gd[x], wd[x], sd[x]);
                }
                gap(*gt, *wt, *st);
            }
            _ => panic!("results of another kind"),
        }
    }
    worst
}

/// The checked twin (the shader's arithmetic in Rust) against the engine's f64 tasks: dense and sparse changes of either
/// sign, reaches with zeros. Every result within [`AGREEMENT`] of the sum of its terms' magnitudes.
#[test]
fn the_twin_matches_the_engine_in_f64() {
    let mut g = Lcg(42);
    let (lists, jobs) = some_jobs(&mut g);
    let batch = Batch::pack(&as_jobs(&lists, &jobs));
    batch.check().unwrap();
    let tables = DfTables::new(table());
    let got = batch.unpack(&reference(&batch, &tables)).unwrap();
    let worst = worst_gap(&got, &cpu(&lists, &jobs, false), &cpu(&lists, &jobs, true));
    eprintln!("double-float twin vs f64: worst gap {worst:e} of the terms' magnitudes");
    assert!(worst <= AGREEMENT, "{worst:e}");
}

/// A change of 0 everywhere gives exactly 0 (no task is ever packed so, but the kernel must not invent values), and the
/// skip rule of the triples follows the engine: a pair with no positive reach adds nothing.
#[test]
fn zero_changes_give_zero() {
    let zero = vec![0.0; N];
    let mut g = Lcg(3);
    let r = hands(&mut g, 0.5, false);
    let batch = Batch::pack(&[
        Job::Table {
            delta: &zero,
            other: &r,
        },
        Job::Triple {
            delta: &zero,
            reach_c: &r,
            reach_d: &zero,
        },
    ]);
    batch.check().unwrap();
    let out = reference(&batch, &DfTables::new(table()));
    assert!(out.iter().all(|d| d[0] == 0.0 && d[1] == 0.0));
}

/// The host's checks catch every index the kernel would read out of bounds.
#[test]
fn bounds_checks_catch_bad_batches() {
    let mut g = Lcg(9);
    let (lists, jobs) = some_jobs(&mut g);
    let good = Batch::pack(&as_jobs(&lists, &jobs));
    good.check().unwrap();
    type Break = fn(&mut Batch);
    let breaks: [(&str, Break); 9] = [
        ("class index", |b| b.idx[0] = N as u32),
        ("list past the end", |b| {
            b.heads[0].n_changed = b.idx.len() as u32
        }),
        ("list too long", |b| b.heads[0].n_present = N as u32 + 1),
        ("hands past the end", |b| {
            b.heads.last_mut().unwrap().hands = b.hands.len() as u32
        }),
        ("results overlap", |b| b.heads[1].out = 0),
        ("results past the end", |b| b.out_len -= 1),
        ("kind", |b| b.heads[0].kind = 7),
        ("membership flag", |b| {
            let m = b.heads[1].member as usize;
            b.idx[m] = 2;
        }),
        ("membership past the end", |b| {
            b.heads[1].member = b.idx.len() as u32
        }),
    ];
    for (what, f) in breaks {
        let mut b = Batch::pack(&as_jobs(&lists, &jobs));
        f(&mut b);
        assert!(b.check().is_err(), "{what} not caught");
    }
}

/// Results with a slot the kernel did not write, or a value that is not a number, are refused.
#[test]
fn unwritten_or_broken_results_are_refused() {
    let mut g = Lcg(5);
    let r = hands(&mut g, 0.5, false);
    let d = hands(&mut g, 0.5, true);
    let batch = Batch::pack(&[Job::Table {
        delta: &d,
        other: &r,
    }]);
    let mut out = vec![[0.25f32, 0.0]; batch.out_len];
    assert!(batch.unpack(&out).is_ok());
    out[7] = [theta_runtime::gpu_fault::UNWRITTEN; 2];
    assert!(batch.unpack(&out).unwrap_err().contains("never written"));
    out[7] = [0.0, f32::NAN];
    assert!(batch.unpack(&out).unwrap_err().contains("not numbers"));
    assert!(batch.unpack(&out[..3]).is_err());
}

/// HRC's mode is refused (it promises HRC's bits), and so is every GPU request in a build or on a machine without the
/// kernel; `gpu_only` then fails loudly, auto and cpu give the CPU.
#[test]
fn refusals_and_gpu_only() {
    let _serial = theta_runtime::tuning::device_test_guard();
    assert!(refusal(Compat::Hrc).unwrap().contains("HRC"));
    let c = pf_class(6, 1 << 20, false);
    assert_eq!(
        c.key(),
        "preflop.nash/6/preflop/small/chipev/none/f32+alg=fp+tree=pushfold"
    );
    assert_eq!(
        pf_class(9, 1 << 20, true).key(),
        "preflop.nash/9/preflop/small/icm/none/f32+alg=fp+tree=pushfold"
    );
    let err = decide(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Hrc, true, None).unwrap_err();
    assert!(
        err.starts_with(theta_runtime::device::DEVICE_REFUSED) && err.contains("HRC"),
        "{err}"
    );
    for asked in [theta_runtime::device::Wanted::Auto, theta_runtime::device::Wanted::Cpu, theta_runtime::device::Wanted::Gpu] {
        assert_eq!(
            decide(asked, &c, Compat::Hrc, true, None).unwrap().choice,
            theta_runtime::device::Choice::Cpu,
            "{asked:?}"
        );
    }
    assert!(!matches!(
        decide(theta_runtime::device::Wanted::Both, &c, Compat::Fixed, true, None)
            .unwrap()
            .choice,
        theta_runtime::device::Choice::Both(_)
    ));
    match ready() {
        Ok(()) => assert_eq!(
            decide(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Fixed, true, None)
                .unwrap()
                .choice,
            theta_runtime::device::Choice::Gpu
        ),
        Err(why) => assert!(
            decide(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Fixed, true, None)
                .unwrap_err()
                .contains(&why)
        ),
    }
    // The solver refuses HRC's mode too, whatever the caller decided.
    let setup = HandSetup::new(vec![100_000; 3], 10_000, 5_000, 0).with_compat(Compat::Hrc);
    if let Ok(mut s) = Solver::new(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        AlgorithmKind::FictitiousPlay,
    ) {
        assert!(s.use_gpu(true).unwrap_err().contains("HRC"));
        assert!(s.gpu().is_none());
    }
}

/// A raise tree with the bunching effect has bunched two-way ends that also have three-way updates (a third player put
/// chips in and folded): the solver says so before the decision, so `gpu` and `auto` (a tuning file that says gpu too) are
/// the CPU with the reason, `gpu_only` an error, on every build; with bunching off the same tree has no refusal.
#[test]
fn bunched_ends_with_three_way_updates_are_refused_by_the_decision() {
    use crate::bunching::Bunching;
    use crate::tree::{CheckRules, SimpleRules, Sizings, TreeRules};
    use theta_runtime::device::{Choice, DEVICE_REFUSED};
    let _serial = theta_runtime::tuning::device_test_guard();
    let setup = HandSetup::new(vec![250_000; 3], 10_000, 5_000, 0).with_compat(Compat::Fixed);
    let rules = TreeRules::Simple(SimpleRules {
        sizes: vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None],
        ..SimpleRules::default()
    });
    let mut s = Solver::with_rules(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        AlgorithmKind::CfrPlus { seed: 1 },
        &rules,
        CheckRules::app(false),
    )
    .unwrap();
    assert_eq!(s.gpu_refusal(), None, "no bunching: no refusal");
    s.set_bunching(Bunching::Folded).unwrap();
    assert!(s.has_bunched_flush());
    let why = s.gpu_refusal();
    assert_eq!(why.as_deref(), Some(BUNCHED_FLUSH_REFUSAL));
    let c = s.gpu_class();
    let table = serde_json::json!({ c.key(): "gpu" });
    theta_runtime::tuning::with_override("device", table, || {
        for asked in [theta_runtime::device::Wanted::Gpu, theta_runtime::device::Wanted::Auto] {
            // As a build with a kernel and a device decides.
            let d = decide_refused(asked, &c, Compat::Fixed, true, why.clone()).unwrap();
            assert_eq!(d.choice, Choice::Cpu, "{asked:?}");
            assert!(
                asked == theta_runtime::device::Wanted::Auto || d.note.as_deref().is_some_and(|n| n.contains("bunching")),
                "{asked:?}: {d:?}"
            );
            // As this build decides.
            let d = decide(asked, &c, Compat::Fixed, true, why.clone()).unwrap();
            assert_eq!(d.choice, Choice::Cpu, "{asked:?}");
        }
        // Without the refusal the tuning file's pick stands: the refusal is what keeps the CPU.
        let d = decide_refused(theta_runtime::device::Wanted::Auto, &c, Compat::Fixed, true, None).unwrap();
        assert_eq!(d.choice, Choice::Gpu);
    });
    let err = decide_refused(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Fixed, true, why.clone()).unwrap_err();
    assert!(
        err.starts_with(DEVICE_REFUSED) && err.contains("bunching"),
        "{err}"
    );
    assert!(decide(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Fixed, true, why).is_err());
    // A caller that skipped the decision is refused too.
    assert!(s.use_gpu(false).unwrap_err().starts_with(DEVICE_REFUSED));
    assert!(s.gpu().is_none());
}

/// The bunching effect alone is no refusal: on push/fold trees it changes only the two-way showdowns, which the CPU
/// updates in the walk; no end with three-way updates is bunched, so the kernel's inputs are the CPU's. The class
/// carries it (`folded`). No Metal needed.
#[test]
fn bunching_is_no_refusal() {
    use crate::bunching::Bunching;
    use theta_runtime::device::Choice;
    let _serial = theta_runtime::tuning::device_test_guard();
    let c = class(
        3,
        1 << 20,
        false,
        TreeKind::PushFold,
        AlgorithmKind::FictitiousPlay,
        Bunching::Folded,
    );
    assert_eq!(
        c.key(),
        "preflop.nash/3/preflop/small/chipev/folded/f32+alg=fp+tree=pushfold"
    );
    match ready() {
        Ok(()) => assert_eq!(
            decide(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Fixed, true, None)
                .unwrap()
                .choice,
            Choice::Gpu
        ),
        Err(why) => assert!(
            decide(theta_runtime::device::Wanted::GpuOnly, &c, Compat::Fixed, true, None)
                .unwrap_err()
                .contains(&why)
        ),
    }
    for (name, setup, _, model) in bunched_spots_all() {
        let mut s = Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay).unwrap();
        s.set_bunching(Bunching::Folded).unwrap();
        assert!(
            s.has_bunched_ends(),
            "{name}: the bunching effect applies to some two-way showdown"
        );
        assert!(
            !s.has_bunched_flush() && s.gpu_refusal().is_none(),
            "{name}: an end with three-way updates is bunched"
        );
        assert!(s.gpu_class().key().contains("/folded/"), "{name}");
        match ready() {
            Ok(()) => s.use_gpu(true).unwrap(),
            Err(_) => assert!(s.use_gpu(true).is_err()),
        }
    }
}

/// The class names the tree and the algorithm (a solver's own class follows its rules), and only CFR+ (any tree) and
/// push/fold trees are exact.
#[test]
fn classes_split_by_tree_and_algorithm() {
    use crate::tree::{CheckRules, SimpleRules, Sizings, TreeRules};
    let cfr = AlgorithmKind::CfrPlus { seed: 1 };
    let fp = AlgorithmKind::FictitiousPlay;
    assert!(
        exact(TreeKind::PushFold, fp)
            && exact(TreeKind::PushFold, cfr)
            && exact(TreeKind::Raise, cfr)
    );
    assert!(!exact(TreeKind::Raise, fp));
    let setup = HandSetup::new(vec![250_000; 3], 10_000, 5_000, 0).with_compat(Compat::Fixed);
    let raise = TreeRules::Simple(SimpleRules {
        sizes: vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None],
        ..SimpleRules::default()
    });
    for (rules, algorithm, key, is_exact) in [
        (TreeRules::PushFold, fp, "+alg=fp+tree=pushfold", true),
        (TreeRules::PushFold, cfr, "+alg=cfrplus+tree=pushfold", true),
        (raise.clone(), cfr, "+alg=cfrplus+tree=raise", true),
        (raise.clone(), fp, "+alg=fp+tree=raise", false),
    ] {
        let s = Solver::with_rules(
            setup.clone(),
            EquityModel::ChipEv { rake: None },
            3,
            algorithm,
            &rules,
            CheckRules::app(false),
        )
        .unwrap();
        let k = s.gpu_class().key();
        assert!(
            // windows: a device class key, not a path
            k.starts_with("preflop.nash/3/preflop/") && k.ends_with(key),
            "{k}"
        );
        assert_eq!(s.gpu_exact(), is_exact, "{k}");
        assert_eq!(
            theta_runtime::device::Class::parse(&k).unwrap().key(),
            k,
            "the key reads back"
        );
    }
}

/// auto never takes the GPU for fictitious play on a raise tree, even when a tuning file says so; an explicit request
/// still opts in. For an exact class auto follows the tuning file.
#[test]
fn auto_keeps_inexact_classes_on_the_cpu() {
    use theta_runtime::device::Choice;
    let _serial = theta_runtime::tuning::device_test_guard();
    let bunching = crate::bunching::Bunching::Folded;
    let fp_raise = class(
        6,
        1 << 20,
        false,
        TreeKind::Raise,
        AlgorithmKind::FictitiousPlay,
        bunching,
    );
    let cfr_raise = class(
        6,
        1 << 20,
        false,
        TreeKind::Raise,
        AlgorithmKind::CfrPlus { seed: 1 },
        bunching,
    );
    let table = serde_json::json!({ fp_raise.key(): "gpu", cfr_raise.key(): "gpu" });
    theta_runtime::tuning::with_override("device", table, || {
        let d = decide(theta_runtime::device::Wanted::Auto, &fp_raise, Compat::Fixed, false, None).unwrap();
        assert_eq!(d.choice, Choice::Cpu, "{d:?}");
        // Without the kernel the GPU is refused first (no note in a build without it); with it, the reason is ours.
        if ready().is_ok() {
            assert!(
                d.note.as_deref().is_some_and(|n| n.contains("raise tree")),
                "{d:?}"
            );
            assert_eq!(
                decide(theta_runtime::device::Wanted::Auto, &cfr_raise, Compat::Fixed, true, None)
                    .unwrap()
                    .choice,
                Choice::Gpu
            );
            assert_eq!(
                decide(theta_runtime::device::Wanted::Gpu, &fp_raise, Compat::Fixed, false, None)
                    .unwrap()
                    .choice,
                Choice::Gpu
            );
        }
    });
}

/// The spots of the bunching tests: (name, setup, iterations, model): chip EV and ICM, BB ante posted first, a regular
/// ante of 0.125bb from every seat, no ante; 3, 6 and 9 players. Every one has three-way showdowns (flushes) and
/// two-way showdowns with folders (the bunching effect).
fn bunched_spots_all() -> Vec<(&'static str, HandSetup, usize, EquityModel)> {
    use crate::betting::AnteType;
    let fixed = |stacks: Vec<i64>, ante: i64| {
        HandSetup::new(stacks, 10_000, 5_000, ante).with_compat(Compat::Fixed)
    };
    let chip = EquityModel::ChipEv { rake: None };
    let icm = |n: usize| EquityModel::Icm {
        payouts: [50.0, 30.0, 20.0, 10.0, 5.0][..n.min(5)].to_vec(),
        bounty: None,
    };
    let mut chip3 = fixed(vec![100_000, 100_000, 100_000], 10_000);
    chip3.ante_type = AnteType::BigBlindAnteFirst;
    let icm3 = fixed(vec![150_000, 90_000, 60_000], 1_250);
    let mut chip6 = fixed(vec![120_000; 6], 10_000);
    chip6.ante_type = AnteType::BigBlindAnteFirst;
    let icm6 = fixed(vec![150_000, 90_000, 60_000, 120_000, 80_000, 100_000], 0);
    let chip9 = fixed(vec![120_000; 9], 1_250);
    let mut icm9 = fixed(
        vec![
            150_000, 90_000, 60_000, 120_000, 80_000, 100_000, 130_000, 70_000, 110_000,
        ],
        10_000,
    );
    icm9.ante_type = AnteType::BigBlindAnteFirst;
    vec![
        ("chip3_bbante", chip3, 200, chip.clone()),
        ("icm3_ante", icm3, 200, icm(3)),
        ("chip6_bbante", chip6, 40, chip.clone()),
        ("icm6_noante", icm6, 40, icm(3)),
        ("chip9_ante", chip9, 20, chip),
        ("icm9_bbante", icm9, 20, icm(5)),
    ]
}

/// The spots of the whole-solve tests: (name, setup, model). Every one has three-way showdowns.
pub(crate) fn spots() -> Vec<(&'static str, HandSetup, EquityModel)> {
    let fixed = |stacks: Vec<i64>, ante: i64| {
        HandSetup::new(stacks, 10_000, 5_000, ante).with_compat(Compat::Fixed)
    };
    let chip = EquityModel::ChipEv { rake: None };
    let icm = EquityModel::Icm {
        payouts: vec![50.0, 30.0, 20.0],
        bounty: None,
    };
    // Chip EV, 3-handed 10bb, BB ante of 1bb posted first, from the stack.
    let mut bb_ante = fixed(vec![100_000, 100_000, 100_000], 10_000);
    bb_ante.ante_type = AnteType::BigBlindAnteFirst;
    // ICM, 4-handed, regular ante of 0.125bb from every seat, uneven stacks.
    let icm4 = fixed(vec![150_000, 90_000, 60_000, 120_000], 1_250);
    // ICM, 4-handed with a dead small blind (the seat busted last hand), regular ante.
    let mut dead = fixed(vec![120_000, 60_000, 30_000, 90_000], 1_250);
    dead.skip_sb = true;
    // Chip EV, 6-max 12bb, BB ante first.
    let mut six = fixed(vec![120_000; 6], 10_000);
    six.ante_type = AnteType::BigBlindAnteFirst;
    vec![
        ("chip3_bbante", bb_ante, chip.clone()),
        ("icm4_ante", icm4, icm.clone()),
        ("icm4_dead_sb", dead, icm),
        ("chip6_bbante", six, chip),
    ]
}

/// The largest gaps of two solves: (strategy, EV of a player relative to the largest |EV|, exploitability).
pub(crate) fn gaps(a: &Solver, b: &Solver) -> (f64, f64, f64) {
    let mut strat = 0.0f64;
    for (x, y) in a.nodes.iter().zip(&b.nodes) {
        if let (Some(dx), Some(dy)) = (x.decision(), y.decision()) {
            for (sx, sy) in dx.strategy.iter().zip(&dy.strategy) {
                for h in 0..N {
                    strat = strat.max((sx[h] - sy[h]).abs());
                }
            }
        }
    }
    let n = a.setup.players();
    let evs = |s: &Solver| (0..n).map(|p| s.ev(p).unwrap()).collect::<Vec<_>>();
    let (ea, eb) = (evs(a), evs(b));
    let scale = ea.iter().map(|x| x.abs()).fold(1e-12, f64::max);
    let ev = ea
        .iter()
        .zip(&eb)
        .map(|(x, y)| (x - y).abs() / scale)
        .fold(0.0, f64::max);
    let ex = (0..n)
        .map(|p| (a.exploitability(p).unwrap() - b.exploitability(p).unwrap()).abs() / scale)
        .fold(0.0, f64::max);
    (strat, ev, ex)
}

thread_local! {
    static TWIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the checked twin stands in for the device on this thread ([`with_twin`]).
pub(crate) fn twin_stands_in() -> bool {
    TWIN.with(|t| t.get())
}

/// The checked twin as a device, so that whole solves with a GPU part run on any machine.
pub(crate) struct Twin;

impl Backend for Twin {
    fn run(&mut self, batch: &Batch) -> Result<Vec<Df>, String> {
        static TABLES: std::sync::OnceLock<DfTables> = std::sync::OnceLock::new();
        batch.check()?;
        Ok(reference(
            batch,
            TABLES.get_or_init(|| DfTables::new(table())),
        ))
    }
}

/// Nodelocks beside the GPU part: a lock changes strategies, which stay on the CPU, and the device sums over the reaches that
/// come out of them. One action per hand (always, 40 %, never) at the first decision, the last seat fixed everywhere, a
/// lock after a solve and an unlock: the locked strategies stay to the bit what they were set to, and the solve is the CPU's.
fn locked_solves_match_the_cpu() {
    for (name, setup, model) in spots() {
        for algorithm in [
            AlgorithmKind::FictitiousPlay,
            AlgorithmKind::CfrPlus { seed: 1 },
        ] {
            let mut cpu = Solver::new(setup.clone(), model.clone(), 3, algorithm).unwrap();
            let mut gpu = cpu.clone();
            gpu.use_gpu(true).unwrap();
            gpu.set_gpu_min_work(0);
            let last = setup.players() - 1;
            let steps = if last > 3 { 3 } else { 10 };
            let per_hand: Vec<f64> = (0..N).map(|h| [1.0, 0.4, 0.0][h % 3]).collect();
            let of = |s: &Solver, node: usize| s.nodes[node].decision().unwrap().strategy.clone();
            let own: Vec<usize> = (1..cpu.nodes.len())
                .filter(|&i| {
                    cpu.nodes[i]
                        .decision()
                        .is_some_and(|d| d.actor == last && d.children.len() > 1)
                })
                .collect();
            let solve = |s: &mut Solver| {
                s.iterate(2 * steps).unwrap();
                s.lock(0, 1, &per_hand).unwrap();
                own.iter().for_each(|&i| s.lock(i, 1, &per_hand).unwrap());
                s.restart();
                let at: Vec<_> = [0]
                    .iter()
                    .chain(&own)
                    .map(|&i| of(s, i)[1].clone())
                    .collect();
                s.iterate(3 * steps).unwrap();
                for (&i, before) in [0].iter().chain(&own).zip(&at) {
                    assert!(
                        before
                            .iter()
                            .zip(&per_hand)
                            .all(|(a, b)| (a - b).abs() < 1e-12),
                        "{name}: node {i} set"
                    );
                    assert_eq!(&of(s, i)[1], before, "{name}: node {i} moved");
                }
                s.unlock(0, 1).unwrap();
                s.restart();
                s.iterate(steps).unwrap();
                assert_ne!(of(s, 0)[1], at[0], "{name}: unlocked, it learns again");
            };
            solve(&mut cpu);
            solve(&mut gpu);
            let state = gpu.gpu().unwrap();
            assert!(
                state.on && state.failure.is_none() && state.batches > 0 && state.cpu_flushes == 0,
                "{name}: {state:?}"
            );
            let (strat, ev, ex) = gaps(&cpu, &gpu);
            eprintln!(
                "{name} {algorithm:?} locked: strategy {strat:e}, EV {ev:e}, exploitability {ex:e}"
            );
            assert!(
                ev <= SOLVE_EV_TOLERANCE && ex <= SOLVE_EV_TOLERANCE,
                "{name} {algorithm:?}: EV gap {ev:e}, exploitability gap {ex:e}"
            );
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "solves hands: too slow under Miri")]
fn locked_solves_with_the_twin_match_the_cpu() {
    TWIN.with(|t| t.set(true));
    locked_solves_match_the_cpu();
    TWIN.with(|t| t.set(false));
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn locked_solves_on_metal_match_the_cpu() {
    let _gpu = gpu_tests();
    if ready().is_err() {
        eprintln!("no Metal device; skipping");
        return;
    }
    locked_solves_match_the_cpu();
}

/// Metal against the checked twin, bit for bit, on the same batch.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn metal_matches_the_twin_bit_for_bit() {
    let _gpu = gpu_tests();
    if ready().is_err() {
        eprintln!("no Metal device; skipping");
        return;
    }
    let mut g = Lcg(11);
    let (lists, jobs) = some_jobs(&mut g);
    let batch = Batch::pack(&as_jobs(&lists, &jobs));
    let gpu = backend().unwrap().run(&batch).unwrap();
    let twin = reference(&batch, &DfTables::new(table()));
    assert_eq!(gpu.len(), twin.len());
    let differ = gpu
        .iter()
        .zip(&twin)
        .filter(|(a, b)| a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits())
        .count();
    assert_eq!(
        differ,
        0,
        "{differ} of {} results differ from the twin",
        twin.len()
    );
}

/// Whole solves, GPU vs CPU: chip EV and ICM, a BB ante, regular antes, a dead small blind, 3, 4 and 6 players,
/// fictitious play and CFR+. EVs and exploitabilities within [`SOLVE_EV_TOLERANCE`] of the largest EV; strategies
/// reported (a near tie can mix differently for a while, which the EV bar covers).
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn whole_solves_match_the_cpu() {
    let _gpu = gpu_tests();
    if ready().is_err() {
        eprintln!("no Metal device; skipping");
        return;
    }
    for (name, setup, model) in spots() {
        for algorithm in [
            AlgorithmKind::FictitiousPlay,
            AlgorithmKind::CfrPlus { seed: 1 },
        ] {
            let iterations = if setup.players() > 4 { 60 } else { 200 };
            let mut cpu = Solver::new(setup.clone(), model.clone(), 3, algorithm).unwrap();
            let mut gpu = cpu.clone();
            gpu.use_gpu(true).unwrap();
            gpu.set_gpu_min_work(0);
            cpu.iterate(iterations).unwrap();
            gpu.iterate(iterations).unwrap();
            let state = gpu.gpu().unwrap();
            assert!(
                state.on && state.failure.is_none() && state.batches > 0,
                "{name}: the GPU ran ({state:?})"
            );
            let (strat, ev, ex) = gaps(&cpu, &gpu);
            eprintln!(
                "{name} {algorithm:?} {iterations} it: strategy {strat:e}, EV {ev:e}, exploitability {ex:e}"
            );
            assert!(
                ev <= SOLVE_EV_TOLERANCE && ex <= SOLVE_EV_TOLERANCE,
                "{name} {algorithm:?}: EV gap {ev:e}, exploitability gap {ex:e}"
            );
        }
    }
}

/// A GPU failure mid-solve: under `gpu` the solve goes on on the CPU from that flush and says why, with the CPU's exact
/// answer if the failure came first; under `gpu_only` it is an error.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn a_gpu_failure_falls_back_or_fails_loudly() {
    let _gpu = gpu_tests();
    use theta_runtime::gpu_fault::{Fault, inject};
    if ready().is_err() {
        return;
    }
    let (_, setup, model) = spots().remove(0);
    let mut cpu = Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay).unwrap();
    let base = cpu.clone();
    cpu.iterate(20).unwrap();
    for fault in [Fault::Error, Fault::Silent, Fault::LateError] {
        // The first GPU batch fails (the first flush with work: iteration 2 here): the whole solve is the CPU's, bit for
        // bit.
        let mut s = base.clone();
        s.use_gpu(false).unwrap();
        s.set_gpu_min_work(0);
        inject(Some((0, fault)));
        s.iterate(20).unwrap();
        inject(None);
        let state = s.gpu().unwrap();
        assert!(
            !state.on
                && state
                    .failure
                    .as_deref()
                    .is_some_and(|f| f.contains("after 0 batches on the GPU")),
            "{fault:?}: {state:?}"
        );
        assert_eq!(
            gaps(&cpu, &s),
            (0.0, 0.0, 0.0),
            "{fault:?}: the CPU's answer"
        );
        // gpu_only: an error that names the device.
        let mut s = base.clone();
        s.use_gpu(true).unwrap();
        s.set_gpu_min_work(0);
        inject(Some((2, fault)));
        let err = s.iterate(20).unwrap_err();
        inject(None);
        assert!(
            err.starts_with(theta_runtime::device::DEVICE_REFUSED)
                && err.contains("the GPU failed at iteration"),
            "{fault:?}: {err}"
        );
        assert_eq!(
            s.gpu().unwrap().batches,
            2,
            "{fault:?}: two good batches before the failure"
        );
    }
}

/// The GPU tests one at a time: each test thread keeps a Metal context (92 MB) until it ends, and at most
/// [`metal::MAX_CONTEXTS`] live at once.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn gpu_tests() -> std::sync::MutexGuard<'static, ()> {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    GPU.lock().unwrap_or_else(|e| e.into_inner())
}

/// No more than [`metal::MAX_CONTEXTS`] contexts (92 MB each) at once: a thread past the cap gets an error naming it
/// (the solve then runs on the CPU, or fails with `gpu_only`), and every context gives its claim back when its thread
/// ends.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn metal_contexts_are_capped() {
    let _gpu = gpu_tests();
    if ready().is_err() {
        return;
    }
    // The previous GPU test's thread drops its context when it exits, a moment after it gave the lock back.
    let since = std::time::Instant::now();
    while metal::live_contexts() > 0 && since.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(metal::live_contexts(), 0, "a context outlived its thread");
    let mut g = Lcg(5);
    let (lists, jobs) = some_jobs(&mut g);
    let batch = std::sync::Arc::new(Batch::pack(&as_jobs(&lists, &jobs)));
    let threads = metal::MAX_CONTEXTS + 1;
    let all_ran = std::sync::Arc::new(std::sync::Barrier::new(threads));
    let results: Vec<Result<usize, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let (batch, all_ran) = (batch.clone(), all_ran.clone());
                scope.spawn(move || {
                    let r = backend().and_then(|mut b| b.run(&batch)).map(|o| o.len());
                    // Hold this thread's context until every thread has tried.
                    all_ran.wait();
                    r
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let ok = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(ok, metal::MAX_CONTEXTS, "{results:?}");
    let err = results.iter().find_map(|r| r.as_ref().err()).unwrap();
    assert!(err.contains("contexts already in use"), "{err}");
    assert_eq!(
        metal::live_contexts(),
        0,
        "every context given back when its thread ended"
    );
}

/// A raise tree (opens to 2.2bb or all-in, 3-handed 25bb, BB ante 1bb first, from the stack, chip EV). CFR+ (no best
/// response, so no near-tie can flip): EVs within [`SOLVE_EV_TOLERANCE`]. Fictitious play's best response can take the
/// other branch of a near tie once the last bits differ, so its gap is reported, not held to the bar
/// (results/preflop_gpu_2026-12-22).
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn raise_trees_match_the_cpu() {
    use crate::tree::{CheckRules, SimpleRules, Sizings, TreeRules};
    let _gpu = gpu_tests();
    if ready().is_err() {
        return;
    }
    let mut setup =
        HandSetup::new(vec![250_000; 3], 10_000, 5_000, 10_000).with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let rules = TreeRules::Simple(SimpleRules {
        sizes: vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None],
        ..SimpleRules::default()
    });
    for algorithm in [
        AlgorithmKind::CfrPlus { seed: 1 },
        AlgorithmKind::FictitiousPlay,
    ] {
        let mut cpu = Solver::with_rules(
            setup.clone(),
            EquityModel::ChipEv { rake: None },
            3,
            algorithm,
            &rules,
            CheckRules::app(false),
        )
        .unwrap();
        let mut gpu = cpu.clone();
        gpu.use_gpu(true).unwrap();
        gpu.set_gpu_min_work(0);
        cpu.iterate(150).unwrap();
        gpu.iterate(150).unwrap();
        assert!(gpu.gpu().unwrap().batches > 0);
        let (strat, ev, ex) = gaps(&cpu, &gpu);
        eprintln!(
            "chip3_raise {algorithm:?} 150 it: strategy {strat:e}, EV {ev:e}, exploitability {ex:e}"
        );
        if matches!(algorithm, AlgorithmKind::CfrPlus { .. }) {
            assert!(
                ev <= SOLVE_EV_TOLERANCE && ex <= SOLVE_EV_TOLERANCE,
                "CFR+: EV gap {ev:e}, exploitability gap {ex:e}"
            );
        }
    }
}

/// Real flushes of bunched solves (3, 6 and 9 players, chip EV and ICM, every ante structure of the spots; fictitious
/// play and CFR+): Metal against the twin bit for bit on a sample of each flush's tasks, and the twin against the
/// engine's f64 tasks within [`AGREEMENT`] of the terms' magnitudes.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn bunched_flushes_match_the_twin_bit_for_bit() {
    use crate::nash::gpu::capture as gpu_capture;
    let _gpu = gpu_tests();
    if ready().is_err() {
        eprintln!("no Metal device; skipping");
        return;
    }
    let tables = DfTables::new(table());
    let (mut checked, mut worst) = (0usize, 0.0f64);
    for (name, setup, _, model) in bunched_spots_all() {
        for algorithm in [
            AlgorithmKind::FictitiousPlay,
            AlgorithmKind::CfrPlus { seed: 1 },
        ] {
            let mut s = Solver::new(setup.clone(), model.clone(), 3, algorithm).unwrap();
            s.set_bunching(crate::bunching::Bunching::Folded).unwrap();
            s.use_gpu(true).unwrap();
            s.set_gpu_min_work(0);
            gpu_capture::start(4);
            s.iterate(4).unwrap();
            let flushes = gpu_capture::take();
            assert!(!flushes.is_empty(), "{name}: flushes on the GPU");
            for f in &flushes {
                let n = f.batch.heads.len();
                // Up to 6 tasks per flush, spread over the batch (the twin is one thread).
                let picks: Vec<usize> = (0..n.min(6)).map(|i| i * n / n.min(6)).collect();
                for &t in &picks {
                    let h = &f.batch.heads[t];
                    let len = if h.kind == TABLE { N * OUT } else { N * 2 };
                    let twin = reference_task(&f.batch, &tables, t);
                    let gpu = &f.raw[h.out as usize..][..len];
                    let differ = gpu
                        .iter()
                        .zip(&twin)
                        .filter(|(a, b)| {
                            a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits()
                        })
                        .count();
                    assert_eq!(
                        differ, 0,
                        "{name} {algorithm:?}: task {t}: {differ} of {len} results differ from the twin"
                    );
                    // The twin against the engine's f64 task: the task packed alone is the captured one (same
                    // lists, same hands), so the twin's results unpack against it.
                    let job = [f.jobs[t]];
                    let sub = Batch::pack(&as_jobs(&f.lists, &job));
                    sub.check().unwrap();
                    assert_eq!(
                        (sub.heads[0].n_changed, sub.heads[0].n_present),
                        (h.n_changed, h.n_present)
                    );
                    assert_eq!(
                        &sub.hands[..],
                        &f.batch.hands[h.hands as usize..][..sub.hands.len()]
                    );
                    let got = sub.unpack(&twin).unwrap();
                    worst = worst.max(worst_gap(
                        &got,
                        &cpu(&f.lists, &job, false),
                        &cpu(&f.lists, &job, true),
                    ));
                    checked += 1;
                }
            }
        }
    }
    eprintln!(
        "bunched flushes: {checked} tasks bit for bit; twin vs f64 worst gap {worst:e} of the terms' magnitudes"
    );
    assert!(worst <= AGREEMENT, "{worst:e}");
}

/// Whole solves with the bunching effect on (the default), GPU vs CPU: 3, 6 and 9 players, chip EV and ICM, BB ante,
/// regular ante, no ante; fictitious play and CFR+ on push/fold trees. Every flush on the GPU (no density threshold).
/// EVs and exploitabilities within [`SOLVE_EV_TOLERANCE`] of the largest EV.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn bunched_whole_solves_match_the_cpu() {
    let _gpu = gpu_tests();
    if ready().is_err() {
        eprintln!("no Metal device; skipping");
        return;
    }
    for (name, setup, iterations, model) in bunched_spots_all() {
        for algorithm in [
            AlgorithmKind::FictitiousPlay,
            AlgorithmKind::CfrPlus { seed: 1 },
        ] {
            let mut cpu = Solver::new(setup.clone(), model.clone(), 3, algorithm).unwrap();
            cpu.set_bunching(crate::bunching::Bunching::Folded).unwrap();
            let mut gpu = cpu.clone();
            gpu.use_gpu(true).unwrap();
            gpu.set_gpu_min_work(0);
            cpu.iterate(iterations).unwrap();
            gpu.iterate(iterations).unwrap();
            let state = gpu.gpu().unwrap();
            assert!(
                state.on && state.failure.is_none() && state.batches > 0 && state.cpu_flushes == 0,
                "{name}: {state:?}"
            );
            let (strat, ev, ex) = gaps(&cpu, &gpu);
            eprintln!(
                "bunched {name} {algorithm:?} {iterations} it: strategy {strat:e}, EV {ev:e}, exploitability {ex:e}"
            );
            assert!(
                ev <= SOLVE_EV_TOLERANCE && ex <= SOLVE_EV_TOLERANCE,
                "{name} {algorithm:?}: EV gap {ev:e}, exploitability gap {ex:e}"
            );
        }
    }
}

/// The density threshold: a flush with less work than `min_work` runs on the CPU. Above every flush's work: the whole
/// solve is the CPU's, bit for bit, and every flush is counted; at the default: within [`SOLVE_EV_TOLERANCE`].
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn sparse_flushes_stay_on_the_cpu() {
    let _gpu = gpu_tests();
    if ready().is_err() {
        return;
    }
    let (name, setup, _, model) = bunched_spots_all().remove(2);
    let mut cpu = Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay).unwrap();
    cpu.set_bunching(crate::bunching::Bunching::Folded).unwrap();
    let base = cpu.clone();
    cpu.iterate(20).unwrap();
    let mut all_cpu = base.clone();
    all_cpu.use_gpu(true).unwrap();
    all_cpu.set_gpu_min_work(u64::MAX);
    all_cpu.iterate(20).unwrap();
    let g = all_cpu.gpu().unwrap();
    assert!(g.batches == 0 && g.cpu_flushes > 0, "{name}: {g:?}");
    assert_eq!(
        gaps(&cpu, &all_cpu),
        (0.0, 0.0, 0.0),
        "{name}: the CPU's answer"
    );
    let mut mixed = base.clone();
    mixed.use_gpu(true).unwrap();
    assert_eq!(mixed.gpu().unwrap().min_work, GPU_MIN_WORK);
    mixed.iterate(20).unwrap();
    let (_, ev, ex) = gaps(&cpu, &mixed);
    eprintln!(
        "{name}: default threshold {GPU_MIN_WORK}: {:?}; EV gap {ev:e}, exploitability gap {ex:e}",
        mixed.gpu().unwrap()
    );
    assert!(ev <= SOLVE_EV_TOLERANCE && ex <= SOLVE_EV_TOLERANCE);
}
