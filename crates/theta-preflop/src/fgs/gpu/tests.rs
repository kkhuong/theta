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
        let solver = |_: ()| ThresholdSolver::new(setup, calc.end_equities_batched(setup, 1, None).unwrap(), tables(setup.compat).unwrap());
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

/// Hands of 2 to 9 players on the device: with f64 the CPU's bits, with double-float within [`DF_GAP`].
#[allow(dead_code)]
pub(super) fn device_matches_the_cpu(b: &mut dyn Backend, precision: Precision) {
    eprintln!("FGS kernel on {}", b.name());
    for (n, count, iterations) in [(2, 40, 50), (3, 200, 200), (4, 300, 50), (6, 100, 50), (9, 12, 200)] {
        let (values, groups, shape) = cpu(n, count, iterations);
        let got = b.run(tables(Compat::Fixed).unwrap(), &Batch { shape: &shape, groups: &groups }, &rounds(iterations)).unwrap();
        assert_eq!(got.len(), n * count);
        let (mut worst, mut same) = (0.0f64, 0);
        for (g, v) in got.iter().zip(values.iter().flatten()) {
            assert!(!g.is_nan());
            worst = worst.max((g - v).abs());
            same += usize::from(g.to_bits() == v.to_bits());
        }
        eprintln!("{precision:?} {n} players: {same} of {} the same bits, largest gap {worst:.3e}", n * count);
        match precision {
            Precision::F64 => assert_eq!(same, n * count),
            Precision::DoubleFloat => assert!(worst < DF_GAP),
        }
    }
}

#[cfg(feature = "gpu-cubecl")]
#[test]
fn cubecl_matches_the_cpu() {
    for precision in [Precision::F64, Precision::DoubleFloat] {
        match cubecl_backend::CubeclBackend::new(precision) {
            Ok(mut b) => device_matches_the_cpu(&mut b, precision),
            Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => panic!("THETA_GPU_TEST=1: {e}"),
            Err(e) => eprintln!("no CubeCL device for {precision:?} ({e}); skipping"),
        }
    }
}

/// Whole trees valued with the device's batches: the ends' equities are the CPU's.
#[cfg(feature = "gpu-cubecl")]
#[test]
fn whole_trees_match_the_cpu() {
    use crate::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};
    if cubecl_backend::CubeclBackend::best().is_err() {
        assert!(!std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1"), "THETA_GPU_TEST=1 and no device");
        return;
    }
    let bb = 200_000i64;
    for (stacks, depth) in [(vec![9.0, 14.0, 6.5, 11.0], 2), (vec![12.0, 0.7, 20.0], 3)] {
        let mut setup = HandSetup::new(stacks.iter().map(|s| (s * bb as f64) as i64).collect(), bb, bb / 2, bb);
        setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
        let model = || EquityModel::Fgs { payouts: vec![50.0, 30.0, 20.0], bounty: None, depth, depth_3way: 1, next_level: None };
        let ends = || -> Vec<f64> {
            let s = Solver::new(setup.clone(), model(), 3, AlgorithmKind::FictitiousPlay).unwrap();
            s.nodes.iter().filter_map(|n| if let NodeKind::End(e) = &n.kind { Some(e.equity.iter().flatten().copied().collect::<Vec<_>>()) } else { None }).flatten().collect()
        };
        let cpu = ends();
        let run = std::sync::Arc::new(Run::new(1));
        let gpu = with(&run, ends);
        let stats = run.stats();
        assert_eq!(stats.failed, None);
        assert!(stats.hands > 0);
        let gap = cpu.iter().zip(&gpu).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        eprintln!("{} players depth {depth}: {stats:?}, largest gap {gap:.1e}", stacks.len());
        assert!(cpu.len() == gpu.len() && gap <= 1e-9, "{gap}");
    }
}

/// `fgs.metal` compiled as C++ (`metal_shim`) as a backend: the Metal kernel's logic and double-float arithmetic on a
/// machine without Metal.
struct CppShim {
    dir: theta_runtime::tempdir::TempDir,
    done: std::collections::VecDeque<Vec<f64>>,
}

impl CppShim {
    /// None: no C++ compiler here.
    fn new() -> Option<CppShim> {
        let dir = theta_runtime::tempdir::TempDir::new("fgs-metal-cpp");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fgs/gpu");
        let out = std::process::Command::new("c++")
            .args(["-std=c++17", "-O2", "-ffp-contract=off", "-w"])
            .arg("-I")
            .arg(src.join("metal_shim"))
            .arg("-I")
            .arg(&src)
            .arg(src.join("metal_shim/harness.cpp"))
            .arg("-o")
            .arg(dir.path().join("harness"))
            .output()
            .ok()?;
        assert!(out.status.success(), "fgs.metal as C++:\n{}", String::from_utf8_lossy(&out.stderr));
        Some(CppShim { dir, done: Default::default() })
    }
}

impl Backend for CppShim {
    fn name(&self) -> String {
        "fgs.metal as C++".into()
    }

