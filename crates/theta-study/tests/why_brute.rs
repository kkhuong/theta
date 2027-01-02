//! `theta_study::why::split` against a split worked out from its definition, one pair of hands at a time, on random spots: every
//! street, two-tone, monotone, paired and trips flops, turn and river cards that keep or break the flop's suit swaps,
//! ranges with suits weighed unalike, and nodelocks by class and by combo. Nothing here reads the engine's pieces,
//! walks or equities: only the strategies along the lines (`strategy_at`), the terminals' chips and this file's own
//! hand evaluator. The pot is dead money at the root (no ante is modelled).

#[path = "../../theta-postflop/tests/common/mod.rs"]
mod common;

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use common::Rng;
use rayon::prelude::*;
use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::range::Range;
use theta_study::why::split::{split_of_own_play, WhySplit, NP, PARTS, SAME_HAND};
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

type Hand = (u8, u8);

/// The value of the best five of seven cards (5-card category, then ranks).
fn value(cards: &[u8]) -> u32 {
    let mut count = [0u8; 13];
    let mut suits = [0u16; 4];
    for &c in cards {
        count[(c / 4) as usize] += 1;
        suits[(c % 4) as usize] |= 1 << (c / 4);
    }
    let straight = |m: u16| {
        (3..13)
            .rev()
            .find(|&t| (0..5).all(|i| m >> (if t < i { 12 } else { t - i }) & 1 == 1))
            .map(|t| t as u32)
    };
    let top = |m: u16, n: usize| {
        (0..13)
            .rev()
            .filter(|r| m >> r & 1 == 1)
            .take(n)
            .fold(0u32, |v, r| v * 13 + r as u32)
    };
    let of = |n: u8| {
        (0..13)
            .rev()
            .filter(move |&r| count[r] == n)
            .collect::<Vec<usize>>()
    };
    let all = (0..13)
        .filter(|&r| count[r] > 0)
        .fold(0u16, |m, r| m | 1 << r);
    let without = |rs: &[usize]| rs.iter().fold(all, |m, r| m & !(1 << r));
    const STEP: u32 = 13 * 13 * 13 * 13 * 13;
    let flush = suits.iter().find(|s| s.count_ones() >= 5);
    if let Some(t) = flush.and_then(|&s| straight(s)) {
        return 8 * STEP + t;
    }
    let (four, three, two) = (of(4), of(3), of(2));
    if let Some(&q) = four.first() {
        return 7 * STEP + q as u32 * 13 + top(without(&[q]), 1);
    }
    if let Some(&t) = three.first() {
        if let Some(p) = three.get(1).into_iter().chain(two.first()).max() {
            return 6 * STEP + t as u32 * 13 + *p as u32;
        }
    }
    if let Some(&s) = flush {
        return 5 * STEP + top(s, 5);
    }
    if let Some(t) = straight(all) {
        return 4 * STEP + t;
    }
    if let Some(&t) = three.first() {
        return 3 * STEP + t as u32 * 169 + top(without(&[t]), 2);
    }
    if let [a, b, ..] = two[..] {
        return 2 * STEP + (a * 13 + b) as u32 * 13 + top(without(&[a, b]), 1);
    }
    if let Some(&p) = two.first() {
        return STEP + p as u32 * 2197 + top(without(&[p]), 3);
    }
    top(all, 5)
}

fn meets(a: Hand, b: Hand) -> bool {
    a.0 == b.0 || a.0 == b.1 || a.1 == b.0 || a.1 == b.1
}
fn holds(h: Hand, c: u8) -> bool {
    h.0 == c || h.1 == c
}

