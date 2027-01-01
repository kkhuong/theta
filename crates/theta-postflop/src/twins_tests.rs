//! The suit check (`twins.rs`, results/suit_check_2026-12-24): with suit twins set apart, by a solve whose tie is switched off or by
//! hand, a reduced game reports what its strategy gives up with every suit written out (`expand_isomorphic`), in every storage, under
//! every payout and bunching method; with twins equal it reads the twins' rows as before; and wrong tables are refused.
use std::sync::atomic::AtomicU64;

use crate::bunching::{BoardWeights, Bunching, BunchingMethod};
use crate::cards::{card_str, parse_board, Card};
use crate::kernel::{CfrVariant, KernelOptions};
use crate::range::Range;
use crate::solver::open_decision::PlaysOn;
use crate::solver::BuildOptions;
use crate::tree::{build_compact, build_without_sums, live_pairs, pair_suits, swap_suits, Mirror, Node, StreetSizes, TreeConfig, IDENTITY_PAIR};
use crate::twins::{deal, left_out};
use crate::Game;
use theta_runtime::gains::Rule;

const STORAGES: [&str; 5] = ["f32", "16bit", "low_memory", "compact", "compact_avg"];
const EXTRAS: [&str; 7] = ["chips", "rake", "icm", "marginal", "separable", "exact", "nodelock"];
const TURNS: [&str; 5] = ["Ks7s2c4c", "8s6s5s2s", "KsKd2c4h", "7s7d2c2h", "AsTs6d3d"];

/// The game `mk` builds, in `storage`.
fn in_storage(storage: &str, mk: impl FnOnce() -> Game) -> Game {
    let mut g = match storage {
        "low_memory" => build_without_sums(mk),
        "compact" => build_compact(mk),
        "compact_avg" => crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, mk),
        _ => mk(),
    };
    if storage == "compact_avg" {
        g.enable_compact_sums().unwrap();
    }
    if !["f32", "16bit"].contains(&storage) {
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: storage != "compact_avg" });
    }
    g
}

fn game(board: &str, storage: &str, extra: &str, iso: bool) -> Game {
    let board = parse_board(board).unwrap();
    let flop = board.len() == 3;
    let mut cfg = TreeConfig { board, pot: 1000.0, eff_stack: 2500.0, cap: 1, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = StreetSizes { bet: vec![75.0], raise: if flop { vec![] } else { vec![60.0] }, allin: st == 2 && !flop, ..Default::default() };
        }
    }
    let r = if flop { ["AA,AKs,A5s,QJs", "KK,AQs,JTs"] } else { ["TT+,AQs+,AQo+,KQs,A5s", "99+,AJs+,KQs,AKo,87s"] }.map(|x| Range::parse(x).unwrap());
    let mk = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: storage == "16bit", isomorphic: iso }).unwrap();
    let mut g = in_storage(storage, mk);
    let bunch = |g: &mut Game, m| {
        let folds: Vec<Range> = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "22+,A8s+,KTs+,AJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let b = Bunching::new(&folds, &g.cfg.board, m).unwrap();
        g.set_bunching(&b).unwrap();
    };
    match extra {
        "rake" => (g.rake_fraction, g.rake_cap) = (0.05, 100.0),
        "icm" => g.set_icm([3000.0, 2500.0], &[4000.0, 900.0], &[50.0, 30.0, 20.0]).unwrap(),
        "marginal" => bunch(&mut g, BunchingMethod::Marginal),
        "separable" => bunch(&mut g, BunchingMethod::Separable),
        "exact" => bunch(&mut g, BunchingMethod::Exact),
        "nodelock" => {
            // By rank, so that suit twins get the same row and the tree stays reduced.
            let (p, st) = g.strategy_at("r:0").unwrap();
            let hands = g.t.hands[p].clone();
            let row: Vec<f32> = (0..st.len()).map(|k| (1 + ((hands[k % hands.len()].0 >> 2) as usize + k / hands.len()) % 4) as f32).collect();
            g.lock_strategy("r:0", &row, None).unwrap();
        }
        _ => {}
    }
    g
}

