//! The compact storage on a suit-isomorphic tree: suit twins play alike above the river, so the exploitability a solve
//! reports is the one its answer has on the full tree. (Until 2026-12-24 the 8-bit rows' rounding set twins apart and
//! the solve ended in a game that is not poker: Ks7s2c4c reported 0.66 % of the pot, the full tree said 2.28 %.)

use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact, child_id, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

/// Writes `from`'s answer into `full`'s strategy sums, each decision read by its own path.
fn write_out(n: &mut Node, path: String, from: &Game) {
    match n {
        Node::Action(a) => {
            a.strat_sum
                .copy_from_slice(&from.strategy_at(&path).unwrap().1);
            let invested = a.invested;
            for c in a.children.iter_mut() {
                let path = format!("{path}:{}", child_id(invested, c));
                write_out(c, path, from);
            }
        }
        Node::Chance(c) => {
            let cards = c.cards.clone();
            for (c, &card) in c.children_mut().iter_mut().zip(cards.iter()) {
                write_out(c, format!("{path}:{}", card_str(card)), from);
            }
        }
        _ => {}
    }
}

#[test]
fn compact_reports_the_full_trees_exploitability() {
    let wide = ["TT+,AQs+,AQo+,KQs", "99+,AJs+,AJo+,KQs,KQo"];
    // The first spot is the worst found (0.66 % reported, 2.28 % true).
    for (board, ranges, iters) in [
        ("Ks7s2c4c", ["JTs,T9s,AA", "QQ+,AKs,AKo,A5s"], 200),
        ("Ks7s2c4c", wide, 400),
        ("Ks7s2s4d", wide, 400),
        ("KsKd2c4h", wide, 400),
        ("Ks7s2s", wide, 40),
    ] {
        let worst = ranges != wide;
        let ranges = ranges.map(|r| Range::parse(r).unwrap());
        let mut cfg = TreeConfig {
            board: parse_board(board).unwrap(),
            pot: 1000.0,
            eff_stack: 2500.0,
            cap: 2,
            ..Default::default()
        };
        let flop = cfg.board.len() == 3;
        for p in 0..2 {
            for st in 0..3 {
                let bet = if flop && st == 0 { vec![] } else { vec![66.0] };
                cfg.sizes[p][st] = StreetSizes {
                    bet,
                    raise: if flop { vec![] } else { vec![60.0] },
                    allin: st == 2,
                    ..Default::default()
                };
            }
        }
        if worst {
            (cfg.pot, cfg.eff_stack) = (2000.0, 2000.0);
            let size = |bet: f64, raise: Vec<f64>| StreetSizes {
                bet: vec![bet],
                raise,
                allin: true,
                ..Default::default()
            };
            cfg.sizes[0][1] = size(66.0, vec![]);
            cfg.sizes[0][2] = size(33.0, vec![60.0]);
            cfg.sizes[1][1] = size(125.0, vec![]);
            cfg.sizes[1][2] = size(125.0, vec![60.0]);
        }
        let pot = cfg.pot;
        let mut g = build_compact(|| {
            Game::with_options(
                cfg.clone(),
                [&ranges[0], &ranges[1]],
                BuildOptions::default(),
            )
            .unwrap()
        });
        g.set_kernel_options(KernelOptions {
            variant: CfrVariant::DcfrPlus,
            prune: None,
            last_iterate: true,
        });
        assert!(g.is_compact() && g.is_isomorphic(), "{board}");
        for _ in 0..iters {
            g.iterate();
        }
        let mut full = Game::new(cfg, [&ranges[0], &ranges[1]]).unwrap();
        write_out(&mut full.root, "r:0".into(), &g);
        let (a, b) = (
            g.exploitability_fast().0 / pot * 100.0,
            full.exploitability_fast().0 / pot * 100.0,
        );
        println!("{board}: reported {a:.5} %, true {b:.5} % of the pot");
        assert!(
            (a - b).abs() < 1e-3,
            "{board}: reported {a} %, true {b} % of the pot"
        );
        // Twins of the root's swaps play the same bits.
        let (p, st) = g.strategy_at("r:0").unwrap();
        let n = g.t.hands[p].len();
        for k in (0..6).filter(|&k| g.t.sym[k]) {
            let q = g.t.suit_perm[p][k].as_ref().unwrap();
            assert!(
                (0..st.len()).all(|i| st[i] == st[i / n * n + q[i % n] as usize]),
                "{board}: twins apart at the root"
            );
        }
    }
}
