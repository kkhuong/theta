use super::*;

/// Whether somebody may bet where a player's stack is in, but for the rounding of sums.
fn bets_over_an_all_in(n: &Node, stack: f64) -> bool {
    match n {
        Node::Action(a) => {
            let all_in = a.invested[0].max(a.invested[1]) > stack - 1e-6;
            all_in && a.actions.iter().any(|x| matches!(x, Action::Bet(_))) || a.children.iter().any(|c| bets_over_an_all_in(c, stack))
        }
        Node::Chance(c) => c.children().iter().take(1).any(|c| bets_over_an_all_in(c, stack)),
        _ => false,
    }
}

/// Stacks and pots in fractions of a chip: until 2026-12-26 one tree in five in cents had a bet a rounding below the stack, and an "all-in" over it.
#[test]
fn an_all_in_of_fractional_chips_is_the_last_bet() {
    let r = crate::range::Range::parse("AA").unwrap();
    for (step, unit) in [(0.01, 0.01), (0.125, 0.001), (1.0 / 7.0, 0.01), (1.0 / 3.0, 0.0001)] {
        for i in 1..40 {
            let (pot, stack) = (f64::from(i * 7 % 83 + 1) * step, f64::from(i * 37 % 401 + 1) * step);
            let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d").unwrap(), pot, eff_stack: stack, chip_unit: unit, ..Default::default() };
            for sizes in cfg.sizes.iter_mut().flatten() {
                *sizes = StreetSizes { bet: vec![33.0, 75.0], raise: vec![50.0], allin: true, ..Default::default() };
            }
            let g = crate::solver::Game::new(cfg, [&r, &r]).unwrap();
            assert!(!bets_over_an_all_in(&g.root, stack), "pot {pot}, stack {stack}, unit {unit}");
        }
    }
}