/// The hero's EV (chips from the root) with each hand against each hand, `[h * no + j]`, on the solve's strategies.
fn pair_values(g: &Game, path: &str, p: usize) -> Vec<f64> {
    let (hs, os) = (&g.t.hands[p], &g.t.hands[1 - p]);
    let no = os.len();
    let v = g.walk_path(path).unwrap();
    let mut out = vec![0f64; hs.len() * no];
    match v.node {
        Node::Fold {
            folder, invested, ..
        } => out.fill(if *folder == p {
            -invested[p]
        } else {
            g.cfg.pot + invested[1 - p]
        }),
        Node::Showdown { invested, .. } => {
            assert_eq!(v.board.len(), 5, "{path}");
            let put = invested[0].min(invested[1]);
            let of = |l: &[Hand]| {
                l.iter()
                    .map(|&(a, b)| value(&[&v.board[..], &[a, b]].concat()))
                    .collect::<Vec<_>>()
            };
            let (x, y) = (of(hs), of(os));
            for h in 0..hs.len() {
                for j in 0..no {
                    out[h * no + j] = match x[h].cmp(&y[j]) {
                        std::cmp::Ordering::Greater => g.cfg.pot + put,
                        std::cmp::Ordering::Equal => g.cfg.pot / 2.0,
                        std::cmp::Ordering::Less => -put,
                    };
                }
            }
        }
        Node::Chance(_) => {
            let cards = g.children_at(path).unwrap();
            let each: Vec<(u8, Vec<f64>)> = cards
                .par_iter()
                .map(|c| {
                    (
                        parse_board(c).unwrap()[0],
                        pair_values(g, &format!("{path}:{c}"), p),
                    )
                })
                .collect();
            let mut n = vec![0u32; out.len()];
            for (c, x) in &each {
                for h in (0..hs.len()).filter(|&h| !holds(hs[h], *c)) {
                    for j in (0..no).filter(|&j| !holds(os[j], *c)) {
                        n[h * no + j] += 1;
                        out[h * no + j] += x[h * no + j];
                    }
                }
            }
            out.iter_mut()
                .zip(&n)
                .for_each(|(x, &n)| *x /= f64::from(n.max(1)));
        }
        Node::Action(_) => {
            let (who, s) = g.strategy_at(path).unwrap();
            for (k, t) in g.children_at(path).unwrap().iter().enumerate() {
                let x = pair_values(g, &format!("{path}:{t}"), p);
                for h in 0..hs.len() {
                    for j in 0..no {
                        let f = if who == p {
                            s[k * hs.len() + h]
                        } else {
                            s[k * no + j]
                        };
                        out[h * no + j] += f as f64 * x[h * no + j];
                    }
                }
            }
        }
    }
    out
}

/// The opponent hands that are one hand on this board: twins under the suit swaps that map the flop onto itself, leave
/// every later card where it is and map both ranges onto themselves. Alone (`!twins`), every hand by itself.
fn pieces(g: &Game, board: &[u8], o: usize, twins: bool) -> Vec<Vec<usize>> {
    let hands = &g.t.hands[o];
    let root = g.cfg.board.len();
    let mut group: Vec<usize> = (0..hands.len()).collect();
    for (a, b) in (0..4u8)
        .flat_map(|a| (a + 1..4).map(move |b| (a, b)))
        .filter(|_| twins)
    {
        let swap = |c: u8| {
            if c % 4 == a {
                c - a + b
            } else if c % 4 == b {
                c - b + a
            } else {
                c
            }
        };
        let hand = |(x, y): Hand| (swap(x).max(swap(y)), swap(x).min(swap(y)));
        let sorted = |(x, y): Hand| (x.max(y), x.min(y));
        let same_board = board[..root]
            .iter()
            .all(|&c| board[..root].contains(&swap(c)))
            && board[root..].iter().all(|&c| swap(c) == c);
        let same_ranges = (0..2).all(|p| {
            let l: Vec<Hand> = g.t.hands[p].iter().map(|&h| sorted(h)).collect();
            l.iter().enumerate().all(|(i, &h)| {
                l.iter()
                    .position(|&x| x == hand(h))
                    .is_some_and(|k| g.t.weights[p][k] == g.t.weights[p][i])
            })
        });
        if same_board && same_ranges {
            for j in 0..hands.len() {
                let k = hands
                    .iter()
                    .position(|&x| sorted(x) == hand(hands[j]))
                    .unwrap();
                let (x, y) = (group[j].min(group[k]), group[j].max(group[k]));
                group.iter_mut().filter(|z| **z == y).for_each(|z| *z = x);
            }
        }
    }
    let mut out: Vec<Vec<usize>> = vec![vec![]; hands.len()];
    (0..hands.len()).for_each(|j| out[group[j]].push(j));
    out.retain(|x| !x.is_empty());
    out
}

