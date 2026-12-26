//! The true gain of a 3-way answer solved with suits reduced: the answer written out on the full tree (every turn and
//! river card a child of its own) and measured there. A reduced tree's own gain assumes suit twins play alike, so it
//! cannot see them drift apart. Shared by multiway_iso_true_gain.rs and the measuring runs of results/3way_icm_baseline_2026-12-24.
#![allow(dead_code)]
use serde_json::{json, Value};
use std::collections::HashMap;
use theta_api::postflop::multiway::parse;
use theta_postflop::cards::{combo_cards, combo_index};
use theta_postflop::multiway::payoff::code_of;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{swap_card, EndKey, Node};

/// Payouts 40/25/15/10/6/4 $, three more stacks of 20, 45 and 110 at the table, no ante (the dead money is the pot).
pub fn icm() -> Value {
    json!({"model": "icm", "payouts": [40, 25, 15, 10, 6, 4]})
}
pub fn satellite() -> Value {
    json!({"model": "satellite", "seats": 4, "seat_value": 100})
}
pub fn bounty() -> Value {
    json!({"model": "icm", "payouts": [40, 25, 15, 10, 6, 4], "bounty": {"type": "progressive", "bounties": [12, 4, 7, 5, 5, 9], "factor": 0.5}})
}
pub fn fgs() -> Value {
    json!({"model": "fgs", "payouts": [40, 25, 15, 10, 6, 4], "depth": 1})
}
pub fn mtt() -> Value {
    json!({"model": "mtt_icm", "payouts": [250, 170, 120, 90, 70, 55, 45, 36, 30, 26, 23, 20, 18, 16, 15],
           "other_stacks": [15, 22, 30, 38, 45, 52, 60, 70, 80, 95, 110, 130, 150, 180, 210]})
}

/// The review's spot (theta/results/3way_icm_gpu_2026-12-24): pot 10, one bet of half the pot or all in.
pub fn spot(board: &str, stacks: [i64; 3], equity: Value) -> Value {
    spot_with(board, stacks, equity, ["AA,AK,AQ,KQ,QJ,JT,99", "KQ,QJ,JT,T9,77,AJ", "AK,AQ,KJ,QT,88,66"])
}

/// `spot` with narrower ranges: the tests' size (the engine before the fix fails on it as on the wide one).
pub fn small_spot(board: &str, stacks: [i64; 3], equity: Value) -> Value {
    spot_with(board, stacks, equity, ["AA,KQ,QJ,99", "QJ,JT,77,AJ", "AQ,QT,88"])
}

fn spot_with(board: &str, stacks: [i64; 3], equity: Value, ranges: [&str; 3]) -> Value {
    let streets = if board.replace(' ', "").len() == 6 {
        json!({"flop": {"bet": [50], "raise": [], "allin": true}, "turn": {"bet": [], "raise": [], "allin": true}, "river": {"bet": [], "raise": [], "allin": false}})
    } else {
        json!({"bet": [50], "raise": [], "allin": true})
    };
    let mut a = json!({"board": board, "pot": 10, "bets": streets, "cap": 1, "equity": equity, "threads": 4});
    let seated = a["equity"]["model"] == "fgs";
    a["players"] = (0..3)
        .map(|q| {
            let mut p = json!({"name": (["SB", "BB", "CO"][q]), "stack": stacks[q], "range": ranges[q]});
            if seated {
                p["seat"] = json!(([4, 5, 2])[q]);
            }
            p
        })
        .collect();
    if seated {
        a["table_stacks"] = json!([20, 45, stacks[2], 110, stacks[0], stacks[1]]);
        (a["big_blind"], a["small_blind"], a["ante"]) = (json!(1), json!(0.5), json!(0));
    } else if a["equity"]["model"] != "chip_ev" {
        a["others"] = json!([20, 45, 110]);
    }
    a
}

/// `args` as a game: suits reduced or not, 16-bit or f32. `whole`: the payoffs as they were until 2026-12-24 under a
/// tournament model, each player's whole equity in f32.
pub fn game(args: &Value, reduced: bool, packed: bool, whole: bool) -> Game {
    let mut a = args.clone();
    a["isomorphism"] = json!(reduced);
    let mut p = parse(&a).unwrap();
    if whole {
        p.payoff.baseline.fill(0.0);
    }
    Game::new_with(p.cfg, &p.ranges, &p.payoff, Kind::Fast, 6 << 30, Some(packed)).unwrap()
}

/// What the pot is worth, in the payoff's unit: the most a player gains by winning it checked down over losing it.
pub fn worth(args: &Value) -> f64 {
    let p = parse(args).unwrap();
    let key = EndKey { invested: vec![0; 3], folded: vec![false; 3] };
    let t = p.payoff.table(&key, &mut Default::default()).unwrap();
    let at = |s: [u32; 3], q: usize| t[code_of(&[Some(s[0]), Some(s[1]), Some(s[2])]) * 3 + q] as f64;
    let win = [[3, 1, 1], [1, 3, 1], [1, 1, 3]];
    (0..3).map(|q| at(win[q], q) - at(win[(q + 1) % 3], q)).fold(0.0, f64::max)
}