    fn start(&mut self, tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<(), String> {
        let (shape, hands) = (batch.shape, batch.hands());
        let mut w: Vec<u32> = [shape.n, shape.pairs, shape.size, hands, shape.searches, rounds.len()].map(|x| x as u32).to_vec();
        for (k, r) in rounds.iter().enumerate() {
            w.extend([r.windows, (k * shape.searches) as u32, r.step.to_bits(), r.keep.to_bits()]);
        }
        let mut array = |v: Vec<u32>| {
            w.push(v.len() as u32);
            w.extend(v);
        };
        array(shape.ix.clone());
        array((0..TABLE_LEN).flat_map(|i| words(table_number(tables, i), Precision::DoubleFloat)).collect());
        array(batch.groups.iter().flat_map(|g| &g.eq).flat_map(|&x| words(x, Precision::DoubleFloat)).collect());
        array((0..shape.searches * hands).map(|i| batch.threshold(i / hands, i % hands)).collect());
        let (input, output) = (self.dir.path().join("in.bin"), self.dir.path().join("out.bin"));
        std::fs::write(&input, w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).map_err(|e| e.to_string())?;
        let status = std::process::Command::new(self.dir.path().join("harness")).arg(&input).arg(&output).status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("the harness ended with {status}"));
        }
        let out = std::fs::read(&output).map_err(|e| e.to_string())?;
        let out: Vec<u32> = out.as_chunks::<4>().0.iter().map(|&b| u32::from_le_bytes(b)).collect();
        self.done.push_back(out.as_chunks::<2>().0.iter().map(|&v| unwords(v, Precision::DoubleFloat)).collect());
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<f64>, String> {
        self.done.pop_front().ok_or_else(|| "nothing started".into())
    }

    fn clear(&mut self) {
        self.done.clear();
    }
}

#[test]
fn the_metal_source_run_as_cpp_matches_the_cpu() {
    let Some(mut shim) = CppShim::new() else {
        assert!(!std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1"), "THETA_GPU_TEST=1 and no C++ compiler");
        eprintln!("no C++ compiler; skipping");
        return;
    };
    device_matches_the_cpu(&mut shim, Precision::DoubleFloat);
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
    /// The kernel never wrote its results (they are NaN) or wrote too few.
    Unwritten,
    Short,
}

/// `inner` until `good` batches are done, then `fault`.
struct Broken {
    inner: CppShim,
    good: usize,
    fault: Fault,
}

impl Backend for Broken {
    fn name(&self) -> String {
        "a device that breaks".into()
    }

    fn start(&mut self, tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<(), String> {
        if self.good == 0 && self.fault == Fault::Start {
            return Err("lost the device".into());
        }
        self.inner.start(tables, batch, rounds)
    }

    fn finish(&mut self) -> Result<Vec<f64>, String> {
        let mut out = self.inner.finish()?;
        if self.good == 0 {
            match self.fault {
                Fault::Finish => return Err("lost the device".into()),
                Fault::Unwritten => out.fill(f64::NAN),
                Fault::Short => out.truncate(1),
                Fault::Start => {}
            }
        }
        self.good = self.good.saturating_sub(1);
        Ok(out)
    }

    fn clear(&mut self) {
        self.inner.clear();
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
    for (good, fault) in [(0, Fault::Start), (0, Fault::Finish), (1, Fault::Unwritten), (1, Fault::Short), (100, Fault::Finish)] {
        for strict in [false, true] {
            let Some(inner) = CppShim::new() else {
                eprintln!("no C++ compiler; skipping");
                return;
            };
            let device: Box<dyn Backend> = Box::new(Broken { inner, good, fault });
            let run = std::sync::Arc::new(Run {
                decision: Some(RunDevice { device: "gpu".into(), ..RunDevice::default() }),
                strict,
                test_device: Stand(Mutex::new(Some(device))),
                ..Run::new(1)
            });
            let got = with(&run, || value(&Calculator::new(&setup, payouts.clone(), 2, 1, None).unwrap()));
            let (stats, block) = (run.stats(), run.block().unwrap());
            let breaks = good < 100;
            assert_eq!(stats.failed.is_some(), breaks, "{fault:?}");
            assert_eq!(!block["gpu_failure"].is_null(), breaks, "{block}");
            assert_eq!(block["device"], if stats.hands > 0 { "gpu" } else { "cpu" }, "{block}");
            assert_eq!(stats.hands > 0, good > 0);
            if breaks && strict {
                let e = got.unwrap_err();
                assert!(e.contains("gpu_only"), "{e}");
            } else {
                let gap = got.unwrap().iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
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
    let run = std::sync::Arc::new(Run { decision: Some(RunDevice { device: "gpu".into(), ..RunDevice::default() }), ..Run::new(1_000_000) });
    let calc = || Calculator::new(&setup, vec![50.0, 30.0], 2, 1, None).unwrap().value(&setup.stacks, false, 1, None).unwrap();
    assert_eq!(with(&run, calc), calc());
    let block = run.block().unwrap();
    assert!(run.stats().small > 0 && run.stats().hands == 0);
    assert_eq!(block["device"], "cpu");
    assert!(block["device_note"].as_str().unwrap().contains("1000000"), "{block}");
    assert!(refusal(Compat::Hrc).unwrap().contains("HRC"));
    let before = set_mode(Some(FgsMode::Classic));
    assert!(refusal(Compat::Fixed).unwrap().contains("classic"));
    set_mode(before);
}
