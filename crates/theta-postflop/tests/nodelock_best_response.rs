//! Best responses against and with a nodelocked decision: the f64 reference (`Game::exploitability`) leaves a
//! nodelocked hand playing its locked rows, as the fast walk does.
//! A polar river (no ante, the pot dead money at the root): OOP KK and 65s against IP QQ, OOP may bet the pot.

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::tree::TreeConfig;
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
