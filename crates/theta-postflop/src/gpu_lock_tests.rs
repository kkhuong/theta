//! Node locks on the GPU kernels against the CPU's locked solve (2026-12-21, branch theta-gpu-parity): the Metal
//! breadth-first and subtree kernels and the CubeCL kernel. The CPU's rules (`fast::action_down` / `action_up`,
//! `variants::walk_k`): a locked hand plays its locked row and keeps its regrets and strategy sums (its average is the
//! lock); the frozen hands (theta-pio's `combo_lock_node`) play their regret match and do not learn; a locked node
//! (`ActionNode::locked`) updates nothing. The GPU reads them from `subtree_plan::lock_entry`.
//!
//! Each test solves the same locked game on the CPU and on each kernel from the same start and checks: exploitability
//! and EVs within the GPU tests' bar (0.2 % of the pot after the same iterations; the last iterate: within 1.5x the
//! CPU's exploitability plus 0.02 % of the pot), and the locked and frozen hands' rows untouched bit for bit (the
//! locked frequencies exact).

use crate::cards::parse_board;
use crate::range::Range;
use crate::tree::{Node, TreeConfig};
use crate::Game;

const OOP: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s";
const IP: &str = "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s";
const LI: crate::kernel::KernelOptions =
    crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };

/// The storage a test game is built in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Storage {
    F32,
    Iso,
    LowMemory,
    Compact,
}

pub(crate) fn game(board: &str, storage: Storage) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let (oop, ip) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
    let build = || Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    match storage {
        Storage::F32 => build(),
        Storage::Iso => Game::with_options(cfg.clone(), [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap(),
        Storage::LowMemory => {
            let mut g = crate::tree::build_without_sums(build);
            g.set_kernel_options(LI);
            g
        }
        Storage::Compact => {
            let mut g = crate::tree::build_compact(build);
            g.set_kernel_options(LI);
            g
        }
    }
}

/// A turn, or with `THETA_GPU_TEST_SPOTS=small` the same turn's river (the same locks on a kernel that compiles fast).
fn turn_or_small() -> &'static str {
    if crate::gpu_check::small_spots() {
        "Ks 7d 2c 5h 9s"
    } else {
        "Ks 7d 2c 5h"
    }
}

/// Whether this test is left out: it needs a turn and `THETA_GPU_TEST_SPOTS=small` runs rivers only.
fn skip_turn(what: &str) -> bool {
    let skip = crate::gpu_check::small_spots();
    if skip {
        eprintln!("skipped: THETA_GPU_TEST_SPOTS=small ({what} needs a turn)");
    }
    skip
}

/// The GPU kernels a test runs: the shared list (`gpu_check::kernels`: name, run `iters` iterations and write back).
type Runner = crate::gpu_check::Kernel;

fn runners() -> Vec<Runner> {
    crate::gpu_check::kernels()
}

