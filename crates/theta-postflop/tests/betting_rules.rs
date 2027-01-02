//! The betting rules after the flop, asked two ways: for whole chips the 2-way builder and the one for 2 to 4 players make the same tree of the same bet
//! sizes, every path, action, amount and pot, over 300 random menus: with two players, and with a third who is all-in already or folds first. Where the two differ by design or history, a test of its own names both answers.

use theta_runtime::error::Error;
use theta_runtime::fault::Code;
use theta_postflop::other_game::OtherGame;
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
        menus: cfg.sizes.to_vec(),
        cap: cfg.cap,
        allin_threshold: cfg.allin_threshold,
        allin_commit: cfg.allin_commit,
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

/// Who sits with the two players of the 2-way tree, and where (0: acts first).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Third {
    Nobody,
    AllIn { seat: usize },
    /// At the first decision.
    Folds,
}

impl Third {
    /// The places of the two others.
    fn others(self) -> [usize; 2] {
        match self {
            Third::Nobody => [0, 1],
            Third::AllIn { seat } => [usize::from(seat == 0), if seat == 2 { 1 } else { 2 }],
            Third::Folds => [1, 2],
        }
    }

    /// `cfg`, a tree of the two others, with this one too.
    fn joins(self, mut cfg: many::TreeConfig) -> many::TreeConfig {
        let (seat, stack) = match self {
            Third::Nobody => return cfg,
            Third::AllIn { seat } => (seat, 0),
            Third::Folds => (0, units(1.0)),
        };
        cfg.stacks.insert(seat, stack);
        cfg.menus.insert(seat, Default::default());
        cfg.sit_out.insert(seat, self == Third::Folds);
        cfg
    }
}

fn first_end(n: &many::Node) -> &many::TerminalNode {
    match n {
        many::Node::Terminal(t) => t,
        _ => first_end(&n.children()[0]),
    }
}

/// The first place where the trees part, in words; `nodes` counts the decisions that agree. `at`: the places of the two players in `multi`.
fn parted(path: &str, two: &Node, multi: &many::Node, at: [usize; 2], b: &many::Built, nodes: &mut usize) -> Option<String> {
    let ends = |t: &many::TerminalNode, invested: &[f64; 2], folder: Option<usize>| {
        let end = &b.ends[t.pay as usize];
        let same = at.map(|p| end.invested[p]) == invested.map(units) && at.map(|p| end.folded[p]) == [folder == Some(0), folder == Some(1)];
        (!same).then(|| format!("{path}: the hand ends with {invested:?}, folded {folder:?} / {end:?}"))
    };
    match (two, multi) {
        // The third player, whose only action is to fold.
        (_, many::Node::Action(y)) if !at.contains(&y.player) => parted(path, two, &y.children[0], at, b, nodes),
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
            if (at[x.player], pot, &actions[..]) != (y.player, y.pot, &y.actions[..]) {
                return Some(format!("{path}: player {}, pot {pot}, {actions:?} / player {}, pot {}, {:?}", x.player, y.player, y.pot, &y.actions[..]));
            }
            *nodes += 1;
            (0..actions.len()).find_map(|i| parted(&format!("{path} {}", y.actions[i].token(CHIP)), &x.children[i], &y.children[i], at, b, nodes))
        }
        (Node::Chance(x), many::Node::Chance(y)) => {
            if x.cards[..] != y.cards[..] {
                return Some(format!("{path}: other cards"));
            }
            x.built_children().iter().zip(y.children.iter()).find_map(|(s, t)| parted(&format!("{path} /"), s, t, at, b, nodes))
        }
        // (Against a third player who is all-in the other one's hand goes on to the showdown.)
        (Node::Fold { folder, invested, .. }, end) => ends(first_end(end), invested, Some(*folder)),
        (Node::Showdown { invested, .. }, many::Node::Terminal(t)) => ends(t, invested, None),
        _ => Some(format!("{path}: another kind of node")),
    }
}

