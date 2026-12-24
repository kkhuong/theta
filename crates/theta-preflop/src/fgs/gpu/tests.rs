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

#[cfg(feature = "gpu-cubecl")]
#[test]
fn cubecl_matches_the_cpu() {
    use super::Backend;
    use cubecl_backend::CubeclBackend;
    for precision in [Precision::F64, Precision::DoubleFloat] {
        let mut b = match CubeclBackend::new(precision) {
            Ok(b) => b,
            Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => panic!("THETA_GPU_TEST=1: {e}"),
            Err(e) => {
                eprintln!("no CubeCL device for {precision:?} ({e}); skipping");
                continue;
            }
        };
        eprintln!("FGS kernel on {}", b.name());
        for (n, count) in [(2, 40), (3, 40), (4, 33), (6, 20), (9, 5)] {
            let (values, groups, shape) = cpu(n, count, 50);
            let got = b.run(tables(Compat::Fixed).unwrap(), &Batch { shape: &shape, groups: &groups }, &rounds(50)).unwrap();
            let (mut worst, mut same) = (0.0f64, 0);
            for (h, v) in values.iter().enumerate() {
                for p in 0..n {
                    let g = got[h * n + p];
                    worst = worst.max((g - v[p]).abs());
                    same += usize::from(g.to_bits() == v[p].to_bits());
                    assert!(!g.is_nan());
                }
            }
            eprintln!("{precision:?} {n} players: {same} of {} the same bits, largest gap {worst:.3e}", n * count);
            if precision == Precision::F64 {
                assert_eq!(same, n * count);
            } else {
                assert!(worst < 5e-5);
            }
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
