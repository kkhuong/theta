//! A part of a hand solved on its own and put back (`Game::cut_out`, `Game::put_back`): what it must do to the whole hand, and what it must leave alone.

use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::cut_out::{CutOut, Entrance};
use theta_postflop::solver::{BuildOptions, Rule};
use theta_postflop::tree::{build_compact, build_without_sums, StreetSizes, TreeConfig};
use theta_postflop::{Action, Game, Node};

const POT: f64 = 100.0;
const RANGES: [&str; 2] = ["22+,A2s+,KTs+,QTs+,JTs,T9s,98s,AJo+,KQo", "55+,A8s+,K9s+,Q9s+,J9s+,T8s+,97s+,ATo+,KJo+"];

fn config(board: &str, stack: f64, bets: &[f64]) -> TreeConfig {
    let board = parse_board(board).unwrap();
    let mut cfg = TreeConfig { pot: POT, eff_stack: stack, cap: 2, ..Default::default() };
    for sizes in &mut cfg.sizes {
        for street in &mut sizes[board.len() - 3..] {
            *street = StreetSizes { bet: bets.to_vec(), raise: vec![60.0], allin: true, ..Default::default() };
        }
    }
    cfg.board = board;
    cfg
}

fn built(cfg: TreeConfig, opts: BuildOptions) -> Game {
    let r = RANGES.map(|t| Range::parse(t).unwrap());
    Game::with_options(cfg, [&r[0], &r[1]], opts).unwrap()
}

fn turn() -> Game {
    built(config("Kh9h5d2d", 250.0, &[66.0]), BuildOptions::default())
}

/// The two halves of a guarded solve, put back.
fn solve_on(g: &mut Game, path: &str, target: f64) {
    let halves = [0, 1].map(|player| {
        let mut half = g.cut_out(path, &[], Entrance::Guarded { player }).unwrap();
        half.solve(target, 2000, 25, &|| false);
        half
    });
    for (player, half) in halves.iter().enumerate() {
        g.put_back(path, half, [player == 0, player == 1]).unwrap();
    }
}

fn largest(x: [f64; 2]) -> f64 {
    x[0].max(x[1])
}

/// What each player can win at most against the other's strategy, in the whole hand.
fn can_win(g: &Game) -> Vec<f64> {
    g.gains(Rule::Average, false).best
}