fn compare(cfg: &TreeConfig, stacks: [f64; 2], third: Third) -> Result<usize, Error> {
    let hands = [vec![(0, 1)], vec![(2, 3)]];
    let two = Builder::new(cfg, &hands).build();
    let multi = many::build(&third.joins(as_many(cfg, stacks)), 10_000_000)?;
    let mut nodes = 0;
    parted("", &two, &multi.root, third.others(), &multi, &mut nodes).map_or(Ok(nodes), |why| Err(Error::new(why)))
}

#[test]
fn the_same_sizes_are_the_same_tree_from_both_builders() {
    let mut rng = Rng(0x2b1d5);
    let mut nodes = 0;
    let mut bad = vec![];
    for i in 0..300 {
        let street = rng.pick(&[2, 2, 1]);
        let (cap, most) = [(0, 0), (3, 2), (6, 3)][street];
        let mut cfg = TreeConfig {
            board: [0, 5, 10, 15, 21][..3 + street].to_vec(),
            pot: 10.0 + rng.below(300) as f64,
            eff_stack: 5.0 + rng.below(900) as f64,
            cap: 1 + rng.below(cap) as u32,
            allin_threshold: rng.pick(&[0.0, 0.1, 0.2, 0.33, 0.67]),
            chip_unit: rng.pick(&[1.0, 1.0, 2.0, 5.0]),
            ..Default::default()
        };
        for s in cfg.sizes.iter_mut().flatten() {
            let raise = rng.sizes(most);
            *s = StreetSizes {
                bet: rng.sizes(most),
                reraise: (0..rng.below(3)).map(|_| rng.sizes(most)).collect(),
                raise,
                donk: (rng.below(2) == 0).then(|| rng.sizes(most)),
                allin: rng.below(2) == 0,
            };
        }
        if rng.below(3) == 0 {
            cfg.allin_commit = [0.5, 0.65, 0.8];
        }
        if rng.below(2) == 0 {
            cfg.caps = StreetCaps {
                max_bet: rng.maybe(&[30.0, 42.0, 100.0, 282.0]),
                max_bet_total: rng.maybe(&[42.0, 90.0, 416.0]),
                max_raises: rng.maybe(&[0, 1, 3]),
                bet_increment: rng.maybe(&[1.0, 5.0]),
                min_bet: rng.maybe(&[cfg.chip_unit, 5.0 * cfg.chip_unit, 20.0]),
            };
        }
        // Often one player has more than the other can call.
        let more = if i % 2 == 0 { 1.0 + rng.below(300) as f64 } else { 0.0 };
        let stacks = if rng.below(2) == 0 { [cfg.eff_stack, cfg.eff_stack + more] } else { [cfg.eff_stack + more, cfg.eff_stack] };
        for third in [Third::Nobody, Third::AllIn { seat: i % 3 }, Third::Folds] {
            match compare(&cfg, stacks, third) {
                Ok(n) => nodes += n,
                Err(e) => bad.push(format!("{i} {third:?} {stacks:?} pot {} unit {} thr {} {:?}\n     {e}", cfg.pot, cfg.chip_unit, cfg.allin_threshold, cfg.caps)),
            }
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

/// The smallest case of each rule the builders once had two answers to.
#[test]
fn where_the_builders_differ_and_where_they_did() {
    let even = [1000.0; 2];
    let min_raise: fn(&mut TreeConfig) = |cfg| cfg.caps.min_bet = Some(1.0);
    let same = |got: [Vec<f64>; 2], want: &[f64]| assert_eq!(got, [want, want]);
    // The sizes come in the order typed.
    same(offered(&[50.0, 25.0], &[], false, even, |_| ()), &[50.0, 25.0]);
    // A raise is at least as large as the last bet, whether a smallest bet is named or not: 100 + 10 % of 300 is less, and so are 0 and 20 %, which is the same raise then.
    for set in [(|_| ()) as fn(&mut TreeConfig), min_raise] {
        same(offered(&[100.0], &[10.0], true, even, set), &[200.0]);
        same(offered(&[100.0], &[0.0, 10.0, 20.0, 50.0], true, even, set), &[200.0, 250.0]);
    }
    // (200 of 290 leaves 90 of 400, less than the threshold.)
    same(offered(&[100.0], &[0.0], true, [290.0; 2], |cfg| cfg.allin_threshold = 0.67), &[290.0]);
    // A smallest bet that is no multiple of the unit is rounded up to one, as a largest is rounded down; then to the increment.
    for (increment, want) in [(None, 6.0), (Some(1.0), 6.0), (Some(5.0), 10.0)] {
        let twos = |cfg: &mut TreeConfig| (cfg.chip_unit, cfg.caps.min_bet, cfg.caps.bet_increment) = (2.0, Some(5.0), increment);
        same(offered(&[1.0], &[], false, even, twos), &[want]);
    }
    // (Three thirds of a chip are a smallest bet of 1.)
    let thirds = |cfg: &mut TreeConfig| (cfg.chip_unit, cfg.caps.min_bet, cfg.caps.bet_increment) = (1.0 / 3.0, Some(1.0), Some(0.25));
    assert_eq!(offered(&[0.1], &[], false, even, thirds)[0], [1.0]);
    // The smallest raise, to 200, is more than the stack: all-in for less, as the TDA rules allow. Not beyond a largest bet.
    same(offered(&[100.0], &[10.0], true, [150.0; 2], min_raise), &[150.0]);
    same(offered(&[100.0], &[10.0], true, [150.0; 2], |cfg| (cfg.caps.min_bet, cfg.caps.max_bet_total) = (Some(1.0), Some(140.0))), &[]);
    // No multiple of 5 from the smallest bet of 3 to the stack of 4.
    same(offered(&[3.0], &[], false, [4.0; 2], |cfg| (cfg.caps.min_bet, cfg.caps.bet_increment) = (Some(3.0), Some(5.0))), &[4.0]);
    // 130 is lifted to 200, which leaves 30, less than a tenth of 400: the size that is played decides.
    let tenth = |cfg: &mut TreeConfig| (cfg.caps.min_bet, cfg.allin_threshold) = (Some(1.0), 0.1);
    same(offered(&[100.0], &[10.0], true, [230.0; 2], tenth), &[230.0]);
    same(offered(&[100.0], &[10.0], true, [250.0; 2], tenth), &[200.0]);
    // A limit that is no multiple of the unit is rounded down; a stack is not: 42 behind are all-in under a limit of 42.
    for total in [true, false] {
        let fives = |cfg: &mut TreeConfig| {
            cfg.chip_unit = 5.0;
            *(if total { &mut cfg.caps.max_bet_total } else { &mut cfg.caps.max_bet }) = Some(42.0);
        };
        same(offered(&[100.0], &[], false, even, fives), &[40.0]);
        same(offered(&[100.0], &[], false, [42.0; 2], fives), &[42.0]);
        same(offered(&[100.0], &[], false, [43.0; 2], fives), &[40.0]);
    }
    // 75 into 100 leaves 25 of the 100 that play, less than a fifth of 175, whoever has more.
    let fifth = |cfg: &mut TreeConfig| cfg.allin_threshold = 0.2;
    same(offered(&[75.0], &[], false, [1000.0, 100.0], fifth), &[100.0]);
    same(offered(&[75.0], &[], false, [100.0, 1000.0], fifth), &[100.0]);
}

/// 1,000 against 100 and 300: all-in is 300, for the threshold too, and there is no bet above it.
#[test]
fn what_can_be_called_is_the_all_in() {
    let menu = StreetSizes { bet: vec![100.0, 250.0, 400.0], raise: vec![], allin: false, ..Default::default() };
    let mut cfg = as_many(&TreeConfig { board: vec![0, 5, 10, 15, 21], pot: 100.0, eff_stack: 1.0, allin_threshold: 0.2, ..Default::default() }, [1.0; 2]);
    (cfg.stacks, cfg.menus, cfg.sit_out) = ([1000.0, 100.0, 300.0].map(units).to_vec(), vec![[menu.clone(), menu.clone(), menu]; 3], vec![false; 3]);
    let built = many::build(&cfg, 1000).unwrap();
    let many::Node::Action(root) = &built.root else { panic!() };
    // 100 leaves 200; 250 leaves 50, less than a fifth of 350.
    assert_eq!(root.actions[..], [Act::Check, Act::Bet(units(100.0)), Act::Bet(units(300.0))]);
}

/// A limit below the smallest bet is refused in words.
#[test]
fn a_limit_nobody_could_bet_under() {
    let caps = StreetCaps { max_bet: Some(4.0), ..Default::default() };
    let cfg = TreeConfig { board: vec![0, 5, 10, 15, 21], pot: 100.0, eff_stack: 100.0, chip_unit: 5.0, caps, ..Default::default() };
    let e = many::build(&as_many(&cfg, [100.0; 2]), 1000).err().unwrap();
    assert!(e.to_string().contains("max_bet 4: less than the smallest bet, 5"), "{e}");
    let r = theta_postflop::range::Range::parse("AA,KK").unwrap();
    assert_eq!(theta_postflop::Game::new(cfg, [&r, &r]).err().unwrap(), e);
}

/// Every end pays its chips.
struct Chips;

impl theta_postflop::multiway::payoff::EndValue for Chips {
    fn value(&self, end: &theta_postflop::multiway::payoff::HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn chips(cfg: &many::TreeConfig) -> theta_postflop::multiway::payoff::PayoffModel {
    theta_postflop::multiway::payoff::PayoffModel {
        value: std::sync::Arc::new(Chips),
        seat: (0..cfg.stacks.len()).collect(),
        behind: cfg.stacks.clone(),
        pot: cfg.pot,
        before: Default::default(),
        rake: None,
        baseline: cfg.stacks.iter().map(|&s| s as f64).collect(),
    }
}

/// One spot has one file, whichever of the two solvers wrote it: the same fingerprint (the board, every hand with its weight, the pot, the stacks, every decision
/// with its line, its pot and its actions), of turns and rivers with bets on both streets.
#[test]
fn both_solvers_give_one_spot_one_fingerprint() {
    use theta_postflop::multiway::{self, showdown::Kind};
    let r = theta_postflop::range::Range::parse("AA,KQs:0.5,T9o,22").unwrap();
    let mut prints = std::collections::BTreeSet::new();
    for (board, pot, stack, bet) in [(vec![0, 5, 10, 15, 21], 100.0, 250.0, 33.0), (vec![0, 5, 10, 15], 30.0, 90.0, 50.0), (vec![0, 5, 10, 15], 30.0, 90.0, 75.0), (vec![0, 5, 10, 15], 31.0, 90.0, 75.0)] {
        let menu = StreetSizes { bet: vec![bet], raise: vec![60.0], ..Default::default() };
        let sizes = [0; 2].map(|_| [0; 3].map(|_| menu.clone()));
        let cfg = TreeConfig { board, pot, eff_stack: stack, sizes, cap: 3, ..Default::default() };
        let same = as_many(&cfg, [stack; 2]);
        let two = theta_postflop::Game::new(cfg, [&r, &r]).unwrap();
        let general = multiway::Game::new(same.clone(), &[r.0.to_vec(), r.0.to_vec()], &chips(&same), Kind::Fast, 1 << 30).unwrap();
        let list = serde_json::json!({});
        let [one, other] = [theta_postflop::save::fingerprint_of(&two, &list), multiway::save::fingerprint_of(&general, &list)];
        assert_eq!(one, other, "{pot} {stack} {bet}");
        prints.insert(one);
    }
    assert_eq!(prints.len(), 4);
}

/// A file proves its tree: solved by the sizes of before 2026-12-30 (made here by settings that give them today), it does not open under its own settings,
/// whose sizes are others now, and says why.
#[test]
fn a_file_solved_with_the_sizes_of_before_is_refused() {
    use theta_postflop::save;
    let r = theta_postflop::range::Range::parse("AA,KK").unwrap();
    let cfg = |stack: f64, raise: &[f64], unit: f64, threshold: f64, caps: StreetCaps| {
        let menu = StreetSizes { bet: vec![100.0], raise: raise.to_vec(), ..Default::default() };
        let sizes = [0; 2].map(|_| [0; 3].map(|_| menu.clone()));
        TreeConfig { board: vec![0, 5, 10, 15, 21], pot: 100.0, eff_stack: stack, sizes, chip_unit: unit, allin_threshold: threshold, caps, ..Default::default() }
    };
    let min_raise = StreetCaps { min_bet: Some(1.0), ..Default::default() };
    let least = |min: f64| StreetCaps { min_bet: Some(min), bet_increment: Some(1.0), ..Default::default() };
    let limit = StreetCaps { max_bet_total: Some(42.0), bet_increment: Some(1.0), ..Default::default() };
    for (before, now) in [
        // No raise where all-in is less than one; 200 of 230; 42 in steps of 5; a smallest bet of 105 in steps of 2.
        (cfg(150.0, &[], 1.0, 0.0, min_raise), cfg(150.0, &[10.0], 1.0, 0.0, min_raise)),
        (cfg(230.0, &[10.0], 1.0, 0.0, min_raise), cfg(230.0, &[10.0], 1.0, 0.1, min_raise)),
        (cfg(1000.0, &[], 1.0, 0.0, limit), cfg(1000.0, &[], 5.0, 0.0, limit)),
        (cfg(1000.0, &[], 1.0, 0.0, least(105.0)), cfg(1000.0, &[], 2.0, 0.0, least(105.0))),
    ] {
        let game = |cfg: &TreeConfig| theta_postflop::Game::new(cfg.clone(), [&r, &r]).unwrap();
        let mut file = std::io::Cursor::new(vec![]);
        save::save(&game(&before), "{}", &mut file, Default::default()).unwrap();
        let mut open = |cfg: &TreeConfig| {
            file.set_position(0);
            save::install(&mut game(cfg), &mut file).map(drop)
        };
        open(&before).unwrap();
        let e = open(&now).unwrap_err();
        assert!(matches!(e.case(), Some(OtherGame::Tree { .. })) && e.is(Code::FileTree), "{e:?}");
    }
}

/// The same of the builder for 2 to 4 players: a smallest bet of 105 in steps of 2 was 105 until 2026-12-30.
#[test]
fn a_file_of_more_players_with_the_smallest_bet_of_before_is_refused() {
    use theta_postflop::multiway::{save, Game};
    use theta_postflop::{multiway::showdown::Kind, range::Range};
    let game = |round_to: f64| {
        let mut cfg = as_many(&TreeConfig { board: vec![0, 5, 10, 15, 21], pot: 100.0, eff_stack: 1000.0, ..Default::default() }, [1000.0; 2]);
        let menu = StreetSizes { bet: vec![50.0], raise: vec![], allin: false, ..Default::default() };
        (cfg.stacks, cfg.menus, cfg.sit_out) = (vec![units(1000.0); 3], vec![[menu.clone(), menu.clone(), menu]; 3], vec![false; 3]);
        (cfg.round_to, cfg.caps) = (units(round_to), many::Caps { min_bet: Some(units(105.0)), ..Default::default() });
        let ranges: Vec<Vec<f32>> = ["AA,KK", "QQ,JJ", "TT,99"].iter().map(|r| Range::parse(r).unwrap().0).collect();
        let payoff = chips(&cfg);
        Game::new(cfg, &ranges, &payoff, Kind::Fast, 1 << 30).unwrap()
    };
    let mut file = std::io::Cursor::new(vec![]);
    save::save(&game(1.0), &serde_json::json!({}), &mut file, Default::default()).unwrap();
    for (steps, opens) in [(1.0, true), (2.0, false)] {
        file.set_position(0);
        let got = save::install(&mut game(steps), &mut file).map(drop);
        assert_eq!(got.is_ok(), opens, "{got:?}");
        assert!(opens || matches!(got.unwrap_err().case(), Some(OtherGame::Tree { .. })));
    }
}