/// What the tree offers and has in, decision by decision, in chips times `times`, and the solved values at the root.
fn seen(cfg: TreeConfig, times: f64) -> (Vec<String>, [f64; 2]) {
    fn walk(n: &Node, times: f64, out: &mut Vec<String>) {
        let units = |x: f64| (x * times * 1e6).round() as i64;
        match n {
            Node::Action(a) => {
                let bets: Vec<i64> = a.actions.iter().map(|x| if let Action::Bet(t) = x { units(*t) } else { -1 }).collect();
                out.push(format!("{} {:?} {bets:?}", a.player, a.invested.map(units)));
                a.children.iter().for_each(|c| walk(c, times, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| walk(c, times, out)),
            Node::Fold { invested, .. } | Node::Showdown { invested, .. } => out.push(format!("end {:?}", invested.map(units))),
        }
    }
    let r = ["AA,KQs,87s", "KK,AQs,T9s"].map(|r| crate::range::Range::parse(r).unwrap());
    let mut g = crate::solver::Game::new(cfg, [&r[0], &r[1]]).unwrap();
    let mut out = vec![];
    walk(&g.root, times, &mut out);
    (0..1500).for_each(|_| g.iterate());
    (out, g.ev().map(|x| x * times))
}

/// The same spot in blinds (0.5 / 1, ante 0.125: a pot of 2.625 and more) and in chips (2,500 / 5,000, ante 625): the same bets, all-in rules and caps, and
/// the same EVs. `chip_unit` is given in both: left out, it is a whole chip, or a hundredth in a small pot, which is not the same share of a blind.
#[test]
fn blinds_and_chips_give_the_same_tree_and_evs() {
    let spot = |bb: f64, pot: f64, stack: f64, threshold: f64, commit: f64, caps: bool| {
        let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d 3s").unwrap(), pot: pot * bb, eff_stack: stack * bb, chip_unit: 0.05 * bb, allin_threshold: threshold,
            allin_commit: [commit; 3], ..Default::default() };
        if caps {
            cfg.caps = StreetCaps { min_bet: Some(bb), max_bet: Some(7.5 * bb), ..Default::default() };
        }
        for sizes in cfg.sizes.iter_mut().flatten() {
            *sizes = StreetSizes { bet: vec![33.0, 75.0], raise: vec![50.0, 100.0], allin: true, ..Default::default() };
        }
        cfg
    };
    for (pot, stack) in [(2.625, 40.125), (6.75, 97.5), (4.33, 7.0), (10.0, 14.2), (1.0, 0.77), (17.375, 23.0625)] {
        for (threshold, commit, caps) in [(0.0, 0.0, false), (0.07, 0.0, false), (0.67, 0.0, false), (0.1, 0.65, false), (0.0, 0.0, true)] {
            let ((a, x), (b, y)) = (seen(spot(1.0, pot, stack, threshold, commit, caps), 5000.0), seen(spot(5000.0, pot, stack, threshold, commit, caps), 1.0));
            let what = format!("pot {pot}, stack {stack}, {threshold}, {commit}, caps {caps}");
            assert!(a == b, "{what}: {:?}", a.iter().zip(&b).find(|(x, y)| x != y));
            assert!((0..2).all(|p| (x[p] - y[p]).abs() < 2e-4 * pot * 5000.0), "{what}: {x:?} {y:?}");
        }
    }
}

/// An all-in rule met exactly is not met ("less than"), whatever a product of doubles says: 0.07 of 100 is 7.000000000000001.
#[test]
fn an_all_in_threshold_met_exactly() {
    let near = theta_runtime::amount::Amount::near;
    let mut cfg = TreeConfig { allin_threshold: 0.07, ..Default::default() };
    assert!([1.0, 0.01, 50.0].iter().all(|bb| !near_all_in(&cfg, near(7.0 * bb), near(100.0 * bb)) && near_all_in(&cfg, near(6.99 * bb), near(100.0 * bb))));
    cfg.pio_rounding = true;
    assert!(near_all_in(&cfg, near(7.0), near(100.0)));
}

/// More than can be counted is refused in words, and thirds are taken: the all-in is the stack as given.
#[test]
fn amounts_are_counted_or_refused() {
    let r = crate::range::Range::parse("AA").unwrap();
    let game = |pot: f64, stack: f64| {
        let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d 3s").unwrap(), pot, eff_stack: stack, chip_unit: 0.01, ..Default::default() };
        cfg.sizes[0][2] = StreetSizes { allin: true, ..Default::default() };
        crate::solver::Game::new(cfg, [&r, &r])
    };
    for (pot, stack, says) in [(1e13, 1.0, "pot: "), (1.0, 1e300, "effective stack: "), (1.0, 1e-9, "a millionth of a chip")] {
        let e = game(pot, stack).err().unwrap();
        assert!(e.to_string().contains(says), "{e}");
    }
    let g = game(7.0 / 3.0, 40.0 / 3.0).unwrap();
    let Node::Action(a) = &g.root else { panic!() };
    let Node::Action(b) = &a.children[1] else { panic!() };
    assert_eq!(b.invested, [40.0 / 3.0, 0.0]);
}

/// Steps that are no whole number of millionths (a chip at a big blind of 3, 6, 7 or 60 chips, typed in blinds): bets are whole steps apart, but for an all-in,
/// and the tree is that of the same hand in chips, where a step is 1: no legal raise is missing, none is added. Until 2026-12-26 a raise of a millionth was.
#[test]
fn bets_are_whole_steps_apart_whatever_the_step() {
    /// Every decision: its bets in steps (-1: the all-in).
    fn walk(n: &Node, stack: f64, step: f64, before: f64, out: &mut Vec<Vec<i64>>) {
        match n {
            Node::Action(a) => {
                let bets = a.actions.iter().filter_map(|x| if let Action::Bet(t) = x { Some(*t) } else { None });
                out.push(bets.map(|t| {
                    assert!(before + t < stack + 1e-6, "{before} and a bet of {t} of {stack}");
                    if (before + t - stack).abs() < 2e-6 { return -1 }
                    let k = (t / step).round();
                    assert!((t - k * step).abs() < 2e-6, "a bet of {t} in steps of {step}");
                    k as i64
                }).collect());
                a.children.iter().for_each(|c| walk(c, stack, step, before, out));
            }
            Node::Chance(c) => if let Some(Node::Action(a)) = c.children().first() {
                walk(&c.children()[0], stack, step, a.invested[0], out);
            },
            _ => {}
        }
    }
    let r = crate::range::Range::parse("AA").unwrap();
    let mut seen = 0;
    for chips in [3.0, 6.0, 7.0, 60.0] {
        // Pot and stack in blinds; the smallest bet a blind, the largest five.
        for (pot, stack) in [(2.0, 10.0), (3.0, 40.0), (5.0, 97.0), (4.0, 11.0)] {
            let caps = StreetCaps { min_bet: Some(1.0), ..Default::default() };
            for caps in [StreetCaps::default(), caps, StreetCaps { max_bet: Some(5.0), ..caps }, StreetCaps { bet_increment: Some(1.0 / chips), max_bet_total: Some(20.0), ..caps }] {
                let tree = |x: f64| {
                    let by = |a: Option<f64>| a.map(|a| a * x);
                    let caps = StreetCaps { max_bet: by(caps.max_bet), max_bet_total: by(caps.max_bet_total), max_raises: None, bet_increment: by(caps.bet_increment), min_bet: by(caps.min_bet) };
                    let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d").unwrap(), pot: pot * x, eff_stack: stack * x, chip_unit: x / chips, caps, ..Default::default() };
                    for sizes in cfg.sizes.iter_mut().flatten() {
                        *sizes = StreetSizes { bet: vec![11.0, 71.0], raise: vec![13.0, 61.0], allin: true, ..Default::default() };
                    }
                    let g = crate::solver::Game::new(cfg, [&r, &r]).unwrap();
                    let mut out = vec![];
                    walk(&g.root, stack * x, x / chips, 0.0, &mut out);
                    out
                };
                let (blinds, whole) = (tree(1.0), tree(chips));
                seen += blinds.len();
                assert!(blinds == whole, "{chips} chips a blind, pot {pot}, stack {stack}, {caps:?}: {:?}", blinds.iter().zip(&whole).find(|(a, b)| a != b));
            }
        }
    }
    assert!(seen > 1000, "{seen}");
}

/// A bet is shown as it was meant: 1 blind is b1 where a chip is a third or a sixtieth of it, a rule for the line b1 finds it, and nobody has more in than a stack.
#[test]
fn a_bet_of_a_blind_is_named_so() {
    fn most(n: &Node) -> f64 {
        match n {
            Node::Action(a) => a.children.iter().map(most).fold(a.invested[0].max(a.invested[1]), f64::max),
            Node::Chance(c) => c.children().iter().map(most).fold(0.0, f64::max),
            Node::Fold { invested, .. } | Node::Showdown { invested, .. } => invested[0].max(invested[1]),
        }
    }
    let r = crate::range::Range::parse("AA").unwrap();
    let sizes = |bet: f64| StreetSizes { bet: vec![bet], allin: true, ..Default::default() };
    // (Very fine steps beside a stack that is no whole number of them.)
    for (step, stack) in [(1.0 / 3.0, 1000.0), (1.0 / 6.0, 1000.0), (1.0 / 7.0, 1000.0), (1.0 / 60.0, 1000.0), (1.0 / 300.0, 1000.005), (1.0 / 3000.0, 1000.005)] {
        for pct in [99.999, 99.9999, 100.0] {
            let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d").unwrap(), pot: 1000.0, eff_stack: stack, chip_unit: step, ..Default::default() };
            cfg.sizes = [0, 1].map(|_| [0; 3].map(|_| sizes(pct)));
            let most = most(&crate::solver::Game::new(cfg, [&r, &r]).unwrap().root);
            assert_eq!(most, stack, "{step}, {pct} %");
        }
    }
    for step in [1.0 / 3.0, 1.0 / 6.0, 1.0 / 7.0, 1.0 / 60.0] {
        let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d").unwrap(), pot: 4.0, eff_stack: 10.0, chip_unit: step, ..Default::default() };
        cfg.sizes = [0, 1].map(|_| [sizes(25.0), sizes(25.0), sizes(50.0)]);
        cfg.runout.rules.push(RunoutRule { street: 2, cards: vec![], line: Some(vec!["b1".into(), "c".into()]), spr: None, sizes: [Some(sizes(100.0)), None] });
        let g = crate::solver::Game::new(cfg, [&r, &r]).unwrap();
        let bets = |path: &str| {
            let Node::Action(a) = g.walk_path(path).unwrap().node else { panic!("{path}") };
            a.actions.iter().map(|x| x.token()).filter(|t| t.starts_with('b')).collect::<Vec<_>>()
        };
        assert_eq!(bets("r:0"), ["b1", "b10"], "{step}");
        // The rule's pot, not the half of it the tree has.
        assert_eq!((bets("r:0:b1:c:3s"), bets("r:0:c:b1:c:3s")[0].as_str()), (vec!["b6".to_string(), "b9".into()], "b3"), "{step}");
    }
}
