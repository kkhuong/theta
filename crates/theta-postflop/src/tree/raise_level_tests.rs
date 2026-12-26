//! Raise levels in the built tree (moved out of tree.rs, which is over the size limit).

use super::*;
use crate::cards::parse_board;
use crate::range::Range;

fn river(raise: Vec<f64>, reraise: Vec<Vec<f64>>, allin: bool) -> crate::Game {
    let mut cfg = TreeConfig {
        board: parse_board("Kh 7d 2c 5s 9h").unwrap(),
        pot: 100.0,
        eff_stack: 2000.0,
        cap: 6,
        ..Default::default()
    };
    for p in 0..2 {
        cfg.sizes[p][2] = StreetSizes { bet: vec![50.0], raise: raise.clone(), reraise: reraise.clone(), donk: None, allin };
    }
    let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
    crate::Game::new(cfg, [&r, &r]).unwrap()
}

/// Every decision as "path: actions", depth first: the tree's whole shape.
fn shape(n: &Node, path: &str, out: &mut Vec<String>) {
    if let Node::Action(a) = n {
        out.push(format!("{path}: {}", a.actions.iter().map(Action::token).collect::<Vec<_>>().join(" ")));
        for (act, c) in a.actions.iter().zip(&a.children) {
            shape(c, &format!("{path}{}", act.token()), out);
        }
    }
}

fn shape_of(g: &crate::Game) -> Vec<String> {
    let mut v = vec![];
    shape(&g.root, "", &mut v);
    v
}

/// The safe reference: before raise levels, one list served every level. Giving every level that same list
/// explicitly, or repeating it at any depth, must build exactly the old tree.
#[test]
fn same_list_at_every_level_is_the_old_tree() {
    let old = shape_of(&river(vec![100.0], vec![], true));
    assert!(old.len() > 10);
    for reraise in [vec![vec![100.0]], vec![vec![100.0], vec![100.0]], vec![vec![100.0]; 5]] {
        assert_eq!(shape_of(&river(vec![100.0], reraise, true)), old);
    }
    let old = shape_of(&river(vec![50.0, 100.0], vec![], false));
    assert_eq!(shape_of(&river(vec![50.0, 100.0], vec![vec![50.0, 100.0]; 3], false)), old);
}

#[test]
fn each_level_uses_its_own_sizes_and_the_last_repeats() {
    // Level 1 raises 100%, level 2 raises 50%, level 3 and deeper only all-in.
    let g = river(vec![100.0], vec![vec![50.0], vec![]], true);
    let node = |path: &[usize]| -> Vec<Action> {
        let mut n = &g.root;
        for &i in path {
            let Node::Action(a) = n else { panic!() };
            n = &a.children[i];
        }
        let Node::Action(a) = n else { panic!() };
        a.actions.to_vec()
    };
    // OOP bets 50 into 100.
    assert_eq!(node(&[]), vec![Action::Check, Action::Bet(50.0), Action::Bet(2000.0)]);
    // IP raises 100% of the pot after calling (200): to 250.
    assert_eq!(node(&[1]), vec![Action::Fold, Action::Call, Action::Bet(250.0), Action::Bet(2000.0)]);
    // OOP re-raises 50% of 600 (100 + 250 + 250): to 550.
    assert_eq!(node(&[1, 2]), vec![Action::Fold, Action::Call, Action::Bet(550.0), Action::Bet(2000.0)]);
    // Level 3: all-in only; level 4 (after a fold-free all-in nothing is left) is not reached.
    assert_eq!(node(&[1, 2, 2]), vec![Action::Fold, Action::Call, Action::Bet(2000.0)]);
    // The IP side of the same street: OOP checks, IP bets 50, OOP raises (level 1) 100%.
    assert_eq!(node(&[0, 1]), vec![Action::Fold, Action::Call, Action::Bet(250.0), Action::Bet(2000.0)]);
}

