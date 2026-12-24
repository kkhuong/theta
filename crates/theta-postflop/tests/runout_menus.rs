//! Bet menus that vary by runout and line (`TreeConfig::runout`, GTO Wizard's per-runout sizes): the safety
//! layer. A tree whose rules give every runout the fixed menu must solve bit for bit like the fixed-menu tree; rules
//! change exactly the decisions they name; the count (memory estimate) matches the built tree in every storage;
//! suit isomorphism stays exact when menus differ by suit.

use theta_postflop::cards::{parse_board, parse_card};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact_with, find, Action, Builder, CompactLevers, Node, RunoutRule, RunoutSizes, StreetSizes, TreeConfig};
use theta_postflop::Game;

fn sizes(bet: &[f64], raise: &[f64]) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin: true }
}

/// A turn root (or flop root) with a turn and river menu for both players.
fn cfg(board: &str) -> TreeConfig {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 300.0, cap: 3, ..Default::default() };
    for p in 0..2 {
        cfg.sizes[p][0] = sizes(&[50.0], &[]);
        cfg.sizes[p][1] = sizes(&[50.0], &[100.0]);
        cfg.sizes[p][2] = sizes(&[33.0, 75.0], &[100.0]);
    }
    cfg
}

fn ranges() -> [Range; 2] {
    [Range::parse("AA,KK,QQ,JJ,TT,77,AK,AQ,KQ,QJ,JT,T9s,98s,87s,76s").unwrap(), Range::parse("AA,KK,QQ,99,66,AK,AJ,KJ,QT,J9s,T8s,97s,86s").unwrap()]
}

fn game(cfg: TreeConfig, iso: bool) -> Game {
    let r = ranges();
    // Without the dead-card river merge: runout rules never merge, and these tests compare trees node for node.
    Game::with_dead_rivers(
        cfg,
        [&r[0], &r[1]],
        BuildOptions {
            compressed: false,
            isomorphic: iso,
        },
        false,
    )
    .unwrap()
}

/// Every decision depth first: (board, actions, strategy sums, regrets), for bit-for-bit comparisons.
fn dump(n: &Node, out: &mut Vec<(String, Vec<Action>, Vec<u32>, Vec<u32>)>) {
    match n {
        Node::Action(a) => {
            let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
            out.push((format!("{:?}", a.board), a.actions.to_vec(), bits(&a.sums()), bits(&a.regrets)));
            a.children.iter().for_each(|c| dump(c, out));
        }
        Node::Chance(c) => c.built_children().iter().for_each(|c| dump(c, out)),
        _ => {}
    }
}

fn all_cards() -> Vec<u8> {
    (0..52).collect()
}

/// The safe reference: rules that give every runout the fixed menus (exact rules for every card and line, and a
/// catch-all) build the same tree and solve bit for bit like no rules at all.
#[test]
fn rules_with_the_fixed_menu_solve_bit_for_bit() {
    for board in ["Ks7d2c4h", "Ks7d2c"] {
        let base = cfg(board);
        let mut same = base.clone();
        let used: Vec<u8> = base.board.clone();
        let turn_lines = [vec![], vec!["c".to_string(), "c".to_string()], vec!["b150".to_string(), "c".to_string()]];
        let mut rules = vec![];
        // The river after each turn line named exactly (turn root: the river card; flop root: any turn card).
        for line in &turn_lines {
            for c in all_cards().into_iter().filter(|c| !used.contains(c)) {
                let cards = if board.len() == 8 { vec![Some(c)] } else { vec![None, Some(c)] };
                rules.push(RunoutRule { street: 2, spr: None, cards, line: Some(line.clone()), sizes: [Some(base.sizes[0][2].clone()), Some(base.sizes[1][2].clone())] });
            }
        }
        if board.len() == 6 {
            rules.push(RunoutRule { street: 1, spr: None, cards: vec![None], line: None, sizes: [Some(base.sizes[0][1].clone()), None] });
        }
        rules.push(RunoutRule { street: 2, spr: None, cards: vec![], line: None, sizes: [None, Some(base.sizes[1][2].clone())] });
        same.runout = RunoutSizes { rules };
        let (mut a, mut b) = (game(base, false), game(same, false));
        for _ in 0..25 {
            a.iterate();
            b.iterate();
        }
        let (mut da, mut db) = (vec![], vec![]);
        dump(&a.root, &mut da);
        dump(&b.root, &mut db);
        assert!(da.len() > 100, "{board}: {} decisions", da.len());
        assert!(da == db, "{board}: the per-runout tree with the fixed menus differs");
    }
}

