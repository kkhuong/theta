//! Dead-card rivers (`tree::Builder::dead_rivers`, `THETA_DEAD_RIVERS=1`; results/speed_exp_2026-12-22): rivers of one
//! rank that no hand of either range holds, in suits that cannot make a flush, are built once. The answer must be the
//! one of the full build: the same exploitability, EVs and strategies (up to the order of a few f64 sums).
//!
//! Only `dead_rivers_are_lossless` builds games: the switch is an environment variable of this test process.

use theta_postflop::cards::{parse_board, parse_card};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{merge_dead_rivers, Mirror, Node, StreetSizes, TreeConfig, IDENTITY_PAIR};
use theta_postflop::Game;

fn turn() -> (TreeConfig, [Range; 2]) {
    let none = StreetSizes::default();
    let s = StreetSizes { bet: vec![66.0], raise: vec![], allin: true, ..Default::default() };
    let cfg = TreeConfig {
        board: parse_board("Ks7d2c4h").unwrap(),
        pot: 4400.0,
        eff_stack: 3000.0,
        cap: 2,
        sizes: [[none.clone(), s.clone(), s.clone()], [none, s.clone(), s]],
        ..Default::default()
    };
    // A narrow 4-bet pot: no hand holds a 3, 6, 8, 9, T or J.
    (cfg, [Range::parse("QQ+,AKs,AKo,A5s").unwrap(), Range::parse("QQ+,AKs,AKo").unwrap()])
}

fn build(on: bool) -> Game {
    std::env::set_var("THETA_DEAD_RIVERS", if on { "1" } else { "0" });
    let (cfg, r) = turn();
    let g = Game::with_options(cfg, [&r[0], &r[1]], BuildOptions::default()).unwrap();
    std::env::remove_var("THETA_DEAD_RIVERS");
    g
}

/// (river cards built, identity mirrors) over the tree.
fn rivers(n: &Node) -> (usize, usize) {
    match n {
        Node::Action(a) => a.children.iter().map(rivers).fold((0, 0), |x, y| (x.0 + y.0, x.1 + y.1)),
        Node::Chance(c) => {
            let ids = c.mirrors.iter().filter(|m| m.pair == IDENTITY_PAIR).count();
            (c.cards.len(), ids)
        }
        _ => (0, 0),
    }
}

/// The folded hands tell dead cards apart (results/reference_fuzz_2026-12-23, seed 31074): with the Ks on the board they
/// may hold Kc3c and not Ks3s, so with bunching the 3c and the 3s are different rivers. The merged tree gave both the 3c's.
fn bunching_builds_every_dead_river() {
    use theta_postflop::bunching::{Bunching, BunchingMethod};
    let folded = [Range::parse("K3s,76s,42s").unwrap()];
    for method in [BunchingMethod::Marginal, BunchingMethod::Separable, BunchingMethod::Exact] {
        let evs = [false, true].map(|on| {
            let mut g = build(on);
            let b = Bunching::new(&folded, &g.cfg.board, method).unwrap();
            g.set_bunching(&b).unwrap();
            for _ in 0..5 {
                g.iterate();
            }
            g.ev_fast()
        });
        for p in 0..2 {
            assert!((evs[0][p] - evs[1][p]).abs() < 1e-5 * 4400.0, "{method:?}: EV of player {p}: {} full, {} merged", evs[0][p], evs[1][p]);
        }
    }
}