/// The reduced tree's average strategies written out on `full`, hands and cards followed through the suit swaps.
pub fn expand(red: &Game, full: &mut Game) {
    fn go(r: &Node, f: &mut Node, sig: [u8; 4], red: &Game, hands: &[Vec<u16>]) {
        let sc = |c: u8| c / 4 * 4 + sig[(c % 4) as usize];
        match (r, f) {
            (Node::Action(a), Node::Action(b)) => {
                let (rh, fh) = (&red.ctx.hands[a.player], &hands[a.player]);
                let at: HashMap<u16, usize> = rh.iter().enumerate().map(|(i, &c)| (c, i)).collect();
                let map: Vec<usize> = fh
                    .iter()
                    .map(|&c| {
                        let (x, y) = combo_cards(c as usize);
                        at[&(combo_index(sc(x), sc(y)) as u16)]
                    })
                    .collect();
                let nh = rh.len();
                let s = a.average_strategy(nh);
                b.update(|_, t| {
                    for i in 0..a.actions.len() {
                        for (h, &m) in map.iter().enumerate() {
                            t[i * nh + h] = s[i * nh + m];
                        }
                    }
                });
                for (x, y) in a.children.iter().zip(b.children.iter_mut()) {
                    go(x, y, sig, red, hands)
                }
            }
            (Node::Chance(a), Node::Chance(b)) => {
                let cards: Vec<u8> = b.cards.iter().copied().collect();
                for (y, &c) in b.children.iter_mut().zip(&cards) {
                    let k = sc(c);
                    if let Some(i) = a.cards.iter().position(|&x| x == k) {
                        go(&a.children[i], y, sig, red, hands)
                    } else {
                        let &(_, i, sw) = a.iso.iter().find(|x| x.0 == k).unwrap();
                        go(&a.children[i as usize], y, std::array::from_fn(|q| swap_card(sig[q], sw as usize)), red, hands)
                    }
                }
            }
            _ => {}
        }
    }
    let hands = full.ctx.hands.clone();
    go(&red.root, &mut full.root, [0, 1, 2, 3], red, &hands);
    full.iterations = red.iterations;
}

pub fn worst(g: &Game) -> f64 {
    g.exploitability().1.into_iter().fold(0.0, f64::max)
}

/// (true gain, EVs) of `g`'s answer: measured on the full tree in f32 with the equities net.
pub fn truth(args: &Value, g: &Game) -> (f64, Vec<f64>) {
    let mut full = game(args, false, false, false);
    expand(g, &mut full);
    let (ev, gain) = full.exploitability();
    (gain.into_iter().fold(0.0, f64::max), ev)
}

/// The furthest apart suit twins play (average strategies, 0 to 1), over the decisions where the swap still maps the
/// spot onto itself (no card of either suit dealt since the start) and the player holds both hands: (every hand,
/// hands reached at least 5 % of the time).
pub fn twin_gap(g: &Game) -> (f64, f64) {
    fn go(g: &Game, n: &Node, live: [bool; 6], reach: &[Vec<f64>], out: &mut (f64, f64)) {
        match n {
            Node::Terminal(_) => {}
            Node::Chance(c) => {
                for (x, &card) in c.children.iter().zip(c.cards.iter()) {
                    go(g, x, std::array::from_fn(|s| live[s] && swap_card(card, s) == card), reach, out);
                }
            }
            Node::Action(a) => {
                let nh = g.ctx.hands[a.player].len();
                let s = a.average_strategy(nh);
                for sw in (0..6).filter(|&s| live[s]) {
                    let perm = &g.ctx.perm[a.player][sw];
                    for h in 0..nh {
                        let t = perm[h] as usize;
                        if t <= h || t >= nh {
                            continue;
                        }
                        let d = (0..a.actions.len()).map(|i| (s[i * nh + h] - s[i * nh + t]).abs() as f64).fold(0.0, f64::max);
                        out.0 = out.0.max(d);
                        if reach[a.player][h].min(reach[a.player][t]) > 0.05 {
                            out.1 = out.1.max(d);
                        }
                    }
                }
                for (i, x) in a.children.iter().enumerate() {
                    let mut r = reach.to_vec();
                    for h in 0..nh {
                        r[a.player][h] *= s[i * nh + h] as f64;
                    }
                    go(g, x, live, &r, out);
                }
            }
        }
    }
    // The swaps the tree was reduced by: the ranges and the starting board stay as they are.
    let board = &g.ctx.cfg.board;
    let live: [bool; 6] = std::array::from_fn(|s| !g.ctx.perm[0][s].is_empty() && board.iter().all(|&c| board.contains(&swap_card(c, s))));
    let mut out = (0.0, 0.0);
    let one: Vec<Vec<f64>> = g.ctx.hands.iter().map(|h| vec![1.0; h.len()]).collect();
    go(g, &g.root, live, &one, &mut out);
    out
}