/// Every decision's path (`Game::strategy_locks`' syntax), pre-order.
fn decision_paths(g: &Game) -> Vec<String> {
    fn walk(n: &Node, path: &mut String, out: &mut Vec<String>) {
        match n {
            Node::Action(a) => {
                out.push(path.clone());
                for c in &a.children {
                    let len = path.len();
                    path.push(':');
                    path.push_str(&crate::tree::child_id(a.invested, c));
                    walk(c, path, out);
                    path.truncate(len);
                }
            }
            Node::Chance(c) => {
                for (ch, &card) in c.built_children().iter().zip(&c.cards) {
                    let len = path.len();
                    path.push(':');
                    path.push_str(&crate::cards::card_str(card));
                    walk(ch, path, out);
                    path.truncate(len);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(&g.root, &mut "r:0".to_string(), &mut out);
    out
}

/// A locked row per hand that differs from hand to hand (`seed` varies it), normalised by `lock_strategy`.
fn rows(g: &Game, path: &str, seed: u32) -> (usize, Vec<f32>) {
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

/// The rows (regrets or what stands for them, and the sums) of the hands that must not change, at each locked or
/// frozen decision: (path, hand, value bits).
fn frozen_rows(g: &Game) -> Vec<(String, usize, Vec<u32>)> {
    let mut out = vec![];
    for path in decision_paths(g) {
        let Ok(Node::Action(a)) = crate::tree::find(&g.root, &path) else { continue };
        let n = g.t.hands[a.player].len();
        let Some(e) = crate::subtree_plan::lock_entry(a, n) else { continue };
        let na = a.actions.len();
        for h in (0..n).filter(|&h| e[h] != crate::subtree_plan::LK_LEARNS) {
            let mut v: Vec<u32> = (0..na).map(|i| a.regrets.get(i * n + h).copied().unwrap_or(0.0).to_bits()).collect();
            v.extend((0..na).map(|i| a.strat_sum.get(i * n + h).copied().unwrap_or(0.0).to_bits()));
            out.push((path.clone(), h, v));
        }
    }
    out
}

/// The GPU's answer against the CPU's: exploitability and EVs within 0.2 % of the pot (f32 with sums), or the last
/// iterate's bar (`li`: exploitability within 1.5x the CPU's plus 0.02 % of the pot, EVs within 0.5 %).
fn agrees(gpu: &Game, cpu: &Game, li: bool) -> Result<String, String> {
    let (eg, ec) = (gpu.exploitability_fast().0, cpu.exploitability_fast().0);
    let (vg, vc) = (gpu.ev_fast(), cpu.ev_fast());
    let pot = cpu.cfg.pot;
    let what = format!("exploitability {eg:.5} vs CPU {ec:.5}, EV {vg:?} vs {vc:?}");
    let ok = if li {
        eg <= 1.5 * ec + 2e-4 * pot && (0..2).all(|p| (vg[p] - vc[p]).abs() < 5e-3 * pot)
    } else {
        (eg - ec).abs() < 2e-3 * pot && (0..2).all(|p| (vg[p] - vc[p]).abs() < 2e-3 * pot)
    };
    if ok {
        Ok(what)
    } else {
        Err(what)
    }
}

/// Builds the game twice, `setup` on both (locks; it may iterate on the CPU first: a warm start), then `iters`
/// iterations on the CPU and on each kernel, compared. `skip`: a kernel's refusal that is expected (its name and a
/// part of the reason).
fn check(what: &str, board: &str, storage: Storage, iters: u32, skip: Option<(&str, &str)>, setup: &dyn Fn(&mut Game)) {
    let li = matches!(storage, Storage::LowMemory | Storage::Compact);
    let mut cpu = game(board, storage);
    setup(&mut cpu);
    for _ in 0..iters {
        cpu.iterate();
    }
    for (name, run) in runners() {
        let mut g = game(board, storage);
        setup(&mut g);
        // As the CPU's `iterate` and the GPU's set-up: unparked (the rows where the kernels read them), then the
        // pending restart of the averages.
        g.unpark_last_iterate();
        g.settle();
        let before = frozen_rows(&g);
        assert!(!before.is_empty(), "{what}: no locked hand");
        if let Err(e) = run(&mut g, iters) {
            match skip {
                Some((k, why)) if k == name && e.to_string().contains(why) => {
                    eprintln!("{what} on {name}: refused as expected ({e})");
                    continue;
                }
                _ => panic!("{what} on {name}: {e}"),
            }
        }
        assert_eq!(g.iteration, cpu.iteration, "{what} on {name}");
        // A symmetry-breaking lock expanded the tree on both; a symmetric one left it reduced on the CPU and every
        // kernel (CubeCL too since 2026-12-22).
        assert_eq!(g.is_isomorphic(), cpu.is_isomorphic(), "{what} on {name}");
        g.unpark_last_iterate();
        let after = frozen_rows(&g);
        assert_eq!(before.len(), after.len(), "{what} on {name}");
        for (b, a) in before.iter().zip(&after) {
            assert_eq!(b, a, "{what} on {name}: a locked or frozen hand's row changed ({} hand {})", b.0, b.1);
        }
        match agrees(&g, &cpu, li) {
            Ok(s) => eprintln!("{what} on {name}: {s}"),
            Err(s) => panic!("{what} on {name}: {s}"),
        }
    }
}

/// Per-combo locks (a mask) at OOP's root and a whole-range lock at IP's node after a check, on a river in f32 with
/// sums, from the start.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn river_locks_match_the_cpu() {
    check("river, per-combo and range locks", "Ks 7d 2c 5h 9s", Storage::F32, 120, None, &|g| {
        let (n, st) = rows(g, "r:0", 1);
        let mask: Vec<bool> = (0..n).map(|h| h % 2 == 0).collect();
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        let (_, st) = rows(g, "r:0:c", 2);
        g.lock_strategy("r:0:c", &st, None).unwrap();
    });
}

/// A lock after a solve (the re-solve warm-starts from the solve's regrets, the averages restarted as the CPU's
/// `settle`).
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_lock_after_a_solve_warm_starts_as_the_cpu() {
    check("river, lock after 60 iterations", "Ks 7d 2c 5h 9s", Storage::F32, 80, None, &|g| {
        for _ in 0..60 {
            g.iterate();
        }
        let (n, st) = rows(g, "r:0", 3);
        let mask: Vec<bool> = (0..n).map(|h| h % 3 != 0).collect();
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
    });
}

/// theta-pio's frozen hands (`combo_lock_node`) and a locked node, beside a lock, on a turn.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn frozen_hands_and_locked_nodes_match_the_cpu() {
    check("turn, frozen hands and a locked node", turn_or_small(), Storage::F32, 60, None, &|g| {
        for _ in 0..20 {
            g.iterate();
        }
        let n = g.t.hands[0].len();
        let Ok(Node::Action(a)) = crate::tree::find_mut(&mut g.root, "r:0") else { panic!() };
        a.set_frozen(Some((0..n).map(|h| h % 4 == 1).collect()));
        let Ok(Node::Action(a)) = crate::tree::find_mut(&mut g.root, "r:0:c") else { panic!() };
        a.locked = true;
        let (_, st) = rows(g, "r:0:b50", 4);
        g.lock_strategy("r:0:b50", &st, None).unwrap();
    });
}

/// The suit-isomorphic tree: a symmetric lock keeps it reduced; a lock on one runout expands it, on the GPU as on the
/// CPU (main 30ecf90's semantics).
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn isomorphic_trees_lock_as_the_cpu() {
    if skip_turn("a reduced tree") {
        return;
    }
    // Symmetric: the same row for every hand at the root.
    check("iso turn, symmetric root lock", "Kh 9h 5d 2d", Storage::Iso, 60, None, &|g| {
        let n = g.t.hands[0].len();
        let Ok(Node::Action(a)) = crate::tree::find(&g.root, "r:0") else { panic!() };
        let na = a.actions.len();
        let st: Vec<f32> = (0..na * n).map(|e| if e / n == 0 { 3.0 } else { 1.0 }).collect();
        g.lock_strategy("r:0", &st, None).unwrap();
        assert!(g.is_isomorphic(), "a symmetric lock keeps the tree reduced");
    });
    // One river card: the tree expands.
    check("iso turn, lock on one runout", "Kh 9h 5d 2d", Storage::Iso, 60, None, &|g| {
        let path = decision_paths(g).into_iter().find(|p| p.split(':').count() >= 5).expect("a river decision");
        let (_, st) = rows(g, &path, 5);
        g.lock_strategy(&path, &st, None).unwrap();
        assert!(!g.is_isomorphic(), "a lock on one runout expands the tree");
    });
}

/// The last iterate (low_memory: DCFR+ without sums) with a lock at the root of a turn, after a parked solve.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn low_memory_locks_match_the_cpu() {
    check("turn low_memory, lock after a parked solve", turn_or_small(), Storage::LowMemory, 200, None, &|g| {
        for _ in 0..30 {
            g.iterate();
        }
        g.park_last_iterate();
        let (n, st) = rows(g, "r:0", 6);
        let mask: Vec<bool> = (0..n).map(|h| h % 2 == 1).collect();
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
    });
}

/// The compact storage: a lock on a turn decision (f32 rows) solves on every kernel (CubeCL since
/// 2026-12-21); the river's 8-bit rows refuse locks on the CPU already (`lock_strategy`).
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn compact_turn_locks_match_the_cpu() {
    if skip_turn("a lock on the compact storage's f32 rows") {
        return;
    }
    check("turn compact, lock at the turn root", "Ks 7d 2c 5h", Storage::Compact, 200, None, &|g| {
        let (_, st) = rows(g, "r:0", 7);
        g.lock_strategy("r:0", &st, None).unwrap();
    });
}

/// Locks need f32 rows: the CPU refuses a lock on 16-bit storage, and every GPU kernel refuses a 16-bit tree that
/// carries one (frozen hands set on it directly, or a lock set before the compression), even a kernel that runs
/// 16-bit storage unlocked.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_16_bit_lock_is_refused_as_on_the_cpu() {
    let mut g = game("Ks 7d 2c 5h", Storage::F32);
    g.set_compression(true);
    let (_, st) = rows(&g, "r:0", 1);
    assert!(g.lock_strategy("r:0", &st, None).is_err(), "the CPU refuses a 16-bit lock");
    for (name, run) in runners() {
        for how in ["frozen", "lock then compress"] {
            let mut g = game("Ks 7d 2c 5h", Storage::F32);
            if how == "frozen" {
                g.set_compression(true);
                let n = g.t.hands[0].len();
                let Ok(Node::Action(a)) = crate::tree::find_mut(&mut g.root, "r:0") else { panic!() };
                a.set_frozen(Some((0..n).map(|h| h % 2 == 0).collect()));
            } else {
                let (_, st) = rows(&g, "r:0", 1);
                g.lock_strategy("r:0", &st, None).unwrap();
                g.set_compression(true);
            }
            let e = run(&mut g, 5).expect_err(&format!("{name}, {how}: a 16-bit lock must be refused"));
            assert!(e.to_string().contains("16bit"), "{name}, {how}: {e}");
            eprintln!("{name}, {how}: refused ({e})");
        }
    }
}

/// 16-bit rows of a last iterate hold no sums, which every kernel that takes 16-bit rows reads and writes: refused, not a panic.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn a_16_bit_last_iterate_is_refused() {
    use crate::kernel::{CfrVariant, KernelOptions};
    for (name, run) in runners() {
        let mut g = game("Ks 7d 2c 5h", Storage::F32);
        g.set_compression(true);
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        let e = run(&mut g, 5).expect_err(&format!("{name}: a 16-bit last iterate must be refused"));
        assert!(e.to_string().contains("16bit"), "{name}: {e}");
    }
}

