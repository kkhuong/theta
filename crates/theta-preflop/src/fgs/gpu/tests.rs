use super::*;

/// Hands of `n` players as FGS meets them: stacks from very short (blinds all-in) to deep, with their CPU values.
fn hands(n: usize, count: usize, seed: u64) -> (Vec<(HandSetup, Vec<f64>)>, Vec<f64>) {
    let mut x = seed | 1;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let payouts: Vec<f64> = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0, 4.0][..n].to_vec();
    let bb = 200_000i64;
    let list = (0..count)
        .map(|_| {
            let stacks = (0..n)
                .map(|_| match next() % 8 {
                    0 => 1 + (next() % (bb as u64)) as i64,
                    1 => bb / 2,
                    _ => bb + (next() % (30 * bb as u64)) as i64,
                })
                .collect();
            let mut setup = HandSetup::new(stacks, bb, bb / 2, bb);
            setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
            (setup, Vec::new())
        })
        .collect();
    (list, payouts)
}

/// The CPU's values and the packed groups of `count` hands.
fn cpu(n: usize, count: usize, iterations: usize) -> (Vec<Vec<f64>>, Vec<Group>, Shape) {
    let (list, payouts) = hands(n, count, 0x9e37_79b9_7f4a_7c15 ^ n as u64);
    let shape = Shape::new(n);
    let mut groups: Vec<Group> = Vec::new();
    let mut values = Vec::new();
    for (setup, _) in &list {
        let calc = Calculator::new(setup, payouts.clone(), 1, 1, None).unwrap();
        let solver = |_: ()| {
            ThresholdSolver::new(
                setup,
                calc.end_equities_batched(setup, 1, None).unwrap(),
                tables(setup.compat).unwrap(),
            )
        };
        if groups.last().is_none_or(|g| g.lanes == LANES as usize) {
            groups.push(Group::new(&shape));
        }
        groups.last_mut().unwrap().push(&shape, &solver(()));
        let mut s = solver(()).with_memo();
        for _ in 0..iterations {
            s.iterate();
        }
        values.push((0..n).map(|p| s.value(p, 0)).collect());
    }
    (values, groups, shape)
}

/// The largest gap to the CPU a double-float device may have on a value (prizes of 200 in all).
const DF_GAP: f64 = 1e-10;

/// Hands of 2 to 9 players on the device: within [`DF_GAP`] of the CPU, or its bits (`exact`).
#[allow(dead_code)]
pub(super) fn device_matches_the_cpu(b: &mut dyn Backend, precision: Precision, exact: bool) {
    eprintln!("FGS kernel on {}", b.name());
    for (n, count, iterations) in [
        (2, 40, 50),
        (3, 200, 200),
        (4, 300, 50),
        (6, 100, 50),
        (9, 12, 200),
    ] {
        let (values, groups, shape) = cpu(n, count, iterations);
        let got = b
            .run(
                tables(Compat::Fixed).unwrap(),
                &Batch {
                    shape: &shape,
                    groups: &groups,
                },
                &rounds(iterations),
            )
            .unwrap();
        assert_eq!(got.len(), n * count);
        let (mut worst, mut same) = (0.0f64, 0);
        for (g, v) in got.iter().zip(values.iter().flatten()) {
            assert!(!g.is_nan());
            worst = worst.max((g - v).abs());
            same += usize::from(g.to_bits() == v.to_bits());
        }
        eprintln!(
            "{precision:?} {n} players: {same} of {} the same bits, largest gap {worst:.3e}",
            n * count
        );
        assert!(worst < DF_GAP);
        assert!(!exact || same == n * count);
    }
}

#[cfg(feature = "gpu-cubecl")]
#[test]
fn cubecl_matches_the_cpu() {
    for precision in [Precision::F64, Precision::DoubleFloat] {
        match cubecl_backend::CubeclBackend::new(precision) {
            Ok(mut b) => {
                let exact = precision == Precision::F64 && b.ieee();
                device_matches_the_cpu(&mut b, precision, exact)
            }
            // Apple GPUs have no f64: on a Mac the double-float half below is the whole test.
            Err(e) if cfg!(target_os = "macos") && precision == Precision::F64 => {
                eprintln!("{precision:?}: {e}")
            }
            Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => {
                panic!("THETA_GPU_TEST=1: {e}")
            }
            Err(e) => eprintln!("no CubeCL device for {precision:?} ({e}); skipping"),
        }
    }
}

