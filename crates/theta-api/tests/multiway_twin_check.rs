//! The suit check of the multiway solver (results/twin_check_multiway_2026-12-25): a gain measured on a tree with suits reduced is the gain of
//! the same answer with every suit written out, whether or not suit twins play alike, for 2, 3 and 4 players; and every kind of solve that
//! `support::untested_for_many` lets use the reduction is solved here. No ante in any spot: the dead money is the pot.

mod iso_true;
use iso_true::{bounty, expand, icm, twin_gap, worst};
use serde_json::{json, Value};
use theta_api::postflop::multiway::{parse, solve};
use theta_postflop::bunching::{Bunching, BunchingMethod, Counting};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::method::CfrVariant;
use theta_postflop::multiway::solver::{build_without_sums, Game};
use theta_postflop::multiway::tree::{Lock, Node};
use theta_postflop::support::{untested_for_many, Ask, Payoff, Rows};

const NAMES: [&str; 4] = ["SB", "BB", "CO", "BTN"];
const RANGES: [&str; 4] = ["AA,KQ,QJ,99", "QJ,JT,77,AJ", "AQ,QT,88", "KK,AJ,T9"];
/// Ten hands each. Four players under anything but chip EV run the showdown that goes through every combination of hands (`Route::Brute`): too slow with more.
const NARROW: [&str; 4] = ["AA,KQs", "99,QJs", "88,AQs", "KK,T9s"];
/// Four to six hands each, for hundreds of solves; and for four players whose answer is measured on both trees: the time goes there, not into the solve.
const TINY: [&str; 4] = ["AA", "QJs", "99", "T9s"];

/// `n` players behind a pot of 10 with one bet of half the pot or all in; on a flop all in only after the flop.
fn spot(n: usize, board: &str, equity: Value) -> Value {
    spot_with(n, board, equity, if n == 4 { NARROW } else { RANGES })
}

fn spot_with(n: usize, board: &str, equity: Value, ranges: [&str; 4]) -> Value {
    let streets = if board.len() == 6 {
        json!({"flop": {"bet": [50], "raise": [], "allin": false}, "turn": {"bet": [], "raise": [], "allin": true}, "river": {"bet": [], "raise": [], "allin": false}})
    } else {
        json!({"bet": [50], "raise": [], "allin": true})
    };
    let players: Vec<Value> = (0..n).map(|q| json!({"name": NAMES[q], "stack": ([20, 30, 25, 40][q]), "range": (ranges[q])})).collect();
    let mut a = json!({"board": board, "pot": 10, "ante": 0, "bets": streets, "cap": 1, "equity": equity, "threads": 2, "players": players});
    if a["equity"]["model"] != "chip_ev" {
        // Six seats, as the prizes and bounties are.
        a["others"] = json!(&[45, 110, 20, 60][..6 - n]);
    }
    a
}

/// How a game is solved.
#[derive(Clone, Copy, Debug)]
struct How {
    packed: bool,
    low_memory: bool,
    algorithm: CfrVariant,
    bunching: bool,
}

const PLAIN: How = How { packed: false, low_memory: false, algorithm: CfrVariant::Dcfr, bunching: false };

fn build(args: &Value, reduced: bool, how: How) -> Game {
    let mut a = args.clone();
    a["isomorphism"] = json!(reduced);
    let p = parse(&a).unwrap();
    let make = || Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 4 << 30, Some(how.packed)).unwrap();
    let mut g = if how.low_memory { build_without_sums(make) } else { make() };
    g.algorithm = how.algorithm;
    if how.low_memory {
        g.set_last_iterate();
    }
    if how.bunching {
        weigh(&mut g, args["board"].as_str().unwrap());
    }
    assert_eq!(g.is_reduced(), reduced);
    g
}