/// The f32-sum stress river (results/gpu_parity_2026-12-21, "f32 sums"): Kh7d2c5s9h, pot 1000, stack 3000, 50 % +
/// all-in; IP's mass on three combos that block every OOP hand holding Ah, Ad or Kd, everything else at weight `tiny`.
fn stress_river(tiny: f32, nudge: f32) -> Game {
    let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s 9h").unwrap(), pot: 1000.0, eff_stack: 3000.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        cfg.sizes[p][2].bet = vec![50.0];
        cfg.sizes[p][2].raise = vec![100.0];
        cfg.sizes[p][2].allin = true;
    }
    let oop = Range::parse("AA,KK,QQ,JJ,TT,AK,AQ,AJ,KQ,QJ,76s,43s").unwrap();
    // Large masses on three combos that block every OOP hand holding Ah, Ad or Kd; everything else tiny, above and
    // below those hands (wins and losses of similar size: nearly balanced).
    let t = format!("{:e}", tiny * nudge);
    let ip = Range::parse(&format!("AhAd,AhKd,AdKd,AcAs:{t},KcKs:{t},QQ:{t},JJ:{t},TT:{t},AQ:{t},KQ:{t},76s:{t},43s:{t}")).unwrap();
    Game::new(cfg, [&oop, &ip]).unwrap()
}