/// Whole push/fold trees valued with the device's batches, over what changes a future hand: depth, players, ante types,
/// blinds that are all-in or miss (a dead small blind), knockout and progressive bounties, a next blind level, 3-way pots
/// followed further, a splash pot. The ends' equities are the CPU's (`exact`: to the bit).
#[allow(dead_code)]
pub(super) fn trees_match_the_cpu(device: impl Fn() -> Box<dyn Backend>, exact: bool) {
    use crate::betting::AnteType;
    use crate::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};
    let bb = 200_000i64;
    let level = NextLevel {
        at_depth: 2,
        big_blind: 300_000,
        small_blind: 150_000,
        ante: 300_000,
    };
    type Case = (
        &'static str,
        Vec<f64>,
        usize,
        usize,
        Option<Bounty>,
        Option<NextLevel>,
        fn(&mut HandSetup),
    );
    let cases: Vec<Case> = vec![
        (
            "4 players",
            vec![9.0, 14.0, 6.5, 11.0],
            2,
            1,
            None,
            None,
            |_| {},
        ),
        (
            "blinds all-in",
            vec![12.0, 0.4, 0.8, 20.0],
            2,
            1,
            None,
            None,
            |_| {},
        ),
        (
            "depth 3, 3-way pots followed",
            vec![12.0, 0.7, 20.0],
            3,
            3,
            None,
            None,
            |_| {},
        ),
        (
            "knockouts, next level",
            vec![9.0, 14.0, 6.5, 11.0],
            2,
            1,
            Some(Bounty::Knockout(4.0)),
            Some(level.clone()),
            |_| {},
        ),
        (
            "progressive bounties, dead small blind",
            vec![9.0, 14.0, 6.5, 11.0],
            2,
            1,
            Some(Bounty::Progressive {
                bounties: vec![3.0, 8.0, 2.0, 5.0],
                factor: 0.5,
            }),
            None,
            |s| s.skip_sb = true,
        ),
        (
            "regular ante, moving button, splash",
            vec![9.0, 5.0, 6.5, 11.0],
            2,
            1,
            None,
            None,
            |s| {
                s.ante_type = AnteType::Regular;
                s.ante = 25_000;
                s.moving_button = true;
                s.splash = 100_000;
            },
        ),
        ("heads-up", vec![9.0, 7.0], 3, 1, None, None, |_| {}),
    ];
    for (name, stacks, depth, depth_3way, bounty, next_level, change) in cases {
        let mut setup = HandSetup::new(
            stacks.iter().map(|s| (s * bb as f64) as i64).collect(),
            bb,
            bb / 2,
            bb,
        );
        setup.ante_type = AnteType::BigBlindAnteFirst;
        change(&mut setup);
        let ends = || -> Vec<f64> {
            let model = EquityModel::Fgs {
                payouts: vec![50.0, 30.0, 20.0],
                bounty: bounty.clone(),
                depth,
                depth_3way,
                next_level: next_level.clone(),
            };
            let s = Solver::new(setup.clone(), model, 3, AlgorithmKind::FictitiousPlay).unwrap();
            let ends = s.nodes.iter().filter_map(|n| {
                if let NodeKind::End(e) = &n.kind {
                    Some(e.equity.concat())
                } else {
                    None
                }
            });
            ends.flatten().collect()
        };
        let cpu = ends();
        let run = std::sync::Arc::new(Run {
            test_device: Stand(Mutex::new(Some(device()))),
            ..Run::new(1)
        });
        let gpu = with(&run, ends);
        let stats = run.stats();
        assert_eq!(stats.failed, None, "{name}");
        assert!(stats.hands > 0, "{name}");
        let gap = cpu
            .iter()
            .zip(&gpu)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        eprintln!(
            "{name}: {} hands in {} batches, largest gap {gap:.1e}",
            stats.hands, stats.batches
        );
        assert!(
            cpu.len() == gpu.len() && gap <= if exact { 0.0 } else { DF_GAP },
            "{name}: {gap}"
        );
    }
}

#[cfg(feature = "gpu-cubecl")]
#[test]
fn whole_trees_match_the_cpu() {
    use cubecl_backend::CubeclBackend;
    for precision in [Precision::F64, Precision::DoubleFloat] {
        match CubeclBackend::new(precision) {
            // Vulkan may round a division otherwise (`exact` only where the device promises IEEE).
            Ok(b) => trees_match_the_cpu(
                || Box::new(CubeclBackend::new(precision).unwrap()),
                precision == Precision::F64 && b.ieee(),
            ),
            // As in `cubecl_matches_the_cpu`: Apple GPUs have no f64.
            Err(e) if cfg!(target_os = "macos") && precision == Precision::F64 => {
                eprintln!("{precision:?}: {e}")
            }
            Err(e) => assert!(
                !std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1"),
                "THETA_GPU_TEST=1: {e}"
            ),
        }
    }
}