/// A rule changes exactly the decisions it names: one river card after one line.
#[test]
fn a_rule_changes_only_its_runout_and_line() {
    let base = cfg("Ks7d2c4h");
    let mut c = base.clone();
    let nine = parse_card("9s").unwrap();
    c.runout = RunoutSizes {
        rules: vec![RunoutRule { street: 2, spr: None, cards: vec![Some(nine)], line: Some(vec!["c".into(), "c".into()]), sizes: [Some(sizes(&[20.0], &[50.0])), None] }],
    };
    let g = game(c, false);
    let root = |path: &str| -> Vec<Action> {
        let Node::Action(a) = find(&g.root, path).unwrap() else { panic!("{path}") };
        a.actions.to_vec()
    };
    // Turn X-X then 9s: OOP bets 20 % only (and all-in); IP keeps the base menu.
    assert_eq!(root("r:0:c:c:9s"), vec![Action::Check, Action::Bet(20.0), Action::Bet(300.0)]);
    assert_eq!(root("r:0:c:c:9s:c"), vec![Action::Check, Action::Bet(33.0), Action::Bet(75.0), Action::Bet(300.0)]);
    // OOP's raise facing IP's bet follows the rule's raise list (50 % of the pot after calling: 33 + 0.5 x 166 = 116).
    assert_eq!(root("r:0:c:c:9s:c:b33"), vec![Action::Fold, Action::Call, Action::Bet(116.0), Action::Bet(300.0)]);
    // Another river, and the same river after another line, keep the fixed menu.
    assert_eq!(root("r:0:c:c:9h"), vec![Action::Check, Action::Bet(33.0), Action::Bet(75.0), Action::Bet(300.0)]);
    assert_eq!(root("r:0:b50:c:9s"), vec![Action::Check, Action::Bet(66.0), Action::Bet(150.0), Action::Bet(250.0)]);
}

/// The count `Game::estimate` and the arenas use matches the built tree, in every storage, with and without
/// isomorphism, when the menus differ by runout.
#[test]
fn count_is_exact_with_runout_rules() {
    for board in ["Ks7d2c4h", "Qs8s3s"] {
        let mut c = cfg(board);
        let mut rules = vec![];
        for (i, card) in all_cards().into_iter().enumerate() {
            let bet = [20.0, 50.0, 100.0][i % 3];
            let cards = if board.len() == 8 { vec![Some(card)] } else { vec![None, Some(card)] };
            rules.push(RunoutRule { street: 2, spr: None, cards, line: Some(vec!["c".into(), "c".into()]), sizes: [Some(sizes(&[bet], &[60.0])), None] });
        }
        if board.len() == 6 {
            rules.push(RunoutRule { street: 1, spr: None, cards: vec![parse_card("Ah")], line: None, sizes: [None, Some(sizes(&[100.0], &[]))] });
        }
        c.runout = RunoutSizes { rules };
        let g0 = game(c.clone(), false);
        let hands = (g0.t.hands.clone(), g0.t.weights.clone());
        for iso in [false, true] {
            let sym = iso.then(|| theta_postflop::solver::symmetric_pairs(&hands.0, &hands.1));
            // f32 storage: the built tree's decisions and entries.
            let g = game(c.clone(), iso);
            let count = Builder::new(&c, &hands.0).isomorphic(sym).count();
            let (mut decisions, mut entries) = (0u64, 0u64);
            walk(&g.root, &mut |a| {
                decisions += 1;
                entries += (a.actions.len() * g.t.hands[a.player].len()) as u64;
            });
            assert_eq!((decisions, entries), (count.action.iter().sum(), count.entries), "{board} iso {iso}");
            // The compact storage: its metadata bytes are checked against the count as it builds (a debug
            // assertion; the river words in `tree::runout_tests`).
            for levers in [CompactLevers::ON, CompactLevers::OFF] {
                let built = build_compact_with(levers, || Builder::new(&c, &hands.0).isomorphic(sym).build());
                assert!(matches!(built, Node::Action(_)));
            }
        }
    }
}