/// Measurement, not a gate (run with `--ignored`; results/gpu_parity_2026-12-21, "f32 sums"): the CPU keeps the
/// showdown, fold, chance and exploitability sums in f64; the GPU kernels in f32 (Metal has no f64). Each spot is
/// solved from scratch on the CPU and on each kernel, then both games are evaluated on the CPU: exploitability and EV
/// gaps (% of the pot), and per OOP hand the root EV (per compatible pair) and root average strategy, split into the
/// hands whose compatible IP mass is tiny (under 1e-3 of IP's total: the cancellation case) and the rest.
#[test]
#[ignore = "measurement"]
fn f32_sums_against_the_cpu_f64_sums() {
    crate::subtree_plan::GUARD_OFF.with(|g| g.set(true));
    fn compat_share(g: &Game) -> Vec<f64> {
        let tot: f64 = g.t.weights[1].iter().map(|&w| w as f64).sum();
        g.t.hands[0]
            .iter()
            .map(|&(a, b)| {
                g.t.hands[1].iter().zip(&g.t.weights[1]).filter(|(&(c, d), _)| a != c && a != d && b != c && b != d).map(|(_, &w)| w as f64).sum::<f64>() / tot
            })
            .collect()
    }
    fn root_avg(g: &Game) -> Vec<Vec<f32>> {
        let Node::Action(a) = &g.root else { panic!() };
        let na = a.children.len();
        let n = a.strat_sum.len() / na;
        (0..n)
            .map(|h| {
                let tot: f32 = (0..na).map(|i| a.strat_sum[i * n + h]).sum();
                (0..na).map(|i| if tot > 0.0 { a.strat_sum[i * n + h] / tot } else { 0.0 }).collect()
            })
            .collect()
    }
    let spots: Vec<(String, Box<dyn Fn() -> Game>, u32)> = vec![
        ("river, tiny 1e-3".into(), Box::new(|| stress_river(1e-3, 1.0)), 200),
        ("river, tiny 1e-5".into(), Box::new(|| stress_river(1e-5, 1.0)), 200),
        ("river, tiny 2^-26".into(), Box::new(|| stress_river(1.0 / 67_108_864.0, 1.0)), 200),
        ("turn, normal ranges".into(), Box::new(|| game("Ks 7d 2c 5h", Storage::F32)), 100),
    ];
    for (what, make, iters) in &spots {
        let mut cpu = make();
        for _ in 0..*iters {
            cpu.iterate();
        }
        let share = compat_share(&cpu);
        let pot = cpu.cfg.pot;
        let (ec, vc, hc, sc) = (cpu.exploitability_fast().0, cpu.ev_fast(), cpu.hand_evs_fast(0), root_avg(&cpu));
        let stressed = share.iter().filter(|&&s| s < 1e-3).count();
        // Control (stress rivers): the CPU against itself, IP's tiny weights moved by 1e-6 relative, f64 sums on both.
        if let Some(t) = what.strip_prefix("river, tiny ") {
            let tiny = if t == "2^-26" { 1.0 / 67_108_864.0 } else { t.parse::<f32>().unwrap() };
            let mut c2 = stress_river(tiny, 1.0 + 1e-6);
            for _ in 0..*iters {
                c2.iterate();
            }
            let h2 = c2.hand_evs_fast(0);
            let (mut a, mut b) = (0f64, 0f64);
            for h in 0..hc.len() {
                let de = (hc[h] - h2[h]).abs() / pot * 100.0;
                if share[h] < 1e-3 { a = a.max(de) } else { b = b.max(de) }
            }
            println!("F32SUMS | {what} | control: CPU vs CPU with IP's tiny weights x (1 + 1e-6) | tiny-mass hands: EV gap max {a:.2e} % pot | other hands: EV gap max {b:.2e} % pot");
        }
        // Control (every spot): the CPU against itself, every other root weight of both players one f32 step lower.
        for step in [1u32, 16] {
            let mut c2 = make();
            for p in 0..2 {
                c2.t.weights[p].iter_mut().step_by(2).for_each(|w| *w = f32::from_bits(w.to_bits() - step));
            }
            for _ in 0..*iters {
                c2.iterate();
            }
            let (h2, s2) = (c2.hand_evs_fast(0), root_avg(&c2));
            let ev = (0..hc.len()).map(|h| (hc[h] - h2[h]).abs() / pot * 100.0).fold(0f64, f64::max);
            let st = sc.iter().flatten().zip(s2.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            println!("F32SUMS | {what} | control: CPU vs CPU, weights {step} f32 step(s) lower | expl {:.5} % pot | EV gap max {ev:.2e} % pot, strategy gap max {st:.3}", c2.exploitability_fast().0 / pot * 100.0);
        }
        for (name, run) in runners() {
            let mut g = make();
            run(&mut g, *iters).unwrap();
            let (eg, vg, hg, sg) = (g.exploitability_fast().0, g.ev_fast(), g.hand_evs_fast(0), root_avg(&g));
            let (mut ev_t, mut ev_o, mut st_t, mut st_o) = (0f64, 0f64, 0f32, 0f32);
            for h in 0..hc.len() {
                let de = (hc[h] - hg[h]).abs() / pot * 100.0;
                let ds = sc[h].iter().zip(&sg[h]).map(|(x, y)| (x - y).abs()).fold(0f32, f32::max);
                if share[h] < 1e-3 {
                    ev_t = ev_t.max(de);
                    st_t = st_t.max(ds);
                } else {
                    ev_o = ev_o.max(de);
                    st_o = st_o.max(ds);
                }
            }
            println!(
                "F32SUMS | {what} | {name} | expl CPU {:.5} GPU {:.5} % pot | OOP EV gap {:.2e} % pot | tiny-mass hands {stressed}: EV gap max {ev_t:.2e} % pot, strategy gap max {st_t:.3} | other hands: EV gap max {ev_o:.2e} % pot, strategy gap max {st_o:.3}",
                ec / pot * 100.0,
                eg / pot * 100.0,
                (vc[0] - vg[0]).abs() / pot * 100.0
            );
        }
    }
}

/// What a user sees after a GPU solve is the CPU's evaluation of the written-back strategy: the kernels hand back
/// regrets and strategy sums only, and every per-hand readout (`node_hand_evs`, behind EV / EQ / EQR in the study
/// layer, reports and saves) walks the tree on the CPU with f64 showdown, fold and chance sums. So the GPU's f32 sums
/// never reach a readout: on the f32-sum stress river, after a solve on each kernel, the readout at the root equals the
/// reference f64 evaluation (`hand_evs`) of the same strategy, hands with a tiny compatible mass included.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn gpu_readouts_are_the_cpus_f64_evaluation() {
    crate::subtree_plan::GUARD_OFF.with(|g| g.set(true));
    for tiny in [1e-5f32, 1.0 / 67_108_864.0] {
        for (name, run) in runners() {
            let mut g = stress_river(tiny, 1.0);
            run(&mut g, 100).unwrap();
            for p in 0..2 {
                let (ev, w) = g.node_hand_evs("r:0", p).unwrap();
                let want = g.hand_evs(p);
                let mut worst = 0f64;
                for h in 0..ev.len() {
                    if w[h] > 0.0 && ev[h].is_finite() {
                        let d = (ev[h] - want[h]).abs();
                        worst = worst.max(d / (1.0 + want[h].abs()));
                        assert!(d <= 1e-5 * (1.0 + want[h].abs()), "{name}, tiny {tiny:e}, player {p}, hand {h}: readout {} vs f64 {}", ev[h], want[h]);
                    }
                }
                eprintln!("{name}, tiny {tiny:e}, player {p}: readout vs f64 evaluation, largest relative gap {worst:.2e}");
            }
        }
    }
}

