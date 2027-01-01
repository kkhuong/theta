//! Dead-card rivers (`tree::Builder::dead_rivers`, on by default, `THETA_DEAD_RIVERS=0` off; results/speed_exp_2026-12-22): rivers of one
//! rank that no hand of either range holds, in suits that cannot make a flush, are built once. The answer must be the
//! one of the full build: the same exploitability, EVs and strategies (up to the order of a few f64 sums).
//!
//! Every game here forces the merge on or off (`Game::with_dead_rivers`); the environment switch is tested in tests/dead_rivers_default.rs.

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
    let (cfg, r) = turn();
    Game::with_dead_rivers(cfg, [&r[0], &r[1]], BuildOptions::default(), on).unwrap()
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
    // On by default (tests/dead_rivers_default.rs reads the environment switch in its own process).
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

/// `turn()`'s spot built by `Game::with_dead_rivers` (no environment variable): isomorphic, the merge on or off.
fn built(board: &str, dead: bool) -> Game {
    let (mut cfg, r) = turn();
    cfg.board = parse_board(board).unwrap();
    Game::with_dead_rivers(cfg, [&r[0], &r[1]], BuildOptions::default(), dead).unwrap()
}

/// (suit-swap mirrors, identity mirrors) over the tree.
fn mirror_kinds(n: &Node) -> (usize, usize) {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .map(mirror_kinds)
            .fold((0, 0), |x, y| (x.0 + y.0, x.1 + y.1)),
        Node::Chance(c) => {
            let ids = c.mirrors.iter().filter(|m| m.pair == IDENTITY_PAIR).count();
            c.built_children()
                .iter()
                .map(mirror_kinds)
                .fold((c.mirrors.len() - ids, ids), |x, y| (x.0 + y.0, x.1 + y.1))
        }
        _ => (0, 0),
    }
}

/// On top of suit isomorphism: a turn with three spades and a diamond (both kinds of mirror: clubs and hearts swap,
/// and dead rivers of other suits merge by the identity) and a two-tone rainbow-river turn (two spades): spade rivers
/// can make a flush and stay built; both give the full (non-isomorphic) build's answer.
#[test]
fn dead_rivers_compose_with_suit_isomorphism() {
    for board in ["Ks7s2s4d", "Ks7s2c4h"] {
        let mut on = built(board, true);
        let (swaps, ids) = mirror_kinds(&on.root);
        assert!(ids > 0, "{board}: no dead-card river");
        if board == "Ks7s2s4d" {
            assert!(swaps > 0, "{board}: no suit-swap mirror");
        }
        // Spade rivers stay built on the two-tone turn: no identity mirror stands for a spade.
        fn no_spade(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.children.iter().all(no_spade),
                Node::Chance(c) => {
                    c.mirrors
                        .iter()
                        .all(|m| m.pair != IDENTITY_PAIR || m.card & 3 != 3)
                        && c.built_children().iter().all(no_spade)
                }
                _ => true,
            }
        }
        assert!(no_spade(&on.root), "{board}: a spade river was merged");
        let (cfg, r) = {
            let (mut cfg, r) = turn();
            cfg.board = parse_board(board).unwrap();
            (cfg, r)
        };
        let mut full = Game::new(cfg, [&r[0], &r[1]]).unwrap();
        for _ in 0..100 {
            on.iterate();
            full.iterate();
        }
        let pot = full.cfg.pot;
        let (a, b) = (on.exploitability_fast().0, full.exploitability_fast().0);
        assert!(
            (a - b).abs() < 1e-5 * pot,
            "{board}: merged {a} vs full {b}"
        );
        let (va, vb) = (on.ev_fast(), full.ev_fast());
        assert!(
            (0..2).all(|p| (va[p] - vb[p]).abs() < 1e-5 * pot),
            "{board}: EV {va:?} vs {vb:?}"
        );
    }
}