/// Every decision's average strategy outside the subtree at `path`.
fn elsewhere(g: &Game, path: &str) -> Vec<Vec<u32>> {
    fn go(n: &Node, at: String, path: &str, g: &Game, out: &mut Vec<Vec<u32>>) {
        if at == path {
            return;
        }
        match n {
            Node::Action(a) => {
                out.push(g.strategy_at(&at).unwrap().1.iter().map(|x| x.to_bits()).collect());
                for (tok, c) in g.children_at(&at).unwrap().iter().zip(a.children.iter()) {
                    go(c, format!("{at}:{tok}"), path, g, out);
                }
            }
            Node::Chance(c) => {
                for (&card, c) in c.cards.iter().zip(c.children().iter()) {
                    go(c, format!("{at}:{}", theta_postflop::cards::card_str(card)), path, g, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    go(&g.root, "r:0".into(), path, g, &mut out);
    out
}

/// Early and late in the solve, in every kind of game: the decision gets exact, the whole hand no worse, and the rest stays bit for bit.
#[test]
fn the_decision_gets_exact_and_the_hand_no_worse() {
    let plain = |_: &mut Game| {};
    let icm = |g: &mut Game| g.set_icm([250.0, 600.0], &[90.0, 260.0], &[50.0, 30.0, 20.0]).unwrap();
    let rake = |g: &mut Game| (g.rake_fraction, g.rake_cap) = (0.05, 12.0);
    let folded = |g: &mut Game| {
        let b = g.cfg.board.clone();
        g.set_bunching(&Bunching::new(&[Range::parse("QQ+,AKs,76s").unwrap()], &b[..3], BunchingMethod::Marginal).unwrap()).unwrap();
    };
    let locked = |g: &mut Game| {
        let (player, now) = g.strategy_at("r:0:c:c:7c").unwrap();
        let n = g.t.hands[player].len();
        let rows: Vec<f32> = (0..now.len()).map(|i| if i < n { 0.8 } else { 0.2 }).collect();
        let mask: Vec<bool> = (0..n).map(|h| h % 3 == 0).collect();
        g.lock_strategy("r:0:c:c:7c", &rows, Some(&mask)).unwrap();
    };
    let all = |g: &mut Game| {
        icm(g);
        folded(g);
        locked(g);
    };
    type Rules<'a> = (&'a str, &'a dyn Fn(&mut Game));
    let cases: [Rules; 6] = [("chips", &plain), ("rake", &rake), ("ICM", &icm), ("folded cards", &folded), ("a nodelock", &locked), ("all of it", &all)];
    for (name, set) in cases {
        for iterations in [10, 200] {
            for path in ["r:0:c:c:7c", "r:0:b66:c:7c", "r:0:c:c:7c:b66"] {
                let mut g = turn();
                set(&mut g);
                (0..iterations).for_each(|_| g.iterate());
                let one = g.payoff.as_ref().map_or(POT, |t| t.swing(0)) / 100.0;
                let (before, rest, here) = (can_win(&g), elsewhere(&g, path), g.gains_at(path).unwrap());
                let pot = one * here.pot / POT;
                solve_on(&mut g, path, 0.02 * pot);
                let (after, now) = (can_win(&g), g.gains_at(path).unwrap());
                let what = format!("{name}, {iterations} iterations, {path}: the hand {before:?} -> {after:?}, here {:?} -> {:?}, one % {one}", here.gain, now.gain);
                assert!(largest(now.gain) < (0.5 * largest(here.gain)).max(0.15 * pot), "{what}");
                assert!((0..2).all(|p| after[p] <= before[p] + 2e-4 * one), "{what}");
                assert!(elsewhere(&g, path) == rest, "{what}: another decision was changed");
            }
        }
    }
}

/// A hand that is solved has little to lose, and a player who comes with other hands finds what an unguarded answer leaves open. (The spot where it was
/// found: docs/design/solve_on_from_here_2027-01-01.md.)
#[test]
fn the_guard_keeps_a_solved_hand_solved() {
    let mut cfg = config("AhKdQs7c", 200.0, &[66.0]);
    (cfg.cap, cfg.sizes[0][2].bet, cfg.sizes[1][2].bet) = (3, vec![33.0, 75.0], vec![33.0, 75.0]);
    let r = ["JTs,AKs,QQ,A5s,98s", "AA,KQs,JJ,T9s,A4s"].map(|t| Range::parse(t).unwrap());
    let whole = |guarded: bool| {
        let mut g = Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions::default()).unwrap();
        (0..300).for_each(|_| g.iterate());
        let before = largest(g.exploitability_per_player());
        let paths = g.children_at("r:0:b66:c").unwrap().into_iter().map(|c| format!("r:0:b66:c:{c}"));
        for path in paths.filter(|p| g.own_path(p).unwrap() == *p).collect::<Vec<_>>() {
            if guarded {
                solve_on(&mut g, &path, 0.02);
            } else {
                let mut piece = g.cut_out(&path, &[], Entrance::AsTheyCome).unwrap();
                piece.solve(0.02, 2000, 25, &|| false);
                g.put_back(&path, &piece, [true; 2]).unwrap();
            }
        }
        (before, largest(g.exploitability_per_player()))
    };
    let (open, guarded) = (whole(false), whole(true));
    assert!(open.1 > 3.0 * open.0, "unguarded it did no harm here, so this spot tests nothing: {open:?}");
    assert!(guarded.1 < 1.3 * guarded.0, "{guarded:?}");
}

/// The answer put back is the one a reader finds, in every storage; the numbers a cut-out has of itself are those of the hand.
#[test]
fn every_storage_takes_the_answer() {
    let path = "r:0:c:c:7c";
    let last = KernelOptions { variant: CfrVariant::DcfrPlus, last_iterate: true, ..Default::default() };
    let cfg = || config("Kh9h5d2d", 250.0, &[66.0]);
    let compact = || build_compact(|| built(cfg(), BuildOptions::default()));
    let games: [(&str, &dyn Fn() -> Game, f64); 5] = [
        ("f32", &turn, 0.03),
        ("16 bits", &|| built(cfg(), BuildOptions { compressed: true, isomorphic: true }), 0.03),
        ("low memory", &|| {
            let mut g = build_without_sums(turn);
            g.set_kernel_options(last);
            g
        }, 0.03),
        ("compact", &|| {
            let mut g = compact();
            g.set_kernel_options(last);
            g
        }, 1.0),
        ("compact with averages", &|| {
            let mut g = compact();
            g.enable_compact_sums().unwrap();
            g
        }, 1.0),
    ];
    for (name, make, within) in games {
        let mut g = make();
        (0..20).for_each(|_| g.iterate());
        g.park_last_iterate();
        let before = largest(g.gains_at(path).unwrap().gain);
        let mut piece = g.cut_out(path, &[], Entrance::AsTheyCome).unwrap();
        piece.solve(0.02, 2000, 25, &|| false);
        g.put_back(path, &piece, [true; 2]).unwrap();
        let (own, here) = (largest(piece.gains()), largest(g.gains_at(path).unwrap().gain));
        assert!(before > 3.0 && own <= 0.02 && here < within, "{name}: {before} before, {own} in the cut-out, {here} in the hand");
        // And the hand can be solved on from it.
        (0..50).for_each(|_| g.iterate());
        assert!(largest(g.exploitability_per_player()) < 3.0, "{name}: solved on");
    }
}

/// A cut-out at the very first decision with a size more is the spot with that size in its menu: the same tree, the same answer.
#[test]
fn a_size_more_is_the_size_in_the_menu() {
    let solved = |piece: &mut CutOut| {
        piece.solve(0.01, 4000, 50, &|| false);
        [0, 1].map(|p| piece.game.ev_fast()[p])
    };
    let small = built(config("Kh9h5d2d7c", 250.0, &[66.0]), BuildOptions::default());
    let mut more = small.cut_out("r:0", &[33.0], Entrance::AsTheyCome).unwrap();
    let Node::Action(a) = &more.game.root else { panic!() };
    assert_eq!(a.actions[..], [Action::Check, Action::Bet(66.0), Action::Bet(33.0), Action::Bet(250.0)]);
    let mut cfg = config("Kh9h5d2d7c", 250.0, &[66.0]);
    cfg.sizes[0][2].bet = vec![66.0, 33.0];
    let full = built(cfg, BuildOptions::default());
    // IP's first bet keeps its one size in both.
    let mut same = full.cut_out("r:0", &[], Entrance::AsTheyCome).unwrap();
    assert_eq!(more.game.root.count(), same.game.root.count());
    let (x, y) = (solved(&mut more), solved(&mut same));
    assert!((x[0] - y[0]).abs() < 0.02 && (x[1] - y[1]).abs() < 0.02, "{x:?} {y:?}");
}

/// Every decision of a hand can be cut out, at cards the tree left out too, and begins as it stands in the hand.
#[test]
fn every_decision_can_be_cut_out() {
    let mut g = turn();
    (0..10).for_each(|_| g.iterate());
    let mut seen = 0;
    let mut todo = vec![String::from("r:0")];
    while let Some(path) = todo.pop() {
        let (is_deal, acts) = match g.walk_path(&path).unwrap().node {
            Node::Action(_) => (false, true),
            Node::Chance(_) => (true, false),
            _ => continue,
        };
        if acts {
            let piece = g.cut_out(&path, &[], Entrance::AsTheyCome).unwrap_or_else(|e| panic!("{path}: {e}"));
            let v = g.walk_path(&path).unwrap();
            let (Node::Action(here), Node::Action(root)) = (v.node, &piece.game.root) else { panic!() };
            assert_eq!((here.player, here.pot, here.invested, &here.actions[..]), (root.player, root.pot, root.invested, &root.actions[..]), "{path}");
            assert_eq!(v.board, piece.game.cfg.board, "{path}");
            seen += 1;
        }
        let next = g.children_at(&path).unwrap();
        // One card of each suit at a deal: some of them are left out.
        todo.extend(next.iter().filter(|t| !is_deal || t.starts_with('7')).map(|t| format!("{path}:{t}")));
    }
    assert!(seen > 30, "{seen}");
}

#[test]
fn what_cannot_be_cut_out_says_why() {
    let mut g = turn();
    (0..5).for_each(|_| g.iterate());
    for (path, want) in [("r:0:c:c", "not a decision"), ("r:0:c:c:Kh", "Kh"), ("r:0:b66:f", "not a decision")] {
        let e = g.cut_out(path, &[], Entrance::AsTheyCome).err().unwrap();
        assert!(e.to_string().contains(want), "{path}: {e}");
    }
    let (_, rows) = g.strategy_at("r:0").unwrap();
    g.lock_strategy("r:0", &rows, None).unwrap();
    assert!(g.cut_out("r:0", &[33.0], Entrance::AsTheyCome).err().unwrap().to_string().contains("nodelocked"));
    g.set_trust(1, 0.5).unwrap();
    assert!(g.cut_out("r:0:c", &[], Entrance::AsTheyCome).err().unwrap().to_string().contains("trusted read"));
}
