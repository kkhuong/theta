//! The betting rules after the flop, asked two ways: for two players and whole chips the 2-way builder and the one for 2 to 4 players make the same tree,
//! every path, action, amount and pot, over 300 random menus. Where the two differ by design or history, a test of its own names both answers.

use theta_postflop::multiway::tree::{self as many, Act};
use theta_postflop::tree::{Action, Builder, Node, StreetCaps, StreetSizes, TreeConfig};

#[path = "common/random_menus.rs"]
mod random_menus;
use random_menus::Rng;

const CHIP: i64 = many::UNIT;

fn units(chips: f64) -> i64 {
    (chips * CHIP as f64).round() as i64
}

/// The same game for the builder of 2 to 4 players; `stacks`: each player's own.
fn as_many(cfg: &TreeConfig, stacks: [f64; 2]) -> many::TreeConfig {
    let caps = &cfg.caps;
    many::TreeConfig {
        board: cfg.board.clone(),
        pot: units(cfg.pot),
        stacks: stacks.map(units).to_vec(),
        menus: cfg.sizes.iter().map(|p| p.clone().map(|m| many::StreetMenu { bet: m.bet, raise: m.raise, allin: m.allin })).collect(),
        cap: cfg.cap,
        allin_threshold: cfg.allin_threshold,
        caps: many::Caps {
            max_bet: caps.max_bet.map(units),
            max_bet_total: caps.max_bet_total.map(units),
            max_raises: caps.max_raises,
            bet_increment: caps.bet_increment.map(units),
            min_bet: caps.min_bet.map(units),
        },
        round_to: units(cfg.chip_unit),
        sit_out: vec![false; 2],
        chip: CHIP,
        iso_swaps: [false; 6],
    }
}

/// The first place where the trees part, in words; `nodes` counts the decisions that agree.
fn parted(path: &str, two: &Node, multi: &many::Node, b: &many::Built, nodes: &mut usize) -> Option<String> {
    let ends = |t: &many::TerminalNode, invested: &[f64; 2], folder: Option<usize>| {
        let end = &b.ends[t.pay as usize];
        let same = end.invested == invested.map(units) && end.folded == [folder == Some(0), folder == Some(1)];
        (!same).then(|| format!("{path}: the hand ends with {invested:?}, folded {folder:?} / {end:?}"))
    };
    match (two, multi) {
        (Node::Action(x), many::Node::Action(y)) => {
            let pot = units(x.pot + x.invested[0] + x.invested[1]);
            let actions: Vec<Act> = x
                .actions
                .iter()
                .map(|a| match a {
                    Action::Fold => Act::Fold,
                    Action::Check => Act::Check,
                    Action::Call => Act::Call,
                    Action::Bet(t) => Act::Bet(units(*t)),
                })
                .collect();
            if (x.player, pot, &actions[..]) != (y.player, y.pot, &y.actions[..]) {
                return Some(format!("{path}: player {}, pot {pot}, {actions:?} / player {}, pot {}, {:?}", x.player, y.player, y.pot, &y.actions[..]));
            }
            *nodes += 1;
            (0..actions.len()).find_map(|i| parted(&format!("{path} {}", y.actions[i].token(CHIP)), &x.children[i], &y.children[i], b, nodes))
        }
        (Node::Chance(x), many::Node::Chance(y)) => {
            if x.cards[..] != y.cards[..] {
                return Some(format!("{path}: other cards"));
            }
            x.built_children().iter().zip(y.children.iter()).find_map(|(s, t)| parted(&format!("{path} /"), s, t, b, nodes))
        }
        (Node::Fold { folder, invested, .. }, many::Node::Terminal(t)) => ends(t, invested, Some(*folder)),
        (Node::Showdown { invested, .. }, many::Node::Terminal(t)) => ends(t, invested, None),
        _ => Some(format!("{path}: another kind of node")),
    }
}

fn compare(cfg: &TreeConfig, stacks: [f64; 2]) -> Result<usize, String> {
    let hands = [vec![(0, 1)], vec![(2, 3)]];
    let two = Builder::new(cfg, &hands).build();
    let multi = many::build(&as_many(cfg, stacks), 10_000_000)?;
    let mut nodes = 0;
    parted("", &two, &multi.root, &multi, &mut nodes).map_or(Ok(nodes), Err)
}

