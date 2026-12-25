//! CubeCL on Vulkan, its SPIR-V compiler against the WGSL one Theta no longer uses (results/no_wgsl_2026-12-24), both in one
//! process on the same games, alternating: exactness against the CPU kernel after the same iterations, and ms per
//! iteration (median of `REPS` timed runs each, WGSL and SPIR-V taking turns at going first).
//!
//!     cargo run --release -p theta-postflop --features gpu-cubecl --example vulkan_ab [-- quick]
//!
//! Rivers, turns and flops: rainbow, two-tone, monotone, paired; 10, 25, 50 and 100bb behind a pot of 5.5bb (no ante: the
//! pot is dead money at the root). Chip EV, f32 with sums. One JSON line per spot, `REPS` (5), `ITERS` (60 for exactness),
//! `ONLY=turn` one street. 3-way: whether each compiler passes the double-float probe the 3-way solver needs.

#[cfg(target_os = "macos")]
fn main() {
    eprintln!("{}", theta_runtime::device::NO_WGPU_ON_MACOS);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    ab::run();
}

#[cfg(not(target_os = "macos"))]
mod ab {
    use cubecl::wgpu::{WgpuRuntime, WgslCompiler};
    use std::time::Instant;
    use theta_postflop::cards::parse_board;
    use theta_postflop::gpu_cubecl::{client, CubeclSolver, Runtime};
    use theta_postflop::range::Range;
    use theta_postflop::solver::BuildOptions;
    use theta_postflop::{Game, TreeConfig};

    const OOP: &str = "99-22,A9s-A2s,K9s-K5s,Q9s-Q8s,J9s-J8s,T9s-T8s,97s+,86s+,75s+,64s+,54s,A9o-A7o,KTo-K9o,QTo+,JTo";
    const IP: &str = "22+,A2s+,K7s+,Q9s+,J9s+,T8s+,97s+,87s,76s,65s,A8o+,KTo+,QTo+,JTo";
    const SPOTS: &[(&str, &str, &str)] = &[
        ("river", "rainbow", "Kh 7d 2c 5s 9h"),
        ("river", "two-tone", "Qh Jh 4c 8d 2h"),
        ("river", "monotone", "9s 6s 3s Kd 2h"),
        ("river", "paired", "8c 8d 3h Js Ac"),
        ("turn", "rainbow", "Kh 7d 2c 5s"),
        ("turn", "two-tone", "Qh Jh 4c 8d"),
        ("turn", "monotone", "9s 6s 3s Kd"),
        ("turn", "paired", "8c 8d 3h Js"),
        ("flop", "rainbow", "Kh 7d 2c"),
        ("flop", "two-tone", "Qh Jh 4c"),
        ("flop", "monotone", "9s 6s 3s"),
        ("flop", "paired", "8c 8d 3h"),
    ];

    fn game(board: &str, stack: f64) -> Game {
        let flop = board.len() == 8;
        let mut cfg = TreeConfig {
            board: parse_board(board).unwrap(),
            pot: 5.5,
            eff_stack: stack,
            cap: if flop { 1 } else { 2 },
            ..Default::default()
        };
        for p in 0..2 {
            for st in 0..3 {
                // Flops: one size a street, so that the tree fits a small card.
                cfg.sizes[p][st].bet = if flop { vec![66.0] } else { vec![33.0, 100.0] };
                cfg.sizes[p][st].raise = if flop { vec![] } else { vec![100.0] };
                cfg.sizes[p][st].allin = !flop || stack < 30.0;
            }
        }
        let (oop, ip) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
        Game::with_options(
            cfg,
            [&oop, &ip],
            BuildOptions {
                compressed: false,
                isomorphic: true,
            },
        )
        .unwrap()
    }

    fn env(k: &str, d: u32) -> u32 {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    }

    fn median(v: &mut [f64]) -> f64 {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    }

    /// Exploitability (% of the pot) and both EVs after `n` iterations on `R`.
    fn solve<R: Runtime<Device: Default>>(
        make: &dyn Fn() -> Game,
        n: u32,
    ) -> Result<(f64, [f64; 2], &'static str), String> {
        let mut g = make();
        let mut s = CubeclSolver::new(client::<R>(), &mut g)?;
        let sums = if s.split_sums() { "split" } else { "f32" };
        s.iterate(n)?;
        s.finish(&mut g)?;
        Ok((
            100.0 * g.exploitability_fast().0 / g.cfg.pot,
            g.ev_fast(),
            sums,
        ))
    }

    type Wgsl = WgpuRuntime<WgslCompiler>;
    type Spirv = WgpuRuntime;

