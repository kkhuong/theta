//! Audit 2026-12-22 (gpu-metal): every Metal kernel against the CPU kernel row by row after one iteration from the
//! same state (fresh, and warm: after CPU iterations, parked as the solve loop leaves it), on the shapes the other GPU
//! tests leave out: ranges of different sizes (n0 != n1), fractional weights, raked folds, ICM payoffs, reduced trees,
//! all-in runouts below a flop, low_memory, compact, 16-bit, locks and exact bunching. From the same regrets the
//! kernels form the same strategies and sum the same numbers in other orders, so every entry agrees to f32 noise
//! (relative to its row's largest); a wrong reach, value slot, discount, payoff or update shows here long before it
//! moves an exploitability. (After two or more iterations a regret at exactly 0 on one side and 1 ulp off on the
//! other tips a strategy: entry gaps of 0.1-0.2 of a row on a reduced turn, from ties, not bugs.) Then: chunked runs
//! against one run bit for bit, and the kernels' 32-bit index bound.

use theta_runtime::error::Error;
use crate::cards::parse_board;
use crate::kernel::{CfrVariant, KernelOptions};
use crate::range::Range;
use crate::tree::{Node, TreeConfig};
use crate::Game;

const LI: KernelOptions = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };

/// Every decision's rows in pre-order: the regrets (decoded when packed, the sums of a parked last-iterate row) and
/// the strategy sums when the game keeps them.
pub(crate) fn rows(g: &Game) -> Vec<(String, Vec<f32>)> {
    fn walk(n: &Node, d: usize, out: &mut Vec<(String, Vec<f32>)>) {
        match n {
            Node::Action(a) => {
                let r: Vec<f32> = match a.packed.as_deref() {
                    Some(pk) => {
                        let mut r = vec![0.0f32; pk.entries()];
                        pk.load_regrets(&mut r);
                        r
                    }
                    None if a.regrets.is_empty() => a.strat_sum.to_vec(),
                    None => a.regrets.to_vec(),
                };
                out.push((format!("depth {d} player {} regrets", a.player), r));
                if !a.regrets.is_empty() && !a.strat_sum.is_empty() {
                    out.push((format!("depth {d} player {} sums", a.player), a.strat_sum.to_vec()));
                }
                a.children.iter().for_each(|c| walk(c, d + 1, out));
            }
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| walk(x, d + 1, out))),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(&g.root, 0, &mut out);
    out
}

