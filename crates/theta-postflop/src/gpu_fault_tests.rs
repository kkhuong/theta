//! Injected GPU failures (`gpu_fault`) on every kernel and storage (2026-12-21): the step that failed is an error, at
//! the step it happened, whether the device says so or not; the game started again afterwards (`Game::restart_solve`)
//! solves to the same bits as a game nothing ever touched.

use crate::gpu_fault::{inject, Fault};
use crate::gpu_lock_tests::{game, Storage};
use crate::tree::Node;
use crate::Game;

const RIVER: &str = "Ks 7d 2c 5h 9s";
const TURN: &str = "Ks 7d 2c 5h";
const STEPS: u32 = 8;

/// Every solver state bit of a game, pre-order.
fn state(g: &Game) -> Vec<u32> {
    fn walk(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                if let Some(p) = a.packed.as_deref() {
                    out.extend(p.regrets.iter().map(|&x| x as u16 as u32).chain(p.strat.iter().map(|&x| x as u32)));
                    out.extend([p.regret_scale.to_bits(), p.strat_scale.to_bits()]);
                }
                a.children.iter().for_each(|c| walk(c, out));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let mut out = vec![g.iteration];
    walk(&g.root, &mut out);
    out
}

fn cpu(g: &mut Game, n: u32) {
    for _ in 0..n {
        g.iterate();
    }
}

/// A kernel run one iteration at a time: how many iterations passed before the error, and the error.
type Stepper = fn(&mut Game, u32) -> Result<(), (u32, theta_runtime::error::Error)>;

macro_rules! stepper {
    ($g:ident, $new:expr, |$s:ident| $step:expr) => {
        |$g: &mut Game, n: u32| {
            let mut $s = $new.map_err(|e| (u32::MAX, e))?;
            for i in 0..n {
                $step.map_err(|e| (i, e))?;
            }
            Ok(())
        }
    };
}

/// The kernels of this build and machine, with the commands an iteration takes (the split: one a pass).
fn steppers() -> Vec<(&'static str, u32, Stepper)> {
    #[allow(unused_mut)]
    let mut v: Vec<(&'static str, u32, Stepper)> = vec![];
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if crate::gpu::GpuSolver::available() {
        v.push(("metal breadth-first", 1, stepper!(g, crate::gpu::GpuSolver::new(g), |s| s.iterate(1))));
        v.push(("metal subtree", 1, stepper!(g, crate::gpu_subtree::SubtreeSolver::new(g), |s| s.iterate(1))));
        v.push(("cpu+gpu split", 2, stepper!(g, crate::gpu_split::SplitRun::new(g, Some(0.5), 2), |s| s.iterate(g, 1))));
    }
    #[cfg(feature = "gpu-cubecl")]
    if let Ok((_, info)) = crate::gpu_cubecl::device() {
        eprintln!("CubeCL on {}", info.text());
        v.push(("cubecl", 1, stepper!(g, crate::gpu_cubecl::CubeclSolver::new(crate::gpu_cubecl::device().unwrap().0, g), |s| s.iterate(1))));
    }
    if v.is_empty() {
        eprintln!("no GPU: skipped");
    }
    v
}

fn check(what: &str, make: &dyn Fn() -> Game) {
    let mut never = make();
    cpu(&mut never, 10);
    let never = state(&never);
    // The split solves the tree written out in full (`SplitRun::new`: suit twins and dead-card rivers built one by one),
    // and the game keeps that tree: a fresh one of the same shape is what its restart must equal.
    let mut full = make();
    full.expand_isomorphic();
    cpu(&mut full, 10);
    let never_full = state(&full);
    let mut ran = 0;
    for (kernel, per, run) in steppers() {
        inject(None);
        match run(&mut make(), STEPS) {
            Ok(()) => {}
            // This storage or a lock is not on this kernel (its own tests say which).
            Err((u32::MAX, why)) => {
                eprintln!("{what} on {kernel}: not run ({why})");
                continue;
            }
            Err((i, e)) => panic!("{what} on {kernel}: iteration {i} failed with nothing injected: {e}"),
        }
        ran += 1;
        let never = if kernel == "cpu+gpu split" { &never_full } else { &never };
        for fault in [Fault::Error, Fault::LateError, Fault::Silent] {
            for at in [0, STEPS / 2, STEPS - 1] {
                // The last pass of iteration `at`, so the split's failure is in its second pass once too.
                let mut g = make();
                inject(Some((at * per + if at == 0 { 0 } else { per - 1 }, fault)));
                let failed = run(&mut g, STEPS);
                assert_eq!(inject(None), None, "{what} on {kernel}: {fault:?} at {at} was never reached");
                let (i, e) = failed.expect_err(&format!("{what} on {kernel}: {fault:?} at iteration {at} passed for a good solve"));
                assert_eq!(i, at, "{what} on {kernel}: {fault:?}: {e}");
                assert!(e.to_string().contains(if fault == Fault::Silent { "never written" } else { "injected" }), "{what} on {kernel}: {fault:?}: {e}");
                g.restart_solve().unwrap();
                assert_eq!(g.iteration, 0);
                cpu(&mut g, 10);
                assert!(state(&g) == *never, "{what} on {kernel}: {fault:?} at {at}: the solve after the restart is not a fresh one");
            }
        }
    }
    eprintln!("{what}: {ran} kernels");
}

#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_failed_step_is_an_error_and_the_restart_is_a_fresh_solve() {
    for storage in [Storage::F32, Storage::LowMemory, Storage::Compact] {
        check(&format!("river {storage:?}"), &|| game(RIVER, storage));
    }
    check("river 16-bit", &|| {
        let mut g = game(RIVER, Storage::F32);
        g.set_compression(true);
        g
    });
    // `THETA_GPU_TEST_SPOTS=small`: rivers only.
    if crate::gpu_check::small_spots() {
        return;
    }
    for storage in [Storage::Iso, Storage::Compact] {
        check(&format!("turn {storage:?}"), &|| game(TURN, storage));
    }
}

/// The kernels of this build and machine, each by name (the routing would give a small river to one of them only).
#[cfg(any(feature = "gpu-cubecl", all(feature = "gpu", target_os = "macos")))]
fn kernels_here() -> impl Iterator<Item = theta_runtime::device::Kernel> {
    theta_runtime::device::Kernel::ALL.into_iter().filter(|&k| crate::each_device::kernel_here(k))
}

/// However many iterations a caller asks for at once, a kernel gets `gpu_commands::MOST_IN_A_COMMAND` at a time: of two such commands and one iteration, the
/// third can fail.
#[cfg(any(feature = "gpu-cubecl", all(feature = "gpu", target_os = "macos")))]
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_long_step_is_several_commands() {
    use crate::gpu_kernel::Kernel as Ran;
    use theta_runtime::device::Kernel;
    for kernel in kernels_here() {
        let expected = match kernel {
            Kernel::MetalBf => Ran::BreadthFirst,
            Kernel::MetalSubtree => Ran::Subtree,
            Kernel::Cubecl => Ran::Cubecl,
        };
        let name = kernel.name();
        let mut g = game(RIVER, Storage::F32);
        let mut run = crate::gpu_kernel::GpuRun::start_kernel(&mut g, kernel).unwrap();
        assert_eq!(run.kernel(), expected);
        inject(Some((2, Fault::Error)));
        let done = run.iterate(2 * crate::gpu_commands::MOST_IN_A_COMMAND + 1);
        assert_eq!(inject(None), None, "{name}: no third command");
        assert!(done.is_err(), "{name}: its error is lost");
    }
}

/// A run sizes its commands by time: the first has one iteration, so a step of two is two commands.
#[cfg(any(feature = "gpu-cubecl", all(feature = "gpu", target_os = "macos")))]
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_runs_first_command_is_one_iteration() {
    for kernel in kernels_here() {
        let mut g = game(RIVER, Storage::F32);
        let mut run = crate::gpu_kernel::GpuRun::start_kernel(&mut g, kernel).unwrap();
        inject(Some((1, Fault::Error)));
        let done = run.iterate(2);
        assert_eq!(inject(None), None, "{}: both iterations in one command", kernel.name());
        assert!(done.is_err(), "{}: its error is lost", kernel.name());
    }
}

/// Commands are sized by the clock, so two runs of one solve are cut differently: every cut gives the same bits.
#[cfg(any(feature = "gpu-cubecl", all(feature = "gpu", target_os = "macos")))]
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn how_a_step_is_cut_changes_no_bit() {
    use crate::gpu_commands::CommandSize;
    const ITERATIONS: u32 = 24;
    for kernel in kernels_here() {
        for (board, storage) in [(RIVER, Storage::F32), (RIVER, Storage::LowMemory), (RIVER, Storage::Compact), (TURN, Storage::F32)] {
            let solved = |size| {
                let mut g = game(board, storage);
                let mut run = crate::gpu_kernel::GpuRun::start_kernel(&mut g, kernel).unwrap().with_commands(size);
                run.iterate(ITERATIONS).unwrap();
                run.finish(&mut g).unwrap();
                state(&g)
            };
            let whole = solved(CommandSize::Fixed(ITERATIONS));
            for size in [CommandSize::Fixed(1), CommandSize::Fixed(7), CommandSize::by_time()] {
                assert!(solved(size.clone()) == whole, "{} on {board} {storage:?}: {size:?}", kernel.name());
            }
        }
    }
}

/// A nodelocked game keeps its lock through the restart.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_restart_keeps_the_nodelocks() {
    for storage in [Storage::F32, Storage::LowMemory] {
        check(&format!("locked river {storage:?}"), &|| {
            let mut g = game(RIVER, storage);
            let (p, mut st) = g.strategy_at("r:0").unwrap();
            let n = g.t.hands[p].len();
            st.iter_mut().enumerate().for_each(|(i, x)| *x = 1.0 + ((i / n + i % n) % 3) as f32);
            let mask: Vec<bool> = (0..n).map(|h| h % 4 != 0).collect();
            g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
            g
        });
    }
}

