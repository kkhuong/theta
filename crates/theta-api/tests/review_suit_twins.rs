//! Independent check of 3-way solves with suits reduced (review of 2026-12-24, results/3way_icm_baseline_2026-12-24, "Review").
//! It shares nothing with `iso_true`: the suit relabellings that leave the board and every range as they are come from
//! the 24 permutations of the suits (not from the engine's swap list), a decision of the full tree is looked up in the
//! reduced one by trying those relabellings on the cards dealt (not by following the reduced tree's list of left-out
//! cards), and the gain is measured on a tree built with every card, its payoffs net of a baseline worked out here.
//! Where several relabellings reach a solved decision, `pick` chooses which one is read: an answer that is a strategy
//! of the real game reads the same through all of them. It builds against the engine before the fix too.
use serde_json::{json, Value};
use std::collections::HashMap;
use theta_api::postflop::multiway::parse;
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::{combo_cards, combo_index, parse_board};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::method::CfrVariant;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::Node;
use theta_postflop::range::Range;

type Perm = [u8; 4];

fn perms() -> Vec<Perm> {
    let mut v = vec![];
    for a in 0..4u8 {
        for b in 0..4u8 {
            for c in 0..4u8 {
                for d in 0..4u8 {
                    if 1 << a | 1 << b | 1 << c | 1 << d == 15u8 {
                        v.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    v
}

fn card(p: &Perm, c: u8) -> u8 {
    c - c % 4 + p[(c % 4) as usize]
}

fn combo(p: &Perm, c: u16) -> u16 {
    let (a, b) = combo_cards(c as usize);
    combo_index(card(p, a), card(p, b)) as u16
}

/// The relabellings of the suits under which the spot is itself: the board as a set, and every player's hands' weights.
fn symmetries(args: &Value) -> Vec<Perm> {
    let board = parse_board(args["board"].as_str().unwrap()).unwrap();
    let p = parse(args).unwrap();
    perms()
        .into_iter()
        .filter(|s| board.iter().all(|&c| board.contains(&card(s, c))) && p.ranges.iter().all(|r| (0..1326u16).all(|c| r[c as usize] == r[combo(s, c) as usize])))
        .collect()
}

fn build(args: &Value, reduced: bool, packed: bool, kind: Kind) -> Game {
    let mut a = args.clone();
    a["isomorphism"] = json!(reduced);
    let p = parse(&a).unwrap();
    Game::new_with(p.cfg, &p.ranges, &p.payoff, kind, 8 << 30, Some(packed)).unwrap()
}

/// The full tree in f32 whose payoffs are net of this check's own baseline (the lowest f64 value of any end is not
/// needed: any constant near the values does), so that the measure itself has no whole equities in f32.
fn ruler(args: &Value, kind: Kind) -> Game {
    let mut a = args.clone();
    a["isomorphism"] = json!(false);
    let mut p = parse(&a).unwrap();
    if env("OWN_BASELINE", "0") == "1" {
        return Game::new_with(p.cfg, &p.ranges, &p.payoff, kind, 8 << 30, Some(false)).unwrap();
    }
    // Values with nothing taken off, then the mean of the player's values over all ends as the baseline.
    p.payoff.baseline.fill(0.0);
    let whole = Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, kind, 8 << 30, Some(false)).unwrap();
    let n = whole.ctx.n;
    for q in 0..n {
        let v: Vec<f64> = whole.ctx.payoffs.iter().flat_map(|t| t.iter().skip(q).step_by(n).map(|&x| x as f64)).filter(|&x| x != 0.0).collect();
        p.payoff.baseline[q] = v.iter().sum::<f64>() / v.len().max(1) as f64;
    }
    drop(whole);
    Game::new_with(p.cfg, &p.ranges, &p.payoff, kind, 8 << 30, Some(false)).unwrap()
}

/// The reduced answer's decision for the actions and cards on the way (`Err(card)`: dealt; `Ok(i)`: action i), if the
/// reduced tree solves exactly these cards.
fn find<'a>(root: &'a Node, path: &[Result<usize, u8>], s: &Perm) -> Option<&'a Node> {
    let mut n = root;
    for step in path {
        n = match (n, step) {
            (Node::Action(a), Ok(i)) => &a.children[*i],
            (Node::Chance(c), Err(k)) => &c.children[c.cards.iter().position(|&x| x == card(s, *k))?],
            _ => panic!("the two trees differ"),
        };
    }
    Some(n)
}

struct Writer<'a> {
    red: &'a Game,
    syms: &'a [Perm],
    /// Which of the relabellings that reach a solved decision is read: 0 the first, 1 the last, 2 by the path.
    pick: usize,
    index: Vec<HashMap<u16, usize>>,
    hands: Vec<Vec<u16>>,
    decisions: usize,
}

impl Writer<'_> {
    fn go(&mut self, node: &mut Node, path: &mut Vec<Result<usize, u8>>) {
        match node {
            Node::Terminal(_) => {}
            Node::Chance(c) => {
                let cards: Vec<u8> = c.cards.iter().copied().collect();
                assert!(c.iso.is_empty());
                for (x, k) in c.children.iter_mut().zip(cards) {
                    path.push(Err(k));
                    self.go(x, path);
                    path.pop();
                }
            }
            Node::Action(a) => {
                let ways: Vec<(&Perm, &Node)> = self.syms.iter().filter_map(|s| find(&self.red.root, path, s).map(|n| (s, n))).collect();
                assert!(!ways.is_empty(), "no relabelling reaches a solved decision");
                self.decisions += 1;
                let (s, from) = ways[match self.pick {
                    0 => 0,
                    1 => ways.len() - 1,
                    _ => (self.decisions * 7 + path.len()) % ways.len(),
                }];
                let Node::Action(from) = from else { panic!() };
                let nh = self.hands[a.player].len();
                let avg = from.average_strategy(nh);
                let to: Vec<usize> = self.hands[a.player].iter().map(|&c| self.index[a.player][&combo(s, c)]).collect();
                a.update(|_, sums| {
                    for (i, row) in sums.chunks_exact_mut(nh).enumerate() {
                        for (h, &t) in to.iter().enumerate() {
                            row[h] = avg[i * nh + t];
                        }
                    }
                });
                for (i, x) in a.children.iter_mut().enumerate() {
                    path.push(Ok(i));
                    self.go(x, path);
                    path.pop();
                }
            }
        }
    }
}