/// Nodelocks on a merged game. Above the river deals (the turn's first decision) the merge stays (every merged river
/// is reached from the same turn decision); on a river the rivers are built one by one first
/// (`Game::unmerge_dead_rivers`). Either way the answer is the unmerged game's with the same lock. (A rainbow turn: no
/// suit swap, so an asymmetric lock row does not expand the tree for suit isomorphism's sake.)
#[test]
fn dead_rivers_with_a_nodelock() {
    let lock = |g: &mut Game, path: &str| {
        let (p, st) = g.strategy_at(path).unwrap();
        let n = g.t.hands[p].len();
        // A mixed row per hand (normalised by `lock_strategy`).
        let row: Vec<f32> = (0..st.len())
            .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
            .collect();
        g.lock_strategy(path, &row, None).unwrap();
    };
    for (path, kept) in [("r:0", true), ("r:0:c:c:8c", false)] {
        let mut on = built("Ks7d2c4h", true);
        let mut off = built("Ks7d2c4h", false);
        lock(&mut on, path);
        lock(&mut off, path);
        assert_eq!(on.has_dead_rivers(), kept, "{path}: the merge kept");
        for _ in 0..100 {
            on.iterate();
            off.iterate();
        }
        let pot = on.cfg.pot;
        let (a, b) = (on.exploitability_fast().0, off.exploitability_fast().0);
        assert!(
            (a - b).abs() < 1e-5 * pot,
            "{path}: merged {a} vs unmerged {b}"
        );
        let (va, vb) = (on.ev_fast(), off.ev_fast());
        assert!(
            (0..2).all(|p| (va[p] - vb[p]).abs() < 1e-5 * pot),
            "{path}: EV {va:?} vs {vb:?}"
        );
    }
}

/// theta's native save of a merged game: the meta says `dead_rivers`, the file opens into a merged game of the same
/// settings with the same numbers (bit for bit), and a game built without the merge refuses it with the reason (and
/// the reverse). A save without the merge says so; a file from before 2026-12-25 has no such key then, which means the same.
#[test]
fn dead_rivers_native_save_round_trip() {
    use theta_postflop::save;
    let mut g = built("Ks7s2s4d", true);
    for _ in 0..40 {
        g.iterate();
    }
    let mut file = std::io::Cursor::new(Vec::new());
    save::save(&g, "{}", &mut file, save::Options::default()).unwrap();
    file.set_position(0);
    assert!(save::Index::read(&mut file).unwrap().dead_rivers());
    let mut fresh = built("Ks7s2s4d", true);
    file.set_position(0);
    save::install(&mut fresh, &mut file).unwrap();
    assert!(fresh.has_dead_rivers());
    assert_eq!(
        fresh.exploitability_fast().0.to_bits(),
        g.exploitability_fast().0.to_bits()
    );
    assert_eq!(
        fresh.ev_fast().map(f64::to_bits),
        g.ev_fast().map(f64::to_bits)
    );
    file.set_position(0);
    let e = save::install(&mut built("Ks7s2s4d", false), &mut file)
        .map(|_| ())
        .expect_err("an unmerged game took a merged file");
    assert!(e.to_string().contains("dead-card rivers on"), "{e}");
    // A save without the merge: named too, and a merged game refuses it.
    let off = built("Ks7s2s4d", false);
    let mut file = std::io::Cursor::new(Vec::new());
    save::save(&off, "{}", &mut file, save::Options::default()).unwrap();
    file.set_position(0);
    let mut index = save::Index::read(&mut file).unwrap();
    assert!(!index.dead_rivers() && index.meta["dead_rivers"] == false);
    // As an older file has it.
    index.meta.as_object_mut().unwrap().remove("dead_rivers");
    assert!(!index.dead_rivers());
    file.set_position(0);
    let e = save::install(&mut built("Ks7s2s4d", true), &mut file)
        .map(|_| ())
        .expect_err("a merged game took an unmerged file");
    assert!(e.to_string().contains("dead-card rivers off"), "{e}");
}

/// The bunching effect weights each terminal by the folded players' chance of holding none of its cards, so two dead
/// rivers of one rank are not alike under it (8c and 8d against a board with a club and a diamond: the folded ranges'
/// card removal differs). `set_bunching` on a merged game builds the rivers one by one first, keeping the suit
/// isomorphism (`Game::unmerge_dead_rivers`); the answer is then the unmerged game's with the same bunching. (Before
/// 2026-12-23 the merge stayed: 0.02 % of the pot off in EV on Ks7d2c4h.)
#[test]
fn dead_rivers_with_the_bunching_effect() {
    use theta_postflop::bunching::{Bunching, BunchingMethod};
    let folds: Vec<Range> = [
        "22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+",
        "55+,A8s+,KTs+,QJs,AJo+,KQo",
    ]
    .iter()
    .map(|r| Range::parse(r).unwrap())
    .collect();
    for (board, method) in [
        ("Ks7d2c4h", BunchingMethod::Separable),
        ("Ks7d2c4h", BunchingMethod::Exact),
        ("Ks7s2s4d", BunchingMethod::Separable),
    ] {
        let mut on = built(board, true);
        let mut off = built(board, false);
        let b = Bunching::new(&folds, &on.cfg.board, method).unwrap();
        on.set_bunching(&b).unwrap();
        off.set_bunching(&b).unwrap();
        let merged = on.has_dead_rivers();
        for _ in 0..100 {
            on.iterate();
            off.iterate();
        }
        let pot = on.cfg.pot;
        let (a, c) = (on.exploitability_fast().0, off.exploitability_fast().0);
        let (va, vc) = (on.ev_fast(), off.ev_fast());
        eprintln!(
            "{method:?}: merged tree kept {merged}: exploitability {a} vs {c}, EV {va:?} vs {vc:?}"
        );
        assert!(
            (a - c).abs() < 1e-5 * pot,
            "{method:?}: merged {a} vs unmerged {c}"
        );
        assert!(
            (0..2).all(|p| (va[p] - vc[p]).abs() < 1e-5 * pot),
            "{method:?}: EV {va:?} vs {vc:?}"
        );
        assert!(!merged, "{method:?}: bunching kept the merged tree");
        assert!(
            on.is_isomorphic() == off.is_isomorphic(),
            "{board} {method:?}: the suit-isomorphic mirrors are kept"
        );
        assert!(
            board != "Ks7s2s4d" || on.is_isomorphic(),
            "{board}: clubs and hearts still swap"
        );
    }
}