#[test]
fn whole_trees_on_the_metal_source_as_cpp_match_the_cpu() {
    if CppShim::new().is_some() {
        trees_match_the_cpu(|| Box::new(CppShim::new().expect("compiled above")), false);
    }
}

/// `fgs.metal` compiled as C++ (`metal_shim`) as a backend: the Metal kernel's logic and double-float arithmetic on a
/// machine without Metal.
pub(super) struct CppShim {
    dir: theta_runtime::tempdir::TempDir,
    done: std::collections::VecDeque<Vec<f64>>,
    /// Runs what it is given without the proof (`bounds`): to see what a refused batch would have done.
    pub(super) unproven: bool,
}

impl CppShim {
    /// None: no C++ compiler here.
    pub(super) fn new() -> Option<CppShim> {
        CppShim::with(&["-O2", "-ffp-contract=off"])
    }

    pub(super) fn with(options: &[&str]) -> Option<CppShim> {
        CppShim::edited(options, |source| source.to_string())
    }

    /// The shader changed by `edit`, compiled with `options`: a device that computes otherwise.
    pub(super) fn edited(options: &[&str], edit: impl Fn(&str) -> String) -> Option<CppShim> {
        let dir = theta_runtime::tempdir::TempDir::new("fgs-metal-cpp");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fgs/gpu");
        let shader = std::fs::read_to_string(src.join("fgs.metal")).unwrap();
        std::fs::write(dir.path().join("fgs.metal"), edit(&shader)).unwrap();
        // windows: no such program there, so None: the callers skip
        let out = std::process::Command::new("c++")
            .args(["-std=c++17", "-w"])
            .args(options)
            .arg("-I")
            .arg(dir.path())
            .arg("-I")
            .arg(src.join("metal_shim"))
            .arg("-I")
            .arg(&src)
            .arg(src.join("metal_shim/harness.cpp"))
            .arg("-o")
            .arg(dir.path().join("harness"))
            .output()
            .ok()?;
        assert!(
            out.status.success(),
            "fgs.metal as C++:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Some(CppShim {
            dir,
            done: Default::default(),
            unproven: false,
        })
    }
}

impl Backend for CppShim {
    fn name(&self) -> String {
        "fgs.metal as C++".into()
    }

    fn start(&mut self, tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<(), DeviceError> {
        if !self.unproven {
            bounds::admit(tables, batch, rounds)?;
        }
        let (shape, hands) = (batch.shape, batch.hands());
        let mut w: Vec<u32> = [
            shape.n,
            shape.pairs,
            shape.size,
            hands,
            shape.searches,
            rounds.len(),
        ]
        .map(|x| x as u32)
        .to_vec();
        for (k, r) in rounds.iter().enumerate() {
            w.extend([
                r.windows,
                (k * shape.searches) as u32,
                r.step.to_bits(),
                r.keep.to_bits(),
            ]);
        }
        let mut array = |v: Vec<u32>| {
            w.push(v.len() as u32);
            w.extend(v);
        };
        array(shape.ix.clone());
        array(
            (0..TABLE_LEN)
                .flat_map(|i| words(table_number(tables, i), Precision::DoubleFloat))
                .collect(),
        );
        array(
            batch
                .groups
                .iter()
                .flat_map(|g| &g.eq)
                .flat_map(|&x| words(x, Precision::DoubleFloat))
                .collect(),
        );
        array(
            (0..shape.searches * hands)
                .map(|i| batch.threshold(i / hands, i % hands))
                .collect(),
        );
        let (input, output) = (
            self.dir.path().join("in.bin"),
            self.dir.path().join("out.bin"),
        );
        std::fs::write(
            &input,
            w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
        )
        .map_err(|e| e.to_string())?;
        let status = std::process::Command::new(self.dir.path().join("harness"))
            .arg(&input)
            .arg(&output)
            .env("ASAN_OPTIONS", "detect_leaks=0")
            // A refused input run all the same ends in a sanitizer's report: expected, and long.
            .stderr(if self.unproven {
                std::process::Stdio::null()
            } else {
                std::process::Stdio::inherit()
            })
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("the harness ended with {status}").into());
        }
        let out = std::fs::read(&output).map_err(|e| e.to_string())?;
        let out: Vec<u32> = out
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| u32::from_le_bytes(b))
            .collect();
        self.done.push_back(
            out.as_chunks::<2>()
                .0
                .iter()
                .map(|&v| unwords(v, Precision::DoubleFloat))
                .collect(),
        );
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<f64>, DeviceError> {
        self.done
            .pop_front()
            .ok_or_else(|| "nothing started".into())
    }

    fn clear(&mut self) {
        self.done.clear();
    }

    fn largest(&self) -> usize {
        usize::MAX
    }
}