/// Sets twins apart as a careless writer would: before the river, every third hand's rows move one action on.
pub(crate) fn part(g: &mut Game) {
    fn turn<T: Copy>(row: &mut [T], k: usize) {
        if row.is_empty() {
            return;
        }
        let n = row.len() / k;
        for h in (0..n).step_by(3) {
            let first = row[h];
            (1..k).for_each(|i| row[(i - 1) * n + h] = row[i * n + h]);
            row[(k - 1) * n + h] = first;
        }
    }
    fn go(n: &mut Node) {
        match n {
            Node::Action(a) if a.board.len() < 5 => {
                let k = a.children.len();
                if a.extra.is_none() {
                    turn(&mut a.regrets, k);
                    turn(&mut a.strat_sum, k);
                    if let Some(p) = a.packed.as_deref_mut() {
                        turn(&mut p.regrets, k);
                        turn(&mut p.strat, k);
                    }
                }
                a.children.iter_mut().for_each(go);
            }
            Node::Chance(c) if c.board.len() == 3 => c.children_mut().iter_mut().for_each(go),
            _ => {}
        }
    }
    go(&mut g.root);
}

/// Everything the readers say of a game, in payoff units: the f32 walks, then the f64 ones, then the nodes `paths`.
fn readings(g: &Game, paths: &[&str]) -> Vec<(String, f64)> {
    let mut v = vec![("exploitability_fast".into(), g.exploitability_fast().0), ("exploitability".into(), g.exploitability().0)];
    for p in 0..2 {
        v.push((format!("gain of {p}"), g.exploitability_per_player()[p]));
        v.push((format!("ev_fast {p}"), g.ev_fast()[p]));
        v.push((format!("ev {p}"), g.ev()[p]));
        v.extend(g.hand_evs_fast(p).into_iter().enumerate().map(|(h, x)| (format!("hand_evs_fast {p} {h}"), x)));
        v.extend(g.hand_evs(p).into_iter().enumerate().map(|(h, x)| (format!("hand_evs {p} {h}"), x)));
        for path in paths {
            for br in [false, true] {
                let (x, w) = g.node_hand_values(path, p, br).unwrap();
                v.extend(x.into_iter().zip(w).enumerate().filter(|(_, (_, w))| *w > 1e-6).map(|(h, (x, _))| (format!("{path} {p} {h} best {br}"), x)));
            }
        }
    }
    if !g.is_compressed() && !g.is_compact() {
        v.extend(g.results_line().into_iter().enumerate().map(|(i, x)| (format!("results_line {i}"), x)));
        for path in paths {
            let (x, w, _) = g.node_ev_weight_at(path, 0).unwrap();
            v.extend(x.into_iter().zip(w).enumerate().filter(|(_, (_, w))| *w > 1e-6).map(|(h, (x, _))| (format!("{path} {h} f64"), x)));
        }
    }
    v
}

/// `g`'s readings against those of the same strategy with every suit written out. Returns (reported, true) gains in % of the pot.
fn agrees(g: &mut Game, paths: &[&str], what: &str) -> (f64, f64) {
    let unit = if g.payoff.is_some() { 100.0 } else { g.cfg.pot };
    assert!(g.is_isomorphic(), "{what}: a reduced tree");
    let said = readings(g, paths);
    g.expand_isomorphic();
    assert!(!g.is_isomorphic());
    let truly = readings(g, paths);
    assert_eq!(said.len(), truly.len());
    let (a, b) = (said[0].1 / unit * 100.0, truly[0].1 / unit * 100.0);
    for ((name, x), (_, y)) in said.iter().zip(&truly) {
        // f32 walks, the cards added in another order.
        assert!((x - y).abs() <= 2e-5 * unit, "{what}: {name} is {x}, with every suit written out {y} (gain {a:.4} % and {b:.4} % of the pot)");
    }
    (a, b)
}

/// The coordinator's natural case: nobody nudged anything, the solve alone parts the twins when they are not tied (plain DCFR, f32,
/// chip EV, AsTs6d3d, AA,AKs,AQs on both sides, pot 10, 50 behind).
#[test]
fn a_solve_without_the_tie_reports_what_it_gives_up() {
    let mut cfg = TreeConfig { board: parse_board("AsTs6d3d").unwrap(), pot: 10.0, eff_stack: 50.0, cap: 2, ..Default::default() };
    for (p, [turn, river]) in [[75.0, 75.0], [150.0, 150.0]].into_iter().enumerate() {
        cfg.sizes[p][1] = StreetSizes { bet: vec![turn], raise: vec![100.0], ..Default::default() };
        cfg.sizes[p][2] = StreetSizes { bet: vec![river], raise: vec![100.0], allin: true, ..Default::default() };
    }
    let r = Range::parse("AA,AKs,AQs").unwrap();
    // All five are in the results; two are enough for the suite.
    for storage in ["f32", "compact"] {
        let mk = || Game::with_options(cfg.clone(), [&r, &r], BuildOptions { compressed: storage == "16bit", isomorphic: true }).unwrap();
        let mut g = in_storage(storage, mk);
        g.untied = true;
        for _ in 0..2500 {
            g.iterate();
        }
        g.unshare_rivers();
        let (said, truly) = agrees(&mut g, &["r:0:c"], &format!("AsTs6d3d {storage} untied"));
        println!("natural case {storage}, 2,500 iterations untied: reported {said:.4} %, true {truly:.4} % of the pot");
        assert!(storage != "f32" || truly > 0.5, "the twins drifted apart ({truly} %)");
    }
}