/// Without a GPU: a solve from any state, restarted, is a fresh one; what a restart would lose is refused.
#[test]
fn a_restart_on_the_cpu_is_a_fresh_solve() {
    for storage in [Storage::F32, Storage::LowMemory, Storage::Compact] {
        let (mut a, mut b) = (game(RIVER, storage), game(RIVER, storage));
        cpu(&mut a, 3);
        a.park_last_iterate();
        a.restart_solve().unwrap();
        cpu(&mut a, 4);
        cpu(&mut b, 4);
        assert!(state(&a) == state(&b), "{storage:?}");
    }
    let mut g = game(RIVER, Storage::F32);
    let Node::Action(a) = &mut g.root else { unreachable!() };
    a.locked = true;
    assert!(g.restart_solve().unwrap_err().to_string().contains("locked decision"));
}

/// The router and the split refuse everything after a failed step: nothing copies its rows out.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn nothing_is_read_from_a_failed_run() {
    use crate::{gpu_kernel::GpuRun, gpu_split::SplitRun};
    if !GpuRun::available() {
        return;
    }
    let mut g = game(RIVER, Storage::F32);
    let mut run = GpuRun::start(&mut g).unwrap();
    inject(Some((1, Fault::Silent)));
    run.iterate(1).unwrap();
    let e = run.iterate(1).unwrap_err();
    for again in [run.iterate(1), run.sync_strategy_sums(&mut g), run.write_back(&mut g), run.finish(&mut g)] {
        assert_eq!(again.unwrap_err(), e);
    }
    let mut g = game(RIVER, Storage::F32);
    let mut run = SplitRun::new(&mut g, Some(0.5), 2).unwrap();
    inject(Some((3, Fault::Error)));
    run.iterate(&mut g, 1).unwrap();
    let e = run.iterate(&mut g, 1).unwrap_err();
    for again in [run.iterate(&mut g, 1), run.sync_strategy_sums(&mut g), run.write_back(&mut g), run.finish(&mut g)] {
        assert_eq!(again.unwrap_err(), e);
    }
    // A copy back that fails.
    let mut g = game(RIVER, Storage::F32);
    let mut run = GpuRun::start(&mut g).unwrap();
    inject(Some((1, Fault::CopyBack)));
    run.iterate(1).unwrap();
    assert!(run.sync_strategy_sums(&mut g).unwrap_err().to_string().contains("could not be read"));
}

/// What the marks and their check cost a step (run in a quiet window: `--ignored --nocapture`), beside steps of 1 and
/// 10 iterations. The breadth-first kernel marks one row only: less than this.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[ignore = "timing"]
fn the_marks_cost_next_to_nothing() {
    for board in [RIVER, TURN] {
        let mut g = game(board, Storage::F32);
        let mut s = crate::gpu_subtree::SubtreeSolver::new(&mut g).unwrap();
        s.iterate(10).unwrap();
        let best = |f: &mut dyn FnMut() -> f64| (0..50).map(|_| f()).fold(f64::INFINITY, f64::min);
        let marks = best(&mut || s.mark_seconds());
        let [one, ten] = [1, 10].map(|n| {
            best(&mut || {
                let t = std::time::Instant::now();
                s.iterate(n).unwrap();
                t.elapsed().as_secs_f64()
            })
        });
        eprintln!("MARKS {board}: {} units, marks + check {:.2} us; step of 1 iteration {:.1} us ({:.3} %), of 10 {:.1} us ({:.3} %)",
            s.units(), marks * 1e6, one * 1e6, 100.0 * marks / one, ten * 1e6, 100.0 * marks / ten);
    }
}