/// The check a device has to pass before its first solve: the kernels do; the same shader from a compiler that reorders sums, as WGSL
/// allows, does not, nor does a device that gives f32's digits, too few results or none.
#[test]
fn a_device_with_other_arithmetic_is_refused() {
    let Some(mut shim) = CppShim::new() else {
        eprintln!("no C++ compiler; skipping");
        return;
    };
    assert_eq!(self_check(&mut shim), Ok(None));
    let refused = |d: &mut dyn Backend| {
        let why = self_check(d).unwrap().expect("refused");
        eprintln!("{why}");
        why
    };
    let why = refused(&mut CppShim::with(&["-O2", "-ffast-math"]).unwrap());
    assert!(why.contains("arithmetic") && why.contains("50 rounds"));
    // The fault a real driver had: the hands alone do not show it.
    for which in 0..2 {
        assert!(refused(&mut fused(which).unwrap()).contains("averages"));
    }
    for (fault, says) in [
        (Fault::Rounded, "off by up to"),
        (Fault::Unwritten, "132 of 132 values are no numbers"),
        (Fault::Short, "1 values for 132"),
    ] {
        let inner = CppShim::new().unwrap();
        let mut broken = Broken {
            inner,
            good: 0,
            fault,
            most: usize::MAX,
        };
        assert!(refused(&mut broken).contains(says), "{fault:?}");
    }
    #[cfg(feature = "gpu-cubecl")]
    for precision in [Precision::F64, Precision::DoubleFloat] {
        if let Ok(mut b) = cubecl_backend::CubeclBackend::new(precision) {
            let t = std::time::Instant::now();
            assert_eq!(self_check(&mut b), Ok(None));
            eprintln!("{}: {:.3} s", b.name(), t.elapsed().as_secs_f64());
        }
    }
}

/// No search of the check's hands is near a tie: with every end equity off by up to 1e-13 of itself, a hundred times a device's own
/// error, the values stay within the check's bar, so a device is not refused for rounding another way.
#[test]
fn the_check_has_room_for_other_roundings() {
    struct Shaken(CppShim, u64);
    impl Backend for Shaken {
        fn name(&self) -> String {
            "shaken".into()
        }
        fn start(&mut self, t: &Tables, b: &Batch, rounds: &[Round]) -> Result<(), DeviceError> {
            let mut noise = || {
                self.1 = self
                    .1
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                1.0 + 1e-13 * ((self.1 >> 32) as f64 / 2f64.powi(31) - 1.0)
            };
            let groups: Vec<Group> = (b.groups.iter())
                .map(|g| Group {
                    eq: g.eq.iter().map(|e| e * noise()).collect(),
                    thr: g.thr.clone(),
                    lanes: g.lanes,
                })
                .collect();
            self.0.start(
                t,
                &Batch {
                    shape: b.shape,
                    groups: &groups,
                },
                rounds,
            )
        }
        fn finish(&mut self) -> Result<Vec<f64>, DeviceError> {
            self.0.finish()
        }
        fn clear(&mut self) {
            self.0.clear();
        }
        fn largest(&self) -> usize {
            usize::MAX
        }
    }
    for seed in 0..8 {
        let Some(shim) = CppShim::new() else {
            eprintln!("no C++ compiler; skipping");
            return;
        };
        assert_eq!(self_check(&mut Shaken(shim, seed)), Ok(None));
    }
}

