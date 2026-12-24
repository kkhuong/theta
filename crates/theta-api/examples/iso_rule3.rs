//! The suit reduction 3-way against the full tree, on a solve to the default target (0.3 % of the pot): runouts built,
//! memory, time, EV and best-response gain per player, and the largest strategy gap for hands with real reach
//! (`iso_rule3 [boards, comma-separated] [most iterations]`).
//!
//! 40 bb: BTN opens to 2.2 bb, SB and BB call. BB ante 1 bb, posted on top of the big blind and dead: pot 7.6 bb. The BB
//! has 36.8 bb behind, the others 37.8. 100 chips a big blind.

use serde_json::json;
use std::time::Instant;
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::{showdown::Kind, solver::Game, tree::Node};

fn chance(n: &Node) -> Option<&theta_postflop::multiway::tree::ChanceNode> {
    match n {
        Node::Chance(c) => Some(c),
        Node::Action(a) => a.children.iter().find_map(chance),
        Node::Terminal(_) => None,
    }
}

fn runouts(n: &Node) -> usize {
    chance(n).map_or(1, |c| c.children.iter().map(runouts).sum())
}

struct Gap {
    max: f64,
    at: String,
    weighted: [f64; 2],
}

/// Both trees along the cards the reduced one built. `reach`: the full tree's, per hand, as a share of the starting
/// weight; a hand counts when it still has 5 % of it and every player 2 % of the range.
fn compare(g: &Game, a: &Node, b: &Node, reach: &[Vec<f32>], line: &str, gaps: &mut [Gap; 3], street: usize) {
    match (a, b) {
        (Node::Action(x), Node::Action(y)) => {
            let p = y.player;
            let n = g.ctx.hands[p].len();
            let (s, t) = (x.average_strategy(n), y.average_strategy(n));
            let real = reach.iter().all(|r| r.iter().sum::<f32>() > 0.02 * r.len() as f32);
            for h in (0..n).filter(|&h| real && reach[p][h] > 0.05) {
                let gap = (0..x.actions.len()).map(|k| f64::from((s[k * n + h] - t[k * n + h]).abs())).fold(0.0, f64::max);
                gaps[street].weighted[0] += gap * f64::from(reach[p][h]);
                gaps[street].weighted[1] += f64::from(reach[p][h]);
                if gap > gaps[street].max {
                    gaps[street].max = gap;
                    let (c, d) = theta_postflop::cards::combo_cards(g.ctx.hands[p][h] as usize);
                    gaps[street].at = format!("{}{} at {line}", theta_postflop::cards::card_str(c), theta_postflop::cards::card_str(d));
                }
            }
            for (k, act) in y.actions.iter().enumerate() {
                let mut r = reach.to_vec();
                r[p].iter_mut().zip(&t[k * n..]).for_each(|(x, q)| *x *= q);
                compare(g, &x.children[k], &y.children[k], &r, &format!("{line} {}", act.token(g.ctx.cfg.chip)), gaps, street);
            }
        }
        (Node::Chance(x), Node::Chance(y)) => {
            for (i, &c) in x.cards.iter().enumerate() {
                let j = y.cards.iter().position(|&d| d == c).unwrap();
                let mut r = reach.to_vec();
                for (p, r) in r.iter_mut().enumerate() {
                    g.ctx.card_hands[p][c as usize].iter().for_each(|&h| r[h as usize] = 0.0);
                }
                compare(g, &x.children[i], &y.children[j], &r, &format!("{line} {}", theta_postflop::cards::card_str(c)), gaps, street + 1);
            }
        }
        _ => {}
    }
}

fn main() {
    let boards = std::env::args().nth(1).unwrap_or("Ks7h2d,Ks7s2d".into());
    let most: usize = std::env::args().nth(2).and_then(|x| x.parse().ok()).unwrap_or(400);
    for board in boards.split(',') {
        let run = |iso: bool| {
            let p = parse(&json!({
                "board": board, "pot": 760, "isomorphism": iso, "cap": 1,
                "players": [
                    {"name": "SB", "stack": 3780, "range": "99-55,AJs-ATs,KTs+,QTs+,JTs,T9s,AQo"},
                    {"name": "BB", "stack": 3680, "range": "77-22,A9s-A2s,K9s-K7s,Q9s,J9s,98s,87s,KJo"},
                    {"name": "BTN", "stack": 3780, "range": "AA-99,77,22,AJs+,A5s-A2s,KTs+,QJs,AQo+"},
                ],
                "bets": {"flop": {"bet": [33], "raise": []}, "turn": {"bet": [], "raise": []}, "river": {"bet": [75], "raise": []}, "allin": false},
            }))
            .unwrap();
            let mut g = Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 6 << 30, Some(true)).unwrap();
            let (mut secs, mut done) = (0.0, 0);
            let (ev, gain) = loop {
                let t = Instant::now();
                (0..25).for_each(|_| g.iterate());
                secs += t.elapsed().as_secs_f64();
                done += 25;
                let e = g.exploitability();
                if done >= most || e.1.iter().all(|x| *x < 0.003 * 760.0) {
                    break e;
                }
            };
            println!(
                "{board} {}: {} runouts, {} decisions, {:.1} MB, {:.0} ms an iteration, {done} iterations; EV in bb SB {:.4} BB {:.4} BTN {:.4}; gain in % of the pot {:.3} {:.3} {:.3}",
                if iso { "reduced" } else { "full" }, runouts(&g.root), g.action_nodes, g.memory_bytes as f64 / 1e6, secs * 1e3 / done as f64,
                ev[0] / 100.0, ev[1] / 100.0, ev[2] / 100.0, gain[0] / 7.6, gain[1] / 7.6, gain[2] / 7.6
            );
            g
        };
        let (r, f) = (run(true), run(false));
        let mut gaps = [0; 3].map(|_| Gap { max: 0.0, at: String::new(), weighted: [0.0; 2] });
        let start: Vec<Vec<f32>> = f.ctx.init.iter().map(|w| vec![1.0; w.len()]).collect();
        compare(&f, &r.root, &f.root, &start, "", &mut gaps, 0);
        for (s, g) in ["flop", "turn", "river"].iter().zip(&gaps) {
            println!("{board} {s}: largest strategy gap {:.4} ({}), average {:.5}", g.max, g.at, g.weighted[0] / g.weighted[1].max(1e-9));
        }
    }
}