/// The largest gain any player has on the full tree against `red`'s answer.
fn true_gain(ruler: &mut Game, red: &Game, syms: &[Perm], pick: usize) -> f64 {
    let hands = ruler.ctx.hands.clone();
    let index = hands.iter().map(|h| h.iter().enumerate().map(|(i, &c)| (c, i)).collect()).collect();
    let mut w = Writer { red, syms, pick, index, hands, decisions: 0 };
    w.go(&mut ruler.root, &mut vec![]);
    ruler.exploitability().1.into_iter().fold(0.0, f64::max)
}

/// What the pot is worth to the player it is worth most to: all of it against none, with nothing more put in.
fn worth(args: &Value) -> f64 {
    let g = {
        let mut a = args.clone();
        a["bets"] = json!({"bet": [], "raise": [], "allin": false});
        a["isomorphism"] = json!(false);
        let mut p = parse(&a).unwrap();
        p.payoff.baseline.fill(0.0);
        let key = theta_postflop::multiway::tree::EndKey { invested: vec![0; 3], folded: vec![false; 3] };
        p.payoff.table(&key, &mut Default::default()).unwrap()
    };
    (0..3).map(|q| g.iter().skip(q).step_by(3).filter(|&&x| x != 0.0).fold((f64::MAX, f64::MIN), |(l, h), &x| (l.min(x as f64), h.max(x as f64)))).map(|(l, h)| h - l).fold(0.0, f64::max)
}

