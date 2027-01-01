//! How exact a hand is from one decision on (`Game::gains_at`) against a count by hand: every pair of hands played out from that decision in f64, the best
//! answer taken hand by hand, the ends paid by rules written again here. It shares no walk, payout or card count with the solver.

use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, combo_index, parse_board, Card};
use theta_postflop::eval::eval;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const POT: f64 = 100.0;

#[derive(Clone, Copy, Default)]
struct Rules {
    board: &'static str,
    /// In 16 bits.
    small: bool,
    rake: Option<(f64, f64)>,
    /// What each has behind when the hand begins (the effective stack: the smaller), the stacks at other tables and the payouts.
    icm: Option<([f64; 2], &'static [f64], &'static [f64])>,
    folded: Option<&'static str>,
    /// Every other hand of OOP's first decision is nodelocked.
    lock: bool,
    /// IP is a player model that takes the second action with every hand everywhere.
    model: bool,
}

const STACK: f64 = 150.0;
const RANGES: [&str; 2] = ["AhAd,KcQc,KsQs,9h8h,7c6c:0.5,JhTh,5d5c,A2s:0.3", "AsKs,QhQd,8c8d:0.7,JsTs,7h6h,A5s:0.4,KhJh"];

fn game(r: &Rules) -> Game {
    let board = parse_board(r.board).unwrap();
    let mut cfg = TreeConfig { pot: POT, eff_stack: STACK, cap: 2, ..Default::default() };
    for sizes in &mut cfg.sizes {
        for street in &mut sizes[board.len() - 3..] {
            *street = StreetSizes { bet: vec![50.0], raise: vec![60.0], allin: true, ..Default::default() };
        }
    }
    cfg.board = board;
    let ranges = RANGES.map(|t| Range::parse(t).unwrap());
    let mut g = Game::with_options(cfg, [&ranges[0], &ranges[1]], BuildOptions { compressed: r.small, isomorphic: true }).unwrap();
    if let Some((fraction, cap)) = r.rake {
        (g.rake_fraction, g.rake_cap) = (fraction, cap);
    }
    if let Some((start, others, payouts)) = r.icm {
        g.set_icm(start, others, payouts).unwrap();
    }
    if let Some(f) = r.folded {
        let board = g.cfg.board.clone();
        g.set_bunching(&Bunching::new(&[Range::parse(f).unwrap()], &board[..3], BunchingMethod::Exact).unwrap()).unwrap();
    }
    if r.lock {
        let n = g.t.hands[0].len();
        let (_, now) = g.strategy_at("r:0").unwrap();
        let acts = now.len() / n;
        let rows: Vec<f32> = (0..acts * n).map(|i| if i / n == 0 { 0.25 } else { 0.75 / (acts - 1) as f32 }).collect();
        let mask: Vec<bool> = (0..n).map(|h| h % 2 == 0).collect();
        g.lock_strategy("r:0", &rows, Some(&mask)).unwrap();
    }
    if r.model {
        g.lock_player_with::<()>(1, &|_| false, &|node, played, _| {
            // The second action (a call, or the first bet) with every hand.
            let n = played.len() / node.tokens.len();
            (Some((0..played.len()).map(|i| f32::from(u8::from(i / n == 1))).collect()), ())
        })
        .unwrap();
    }
    (0..3).for_each(|_| g.iterate());
    g
}

/// Malmuth-Harville by its definition: each player in turn first, the rest among themselves; a player with nothing is last.
fn harville(stacks: &[f64], payouts: &[f64], who: usize) -> f64 {
    let Some((&prize, rest)) = payouts.split_first() else { return 0.0 };
    let all: f64 = stacks.iter().sum();
    if all <= 0.0 || stacks[who] <= 0.0 {
        return 0.0;
    }
    let first = stacks[who] / all * prize;
    let others = (0..stacks.len()).filter(|&i| i != who && stacks[i] > 0.0).map(|i| {
        let mut left = stacks.to_vec();
        left.remove(i);
        stacks[i] / all * harville(&left, rest, who - usize::from(i < who))
    });
    first + others.sum::<f64>()
}

struct Count<'a> {
    g: &'a Game,
    r: Rules,
    folded: Vec<(u64, f64)>,
}