    pub fn run() {
        let quick = std::env::args().nth(1).as_deref() == Some("quick");
        let (reps, iters) = (
            env("REPS", if quick { 1 } else { 5 }) as usize,
            env("ITERS", if quick { 10 } else { 60 }),
        );
        let only = std::env::var("ONLY").ok();
        let (w, s) = (client::<Wgsl>(), client::<Spirv>());
        // CubeCL names a client by what its automatic choice would be, so the WGSL client says "wgpu<spirv>" too; its type
        // fixes the compiler (WgslCompiler), and no kernel cache is shared (cargo feature `persistence`, off).
        assert_eq!(s.name(), "wgpu<spirv>", "no SPIR-V on this driver");
        println!(
            "{{\"device\":{:?},\"cpu_threads\":{}}}",
            s.properties().identity.name,
            rayon::current_num_threads()
        );
        for (name, c) in [("wgsl", &w), ("spirv", &s)] {
            let refused = theta_postflop::gpu_df_cube::df_refusal(c)
                .map_or("null".into(), |why| format!("{why:?}"));
            println!("{{\"three_way_probe\":\"{name}\",\"refused\":{refused}}}");
        }
        for &(street, texture, board) in SPOTS {
            if only.as_deref().is_some_and(|o| o != street) {
                continue;
            }
            for stack in [10.0, 25.0, 50.0, 100.0] {
                let make = || game(board, stack);
                if let Err(e) = one(street, texture, board, stack, &make, reps, iters) {
                    println!("{{\"street\":\"{street}\",\"texture\":\"{texture}\",\"stack\":{stack},\"error\":{e:?}}}");
                }
            }
        }
    }

    fn one(
        street: &str,
        texture: &str,
        board: &str,
        stack: f64,
        make: &dyn Fn() -> Game,
        reps: usize,
        iters: u32,
    ) -> Result<(), String> {
        let mut cpu = make();
        for _ in 0..iters {
            cpu.iterate();
        }
        let ec = 100.0 * cpu.exploitability_fast().0 / cpu.cfg.pot;
        let vc = cpu.ev_fast();
        drop(cpu);
        let (ew, vw, _) = solve::<Wgsl>(make, iters)?;
        let (es, vs, sums) = solve::<Spirv>(make, iters)?;
        let ev = |v: [f64; 2]| 100.0 * (v[0] - vc[0]).abs().max((v[1] - vc[1]).abs()) / 5.5;
        // Timing: both solvers alive on their own games, chunks sized to about 0.15 s, first turn alternating.
        let (mut gw, mut gs) = (make(), make());
        let mut a = CubeclSolver::new(client::<Wgsl>(), &mut gw)?;
        let mut b = CubeclSolver::new(client::<Spirv>(), &mut gs)?;
        let time = |s: &mut CubeclSolver, n: u32| -> Result<f64, String> {
            let t = Instant::now();
            s.iterate(n)?;
            Ok(1e3 * t.elapsed().as_secs_f64() / n as f64)
        };
        time(&mut a, 2)?;
        time(&mut b, 2)?;
        let n = |ms: f64| ((150.0 / ms) as u32).clamp(2, 2000);
        let (na, nb) = (n(time(&mut a, 4)?), n(time(&mut b, 4)?));
        let (mut ta, mut tb) = (vec![], vec![]);
        for r in 0..reps {
            if r % 2 == 0 {
                ta.push(time(&mut a, na)?);
                tb.push(time(&mut b, nb)?);
            } else {
                tb.push(time(&mut b, nb)?);
                ta.push(time(&mut a, na)?);
            }
        }
        let (ma, mb) = (median(&mut ta), median(&mut tb));
        println!(
            "{{\"street\":\"{street}\",\"texture\":\"{texture}\",\"board\":\"{board}\",\"stack\":{stack},\"iters\":{iters},\"expl_pct\":{{\"cpu\":{ec:.5},\"wgsl\":{ew:.5},\"spirv\":{es:.5}}},\"ev_gap_pct\":{{\"wgsl\":{:.5},\"spirv\":{:.5}}},\"sums\":\"{sums}\",\"ms\":{{\"wgsl\":{ma:.4},\"spirv\":{mb:.4}}},\"spirv_over_wgsl\":{:.3},\"range_ms\":{{\"wgsl\":[{:.4},{:.4}],\"spirv\":[{:.4},{:.4}]}}}}",
            ev(vw), ev(vs), mb / ma, ta[0], ta[reps - 1], tb[0], tb[reps - 1]
        );
        Ok(())
    }
}