fn model(name: &str) -> Value {
    match name {
        "chip" => json!({"model": "chip_ev"}),
        "icm" => json!({"model": "icm", "payouts": [50, 30, 20, 12, 8]}),
        "sat" => json!({"model": "satellite", "seats": 3, "seat_value": 215}),
        "ko" => json!({"model": "icm", "payouts": [50, 30, 20, 12, 8], "bounty": {"type": "progressive", "bounties": [6, 10, 5, 5, 8], "factor": 0.5}}),
        m => panic!("no model {m}"),
    }
}

fn args(board: &str, stacks: [f64; 3], name: &str, ranges: [&str; 3]) -> Value {
    let flop = board.replace(' ', "").len() == 6;
    let bets = if flop {
        json!({"flop": {"bet": [33], "raise": [], "allin": false}, "turn": {"bet": [], "raise": [], "allin": true}, "river": {"bet": [], "raise": [], "allin": false}})
    } else {
        json!({"bet": [66], "raise": [], "allin": true})
    };
    let mut a = json!({"board": board, "pot": 12, "bets": bets, "cap": 1, "equity": model(name)});
    a["players"] = (0..3).map(|q| json!({"name": (["SB", "BB", "BTN"][q]), "stack": stacks[q], "range": ranges[q]})).collect();
    if name != "chip" {
        a["others"] = json!([33, 71]);
    }
    a
}

const NARROW: [&str; 3] = ["AA,TT,AJ,KJs,98s", "JJ,55,AT,QJs,87s", "99,AK,KTs,JTs,65s"];
const WIDE: [&str; 3] = ["AA,TT,44,AJ,KQ,KJs,98s,76s,A5s", "JJ,55,AT,KQs,QJ,87s,A4s,T9s", "99,33,AK,AQs,KTs,JT,65s,97s"];

/// What the players who folded held.
const FOLDS: [&str; 3] = ["22-66,A2s-A9s,K2s-K9s,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o-ATo,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    "22-44,A2s-A7s,K2s-K8s,Q2s-Q9s,J2s-J8s,T2s-T8s,92s-97s,A2o-A9o,K2o-KTo,Q2o-QTo,J2o-JTo,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    "22,A2s-A4s,K2s-K5s,Q2s-Q7s,J2s-J7s,T2s-T6s,92s-96s,A2o-A7o,K2o-K9o,Q2o-Q9o,J2o-J9o,T2o-T9o,92o+,82o+,72o+,62o+,52o+,42o+,32o"];

struct Row {
    said: f64,
    truly: [f64; 3],
}

/// `iters` iterations of the reduced tree, in % of the pot's worth: what it reports and its true gain (three readings).
/// `folded`: that many players folded before the flop, with the ranges `FOLDS` (3-way bunching, the marginal model).
fn run(a: &Value, packed: bool, low: bool, folded: usize, iters: &[u32]) -> Vec<(u32, Row)> {
    let syms = symmetries(a);
    let mut red = build(a, true, packed, Kind::Fast);
    red.algorithm = CfrVariant::parse(&env("ALG", "dcfr")).unwrap();
    if low {
        red.set_last_iterate();
    }
    let mut full = ruler(a, Kind::Fast);
    if folded > 0 {
        let r: Vec<Range> = (0..folded).map(|i| Range::parse(FOLDS[i % 3]).unwrap()).collect();
        let b = Bunching::new(&r, &parse_board(a["board"].as_str().unwrap()).unwrap(), BunchingMethod::Marginal).unwrap();
        red.set_bunching(folded, &|m| b.rho_mask(m)).unwrap();
        full.set_bunching(folded, &|m| b.rho_mask(m)).unwrap();
    }
    let w = worth(a);
    let mut out = vec![];
    for &k in iters {
        while red.iterations < k {
            red.iterate();
        }
        let said = 100.0 * red.exploitability().1.into_iter().fold(0.0, f64::max) / w;
        let truly = std::array::from_fn(|pick| 100.0 * true_gain(&mut full, &red, &syms, pick) / w);
        out.push((k, Row { said, truly }));
    }
    out
}

fn env(k: &str, d: &str) -> String {
    std::env::var(k).unwrap_or(d.into())
}

