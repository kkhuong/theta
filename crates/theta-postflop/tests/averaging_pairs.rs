//! t^4 averages (`dcfr-g4`, what a 2-way turn runs by default) together with what other branches brought: dead-card rivers
//! solved once, nodelocks that build them out again, saves of such a tree and head starts between edited spots, in f32 and 16
//! bits. The written-out tree and t^2 are the references. Pot 44, 30 behind, no ante (the pot is dead money).

use theta_postflop::kernel::{CfrVariant, KernelOptions, Pruning};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::{save, warm, Game};

const POT: f64 = 44.0;

/// A 4-bet pot's turn: no hand holds a 3, 6, 8, 9, T or J, so those rivers can be told apart by nobody.
fn game(stack: f64, variant: CfrVariant, compressed: bool, dead: bool) -> Game {
    let s = StreetSizes { bet: vec![66.0], raise: vec![], allin: true, ..Default::default() };
    let none = StreetSizes::default();
    let cfg = TreeConfig {
        board: theta_postflop::cards::parse_board("Ks7d2c4h").unwrap(),
        pot: POT,
        eff_stack: stack,
        cap: 2,
        sizes: [[none.clone(), s.clone(), s.clone()], [none, s.clone(), s]],
        ..Default::default()
    };
    let r = ["QQ+,AKs,AKo,A5s", "QQ+,AKs,AKo"].map(|t| Range::parse(t).unwrap());
    let mut g = Game::with_dead_rivers(cfg, [&r[0], &r[1]], BuildOptions { compressed, isomorphic: true }, dead).unwrap();
    assert_eq!(g.has_dead_rivers(), dead);
    g.set_kernel_options(KernelOptions { variant, prune: None, last_iterate: false });
    g
}

fn run(g: &mut Game, iterations: u32) {
    (0..iterations).for_each(|_| g.iterate());
}

/// OOP's EV and the exploitability, in shares of the pot.
fn measure(g: &Game) -> (f64, f64) {
    (g.ev_fast()[0] / POT, g.exploitability_fast().0 / POT)
}

/// OOP's first decision, mixed, the same for every hand of a class. A 16-bit solve takes a nodelock written out in f32.
fn lock(g: &mut Game) {
    let compressed = g.is_compressed();
    g.set_compression(false);
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let row: Vec<f32> = (0..st.len()).map(|k| 1.0 + ((k / n) * 2 + (g.t.hands[p][k % n].0 / 4) as usize) as f32 % 3.0).collect();
    g.lock_strategy("r:0", &row, None).unwrap();
    g.set_compression(compressed);
}

/// The merged tree is the written-out one, before a nodelock and after it, and the locked game is t^2's.
#[test]
fn dead_rivers_and_nodelocks_under_t4() {
    for compressed in [false, true] {
        let make = |variant, dead| game(30.0, variant, compressed, dead);
        let (mut merged, mut whole) = (make(CfrVariant::DcfrG4, true), make(CfrVariant::DcfrG4, false));
        let (mut squared, mut late) = (make(CfrVariant::Dcfr, true), make(CfrVariant::DcfrG4, true));
        for g in [&mut merged, &mut whole, &mut squared] {
            run(g, 5);
        }
        let (a, b, c) = (measure(&merged), measure(&whole), measure(&squared));
        let rounding = if compressed { 2e-4 } else { 2e-6 };
        assert!((a.0 - b.0).abs() < rounding && (a.1 - b.1).abs() < rounding, "16-bit {compressed}: merged {a:?}, written out {b:?}");
        assert!((a.1 - c.1).abs() > 10.0 * rounding, "16-bit {compressed}: t^4 {a:?} is t^2 {c:?}");
        // Locked mid-solve, and before the first iteration.
        lock(&mut late);
        for g in [&mut merged, &mut whole, &mut squared] {
            run(g, 25);
            lock(g);
        }
        for g in [&mut merged, &mut whole, &mut squared, &mut late] {
            run(g, 400);
        }
        assert_eq!([&merged, &whole, &squared, &late].map(Game::averaging), [4, 4, 2, 4]);
        let all = [&merged, &whole, &squared, &late].map(measure);
        for x in &all {
            // The gain against the lock (`exploitability_fast` leaves the nodelocked player's part out of reach): it converges.
            assert!(x.1 < 0.01 && (x.0 - all[1].0).abs() <= x.1 + all[1].1 + rounding, "16-bit {compressed}: {all:?}");
        }
    }
}