/// `attach_from` between a spot whose dead-card rivers a river nodelock built one by one and a fresh merged copy, and
/// the other way round. Both boards: with a suit swap (c and h on Ks7s2s4d: both sides stay reduced) and without.
#[test]
fn attachments_copy_between_merged_and_unmerged_rivers() {
    for board in ["Ks7s2s4d", "Ks7d2c4h"] {
        let make = |on: bool| {
            let (mut cfg, r) = turn();
            cfg.board = parse_board(board).unwrap();
            Game::with_dead_rivers(cfg, [&r[0], &r[1]], BuildOptions::default(), on).unwrap()
        };
        let lock = |g: &mut Game, path: &str| {
            let (p, st) = g.strategy_at(path).unwrap();
            let n = g.t.hands[p].len();
            let row: Vec<f32> = (0..st.len())
                .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
                .collect();
            g.lock_strategy(path, &row, None).unwrap();
        };
        // A lock on a river: the locked spot is unmerged, the fresh copy merged.
        // A lock on the turn: the locked spot stays merged, the copy was built without the merge.
        for (path, copy_on) in [("r:0:c:c:8c", true), ("r:0", false)] {
            let mut from = make(true);
            assert!(rivers(&from.root).1 > 0);
            lock(&mut from, path);
            let mut to = make(copy_on);
            to.attach_from(&from)
                .unwrap_or_else(|e| panic!("{board} {path}: {e}"));
            assert_eq!(
                from.strategy_at(path).unwrap(),
                to.strategy_at(path).unwrap(),
                "{board} {path}: the lock"
            );
            for _ in 0..40 {
                from.iterate();
                to.iterate();
            }
            let (a, b) = (from.exploitability_fast().0, to.exploitability_fast().0);
            assert!(
                (a - b).abs() < 1e-5 * from.cfg.pot,
                "{board} {path}: exploitability {a} against {b}"
            );
            let (va, vb) = (from.ev_fast(), to.ev_fast());
            assert!(
                (0..2).all(|p| (va[p] - vb[p]).abs() < 1e-5 * from.cfg.pot),
                "{board} {path}: {va:?} against {vb:?}"
            );
        }
    }
}

/// `turn()`'s ranges on `board` with these river bet sizes, pot and river all-in; dead-card rivers merged or not.
fn spot(board: &str, river: &[f64], allin: bool, pot: f64, dead: bool) -> Game {
    let (mut cfg, r) = turn();
    cfg.board = parse_board(board).unwrap();
    cfg.pot = pot;
    for p in 0..2 {
        cfg.sizes[p][2].bet = river.to_vec();
        cfg.sizes[p][2].allin = allin;
    }
    Game::with_dead_rivers(cfg, [&r[0], &r[1]], BuildOptions::default(), dead).unwrap()
}

/// A mixed nodelock of the whole range at `path`.
fn lock_mixed(g: &mut Game, path: &str) {
    let (p, st) = g.strategy_at(path).unwrap();
    let n = g.t.hands[p].len();
    let row: Vec<f32> = (0..st.len())
        .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
        .collect();
    g.lock_strategy(path, &row, None).unwrap();
}

