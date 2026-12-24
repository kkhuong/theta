//! 2-way postflop with bunching under tournament payoffs. The bunching weights do not keep a deal's weight from street to
//! street (each board has weights of its own), so a constant in the payoffs does not cancel: a player's whole equity moves
//! the comparison between ending the hand now and seeing another card. The right payoffs are counted from losing the pot, as
//! chip EV counts chips from the stack behind.
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::KernelOptions;
use theta_postflop::payoff::{icm_equity, TerminalKind};
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Game};
use theta_postflop::tree::{build_compact_with, build_without_sums, CompactLevers, TreeConfig};

const OOP: &str = "AA,AK,AQ,KQ,QJ,JT,99,T9s,65s,A5s,77";
const IP: &str = "KQ,QJ,JT,T9,77,AJ,AK,88,66,QT,A8s,54s,KJ";
/// Folding ranges, repeated for more players: early, middle and late position.
const FOLDS: [&str; 3] = [
    "22-66,A2s-A9s,K2s-K9s,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o-ATo,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    "22-44,A2s-A7s,K2s-K8s,Q2s-Q9s,J2s-J8s,T2s-T8s,92s-97s,A2o-A9o,K2o-KTo,Q2o-QTo,J2o-JTo,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    "22,A2s-A4s,K2s-K5s,Q2s-Q7s,J2s-J7s,T2s-T6s,92s-96s,A2o-A7o,K2o-K9o,Q2o-Q9o,J2o-J9o,T2o-T9o,92o+,82o+,72o+,62o+,52o+,42o+,32o",
];

/// `bits`: 32, 16, 8 (compact storage) or 0 (low memory: 32 without the strategy sums).
fn tree(board: &str, stack: f64, bits: u32) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 10.0,
        eff_stack: stack,
        cap: 2,
        ..Default::default()
    };
    let flop = cfg.board.len() == 3;
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if flop { vec![75.0] } else { vec![33.0, 100.0] };
            cfg.sizes[p][st].raise = if flop { vec![] } else { vec![100.0] };
            cfg.sizes[p][st].allin = !flop;
        }
    }
    let (o, i) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
    let build = || {
        Game::with_options(
            cfg,
            [&o, &i],
            BuildOptions {
                compressed: bits == 16,
                isomorphic: true,
            },
        )
        .unwrap()
    };
    match bits {
        8 => build_compact_with(CompactLevers::ON, build),
        0 => build_without_sums(build),
        _ => build(),
    }
}

/// Pay `g` the model's equities less `less`: OOP `stack` behind, IP `cover` times as much; no ante, the pot is 10.
fn pay(g: &mut Game, model: &str, cover: f64, less: [f64; 2]) {
    let stack = g.cfg.eff_stack;
    let start = if cover >= 1.0 {
        [stack, cover * stack]
    } else {
        [stack / cover, stack]
    };
    let pays: &[f64] = if model == "satellite" {
        &[100.0; 4]
    } else {
        &[40.0, 25.0, 15.0, 10.0, 6.0, 4.0]
    };
    let bounty = if model == "bounty" {
        [12.0, 4.0]
    } else {
        [0.0; 2]
    };
    g.set_terminal_values(start, |t| {
        [0, 1].map(|p| {
            [0, 1, 2].map(|o| {
                let mut s = t.stacks[o].to_vec();
                s.extend([20.0, 45.0, 110.0, 35.0]);
                let beaten = t.kind == TerminalKind::Showdown && t.stacks[o][1 - p] <= 0.0;
                icm_equity(&s, pays)[p] + if beaten { bounty[1 - p] } else { 0.0 } - less[p]
            })
        })
    })
    .unwrap();
}

/// (each player's equity when they lose the pot checked down, the most the pot is worth to a player).
fn losing(board: &str, stack: f64, model: &str, cover: f64) -> ([f64; 2], f64) {
    let mut g = tree(board, stack, 32);
    pay(&mut g, model, cover, [0.0; 2]);
    let t = g.payoff.clone().unwrap();
    let v = [0, 1].map(|p| t.showdown(p, 10.0, [0.0; 2]));
    (
        [v[0][1], v[1][1]],
        (v[0][0] - v[0][1]).max(v[1][0] - v[1][1]),
    )
}