/// The same in every storage, on the spot where the compact storage was caught (tests/compact_twins.rs: 0.66 % of the pot reported,
/// 2.28 % true).
#[test]
fn every_storage_without_the_tie_reports_what_it_gives_up() {
    let size = |bet: f64, raise: Vec<f64>, allin| StreetSizes { bet: vec![bet], raise, allin, ..Default::default() };
    let mut cfg = TreeConfig { board: parse_board("Ks7s2c4c").unwrap(), pot: 2000.0, eff_stack: 2000.0, cap: 2, ..Default::default() };
    cfg.sizes[0][1] = size(66.0, vec![], true);
    cfg.sizes[0][2] = size(33.0, vec![60.0], true);
    cfg.sizes[1][1] = size(125.0, vec![], true);
    cfg.sizes[1][2] = size(125.0, vec![60.0], true);
    let r = ["JTs,T9s,AA", "QQ+,AKs,AKo,A5s"].map(|x| Range::parse(x).unwrap());
    let mut drifted = 0;
    for storage in STORAGES {
        let mk = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: storage == "16bit", isomorphic: true }).unwrap();
        let mut g = in_storage(storage, mk);
        g.untied = true;
        for _ in 0..400 {
            g.iterate();
        }
        g.exploitability_fast();
        let apart = g.left_out_walks();
        drifted += usize::from(apart > 0);
        g.unshare_rivers();
        let (said, truly) = agrees(&mut g, &["r:0:c"], &format!("{storage} untied"));
        println!("{storage}, 400 iterations untied: reported {said:.4} %, true {truly:.4} % of the pot ({apart} cards walked in the check)");
    }
    assert!(drifted >= 3, "twins drift apart in most storages");
}

/// `Game::gains` says to the bit what every reader of its own says, whatever it is asked for; the left-out cards it walked.
fn gains_are_the_old_numbers(g: &Game, what: &str) -> u64 {
    let same = |x: &[f64], y: &[f64], of: &str| assert!(x.len() == y.len() && x.iter().zip(y).all(|(x, y)| x.to_bits() == y.to_bits()), "{what}, {of}: {x:?} and {y:?}");
    let all = g.gains(Rule::Worst, false);
    let (average, best) = g.exploitability_fast();
    same(&[all.average], &[average], "the average");
    same(&all.best, &best, "best responses");
    same(&all.ev, &g.ev_fast(), "EVs");
    same(&all.gain, &g.exploitability_per_player(), "gains");
    same(&[all.held().unwrap()], &[theta_runtime::gains::worst_gain(&all.gain).unwrap()], "the worst");
    (0..2).for_each(|p| same(&g.hand_evs_from(p, &all.root[p]), &g.hand_evs_fast(p), "hand EVs"));
    for evs in [false, true] {
        let x = g.gains(Rule::Average, evs);
        same(&[x.held().unwrap()], &[average], "the average alone");
        assert!(x.ev.is_empty() || (x.ev == all.ev && x.gain == all.gain && x.root == all.root), "{what}");
        assert!(!evs || x.ev.len() == 2, "{what}: EVs asked for");
    }
    all.apart
}

/// Every storage under every payout and bunching method, on turns of every kind.
#[test]
fn parted_twins_are_measured_with_every_suit_written_out() {
    let mut dead = 0;
    for (i, board) in TURNS.iter().enumerate() {
        for (j, storage) in STORAGES.iter().enumerate() {
            for (k, extra) in EXTRAS.iter().enumerate() {
                // 16-bit storage takes no nodelock. Every pair of (storage, extra) meets two boards or more.
                if (*storage == "16bit" && *extra == "nodelock") || (i + j + k) % 2 == 1 {
                    continue;
                }
                let what = format!("{board} {storage} {extra}");
                let mut g = game(board, storage, extra, true);
                dead += usize::from(g.has_dead_rivers());
                (0..10).for_each(|_| g.iterate());
                assert_eq!(gains_are_the_old_numbers(&g, &what), 0, "{what}: tied twins are read from each other");
                part(&mut g);
                assert!(gains_are_the_old_numbers(&g, &what) > 0, "{what}: parted twins are seen");
                // Compact trees share river subtrees: paths into them need them built.
                g.unshare_rivers();
                let left_out = match g.root { Node::Action(ref a) => first_left_out(&a.children[0]), _ => None }.unwrap();
                let (deep, paths) = (format!("r:0:c:c:{left_out}"), ["r:0:c"]);
                let (said, truly) = agrees(&mut g, &[paths[0], &deep], &what);
                println!("{what}\t{said:.5}\t{truly:.5}");
            }
        }
    }
    assert!(dead > 0, "dead-card rivers met");
}