/// Two folded players' cards out of the deck.
fn weigh(g: &mut Game, board: &str) {
    thread_local!(static KNOWN: std::cell::RefCell<Vec<(String, std::sync::Arc<Bunching>)>> = const { std::cell::RefCell::new(vec![]) });
    let found = KNOWN.with_borrow(|k| k.iter().find(|x| x.0 == board).map(|x| x.1.clone()));
    let b = found.unwrap_or_else(|| {
        let folds: Vec<_> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| theta_postflop::range::Range::parse(r).unwrap()).collect();
        let cards = theta_postflop::cards::parse_board(board).unwrap();
        let b = std::sync::Arc::new(Bunching::build(&folds, &cards, BunchingMethod::Marginal, Counting::Auto).unwrap());
        KNOWN.with_borrow_mut(|k| k.push((board.into(), b.clone())));
        b
    });
    g.set_bunching(2, &|dead| b.rho_mask(dead)).unwrap();
}

/// `g`'s answer with every suit written out (f32, the sums kept): the real game.
fn written_out(args: &Value, g: &Game, how: How) -> Game {
    let mut full = build(args, false, How { packed: false, low_memory: false, ..how });
    expand(g, &mut full);
    full
}

/// `Game::gains` says to the bit what every reader of its own says; the left-out cards it walked.
fn gains_are_the_old_numbers(what: &str, g: &Game) -> u64 {
    let same = |x: &[f64], y: &[f64], of: &str| assert!(x.len() == y.len() && x.iter().zip(y).all(|(x, y)| x.to_bits() == y.to_bits()), "{what}, {of}: {x:?} and {y:?}");
    let (now, (ev, gain)) = (g.gains(), g.exploitability_two_walks());
    same(&now.ev, &ev, "EVs");
    same(&now.gain, &gain, "gains");
    same(&now.best, &g.best_response(), "best responses");
    same(&[now.held().unwrap()], &[theta_runtime::gains::worst_gain(&gain).unwrap()], "the worst");
    (0..g.ctx.n).for_each(|p| same(&g.hand_evs_from(p, &now.root[p]), &g.hand_evs(p), "hand EVs"));
    now.apart
}

/// Everything `g` measures of its answer is what the answer measures with every suit written out. Returns the reported gain, % of the pot's worth.
fn is_true(what: &str, args: &Value, g: &Game, how: How) -> f64 {
    let full = written_out(args, g, how);
    let unit = iso_unit(args);
    let near = |a: f64, b: f64, which: &str| assert!((a - b).abs() < 2e-5 * unit, "{what}, {which}: {a} on the reduced tree, {b} written out");
    let ((ev, gain), (ev2, gain2)) = (g.exploitability(), full.exploitability());
    let ((_, two), best, best2) = (g.exploitability_two_walks(), g.best_response(), full.best_response());
    for p in 0..g.ctx.n {
        near(ev[p], ev2[p], "ev");
        near(gain[p], gain2[p], "gain");
        near(two[p], gain2[p], "gain in two walks");
        near(best[p], best2[p], "best response");
        for (a, b) in g.hand_evs(p).iter().zip(full.hand_evs(p)) {
            assert!((a - b).abs() < 2e-4 * unit, "{what}: a hand of player {p}: {a} on the reduced tree, {b} written out");
        }
    }
    100.0 * worst(g) / unit
}

/// The pot, or what it is worth in prizes (about).
fn iso_unit(args: &Value) -> f64 {
    if args["equity"]["model"] == "chip_ev" { 10.0 } else { 4.0 }
}

/// Nothing keeps suit twins equal any more: a writer that forgot (no public call does this).
fn untie(n: &mut Node) {
    match n {
        Node::Action(a) => {
            a.twins = None;
            a.children.iter_mut().for_each(untie);
        }
        Node::Chance(c) => c.children.iter_mut().for_each(untie),
        Node::Terminal(_) => {}
    }
}

/// Player `p`'s suit twins set apart by hand at each of its decisions before a card is dealt: one of two plays the first action, the other the last.
fn part(g: &mut Game, p: usize) {
    fn go(n: &mut Node, p: usize, sums: bool) -> usize {
        let Node::Action(a) = n else { return 0 };
        let mut done = 0;
        if a.player == p {
            let pairs = a.twins.take().map_or(vec![], |t| t.pairs.clone());
            let na = a.actions.len();
            a.update(|r, s| {
                let row = if sums { s } else { r };
                let nh = row.len() / na;
                for &(h, first) in &pairs {
                    for i in 0..na {
                        row[i * nh + h as usize] = f32::from(u8::from(i == 0));
                        row[i * nh + first as usize] = f32::from(u8::from(i + 1 == na));
                    }
                }
            });
            done = pairs.len();
        }
        done + a.children.iter_mut().map(|c| go(c, p, sums)).sum::<usize>()
    }
    let sums = !g.last_iterate;
    assert!(go(&mut g.root, p, sums) > 0, "player {p} has no twins");
}