impl Count<'_> {
    /// What `p` has at an end: `share` of the pot is his (1, 0 or a half).
    fn paid(&self, p: usize, invested: [f64; 2], share: f64) -> f64 {
        let pot = POT + 2.0 * invested[0].min(invested[1]);
        let rake = self.r.rake.map_or(0.0, |(f, cap)| (pot * f).min(cap));
        let back = |q: usize| (invested[q] - invested[1 - q]).max(0.0);
        let chips = |q: usize, share: f64| share * (pot - rake) + back(q) - invested[q];
        match self.r.icm {
            None => chips(p, share),
            Some((start, others, payouts)) => {
                let mut stacks = vec![0.0; 2];
                (stacks[p], stacks[1 - p]) = (start[p] + chips(p, share), start[1 - p] + chips(1 - p, 1.0 - share));
                stacks.extend(others);
                harville(&stacks, payouts, p)
            }
        }
    }

    /// Ways to deal the folded player's hand around the cards `dead`, as a share of all ways.
    fn ways(&self, dead: u64) -> f64 {
        if self.folded.is_empty() {
            return 1.0;
        }
        let left = 52.0 - dead.count_ones() as f64;
        self.folded.iter().filter(|f| f.0 & dead == 0).map(|f| f.1).sum::<f64>() / (left * (left - 1.0))
    }

    /// The value of a hand (`p`'s `h`-th) from `n` on, summed over the other's hands (`reach`), each weighed by how often both are dealt.
    fn value(&self, n: &Node, path: &str, (p, h): (usize, usize), reach: &[f64], board: &[Card], best: bool) -> f64 {
        let [mine, his] = [&self.g.t.hands[p], &self.g.t.hands[1 - p]];
        let (a, b) = mine[h];
        let end = |share: &dyn Fn(usize) -> f64, invested: [f64; 2]| {
            let used = board.iter().fold(1u64 << a | 1 << b, |m, &c| m | 1 << c);
            let one = |o: usize| {
                let (c, d) = his[o];
                let cards = 1u64 << c | 1 << d;
                if used & cards != 0 { 0.0 } else { reach[o] * self.ways(used | cards) * self.paid(p, invested, share(o)) }
            };
            (0..his.len()).map(one).sum::<f64>()
        };
        match n {
            Node::Fold { folder, invested, .. } => end(&|_| f64::from(u8::from(*folder != p)), *invested),
            Node::Showdown { invested, .. } => {
                let strength = |(a, b): (Card, Card)| eval(&[board[0], board[1], board[2], board[3], board[4], a, b]);
                let end_of = |o: usize| match strength(mine[h]).cmp(&strength(his[o])) {
                    std::cmp::Ordering::Greater => 1.0,
                    std::cmp::Ordering::Equal => 0.5,
                    std::cmp::Ordering::Less => 0.0,
                };
                end(&end_of, *invested)
            }
            Node::Chance(_) => (0..52u8)
                .filter(|c| !board.contains(c) && ![a, b].contains(c))
                .map(|c| {
                    let path = format!("{path}:{}", card_str(c));
                    let v = self.g.walk_path(&path).unwrap();
                    let reach: Vec<f64> = reach.iter().zip(his).map(|(&r, &(x, y))| if x == c || y == c { 0.0 } else { r }).collect();
                    self.value(v.node, &path, (p, h), &reach, &[board, &[c]].concat(), best) / 44.0
                })
                .sum(),
            Node::Action(d) => {
                let (player, played) = self.g.strategy_at(path).unwrap();
                let n = self.g.t.hands[player].len();
                let below = |i: usize, reach: &[f64]| self.value(&d.children[i], &format!("{path}:{}", self.g.children_at(path).unwrap()[i]), (p, h), reach, board, best);
                if player != p {
                    return (0..d.children.len()).map(|i| below(i, &(0..n).map(|o| reach[o] * played[i * n + o] as f64).collect::<Vec<_>>())).sum();
                }
                let values: Vec<f64> = (0..d.children.len()).map(|i| below(i, reach)).collect();
                let locked = (self.r.model && p == 1) || (self.r.lock && p == 0 && path == "r:0" && h % 2 == 0);
                if best && !locked {
                    values.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                } else {
                    values.iter().enumerate().map(|(i, v)| v * played[i * n + h] as f64).sum()
                }
            }
        }
    }

    fn gains(&self, path: &str) -> [f64; 2] {
        let v = self.g.walk_path(path).unwrap();
        [0, 1].map(|p| {
            let reach: Vec<f64> = v.reach[1 - p].iter().map(|&x| x as f64).collect();
            let (mut gain, mut deals) = (0.0, 0.0);
            for (h, &(a, b)) in self.g.t.hands[p].iter().enumerate() {
                let mine = v.reach[p][h] as f64;
                if mine == 0.0 {
                    continue;
                }
                let [best, now] = [true, false].map(|best| self.value(v.node, path, (p, h), &reach, &v.board, best));
                gain += mine * (best - now);
                let used = v.board.iter().fold(1u64 << a | 1 << b, |m, &c| m | 1 << c);
                deals += self.g.t.hands[1 - p].iter().zip(&reach).map(|(&(c, d), r)| (1u64 << c | 1 << d, r)).filter(|(cards, _)| used & cards == 0).map(|(cards, r)| mine * r * self.ways(used | cards)).sum::<f64>();
            }
            gain / deals
        })
    }
}