fn first_left_out(n: &Node) -> Option<String> {
    match n {
        Node::Action(a) => a.children.iter().find_map(first_left_out),
        Node::Chance(c) => c.mirrors.iter().find(|m| m.pair != IDENTITY_PAIR).map(|m| card_str(m.card)),
        _ => None,
    }
}

/// Flops: a swap at the turn and another below it, three suits alike.
#[test]
fn parted_twins_on_flops() {
    for (board, storage, extra) in [
        ("Ks7s2s", "f32", "chips"),
        ("Ks7s2s", "16bit", "icm"),
        ("Ks7s2s", "compact", "chips"),
        ("7s7d5c", "low_memory", "separable"),
        ("Ks7s2c", "compact_avg", "marginal"),
        ("7s7d5c", "f32", "exact"),
        ("Ks7s2c", "f32", "nodelock"),
    ] {
        let mut g = game(board, storage, extra, true);
        (0..3).for_each(|_| g.iterate());
        g.exploitability_fast();
        assert_eq!(g.left_out_walks(), 0);
        part(&mut g);
        let (said, truly) = agrees(&mut g, &["r:0:c"], &format!("{board} {storage} {extra}"));
        println!("{board} {storage} {extra}\t{said:.5}\t{truly:.5}");
    }
}

/// Writing a solved flop out (`expand_isomorphic`) keeps every decision's average: until this test the left-out turn cards of a
/// compact_avg flop lost their turn decisions' sums and played their last iterate there.
#[test]
fn a_flop_written_out_keeps_its_averages() {
    for storage in STORAGES {
        for board in ["Ks7s2c", "7s7d5c"] {
            let mut g = game(board, storage, "chips", true);
            (0..8).for_each(|_| g.iterate());
            let (said, truly) = agrees(&mut g, &["r:0:c"], &format!("{board} {storage}, tied"));
            println!("{board} {storage} tied\t{said:.5}\t{truly:.5}");
        }
    }
}

/// `set_fast_isomorphism`: a full tree whose twin cards the walk skips.
#[test]
fn parted_twins_with_skipped_cards() {
    for board in ["Ks7s2c4c", "Ks7s2s"] {
        let mut g = game(board, "f32", "chips", false);
        g.set_fast_isomorphism(true);
        (0..5).for_each(|_| g.iterate());
        g.exploitability_fast();
        assert_eq!(g.left_out_walks(), 0);
        part(&mut g);
        let said = (g.exploitability_fast().0, g.ev_fast());
        assert!(g.left_out_walks() > 0);
        g.sync_isomorphic();
        g.set_fast_isomorphism(false);
        let truly = (g.exploitability_fast().0, g.ev_fast());
        assert!((said.0 - truly.0).abs() < 2e-2 && (said.1[0] - truly.1[0]).abs() < 2e-2, "{board}: {said:?} {truly:?}");
    }
}