/// Two suits twice each, three of a suit, all of one, two pairs of suits alike, trips.
const TURNS: [&str; 5] = ["Ks8s4d7d", "Js8s4s7d", "8s6s5s2s", "KsKh4d7c", "7s7h7d2c"];

/// Any one player's twins set apart, of two, three and four, in every storage: each measured number is the real game's, and the count says that cards
/// were walked on their own. An equal answer walks none.
#[test]
fn twins_set_apart_by_hand_are_measured_as_they_play() {
    let storages = [(false, false), (true, false), (false, true), (true, true)];
    let mut k = 0;
    for n in 2..=4 {
        for (packed, low_memory) in storages {
            for p in 0..n {
                k += 1;
                let (board, equity) = (TURNS[k % 5], [json!({"model": "chip_ev"}), icm(), bounty()][k % 3].clone());
                let args = spot_with(n, board, equity, if n == 4 { TINY } else { RANGES });
                let how = How { packed, low_memory, bunching: k % 4 == 0, algorithm: if low_memory { CfrVariant::DcfrPlus } else { CfrVariant::Dcfr } };
                let what = format!("{n} players, {board} {}, {how:?}, player {p} parted", args["equity"]["model"]);
                let mut g = build(&args, true, how);
                (0..if n == 4 { 3 } else { 10 }).for_each(|_| g.iterate());
                is_true(&format!("{what}: before"), &args, &g, how);
                assert_eq!((gains_are_the_old_numbers(&what, &g), g.left_out_walks()), (0, 0), "{what}: equal twins are read from each other");
                part(&mut g, p);
                let said = is_true(&what, &args, &g, how);
                assert!(gains_are_the_old_numbers(&what, &g) > 0, "{what}: went unnoticed");
                eprintln!("{what}: {said:.3} %, {} left-out cards walked on their own", g.left_out_walks());
            }
        }
    }
}

/// All four of a rank: every suit stands for every other, a pair's six hands are one group and each river card left out is read through one of six swaps. On the river of such a board nothing is left out, so parted
/// hands cost no walk and the numbers are true all the same.
#[test]
fn four_of_a_rank_are_measured_as_they_play() {
    for n in 2..=4 {
        for (packed, low_memory) in [(false, false), (true, false), (false, true), (true, true)] {
            let algorithm = if low_memory { CfrVariant::DcfrPlus } else { CfrVariant::Dcfr };
            let how = How { packed, low_memory, algorithm, bunching: false };
            let args = spot(n, "JhJsJcJd", json!({"model": "chip_ev"}));
            let mut g = build(&args, true, how);
            (0..10).for_each(|_| g.iterate());
            is_true("quads, before", &args, &g, how);
            assert_eq!((g.left_out_walks(), twin_gap(&g).0), (0, 0.0));
            part(&mut g, n - 1);
            is_true(&format!("quads, {n} players, {how:?}, the last one parted"), &args, &g, how);
            assert!(g.left_out_walks() > 0, "{n} players: went unnoticed");
        }
        let args = spot(n, "JhJsJcJd2s", icm());
        let mut p = parse(&args).unwrap();
        p.cfg.iso_swaps = [true; 6];
        let mut g = Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 4 << 30, Some(false)).unwrap();
        assert!(!g.is_reduced(), "a river has nothing to leave out");
        (0..10).for_each(|_| g.iterate());
        is_true("a quads river", &args, &g, PLAIN);
        assert_eq!(g.left_out_walks(), 0);
    }
}

