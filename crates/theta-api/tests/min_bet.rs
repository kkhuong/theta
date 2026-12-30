//! No bet after the flop is smaller than one big blind and no raise smaller than no-limit's smallest, where the big blind is known (theta-study `spots::min_bet`).
//! Counted here from the actions alone, apart from the engine's rules. The program's own rules, not HRC's: a program of its own.

use serde_json::{json, Value};
use theta_api::postflop::multiway::inputs::Inputs as Many;
use theta_postflop::multiway::solver::Algorithm;
use theta_postflop::multiway::tree as many;
use theta_postflop::tree::{Action, Node};
use theta_study::spots::resolved::Inputs;

/// The program's own rules; they are the whole process's, so one test at a time.
fn fixed() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_CACHE", "off");
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    one
}

#[derive(Clone, Copy, Debug)]
enum Play {
    Fold,
    Check,
    Call,
    /// To this total on the street, chips.
    Bet(f64),
}

/// A street as far as the actions tell it, chips: (behind when it began, put in on it, still in) by player, who has acted, the last full raise.
#[derive(Clone)]
struct Street {
    seats: Vec<(f64, f64, bool)>,
    acted: Vec<bool>,
    last: f64,
}

/// What a tree has: its lines, and how many bets there are below a big blind or below the smallest raise that are not all-in, or raises of
/// who may only call.
#[derive(Default)]
struct Seen {
    lines: Vec<String>,
    bets: usize,
    illegal: usize,
}

const NEAR: f64 = 1e-6;

impl Seen {
    fn act(&mut self, s: &Street, p: usize, play: Play, big: f64) -> Street {
        let mut s = s.clone();
        let top = s.seats.iter().fold(0.0f64, |m, x| m.max(x.1));
        match play {
            Play::Fold => s.seats[p].2 = false,
            Play::Check => {}
            Play::Call => s.seats[p].1 = top.min(s.seats[p].0),
            Play::Bet(to) => {
                let up = to - top;
                // All-in: nothing behind, or nobody can put in more.
                let reach = s.seats.iter().enumerate().filter(|(q, x)| *q != p && x.2).fold(0.0f64, |m, (_, x)| m.max(x.0));
                self.bets += 1;
                // Who has acted may raise again only facing a full bet or raise (TDA rule 49-A): an all-in of half a big blind opens nothing.
                self.illegal += usize::from(s.acted[p] && top - s.seats[p].1 < s.last.max(big) - NEAR);
                self.illegal += usize::from(up < s.last.max(big) - NEAR && to < s.seats[p].0.min(reach) - NEAR);
                s.last = s.last.max(up);
                s.seats[p].1 = to;
            }
        }
        s.acted[p] = true;
        s
    }

    fn deal(s: &Street) -> Street {
        Street { seats: s.seats.iter().map(|x| (x.0 - x.1, 0.0, x.2)).collect(), acted: vec![false; s.seats.len()], last: 0.0 }
    }

    fn two(&mut self, n: &Node, s: &Street, line: &str, big: f64) {
        match n {
            Node::Action(a) => {
                for (x, c) in a.actions.iter().zip(a.children.iter()) {
                    let play = match *x {
                        Action::Fold => Play::Fold,
                        Action::Check => Play::Check,
                        Action::Call => Play::Call,
                        Action::Bet(t) => Play::Bet(t),
                    };
                    let next = self.act(s, a.player, play, big);
                    self.two(c, &next, &format!("{line} {}{play:?}", a.player), big);
                }
            }
            Node::Chance(c) => c.built_children().iter().for_each(|n| self.two(n, &Self::deal(s), &format!("{line} /"), big)),
            _ => self.lines.push(line.into()),
        }
    }

    fn many(&mut self, n: &many::Node, s: &Street, line: &str, big: f64, chip: f64) {
        match n {
            many::Node::Action(a) => {
                for (x, c) in a.actions.iter().zip(a.children.iter()) {
                    let play = match *x {
                        many::Act::Fold => Play::Fold,
                        many::Act::Check => Play::Check,
                        many::Act::Call => Play::Call,
                        many::Act::Bet(t) => Play::Bet(t as f64 / chip),
                    };
                    let next = self.act(s, a.player, play, big);
                    self.many(c, &next, &format!("{line} {}{play:?}", a.player), big, chip);
                }
            }
            many::Node::Chance(c) => c.children.iter().for_each(|n| self.many(n, &Self::deal(s), &format!("{line} /"), big, chip)),
            many::Node::Terminal(_) => self.lines.push(line.into()),
        }
    }
}

