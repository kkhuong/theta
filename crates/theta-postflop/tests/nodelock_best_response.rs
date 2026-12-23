//! Best responses against and with a nodelocked decision: the f64 reference (`Game::exploitability`) and UPI's
//! `set_mes` (`Game::install_exploitative`) leave a nodelocked hand playing its locked rows, as the fast walk does.
//! A polar river (no ante, the pot dead money at the root): OOP KK and 65s against IP QQ, OOP may bet the pot.

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::average;
use theta_postflop::tree::{find, Node, TreeConfig};
use theta_postflop::Game;

fn polar() -> Game {
    let mut cfg = TreeConfig {
        board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    Game::new(
        cfg,
        [
            &Range::parse("KK,65s").unwrap(),
            &Range::parse("QQ").unwrap(),
        ],
    )
    .unwrap()
}

/// OOP's root nodelocked to check: with `mask`, only those hands; `None`, every hand.
fn checked(mask: Option<&dyn Fn(usize) -> bool>) -> (Game, Vec<bool>) {
    let mut g = polar();
    let n = g.t.hands[0].len();
    let m: Vec<bool> = (0..n).map(|h| mask.is_none_or(|f| f(h))).collect();
    let mut st = vec![0.0f32; 2 * n];
    st[..n].fill(1.0);
    g.lock_strategy("r:0", &st, Some(&m)).unwrap();
    for _ in 0..200 {
        g.iterate();
    }
    (g, m)
}

/// The f64 best response follows the nodelock like the fast walk. Until 2026-12-22 OOP's best response bet KK at its
/// locked root, so `exploitability` read 10.7 % of the pot against 0 for `exploitability_fast`.
#[test]
fn the_reference_best_response_keeps_the_nodelock() {
    let (g, _) = checked(None);
    let (exact, br) = g.exploitability();
    let (fast, fast_br) = g.exploitability_fast();
    assert!(
        (exact - fast).abs() < 1e-3,
        "exploitability {exact} (best responses {br:?}) vs fast {fast} ({fast_br:?})"
    );
}

/// `install_exploitative` writes the best response around a nodelock: the locked hands keep checking, the free ones
/// take their best action. Until 2026-12-22 every hand got its best action (KK bet 100 %) while the nodelock stayed.
#[test]
fn set_mes_keeps_the_nodelocked_rows() {
    let kings = |g: &Game, h: usize| theta_postflop::cards::rank(g.t.hands[0][h].0) == 11;
    for whole in [true, false] {
        let probe = polar();
        let is_king = |h: usize| kings(&probe, h);
        let (mut g, mask) = if whole {
            checked(None)
        } else {
            checked(Some(&is_king))
        };
        g.install_exploitative(0);
        let Node::Action(a) = find(&g.root, "r:0").unwrap() else {
            panic!("the root is OOP's decision")
        };
        let n = g.t.hands[0].len();
        let avg = average(&a.strat_sum, 2, n);
        for h in 0..n {
            if mask[h] {
                assert!(
                    (avg[h] - 1.0).abs() < 1e-6,
                    "whole {whole}: nodelocked hand {h} checks {} after set_mes",
                    avg[h]
                );
            } else {
                // 65s bluffs or gives up: a best response is pure.
                assert!(
                    avg[h] == 0.0 || avg[h] == 1.0,
                    "whole {whole}: free hand {h} plays {} (not pure)",
                    avg[h]
                );
            }
        }
        assert!(
            g.exploitability_per_player()[0].abs() < 1e-3 * g.cfg.pot,
            "whole {whole}: OOP still gains after set_mes"
        );
    }
}