/// Per hand of the hero: the gain and its parts by the opponent's groups (`parts[h][part][group]`, the hands level with
/// it in a last group), per hand he can meet.
#[allow(clippy::needless_range_loop)]
fn by_definition(
    g: &Game,
    path: &str,
    base: usize,
    target: usize,
    groups: &[u16],
    ng: usize,
    twins: bool,
) -> Vec<Option<[Vec<f64>; NP]>> {
    let v = g.walk_path(path).unwrap();
    let Node::Action(a) = v.node else {
        unreachable!()
    };
    let (p, o) = (a.player, 1 - a.player);
    let (hs, os) = (&g.t.hands[p], &g.t.hands[o]);
    let no = os.len();
    let river = v.board.len() == 5;
    let toks = g.children_at(path).unwrap();
    let b = pair_values(g, &format!("{path}:{}", toks[base]), p);
    // The replies: (0 fold, 1 call, 2 raise), how often each hand takes it, the value after it and after folding to it.
    let at = format!("{path}:{}", toks[target]);
    let mut replies = Vec::new();
    match g.walk_path(&at).unwrap().node {
        Node::Action(r) if r.player == o => {
            let s = g.strategy_at(&at).unwrap().1;
            for (k, t) in g.children_at(&at).unwrap().iter().enumerate() {
                let next = format!("{at}:{t}");
                let kind = if t == "f" {
                    0
                } else if t == "c" {
                    1
                } else {
                    2
                };
                let gives = matches!(g.walk_path(&next).unwrap().node, Node::Action(x) if river && kind == 2 && x.player == p);
                let fold = gives.then(|| pair_values(g, &format!("{next}:f"), p));
                replies.push((
                    kind,
                    s[k * no..(k + 1) * no].to_vec(),
                    pair_values(g, &next, p),
                    fold,
                ));
            }
        }
        _ => replies.push((1, vec![1.0; no], pair_values(g, &at, p), None)),
    }
    // Raw equity: wins, splits and runouts of every pair.
    let free: Vec<u8> = (0..52).filter(|c| !v.board.contains(c)).collect();
    let runs: Vec<Vec<u8>> = match 5 - v.board.len() {
        0 => vec![vec![]],
        1 => free.iter().map(|&c| vec![c]).collect(),
        _ => free
            .iter()
            .flat_map(|&c| {
                free.iter()
                    .filter(move |&&d| d > c)
                    .map(move |&d| vec![c, d])
            })
            .collect(),
    };
    let count = runs
        .par_iter()
        .map(|run| {
            let full = [&v.board[..], run].concat();
            let of = |l: &[Hand]| {
                l.iter()
                    .map(|&(a, b)| {
                        (!full.contains(&a) && !full.contains(&b))
                            .then(|| value(&[&full[..], &[a, b]].concat()))
                    })
                    .collect::<Vec<_>>()
            };
            let (x, y) = (of(hs), of(os));
            let mut n = vec![[0u32; 3]; hs.len() * no];
            for h in 0..hs.len() {
                for j in 0..no {
                    if let (Some(x), Some(y)) = (x[h], y[j]) {
                        let c = &mut n[h * no + j];
                        c[0] += u32::from(x > y);
                        c[1] += u32::from(x == y);
                        c[2] += 1;
                    }
                }
            }
            n
        })
        .reduce(
            || vec![[0u32; 3]; hs.len() * no],
            |mut a, b| {
                a.iter_mut()
                    .zip(b)
                    .for_each(|(a, b)| (0..3).for_each(|i| a[i] += b[i]));
                a
            },
        );
    let index = |x: &str| PARTS.iter().position(|p| *p == x).unwrap();
    let list = pieces(g, &v.board, o, twins);
    (0..hs.len())
        .map(|h| {
            if v.board.iter().any(|&c| holds(hs[h], c)) {
                return None;
            }
            let met: Vec<bool> = (0..no)
                .map(|j| !meets(hs[h], os[j]) && v.reach[o][j] > 0.0)
                .collect();
            let d: f64 = (0..no)
                .filter(|&j| met[j])
                .map(|j| v.reach[o][j] as f64)
                .sum();
            if d <= 1e-12 {
                return None;
            }
            let mut out: [Vec<f64>; NP] = std::array::from_fn(|_| vec![0.0; ng + 1]);
            for piece in &list {
                let js: Vec<usize> = piece.iter().copied().filter(|&j| met[j]).collect();
                if js.is_empty() {
                    continue;
                }
                let sum = |f: &dyn Fn(usize) -> f64| {
                    js.iter().map(|&j| v.reach[o][j] as f64 * f(j)).sum::<f64>()
                };
                let c = |i: usize| sum(&|j| count[h * no + j][i] as f64);
                let (win, tie, all) = (c(0), c(1), c(2));
                let eq = (win + tie / 2.0) / all;
                let same = tie > all / 2.0 && (eq - 0.5).abs() < 0.05;
                let group = if same { ng } else { groups[js[0]] as usize };
                for (kind, s, x, fold) in &replies {
                    let gain = sum(&|j| s[j] as f64 * (x[h * no + j] - b[h * no + j])) / d;
                    let part = match (kind, gain > 0.0, same, eq > 0.5) {
                        (0, true, true, _) | (0, true, _, true) => "denial",
                        (0, true, ..) => "bluff",
                        (0, false, ..) => "lost",
                        (_, true, true, _) => "split",
                        (_, true, _, true) => "value",
                        (2, true, ..) if river => {
                            // What folding to the raise does not already bring.
                            let more = fold.as_ref().map_or(gain, |f| {
                                (sum(&|j| s[j] as f64 * (x[h * no + j] - f[h * no + j])) / d)
                                    .clamp(0.0, gain)
                            });
                            out[index("bluff")][group] += more;
                            out[index("draw")][group] += gain - more;
                            continue;
                        }
                        (_, true, ..) => "draw",
                        (2, false, ..) => "raised",
                        (_, false, true, _) | (_, false, _, true) => "bloat",
                        (_, false, ..) => "pays",
                    };
                    out[index(part)][group] += gain;
                }
            }
            Some(out)
        })
        .collect()
}