/// A flop: twins parted before the turn card and after it.
#[test]
fn a_flop_is_measured_through_both_deals() {
    for (n, board, packed) in [(3, "Ks8s4d", true), (4, "9s7s5s", false)] {
        let equity = if n == 4 { json!({"model": "chip_ev"}) } else { icm() };
        let (args, how) = (spot_with(n, board, equity, TINY), How { packed, ..PLAIN });
        let mut g = build(&args, true, how);
        (0..2).for_each(|_| g.iterate());
        is_true(&format!("{board}: before"), &args, &g, how);
        assert_eq!(g.left_out_walks(), 0);
        part(&mut g, n - 1);
        is_true(board, &args, &g, how);
        assert!(g.left_out_walks() > 0);
    }
}

/// Solves whose writers forgot to keep twins equal, nothing else touched: what they report is true, however far the twins have gone apart.
#[test]
fn solves_without_the_tie_report_what_they_give_up() {
    let chips = || json!({"model": "chip_ev"});
    for (n, packed, equity, bunching) in
        [(2, false, icm(), false), (3, false, icm(), false), (3, true, icm(), false), (3, false, chips(), false), (3, true, chips(), true), (4, false, icm(), false), (4, true, icm(), false), (4, true, chips(), true)]
    {
        let what = format!("{n} players, 16-bit {packed}, {}, bunching {bunching}", equity["model"]);
        let (args, how) = (spot_with(n, "7s7h7d2c", equity, if n == 4 { TINY } else { RANGES }), How { packed, bunching, ..PLAIN });
        let mut g = build(&args, true, how);
        untie(&mut g.root);
        (0..if n == 4 { 30 } else { 100 }).for_each(|_| g.iterate());
        let said = is_true(&what, &args, &g, how);
        eprintln!("{what}: {said:.4} %, twins up to {:.3} apart, {} cards walked", twin_gap(&g).0, g.left_out_walks());
        assert!(g.left_out_walks() > 0, "{what}: went unnoticed");
    }
}

/// Every kind of solve `support::untested_for_many` lets use the reduction: twins equal to the bit after a few iterations, no card walked on its own, and the numbers those of the
/// full tree. (The list and this test go through the same values: what is on it has been solved.)
#[test]
fn every_solve_on_the_list_is_tested() {
    let started = std::time::Instant::now();
    let (mut solved, mut refused) = (0, 0);
    for players in 2..=4 {
        for algorithm in theta_postflop::support::variants(theta_postflop::support::Solver::ManyCpu) {
            for payoff in [Payoff::Chips, Payoff::Rake, Payoff::Tournament] {
                for (packed, low_memory, bunching) in (0..8).map(|b| (b & 1 > 0, b & 2 > 0, b & 4 > 0)) {
                    let rows = if packed { Rows::Sixteen } else { Rows::F32 };
                    let ask = Ask { players, rows, sums: !low_memory, method: algorithm, payoff, bunching: bunching.then_some(BunchingMethod::Marginal), ..Ask::PLAIN };
                    if untested_for_many(&ask).is_some() {
                        refused += 1;
                        continue;
                    }
                    let how = How { packed, low_memory, algorithm, bunching };
                    let equity = if payoff == Payoff::Tournament { [icm(), bounty()][solved % 2].clone() } else { json!({"model": "chip_ev"}) };
                    let mut args = spot_with(players, TURNS[solved % 5], equity, TINY);
                    args["bets"]["bet"] = json!([]);
                    if payoff == Payoff::Rake {
                        args["rake"] = json!({"fraction": 0.05, "cap": 2});
                    }
                    let mut g = build(&args, true, how);
                    (0..if players == 4 { 2 } else { 4 }).for_each(|_| g.iterate());
                    is_true(&format!("{ask:?}"), &args, &g, how);
                    assert_eq!((g.left_out_walks(), twin_gap(&g).0), (0, 0.0), "{ask:?}");
                    solved += 1;
                    if solved % 72 == 0 {
                        eprintln!("{solved} solved: {players} players, {:.1} s", started.elapsed().as_secs_f64());
                    }
                }
            }
        }
    }
    eprintln!("{solved} solved, {refused} not on the list");
    assert_eq!(solved, 3 * 12 * 3 * 8);
}

