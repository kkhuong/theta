//! Why a solve jumps late: interventions on the regrets from outside the engine (results/late_jumps_2026-12-24).
//!
//!   jump_cause BOARD BEHIND_BB avg|low ITERATIONS EVERY EXPERIMENT [FROM TO]
//!
//! The spots of `late_jumps` (2-way). EXPERIMENT, applied between iterations:
//! - `base`: nothing. `nudge:K`: IP's range weights times 1 - K x 2^-23.
//! - `scale:T:F`: at iteration T every regret times F, once. The strategies stay the same bits; only the size of the regrets the next
//!   updates are added to changes, so F > 1 makes every later step smaller.
//! - `nodisc:T`: from T on the positive regrets are not discounted (the iteration's discount is divided out first).
//! - `floor:C`: a hand's positive regrets are scaled up together when their sum falls under C times its highest sum so far.
//! - `ref`: the engine's f64 walk (`iterate_reference`; regrets still stored as f32).
//!
//! Prints `[iteration, returned, current]` checks and, with FROM TO, one line per iteration of what moved: the change of the
//! current strategy (reach-weighted, per street), its cosine with the change before it (-1: each iteration undoes the last),
//! the median step size, and the decision and hand that moved most with their regrets.

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Tables};
use theta_postflop::tree::{build_without_sums, ActionNode, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn build(board: &str, behind: f64, mode: &str, nudge: u32) -> Game {
    let cards = parse_board(board).unwrap();
    let street = |bet: &[f64]| StreetSizes { bet: bet.to_vec(), raise: vec![60.0], reraise: vec![], donk: None, allin: true };
    let first: &[f64] = if cards.len() == 4 { &[33.0, 75.0] } else { &[75.0] };
    let river: &[f64] = if cards.len() == 5 { &[33.0, 75.0] } else { &[75.0] };
    let menu = [street(&[33.0]), street(first), street(river)];
    let cap = if cards.len() == 3 { 2 } else { 3 };
    let cfg = TreeConfig { board: cards, pot: 55.0, eff_stack: behind * 10.0, sizes: [menu.clone(), menu], cap, allin_threshold: 0.2, chip_unit: 0.01, ..Default::default() };
    let (o, mut i) = (Range::parse(BB).unwrap(), Range::parse(BTN).unwrap());
    i.0.iter_mut().for_each(|w| *w *= 1.0 - nudge as f32 * f32::EPSILON);
    let make = || Game::with_options(cfg, [&o, &i], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    if mode == "low" {
        let mut g = build_without_sums(make);
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        g
    } else {
        make()
    }
}

/// Every decision, depth first.
fn each(n: &mut Node, f: &mut dyn FnMut(&mut ActionNode)) {
    match n {
        Node::Action(a) => {
            f(a);
            a.children.iter_mut().for_each(|c| each(c, f));
        }
        Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| each(c, f)),
        _ => {}
    }
}

fn current(g: &mut Game) -> f64 {
    let mut keep: Vec<Vec<f32>> = vec![];
    each(&mut g.root, &mut |a| {
        keep.push(a.strat_sum.to_vec());
        a.strat_sum.iter_mut().zip(a.regrets.iter()).for_each(|(s, &r)| *s = r.max(0.0));
    });
    let e = g.exploitability_fast().0;
    let mut k = 0;
    each(&mut g.root, &mut |a| {
        a.strat_sum.copy_from_slice(&keep[k]);
        k += 1;
    });
    e
}

struct Row {
    line: String,
    player: usize,
    street: usize,
    /// Current strategy, regrets, own reach and the opponent's total reach.
    s: Vec<f32>,
    r: Vec<f32>,
    own: Vec<f32>,
    opp: f32,
}

fn snap(n: &Node, t: &Tables, line: &str, reach: &[Vec<f32>; 2], out: &mut Vec<Row>) {
    match n {
        Node::Action(a) => {
            let nh = t.hands[a.player].len();
            let s = theta_postflop::solver::regret_match(&a.regrets, a.actions.len(), nh);
            out.push(Row { line: line.into(), player: a.player, street: a.board.len(), s: s.clone(), r: a.regrets.to_vec(), own: reach[a.player].clone(), opp: reach[1 - a.player].iter().sum() });
            for (k, c) in a.children.iter().enumerate() {
                let mut r = reach.clone();
                r[a.player].iter_mut().zip(&s[k * nh..]).for_each(|(x, y)| *x *= y);
                snap(c, t, &format!("{line}:{k}"), &r, out);
            }
        }
        Node::Chance(c) => {
            for (card, x) in c.cards.iter().zip(c.built_children()) {
                let mut r = reach.clone();
                (0..2).for_each(|p| t.card_hands[p][*card as usize].iter().for_each(|&h| r[p][h as usize] = 0.0));
                snap(x, t, &format!("{line}/{card}"), &r, out);
            }
        }
        _ => {}
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (board, behind, mode, exp) = (&a[0], a[1].parse::<f64>().unwrap(), &a[2], &a[5]);
    let (its, every): (u32, u32) = (a[3].parse().unwrap(), a[4].parse().unwrap());
    let window: Option<(u32, u32)> = a.get(6).map(|x| (x.parse().unwrap(), a[7].parse().unwrap()));
    let e: Vec<&str> = exp.split(':').collect();
    let num = |i: usize| e[i].parse::<f64>().unwrap();
    let mut g = build(board, behind, mode, if e[0] == "nudge" { num(1) as u32 } else { 0 });
    let mut top: Vec<Vec<f32>> = vec![];
    let (mut old, mut last): (Vec<Row>, Vec<f32>) = (vec![], vec![]);
    let mut checks = vec![];
    for it in 1..=its {
        // Before iteration `it`: its discount of the positive regrets is x / (x + 1), x = (it - 1)^1.5.
        match e[0] {
            "scale" if it == num(1) as u32 => each(&mut g.root, &mut |a| a.regrets.iter_mut().for_each(|r| *r *= num(2) as f32)),
            "nodisc" if it >= num(1) as u32 => {
                let x = ((it - 1) as f64).powf(1.5);
                each(&mut g.root, &mut |a| a.regrets.iter_mut().filter(|r| **r > 0.0).for_each(|r| *r *= ((x + 1.0) / x) as f32));
            }
            "floor" => {
                let mut k = 0;
                let sizes = [g.t.hands[0].len(), g.t.hands[1].len()];
                each(&mut g.root, &mut |a| {
                    let n = sizes[a.player];
                    if top.len() <= k {
                        top.push(vec![0.0; n]);
                    }
                    for h in 0..n {
                        let sum: f32 = a.regrets.iter().skip(h).step_by(n).map(|r| r.max(0.0)).sum();
                        let least = num(1) as f32 * top[k][h];
                        top[k][h] = top[k][h].max(sum);
                        if sum > 0.0 && sum < least {
                            a.regrets.iter_mut().skip(h).step_by(n).filter(|r| **r > 0.0).for_each(|r| *r *= least / sum);
                        }
                    }
                    k += 1;
                });
            }
            _ => {}
        }
        if e[0] == "ref" { g.iterate_reference() } else { g.iterate() }
        if it % every == 0 {
            let r = 100.0 * g.exploitability_fast().0 / 55.0;
            let c = if mode == "avg" { 100.0 * current(&mut g) / 55.0 } else { r };
            checks.push(format!("[{it},{r:.4},{c:.4}]"));
        }
        if window.is_some_and(|(x, y)| it + 2 >= x && it <= y) {
            let mut now = vec![];
            snap(&g.root, &g.t, "r", &[g.t.weights[0].clone(), g.t.weights[1].clone()], &mut now);
            if !old.is_empty() {
                let mut change = vec![];
                let mut street = [0f64; 6];
                let mut best = (0f32, 0usize, 0usize);
                let mut tops: Vec<(f64, usize)> = vec![];
                for (i, (n, o)) in now.iter().zip(&old).enumerate() {
                    let nh = n.own.len();
                    let mut per = vec![0f32; nh];
                    for (j, (x, y)) in n.s.iter().zip(&o.s).enumerate() {
                        let w = (x - y) * n.own[j % nh] * n.opp;
                        change.push(w);
                        per[j % nh] += w.abs();
                    }
                    let sum: f64 = per.iter().map(|&x| x as f64).sum();
                    street[n.street] += sum;
                    tops.push((sum, i));
                    per.iter().enumerate().for_each(|(h, &x)| if x > best.0 { best = (x, i, h) });
                }
                if !last.is_empty() {
                    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| *x as f64 * *y as f64).sum::<f64>();
                    let cos = dot(&change, &last) / (dot(&change, &change) * dot(&last, &last)).sqrt();
                    let growth = (dot(&change, &change) / dot(&last, &last)).sqrt();
                    tops.sort_by(|a, b| b.0.total_cmp(&a.0));
                    let n = &now[best.1];
                    let nh = n.own.len();
                    let (c1, c2) = g.t.hands[n.player][best.2];
                    let col = |v: &[f32]| v.iter().skip(best.2).step_by(nh).map(|x| format!("{x:.3}")).collect::<Vec<_>>().join("/");
                    println!(
                        "W {it} moved turn {:.0} river {:.0} growth {growth:.2} cos {cos:+.2} | top {} | hand p{} {}{} at {} strategy {} was {} regrets {} was {}",
                        street[4], street[5],
                        tops.iter().take(3).map(|&(x, i)| format!("{} {x:.0}", now[i].line)).collect::<Vec<_>>().join(", "),
                        n.player, theta_postflop::cards::card_str(c1), theta_postflop::cards::card_str(c2), n.line, col(&n.s), col(&old[best.1].s), col(&n.r), col(&old[best.1].r)
                    );
                }
                last = change;
            }
            old = now;
        }
    }
    println!(r#"{{"board":"{board}","behind":{behind},"mode":"{mode}","experiment":"{exp}","checks":[{}]}}"#, checks.join(","));
}
