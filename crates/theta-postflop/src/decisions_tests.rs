//! `decisions.rs`: what it locks, on one thread and on many, on full and on reduced trees, and what the solver makes of the locks.

use super::{Answer, Deals, SolvedDecision};
use crate::cards::parse_board;
use crate::range::Range;
use crate::tree::TreeConfig;
use crate::tree::{child_id, Action, Node};
use crate::Game;

fn game(board: &str, iso: bool) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 20.0,
        eff_stack: 40.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
        }
    }
    let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
    let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
    if iso {
        Game::with_options(
            cfg,
            [&oop, &ip],
            crate::solver::BuildOptions {
                compressed: false,
                isomorphic: true,
            },
        )
        .unwrap()
    } else {
        Game::new(cfg, [&oop, &ip]).unwrap()
    }
}

/// Locks every decision of IP: from his solved strategy, a third of every bet, raise and call moved to the first
/// action (check or fold).
fn lock_all_of_ip(g: &mut Game) {
    let locked = g
        .lock_decisions(1, &|_| false, &|d| {
            let k = d.actions.len();
            let nh = d.reach.len();
            let mut st = d.strategy.to_vec();
            for h in 0..nh {
                for i in 1..k {
                    let x = st[i * nh + h] / 3.0;
                    st[i * nh + h] -= x;
                    st[h] += x;
                }
            }
            (Some(st), ())
        })
        .unwrap()
        .locked;
    assert!(!locked.is_empty());
    assert!(g.fully_locked(1) && !g.fully_locked(0));
}

/// Every decision locked on a compact solve (with and without strategy sums) of a suit-isomorphic tree keeps the reduced tree. The
/// 8-bit rows' rounding gives suit twins different noise, so the rows fitted to them did not treat twins alike and the
/// tree was built again in full, both trees at once: memory no plan counted, and every later iteration on 2-3x the tree.
/// The locked numbers hold, and the answer is the game's: its exploitability is the full tree's.
#[test]
fn locks_on_a_compact_solve_keep_the_reduced_tree() {
    use crate::kernel::{CfrVariant, KernelOptions};
    for (board, sums) in [("Ks9s5d2s", true), ("Ks9s5d2s", false), ("Qh8h3h", true)] {
        let mut g =
            crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, || game(board, true));
        if sums {
            g.enable_compact_sums().unwrap();
        }
        g.set_kernel_options(KernelOptions {
            variant: CfrVariant::DcfrPlus,
            prune: None,
            last_iterate: !sums,
        });
        for _ in 0..12 {
            g.iterate();
        }
        assert!(g.is_isomorphic(), "{board}: nothing to test");
        g.lock_decisions(1, &|_| false, &|d| (Some(d.strategy.to_vec()), ()))
            .unwrap();
        assert!(g.is_isomorphic(), "{board}, sums {sums}: expanded");
        assert!(g.attachments_symmetric() && g.fully_locked(1));
        g.install_best_response(0).unwrap();
        let reduced = (g.exploitability_fast().0, g.ev_fast());
        g.expand_isomorphic();
        let full = (g.exploitability_fast().0, g.ev_fast());
        let pot = g.cfg.pot;
        assert!(
            (reduced.0 - full.0).abs() < 1e-3 * pot
                && (reduced.1[0] - full.1[0]).abs() < 1e-3 * pot,
            "{board}: {reduced:?} and {full:?}"
        );
    }
}

/// One lock: (path, strategy bits, mask, strategy sums' bits).
type LockBits = (String, Vec<u32>, Vec<bool>, Vec<u32>);