/// The measuring run: SPOTS="board/stacks/model/bits;..." (bits: 32, 16, or with `l` low memory), AT=iterations, WIDE=1,
/// FOLDED=players who folded before the flop (bunching), OWN_BASELINE=1: measured with the engine's baseline (the marginal
/// bunching model does not keep the weight of a deal from street to street, so what is taken off the payoffs moves values), ALG=the algorithm, ODD=0:AdKd:0.5 (a suit-dependent range).
#[test]
#[ignore = "a measuring run"]
fn measure() {
    let at: Vec<u32> = env("AT", "300").split(',').map(|x| x.parse().unwrap()).collect();
    let folded: usize = env("FOLDED", "0").parse().unwrap();
    let ranges = if env("WIDE", "0") == "1" { WIDE } else { NARROW };
    for spot in env("SPOTS", "7s7h7d2c/20,30,25/icm/16").split(';') {
        let f: Vec<&str> = spot.split('/').collect();
        let st: Vec<f64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        let mut a = args(f[0], [st[0], st[1], st[2]], f[2], ranges);
        // ODD="player:hands": hands added to one player's range that treat the suits differently.
        if let Some((q, hands)) = env("ODD", "").split_once(':') {
            let q: usize = q.parse().unwrap();
            a["players"][q]["range"] = json!(format!("{},{hands}", ranges[q]));
        }
        let (packed, low) = (f[3].starts_with("16"), f[3].ends_with('l'));
        for (k, r) in run(&a, packed, low, folded, &at) {
            println!("| {} | {} | {} | {} | {} suit maps | {k} | {:.4} | {:.4} | {:.4} | {:.4} |", f[0], f[1], f[2], f[3], symmetries(&a).len(), r.said, r.truly[0], r.truly[1], r.truly[2]);
        }
    }
}

/// Time per iteration of the reduced tree: SPOTS as `measure`, AT=iterations (after two that are not timed).
#[test]
#[ignore = "a timing run"]
fn time() {
    let k: u32 = env("AT", "20").parse().unwrap();
    let ranges = if env("WIDE", "0") == "1" { WIDE } else { NARROW };
    for spot in env("SPOTS", "Td6d5h/50,40,60/icm/16").split(';') {
        let f: Vec<&str> = spot.split('/').collect();
        let st: Vec<f64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        let mut g = build(&args(f[0], [st[0], st[1], st[2]], f[2], ranges), true, f[3].starts_with("16"), Kind::Fast);
        (0..2).for_each(|_| g.iterate());
        let t = std::time::Instant::now();
        (0..k).for_each(|_| g.iterate());
        println!("| {spot} | {:.3} |", 1e3 * t.elapsed().as_secs_f64() / k as f64);
    }
}

/// Small spots of the check, one of each kind of board: the answer reads the same through every relabelling, and the
/// gain reported is the gain on the full tree. All but the river (nothing reduced there) fail on the engine before the fix.
#[test]
fn the_reduced_answer_holds_on_the_full_tree() {
    for (board, st, name, packed) in [
        ("Td6d5h2h", [14.0, 9.0, 21.0], "icm", true),
        ("Jc7c3cQd", [30.0, 30.0, 30.0], "ko", false),
        ("9d6d4d2d", [100.0, 100.0, 100.0], "sat", true),
        ("QcQd8h3s", [11.0, 60.0, 35.0], "icm", false),
        ("4c4d4hAs", [25.0, 18.0, 40.0], "chip", true),
        ("Kc8d4h2s7c", [50.0, 40.0, 60.0], "icm", true),
    ] {
        let a = args(board, st, name, NARROW);
        for (k, r) in run(&a, packed, false, 0, &[80]) {
            let what = format!("{board} {name} 16-bit {packed} at {k}: reported {:.4} %, true {:?} %", r.said, r.truly);
            eprintln!("{what}");
            assert!(r.truly.iter().all(|t| (t - r.said).abs() < 2e-3), "{what}");
        }
    }
}