/// The tree of a call, and after a few iterations the largest gains, to the bit.
fn tree(args: &Value, stacks: &[f64], big: f64) -> (Seen, String) {
    let mut seen = Seen::default();
    let start = Street { seats: stacks.iter().map(|&x| (x, 0.0, true)).collect(), acted: vec![false; stacks.len()], last: 0.0 };
    if stacks.len() == 2 {
        let mut g = Inputs::of_call(args).unwrap_or_else(|e| panic!("{args}: {e}")).game(Default::default()).unwrap();
        seen.two(&g.root, &start, "", big);
        (0..3).for_each(|_| g.iterate());
        (seen, format!("{:?}", g.exploitability_fast()))
    } else {
        let mut g = Many::of_call(args).unwrap_or_else(|e| panic!("{args}: {e}")).game(Algorithm::Dcfr, 1 << 30, Some(false)).unwrap();
        seen.many(&g.root, &start, "", big, g.ctx.cfg.chip as f64);
        (0..2).for_each(|_| g.iterate());
        (seen, format!("{:?}", g.exploitability()))
    }
}

/// The same numbers on every run (a linear congruence; the high bits).
struct Dice(u64);
impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len() as u64) as usize].clone()
    }
}

#[test]
fn no_bet_is_below_a_big_blind() {
    let _one = fixed();
    let mut d = Dice(20261230);
    let (mut legal_already, mut lifted, mut bets) = (0, 0, 0);
    for k in 0..300 {
        let n = d.of(&[2, 2, 3, 3, 4]);
        // In big blinds, and the same in chips of a hundredth and of $5.
        let big = d.of(&[1.0, 1.0, 100.0, 5.0]);
        let bb = |x: u64| x as f64 / 10.0 * big;
        let pot = bb(15 + d.below(186));
        let stacks: Vec<f64> = if n == 2 { vec![bb(5 + d.below(400)); 2] } else { (0..n).map(|_| bb(5 + d.below(400))).collect() };
        let river = n == 4 || d.below(3) > 0;
        let board = if river { "Kh9h5d2d3c" } else { "Kh9h5d2d" };
        let mut sizes = |of: &[f64], most: u64| { let mut v: Vec<f64> = (0..1 + d.below(most)).map(|_| d.of(of)).collect(); v.sort_by(f64::total_cmp); v.dedup(); v };
        let (bet, raise) = (sizes(&[5.0, 10.0, 20.0, 33.0, 50.0, 75.0, 130.0], if river { 4 } else { 2 }), sizes(&[10.0, 25.0, 50.0, 60.0, 100.0], if river { 2 } else { 1 }));
        let mut a = json!({"board": board, "pot": pot, "small_blind": big / 2.0, "big_blind": big, "ante": 0, "bunching": "none", "cap": if river { 3 } else { 2 }});
        let hands = ["KK,AhQh", "99,QJs", "AKs,88", "55,JTs"];
        if n == 2 {
            (a["stack"], a["oop_range"], a["ip_range"], a["chip_unit"]) = (json!(stacks[0]), json!(hands[0]), json!(hands[1]), json!(big / 100.0));
            a["bets"] = json!({"turn": {"bet": bet, "raise": raise}, "river": {"bet": bet, "raise": raise}});
        } else {
            a["players"] = stacks.iter().zip(hands).map(|(s, h)| json!({"stack": s, "range": h})).collect();
            (a["bets"], a["round_to"]) = (json!({"bet": bet, "raise": raise, "allin": true}), json!(big / 100.0));
        }
        let (now, answer) = tree(&a, &stacks, big);
        assert_eq!(now.illegal, 0, "{k}: {a}");
        bets += now.bets;
        a["caps"] = json!({"min_bet": "none"});
        let (free, as_before) = tree(&a, &stacks, big);
        if free.illegal == 0 {
            legal_already += 1;
            let other = now.lines.iter().zip(&free.lines).find(|(a, b)| a != b);
            assert!(other.is_none() && now.lines.len() == free.lines.len(), "{k}: a tree that was legal already is another: {other:?} {a}");
            assert_eq!(answer, as_before, "{k}: another answer: {a}");
        } else {
            lifted += 1;
            let mut once = now.lines.clone();
            once.sort();
            once.dedup();
            assert!(!river || once.len() == now.lines.len(), "{k}: a size twice: {a}");
        }
    }
    println!("{bets} bets; {legal_already} trees were legal already, {lifted} were not");
    assert!(legal_already > 40 && lifted > 100, "{legal_already} {lifted}");
}