/// Swaps, deals and weights that are not what the tree was reduced by are refused when a game is built (`verify_twins`): no measuring walk could notice them.
#[test]
fn a_tree_reduced_by_the_wrong_swap_is_refused() {
    type Plant = (&'static str, fn(&mut Game, usize), &'static str);
    fn turned(g: &Game, k: usize) -> usize {
        g.ctx.perm[1][k].iter().enumerate().position(|(h, &q)| q as usize != h && q != u32::MAX).unwrap()
    }
    fn deal(g: &mut Game) -> &mut theta_postflop::multiway::tree::ChanceNode {
        fn go(n: &mut Node) -> Option<&mut theta_postflop::multiway::tree::ChanceNode> {
            match n {
                Node::Action(a) => a.children.iter_mut().find_map(go),
                Node::Chance(c) => Some(&mut **c),
                Node::Terminal(_) => None,
            }
        }
        go(&mut g.root).unwrap()
    }
    let plants: [Plant; 5] = [
        ("a hand's twin is another hand", |g, k| { let h = turned(g, k); g.ctx.perm[1][k][h] = h as u32; }, "one for one"),
        ("a twin of another weight", |g, k| { let h = turned(g, k); g.ctx.init[1][h] *= 0.999; }, "one for one"),
        ("a card dealt twice", |g, _| { let c = deal(g); c.iso[0].0 = c.cards[0]; }, "twice"),
        ("a left-out card read from the wrong one", |g, _| { let c = deal(g); c.iso[0].1 = (c.iso[0].1 + 1) % c.cards.len() as u32; }, "does not play like it"),
        ("a left-out card read through another swap", |g, _| { let c = deal(g); c.iso[0].2 = (c.iso[0].2 + 1) % 6; }, "does not play like it"),
    ];
    for n in 2..=4 {
        let args = spot(n, "Ks8s4d7d", json!({"model": "chip_ev"}));
        for (what, plant, says) in &plants {
            let mut g = build(&args, true, PLAIN);
            g.verify_twins().unwrap();
            let k = deal(&mut g).iso[0].2 as usize;
            plant(&mut g, k);
            let e = g.verify_twins().expect_err(what);
            assert!(e.to_string().contains(says), "{n} players, {what}: {e}");
        }
    }
}

/// A best response installed against twins that part is worth what it says.
#[test]
fn an_installed_best_response_is_worth_what_it_says() {
    for (n, parted) in [(3, 1), (4, 3)] {
        let args = spot(n, "Ks8s4d7d", icm());
        let mut g = build(&args, true, PLAIN);
        (0..10).for_each(|_| g.iterate());
        part(&mut g, parted);
        let said = g.install_best_response(0);
        let is = written_out(&args, &g, PLAIN).ev()[0];
        assert!((said - is).abs() < 1e-4, "{n} players: {said} said, {is} written out");
    }
}

/// The same where the responder's own hands are nodelocked, one of a pair of twins only: the first of them, or the second.
#[test]
fn an_installed_best_response_beside_a_nodelock_is_worth_what_it_says() {
    for (n, parted) in [(3, 1), (4, 3)] {
        for second in [false, true] {
            let args = spot(n, "Ks8s4d7d", icm());
            let mut g = build(&args, true, PLAIN);
            (0..10).for_each(|_| g.iterate());
            let (pairs, na) = match &g.root {
                Node::Action(a) => (a.twins.as_ref().unwrap().pairs.clone(), a.actions.len()),
                _ => unreachable!(),
            };
            let mut mask = vec![false; 1326];
            for &(h, first) in &pairs {
                mask[g.ctx.hands[0][if second { h } else { first } as usize] as usize] = true;
            }
            let last: Vec<Vec<f32>> = (0..na).map(|i| vec![f32::from(u8::from(i + 1 == na)); 1326]).collect();
            // (`Game::lock` refuses it: put there by hand.)
            assert!(g.lock("", 0, &last, &mask).is_err());
            let Node::Action(a) = &mut g.root else { unreachable!() };
            let hands = &g.ctx.hands[0];
            let row = |i: usize| hands.iter().map(move |_| f32::from(u8::from(i + 1 == na)));
            a.lock = Some(Box::new(Lock { mask: hands.iter().map(|&c| mask[c as usize]).collect(), strategy: (0..na).flat_map(row).collect() }));
            part(&mut g, parted);
            let said = g.install_best_response(0);
            let is = written_out(&args, &g, PLAIN).ev()[0];
            assert!((said - is).abs() < 1e-4, "{n} players, the second twin locked {second}: {said} said, {is} written out");
        }
    }
}

