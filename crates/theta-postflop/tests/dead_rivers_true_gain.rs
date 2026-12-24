//! Dead-card rivers judged from outside (second review, 2026-12-24): every merged pair of rivers checked against the
//! definition with a hand evaluator of its own, and merged answers written out on the full tree, decision by decision
//! through `strategy_at` (nothing of `expand_isomorphic`), whose exploitability and EVs must be the ones the merged
//! solve reports. Random menus and ranges, f32, 16-bit, low memory and compact; chip EV, rake, ICM, a nodelock. The
//! readers (node views, best responses, WHY) at every river card, merged or not.

use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{
    build_compact, build_without_sums, child_id, Node, StreetSizes, TreeConfig, IDENTITY_PAIR,
};
use theta_postflop::Game;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn of(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}
fn ids(n: &Node) -> usize {
    match n {
        Node::Action(a) => a.children.iter().map(ids).sum(),
        Node::Chance(c) => {
            c.mirrors.iter().filter(|m| m.pair == IDENTITY_PAIR).count()
                + c.built_children().iter().map(ids).sum::<usize>()
        }
        _ => 0,
    }
}
/// By the definition: no hand of either player holds either card and every pair of hands compares alike on both rivers.
fn definition(g: &Game, n: &Node, seen: &mut usize) {
    match n {
        Node::Action(a) => a.children.iter().for_each(|c| definition(g, c, seen)),
        Node::Chance(c) => {
            for m in c.mirrors.iter().filter(|m| m.pair == IDENTITY_PAIR) {
                let (x, y) = (m.card, c.cards[m.rep]);
                assert_eq!(
                    x >> 2,
                    y >> 2,
                    "{} and {} do not play alike",
                    card_str(x),
                    card_str(y)
                );
                let score = |h: (u8, u8), r: u8| {
                    let mut v: Vec<u8> = c.board.to_vec();
                    v.extend([r, h.0, h.1]);
                    brute(&v)
                };
                let mut all = vec![];
                for p in 0..2 {
                    for &h in &g.t.hands[p] {
                        assert!(h.0 != x && h.1 != x && h.0 != y && h.1 != y);
                        if c.board.iter().any(|&b| b == h.0 || b == h.1) {
                            continue;
                        }
                        all.push((score(h, x), score(h, y)));
                    }
                }
                assert!(
                    all.iter().all(|(a, b)| a == b),
                    "{} and {} do not play alike on {:?}",
                    card_str(x),
                    card_str(y),
                    c.board
                );
                *seen += 1;
            }
            c.built_children()
                .iter()
                .for_each(|k| definition(g, k, seen));
        }
        _ => {}
    }
}
/// A plain 7-card score of my own (no table): best five of seven.
fn brute(v: &[u8]) -> u64 {
    let mut best = 0;
    for i in 0..7 {
        for j in i + 1..7 {
            let f: Vec<u8> = (0..7)
                .filter(|k| *k != i && *k != j)
                .map(|k| v[k])
                .collect();
            let mut cnt = [0u64; 13];
            f.iter().for_each(|c| cnt[(c >> 2) as usize] += 1);
            let flush = f.iter().all(|c| c & 3 == f[0] & 3);
            let mut o: Vec<(u64, u64)> = (0..13)
                .filter(|&r| cnt[r] > 0)
                .map(|r| (cnt[r], r as u64))
                .collect();
            o.sort_by(|a, b| b.cmp(a));
            let mut rs: Vec<u64> = o.iter().map(|x| x.1).collect();
            rs.sort();
            let st = if rs.len() == 5 && rs[4] - rs[0] == 4 {
                Some(rs[4])
            } else if rs == [0, 1, 2, 3, 12] {
                Some(3)
            } else {
                None
            };
            let kind: Vec<u64> = o.iter().map(|x| x.0).collect();
            let cat = match (flush, st, kind.as_slice()) {
                (true, Some(_), _) => 8,
                (_, _, [4, 1]) => 7,
                (_, _, [3, 2]) => 6,
                (true, ..) => 5,
                (_, Some(_), _) => 4,
                (_, _, [3, ..]) => 3,
                (_, _, [2, 2, 1]) => 2,
                (_, _, [2, ..]) => 1,
                _ => 0,
            };
            let tail = if let Some(h) = st {
                h
            } else {
                o.iter().fold(0, |a, x| a * 13 + x.1)
            };
            best = best.max(cat << 32 | tail);
        }
    }
    best
}
/// Writes the answer of `from` in `full`'s strategy sums, path by path (nothing of `expand`).
fn write_out(full: &mut Game, from: &Game) -> usize {
    fn go(n: &mut Node, path: String, from: &Game, k: &mut usize) {
        match n {
            Node::Action(a) => {
                let (p, st) = from.strategy_at(&path).unwrap();
                assert_eq!(p, a.player);
                a.strat_sum.copy_from_slice(&st);
                *k += 1;
                let inv = a.invested;
                for c in a.children.iter_mut() {
                    let q = format!("{path}:{}", child_id(inv, c));
                    go(c, q, from, k);
                }
            }
            Node::Chance(c) => {
                let cards = c.cards.clone();
                for (c, &x) in c.children_mut().iter_mut().zip(cards.iter()) {
                    go(c, format!("{path}:{}", card_str(x)), from, k);
                }
            }
            _ => {}
        }
    }
    let mut k = 0;
    go(&mut full.root, "r:0".into(), from, &mut k);
    k
}
const RANGES: [&str; 8] = [
    "QQ+,AKs,AKo,A5s",
    "QQ+,AKs,AKo",
    "TT+,AQs+,AQo+,KQs",
    "99+,AJs+,AJo+,KQs,KQo",
    "22,55,AA,A2s",
    "JTs,T9s,AA",
    "KK,AcKc,AdKd,QhJh",
    "AA:0.5,KK,QQ:0.25,AKs,76s",
];
fn cfg(r: &mut Rng, board: &str) -> TreeConfig {
    let flop = parse_board(board).unwrap().len() == 3;
    let mut c = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0 + 500.0 * r.of(6) as f64,
        eff_stack: 1500.0 + 500.0 * r.of(5) as f64,
        cap: 2 + r.of(2) as u32,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            let bet = if flop && st == 0 {
                vec![]
            } else {
                vec![[33.0, 66.0, 125.0][r.of(3)]]
            };
            c.sizes[p][st] = StreetSizes {
                bet,
                raise: if !flop && r.of(2) == 0 {
                    vec![60.0]
                } else {
                    vec![]
                },
                allin: !flop || st == 2,
                ..Default::default()
            };
        }
    }
    c
}
fn extras(g: &mut Game, kind: usize, start: f64) {
    match kind {
        1 => {
            g.rake_fraction = 0.05;
            g.rake_cap = 100.0;
        }
        2 => g
            .set_icm(
                [start + 500.0, start],
                &[4000.0, 900.0],
                &[50.0, 30.0, 20.0],
            )
            .unwrap(),
        3 => {
            // nodelock at the root, hand by hand
            let (p, st) = g.strategy_at("r:0").unwrap();
            let n = g.t.hands[p].len();
            let row: Vec<f32> = (0..st.len())
                .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
                .collect();
            g.lock_strategy("r:0", &row, None).unwrap();
        }
        _ => {}
    }
}
fn run(boards: &[&str], seeds: usize, iters: u32) {
    let mut worst = (0.0f64, String::new());
    let mut merged_cases = 0;
    for (bi, board) in boards.iter().enumerate() {
        for seed in 0..seeds {
            let mut r = Rng(0x9e37_79b9 ^ ((bi as u64 + 1) << 20) ^ ((seed as u64 + 1) * 7919));
            for _ in 0..8 {
                r.next();
            }
            let c = cfg(&mut r, board);
            let rg = [
                Range::parse(RANGES[r.of(8)]).unwrap(),
                Range::parse(RANGES[r.of(8)]).unwrap(),
            ];
            let storage = seed % 4;
            let kind = (seed / 4 + bi) % 4;
            let opts = BuildOptions {
                compressed: storage == 1,
                isomorphic: true,
            };
            let mk = || Game::with_dead_rivers(c.clone(), [&rg[0], &rg[1]], opts, true).unwrap();
            let mut g = match storage {
                2 => {
                    let mut g = build_without_sums(mk);
                    g.set_kernel_options(KernelOptions {
                        variant: CfrVariant::DcfrPlus,
                        prune: None,
                        last_iterate: true,
                    });
                    g
                }
                3 => {
                    let mut g = build_compact(mk);
                    g.set_kernel_options(KernelOptions {
                        variant: CfrVariant::DcfrPlus,
                        prune: None,
                        last_iterate: true,
                    });
                    g
                }
                _ => mk(),
            };
            let kind = if kind == 3 && storage != 0 { 0 } else { kind };
            extras(&mut g, kind, c.eff_stack);
            let m = ids(&g.root);
            if storage != 3 {
                let mut s = 0;
                definition(&g, &g.root, &mut s);
                assert_eq!(s, m);
            } else {
                assert_eq!(m, 0, "compact merges nothing");
            }
            merged_cases += (m > 0) as usize;
            for _ in 0..iters {
                g.iterate();
            }
            let (e, v) = (g.exploitability_fast().0, g.ev_fast());
            let mut full = Game::new(c.clone(), [&rg[0], &rg[1]]).unwrap();
            extras(&mut full, if kind == 3 { 0 } else { kind }, c.eff_stack);
            write_out(&mut full, &g);
            // A nodelock frees nobody else's best response, but its own player may not deviate: the same lock there.
            if kind == 3 {
                extras(&mut full, 3, c.eff_stack);
            }
            let (ef, vf) = (full.exploitability_fast().0, full.ev_fast());
            let ref_e = if kind == 2 || kind == 3 {
                ef
            } else {
                full.exploitability().0
            };
            let unit = if kind == 2 { 100.0 } else { c.pot };
            let gap = [
                (e - ef).abs(),
                (e - ref_e).abs(),
                (v[0] - vf[0]).abs(),
                (v[1] - vf[1]).abs(),
            ]
            .into_iter()
            .fold(0.0, f64::max)
                / unit;
            let case = format!("{board} seed {seed} storage {storage} kind {kind} mirrors {m}: {:.6} % reported, {:.6} % true", e / unit * 100.0, ef / unit * 100.0);
            println!("{case} gap {gap:.1e}");
            if gap > worst.0 {
                worst = (gap, case);
            }
        }
    }
    println!(
        "merged in {merged_cases}; worst gap {:.2e} of the pot: {}",
        worst.0, worst.1
    );
    assert!(merged_cases > 0 && worst.0 < 2e-5, "{worst:?}");
}
#[test]
fn merged_turns_report_the_full_trees_answer() {
    let boards = [
        "Ks7d2c4h", "Ks7s2c4h", "Ks7s2c4c", "Ks7s2s4d", "Ks7s2s4s", "KsKd2c4h", "7s7d7c4h",
        "Ah9h4c4h",
    ];
    run(&boards, 8, 100);
}