fn walk(n: &Node, f: &mut impl FnMut(&theta_postflop::tree::ActionNode)) {
    match n {
        Node::Action(a) => {
            f(a);
            a.children.iter().for_each(|c| walk(c, f));
        }
        Node::Chance(c) => c.built_children().iter().for_each(|c| walk(c, f)),
        _ => {}
    }
}

/// Monotone flop, suit-symmetric ranges: menus that differ between the 9c and 9d rivers keep those cards apart
/// (no mirror), and the isomorphic tree still solves like the full one.
#[test]
fn isomorphism_keeps_cards_with_different_menus_apart() {
    let mut c = cfg("Qs8s3s");
    for p in 0..2 {
        c.sizes[p][0] = StreetSizes::default();
        c.sizes[p][1] = StreetSizes::default();
    }
    let nine_c = parse_card("9c").unwrap();
    c.runout = RunoutSizes {
        rules: vec![RunoutRule { street: 1, spr: None, cards: vec![Some(nine_c)], line: None, sizes: [Some(sizes(&[100.0], &[])), None] }],
    };
    let r = [Range::parse("AA,KK,QQ,AK,KQ,76s,65s").unwrap(), Range::parse("AA,KK,JJ,AQ,KJ,T9s,54s").unwrap()];
    let (mut iso, mut full) = (
        Game::with_options(c.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap(),
        Game::with_options(c.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: false }).unwrap(),
    );
    let Node::Chance(deal) = find(&iso.root, "r:0:c:c").unwrap() else { panic!() };
    assert!(deal.cards.contains(&nine_c), "9c is built");
    assert!(!deal.mirrors.iter().any(|m| m.card == nine_c), "9c is not a mirror");
    let nine_d = parse_card("9d").unwrap();
    assert!(deal.mirrors.iter().any(|m| m.card == nine_d || deal.cards[m.rep] == nine_d) || deal.cards.contains(&nine_d));
    // Without the rule, 9c mirrors 9d (or the other way round).
    let mut plain = c.clone();
    plain.runout = RunoutSizes::default();
    let p = Game::with_options(plain, [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    let Node::Chance(pdeal) = find(&p.root, "r:0:c:c").unwrap() else { panic!() };
    assert!(pdeal.cards.len() < deal.cards.len(), "the rule builds one more turn card ({} vs {})", deal.cards.len(), pdeal.cards.len());
    for _ in 0..60 {
        iso.iterate();
        full.iterate();
    }
    let (a, b) = (iso.exploitability_fast().0, full.exploitability_fast().0);
    let (ea, eb) = (iso.ev_fast(), full.ev_fast());
    assert!((a - b).abs() <= 1e-4 * c.pot, "exploitability {a} vs {b}");
    assert!((ea[0] - eb[0]).abs() <= 1e-4 * c.pot, "EV {ea:?} vs {eb:?}");
}

/// Rules are checked: a street the board already has, or more cards than the street deals.
#[test]
fn bad_rules_are_refused() {
    let mut c = cfg("Ks7d2c4h");
    c.runout = RunoutSizes { rules: vec![RunoutRule { street: 1, spr: None, cards: vec![], line: None, sizes: [None, None] }] };
    let r = ranges();
    assert!(Game::new(c.clone(), [&r[0], &r[1]]).is_err());
    c.runout = RunoutSizes { rules: vec![RunoutRule { street: 2, spr: None, cards: vec![None, None], line: None, sizes: [None, None] }] };
    assert!(Game::new(c, [&r[0], &r[1]]).is_err());
}

/// Rules by the street's starting SPR (`RunoutRule::spr`, `tree_preset: "gtow_library"`): rules covering every SPR
/// with the fixed menus solve bit for bit like no rules (isomorphic flop root and turn root), and a rule changes
/// exactly the streets whose SPR falls in its range.
#[test]
fn spr_rules_with_the_fixed_menu_solve_bit_for_bit() {
    for board in ["Ks7d2c4h", "Ks7d2c"] {
        let base = cfg(board);
        let mut same = base.clone();
        let menus = |st: usize| [Some(base.sizes[0][st].clone()), Some(base.sizes[1][st].clone())];
        same.runout = RunoutSizes {
            rules: vec![
                RunoutRule { street: 2, spr: Some((0.0, 2.0)), cards: vec![], line: None, sizes: menus(2) },
                RunoutRule { street: 2, spr: Some((2.0, f64::INFINITY)), cards: vec![], line: None, sizes: menus(2) },
                RunoutRule { street: 1, spr: Some((0.0, f64::INFINITY)), cards: vec![], line: None, sizes: menus(1) },
            ],
        };
        if board.len() == 8 {
            same.runout.rules.pop();
        }
        for iso in [false, true] {
            let (mut a, mut b) = (game(base.clone(), iso), game(same.clone(), iso));
            for _ in 0..25 {
                a.iterate();
                b.iterate();
            }
            let (mut da, mut db) = (vec![], vec![]);
            dump(&a.root, &mut da);
            dump(&b.root, &mut db);
            assert!(da.len() > 100, "{board}: {} decisions", da.len());
            assert!(da == db, "{board} iso {iso}: SPR rules with the fixed menus differ from no rules");
        }
    }
}

#[test]
fn spr_rules_pick_the_menu_by_the_streets_spr() {
    let mut c = cfg("Ks7d2c4h");
    // pot 100, 300 behind: the river after turn X-X starts at SPR 3, after b50-call at 250 / 200 = 1.25.
    c.runout = RunoutSizes {
        rules: vec![
            RunoutRule { street: 2, spr: Some((2.0, f64::INFINITY)), cards: vec![], line: None, sizes: [Some(sizes(&[20.0], &[])), None] },
            RunoutRule { street: 2, spr: Some((0.0, 2.0)), cards: vec![], line: None, sizes: [Some(sizes(&[100.0], &[])), Some(sizes(&[50.0], &[]))] },
        ],
    };
    let g = game(c, false);
    let at = |path: &str| -> Vec<Action> {
        let Node::Action(a) = find(&g.root, path).unwrap() else { panic!("{path}") };
        a.actions.to_vec()
    };
    assert_eq!(at("r:0:c:c:9s"), vec![Action::Check, Action::Bet(20.0), Action::Bet(300.0)]);
    assert_eq!(at("r:0:c:c:9s:c"), vec![Action::Check, Action::Bet(33.0), Action::Bet(75.0), Action::Bet(300.0)], "IP keeps bets at SPR 3");
    assert_eq!(at("r:0:b50:c:9s"), vec![Action::Check, Action::Bet(200.0), Action::Bet(250.0)]);
    assert_eq!(at("r:0:b50:c:9s:c"), vec![Action::Check, Action::Bet(100.0), Action::Bet(250.0)]);
    // The rule is the street's: facing a bet on the river, the SPR when the street began still decides.
    assert_eq!(at("r:0:b50:c:9s:b250").len(), 3, "fold, call, all-in");
    // The turn has no rule: the fixed menu.
    assert_eq!(at("r:0"), vec![Action::Check, Action::Bet(50.0), Action::Bet(300.0)]);
}

#[test]
fn bad_spr_rules_are_refused() {
    let r = ranges();
    let mut c = cfg("Ks7d2c");
    c.runout = RunoutSizes { rules: vec![RunoutRule { street: 2, spr: Some((0.0, 2.0)), cards: vec![None, parse_card("9s")], line: None, sizes: [None, None] }] };
    assert!(Game::new(c.clone(), [&r[0], &r[1]]).is_err(), "an SPR rule naming a card");
    c.runout = RunoutSizes { rules: vec![RunoutRule { street: 2, spr: Some((2.0, 2.0)), cards: vec![], line: None, sizes: [None, None] }] };
    assert!(Game::new(c, [&r[0], &r[1]]).is_err(), "an empty SPR range");
}
