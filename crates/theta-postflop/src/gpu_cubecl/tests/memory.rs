//! What a solve leaves of the device's memory (`theta_runtime::cubecl_memory`), 2-way and 3-way, on the process's own device: CUDA, Vulkan or
//! CubeCL's Metal runtime, whichever it is.
use super::*;
use crate::gpu_multiway_cubecl::GpuMultiwayCubecl;
use theta_runtime::cubecl_memory::{held, keeps};

/// The 2-way solve `k` of four sizes: the bits of its regrets and sums.
fn two_way(c: &Client, k: usize) -> Vec<u32> {
    let boards: [(&str, &[f64], bool); 4] = [("Ks7d2c5h9s", &[50.0], true), ("Ks7d2c5h", &[33.0, 75.0], false), ("Ks7d2c5hTd", &[33.0, 75.0], false), ("Kh9h5d2d", &[50.0], true)];
    let (board, bets, wide) = boards[k % 4];
    let mut g = game(board, bets, 2, wide);
    let mut s = CubeclSolver::new(c.clone(), &mut g).unwrap();
    s.iterate(4).unwrap();
    s.finish(&mut g).unwrap();
    let mut out = Vec::new();
    bits(&g.root, &mut out);
    assert!(out.iter().any(|&x| x != 0));
    out
}

/// A 3-way solve's EVs. (Compensated f32 sums, so that software Vulkan runs it too.)
fn three_way(c: &Client) -> Vec<u64> {
    let mut g = crate::gpu_multiway_check::turn_small().game(false);
    let mut k = GpuMultiwayCubecl::with_options(c.clone(), &g, false).unwrap();
    crate::gpu_multiway_plan::solve_to(&mut k, &mut g, 4).unwrap();
    g.exploitability().0.iter().map(|x| x.to_bits()).collect()
}

/// 30 solves of different sizes, each on a thread of its own as a website's and a job's are: what lies free of the device's memory stays
/// under the limit (before 2026-12-26 each thread's pages stayed for good). Then two solves at once, over and over, one ending and
/// giving back while the other runs: the same bits as alone.
#[test]
fn gpu_cubecl_solves_on_fresh_threads_give_their_memory_back() {
    let Ok((c, _)) = device() else { return };
    let alone: Vec<Vec<u32>> = (0..4).map(|k| two_way(&c, k)).collect();
    let alone3 = three_way(&c);
    let fresh = |k: usize| {
        std::thread::scope(|s| {
            s.spawn(|| if k % 5 == 4 { assert_eq!(three_way(&c), alone3) } else { assert!(two_way(&c, k) == alone[k % 4], "solve {k}") }).join().unwrap()
        });
    };
    for k in 0..30 {
        fresh(k);
        // (Another test's solve may be at work: what is in use is not counted, only what lies free.)
        let now = held(&c);
        assert!(now.free() <= keeps(&c), "after solve {k}: {now:?}");
    }
    std::thread::scope(|s| {
        s.spawn(|| (0..6).for_each(|_| assert!(two_way(&c, 3) == alone[3], "the larger one, beside others")));
        s.spawn(|| {
            for k in 0..12 {
                assert!(two_way(&c, k) == alone[k % 4], "solve {k}, beside another");
                // Whatever the size: everything free, now.
                theta_runtime::cubecl_memory::give_back(&c, 0);
            }
        });
    });
}