/// An action's values against groups of hands with twins apart: many groups a walk give what one at a time does, and what a game with every suit
/// written out does. Tied, no left-out card is walked on its own.
#[test]
fn values_against_groups_are_measured_as_twins_play() {
    for (board, storage, extra) in [("Ks7s2c4c", "f32", "chips"), ("8s6s5s2s", "16bit", "icm"), ("7s7d2c2h", "compact", "marginal"), ("Ks7s2s", "f32", "marginal"), ("Ks7s2c4c", "skipped", "chips")] {
        let skipped = storage == "skipped";
        let solved = || {
            let mut g = game(board, if skipped { "f32" } else { storage }, extra, !skipped);
            g.set_fast_isomorphism(skipped);
            (0..5).for_each(|_| g.iterate());
            g
        };
        // By the average strategy or by the best play on, per hand dealt.
        let values = |g: &Game, path: &str, action: usize, groups: &[Vec<usize>], best: bool| -> Vec<f64> {
            let at = g.open_decision(path).unwrap();
            let nobody = vec![false; at.met.len()];
            let plays_on = if best { PlaysOn::Best { as_solved: &nobody } } else { PlaysOn::AsSolved };
            let values = at.values(&[action], groups, plays_on).unwrap();
            values.iter().flat_map(|row| row.iter().zip(&at.met).map(|(&x, met)| x as f64 / met)).collect()
        };
        let mut g = solved();
        let groups = g.open_decision("r:0").unwrap().smallest_groups();
        values(&g, "r:0", 1, &groups, false);
        assert_eq!(g.left_out_walks(), 0, "{board} {storage}: tied twins are read from each other");
        part(&mut g);
        let mut full = solved();
        part(&mut full);
        if skipped {
            full.sync_isomorphic();
            full.set_fast_isomorphism(false);
        } else {
            full.expand_isomorphic();
        }
        let unit = if g.payoff.is_some() { 100.0 } else { g.cfg.pot };
        for path in ["r:0", "r:0:c"] {
            let at = g.open_decision(path).unwrap();
            let groups = at.smallest_groups();
            for action in 0..at.actions().len() {
                let before = g.left_out_walks();
                let said = values(&g, path, action, &groups, false);
                assert!(g.left_out_walks() > before, "{board} {storage} {path}: went unnoticed");
                let one_by_one = at.values_group_by_group(&[action], &groups).unwrap().concat();
                let many = at.values(&[action], &groups, PlaysOn::AsSolved).unwrap().concat();
                assert!(many.iter().zip(&one_by_one).all(|(x, y)| (x - y).abs() < 1e-4 * unit as f32), "{board} {storage} {path}: one group at a time");
                // (A hand whose two best plays are worth the same may take another one, which pays it from other groups: the sum is the same.)
                let sums = |values: Vec<f64>| -> Vec<f64> { (0..at.met.len()).map(|h| values.iter().skip(h).step_by(at.met.len()).sum()).collect() };
                let pairs = [
                    ("as solved", said, values(&full, path, action, &groups, false)),
                    ("best", sums(values(&g, path, action, &groups, true)), sums(values(&full, path, action, &groups, true))),
                ];
                for (what, said, truly) in pairs {
                    let mut checked = 0;
                    for (x, y) in said.iter().zip(&truly).filter(|(_, y)| y.is_finite()) {
                        assert!((x - y).abs() < 1e-4 * unit, "{board} {storage} {path} {what}: {x}, with every suit written out {y}");
                        checked += 1;
                    }
                    assert!(checked > 5, "{board} {storage} {path}: {checked}");
                }
            }
        }
    }
}

/// A file whose twins differ (an old solve) shows the true number when it is opened.
#[test]
fn an_opened_file_shows_its_true_gain() {
    for storage in STORAGES {
        let mut g = game("Ks7s2c4c", storage, "chips", true);
        (0..10).for_each(|_| g.iterate());
        part(&mut g);
        g.park_last_iterate();
        let mut file = std::io::Cursor::new(Vec::new());
        crate::save::save(&g, "{}", &mut file, crate::save::Options::default()).unwrap();
        file.set_position(0);
        let mut h = game("Ks7s2c4c", storage, "chips", true);
        crate::save::install(&mut h, &mut file).unwrap();
        let said = h.exploitability_fast().0;
        assert!(h.left_out_walks() > 0, "{storage}");
        h.expand_isomorphic();
        let truly = h.exploitability_fast().0;
        assert!((said - truly).abs() < 2e-2, "{storage}: opened at {said}, truly {truly}");
    }
}

/// Rounding never sets twins apart: a solved f32 game turned into 16 bits, or its file opened in 16 bits, is still read from twins.
#[test]
fn rounding_to_16_bits_keeps_twins_together() {
    for board in ["Ks7s2c4c", "8s6s5s2s", "Ks7s2s"] {
        let mut g = game(board, "f32", "chips", true);
        (0..12).for_each(|_| g.iterate());
        let mut file = std::io::Cursor::new(Vec::new());
        crate::save::save(&g, "{}", &mut file, crate::save::Options::default()).unwrap();
        file.set_position(0);
        let mut h = game(board, "16bit", "chips", true);
        crate::save::install(&mut h, &mut file).unwrap();
        g.set_compression(true);
        for (g, what) in [(&g, "set_compression"), (&h, "an f32 file in 16 bits")] {
            g.exploitability_fast();
            assert_eq!(g.left_out_walks(), 0, "{board}: {what}");
        }
        // Parted before the rounding: still parted after it.
        let mut g = game(board, "f32", "chips", true);
        (0..12).for_each(|_| g.iterate());
        part(&mut g);
        g.set_compression(true);
        g.exploitability_fast();
        assert!(g.left_out_walks() > 0, "{board}");
    }
}