fn gain(g: &Game) -> f64 {
    let x = g.exploitability_per_player();
    x[0].max(x[1])
}

fn folds(n: usize) -> Vec<Range> {
    (0..n)
        .map(|i| Range::parse(FOLDS[i % 3]).unwrap())
        .collect()
}

/// A prize everyone has already won is no reason to play differently: the same payoffs with 100 $ more for both give the
/// same gains, the same strategies and EVs 100 $ higher, for every bunching method, storage and street, whether the
/// payoffs or the weights are set first. (Before 2026-12-24 separable weights moved the EVs by up to
/// more than the pot is worth at the equities of an ordinary spot, exact ones by up to 0.8 % of it.)
#[test]
fn a_constant_in_the_payoffs_changes_nothing() {
    let spots = [
        (
            "Ks8s4d7d",
            50.0,
            1.2,
            "ICM",
            BunchingMethod::Separable,
            5,
            32,
            false,
            40,
        ),
        (
            "Qh9c5d2s",
            100.0,
            0.5,
            "satellite",
            BunchingMethod::Exact,
            5,
            32,
            false,
            40,
        ),
        (
            "8s6s5s2s",
            12.0,
            3.0,
            "bounty",
            BunchingMethod::Separable,
            3,
            32,
            false,
            40,
        ),
        (
            "KsKh4d7c",
            25.0,
            1.2,
            "ICM",
            BunchingMethod::Separable,
            5,
            16,
            false,
            40,
        ),
        (
            "9s6s5d2d",
            12.0,
            1.2,
            "satellite",
            BunchingMethod::Separable,
            4,
            32,
            true,
            40,
        ),
        (
            "As9s4s",
            50.0,
            1.2,
            "ICM",
            BunchingMethod::Separable,
            5,
            32,
            false,
            8,
        ),
        (
            "Js8s4s7d",
            100.0,
            0.4,
            "ICM",
            BunchingMethod::Separable,
            5,
            8,
            true,
            40,
        ),
        (
            "AsTs6d3d",
            25.0,
            1.2,
            "bounty",
            BunchingMethod::Exact,
            5,
            0,
            true,
            40,
        ),
        (
            "QsQh3d",
            12.0,
            3.0,
            "ICM",
            BunchingMethod::Separable,
            5,
            8,
            true,
            8,
        ),
        (
            "Ks8s4d7d2c",
            50.0,
            1.2,
            "ICM",
            BunchingMethod::Exact,
            5,
            32,
            false,
            100,
        ),
    ];
    for (board, stack, cover, model, method, folded, bits, last, iters) in spots {
        let b = Bunching::new(&folds(folded), &parse_board(board).unwrap(), method).unwrap();
        let (_, worth) = losing(board, stack, model, cover);
        let solve = |more: f64, weights_first: bool| {
            let mut g = tree(board, stack, bits);
            if weights_first {
                g.set_bunching(&b).unwrap();
            }
            pay(&mut g, model, cover, [-more; 2]);
            if !weights_first {
                g.set_bunching(&b).unwrap();
            }
            if last {
                g.set_kernel_options(KernelOptions {
                    last_iterate: true,
                    ..Default::default()
                });
            }
            (0..iters).for_each(|_| g.iterate());
            g
        };
        let a = solve(0.0, false);
        for (more, first) in [(0.0, true), (100.0, false), (100.0, true)] {
            let c = solve(more, first);
            let what = format!("{board} {model} {method:?}, {more} $ more, weights first {first}");
            let near = |x: f64, y: f64, of: &str| {
                assert!(
                    (x - y).abs() < 2e-5 * worth.max(1.0) || x.is_nan() && y.is_nan(),
                    "{what}, {of}: {x} against {y}"
                )
            };
            let (ga, gc) = (a.exploitability_per_player(), c.exploitability_per_player());
            let ((_, bc), evs) = c.exploitability_fast_evs();
            for p in 0..2 {
                near(gc[p], ga[p], "gain");
                near(c.ev_fast()[p], a.ev_fast()[p] + more, "EV");
                near(bc[p], c.ev_fast()[p] + gc[p], "best response");
                let (ha, hc) = (a.hand_evs_fast(p), c.hand_evs_fast(p));
                for (h, (x, y)) in hc.iter().zip(&ha).enumerate() {
                    near(*x, y + more, "a hand's EV");
                    assert_eq!(*x, evs.as_ref().unwrap()[p][h], "{what}");
                }
                // At the root the node reader is the root's; below it, shifted alike.
                let (na, nc) = (
                    a.node_hand_evs("r:0:c", p).unwrap().0,
                    c.node_hand_evs("r:0:c", p).unwrap().0,
                );
                for (x, y) in nc.iter().zip(&na) {
                    near(*x, y + more, "a node's hand EV");
                }
                for (x, y) in c
                    .node_hand_evs("r:0", p)
                    .unwrap()
                    .0
                    .iter()
                    .zip(&hc)
                    .filter(|(x, _)| !x.is_nan())
                {
                    near(*x, *y, "the root as a node");
                }
            }
        }
    }
}