/// The largest gap of two games' rows, each entry relative to its row's largest (rows of the same shape), and where.
pub(crate) fn worst_gap(a: &Game, b: &Game) -> (f32, String) {
    let (x, y) = (rows(a), rows(b));
    assert_eq!(x.len(), y.len(), "the two trees have other decisions");
    // An entry's scale: its row's largest, at least 1e-3 of the game's largest (a row of tiny values is the difference
    // of large ones, whose f32 noise it carries).
    let big = x.iter().flat_map(|r| r.1.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
    let mut w = (0.0f32, String::new());
    for (k, ((name, p), (_, q))) in x.iter().zip(&y).enumerate() {
        assert_eq!(p.len(), q.len(), "row {k} ({name}): other lengths");
        let m = p.iter().chain(q.iter()).fold(0.0f32, |m, v| m.max(v.abs())).max(1e-3 * big).max(1e-6);
        for (i, (u, v)) in p.iter().zip(q).enumerate() {
            let d = if u.is_finite() && v.is_finite() { (u - v).abs() / m } else { f32::INFINITY };
            if d > w.0 {
                w = (d, format!("row {k} ({name}) entry {i}: {u} vs {v} (row max {m})"));
            }
        }
    }
    w
}

fn cfg(board: &str, stack: f64) -> TreeConfig {
    let flop = board.split_whitespace().count() == 3 || board.len() == 6;
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: stack, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    cfg
}

/// A spot of the audit: a name and how to build it (the same game every call).
pub(crate) type Spot = (&'static str, Box<dyn Fn() -> Game>);

const WIDE: &str = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82s+,72s+,62s+,52s+,42s+,32s";
const NARROW: &str = "AA,KK,QQ,AK,AQs,KQs,QJs,JTs,T9s,76s";
const FRACT: &str = "AA:0.25,KK:0.5,QQ,JJ:0.75,AK:0.4,AQ:0.6,KQ:0.33,QJs,JTs:0.9,T9s,98s:0.1,76s:0.55";

pub(crate) fn spots() -> Vec<Spot> {
    let game = |board: &'static str, stack: f64, oop: &'static str, ip: &'static str| {
        move || Game::new(cfg(board, stack), [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()]).unwrap()
    };
    let li = |f: Box<dyn Fn() -> Game>| -> Box<dyn Fn() -> Game> {
        Box::new(move || {
            let mut g = crate::tree::build_without_sums(&f);
            g.set_kernel_options(LI);
            g
        })
    };
    let mut v: Vec<Spot> = vec![
        ("river, narrow OOP vs wide IP", Box::new(game("Ks 7d 2c 5h 9s", 150.0, NARROW, WIDE))),
        ("river, wide OOP vs narrow IP", Box::new(game("Ks 7d 2c 5h 9s", 150.0, WIDE, NARROW))),
        ("river, fractional weights", Box::new(game("Ks 7d 2c 5h 9s", 150.0, FRACT, WIDE))),
        ("turn, narrow OOP vs wide IP, raked folds", Box::new(move || {
            let mut g = game("Ks 7d 2c 5h", 150.0, NARROW, WIDE)();
            g.rake_fraction = 0.05;
            g.rake_cap = 3.0;
            g.rake_folds = true;
            g
        })),
        ("turn, wide OOP vs fractional IP", Box::new(game("Qh Jd 4c 4s", 150.0, WIDE, FRACT))),
        ("flop with all-in runouts, narrow vs fractional", Box::new(game("Ks 7d 2c", 40.0, NARROW, FRACT))),
        ("turn, ICM", Box::new(move || {
            let mut g = game("Ks 7d 2c 5h", 150.0, FRACT, NARROW)();
            g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
            g
        })),
        ("reduced monotone flop with all-in runouts", Box::new(move || {
            Game::with_options(cfg("Ah 7h 2h", 40.0), [&Range::parse(NARROW).unwrap(), &Range::parse(FRACT).unwrap()], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
        })),
        ("reduced two-tone turn, wide vs narrow", Box::new(move || {
            Game::with_options(cfg("Kh 9h 5d 2d", 150.0), [&Range::parse(WIDE).unwrap(), &Range::parse(NARROW).unwrap()], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
        })),
        ("turn, exact bunching, narrow vs wide", Box::new(move || {
            let mut g = game("Ks 7d 2c 5h", 150.0, NARROW, WIDE)();
            let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
            let b = crate::bunching::Bunching::new(&folds, &parse_board("Ks 7d 2c 5h").unwrap(), crate::bunching::BunchingMethod::Exact).unwrap();
            g.set_bunching(&b).unwrap();
            g
        })),
    ];
    // Ranges under a threadgroup (6 and 12 combos), and 6 combos against a wide range.
    v.push(("river, tiny ranges", Box::new(game("Ks 7d 2c 5h 9s", 150.0, "AA", "QQ,JJ"))));
    v.push(("turn, 6 combos vs wide", Box::new(game("Ks 7d 2c 5h", 150.0, "AA", WIDE))));
    // A bounty: the player who busts the other gets 40 on top of the chips (not zero-sum), stacks unequal.
    v.push(("turn, bounty payoffs, unequal stacks", Box::new(move || {
        let mut g = game("Ks 7d 2c 5h", 150.0, NARROW, FRACT)();
        g.set_utility([150.0, 260.0], |p, fin| fin[p] + if fin[1 - p] <= 0.0 { 40.0 } else { 0.0 }).unwrap();
        g
    })));
    v.push(("low_memory river, narrow OOP vs wide IP", li(Box::new(game("Ks 7d 2c 5h 9s", 150.0, NARROW, WIDE)))));
    v.push(("low_memory turn, wide OOP vs fractional IP", li(Box::new(game("Qh Jd 4c 4s", 150.0, WIDE, FRACT)))));
    v.push(("low_memory flop with runouts", li(Box::new(game("Ks 7d 2c", 40.0, NARROW, FRACT)))));
    v.push(("river, masked lock at the root and a lock after a check", Box::new(move || {
        let mut g = game("Ks 7d 2c 5h 9s", 150.0, WIDE, NARROW)();
        let (n, st) = lock_rows(&g, "r:0", 1);
        let mask: Vec<bool> = (0..n).map(|h| h % 2 == 0).collect();
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        let (_, st) = lock_rows(&g, "r:0:c", 2);
        g.lock_strategy("r:0:c", &st, None).unwrap();
        g
    })));
    v.push(("turn, frozen hands, a locked node and a lock", Box::new(move || {
        let mut g = game("Ks 7d 2c 5h", 150.0, NARROW, FRACT)();
        let n = g.t.hands[0].len();
        let Ok(Node::Action(a)) = crate::tree::find_mut(&mut g.root, "r:0") else { panic!() };
        a.set_frozen(Some((0..n).map(|h| h % 4 == 1).collect()));
        let Ok(Node::Action(a)) = crate::tree::find_mut(&mut g.root, "r:0:c") else { panic!() };
        a.locked = true;
        let (_, st) = lock_rows(&g, "r:0:b50", 4);
        g.lock_strategy("r:0:b50", &st, None).unwrap();
        g
    })));
    v.push(("low_memory turn, masked lock", Box::new(move || {
        let mut g = crate::tree::build_without_sums(game("Ks 7d 2c 5h", 150.0, FRACT, WIDE));
        g.set_kernel_options(LI);
        let (n, st) = lock_rows(&g, "r:0", 6);
        let mask: Vec<bool> = (0..n).map(|h| h % 2 == 1).collect();
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        g
    })));
    v
}

/// A locked row per hand that differs from hand to hand.
fn lock_rows(g: &Game, path: &str, seed: u32) -> (usize, Vec<f32>) {
    let Ok(Node::Action(a)) = crate::tree::find(&g.root, path) else { panic!("{path} is not a decision") };
    let (na, n) = (a.actions.len(), g.t.hands[a.player].len());
    let mut st = vec![0f32; na * n];
    for h in 0..n {
        for i in 0..na {
            st[i * n + h] = 1.0 + ((h as u32 * 7 + i as u32 * 13 + seed) % 5) as f32;
        }
    }
    (n, st)
}

/// The storages beside f32 / low_memory: compact (8-bit river rows; a code that rounds the other way is a large step, so
/// only a gross error shows) and 16-bit (one step is 1/32767 of the row).
fn storage_spots() -> Vec<(&'static str, f32, Box<dyn Fn() -> Game>)> {
    let base = || Game::new(cfg("Ks 7d 2c 5h", 150.0), [&Range::parse(NARROW).unwrap(), &Range::parse(WIDE).unwrap()]).unwrap();
    vec![
        ("compact turn", 0.07, Box::new(move || {
            let mut g = crate::tree::build_compact(base);
            g.set_kernel_options(LI);
            g
        })),
        ("16-bit turn", 1e-4, Box::new(move || crate::tree::build_16bit(base))),
    ]
}

/// A Metal kernel run: name, then `iters` iterations of the game on it and the rows written back.
type Run = (&'static str, fn(&mut Game, u32) -> Result<(), Error>);

fn kernels() -> Vec<Run> {
    vec![
        ("breadth-first", |g, n| {
            let mut s = crate::gpu::GpuSolver::new(g)?;
            crate::gpu_commands::in_commands(n, |n| s.iterate(n))?;
            s.finish(g)
        }),
        ("subtree", |g, n| {
            let mut s = crate::gpu_subtree::SubtreeSolver::new(g)?;
            crate::gpu_commands::in_commands(n, |n| s.iterate(n))?;
            s.finish(g);
            Ok(())
        }),
        ("split 0.5", |g, n| {
            let mut s = crate::gpu_split::SplitRun::new(g, Some(0.5), 2)?;
            s.iterate(g, n)?;
            s.finish(g)
        }),
    ]
}

/// One iteration on each Metal kernel from the same state as one CPU iteration: the state is the built game, or the
/// game after 5 CPU iterations (parked, as the solve loop leaves a last-iterate game between chunks), so the discounts
/// of a later iteration, the carried sums and a warm start are checked too. From the same regrets the kernels form the
/// same strategies (no tie can tip), so every entry agrees to f32 noise: 5e-5 of its row's largest.
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn every_metal_kernel_matches_the_cpu_row_by_row() {
    if !crate::gpu::GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let mut all: Vec<(&str, f32, Box<dyn Fn() -> Game>)> = spots().into_iter().map(|(n, f)| (n, 5e-5f32, f)).collect();
    all.extend(storage_spots());
    let mut bad = vec![];
    for (name, tol, make) in &all {
        for warm in [0u32, 5] {
            let state = || {
                let mut g = make();
                for _ in 0..warm {
                    g.iterate();
                }
                g.park_last_iterate();
                g
            };
            let mut cpu = state();
            cpu.iterate();
            cpu.unpark_last_iterate();
            for (k, run) in kernels() {
                let mut g = state();
                if let Err(e) = run(&mut g, 1) {
                    eprintln!("{name} on {k}: refused ({e})");
                    continue;
                }
                assert_eq!(g.iteration, cpu.iteration, "{name} on {k}");
                g.unpark_last_iterate();
                let reference = if g.is_isomorphic() != cpu.is_isomorphic() {
                    // The split expands a reduced tree: a full CPU solve from the same state.
                    let mut c = state();
                    c.unpark_last_iterate();
                    c.expand_isomorphic();
                    c.iterate();
                    c.unpark_last_iterate();
                    Some(c)
                } else {
                    None
                };
                let (w, at) = worst_gap(reference.as_ref().unwrap_or(&cpu), &g);
                eprintln!("{name}, warm {warm}, on {k}: worst {w:.2e} at {at}");
                if w > *tol {
                    bad.push(format!("{name}, warm {warm}, on {k}: {w:.2e} at {at}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "GPU rows away from the CPU's:\n{}", bad.join("\n"));
}

/// Every bit of a game's rows (regrets, sums, 8-bit / 16-bit words and scales).
fn bits(g: &Game) -> Vec<u32> {
    fn walk(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                if let Some(pk) = a.packed.as_deref() {
                    out.extend(pk.regrets.iter().map(|&w| w as u16 as u32));
                    out.push(pk.regret_scale.to_bits());
                }
                a.children.iter().for_each(|c| walk(c, out));
            }
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| walk(x, out))),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(&g.root, &mut out);
    out
}

/// A solve in chunks as the solve loop runs it (theta-study's `gpu_iterate`: iterate, the sums into the game, a
/// last-iterate game parked; `gpu_finish` at the end) gives the same bits as one chunk of the same iterations, on every
/// Metal kernel: nothing a chunk leaves behind (the reaches kept between passes, the reach stamps, parked rows, 8-bit
/// scales, the split's rows) changes the next. Also with the sync left out after some chunks (the check plan,
/// `theta_postflop::check_timing`: a chunk that is not a check leaves the rows on the GPU) on the GPU-only kernels.
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn chunks_give_the_same_bits_as_one_run() {
    if !crate::gpu::GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let base = |board: &'static str| move || Game::new(cfg(board, 150.0), [&Range::parse(NARROW).unwrap(), &Range::parse(WIDE).unwrap()]).unwrap();
    let makes: Vec<(&str, Box<dyn Fn() -> Game>)> = vec![
        ("turn f32", Box::new(base("Ks 7d 2c 5h"))),
        ("turn low_memory", Box::new(move || {
            let mut g = crate::tree::build_without_sums(base("Ks 7d 2c 5h"));
            g.set_kernel_options(LI);
            g
        })),
        ("turn compact", Box::new(move || {
            let mut g = crate::tree::build_compact(base("Ks 7d 2c 5h"));
            g.set_kernel_options(LI);
            g
        })),
        ("reduced turn", Box::new(move || {
            Game::with_options(cfg("Kh 9h 5d 2d", 150.0), [&Range::parse(WIDE).unwrap(), &Range::parse(NARROW).unwrap()], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
        })),
    ];
    // (chunk sizes, sync after each chunk)
    let chunks: [(&[u32], &[bool]); 3] = [(&[7], &[true]), (&[1, 2, 4], &[true, true, true]), (&[1, 2, 4], &[false, true, false])];
    let mut bad = vec![];
    for (name, make) in &makes {
        for kernel in ["breadth-first", "subtree", "split"] {
            let mut got: Vec<Vec<u32>> = vec![];
            for (plan, sync) in chunks {
                let mut g = make();
                let r: Result<(), Error> = (|| {
                    match kernel {
                        "breadth-first" => {
                            let mut s = crate::gpu::GpuSolver::new(&mut g)?;
                            for (&n, &sync) in plan.iter().zip(sync) {
                                crate::gpu_commands::in_commands(n, |n| s.iterate(n))?;
                                if sync {
                                    s.sync_strategy_sums(&mut g);
                                    g.park_last_iterate();
                                }
                            }
                            s.finish(&mut g)
                        }
                        "subtree" => {
                            let mut s = crate::gpu_subtree::SubtreeSolver::new(&mut g)?;
                            for (&n, &sync) in plan.iter().zip(sync) {
                                crate::gpu_commands::in_commands(n, |n| s.iterate(n))?;
                                if sync {
                                    s.sync_strategy_sums(&mut g);
                                    g.park_last_iterate();
                                }
                            }
                            s.finish(&mut g);
                            Ok(())
                        }
                        _ => {
                            let mut s = crate::gpu_split::SplitRun::new(&mut g, Some(0.5), 2)?;
                            for &n in plan {
                                s.iterate(&mut g, n)?;
                                s.sync_strategy_sums(&mut g)?;
                                g.park_last_iterate();
                            }
                            s.finish(&mut g)
                        }
                    }
                })();
                if let Err(e) = r {
                    eprintln!("{name} on {kernel}: refused ({e})");
                    break;
                }
                g.unpark_last_iterate();
                got.push(bits(&g));
            }
            if got.len() == 3 {
                for (i, other) in got.iter().enumerate().skip(1) {
                    let same = got[0] == *other;
                    eprintln!("{name} on {kernel}: chunks (plan {i}) give the same bits: {same}");
                    if !same {
                        let diff = got[0].iter().zip(other).filter(|(a, b)| a != b).count();
                        bad.push(format!("{name} on {kernel} (plan {i}): {diff} of {} words differ", got[0].len()));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "chunked runs differ from one run:\n{}", bad.join("\n"));
}

/// The kernels' 32-bit indices (`subtree_plan::index32`): a row's last entry must fit, not only its offset; at 2^32
/// exactly a row ends inside, one entry more wraps.
#[test]
fn a_row_past_2_pow_32_is_refused() {
    use crate::subtree_plan::row32;
    let top = 1usize << 32;
    assert_eq!(row32("rows", top - 10, 10), Ok((top - 10) as u32));
    assert!(row32("rows", top - 10, 11).is_err(), "the row's last entry wraps");
    assert!(row32("rows", top, 0).is_err());
}

/// Every Metal kernel refuses a tree whose indices pass the 32-bit bound (set low on this thread: no tree past 2^32
/// entries fits this machine's memory) instead of wrapping. Before 2026-12-22 the breadth-first kernel (flops'
/// default) truncated its row offsets with `as u32` and never checked node x hands (a full 1081-hand flop of 7.2
/// million nodes: 7.8e9 value-row entries), and the subtree kernel checked a row's offset but not its end.
#[test]
#[cfg_attr(miri, ignore = "Metal")]
fn every_metal_kernel_refuses_indices_past_32_bits() {
    if !crate::gpu::GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let base = || Game::new(cfg("Ks 7d 2c 5h", 150.0), [&Range::parse(NARROW).unwrap(), &Range::parse(WIDE).unwrap()]).unwrap();
    let li = || {
        let mut g = crate::tree::build_without_sums(base);
        g.set_kernel_options(LI);
        g
    };
    let games: [(&str, &dyn Fn() -> Game); 2] = [("f32", &base), ("low_memory", &li)];
    for (what, make) in games {
        for (name, run) in kernels() {
            // Runs at the real bound.
            let mut g = make();
            run(&mut g, 1).unwrap_or_else(|e| panic!("{what} on {name}: {e}"));
            // Refused below the tree's own size.
            crate::subtree_plan::LIMIT32.with(|c| c.set(Some(1000)));
            let mut g = make();
            let r = run(&mut g, 1);
            crate::subtree_plan::LIMIT32.with(|c| c.set(None));
            let e = r.expect_err(&format!("{what} on {name}: a tree past the bound must be refused"));
            assert!(e.to_string().contains("32-bit"), "{what} on {name}: {e}");
            eprintln!("{what} on {name}: refused ({e})");
        }
    }
}

/// Measurement (`--ignored`): the f32 terminal sums where the compatible opponent mass turns tiny inside the tree
/// (the root guard `tiny_compatible_mass` sees only the root ranges). OOP's root is locked: hands holding As bet,
/// every other hand bets 1e-5; IP's hands holding As then meet a bet range whose compatible mass is about 2e-4 of its
/// total. One iteration from the same state; per IP hand at the node facing the bet, the gap relative to that hand's
/// own largest regret (regret matching is scale-free, so this is what moves its strategy).
#[test]
#[ignore = "measurement"]
fn interior_tiny_compatible_mass() {
    if !crate::gpu::GpuSolver::available() {
        return;
    }
    let make = || {
        let mut g = Game::new(cfg("Ks 7d 2c 5h 9s", 150.0), [&Range::parse(WIDE).unwrap(), &Range::parse(WIDE).unwrap()]).unwrap();
        let Ok(Node::Action(a)) = crate::tree::find(&g.root, "r:0") else { panic!() };
        let (na, n) = (a.actions.len(), g.t.hands[0].len());
        let as_card = parse_board("As").unwrap()[0];
        let mut st = vec![0f32; na * n];
        for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
            let bet = if c1 == as_card || c2 == as_card { 1.0 } else { 1e-5 };
            st[n + h] = bet;
            st[h] = 1.0 - bet;
        }
        g.lock_strategy("r:0", &st, None).unwrap();
        (g, as_card)
    };
    let node = {
        let (g, _) = make();
        crate::tree::find(&g.root, "r:0:b50").map(|_| "r:0:b50").unwrap_or("r:0:b")
    };
    let row = |g: &Game| -> (usize, Vec<f32>) {
        let Ok(Node::Action(a)) = crate::tree::find(&g.root, node) else { panic!("{node}") };
        (a.actions.len(), a.regrets.to_vec())
    };
    let (mut cpu, as_card) = make();
    cpu.iterate();
    let (na, rc) = row(&cpu);
    let n = cpu.t.hands[1].len();
    for (k, run) in kernels() {
        let (mut g, _) = make();
        if let Err(e) = run(&mut g, 1) {
            eprintln!("{k}: refused ({e})");
            continue;
        }
        let (_, rg) = row(&g);
        let (mut worst_as, mut worst_other) = (0f32, 0f32);
        for (h, &(c1, c2)) in cpu.t.hands[1].iter().enumerate() {
            let own = (0..na).map(|i| rc[i * n + h].abs()).fold(0f32, f32::max);
            if own == 0.0 {
                continue;
            }
            let gap = (0..na).map(|i| (rc[i * n + h] - rg[i * n + h]).abs()).fold(0f32, f32::max) / own;
            if c1 == as_card || c2 == as_card { worst_as = worst_as.max(gap) } else { worst_other = worst_other.max(gap) }
        }
        eprintln!("INTERIOR | {k} at {node}: IP hands holding As: worst gap {worst_as:.2e} of the hand's own row; other hands {worst_other:.2e}");
    }
}