/// A save of a merged tree under t^4 keeps both marks and goes on with the bits of the solve that was never stopped.
#[test]
fn a_save_keeps_dead_rivers_and_the_weight() {
    for compressed in [false, true] {
        let mut on = game(30.0, CfrVariant::DcfrG4, compressed, true);
        run(&mut on, 30);
        let mut file = std::io::Cursor::new(Vec::new());
        save::save(&on, "{}", &mut file, Default::default()).unwrap();
        let mut back = game(30.0, CfrVariant::DcfrG4, compressed, true);
        let index = save::install(&mut back, &mut std::io::Cursor::new(file.get_ref())).unwrap();
        assert_eq!((&index.meta["dead_rivers"], &index.meta["averaging"]), (&serde_json::json!(true), &serde_json::json!(4)));
        assert_eq!((back.iteration, back.averaging()), (30, 4));
        for g in [&mut on, &mut back] {
            run(g, 20);
        }
        assert_eq!(measure(&on), measure(&back), "16-bit {compressed}");
        assert_eq!((on.iteration, back.iteration), (50, 50));
    }
}

/// A head start between merged trees, from either weight into either: no restart, and the cold solve's answer.
#[test]
fn a_head_start_between_trees_with_dead_rivers() {
    use CfrVariant::{Dcfr, DcfrG4};
    for (from, to, g) in [(DcfrG4, DcfrG4, 4), (Dcfr, DcfrG4, 4), (DcfrG4, Dcfr, 2)] {
        let mut old = game(30.0, from, false, true);
        run(&mut old, 200);
        let (mut warm, mut cold) = (game(33.0, to, false, true), game(33.0, to, false, true));
        assert_eq!(warm::edit_refusal(&old, &warm), None);
        warm::carry(&mut old, &mut warm, warm::EDIT_CLOCK).unwrap();
        run(&mut warm, 300);
        run(&mut cold, 300);
        assert_eq!((warm.iteration, warm.averaging()), (warm::EDIT_CLOCK + 300, g));
        let (a, b) = (measure(&warm), measure(&cold));
        assert!(a.1 < 0.005 && b.1 < 0.005 && (a.0 - b.0).abs() <= a.1 + b.1 + 1e-6, "{from:?} to {to:?}: {a:?}, cold {b:?}");
    }
}

/// Pruning leaves a hand's unknown values alone (theta-reference-fuzz) in the general kernel, which t^4 runs with it: with dead-card rivers
/// merged, a nodelock and suit twins the solve reaches the answer of the plain one.
#[test]
fn pruning_under_t4_with_dead_rivers_and_a_nodelock() {
    for variant in [CfrVariant::Dcfr, CfrVariant::DcfrG4] {
        for locked in [false, true] {
            let (mut pruned, mut plain) = (game(30.0, variant, false, true), game(30.0, variant, false, true));
            pruned.set_kernel_options(KernelOptions { variant, prune: Some(Pruning::default()), last_iterate: false });
            for g in [&mut pruned, &mut plain] {
                if locked {
                    lock(g);
                }
                run(g, 600);
            }
            let (a, b) = (measure(&pruned), measure(&plain));
            assert!(a.1 < 0.005 && (a.0 - b.0).abs() <= a.1 + b.1 + 1e-6, "{variant:?}, locked {locked}: pruned {a:?}, plain {b:?}");
        }
    }
}

/// What a predictive variant keeps between iterations is in the save of a merged tree too, card by card: the loaded solve goes on with the same bits.
#[test]
fn a_predictive_save_with_dead_rivers_goes_on() {
    for variant in [CfrVariant::PcfrPlus, CfrVariant::ApcfrPlus] {
        for dead in [true, false] {
            let mut on = game(30.0, variant, false, dead);
            run(&mut on, 25);
            let mut file = std::io::Cursor::new(Vec::new());
            save::save(&on, "{}", &mut file, Default::default()).unwrap();
            let mut back = game(30.0, variant, false, dead);
            save::install(&mut back, &mut std::io::Cursor::new(file.get_ref())).unwrap();
            for g in [&mut on, &mut back] {
                run(g, 10);
            }
            assert_eq!(measure(&on), measure(&back), "{variant:?}, dead rivers {dead}");
        }
    }
}