/// The largest difference between the engine's split and the definition's, in shares of `unit`.
fn worst(g: &Game, w: &WhySplit, d: &[Option<[Vec<f64>; NP]>], unit: f64) -> (f64, usize, String) {
    let (mut most, mut n, mut text) = (0f64, 0, String::new());
    for (h, x) in d.iter().enumerate() {
        let Some(x) = x else {
            assert!(
                w.reach[h] <= 0.0 || !w.gain[h].is_finite(),
                "a gain for a hand with nobody to meet"
            );
            continue;
        };
        n += 1;
        for k in 0..NP {
            for (q, &want) in x[k].iter().enumerate() {
                let label = if q + 1 == x[k].len() {
                    SAME_HAND
                } else {
                    q as u16
                };
                let got: f64 = w.who[h][k]
                    .iter()
                    .filter(|e| e.0 == label)
                    .map(|e| e.1)
                    .sum();
                let off = (got - want).abs() / unit;
                if off > most {
                    most = off;
                    let (a, b) = g.t.hands[w.player][h];
                    text = format!(
                        "{}{} {} from group {q}: {got:.4}, by the definition {want:.4}",
                        card_str(a),
                        card_str(b),
                        PARTS[k]
                    );
                }
            }
        }
    }
    (most, n, text)
}

const BOARDS: [&str; 12] = [
    "Ks7s2d",
    "Qs7s2s",
    "JsJd4c",
    "8h8d3h",
    "7s7h7d",
    "Ks7h2d",
    "Ks7s2d5s",
    "Qs7s2s9d",
    "8h8d3c3s",
    "JsJd4c3s",
    "Qs7s2s9d4c",
    "Ks9d5c2h2d",
];
/// Suited and offsuit, pairs; and the same with single combos weighed apart, which leaves some swaps or none.
const RANGES: [[&str; 2]; 4] = [
    ["JJ,77,AKs,KQs,JTs,76s,A5s", "QQ,88,AQs,KJs,JTs,65s,54s"],
    ["TT,88,AJs,T9s,87s,KQo", "99,77,AQs,QJs,98s,AJo"],
    [
        "JJ,77,AKs,KQs,JTs,76s,AsQs:0.3,Td9d:0.5",
        "QQ,88,AQs,KJs,JTs,65s,Ad5d:0.4,9s8s",
    ],
    [
        "TT,88,AJs,T9s,87s,AhKh:0.25,AdKd:0.25",
        "99,77,AQs,QJs,98s,5h4h:0.5,5d4d:0.5",
    ],
];