/// A batch never has more end equities than the device takes in one buffer (128 MB on many Vulkan devices, 256 MB asked for).
#[test]
fn a_batch_fits_the_devices_largest_buffer() {
    let Some(inner) = CppShim::new() else {
        eprintln!("no C++ compiler; skipping");
        return;
    };
    let bb = 200_000i64;
    let setup = HandSetup::new(vec![9 * bb, 14 * bb, 6 * bb, 11 * bb], bb, bb / 2, bb);
    // Two groups of 4 players.
    let most = 2 * Shape::new(4).size * 8 * LANES as usize;
    let run = std::sync::Arc::new(Run {
        test_device: Stand(Mutex::new(Some(Box::new(Broken {
            inner,
            good: usize::MAX,
            fault: Fault::Start,
            most,
        })))),
        ..Run::new(1)
    });
    let model = crate::nash::EquityModel::Fgs {
        payouts: vec![50.0, 30.0, 20.0],
        bounty: None,
        depth: 2,
        depth_3way: 1,
        next_level: None,
    };
    with(&run, || {
        crate::nash::Solver::new(setup, model, 3, crate::nash::AlgorithmKind::FictitiousPlay)
            .map(|_| ())
            .unwrap()
    });
    let stats = run.stats();
    assert_eq!(stats.failed, None);
    assert!(stats.hands > 200 && stats.batches > 4, "{stats:?}");
}

/// Prizes a pair of f32 cannot hold are the CPU's, with the reason; every other unit gives the CPU's values.
#[test]
fn prizes_out_of_range_stay_on_the_cpu() {
    let bb = 200_000i64;
    let setup = HandSetup::new(vec![9 * bb, 14 * bb, 6 * bb], bb, bb / 2, bb);
    for (unit, fits) in [
        (1e-40, false),
        (1e-25, true),
        (1e-9, true),
        (1e9, true),
        (1e28, true),
        (1e34, false),
        (0.0, true),
    ] {
        let Some(shim) = CppShim::new() else {
            eprintln!("no C++ compiler; skipping");
            return;
        };
        let value = || {
            Calculator::new(&setup, vec![50.0 * unit, 30.0 * unit], 2, 1, None)
                .unwrap()
                .value(&setup.stacks, false, 1, None)
                .unwrap()
        };
        let run = std::sync::Arc::new(Run {
            test_device: Stand(Mutex::new(Some(Box::new(shim)))),
            ..Run::new(1)
        });
        let (want, got) = (value(), with(&run, value));
        for (a, b) in want.iter().zip(&got) {
            assert!(
                (a - b).abs() <= 1e-11 * 80.0 * unit,
                "{unit:e}: {a:e} {b:e}"
            );
        }
        let stats = run.stats();
        assert_eq!(
            (stats.failed.is_none(), stats.hands > 0),
            (fits, fits),
            "{unit:e}: {stats:?}"
        );
    }
}

/// Metal may fuse a product into the sum after it even with fast math off. In the averages that moves a last bit, and one at a half
/// then rounds to another threshold (about one threshold in 15,000 in a solve).
#[test]
fn the_metal_averages_are_never_fused() {
    #[cfg(target_arch = "x86_64")]
    if !std::arch::is_x86_feature_detected!("fma") {
        eprintln!("no fused multiply-add on this machine; skipping");
        return;
    }
    let dir = theta_runtime::tempdir::TempDir::new("fgs-metal-settle");
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fgs/gpu");
    // windows: no such program there: the test says so and skips below
    let mut c = std::process::Command::new("c++");
    c.args(["-std=c++17", "-O2", "-ffp-contract=fast", "-w"]);
    if cfg!(target_arch = "x86_64") {
        c.arg("-mfma");
    }
    let program = dir.path().join("settle");
    c.arg("-I").arg(src.join("metal_shim")).arg("-I").arg(&src);
    c.arg(src.join("metal_shim/settle.cpp"))
        .arg("-o")
        .arg(&program);
    let Ok(out) = c.output() else {
        eprintln!("no C++ compiler; skipping");
        return;
    };
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = std::process::Command::new(&program).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "0");
}

#[test]
fn the_metal_source_run_as_cpp_matches_the_cpu() {
    let Some(mut shim) = CppShim::new() else {
        assert!(
            !std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1"),
            "THETA_GPU_TEST=1 and no C++ compiler"
        );
        eprintln!("no C++ compiler; skipping");
        return;
    };
    device_matches_the_cpu(&mut shim, Precision::DoubleFloat, false);
}

/// A device for one [`Run`] ([`Run::test_device`]).
#[derive(Default)]
pub(super) struct Stand(pub(super) Mutex<Option<Box<dyn Backend>>>);

impl std::fmt::Debug for Stand {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Stand")
    }
}

