//! 2-way postflop with bunching under tournament payoffs. The bunching weights do not keep a deal's weight from street to
//! street (each board has weights of its own), so a constant in the payoffs does not cancel: a player's whole equity moves
//! the comparison between ending the hand now and seeing another card. The right payoffs are counted from losing the pot, as
//! chip EV counts chips from the stack behind.
use rayon::prelude::*;
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::KernelOptions;
use theta_postflop::payoff::{icm_equity, TerminalKind};
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Game, Rule};
use theta_postflop::tree::{
    build_compact_with, build_without_sums, live_pairs, CompactLevers, Node, TreeConfig,
};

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
            let now = c.gains(Rule::Average, true);
            for p in 0..2 {
                near(gc[p], ga[p], "gain");
                near(c.ev_fast()[p], a.ev_fast()[p] + more, "EV");
                near(now.best[p], c.ev_fast()[p] + gc[p], "best response");
                let (ha, hc, checked) = (a.hand_evs_fast(p), c.hand_evs_fast(p), c.hand_evs_from(p, &now.root[p]));
                for (h, (x, y)) in hc.iter().zip(&ha).enumerate() {
                    near(*x, y + more, "a hand's EV");
                    assert_eq!(*x, checked[h], "{what}");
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

/// A turn tree of about a third of `tree`'s hands: 1,000 iterations in seconds.
fn small(board: &str, stack: f64, bits: u32) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 10.0,
        eff_stack: stack,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        cfg.sizes[p][1].bet = vec![75.0];
        cfg.sizes[p][1].raise = vec![100.0];
        cfg.sizes[p][2].bet = vec![50.0, 150.0];
        cfg.sizes[p][2].allin = true;
    }
    let ranges =
        ["AA,AK,KQ,QJ,T9s,77", "KQ,QJ,T9s,AJs,88,66,A8s"].map(|r| Range::parse(r).unwrap());
    let opts = BuildOptions {
        compressed: bits == 16,
        isomorphic: true,
    };
    Game::with_options(cfg, [&ranges[0], &ranges[1]], opts).unwrap()
}

/// One solve on a suit-reduced tree, 6 players folded.
#[derive(Clone, Copy, Debug)]
struct Twins {
    board: &'static str,
    /// The tree of `small` (else `tree`).
    small: bool,
    /// OOP's stack (the pot is 10), IP's over it, and the payoffs (`pay`'s, or "chips").
    stack: f64,
    cover: f64,
    model: &'static str,
    /// `None`: no bunching.
    method: Option<BunchingMethod>,
    bits: u32,
    last: bool,
    /// IP's decision after a check locked, by rank: twins alike, so the tree stays reduced.
    lock: bool,
    /// Suit twins set a rounding error apart after 50 iterations (`nudge`).
    nudged: bool,
    iters: u32,
}

impl Twins {
    fn game(&self) -> Game {
        let mut g = if self.small {
            small(self.board, self.stack, self.bits)
        } else {
            tree(self.board, self.stack, self.bits)
        };
        if self.model != "chips" {
            pay(&mut g, self.model, self.cover, [0.0; 2]);
        }
        if let Some(m) = self.method {
            g.set_bunching(
                &Bunching::new(&folds(6), &parse_board(self.board).unwrap(), m).unwrap(),
            )
            .unwrap();
        }
        if self.last {
            g.set_kernel_options(KernelOptions {
                last_iterate: true,
                ..Default::default()
            });
        }
        if self.lock {
            let (p, row) = g.strategy_at("r:0:c").unwrap();
            let hands = &g.t.hands[p];
            let row: Vec<f32> = (0..row.len())
                .map(|k| {
                    let (rank, action) = (hands[k % hands.len()].0 >> 2, k / hands.len());
                    (1 + (rank as usize + action) % 4) as f32
                })
                .collect();
            g.lock_strategy("r:0:c", &row, None).unwrap();
        }
        assert!(g.is_isomorphic(), "{}: the full tree", self.board);
        g
    }

