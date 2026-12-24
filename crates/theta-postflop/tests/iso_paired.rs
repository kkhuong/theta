//! Suit isomorphism on paired and trips boards (the question of GTOpen PR #213, which found that
//! a pointwise board check missed these symmetries; theta's own tests). theta compares the board
//! ranks of two suits (a setwise test) at every deal, so paired-rainbow and trips flops, paired
//! and two-pair turns, and rivers after a pairing turn all get their symmetries. These tests pin
//! the counts of built turn and river cards and check that the reduced tree solves to the full
//! tree's numbers.

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

/// Check-down tree (no bets) on `board`, suit-symmetric ranges.
fn game(board: &str, isomorphic: bool, bets: bool) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, ..Default::default() };
    if bets {
        for p in 0..2 {
            cfg.sizes[p][2] = StreetSizes { bet: vec![50.0], raise: vec![], reraise: vec![], donk: None, allin: true };
        }
    }
    let r = Range::parse("AA,KK,QQ,AK,KQ,76s,65s").unwrap();
    // Suit symmetry only: the dead-card river merge (on by default) builds fewer rivers still (tests/dead_rivers.rs).
    Game::with_dead_rivers(
        cfg,
        [&r, &r],
        BuildOptions {
            compressed: false,
            isomorphic,
        },
        false,
    )
    .unwrap()
}

/// The first chance node below `n`.
fn chance(n: &Node) -> Option<&theta_postflop::tree::ChanceNode> {
    match n {
        Node::Chance(c) => Some(c),
        Node::Action(a) => a.children.iter().find_map(chance),
        _ => None,
    }
}

/// (cards built at the first deal, cards built at the deal after each of them, summed).
fn counts(g: &Game) -> (usize, usize) {
    let c = chance(&g.root).unwrap();
    let below: usize = c.children().iter().map(|n| chance(n).map_or(0, |d| d.cards.len())).sum();
    (c.cards.len(), below)
}

#[test]
fn paired_and_trips_boards_use_their_suit_symmetries() {
    // (board, built turns, built (turn, river) runouts): GTOpen's counts for the flops' own symmetry group. Until
    // 2026-12-21 theta could build fewer: it also used symmetries a turn card creates (2c on Ks7h2d with ranges
    // without deuces), which the board has but the players do not: they acted on the flop, where the suits differed.
    for (board, turns, runouts) in [("7c7dAh", 37, 1476), ("7c7d7h", 25, 744), ("7c7dAc", 36, 1429), ("Ks7h2d", 49, 2352)] {
        let (t, r) = counts(&game(board, true, false));
        println!("{board}: {t} turns, {r} runouts");
        assert_eq!(t, turns, "{board} turns");
        assert_eq!(r, runouts, "{board} runouts {r}");
    }
    // Turn roots: two pair (7c7dAhAs: swaps c-d and h-s: 2 classes per other rank, one 7, one A) and
    // trips + an ace (7c7d7hAs: S3 on c, d, h: {Xc, Xd, Xh} and Xs per other rank, 7s, one A class).
    for (board, rivers) in [("7c7dAhAs", 24), ("7c7d7hAs", 2 * 11 + 2)] {
        let (r, _) = counts(&game(board, true, false));
        println!("{board}: {r} rivers");
        assert_eq!(r, rivers, "{board} rivers");
    }
    // A solve that starts on the turn: the board is one set of cards nobody has acted on, so Ks7h2dKc has the c-s swap.
    let g = game("Ks7h2dKc", true, false);
    // {Xc, Xs}, Xh, Xd for 10 ranks; Kh, Kd; {7c, 7s}, 7d; {2c, 2s}, 2h: 36 of 48.
    assert_eq!(counts(&g).0, 36, "Ks7h2dKc rivers");
}

#[test]
fn paired_and_trips_reduced_trees_solve_like_the_full_tree() {
    for board in ["7c7dAh", "7c7d7h", "7c7dAhAs"] {
        let (mut iso, mut full) = (game(board, true, true), game(board, false, true));
        assert!(iso.is_isomorphic() && !full.is_isomorphic());
        assert!(iso.storage_bytes() < full.storage_bytes());
        for _ in 0..60 {
            iso.iterate();
            full.iterate();
        }
        let (a, b) = (iso.exploitability_fast().0, full.exploitability_fast().0);
        let (ea, eb) = (iso.ev_fast(), full.ev_fast());
        println!("{board}: storage {} vs {} bytes, exploitability {a} vs {b}, EV {ea:?} vs {eb:?}", iso.storage_bytes(), full.storage_bytes());
        assert!((a - b).abs() <= 1e-4 * full.cfg.pot, "{board}: exploitability {a} vs {b}");
        for p in 0..2 {
            assert!((ea[p] - eb[p]).abs() <= 1e-4 * full.cfg.pot, "{board}: EV {ea:?} vs {eb:?}");
            let (x, y) = (iso.hand_evs_fast(p), full.hand_evs_fast(p));
            for (u, v) in x.iter().zip(&y) {
                assert!((u - v).abs() <= 1e-3 * full.cfg.pot, "{board}: hand EV {u} vs {v}");
            }
        }
    }
}

/// The rule used until 2026-12-21: any two suits with the same ranks on the board as it lies. Twins the turn makes
/// were taken only when both ranges held no hand with the paired rank: a hand with a board card is not in the range,
/// so an A2s or 22 on Ks7h2d leaves clubs with a hand diamonds have not. A range holds a hand from any weight above
/// zero, however small; a weight of zero is no hand.
#[test]
fn only_ranges_without_the_paired_rank_change_tree() {
    let build = |extra: &str| {
        let cfg = TreeConfig { board: parse_board("Ks7h2d").unwrap(), pot: 100.0, eff_stack: 200.0, ..Default::default() };
        let r = Range::parse(&format!("AA,KK,QQ,AK,KQ,76s,65s{extra}")).unwrap();
        let ip = Range::parse("AA,KK,QQ,AK,KQ,76s,65s").unwrap();
        Game::with_dead_rivers(
            cfg,
            [&r, &ip],
            BuildOptions {
                compressed: false,
                isomorphic: true,
            },
            false,
        )
        .unwrap()
    };
    // The old rule's river cards after the turn 2c: clubs and diamonds alike when the hands and weights are.
    let old_twins = |g: &Game| theta_postflop::solver::symmetric_pairs(&g.t.hands, &g.t.weights)[0];
    for (extra, twins) in [(",22", false), (",A2s:0.5", false), (",22:0.0001", false), (",22:0", true), ("", true)] {
        let g = build(extra);
        assert_eq!(old_twins(&g), twins, "hands{extra}: clubs and diamonds alike in the ranges");
        assert_eq!(counts(&g), (49, 2352), "hands{extra}: every runout is built");
    }
}