/// `attach_from` takes the same tree only, whichever side has its dead-card rivers merged. (Until 2026-12-24 a merged
/// source and an unmerged receiver were not compared below the river deal: other river sizes, no river all-in and even
/// another turn card were accepted.) A refusal leaves the receiver's own attachments.
#[test]
fn attach_from_refuses_another_tree_merged_or_not() {
    let same = |dead| spot("Ks7d2c4h", &[66.0], true, 4400.0, dead);
    type Make<'a> = &'a dyn Fn(bool) -> Game;
    let others: [(&str, Make); 6] = [
        ("river sizes", &|d| {
            spot("Ks7d2c4h", &[33.0], true, 4400.0, d)
        }),
        ("one river size more", &|d| {
            spot("Ks7d2c4h", &[33.0, 66.0], true, 4400.0, d)
        }),
        ("no river all-in", &|d| {
            spot("Ks7d2c4h", &[66.0], false, 4400.0, d)
        }),
        ("another turn card", &|d| {
            spot("Ks7d2c5h", &[66.0], true, 4400.0, d)
        }),
        ("another pot", &|d| {
            spot("Ks7d2c4h", &[66.0], true, 4000.0, d)
        }),
        ("other ranges", &|d| {
            let (cfg, r) = turn();
            let wider = Range::parse("QQ+,AKs,AKo,A5s,JTs").unwrap();
            Game::with_dead_rivers(cfg, [&wider, &r[1]], BuildOptions::default(), d).unwrap()
        }),
    ];
    let (mut accepted, mut changed) = (vec![], vec![]);
    for from_dead in [true, false] {
        for to_dead in [true, false] {
            let from = same(from_dead);
            let mut to = same(to_dead);
            to.attach_from(&from)
                .unwrap_or_else(|e| panic!("equal trees, {from_dead} to {to_dead}: {e}"));
            for (what, make) in &others {
                let mut to = make(to_dead);
                lock_mixed(&mut to, "r:0");
                let case = format!("{what}, merged {from_dead} to merged {to_dead}");
                if to.attach_from(&from).is_ok() {
                    accepted.push(case);
                } else if to.strategy_locks().len() != 1 {
                    changed.push(case);
                }
            }
        }
    }
    assert!(accepted.is_empty(), "accepted: {accepted:#?}");
    assert!(
        changed.is_empty(),
        "the receiver's lock is gone: {changed:#?}"
    );
    // A river spot has no deal to compare: the board itself.
    let from = spot("Ks7d2c4h8s", &[66.0], true, 4400.0, true);
    let mut to = spot("Ks7d2c4h9s", &[66.0], true, 4400.0, true);
    assert!(to.attach_from(&from).is_err(), "another river card");
}

/// After `attach_from` the receiver has the source's attachments and nothing else: its own nodelock on a river goes,
/// whichever side is merged. (Until 2026-12-24 it stayed when the source's rivers were merged.)
#[test]
fn attach_from_drops_the_receivers_own_attachments() {
    for board in ["Ks7d2c4h", "Ks7s2s4d"] {
        for from_dead in [true, false] {
            for source_lock in [None, Some("r:0"), Some("r:0:c:c:8d")] {
                let mut from = built(board, from_dead);
                if let Some(path) = source_lock {
                    lock_mixed(&mut from, path);
                }
                let mut to = built(board, true);
                lock_mixed(&mut to, "r:0:c:c:8c");
                to.set_incentives("r:0:c:c:Jh", Some(vec![5.0, 0.0, 0.0]))
                    .unwrap();
                to.attach_from(&from).unwrap();
                let case = format!("{board}, merged {from_dead}, source lock {source_lock:?}");
                // A lock on the full tree, a reduced one's on each card it stands for: compared on the full tree.
                from.expand_isomorphic();
                to.expand_isomorphic();
                assert_eq!(to.strategy_locks(), from.strategy_locks(), "{case}");
                let Node::Action(a) = to.walk_path("r:0:c:c:Jh").unwrap().node else {
                    panic!("not a decision")
                };
                assert!(a.incentives().is_none(), "{case}: incentives stay");
            }
        }
    }
}

/// Every decision's regrets, in tree order.
fn regrets(n: &Node, out: &mut Vec<f32>) {
    match n {
        Node::Action(a) => {
            out.extend_from_slice(&a.regrets);
            a.children.iter().for_each(|c| regrets(c, out));
        }
        Node::Chance(c) => c.built_children().iter().for_each(|c| regrets(c, out)),
        _ => {}
    }
}