fn river_commit(share: f64) -> crate::Game {
    let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s 9h").unwrap(), pot: 100.0, eff_stack: 300.0, cap: 4, ..Default::default() };
    cfg.allin_commit[2] = share;
    for p in 0..2 {
        cfg.sizes[p][2] = StreetSizes { bet: vec![50.0, 150.0], raise: vec![50.0], allin: true, ..Default::default() };
    }
    let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
    crate::Game::new(cfg, [&r, &r]).unwrap()
}

#[test]
fn allin_commit_turns_big_bets_into_all_in() {
    // Off: the old tree, unchanged; a share no size reaches: the same tree.
    let old = shape_of(&river_commit(0.0));
    assert_eq!(shape_of(&river_commit(0.99)), old);
    let g = river_commit(0.4);
    let Node::Action(a) = &g.root else { panic!() };
    // b50 puts in 50 of 300 (17 %): kept; b150 puts in 150 (50 %): all-in, kept once.
    assert_eq!(a.actions.to_vec(), vec![Action::Check, Action::Bet(50.0), Action::Bet(300.0)]);
    // Facing b50: a 50 % raise is to 150 (150 of 300 behind, 50 %): all-in.
    let Node::Action(b) = &a.children[1] else { panic!() };
    assert_eq!(b.actions.to_vec(), vec![Action::Fold, Action::Call, Action::Bet(300.0)]);
    assert!(shape_of(&g).len() < old.len());
    // Another street's share does not touch the river.
    let mut cfg = river_commit(0.0).cfg.clone();
    cfg.allin_commit = [0.4, 0.4, 0.0];
    let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
    assert_eq!(shape_of(&crate::Game::new(cfg, [&r, &r]).unwrap()), old);
}

/// The all-in rules beside a largest bet: they hold where it allows the all-in, and make nothing of a size where it does not.
#[test]
fn all_in_rules_under_a_largest_bet() {
    let bets = |stack: f64, most: Option<f64>, total: Option<f64>, threshold: f64, commit: f64| {
        let mut cfg = river_commit(commit).cfg.clone();
        (cfg.eff_stack, cfg.allin_threshold, cfg.caps.max_bet, cfg.caps.max_bet_total) = (stack, threshold, most, total);
        for p in 0..2 {
            cfg.sizes[p][2] = StreetSizes { bet: vec![50.0, 150.0], raise: vec![50.0], ..Default::default() };
        }
        let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
        let g = crate::Game::new(cfg, [&r, &r]).unwrap();
        let of = |n: &Node| {
            let Node::Action(a) = n else { panic!() };
            a.actions.iter().filter_map(|x| if let Action::Bet(t) = x { Some(*t) } else { None }).collect::<Vec<_>>()
        };
        let Node::Action(root) = &g.root else { panic!() };
        (of(&g.root), of(&root.children[1]))
    };
    // The all-in of 300 within the largest bet (or the largest total): as without one.
    let free = bets(300.0, None, None, 0.0, 0.4);
    assert_eq!(free, (vec![50.0, 300.0], vec![300.0]));
    assert_eq!(bets(300.0, Some(300.0), None, 0.0, 0.4), free);
    assert_eq!(bets(300.0, None, Some(300.0), 0.0, 0.4), free);
    // Not within it: the sizes stay. (Facing 50 the most is a raise of 200, to 250.)
    assert_eq!(bets(300.0, Some(200.0), None, 0.0, 0.4), (vec![50.0, 150.0], vec![150.0]));
    // The threshold: 150 leaves 50 behind a pot of 250, 50 of 200 leaves 150 of 150.
    let free = bets(200.0, None, None, 0.5, 0.0);
    assert_eq!(free, (vec![50.0, 200.0], vec![200.0]));
    assert_eq!(bets(200.0, Some(200.0), None, 0.5, 0.0), free);
    assert_eq!(bets(200.0, Some(160.0), None, 0.5, 0.0), (vec![50.0, 150.0], vec![200.0]));
    assert_eq!(bets(200.0, Some(120.0), None, 0.5, 0.0), (vec![50.0, 120.0], vec![150.0]));
}