/// A nodelock on a reduced tree: on one of two twins, or on both with other rows, it is refused and nothing changes; on both alike it is
/// taken, and the gain is the real game's. On the full tree any is taken. A file with a refused one is not opened into a reduced tree.
#[test]
fn a_nodelock_that_parts_twins_is_refused_on_a_reduced_tree() {
    use theta_postflop::multiway::save;
    for (n, packed) in [(3, false), (3, true), (4, false), (4, true)] {
        let (args, how) = (spot(n, "Ks8s4d7d", json!({"model": "chip_ev"})), How { packed, ..PLAIN });
        let mut g = build(&args, true, how);
        let Node::Action(a) = &g.root else { unreachable!() };
        let (h, first) = a.twins.as_ref().unwrap().pairs[0];
        let (h, first, na) = (g.ctx.hands[0][h as usize] as usize, g.ctx.hands[0][first as usize] as usize, a.actions.len());
        let only = |of: &[usize]| (0..1326).map(|c| of.contains(&c)).collect::<Vec<bool>>();
        let bets = |c: usize| (0..na).map(|i| (0..1326).map(|x| f32::from(u8::from((i == 0) == (x == c)))).collect()).collect::<Vec<Vec<f32>>>();
        let alike = bets(1326);
        g.lock("", 0, &alike, &only(&[h, first])).unwrap();
        let locked = |g: &Game| match &g.root {
            Node::Action(a) => a.lock.as_ref().map(|l| (l.mask.clone(), l.strategy.clone())),
            _ => None,
        };
        let taken = locked(&g);
        for (rows, mask) in [(&alike, only(&[h])), (&alike, only(&[first])), (&bets(h), only(&[h, first]))] {
            let e = g.lock("", 0, rows, &mask).expect_err("a lock that parts twins");
            assert!(e.to_string().contains("every suit"), "{e}");
            assert!(taken.is_some() && locked(&g) == taken, "the lock before it is gone");
        }
        (0..60).for_each(|_| g.iterate());
        let mut full = written_out(&args, &g, how);
        full.lock("", 0, &alike, &only(&[h, first])).unwrap();
        let (said, truly) = (g.exploitability().1, full.exploitability().1);
        assert!(said.iter().zip(&truly).all(|(a, b)| (a - b).abs() < 2e-4) && g.left_out_walks() == 0, "{n} players: {said:?} said, {truly:?} written out");
        full.lock("", 0, &alike, &only(&[h])).unwrap();
        // The same in a file (no public call writes one).
        let Node::Action(a) = &mut g.root else { unreachable!() };
        let place = g.ctx.hands[0].iter().position(|&c| c as usize == h).unwrap();
        a.lock.as_mut().unwrap().mask[place] = false;
        let mut file = std::io::Cursor::new(vec![]);
        save::save(&g, &json!({}), &mut file, save::Options::default()).unwrap();
        file.set_position(0);
        let e = save::install(&mut build(&args, true, how), &mut file).err().expect("a file whose lock parts twins");
        assert!(e.to_string().contains("every suit"), "{e}");
    }
}

/// Weights that tell a board from its twin are refused, and leave the game as it was.
#[test]
fn bunching_weights_that_tell_suits_apart_are_refused() {
    let args = spot(3, "Ks8s4d7d", json!({"model": "chip_ev"}));
    let mut g = build(&args, true, PLAIN);
    let hearts = |dead: u64| 1.0 + (0..13).filter(|r| dead >> (r * 4 + 2) & 1 == 1).count() as f64;
    assert!(g.set_bunching(2, &hearts).unwrap_err().to_string().contains("bunching weights"));
    assert!(g.ctx.bunching.is_none());
    build(&args, false, PLAIN).set_bunching(2, &hearts).unwrap();
}