/// How a [`Broken`] device fails at its last good batch's successor.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fault {
    /// `start` or `finish` is an error.
    Start,
    Finish,
    /// It wrote past the end of a buffer: the guard words say so.
    PastEnd,
    /// The kernel never wrote its results (they are NaN) or wrote too few.
    Unwritten,
    Short,
    /// The device has no memory: this many times.
    NoMemory(usize),
    /// The low parts are lost.
    Rounded,
    /// The batch it uploads is broken: refused by its proof (`bounds`), never launched.
    Index,
}

/// `inner` until `good` batches are done, then `fault`.
struct Broken {
    inner: CppShim,
    good: usize,
    fault: Fault,
    /// Bytes of its largest buffer: a batch over it is an error.
    most: usize,
}

impl Backend for Broken {
    fn name(&self) -> String {
        "a device that breaks".into()
    }

    fn start(&mut self, tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<(), DeviceError> {
        if self.good == 0 && self.fault == Fault::Start {
            return Err("lost the device".into());
        }
        if let (0, Fault::NoMemory(times @ 1..)) = (self.good, &mut self.fault) {
            *times -= 1;
            return Err(DeviceError::no_memory("out of device memory allocating 1 bytes"));
        }
        if batch.groups.iter().map(|g| g.eq.len() * 8).sum::<usize>() > self.most {
            return Err("the buffer is too big".into());
        }
        if self.good == 0 && self.fault == Fault::Index {
            let mut shape = batch.shape.clone();
            shape.ix[0] = shape.searches as u32;
            let groups = batch.groups;
            return self.inner.start(
                tables,
                &Batch {
                    shape: &shape,
                    groups,
                },
                rounds,
            );
        }
        self.inner.start(tables, batch, rounds)
    }

    fn finish(&mut self) -> Result<Vec<f64>, DeviceError> {
        let mut out = self.inner.finish()?;
        if self.good == 0 {
            match self.fault {
                Fault::Finish => return Err("lost the device".into()),
                Fault::PastEnd => theta_runtime::gpu_fault::guard_holds(&[0; 64], "thr")?,
                Fault::Unwritten => out.fill(f64::NAN),
                Fault::Short => out.truncate(1),
                Fault::Rounded => out.iter_mut().for_each(|x| *x = *x as f32 as f64),
                Fault::Start | Fault::Index | Fault::NoMemory(_) => {}
            }
        }
        self.good = self.good.saturating_sub(1);
        Ok(out)
    }

    fn clear(&mut self) {
        self.inner.clear();
    }

    fn largest(&self) -> usize {
        self.most
    }
}

/// A device that fails, at once or after good batches, in every way: the CPU values the rest, the answer is right and says
/// what happened; under gpu_only it is an error.
#[test]
fn a_failing_device_leaves_the_rest_to_the_cpu() {
    let bb = 200_000i64;
    let mut setup = HandSetup::new(vec![9 * bb, 14 * bb, 6 * bb, 11 * bb], bb, bb / 2, bb);
    setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
    let payouts = vec![50.0, 30.0, 20.0];
    let value = |calc: &Calculator| calc.value(&setup.stacks, false, 1, None);
    let want = value(&Calculator::new(&setup, payouts.clone(), 2, 1, None).unwrap()).unwrap();
    for (good, fault) in [
        (0, Fault::Start),
        (0, Fault::Finish),
        (1, Fault::Unwritten),
        (1, Fault::Short),
        (0, Fault::Index),
        (1, Fault::Index),
        (0, Fault::NoMemory(2)),
        (100, Fault::Finish),
        // Free pages go back and it is asked once more: no failure.
        (0, Fault::NoMemory(1)),
        (1, Fault::NoMemory(1)),
    ] {
        for strict in [false, true] {
            let Some(inner) = CppShim::new() else {
                eprintln!("no C++ compiler; skipping");
                return;
            };
            let device: Box<dyn Backend> = Box::new(Broken {
                inner,
                good,
                fault,
                most: usize::MAX,
            });
            let run = std::sync::Arc::new(Run {
                decision: Some(RunDevice {
                    device: "gpu".into(),
                    ..RunDevice::default()
                }),
                strict,
                test_device: Stand(Mutex::new(Some(device))),
                ..Run::new(1)
            });
            let got = with(&run, || {
                value(&Calculator::new(&setup, payouts.clone(), 2, 1, None).unwrap())
            });
            let (stats, block) = (run.stats(), run.block().unwrap());
            let breaks = good < 100 && fault != Fault::NoMemory(1);
            assert_eq!(stats.failed.is_some(), breaks, "{fault:?}");
            assert_eq!(!block["gpu_failure"].is_null(), breaks, "{block}");
            if fault == Fault::Index {
                let why = stats.failed.as_ref().unwrap();
                assert!(
                    why.starts_with("the FGS kernel's bounds: the call"),
                    "{why}"
                );
            }
            assert_eq!(
                block["device"],
                if stats.hands > 0 { "gpu" } else { "cpu" },
                "{block}"
            );
            assert_eq!(stats.hands > 0, good > 0 || !breaks);
            if breaks && strict {
                let e = got.unwrap_err();
                assert!(e.contains("gpu_only"), "{e}");
            } else {
                let gap = got
                    .unwrap()
                    .iter()
                    .zip(&want)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                assert!(gap < DF_GAP, "{fault:?}: {gap}");
            }
        }
    }
}

/// Batches under `min_hands` stay on the CPU and are counted; HRC's mode and the classic order of work are refused.
#[test]
fn small_batches_and_refusals() {
    let bb = 200_000i64;
    let setup = HandSetup::new(vec![9 * bb, 14 * bb, 6 * bb], bb, bb / 2, bb);
    let run = std::sync::Arc::new(Run {
        decision: Some(RunDevice {
            device: "gpu".into(),
            ..RunDevice::default()
        }),
        ..Run::new(1_000_000)
    });
    let calc = || {
        Calculator::new(&setup, vec![50.0, 30.0], 2, 1, None)
            .unwrap()
            .value(&setup.stacks, false, 1, None)
            .unwrap()
    };
    assert_eq!(with(&run, calc), calc());
    let block = run.block().unwrap();
    assert!(run.stats().small > 0 && run.stats().hands == 0);
    assert_eq!(block["device"], "cpu");
    assert!(
        block["device_note"].as_str().unwrap().contains("1000000"),
        "{block}"
    );
    // `gpu_only` leaves none of them to the CPU; `gpu` leaves those that do not pay.
    let of = |strict: bool| {
        let d = Decision {
            choice: theta_runtime::device::Choice::Gpu,
            note: None,
            warning: None,
            source: theta_runtime::device::Source::Argument,
            class: String::new(),
            auto: false,
            strict,
        };
        Run::of(&d, true).min_hands
    };
    assert_eq!((of(true), of(false)), (1, hands_that_pay()));
    assert!(hands_that_pay() >= MIN_HANDS_PER_THREAD);
    assert!(refusal(Compat::Hrc).unwrap().contains("HRC"));
    let before = set_mode(Some(FgsMode::Classic));
    assert!(refusal(Compat::Fixed).unwrap().contains("classic"));
    set_mode(before);
}

/// The shader with one product of the threshold averages fused into the sum, as NVIDIA's Vulkan driver did it (which of the two is
/// the compiler's choice).
pub(super) fn fused(which: usize) -> Option<CppShim> {
    const RIGHT: &str = "float a = fresh + old;";
    let wrong = [
        "float a = fma(float(answer[pos]), r.step, old);",
        "float a = fma(avg[pos], r.keep, fresh);",
    ][which];
    CppShim::edited(&["-O2", "-ffp-contract=off"], |s| {
        assert_eq!(s.matches(RIGHT).count(), 1);
        s.replace(RIGHT, wrong)
    })
}

/// A device that computes something else is refused for good; one that failed to run the check (memory another program holds) is
/// tried again.
#[test]
fn a_passing_failure_does_not_refuse_a_device_for_good() {
    let broken = |fault| -> Box<dyn Backend> {
        Box::new(Broken {
            inner: CppShim::new().unwrap(),
            good: 0,
            fault,
            most: usize::MAX,
        })
    };
    if CppShim::new().is_none() {
        eprintln!("no C++ compiler; skipping");
        return;
    }
    let (mut device, refused) = (None, OnceLock::new());
    for fault in [Fault::Start, Fault::Finish] {
        let e = checked_device(&mut device, &refused, || Ok(broken(fault))).unwrap_err();
        assert!(e == DeviceError::from("lost the device") && device.is_none(), "{e}");
    }
    let good = || -> Result<Box<dyn Backend>, DeviceError> { Ok(Box::new(CppShim::new().unwrap())) };
    // No memory for the check: free pages go back and it is run once more.
    let e = checked_device(&mut device, &refused, || Ok(broken(Fault::NoMemory(2)))).unwrap_err();
    assert!(matches!(e, DeviceError::NoMemory(_)) && device.is_none(), "{e}");
    checked_device(&mut device, &refused, || Ok(broken(Fault::NoMemory(1)))).unwrap();
    device = None;
    checked_device(&mut device, &refused, good).unwrap();
    assert!(device.is_some());
    device = None;
    // One that computes something else, or writes past its buffers, is.
    for fault in [Fault::Rounded, Fault::PastEnd] {
        let refused = OnceLock::new();
        let e = checked_device(&mut device, &refused, || Ok(broken(fault))).unwrap_err();
        assert!(fault != Fault::PastEnd || e.to_string().contains("past the end"), "{e}");
        assert_eq!(checked_device(&mut device, &refused, good), Err(e));
    }
}

/// A decision looks for the device once at most, and says why it failed: a card that fails pays for a whole check each time.
#[test]
fn a_decision_looks_for_the_device_once() {
    let looked = std::cell::Cell::new(0);
    let ask = |requested: theta_runtime::device::Wanted, never: Option<&str>, up: bool| {
        looked.set(0);
        let ready = || {
            looked.set(looked.get() + 1);
            up.then_some(()).ok_or_else(|| "out of memory".to_string())
        };
        let never = never.map(str::to_string);
        let d = decide_on(requested, 4, 3, never, Compat::Fixed, true, ready);
        (d, looked.get())
    };
    let (d, times) = ask(theta_runtime::device::Wanted::Gpu, None, false);
    let d = d.unwrap();
    assert!(!d.choice.uses_gpu() && d.note.unwrap().contains("out of memory"));
    assert_eq!(times, 1);
    let (d, times) = ask(theta_runtime::device::Wanted::Gpu, None, true);
    assert!(d.unwrap().choice.uses_gpu() && times == 1);
    assert!(ask(theta_runtime::device::Wanted::GpuOnly, None, false)
        .0
        .unwrap_err()
        .contains("out of memory"));
    // Refused by the mode while a device is there: said out loud.
    let (d, times) = ask(theta_runtime::device::Wanted::Gpu, Some("the mode"), true);
    assert!(d.unwrap().warning.unwrap().contains("the mode") && times == 1);
    assert_eq!(ask(theta_runtime::device::Wanted::Cpu, None, true).1, 0);
}

/// A device without f64 (also one whose driver lists it and refused it) gets double-float.
#[cfg(feature = "gpu-cubecl")]
#[test]
fn no_f64_means_double_float() {
    let info = |f64| theta_runtime::cubecl_device::DeviceInfo {
        runtime: "wgpu (vulkan)".into(),
        name: "a card".into(),
        software: false,
        host_memory: false,
        f64,
        fallback: None,
    };
    let refusal = cubecl_backend::refusal;
    assert_eq!(refusal(&info(true), Precision::F64), None);
    assert!(refusal(&info(false), Precision::F64)
        .unwrap()
        .contains("no f64"));
    assert_eq!(refusal(&info(false), Precision::DoubleFloat), None);
}

/// FGS solves one after another, each batch from a thread of its own as in [`Calculator::solve_on_device`]: they share one stream, so what
/// the device is asked for does not grow with their number (before 2026-12-26: two streams more a solve, and `theta tune` ran out of a
/// 24 GB card), and the values are the first solve's to the bit.
#[cfg(feature = "gpu-cubecl")]
#[test]
fn solves_after_solves_take_no_more_memory() {
    use theta_runtime::cubecl_memory::{held, keeps};
    let Ok((client, _)) = theta_runtime::cubecl_device::device() else { return };
    if ready().is_err() {
        return;
    }
    let bb = 200_000i64;
    let solve = |n: usize| {
        let stacks = [18, 12, 25, 14][..n].iter().map(|s| s * bb).collect();
        let mut setup = HandSetup::new(stacks, bb, bb / 2, bb).with_compat(Compat::Fixed);
        setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
        let calc = || Calculator::new(&setup, vec![50.0, 30.0, 20.0], 2, 1, None).unwrap().value(&setup.stacks, false, 1, None).unwrap();
        let run = std::sync::Arc::new(Run::new(1));
        let v = with(&run, calc);
        assert!(run.stats().failed.is_none() && run.stats().hands > 0, "{:?}", run.stats());
        v
    };
    let first = [solve(3), solve(4)];
    let start = held(&client);
    for i in 0..30 {
        let v = solve(3 + i % 2);
        assert_eq!(v, first[i % 2]);
        let now = held(&client);
        // Other tests of this process may have made a stream of their own meanwhile.
        assert!(now.streams < start.streams + 10 && now.free() <= keeps(&client), "solve {i}: {now:?} after {start:?}");
    }
}