#[test]
fn raise_sizes_by_level() {
    let mut s = StreetSizes { raise: vec![60.0], ..Default::default() };
    assert_eq!(s.raise_sizes(1), [60.0]);
    assert_eq!(s.raise_sizes(7), [60.0]);
    s.set_raise_level(3, vec![25.0]);
    // Level 2 kept what it had (60), level 3 and deeper 25.
    assert_eq!(s.reraise, vec![vec![60.0], vec![25.0]]);
    assert_eq!((s.raise_sizes(2), s.raise_sizes(3), s.raise_sizes(9)), (&[60.0][..], &[25.0][..], &[25.0][..]));
    s.set_raise_level(2, vec![]);
    assert_eq!((s.raise_sizes(1), s.raise_sizes(2), s.raise_sizes(4)), (&[60.0][..], &[][..], &[25.0][..]));
    s.set_raise_level(1, vec![33.0]);
    assert_eq!(s.raise_sizes(1), [33.0]);
    assert_eq!(s.raise_sizes(2), [] as [f64; 0]);
}

/// `Live::gather` keeps the kept hands of every action row in order and `spread` puts them back in place with the
/// left-out hands zeroed, on random lists (first, last, adjacent and no blocked hands).
#[test]
fn live_gather_and_spread_are_inverse() {
    let mut z = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = |m: u64| {
        z ^= z << 13;
        z ^= z >> 7;
        z ^= z << 17;
        z % m
    };
    for case in 0..600 {
        let n = 1 + rnd(if case % 3 == 0 { 700 } else { 40 }) as usize;
        let acts = 1 + rnd(5) as usize;
        let mut blocked: Vec<u16> = (0..n as u16).filter(|_| rnd(4) == 0).collect();
        if case % 7 == 0 {
            blocked = vec![0, (n - 1) as u16];
            blocked.dedup();
        }
        if blocked.len() == n {
            blocked.pop();
        }
        if blocked.is_empty() {
            continue;
        }
        let live = Live { n, blocked: blocked.clone().into() };
        let full: Vec<u32> = (0..(acts * n) as u32).map(|x| x + 1).collect();
        let mut kept = vec![0u32; acts * live.kept()];
        live.gather(&full, &mut kept);
        let want: Vec<u32> = full.iter().enumerate().filter(|(i, _)| !blocked.contains(&((i % n) as u16))).map(|(_, &x)| x).collect();
        assert_eq!(kept, want);
        let mut buf = vec![7u32; acts * n];
        buf[..kept.len()].copy_from_slice(&kept);
        live.spread(&mut buf, 0);
        let back: Vec<u32> = full.iter().enumerate().map(|(i, &x)| if blocked.contains(&((i % n) as u16)) { 0 } else { x }).collect();
        assert_eq!(buf, back, "n {n} acts {acts} blocked {blocked:?}");
        // The fast gather against the plain one.
        let mut kept_ref = vec![0u32; acts * live.kept()];
        live.gather_ref(&full, &mut kept_ref);
        assert_eq!(kept, kept_ref);
        // decode_spread against decode_words then spread, on random codes (an odd stored count too).
        let stored = acts * live.kept();
        let codes: Vec<u8> = (0..stored).map(|_| rnd(256) as u8).collect();
        let mut w = vec![0i16; crate::fp8::words(stored)];
        crate::fp8::pack(&codes, &mut w);
        let scale = 0.37 + rnd(1000) as f32;
        let mut want = vec![9.0f32; acts * n];
        crate::fp8::decode_words(&w, scale, &mut want[..stored]);
        live.spread(&mut want, 0.0);
        let mut got = vec![9.0f32; acts * n];
        live.decode_spread(&w, scale, &mut got);
        assert!(got.iter().zip(&want).all(|(a, b)| a.to_bits() == b.to_bits()), "n {n} acts {acts} blocked {blocked:?}");
    }
}