/// Measuring run, chip EV: what the two EVs add up to, % of the pot (100 when a deal keeps its weight on every street).
#[test]
#[ignore = "a measuring run"]
fn chip_ev_sums() {
    for (board, stack) in [
        ("Ks8s4d7d", 50.0),
        ("AsTs6d3d", 100.0),
        ("8s6s5s2s", 12.0),
        ("Ks8s4s7s", 100.0),
        ("Qh9c5d2s", 25.0),
        ("9s7s5d", 12.0),
        ("As9s4s", 100.0),
        ("8s8h8d", 25.0),
    ] {
        for method in [BunchingMethod::Separable, BunchingMethod::Exact] {
            let mut g = tree(board, stack, 32);
            g.set_bunching(
                &Bunching::new(&folds(6), &parse_board(board).unwrap(), method).unwrap(),
            )
            .unwrap();
            (0..if board.len() == 6 { 40 } else { 100 }).for_each(|_| g.iterate());
            let e = g.ev_fast();
            println!(
                "| {board} | {stack} | {method:?} | {:.3} |",
                100.0 * (e[0] + e[1]) / 10.0
            );
        }
    }
}

/// Measuring run: BOARD, STACK, COVER (IP's stack over OOP's), MODEL, METHOD=separable|exact|none, FOLDED, BITS, LAST=1, AT.
/// Whole equities: the gain reported, the true one (net payoffs, full tree), the EVs' error; then the same solved net.
#[test]
#[ignore = "a measuring run"]
fn measure() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let num = |k: &str, d: &str| env(k, d).parse::<f64>().unwrap();
    let (board, model, method) = (
        env("BOARD", "Ks8s4d7d"),
        env("MODEL", "ICM"),
        env("METHOD", "separable"),
    );
    let (stack, cover, folded, bits) = (
        num("STACK", "50"),
        num("COVER", "1.2"),
        num("FOLDED", "6") as usize,
        num("BITS", "32") as u32,
    );
    let m = match &method[..] {
        "separable" => BunchingMethod::Separable,
        "exact" | "none" => BunchingMethod::Exact,
        x => panic!("method {x}"),
    };
    let b = (method != "none")
        .then(|| Bunching::new(&folds(folded), &parse_board(&board).unwrap(), m).unwrap());
    let (zero, worth) = losing(&board, stack, &model, cover);
    let mut row = format!(
        "| {board} | {stack} x{cover} | {model} | {method} {folded} | {bits}{} |",
        if env("LAST", "0") == "1" { " last" } else { "" }
    );
    let mut evs = vec![];
    for less in [[0.0; 2], zero] {
        let mut g = tree(&board, stack, bits);
        pay(&mut g, &model, cover, less);
        if let Some(b) = &b {
            g.set_bunching(b).unwrap();
        }
        if env("LAST", "0") == "1" {
            g.set_kernel_options(KernelOptions {
                last_iterate: true,
                ..Default::default()
            });
        }
        for _ in 0..num("AT", "300") as u32 {
            g.iterate();
        }
        let (said, ev) = (gain(&g), g.ev_fast());
        g.expand_isomorphic();
        pay(&mut g, &model, cover, zero);
        let (truly, ev2) = (gain(&g), g.ev_fast());
        let pct = |x: f64| 100.0 * x / worth;
        let off = (0..2)
            .map(|p| (ev[p] + less[p] - ev2[p] - zero[p]).abs())
            .fold(0.0, f64::max);
        row += &format!(" {:.4} | {:.4} | {:.4} |", pct(said), pct(truly), pct(off));
        evs.push(ev2);
    }
    let moved = (0..2)
        .map(|p| (evs[0][p] - evs[1][p]).abs())
        .fold(0.0, f64::max);
    println!(
        "{row} {:.4} | {:.1} |",
        100.0 * moved / worth,
        zero[0].max(zero[1]) / worth
    );
}