/// The rows walked again are added in the order of the cards, whatever thread walked them.
#[test]
fn parted_twins_do_not_depend_on_the_thread_count() {
    let mut g = game("8s6s5s2s", "compact", "chips", true);
    (0..5).for_each(|_| g.iterate());
    part(&mut g);
    g.unshare_rivers();
    let run = |n: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap();
        pool.install(|| readings(&g, &["r:0:c"]).into_iter().map(|(_, x)| x.to_bits()).collect::<Vec<_>>())
    };
    let one = run(1);
    assert!(one == run(4) && one == run(3));
}

/// Any number of opponents: the twin stands only while every one of them equals himself under the swap.
#[test]
fn every_opponent_is_asked() {
    let swap = [1u32, 0, 2, u32::MAX];
    let even = [0.5f32, 0.5, 0.25, 0.0];
    let left = [Mirror { card: 7, rep: 0, pair: 0 }, Mirror { card: 9, rep: 1, pair: IDENTITY_PAIR }];
    for parted in 0..5 {
        let mut reach = [even; 4];
        if parted < 4 {
            reach[parted][1] = 0.75;
        }
        let seats: Vec<&[f32]> = reach.iter().map(|r| &r[..]).collect();
        let count = AtomicU64::new(0);
        let own = left_out(&seats, |_, _| &swap, left.iter().copied(), &count, |m, r| (m.card, r.to_vec()));
        assert_eq!(count.into_inner(), u64::from(parted < 4));
        assert!(own.row(1).is_none(), "a dead-card river swaps nothing");
        match own.row(0) {
            None => assert_eq!(parted, 4),
            Some((card, r)) => {
                assert_eq!((*card, r.len()), (7, 4));
                assert_eq!(r[parted], [0.75, 0.5, 0.25, 0.0]);
            }
        }
    }
    // A hand that cannot be dealt after the swap must have no reach.
    let count = AtomicU64::new(0);
    left_out(&[&[0.5, 0.5, 0.25, 0.1]], |_, _| &swap, left.iter().copied(), &count, |_, _| ());
    assert_eq!(count.into_inner(), 1);
}

/// Wrong tables, each planted alone, are refused with a message.
#[test]
fn wrong_twins_are_refused() {
    let fresh = || game("Ks7s2c4c", "f32", "chips", true);
    fresh().verify_twins().unwrap();
    let pair = (0..6).find(|&k| fresh().t.sym[k]).unwrap();
    type Plant = Box<dyn Fn(&mut Game)>;
    fn river(g: &mut Game) -> &mut crate::tree::ChanceNode {
        fn go(n: &mut Node) -> Option<&mut crate::tree::ChanceNode> {
            match n {
                Node::Action(a) => a.children.iter_mut().find_map(go),
                Node::Chance(c) => Some(&mut **c),
                _ => None,
            }
        }
        go(&mut g.root).unwrap()
    }
    let plants: Vec<(&str, Plant, &str)> = vec![
        ("two hands' twins exchanged", Box::new(move |g| {
            let q = g.t.suit_perm[1][pair].as_mut().unwrap();
            let h = (0..q.len()).find(|&h| q[h] as usize != h).unwrap();
            q[h] = h as u32;
        }), "one for one"),
        ("a table missing", Box::new(move |g| g.t.suit_perm[0][pair] = None), "no table"),
        ("a weight", Box::new(move |g| {
            let q = g.t.suit_perm[0][pair].as_ref().unwrap();
            let h = (0..q.len()).find(|&h| q[h] as usize != h).unwrap();
            g.t.weights[0][h] *= 0.999_999;
        }), "one for one"),
        ("a swap the board does not allow", Box::new(|g| g.t.sym = [true; 6]), "starting board"),
        ("a card dealt twice", Box::new(|g| {
            let c = river(g);
            c.mirrors[0].card = c.cards[0];
        }), "twice"),
        ("a card never dealt", Box::new(|g| {
            let c = river(g);
            c.mirrors = crate::arena::Seq::default();
        }), "never gives"),
        ("a left-out card read from the wrong one", Box::new(|g| {
            let c = river(g);
            c.mirrors[0].rep += 1;
        }), "does not play like it"),
        ("a swap in place of a dead card", Box::new(|g| {
            let c = river(g);
            // The Ah for the Ad: held.
            let m = c.mirrors.iter_mut().find(|m| m.card >> 2 == 12 && m.pair != IDENTITY_PAIR).unwrap();
            m.pair = IDENTITY_PAIR;
        }), "does not play like it"),
    ];
    for (what, plant, says) in &plants {
        let mut g = fresh();
        plant(&mut g);
        let e = g.verify_twins().expect_err(what);
        assert!(e.to_string().contains(says), "{what}: {e}");
    }
    // A dead-card river some hand holds: a tree that is right for its ranges, asked with one more hand.
    let g = game("Ks7d2c4h", "f32", "chips", true);
    assert!(g.has_dead_rivers());
    g.verify_twins().unwrap();
    let mut n = &g.root;
    let c = loop {
        match n {
            Node::Action(a) => n = &a.children[0],
            Node::Chance(c) => break c,
            _ => unreachable!(),
        }
    };
    let held = |x: Card| deal(&c.board, 4, &c.cards, &c.mirrors, &g.t.sym, 1 << x);
    assert!(held(c.cards[c.mirrors[0].rep]).is_err() && held(c.mirrors[0].card).is_err());
    assert!(held(c.board[0]).is_ok());
}