#[test]
fn gains_at_a_decision_are_those_of_a_count_by_hand() {
    let river = Rules { board: "Kh9h5d2d7c", ..Default::default() };
    let turn = Rules { board: "Kh9h5d2d", ..Default::default() };
    // IP covers: OOP's all-in is one for less.
    let icm = Some(([STACK, 420.0], &[90.0, 260.0][..], &[50.0, 30.0, 20.0][..]));
    let rivers = ["r:0", "r:0:c", "r:0:b50", "r:0:c:b50:b150"];
    let turns = ["r:0:c", "r:0:b50:b150", "r:0:c:c:7c", "r:0:b50:c:7c:c", "r:0:c:c:3s", "r:0:c:c:3c:b50"];
    for (name, r) in [
        ("river", river),
        ("river, rake", Rules { rake: Some((0.05, 12.0)), ..river }),
        ("river, ICM", Rules { icm, ..river }),
        ("river, all of it", Rules { icm, folded: Some("QQ+,AKs,76s"), lock: true, model: true, ..river }),
        ("turn", turn),
        ("turn, 16 bits", Rules { small: true, ..turn }),
        ("turn, ICM", Rules { icm, ..turn }),
        ("turn, a nodelock", Rules { lock: true, ..turn }),
        ("turn, a player model", Rules { model: true, ..turn }),
        ("turn, folded cards", Rules { folded: Some("QQ+,AKs,76s"), ..turn }),
        ("turn, folded cards, ICM, a nodelock and a model", Rules { icm, folded: Some("QQ+,AKs,76s"), lock: true, model: true, ..turn }),
    ] {
        let g = game(&r);
        let hands = Range::parse(r.folded.unwrap_or("")).map_or(vec![], |f| (0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| (1u64 << a | 1 << b, f.0[combo_index(a, b)] as f64)).filter(|x| x.1 > 0.0).collect());
        let count = Count { g: &g, r, folded: if r.folded.is_some() { hands } else { vec![] } };
        let worth = g.payoff.as_ref().map_or(POT, |t| t.swing(0));
        let mut largest = 0.0f64;
        for path in if r.board.len() == 10 { &rivers[..] } else { &turns[..] } {
            let want = count.gains(path);
            let got = match g.gains_at(path) {
                Ok(at) => at.gain,
                // (The player model never goes there.)
                Err(e) => {
                    assert!(want[0].is_nan() && e.to_string().contains("come"), "{name}, {path}: {e}");
                    continue;
                }
            };
            for p in 0..2 {
                assert!((got[p] - want[p]).abs() < 2e-6 * worth, "{name}, {path}, player {p}: {} and by hand {}", got[p], want[p]);
                largest = largest.max(want[p] / worth);
            }
        }
        assert!(largest > 0.01, "{name}: nothing to be gained, so nothing was tested");
    }
}