/// The f32 terminal sums' guard (`subtree_plan::tiny_compatible_mass`, results/gpu_parity_2026-12-21): every kernel
/// refuses the stress river where a hand keeps under 1e-3 of the opponent's range compatible (t = 1e-5, 2^-26), with
/// the reason; the same river at t = 1e-3 and the ordinary test spots run.
#[test]
#[cfg_attr(miri, ignore = "GPU")]
fn the_gpu_refuses_tiny_compatible_masses() {
    use crate::subtree_plan::tiny_compatible_mass;
    assert!(tiny_compatible_mass(&stress_river(1e-5, 1.0)).is_some());
    assert!(tiny_compatible_mass(&stress_river(1.0 / 67_108_864.0, 1.0)).is_some());
    assert!(tiny_compatible_mass(&stress_river(1e-3, 1.0)).is_none());
    for b in ["Ks 7d 2c 5h", "Ks 7d 2c 5h 9s", "Kh 9h 5d 2d"] {
        assert!(tiny_compatible_mass(&game(b, Storage::F32)).is_none(), "{b}");
    }
    for (name, run) in runners() {
        for tiny in [1e-5f32, 1.0 / 67_108_864.0] {
            let e = run(&mut stress_river(tiny, 1.0), 2).expect_err(&format!("{name}: tiny {tiny:e} must be refused"));
            assert!(e.to_string().contains("compatible"), "{name}: {e}");
            eprintln!("{name}, tiny {tiny:e}: refused ({e})");
        }
        run(&mut stress_river(1e-3, 1.0), 2).unwrap_or_else(|e| panic!("{name}: tiny 1e-3 runs: {e}"));
    }
}