/// The weights of real folders treat suit twins alike to the bit, counted one by one, in groups or sampled: no solve is refused for them.
#[test]
fn real_bunching_weights_are_taken_for_any_number_of_folders() {
    let ranges: Vec<_> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo", "33+:0.7,A5s-A2s:0.35,KQs,AKo:0.9", "22+,A2s+,KTs+,T9s,98s,A9o+", "77+,ATs+,KQs,AQo+", "22+,A4s+,K8s+,Q9s+,J9s+,AJo+"]
        .iter()
        .map(|r| theta_postflop::range::Range::parse(r).unwrap())
        .collect();
    for board in ["Ks8s4d", "7s7h2c", "Js8s4s7d"] {
        for folders in 1..=6 {
            for counting in [Counting::Auto, Counting::Sampled(5_000)] {
                let cards = theta_postflop::cards::parse_board(board).unwrap();
                let b = Bunching::build(&ranges[..folders], &cards, BunchingMethod::Marginal, counting).unwrap();
                for n in [3, 4] {
                    let mut g = build(&spot_with(n, board, json!({"model": "chip_ev"}), NARROW), true, PLAIN);
                    g.set_bunching(folders, &|dead| b.rho_mask(dead)).unwrap_or_else(|e| panic!("{board}, {folders} folders, {counting:?}, {n} players: {e}"));
                }
            }
        }
    }
}

/// The answer says when twins were played differently, and says nothing when they were not. An evaluator nobody tested with cards left out solves the whole tree and says so; where
/// that does not fit, the reduced one, and says that.
#[test]
fn the_answer_says_which_tree_was_solved() {
    let mut args = spot(3, "7s7h7d2c", json!({"model": "chip_ev"}));
    args["iterations"] = json!(4);
    args["compress"] = json!(false);
    let warned = |v: &Value| v["warnings"].as_array().map_or(String::new(), |w| w.iter().map(|x| x["message"].as_str().unwrap()).collect::<Vec<_>>().join(" | "));
    let plain = solve(args.clone()).unwrap();
    assert_eq!(warned(&plain), "");
    let mut full = args.clone();
    full["isomorphism"] = json!(false);
    let full = solve(full).unwrap();
    args["evaluator"] = json!("general");
    let general = solve(args.clone()).unwrap();
    let decisions = |v: &Value| v["action_nodes"].as_u64().unwrap();
    assert!(decisions(&plain) < decisions(&full) && decisions(&general) == decisions(&full));
    assert!(warned(&general).contains("every suit") && warned(&general).contains("general"), "{}", warned(&general));
    // An estimate alone counts that tree and says why.
    let mut ask = args.clone();
    ask["estimate_only"] = json!(true);
    let estimate = solve(ask.clone()).unwrap();
    assert!(estimate["action_nodes"] == general["action_nodes"] && warned(&estimate) == warned(&general), "{estimate}");
    ask["evaluator"] = json!("fast");
    assert_eq!(warned(&solve(ask).unwrap()), "");
    // Between the two sizes.
    let mb = |v: &Value| v["memory_mb"].as_f64().unwrap();
    args["memory_limit_mb"] = json!((mb(&plain) + mb(&full)) / 2.0);
    let tight = solve(args.clone()).unwrap();
    assert_eq!(decisions(&tight), decisions(&plain));
    assert!(warned(&tight).contains("not been tested") && warned(&tight).contains("memory"), "{}", warned(&tight));
    // A file solved in full does not turn into the smaller tree: where it does not fit it says what it needs.
    let dir = theta_runtime::tempdir::TempDir::new("suits-in-full");
    let file = dir.join("full.theta").to_string_lossy().into_owned();
    let mut save = args.clone();
    save.as_object_mut().unwrap().remove("memory_limit_mb");
    save["save"] = json!(file);
    solve(save).unwrap();
    let open = |limit: Value| theta_api::call("postflop_load_multiway", &json!({"file": file, "threads": 1, "memory_limit_mb": limit}));
    assert_eq!(decisions(&open(args["memory_limit_mb"].clone()).unwrap().json), decisions(&full));
    let e = open(json!(1)).unwrap_err();
    assert!(e.contains("MB"), "{e}");
    assert_eq!(decisions(&open(Value::Null).unwrap().json), decisions(&full));
    // The choice is the caller's where the call makes it.
    args["isomorphism"] = json!(false);
    args.as_object_mut().unwrap().remove("memory_limit_mb");
    assert_eq!(warned(&solve(args).unwrap()), "");
}