fn sizes(bet: &[f64], raise: &[f64]) -> StreetSizes {
    StreetSizes {
        bet: bet.to_vec(),
        raise: raise.to_vec(),
        reraise: vec![],
        donk: None,
        allin: false,
    }
}

/// A random line to a decision, on the street `stop` when it gets there.
fn line_to(g: &Game, r: &mut Rng, stop: usize) -> Option<String> {
    let mut path = "r:0".to_string();
    loop {
        let v = g.walk_path(&path).unwrap();
        match v.node {
            Node::Action(_) if v.board.len() >= stop && r.chance(0.6) => return Some(path),
            Node::Action(_) | Node::Chance(_) => {
                path = format!("{path}:{}", r.pick(&g.children_at(&path).unwrap()))
            }
            _ => return None,
        }
    }
}

struct Seen {
    swaps: bool,
    broken: bool,
    street: usize,
    locked: bool,
    full: f64,
}

/// One random spot, its reduced tree and its full one, a few lines each. `Err` when a split is not the definition's.
fn spot(seed: u64) -> Result<Vec<Seen>, Error> {
    let mut r = Rng(0x51C6_4F1B_9D2A_7E35 ^ (seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let (board, ranges) = (*r.pick(&BOARDS), *r.pick(&RANGES));
    let mut c = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 100.0,
        eff_stack: 250.0,
        cap: 2,
        ..Default::default()
    };
    let root = c.board.len();
    for p in 0..2 {
        // A flop tree keeps one bet on the turn and the river: every pair of hands is dealt every runout here.
        c.sizes[p] = [
            sizes(&[50.0], &[]),
            sizes(&[75.0], if root == 3 { &[] } else { &[100.0] }),
            sizes(
                if root == 3 { &[60.0] } else { &[33.0, 100.0] },
                if root == 3 { &[] } else { &[100.0] },
            ),
        ];
    }
    let ranges = ranges.map(|x| Range::parse(x).unwrap());
    let lock = r.below(3); // none, by class, by combo
    let salt = r.below(1000) as u64;
    let mut games = [true, false].map(|isomorphic| {
        Game::with_options(
            c.clone(),
            [&ranges[0], &ranges[1]],
            BuildOptions {
                compressed: false,
                isomorphic,
            },
        )
        .unwrap()
    });
    let swaps = games[0].t.sym_pairs().iter().any(|&x| x);
    games
        .iter_mut()
        .for_each(|g| (0..12).for_each(|_| g.iterate()));
    let mut text = format!("seed {seed}: {board}");
    if lock > 0 {
        if let Some(path) = line_to(&games[1], &mut r, root) {
            let (p, st) = games[1].strategy_at(&path).unwrap();
            let hands = games[1].t.hands[p].clone();
            let key = |h: usize| {
                let (a, b) = hands[h];
                if lock == 1 {
                    (a / 4) as u64 * 100 + (b / 4) as u64 * 10 + u64::from(a % 4 == b % 4)
                } else {
                    a as u64 * 100 + b as u64
                }
            };
            let row: Vec<f32> = (0..st.len())
                .map(|i| {
                    0.05 + Rng(
                        (key(i % hands.len()) * 31 + (i / hands.len()) as u64 * 7 + salt)
                            * 0x9E37_79B9
                            + 1,
                    )
                    .unit() as f32
                })
                .collect();
            games
                .iter_mut()
                .for_each(|g| g.lock_strategy(&path, &row, None).unwrap());
            text.push_str(&format!(
                ", nodelock by {} at {path}",
                if lock == 1 { "class" } else { "combo" }
            ));
        }
    }
    games
        .iter_mut()
        .for_each(|g| (0..12).for_each(|_| g.iterate()));
    let mut seen = Vec::new();
    for street in root..=5 {
        let Some(path) = (0..20).find_map(|_| line_to(&games[1], &mut r, street)) else {
            continue;
        };
        for (which, g) in games.iter().enumerate() {
            let v = g.walk_path(&path).unwrap();
            let Node::Action(a) = v.node else {
                unreachable!()
            };
            let (o, na) = (1 - a.player, a.actions.len());
            // Told apart by what the suit swaps of the dealt cards would mix up: cards of each later card's suit.
            let groups: Vec<u16> = g.t.hands[o]
                .iter()
                .map(|&h| {
                    let suited = v.board[root..].iter().fold(0, |x, &c| {
                        x * 3 + u16::from(h.0 % 4 == c % 4) + u16::from(h.1 % 4 == c % 4)
                    });
                    suited * 2 + u16::from(h.0 / 4 == h.1 / 4)
                })
                .collect();
            let ng = groups.iter().max().map_or(1, |&x| x as usize + 1);
            for target in 1..na {
                let w = split_of_own_play(g, &path, Some(target - 1), Some(target), &groups)
                    .context(format_args!("{text}, {path}"))?;
                let twins = g.is_isomorphic();
                let (off, n, what) = worst(
                    g,
                    &w,
                    &by_definition(g, &path, target - 1, target, &groups, ng, twins),
                    c.pot,
                );
                if n > 0 && off > 2e-3 {
                    return Err(err!(
                        "{text}, {path} action {target}, {} tree: {what}",
                        ["reduced", "full"][which]
                    ));
                }
                let alone = if twins && v.board.len() == root {
                    worst(
                        g,
                        &w,
                        &by_definition(g, &path, target - 1, target, &groups, ng, false),
                        c.pot,
                    )
                    .0
                } else {
                    0.0
                };
                let dealt = v.board[root..].iter().any(|c| {
                    theta_postflop::tree::SUIT_PAIRS
                        .iter()
                        .enumerate()
                        .any(|(k, &(a, b))| g.t.sym_pairs()[k] && (c % 4 == a || c % 4 == b))
                });
                seen.push(Seen {
                    swaps,
                    broken: which == 0 && twins && dealt,
                    street: v.board.len(),
                    locked: lock > 0,
                    full: alone,
                });
            }
        }
    }
    Ok(seen)
}

/// The spots of the everyday run. Each planted error in the split (`why/split.rs`) failed at one of them at least: the flop's grouping
/// kept below the turn (2, 6), the swaps read off the path's own cards instead of the tree's (120, 135, 158), the
/// labels too (28), a river raise's gain counted all as bluff (7), the same hand no longer told apart (0, 7).
/// `WHY_SPOTS=260 WHY_FROM=100` runs that many others (260: 11 minutes on four cores).
const SPOTS: [u64; 8] = [0, 2, 6, 7, 28, 120, 135, 158];

#[test]
fn the_split_is_its_definition() {
    let env = |k: &str| std::env::var(k).ok().and_then(|x| x.parse::<u64>().ok());
    let from = env("WHY_FROM").unwrap_or(0);
    let list: Vec<u64> = env("WHY_SPOTS").map_or(SPOTS.to_vec(), |n| (from..from + n).collect());
    let n = list.len();
    let all: Vec<Result<Vec<Seen>, Error>> = list.into_par_iter().map(spot).collect();
    let bad: Vec<String> = all.iter().filter_map(|x| Some(x.as_ref().err()?.to_string())).collect();
    assert!(
        bad.is_empty(),
        "{} of {n} spots:\n{}",
        bad.len(),
        bad.iter()
            .map(|x| x.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let seen: Vec<&Seen> = all.iter().flat_map(|x| x.as_ref().unwrap()).collect();
    let count = |f: &dyn Fn(&Seen) -> bool| seen.iter().filter(|x| f(x)).count();
    println!(
        "{} splits: flop {}, turn {}, river {}; interchangeable suits {}, below a card that breaks one {}, nodelocked {}; twins as one against each alone: at most {:.4} of the pot",
        seen.len(), count(&|x| x.street == 3), count(&|x| x.street == 4), count(&|x| x.street == 5), count(&|x| x.swaps), count(&|x| x.broken), count(&|x| x.locked),
        seen.iter().map(|x| x.full).fold(0.0, f64::max)
    );
    assert!(
        count(&|x| x.broken) > 0 && count(&|x| x.locked) > 0,
        "nothing that tells the twins apart was drawn"
    );
}