/// The training data: every recipe and every trial kind. (Small ranges, nobody folded: neither moves a bet.)
#[test]
fn no_recipe_of_the_data_has_a_bet_below_a_big_blind() {
    use theta_api::datagen::{call, mixes};
    let _one = fixed();
    let kinds = mixes::parse(include_str!("../../../datagen/fixtures/kinds.json")).unwrap();
    let judged = mixes::parse(include_str!("../../../datagen/fixtures/judge_kinds.json")).unwrap();
    let (mut trees, mut bets) = (0, 0);
    for m in mixes::builtin().iter().chain(&kinds).chain(&judged) {
        for n in 0..3 {
            let d = m.draw.drawn(n).unwrap();
            let (_, mut a) = call::call(&d, &m.solve, &m.engine).unwrap();
            let big = d.table.blinds.bb;
            assert_eq!(a["caps"], json!({"min_bet": big}), "{} spot {n}", m.entry.name);
            a["bunching"] = json!("none");
            let few = ["AA,KQs", "QQ,JTs", "TT,98s", "77,65s"];
            let stacks: Vec<f64> = if d.players.len() == 2 {
                (a["oop_range"], a["ip_range"]) = (json!(few[0]), json!(few[1]));
                vec![d.players.iter().fold(f64::INFINITY, |x, p| x.min(p.1)); 2]
            } else {
                a["players"].as_array_mut().unwrap().iter_mut().zip(few).for_each(|(p, r)| p["range"] = json!(r));
                d.players.iter().map(|p| p.1).collect()
            };
            let seen = tree(&a, &stacks, big).0;
            assert_eq!(seen.illegal, 0, "{} spot {n}: {a}", m.entry.name);
            (trees, bets) = (trees + 1, bets + seen.bets);
        }
    }
    println!("{trees} trees of the data, {bets} bets");
    assert!(trees > 100 && bets > 0);
}

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