/// The head start of an edited spot (`warm::carry`) and `warm::transfer` read a merged or suit-isomorphic old tree
/// through its mirrors, with each mirror's hands: every decision starts from the numbers the old tree gives once it is
/// built card by card. (Until 2026-12-24 the rivers merged in the old tree alone started cold: 424 of 568 decisions
/// carried on Ks7s2s4d.) Both kinds of mirror on a turn; on the flops a swap on the turn, then
/// a second one (Ks7s2s) or a merged river (Ks7s2c) below it.
#[test]
fn head_starts_read_a_reduced_tree_through_its_mirrors() {
    use theta_postflop::warm::{carry, transfer, WarmOptions, EDIT_CLOCK};
    let narrow = |board: &str, iso: bool, dead: bool| {
        let (mut cfg, _) = turn();
        cfg.board = parse_board(board).unwrap();
        let r = [
            Range::parse("AA,KK,AKs").unwrap(),
            Range::parse("KK,QQ,AKs").unwrap(),
        ];
        let opts = BuildOptions {
            compressed: false,
            isomorphic: iso,
        };
        Game::with_dead_rivers(cfg, [&r[0], &r[1]], opts, dead).unwrap()
    };
    let solved = |board: &str| {
        let mut g = narrow(board, true, true);
        for _ in 0..30 {
            g.iterate();
        }
        g
    };
    // (board, suit-swap mirrors, dead-card rivers)
    for (board, has_swaps, has_dead) in [
        ("Ks7s2s4d", true, true),
        ("Ks7d2c4h", false, true),
        ("Ks7s2s", true, false),
        ("Ks7s2c", true, true),
    ] {
        let (swaps, ids) = mirror_kinds(&solved(board).root);
        assert_eq!(
            (swaps > 0, ids > 0),
            (has_swaps, has_dead),
            "{board}: {swaps} swaps, {ids} merged"
        );
        for (iso, dead) in [(true, true), (true, false), (false, false)] {
            for whole_solve in [false, true] {
                let run = |old: &mut Game| {
                    let mut new = narrow(board, iso, dead);
                    let r = if whole_solve {
                        let opts = WarmOptions {
                            sums: true,
                            ..Default::default()
                        };
                        transfer(old, &mut new, &opts).unwrap()
                    } else {
                        carry(old, &mut new, EDIT_CLOCK).unwrap()
                    };
                    let case = format!("{board} into isomorphic {iso} merged {dead}");
                    assert_eq!(r.mapped, r.decisions, "{case}: decisions left cold");
                    let mut rows = vec![];
                    regrets(&new.root, &mut rows);
                    assert!(rows.iter().any(|&x| x != 0.0));
                    (case, rows)
                };
                let (case, got) = run(&mut solved(board));
                let mut full = solved(board);
                full.expand_isomorphic();
                let (_, want) = run(&mut full);
                assert!(got == want, "{case}, transfer {whole_solve}: other regrets");
            }
        }
    }
}

/// `attach_from` onto the full tree from a suit-reduced one: a player model's nodelock on a built card stands on its
/// left-out twin with the hands' suits swapped. The model plays by how many of a hand's cards match the last card's
/// suit, so a row copied without the swap is another one; the full tree locked by the model itself has the answer.
#[test]
fn a_reduced_trees_nodelocks_reach_the_left_out_cards_with_the_suits_swapped() {
    for board in ["Ks7s2c4c", "Ks7s2s4d"] {
        let make = |isomorphic| {
            let (mut cfg, r) = turn();
            cfg.board = parse_board(board).unwrap();
            let opts = BuildOptions { compressed: false, isomorphic };
            let mut g = Game::with_options(cfg, [&r[0], &r[1]], opts).unwrap();
            (0..10).for_each(|_| g.iterate());
            g
        };
        let lock = |g: &mut Game| {
            let (hands, turn_card) = (g.t.hands[0].clone(), g.cfg.board[3]);
            let model = |n: &theta_postflop::solver::model_lock::ModelNode, st: &[f32], _: &[f32]| {
                // The river card dealt on the way, else the turn card.
                let dealt = n.path.split(':').rev().find_map(|x| parse_card(x).filter(|_| x.len() == 2));
                let last = dealt.unwrap_or(turn_card);
                let same = |h: usize| [hands[h].0, hands[h].1].iter().filter(|&&c| c & 3 == last & 3).count();
                let k = hands.len();
                (Some((0..st.len()).map(|i| (1 + same(i % k) * (1 + i / k)) as f32).collect()), ())
            };
            g.lock_player_with(0, &|_| false, &model).unwrap();
        };
        let (mut reduced, mut own, mut copied) = (make(true), make(false), make(false));
        lock(&mut reduced);
        lock(&mut own);
        assert!(reduced.is_isomorphic(), "{board}: the locks fit the reduced tree");
        copied.attach_from(&reduced).unwrap();
        assert!(!own.strategy_locks().is_empty());
        assert_eq!(copied.strategy_locks(), own.strategy_locks(), "{board}");
    }
}