    /// The pot's worth, in the payoffs' units.
    fn worth(&self) -> f64 {
        if self.model == "chips" {
            10.0
        } else {
            losing(self.board, self.stack, self.model, self.cover).1
        }
    }

    /// Solves with `step`: the gain reported and the gain on the full tree (% of the pot's worth), and `apart`.
    fn run(&self, step: fn(&mut Game)) -> (f64, f64, f64) {
        let mut g = self.game();
        for i in 0..self.iters {
            step(&mut g);
            if i == 50 && self.nudged {
                nudge(&mut g);
            }
        }
        assert!(g.is_isomorphic(), "{}: solved on the full tree", self.board);
        let (said, apart) = (gain(&g), apart(&g));
        g.expand_isomorphic();
        let pct = 100.0 / self.worth();
        (said * pct, gain(&g) * pct, apart)
    }

    fn check(&self, step: fn(&mut Game)) {
        let (said, truly, apart) = self.run(step);
        eprintln!("{self:?}: {said:.6} reported, {truly:.6} true, twins {apart:.1e} apart");
        assert!(
            (said - truly).abs() < 2e-4,
            "{self:?}: {said:.5} % reported, {truly:.5} % on the full tree"
        );
        assert_eq!(apart, 0.0, "{self:?}: suit twins apart");
    }
}

/// How far apart suit twins' rows are (regrets and strategy sums; 0: equal to the bit, 1: a row's largest number), over the flop
/// and turn decisions whose cards keep the swap.
fn apart(g: &Game) -> f64 {
    fn go(g: &Game, n: &Node, worst: &mut f64) {
        match n {
            Node::Action(a) if a.board.len() < 5 => {
                let live = live_pairs(&a.board[g.t.root_cards..], &g.t.sym);
                for row in [&a.regrets, &a.strat_sum] {
                    let top = row.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                    for (k, _) in live.iter().enumerate().filter(|(_, &on)| on && top > 0.0) {
                        let twin = g.t.suit_perm[a.player][k].as_ref().unwrap();
                        for r in row.chunks_exact(twin.len()) {
                            for (x, &q) in r.iter().zip(twin) {
                                *worst = worst.max(((x - r[q as usize]) / top).abs() as f64);
                            }
                        }
                    }
                }
                a.children.iter().for_each(|c| go(g, c, worst));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| go(g, c, worst)),
            _ => {}
        }
    }
    let mut worst = 0.0;
    go(g, &g.root, &mut worst);
    worst
}

/// One of each pair of suit twins gets regrets a rounding error higher, on every flop and turn decision that keeps the swap: what
/// the separable sweep does now and then, at iterations that differ from machine to machine.
fn nudge(g: &mut Game) {
    fn go(t: &theta_postflop::solver::Tables, n: &mut Node) {
        match n {
            Node::Action(a) if a.board.len() < 5 => {
                let live = live_pairs(&a.board[t.root_cards..], &t.sym);
                if let Some(k) = live.iter().position(|&on| on) {
                    let twin = t.suit_perm[a.player][k].as_ref().unwrap();
                    for r in a.regrets.chunks_exact_mut(twin.len()) {
                        for h in (0..r.len()).filter(|&h| h < twin[h] as usize) {
                            r[h] *= 1.0 + 2.0 * f32::EPSILON;
                        }
                    }
                }
                a.children.iter_mut().for_each(|c| go(t, c));
            }
            Node::Chance(c) => c.children_mut().iter_mut().for_each(|c| go(t, c)),
            _ => {}
        }
    }
    go(&g.t, &mut g.root);
}