/// The GPU's 2-way kernels read the same table: a CubeCL solve under ICM with exact bunching (the one method the GPU takes)
/// agrees with the CPU's, and the constant changes nothing there either. Skipped without a device.
#[cfg(feature = "gpu-cubecl")]
#[test]
fn the_gpu_counts_from_losing_too() {
    use theta_postflop::gpu_cubecl::{device, CubeclSolver};
    let Ok((client, _)) = device() else {
        eprintln!("no device: skipped");
        return;
    };
    for (board, stack, cover) in [("Ks8s4s7s", 100.0, 0.5), ("Qh9c5d2s", 25.0, 1.2)] {
        let b = Bunching::new(
            &folds(5),
            &parse_board(board).unwrap(),
            BunchingMethod::Exact,
        )
        .unwrap();
        let (_, worth) = losing(board, stack, "ICM", cover);
        let solve = |more: f64, gpu: bool| {
            let mut g = tree(board, stack, 32);
            pay(&mut g, "ICM", cover, [-more; 2]);
            g.set_bunching(&b).unwrap();
            if gpu {
                let mut s = CubeclSolver::new(client.clone(), &mut g).unwrap();
                s.iterate(40).unwrap();
                s.write_back(&mut g).unwrap();
            } else {
                (0..40).for_each(|_| g.iterate());
            }
            (g.ev_fast(), g.exploitability_per_player())
        };
        let (cpu, plain, more) = (solve(0.0, false), solve(0.0, true), solve(100.0, true));
        for p in 0..2 {
            let off = |x: &([f64; 2], [f64; 2]), y: &([f64; 2], [f64; 2]), less: f64| {
                (
                    100.0 * (x.0[p] - less - y.0[p]).abs() / worth,
                    100.0 * (x.1[p] - y.1[p]).abs() / worth,
                )
            };
            let (c, g) = (off(&plain, &cpu, 0.0), off(&more, &plain, 100.0));
            eprintln!("{board}, player {p}: EV {:.4} % of the pot's worth from the CPU's, gain {:.4}; with 100 $ more {:.4}, {:.4} from without", c.0, c.1, g.0, g.1);
            assert!(g.0 < 1e-3 && g.1 < 1e-3, "{board}, player {p}: 100 $ more moves the GPU's EV by {:.4} %, its gain by {:.4} %", g.0, g.1);
            // At 40 iterations the gains are 4 to 6 % (100 deep, monotone) and 0.8 %: f32 rounding moves them by this much; at 200
            // iterations the two are within 0.02 and 0.03 %.
            assert!(
                c.0 < 0.3 && c.1 < 0.5,
                "{board}, player {p}: EV {:.4} %, gain {:.4} % from the CPU's",
                c.0,
                c.1
            );
        }
    }
}