#[test]
fn dead_rivers_are_lossless() {
    bunching_builds_every_dead_river();
    let mut off = build(false);
    let mut on = build(true);
    let (b_off, m_off) = rivers(&off.root);
    let (b_on, m_on) = rivers(&on.root);
    assert_eq!(m_off, 0);
    assert!(m_on > 0 && b_on + m_on == b_off, "built {b_on} + mirrors {m_on} against {b_off} cards");
    // No suit holds two turn-board cards, so every dead card but the first of its rank is a mirror: the 3, 6, 8, 9, T
    // and J (four cards each, 3 mirrors) and the board's 2, 4 and 7 (three cards left, 2 mirrors) on each river deal.
    let deals = b_off / 48;
    assert_eq!(m_on, deals * (6 * 3 + 3 * 2));
    assert!(on.is_isomorphic() && !off.is_isomorphic());
    for _ in 0..150 {
        off.iterate();
        on.iterate();
    }
    let (e_off, e_on) = (off.exploitability_fast().0, on.exploitability_fast().0);
    let pot = off.cfg.pot;
    assert!((e_off - e_on).abs() < 1e-5 * pot, "exploitability {e_off} vs {e_on}");
    let (v_off, v_on) = (off.ev_fast(), on.ev_fast());
    for p in 0..2 {
        assert!((v_off[p] - v_on[p]).abs() < 1e-5 * pot, "EV of player {p}: {} vs {}", v_off[p], v_on[p]);
    }
    // The full tree of the merged game (its rows copied to every card) gives the same answer.
    on.expand_isomorphic();
    assert!(!on.is_isomorphic());
    let e_full = on.exploitability_fast().0;
    assert!((e_full - e_on).abs() < 1e-5 * pot, "expanded {e_full} vs reduced {e_on}");
    // A lock on a river (here a dead card's own) goes on the full tree: the merged subtree stands for other cards.
    let mut locked = build(true);
    let path = "r:0:c:c:8d";
    let n_act = match locked.walk_path("r:0:c:c:8c").unwrap().node {
        Node::Action(a) => a.actions.len(),
        _ => panic!("not a decision"),
    };
    let n = locked.t.hands[0].len();
    let mut st = vec![0.0f32; n_act * n];
    st[..n].fill(1.0);
    locked.lock_strategy(path, &st, None).unwrap();
    assert!(!locked.is_isomorphic() && rivers(&locked.root).1 == 0, "a lock keeps the merged tree");
    // 16-bit storage: the same answer as its full build.
    let (mut c_off, mut c_on) = (build(false), build(true));
    c_off.set_compression(true);
    c_on.set_compression(true);
    for _ in 0..60 {
        c_off.iterate();
        c_on.iterate();
    }
    let (a, b) = (c_off.exploitability_fast().0, c_on.exploitability_fast().0);
    assert!((a - b).abs() < 1e-5 * pot, "16-bit: {a} vs {b}");
    // Off by default.
    let (cfg, r) = turn();
    let plain = Game::with_options(cfg, [&r[0], &r[1]], BuildOptions::default()).unwrap();
    assert_eq!(rivers(&plain.root).1, 0);
}

#[test]
fn merge_keeps_flush_suits_and_live_cards() {
    let c = |s: &str| parse_card(s).unwrap();
    // Turn board with two hearts: heart rivers can make a flush and stay built.
    let board = [c("Kh"), c("7h"), c("2c"), c("4d")];
    let built: Vec<u8> = ["8c", "8d", "8h", "8s", "9c", "9s"].iter().map(|s| c(s)).collect();
    let dead = (1u64 << c("8c")) | (1u64 << c("8d")) | (1u64 << c("8h")) | (1u64 << c("8s")) | (1u64 << c("9c"));
    let (kept, m) = merge_dead_rivers(&board, dead, built, vec![]);
    // 8d and 8s stand on 8c; 8h (a flush suit) and the 9s (live) stay; 9c is the only dead 9.
    assert_eq!(kept, vec![c("8c"), c("8h"), c("9c"), c("9s")]);
    assert_eq!(m, vec![Mirror { card: c("8d"), rep: 0, pair: IDENTITY_PAIR }, Mirror { card: c("8s"), rep: 0, pair: IDENTITY_PAIR }]);
    // A card a suit-isomorphism mirror stands on stays built, and old mirrors are renumbered.
    let built: Vec<u8> = ["8c", "8d", "9c"].iter().map(|s| c(s)).collect();
    let iso = vec![Mirror { card: c("9d"), rep: 2, pair: 0 }, Mirror { card: c("8h"), rep: 1, pair: 3 }];
    let (kept, m) = merge_dead_rivers(&board, dead, built, iso);
    assert_eq!(kept, vec![c("8c"), c("8d"), c("9c")]);
    assert_eq!(m.len(), 2);
}