#[test]
fn two_players_get_the_same_tree_from_both_builders() {
    let mut rng = Rng(0x2b1d5);
    let mut nodes = 0;
    let mut bad = vec![];
    for i in 0..300 {
        let street = rng.pick(&[2, 2, 1]);
        let (cap, most) = [(0, 0), (3, 2), (6, 3)][street];
        // Sizes close to all-in (`allin_threshold`), or raises lifted to the smallest and stacks apart; both at once: the test below.
        let near = rng.below(2) == 0;
        let mut cfg = TreeConfig {
            board: [0, 5, 10, 15, 21][..3 + street].to_vec(),
            pot: 10.0 + rng.below(300) as f64,
            eff_stack: 5.0 + rng.below(900) as f64,
            cap: 1 + rng.below(cap) as u32,
            allin_threshold: if near { rng.pick(&[0.1, 0.2, 0.33, 0.67]) } else { 0.0 },
            chip_unit: rng.pick(&[1.0, 1.0, 2.0, 5.0]),
            ..Default::default()
        };
        for s in cfg.sizes.iter_mut().flatten() {
            let sorted = |mut sizes: Vec<f64>, least: f64| {
                sizes.retain(|&x| x >= least);
                sizes.sort_by(f64::total_cmp);
                sizes
            };
            let raise = sorted(rng.sizes(most), if near { 50.0 } else { 10.0 });
            // (Smallest first, no raise of nothing. By level: the builder for more players has one list for every level.)
            *s = StreetSizes { bet: sorted(rng.sizes(most), 0.0), reraise: vec![raise.clone(); rng.below(3) as usize], raise, donk: None, allin: !near || rng.below(2) == 0 };
        }
        if rng.below(2) == 0 {
            cfg.caps = StreetCaps {
                max_bet: rng.maybe(&[30.0, 100.0, 280.0]),
                max_bet_total: rng.maybe(&[90.0, 420.0]),
                max_raises: rng.maybe(&[0, 1, 3]),
                bet_increment: rng.maybe(&[1.0, 5.0]),
                min_bet: if near { None } else { rng.maybe(&[1.0, 5.0, 20.0]) },
            };
        }
        if cfg.caps.is_off() {
            cfg.caps.min_bet = Some(cfg.chip_unit);
        }
        // Often one player has more than the other can call.
        let more = if !near && i % 2 == 0 { 1.0 + rng.below(300) as f64 } else { 0.0 };
        let stacks = if rng.below(2) == 0 { [cfg.eff_stack, cfg.eff_stack + more] } else { [cfg.eff_stack + more, cfg.eff_stack] };
        match compare(&cfg, stacks) {
            Ok(n) => nodes += n,
            Err(e) => bad.push(format!("{i} {stacks:?} pot {} unit {} thr {} {:?}\n     {e}", cfg.pot, cfg.chip_unit, cfg.allin_threshold, cfg.caps)),
        }
    }
    println!("{nodes} decisions");
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
}

/// What each builder offers in chips, first on a river with 100 in the pot, or (`facing`) against a pot-sized bet of the first player.
fn offered(bet: &[f64], raise: &[f64], facing: bool, stacks: [f64; 2], set: impl Fn(&mut TreeConfig)) -> [Vec<f64>; 2] {
    let menu = StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), ..Default::default() };
    let mut cfg = TreeConfig { board: vec![0, 5, 10, 15, 21], pot: 100.0, eff_stack: stacks[0].min(stacks[1]), ..Default::default() };
    cfg.sizes = [0; 2].map(|_| [0; 3].map(|_| menu.clone()));
    set(&mut cfg);
    let (two, multi) = (Builder::new(&cfg, &[vec![(0, 1)], vec![(2, 3)]]).build(), many::build(&as_many(&cfg, stacks), 1000).unwrap());
    let (Node::Action(x), many::Node::Action(y)) = (&two, &multi.root) else { panic!() };
    let (mut x, mut y) = (x, y);
    if facing {
        (x, y) = match (&x.children[1], &y.children[1]) {
            (Node::Action(x), many::Node::Action(y)) => (x, y),
            _ => panic!(),
        };
    }
    let two = x.actions.iter().filter_map(|a| if let Action::Bet(t) = a { Some(*t) } else { None }).collect();
    let multi = y.actions.iter().filter_map(|a| if let Act::Bet(t) = a { Some(*t as f64 / CHIP as f64) } else { None }).collect();
    [two, multi]
}

/// Where the builders give two answers (found 2026-12-29): the smallest case of each, 2-way first. A change of either is a change of trees.
#[test]
fn where_the_builders_differ() {
    let even = [1000.0; 2];
    let min_raise = |cfg: &mut TreeConfig| cfg.caps.min_bet = Some(1.0);
    // The menu's order is kept, or sorted: the same game.
    assert_eq!(offered(&[50.0, 25.0], &[], false, even, |_| ()), [vec![50.0, 25.0], vec![25.0, 50.0]]);
    // Without caps a 2-way tree has no smallest raise, as Pio's (docs/reference/solver.md): 100 + 10 % of 300.
    assert_eq!(offered(&[100.0], &[10.0], true, even, |_| ()), [vec![130.0], vec![200.0]]);
    // A raise of 0 % is left out, or is the smallest raise.
    assert_eq!(offered(&[100.0], &[0.0], true, even, min_raise), [vec![], vec![200.0]]);
    // The smallest raise, to 200, is more than the stack: no raise at all, or all-in for less, which the TDA rules allow.
    assert_eq!(offered(&[100.0], &[10.0], true, [150.0; 2], min_raise), [vec![], vec![150.0]]);
    // 130 is lifted to 200 and leaves 30, less than a tenth of 400: the threshold is asked before the lift, or after it, as documented.
    let tenth = |cfg: &mut TreeConfig| (cfg.caps.min_bet, cfg.allin_threshold) = (Some(1.0), 0.1);
    assert_eq!(offered(&[100.0], &[10.0], true, [230.0; 2], tenth), [vec![200.0], vec![230.0]]);
    // A largest bet that is no multiple of the unit: a multiple, as documented, or the largest bet itself.
    let fives = |cfg: &mut TreeConfig| (cfg.chip_unit, cfg.caps.max_bet_total) = (5.0, Some(42.0));
    assert_eq!(offered(&[100.0], &[], false, even, fives), [vec![40.0], vec![42.0]]);
    // 75 into 100 leaves 25 of the 100 that play, less than a fifth of 175. The builder for more players counts what the bettor has beyond them too.
    let fifth = |cfg: &mut TreeConfig| cfg.allin_threshold = 0.2;
    assert_eq!(offered(&[75.0], &[], false, [1000.0, 100.0], fifth), [vec![100.0], vec![75.0]]);
    assert_eq!(offered(&[75.0], &[], false, [100.0, 1000.0], fifth), [vec![100.0], vec![100.0]]);
}