/// A solve on a suit-reduced tree reports the gain its answer has on the full tree, with every kind of bunching weights and
/// without. The sweeps give suit twins values a rounding error apart now and then (separable weights often, the others rarely),
/// and the solve amplifies it: before 2026-12-24 nothing tied f32 twins, and the first spot reported 0.008 % of the pot's worth
/// where it gave up 0.13 %.
#[test]
fn suit_twins_stay_tied() {
    let ordinary = Twins {
        board: "8s6s5s2s",
        small: true,
        stack: 12.0,
        cover: 3.0,
        model: "ICM",
        method: Some(BunchingMethod::Separable),
        bits: 32,
        last: false,
        lock: false,
        nudged: false,
        iters: 1000,
    };
    let two_tone = Twins {
        board: "AsTs6d3d",
        nudged: true,
        ..ordinary
    };
    // Without the tie (reported / true): what the sweep's own rounding did on x86-64, then twins set apart by hand.
    let spots = [
        // 0.0083 / 0.1315
        ordinary,
        // 0.0191 / 0.4258
        Twins {
            last: true,
            ..ordinary
        },
        // 0.0121 / 0.0189
        Twins {
            stack: 60.0,
            model: "chips",
            ..ordinary
        },
        // 0.0078 / 0.2607
        two_tone,
        // Here only the rows are apart.
        Twins {
            board: "KsKh4d7c",
            stack: 25.0,
            cover: 0.5,
            model: "satellite",
            ..two_tone
        },
        Twins {
            stack: 40.0,
            cover: 1.2,
            model: "chips",
            lock: true,
            ..two_tone
        },
        // Without bunching, untied: 0.70 / 5.12.
        Twins {
            method: None,
            nudged: true,
            ..ordinary
        },
        // The last iterate (low_memory).
        Twins {
            method: None,
            last: true,
            stack: 60.0,
            model: "chips",
            ..two_tone
        },
        // 0.006 / 0.045
        Twins {
            method: Some(BunchingMethod::Marginal),
            nudged: true,
            ..ordinary
        },
        // 0.010 / 0.078
        Twins {
            method: Some(BunchingMethod::Exact),
            nudged: true,
            ..ordinary
        },
    ];
    spots.into_par_iter().for_each(|t| t.check(Game::iterate));
    let simultaneous = Twins {
        iters: 100,
        ..two_tone
    };
    simultaneous.check(|g| g.iterate_simultaneous().unwrap());
}

/// Measuring run: BOARD, SMALL=1, STACK, COVER, MODEL (or chips), METHOD=separable|exact|marginal|none, BITS, LAST=1, LOCK=1,
/// NUDGED=1, SIM=1 (`iterate_simultaneous`), AT.
#[test]
#[ignore = "a measuring run"]
fn measure_twins() {
    let env = |k: &str, d: &str| -> &'static str { std::env::var(k).unwrap_or(d.into()).leak() };
    let t = Twins {
        board: env("BOARD", "Ks8s4s7s"),
        small: env("SMALL", "0") == "1",
        stack: env("STACK", "50").parse().unwrap(),
        cover: env("COVER", "1.2").parse().unwrap(),
        model: env("MODEL", "ICM"),
        method: (env("METHOD", "separable") != "none")
            .then(|| BunchingMethod::parse(env("METHOD", "separable")).unwrap()),
        bits: env("BITS", "32").parse().unwrap(),
        last: env("LAST", "0") == "1",
        lock: env("LOCK", "0") == "1",
        nudged: env("NUDGED", "0") == "1",
        iters: env("AT", "1000").parse().unwrap(),
    };
    let step: fn(&mut Game) = if env("SIM", "0") == "1" {
        |g| g.iterate_simultaneous().unwrap()
    } else {
        Game::iterate
    };
    let start = std::time::Instant::now();
    let (said, truly, apart) = t.run(step);
    println!(
        "| {}{} {} x{} | {} | {} | {}{}{}{}{} | {} | {said:.4} | {truly:.4} | {apart:.1e} | {:.1} s |",
        t.board,
        if t.small { " small" } else { "" },
        t.stack,
        t.cover,
        t.model,
        env("METHOD", "separable"),
        t.bits,
        if t.last { " last" } else { "" },
        if t.lock { " lock" } else { "" },
        if t.nudged { " nudged" } else { "" },
        if env("SIM", "0") == "1" { " simultaneous" } else { "" },
        t.iters,
        start.elapsed().as_secs_f64()
    );
}