/// Bunching weights that differ between twin boards are refused, for every method.
#[test]
fn wrong_bunching_twins_are_refused() {
    for (method, flop) in [("marginal", false), ("separable", false), ("exact", false), ("exact", true), ("separable", true)] {
        let mut g = game(if flop { "Ks7s2s" } else { "Ks7s2c4c" }, "f32", method, true);
        g.verify_twins().unwrap();
        let k = (0..6).find(|&k| g.t.sym[k]).unwrap();
        let (low, high) = crate::tree::SUIT_PAIRS[k];
        let root = g.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
        // A river (from the turn) or a turn whose last card has a twin.
        let card = (0..13).map(|r| r * 4 + low).find(|c| root & 1 << c == 0 && root & 1 << (c - low + high) == 0).unwrap();
        for bm in [root | 1 << card, root | 1 << (card - low + high)] {
            let mut w = std::sync::Arc::try_unwrap(g.t.bunching.take().unwrap()).ok().unwrap();
            let bits = |x: &mut f32| *x = f32::from_bits(x.to_bits() ^ 1);
            let nudge = |w: &mut BoardWeights| match w {
                BoardWeights::Separable { k, .. } => {
                    let i = k.iter().position(|&x| x != 0.0).unwrap();
                    k[i] = f64::from_bits(k[i].to_bits() ^ 1);
                }
                BoardWeights::Marginal { q, .. } => bits(q[1].iter_mut().find(|x| **x != 0.0).unwrap()),
                BoardWeights::Exact { m } | BoardWeights::ExactRiver { m, .. } => bits(m.iter_mut().find(|x| **x != 0.0).unwrap()),
            };
            nudge(w.boards.get_mut(&bm).unwrap());
            g.t.bunching = Some(std::sync::Arc::new(w));
            let e = g.verify_twins().expect_err(method);
            assert!(e.to_string().contains("bunching weights"), "{e}");
            // The same bit again: right again.
            let mut w = std::sync::Arc::try_unwrap(g.t.bunching.take().unwrap()).ok().unwrap();
            nudge(w.boards.get_mut(&bm).unwrap());
            g.t.bunching = Some(std::sync::Arc::new(w));
            g.verify_twins().unwrap();
        }
    }
}

/// What `verify_twins` costs next to the build and the bunching weights it checks (results/suit_check_2026-12-24).
#[test]
#[ignore = "a measuring run"]
fn measure_verify() {
    let ms = |f: &mut dyn FnMut()| {
        let mut v: Vec<f64> = (0..9)
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        v[4]
    };
    for (board, extra) in [("Ks7s2c4c", "chips"), ("Ks7s2s", "chips"), ("8s6s5s2s", "marginal"), ("8s6s5s2s", "separable"), ("8s6s5s2s", "exact"), ("Ks7s2s", "separable"), ("Ks7s2s", "exact")] {
        let build = ms(&mut || drop(game(board, "f32", extra, true)));
        let g = game(board, "f32", extra, true);
        let check = ms(&mut || g.verify_twins().unwrap());
        println!("{board} {extra}\tbuild {build:.2} ms\tverify {check:.3} ms\t{:.1} %", 100.0 * check / build);
    }
}

/// The first twin of every hand of `hands` under the swaps `live`, from the cards alone: the lowest place of a hand that the swaps lead to.
fn first_by_cards(hands: &[(Card, Card)], live: &[bool; 6]) -> Vec<u32> {
    let sorted = |(a, b): (Card, Card)| (a.min(b), a.max(b));
    let first = |&hand: &(Card, Card)| {
        let mut group = vec![sorted(hand)];
        let mut at = 0;
        while at < group.len() {
            for pair in (0..6).filter(|&k| live[k]).map(|k| pair_suits(k as u8)) {
                let twin = sorted((swap_suits(group[at].0, pair), swap_suits(group[at].1, pair)));
                if !group.contains(&twin) {
                    group.push(twin);
                }
            }
            at += 1;
        }
        hands.iter().position(|&h| group.contains(&sorted(h))).unwrap() as u32
    };
    hands.iter().map(first).collect()
}