fn two(more: Value) -> Value {
    let mut a = json!({"board": "Kh9h5d2d3c", "pot": 2, "stack": 20, "ante": 0, "oop_range": "KK,AhQh", "ip_range": "99,QJs", "bunching": "none", "chip_unit": 0.01, "max_iterations": 10,
        "bets": {"river": {"bet": "10,20,33,75", "raise": "60"}}});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

fn three(more: Value) -> Value {
    let mut a = json!({"board": "Kh9h5d2d3c", "pot": 2, "ante": 0, "bunching": "none", "round_to": 0.01, "iterations": 10, "bets": {"bet": [10, 20, 33, 75]},
        "players": [{"stack": 20, "range": "KK"}, {"stack": 20, "range": "99"}, {"stack": 20, "range": "AKs"}]});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

/// The smallest bet that ends up in the list of a call, two players and three.
fn used(more: Value) -> [Value; 2] {
    let list = |v: Value| v["tree"]["caps"]["min_bet"].clone();
    [list(json!(Inputs::of_call(&two(more.clone())).unwrap())), list(json!(Many::of_call(&three(more)).unwrap()))]
}

#[test]
fn who_has_which_smallest_bet() {
    let _one = fixed();
    for (more, smallest) in [
        (json!({"big_blind": 1}), json!(1.0)),
        (json!({"big_blind": 1, "caps": {"max_bet": 9}}), json!(1.0)),
        (json!({"big_blind": 1, "caps": {"min_bet": 3}}), json!(3.0)),
        (json!({"big_blind": 1, "caps": {"min_bet": "none"}}), Value::Null),
        // Nobody says what a big blind is.
        (json!({}), Value::Null),
        (json!({"caps": {"min_bet": 0.5}}), json!(0.5)),
        // A cash game has blinds and, with three of them, a smallest bet of its own; a call may play it at others.
        (json!({"cash": "wa-1-3"}), json!(3.0)),
        (json!({"cash": "wa-3-5-10"}), json!(10.0)),
        (json!({"cash": "wa-1-3", "big_blind": 5}), json!(5.0)),
    ] {
        assert_eq!(used(more.clone()), [smallest.clone(), smallest], "{more}");
    }
    let said = [Inputs::of_call(&two(json!({"big_blind": 1, "caps": {"min_bet": 0.5}}))).unwrap_err(), Many::of_call(&three(json!({"big_blind": 1, "caps": {"min_bet": 0.5}}))).err().unwrap()];
    assert!(said.iter().all(|e| e.contains("less than the big blind, 1")), "{said:?}");
    // Pio's algorithms: Pio's tree, whatever the blinds are.
    for more in [json!({"big_blind": 1}), json!({"big_blind": 1, "caps": {"min_bet": 0.5}})] {
        let mut a = two(more);
        a["algorithm"] = json!("pio_cfr");
        let r = call("postflop_solve", &a).unwrap();
        assert_eq!(r["tree"].get("smallest_bet"), a["caps"].get("min_bet"));
    }
}

/// Four sizes under a big blind are one bet of it; the answer says so; a file keeps what it was solved with, also none, and goes on with it.
#[test]
fn the_answer_and_the_file_say_it() {
    let _one = fixed();
    let dir = theta_runtime::tempdir::TempDir::new("min-bet");
    for (op, load, call_of) in [("postflop_solve", "postflop_load", two as fn(Value) -> Value), ("postflop_solve_multiway", "postflop_load_multiway", three)] {
        let bets = |r: &Value| -> Vec<f64> {
            let first = if op == "postflop_solve" { &r["root"]["actions"] } else { &r["nodes"][0]["actions"] };
            first.as_array().unwrap().iter().filter_map(|a| a["token"].as_str().or(a["action"].as_str()).or(a.as_str())?.strip_prefix('b')?.parse().ok()).collect()
        };
        for (word, smallest) in [(json!({"big_blind": 1}), json!(1.0)), (json!({"big_blind": 1, "caps": {"min_bet": "none"}}), Value::Null)] {
            let mut a = call_of(word);
            let path = dir.path().join(format!("{op}-{smallest}.theta"));
            a["save"] = json!(path);
            let r = call(op, &a).unwrap();
            let said = if op == "postflop_solve" { &r["tree"]["smallest_bet"] } else { &r["smallest_bet"] };
            assert_eq!(said, &smallest, "{op}");
            let sizes = bets(&r);
            assert_eq!(sizes.len(), if smallest.is_null() { 4 } else { 2 }, "{op}: {sizes:?} {}", r["root"]);
            let opened = call(load, &json!({"file": path})).unwrap();
            assert_eq!(bets(&opened), sizes, "{load}");
        }
    }
}

/// A file of before has no smallest bet and names none: opened and solved again as the file it is, it keeps its bets. Its settings as a new solve play by the rule,
/// and the answer says so, where the tree is another. A file that says "none" gives the word back and stays its tree.
#[test]
fn a_file_of_before_solved_as_a_new_spot_says_what_changed() {
    let _one = fixed();
    let dir = theta_runtime::tempdir::TempDir::new("min-bet-before");
    let bets = |op: &str, r: &Value| -> usize {
        let first = if op == "postflop_solve" { &r["root"]["actions"] } else { &r["nodes"][0]["actions"] };
        first.as_array().unwrap().len() - 1
    };
    for (op, load, call_of) in [("postflop_solve", "postflop_load", two as fn(Value) -> Value), ("postflop_solve_multiway", "postflop_load_multiway", three)] {
        // (Spot, sizes of the file, sizes as a new solve, whether that is said.)
        for (k, (more, before, now, said)) in [
            (json!({"big_blind": 1}), 4, 2, true),
            (json!({"big_blind": 1, "caps": {"min_bet": "none"}}), 4, 4, false),
            (json!({"big_blind": 1, "pot": 20, "bets": if op == "postflop_solve" { json!({"river": {"bet": "33,75", "raise": "60"}}) } else { json!({"bet": [33, 75], "raise": [60]}) }}), 2, 2, false),
        ].into_iter().enumerate() {
            let mut a = call_of(more);
            let path = dir.path().join(format!("{op}-{k}.theta"));
            a["save"] = json!(path);
            // By HRC's rules nothing is filled in: under chip EV that is a file of before.
            theta_preflop::compat::set(theta_preflop::compat::Compat::Hrc);
            assert_eq!(bets(op, &call(op, &a).unwrap()), before);
            theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
            let opened = call(load, &json!({"file": path})).unwrap();
            assert_eq!(bets(op, &opened), before, "{op} {k}: opened");
            assert!(!opened.to_string().contains("smallest bet ("), "{op} {k}: an opened file is as it is");
            assert_eq!(opened["spot"]["caps"].get("min_bet"), a["caps"].get("min_bet"), "{op} {k}: the settings given back");
            if op == "postflop_solve" {
                assert_eq!(bets(op, &call(load, &json!({"file": path, "resolve": true})).unwrap()), before, "{k}: solved again as the file");
            }
            let mut spot = opened["spot"].clone();
            spot[if op == "postflop_solve" { "max_iterations" } else { "iterations" }] = json!(5);
            let new = call(op, &spot).unwrap();
            assert_eq!(bets(op, &new), now, "{op} {k}: a new solve");
            assert_eq!(new["warnings"].to_string().contains("smallest bet (1 chips)"), said, "{op} {k}: {}", new["warnings"]);
        }
        // A largest bet under a big blind leaves no bet at all: refused, in both.
        for cap in ["max_bet", "max_bet_total"] {
            let e = call(op, &call_of(json!({"big_blind": 1, "caps": {cap: 0.5}}))).unwrap_err();
            assert!(e.contains("nobody could bet"), "{op}: {e}");
        }
    }
}