/// Every lock of the tree in walk order: (path, strategy bits, mask), and the strategy sums' bits.
fn locks_of(g: &Game) -> Vec<LockBits> {
    fn go(n: &Node, path: String, out: &mut Vec<LockBits>) {
        match n {
            Node::Action(a) => {
                if let Some(l) = a.strategy_lock() {
                    out.push((
                        path.clone(),
                        l.strategy.iter().map(|x| x.to_bits()).collect(),
                        l.mask.clone(),
                        a.strat_sum.iter().map(|x| x.to_bits()).collect(),
                    ));
                }
                for c in &a.children {
                    go(c, format!("{path}:{}", child_id(a.invested, c)), out);
                }
            }
            Node::Chance(c) => {
                for (&card, child) in c.cards.iter().zip(c.built_children()) {
                    go(
                        child,
                        format!("{path}:{}", crate::cards::card_str(card)),
                        out,
                    );
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(&g.root, "r:0".into(), &mut out);
    out
}

/// The parallel walk locks the same bits as one thread's walk, with the same paths and notes in the same
/// order: on a flop (deals on two streets), a reduced turn, and with an answer that leaves some decisions free
/// and a `skip`. The answer reads the reach and the line, which the locks above a decision change.
#[test]
fn serial_and_parallel_lock_the_same_bits() {
    for (board, iso, iters) in [
        ("Ks9d5c", false, 6),
        ("Ks9s5d2h", true, 20),
        ("Qh8h3c", true, 4),
    ] {
        let answer = |d: &SolvedDecision| -> Answer<(String, usize)> {
            let k = d.actions.len();
            let nh = d.reach.len();
            if d.line.len() % 3 == 2 {
                return (None, (d.path.to_string(), 0));
            }
            let total: f32 = d.reach.iter().sum();
            let mut st = d.strategy.to_vec();
            for h in 0..nh {
                let w = d.reach[h] / total.max(1e-9);
                for i in 1..k {
                    let x = st[i * nh + h] * (0.2 + w).min(1.0);
                    st[i * nh + h] -= x;
                    st[h] += x;
                }
            }
            (Some(st), (d.path.to_string(), d.line.len()))
        };
        let skip = |p: &str| p.ends_with(":c:c");
        let run = |deals: Deals| {
            let mut g = game(board, iso);
            for _ in 0..iters {
                g.iterate();
            }
            let out = g.lock_decisions_walk(0, &skip, &answer, deals).unwrap();
            (out.locked, out.notes, locks_of(&g))
        };
        let (serial, parallel) = (run(Deals::OneByOne), run(Deals::AtOnce));
        assert!(
            serial.0.len() > 100,
            "{board}: only {} decisions locked",
            serial.0.len()
        );
        assert!(
            serial.1.iter().any(|n| n.1 == 0),
            "{board}: the answer left nothing free"
        );
        assert_eq!(serial.0, parallel.0, "{board}: paths");
        assert_eq!(serial.1, parallel.1, "{board}: notes");
        assert!(serial.2 == parallel.2, "{board}: lock bits differ");
    }
}

/// The runouts a decision stands for add up to all of them, on a reduced tree as on a full one.
#[test]
fn the_runouts_add_up() {
    for iso in [false, true] {
        let mut g = game("Ks9s5d", iso);
        // IP's first decision after two checks, on every river of every turn: one line, all runouts.
        let seen = |d: &SolvedDecision| {
            (
                None,
                if d.line.iter().map(|x| x.action).eq([Action::Check; 5]) {
                    d.runouts
                } else {
                    0.0
                },
            )
        };
        let sum: f64 = g
            .lock_decisions(1, &|_| false, &seen)
            .unwrap()
            .notes
            .iter()
            .sum();
        assert!((sum - 1.0).abs() < 1e-9, "iso {iso}: {sum}");
    }
}

/// One decision: (player, regrets, strategy sums, lock).
type Row = (usize, Vec<f32>, Vec<f32>, Option<Vec<f32>>);

/// Every decision's (player, regrets, strategy sums, lock), in walk order.
fn rows_of(g: &Game) -> Vec<Row> {
    fn go(n: &Node, out: &mut Vec<Row>) {
        match n {
            Node::Action(a) => {
                out.push((
                    a.player,
                    a.regrets.to_vec(),
                    a.strat_sum.to_vec(),
                    a.strategy_lock().map(|l| l.strategy.clone()),
                ));
                a.children.iter().for_each(|c| go(c, out));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|c| go(c, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(&g.root, &mut out);
    out
}

/// GTOpen's cold-hero restart against locks that leave the decisions facing a raise free: the hero's regrets
/// are all 0, the villain's as they were, every strategy sum 0 except the locked rows, the clock at 0. Solved
/// again to 0.5 % of the pot it needs fewer iterations than going on from every regret (the restart before), and
/// its hero EV is nearer a long solve's.
#[test]
fn cold_hero_restart_forgets_only_the_hero() {
    let partial = |d: &SolvedDecision| -> Answer<()> {
        if d.line
            .iter()
            .filter(|x| x.board_len == d.board.len() && matches!(x.action, Action::Bet(_)))
            .count()
            >= 2
        {
            return (None, ());
        }
        let (k, nh) = (d.actions.len(), d.reach.len());
        let mut st = d.strategy.to_vec();
        for h in 0..nh {
            for i in 1..k {
                let x = st[i * nh + h] / 3.0;
                st[i * nh + h] -= x;
                st[h] += x;
            }
        }
        (Some(st), ())
    };
    let prepared = || {
        let mut g = game("Ks9d5c2h2d", false);
        for _ in 0..200 {
            g.iterate();
        }
        g.lock_decisions(1, &|_| false, &partial).unwrap();
        assert!(!g.fully_locked(1));
        g
    };
    let mut cold = prepared();
    let before = rows_of(&cold);
    cold.restart_cold_hero(0).unwrap();
    assert_eq!(cold.iteration, 0);
    for ((p, r0, _, _), (q, r, ss, lock)) in before.iter().zip(rows_of(&cold)) {
        assert_eq!(*p, q);
        if q == 0 {
            assert!(r.iter().all(|&x| x == 0.0), "a hero regret kept");
        } else {
            assert!(
                r0.iter().zip(&r).all(|(a, b)| a.to_bits() == b.to_bits()),
                "a villain regret changed"
            );
        }
        match lock {
            Some(l) => assert!(
                ss.iter().zip(&l).all(|(a, b)| a.to_bits() == b.to_bits()),
                "a locked row lost"
            ),
            None => assert!(ss.iter().all(|&x| x == 0.0), "a strategy sum kept"),
        }
    }
    let target = 0.005 * cold.cfg.pot;
    let solve = |g: &mut Game| {
        let mut it = 0;
        while g.exploitability_fast().0 > target && it < 3000 {
            for _ in 0..10 {
                g.iterate();
            }
            it += 10;
        }
        (it, g.ev_fast()[0])
    };
    let mut long = prepared();
    long.restart_cold_hero(0).unwrap();
    for _ in 0..3000 {
        long.iterate();
    }
    let truth = long.ev_fast()[0];
    let (cold_it, cold_ev) = solve(&mut cold);
    let (warm_it, warm_ev) = solve(&mut prepared());
    eprintln!("iterations cold {cold_it} warm {warm_it}; hero EV cold {cold_ev} warm {warm_ev} long {truth}");
    assert!(
        cold_it <= warm_it,
        "cold {cold_it} vs warm {warm_it} iterations"
    );
    assert!(
        (cold_ev - truth).abs() <= (warm_ev - truth).abs() + 1e-3 * cold.cfg.pot,
        "cold EV {cold_ev}, warm {warm_ev}, long {truth}"
    );
}

/// Rows of the wrong length: the first such decision in walk order is the error, on many threads too.
#[test]
fn wrong_rows_are_refused_in_walk_order() {
    let mut g = game("Ks9d5c2h", false);
    let bad = |d: &SolvedDecision| -> Answer<()> {
        (
            Some(if d.board.len() == 5 {
                vec![0.5; d.strategy.len() + 1]
            } else {
                d.strategy.to_vec()
            }),
            (),
        )
    };
    let serial = game("Ks9d5c2h", false)
        .lock_decisions_walk(0, &|_| false, &bad, Deals::OneByOne)
        .err()
        .unwrap();
    assert_eq!(g.lock_decisions(0, &|_| false, &bad).err().unwrap(), serial);
    assert!(
        matches!(
            serial.case(),
            Some(crate::lock_error::LockError::Values { .. })
        ),
        "{serial}"
    );
}

/// Against a villain locked at every decision, the hero's best response written in one walk
/// (`install_best_response`) has the best-response value as its EV, which iterating from the equilibrium only
/// approaches; more iterations keep it there. On a river, and on a reduced (suit-isomorphic) turn.
#[test]
fn exact_best_response_against_a_fully_locked_player() {
    for (board, iso, iters) in [("Ks9d5c2h2d", false, 200), ("Ks9s5d2h", true, 60)] {
        let (mut exact, mut iterated) = (game(board, iso), game(board, iso));
        for g in [&mut exact, &mut iterated] {
            for _ in 0..iters {
                g.iterate();
            }
            lock_all_of_ip(g);
        }
        // The villain has nothing to gain; the hero's best-response value is the same in both games.
        let br = iterated.exploitability_fast().1[0];
        assert!(exact.install_best_response(1).is_err(), "OOP is not locked");
        exact.install_best_response(0).unwrap();
        let gap = |g: &Game| g.exploitability_fast().1[0] - g.ev_fast()[0];
        assert!(
            (exact.exploitability_fast().1[0] - br).abs() < 1e-3,
            "{board}: BR value moved"
        );
        assert!(
            gap(&exact).abs() < 1e-3,
            "{board}: exact gap {}",
            gap(&exact)
        );
        assert!(
            exact.exploitability_per_player()[1].abs() < 1e-3,
            "{board}: the villain gains"
        );
        for _ in 0..50 {
            iterated.iterate();
        }
        assert!(
            gap(&iterated) > gap(&exact) + 1e-3,
            "{board}: iterating 50 times reached the exact answer ({} vs {})",
            gap(&iterated),
            gap(&exact)
        );
        for _ in 0..20 {
            exact.iterate();
        }
        assert!(
            gap(&exact).abs() < 1e-3,
            "{board}: iterating on left the best response: gap {}",
            gap(&exact)
        );
    }
}

/// A hand without any frequency is refused, whoever writes the lock: one decision or a whole walk.
#[test]
fn both_ways_to_lock_refuse_a_hand_without_any_frequency() {
    let mut g = game("Ks9s5d", false);
    let hands = g.t.hands[0].len();
    let refused = |error: theta_runtime::error::Error| {
        let text = error.to_string();
        assert!(text.contains("positive sum"), "another refusal: {text}");
        text
    };
    let one = refused(
        g.lock_strategy("r:0", &vec![0.0; 2 * hands], None)
            .unwrap_err(),
    );
    let walk = g.lock_decisions(0, &|_| false, &|d| {
        (Some(vec![0.0; d.actions.len() * d.reach.len()]), ())
    });
    assert_eq!(refused(walk.map(|_| ()).unwrap_err()), one);
    assert!(!crate::locks::has_nodelocks(&g), "a refused lock stayed");
}