/// `TwinTable` names each hand's first twin as the cards themselves do, on every texture, at every deal below it and, for the kernels' table,
/// under every set of swaps.
#[test]
fn one_table_says_who_plays_as_whom() {
    let mut met = std::collections::BTreeSet::new();
    for board in ["7c7d7h", "7s7h7d", "KsKd5h", "Kh9h5d", "Ks7d2c", "Qh7h5h", "Ks7s2c4c", "Kh9h5h2h", "Kh9h5d2d", "KsKd2c4h", "KsKd7s7d", "KcKdKhKs", "KcKd7h7s", "KcKs7d7h", "Ks9d5h2c"] {
        let root = parse_board(board).unwrap();
        let cfg = TreeConfig { board: root.clone(), pot: 1.0, eff_stack: 1.0, ..Default::default() };
        let r = ["22+,A2s+,KTs+,QJo,A5o", "TT+,AK,JTs,76s"].map(|x| Range::parse(x).unwrap());
        let g = Game::with_options(cfg, [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap();
        let twins = g.t.twins();
        let maxh = g.t.hands[0].len().max(g.t.hands[1].len()) + 3;
        let kernels = crate::solver::symmetry::orbit_table(&g, maxh);
        for p in 0..2 {
            let hands = &g.t.hands[p];
            for mask in 0..64usize {
                let live = std::array::from_fn(|k| mask >> k & 1 == 1 && g.t.suit_perm[p][k].is_some());
                let row = &kernels[(p * 64 + mask) * maxh..][..maxh];
                assert_eq!(row[..hands.len()], first_by_cards(hands, &live), "{board} player {p} swaps {mask:06b}");
                assert!((hands.len()..maxh).all(|h| row[h] == h as u32));
            }
            let mut boards = vec![root.clone()];
            for _ in root.len()..5 {
                let last = boards.clone();
                boards.extend(last.iter().flat_map(|b| (0..52).filter(|c| !b.contains(c)).map(|c| b.iter().copied().chain([c]).collect())));
            }
            // (Boards with the same suits dealt have the same twins: one of each.)
            let mut seen = std::collections::HashSet::new();
            boards.retain(|b| seen.insert((b.len(), live_pairs(&b[root.len()..], &g.t.sym))));
            for b in boards {
                let live = live_pairs(&b[root.len()..], &g.t.sym);
                met.insert(live);
                let class = twins.class(p, &live);
                assert_eq!(class.first_twins(hands.len()), first_by_cards(hands, &live), "{board} player {p} {live:?}");
                assert_eq!(twins.at(p, &b).is_some(), b.len() < 5 && live.contains(&true));
                // The mean of a group goes to all of it, and the first twin's code.
                let start: Vec<f32> = (0..2 * hands.len()).map(|i| (i as f32 * 0.7).sin() * (i % 9) as f32).collect();
                let (mut means, mut codes, first) = (start.clone(), start.clone(), first_by_cards(hands, &live));
                class.tie_mean(&mut means);
                class.tie(&mut codes);
                for (i, (m, c)) in means.iter().zip(&codes).enumerate() {
                    let (row, h) = (i / hands.len() * hands.len(), i % hands.len());
                    let group: Vec<f64> = (0..hands.len()).filter(|&x| first[x] == first[h]).map(|x| start[row + x] as f64).collect();
                    assert!((*m as f64 - group.iter().sum::<f64>() / group.len() as f64).abs() < 1e-6);
                    assert_eq!(*c, start[row + first[h] as usize]);
                }
            }
        }
    }
    // Every set that can hold together: none, one swap (six), two apart (three), three suits (four), all four.
    assert_eq!(met.len(), 15, "{met:?}");
}

/// Hands 0, 1 and 2 are twins, 3 and 4 are, 5 is alone: what one of a group lacks, all of it lacks.
#[test]
fn a_group_holds_only_whole() {
    let class = crate::twins::Class::new(&[&[1, 0, 2, 4, 3, 5], &[0, 2, 1, 3, 4, 5]]);
    let mut holds = [true, true, false, true, true, true];
    class.all_or_none(&mut holds);
    assert_eq!(holds, [false, false, false, true, true, true]);
}