#[test]
fn merged_flops_report_the_full_trees_answer() {
    run(&["Ks7d2c", "Ks7s2c"], 3, 20);
}

/// The definition check sees one wrong mirror: another rank, or a suit that makes a flush.
#[test]
#[should_panic(expected = "do not play alike")]
fn one_misplaced_mirror_fails_the_definition() {
    fn plant(n: &mut Node) -> bool {
        match n {
            Node::Action(a) => a.children.iter_mut().any(plant),
            Node::Chance(c) => {
                let built = c.cards.len();
                match c.mirrors.iter_mut().find(|m| m.pair == IDENTITY_PAIR) {
                    Some(m) => m.rep = (m.rep + 1) % built,
                    None => return false,
                }
                true
            }
            _ => false,
        }
    }
    let c = cfg(&mut Rng(5), "Ks7d2c4h");
    let r = [
        Range::parse(RANGES[0]).unwrap(),
        Range::parse(RANGES[1]).unwrap(),
    ];
    let mut g = Game::with_dead_rivers(c, [&r[0], &r[1]], BuildOptions::default(), true).unwrap();
    assert!(plant(&mut g.root));
    definition(&g, &g.root, &mut 0);
}

/// Every reader at every river card (merged or not) and the deal above it, merged against the merged game expanded.
#[test]
fn every_reader_answers_at_a_merged_river() {
    for board in ["Ks7d2c4h", "Ks7s2s4d", "Ks7s2c4h"] {
        let mut r = Rng(77);
        let c = cfg(&mut r, board);
        let rg = [
            Range::parse(RANGES[0]).unwrap(),
            Range::parse(RANGES[3]).unwrap(),
        ];
        let mk = || {
            let mut g =
                Game::with_dead_rivers(c.clone(), [&rg[0], &rg[1]], BuildOptions::default(), true)
                    .unwrap();
            for _ in 0..80 {
                g.iterate();
            }
            g
        };
        let (g, mut full) = (mk(), mk());
        full.expand_isomorphic();
        assert!(ids(&g.root) > 0);
        // WHY groups suit twins on a reduced tree: its twin here is the same tree without the merge.
        let mut unmerged =
            Game::with_dead_rivers(c.clone(), [&rg[0], &rg[1]], BuildOptions::default(), false)
                .unwrap();
        for _ in 0..80 {
            unmerged.iterate();
        }
        fn paths(n: &Node, p: String, out: &mut Vec<String>) {
            match n {
                Node::Action(a) => {
                    out.push(p.clone());
                    for k in &a.children {
                        paths(k, format!("{p}:{}", child_id(a.invested, k)), out);
                    }
                }
                Node::Chance(c) => {
                    out.push(p.clone());
                    for (k, &x) in c.children().iter().zip(c.cards.iter()) {
                        paths(k, format!("{p}:{}", card_str(x)), out);
                    }
                }
                _ => {}
            }
        }
        let mut ps = vec![];
        paths(&full.root, "r:0".into(), &mut ps);
        let close = |a: &[f64], b: &[f64]| {
            a.iter()
                .zip(b)
                .all(|(x, y)| (x.is_nan() && y.is_nan()) || (x - y).abs() <= 1e-3 * c.pot * 1e-2)
        };
        let mut n = 0;
        for p in &ps {
            assert_eq!(
                g.children_at(p).unwrap(),
                full.children_at(p).unwrap(),
                "{p}"
            );
            assert_eq!(
                g.describe_at(p).unwrap(),
                full.describe_at(p).unwrap(),
                "{p}"
            );
            for q in 0..2 {
                for br in [false, true] {
                    let (a, b) = (
                        g.node_hand_values(p, q, br).unwrap(),
                        full.node_hand_values(p, q, br).unwrap(),
                    );
                    assert!(close(&a.0, &b.0) && close(&a.1, &b.1), "{p}");
                }
            }
            if let Ok((q, s)) = full.strategy_at(p) {
                assert_eq!(g.strategy_at(p).unwrap(), (q, s), "{p}");
                let (a, b) = (
                    g.node_best_response(p, q).unwrap(),
                    full.node_best_response(p, q).unwrap(),
                );
                assert!(a.0.iter().zip(&b.0).all(|(x, y)| close(x, y)), "{p}");
                let groups: Vec<u16> = (0..g.t.hands[1 - q].len())
                    .map(|h| (h % 3) as u16)
                    .collect();
                match (
                    g.why(p, None, None, &groups),
                    unmerged.why(p, None, None, &groups),
                ) {
                    (Ok(a), Ok(b)) => {
                        assert_eq!(
                            (a.base, a.target, a.river, a.closes),
                            (b.base, b.target, b.river, b.closes)
                        );
                        assert!(
                            close(&a.gain, &b.gain)
                                && close(&a.reach, &b.reach)
                                && close(&a.freq, &b.freq),
                            "why {p}"
                        );
                        assert!(
                            a.parts.iter().zip(&b.parts).all(|(x, y)| close(x, y)),
                            "why parts {p}"
                        );
                        for (x, y) in a.who.iter().zip(&b.who) {
                            for (x, y) in x.iter().zip(y) {
                                for gr in x.iter().chain(y.iter()).map(|z| z.0) {
                                    let v = |l: &Vec<(u16, f64)>| {
                                        l.iter().filter(|z| z.0 == gr).map(|z| z.1).sum::<f64>()
                                    };
                                    assert!(close(&[v(x)], &[v(y)]), "why who {p}");
                                }
                            }
                        }
                        n += 1;
                    }
                    (Err(a), Err(b)) => assert_eq!(a, b, "{p}"),
                    (a, b) => panic!("{p}: {:?} {:?}", a.err(), b.err()),
                }
            }
        }
        println!("{board}: {} paths, {n} whys", ps.len());
        assert!(n > 0);
    }
}
