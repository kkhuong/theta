//! The 3-way GPU terminal kernels under tournament payoffs against a sum written from the rules alone (review of
//! results/3way_icm_gpu_2026-12-24): its own hand ranking, side pots, who busts whom, Malmuth-Harville equities and
//! bounties, over every triple of hands. It shares nothing with the engine but the tree, so a payoff table, a strength
//! table or an evaluator that is wrong on the CPU and the GPU alike shows here. FGS, which plays the next hands, has
//! its own check (`gpu_multiway_payoffs`).
//!
//! With folded players (bunching) their hands are dealt out too, every disjoint deal of them (`Folds`), and give each
//! hand and board its weight in the marginal model: the kernels, and the engine's tables up to three folded players
//! (exact there), against that count.
//!
//! Rivers, turns with the river to come and all-in run-outs; stacks unequal, equal (two players busting at once from the
//! same stack) and short; no ante, the dead money is in the pot.
#![cfg(feature = "gpu-cubecl")]

use serde_json::{json, Value};
use theta_postflop::cards::{combo_cards, parse_board};
use theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl;
use theta_postflop::gpu_multiway_plan as plan;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{Act, Node};

/// Best five of seven as (category, ranks), cards 4 * rank + suit.
fn rank7(cards: &[u8]) -> (u32, Vec<u32>) {
    let mut best = (0, vec![]);
    for a in 0..7 {
        for b in a + 1..7 {
            let five: Vec<u8> = (0..7)
                .filter(|&i| i != a && i != b)
                .map(|i| cards[i])
                .collect();
            let mut count = [0u32; 13];
            five.iter().for_each(|&c| count[(c / 4) as usize] += 1);
            let mut groups: Vec<(u32, u32)> = (0..13)
                .filter(|&r| count[r as usize] > 0)
                .map(|r| (count[r as usize], r))
                .collect();
            groups.sort_by(|x, y| y.cmp(x));
            let mut ranks: Vec<u32> = groups.iter().map(|g| g.1).collect();
            let flush = five.iter().all(|&c| c % 4 == five[0] % 4);
            let mut straight = groups.len() == 5 && ranks[0] - ranks[4] == 4;
            if ranks == [12, 3, 2, 1, 0] {
                (straight, ranks) = (true, vec![3]);
            }
            let cat = match (groups[0].0, groups.get(1).map_or(0, |g| g.0)) {
                _ if straight && flush => 8,
                (4, _) => 7,
                (3, 2) => 6,
                _ if flush => 5,
                _ if straight => 4,
                (3, _) => 3,
                (2, 2) => 2,
                (2, _) => 1,
                _ => 0,
            };
            best = best.max((cat, ranks));
        }
    }
    best
}

/// Malmuth-Harville: the chance of each place goes by chips among those left.
fn icm(stacks: &[f64], prizes: &[f64]) -> Vec<f64> {
    fn go(s: &[f64], left: f64, used: u32, p: f64, prizes: &[f64], out: &mut [f64]) {
        let Some((&prize, rest)) = prizes.split_first() else {
            return;
        };
        for i in (0..s.len()).filter(|i| used >> i & 1 == 0) {
            let q = p * s[i] / left;
            out[i] += q * prize;
            if used.count_ones() as usize + 1 < s.len() {
                go(s, left - s[i], used | 1 << i, q, rest, out);
            }
        }
    }
    let mut out = vec![0.0; stacks.len()];
    go(stacks, stacks.iter().sum(), 0, 1.0, prizes, &mut out);
    out
}

/// What a model pays, as in the arguments.
struct Model {
    name: &'static str,
    prizes: Vec<f64>,
    /// Stacks at other tables, chips.
    field: Vec<f64>,
    /// (each head's bounty, the share of it paid at once; the rest goes on the winner's own head).
    bounties: Option<(Vec<f64>, f64)>,
    equity: Value,
}

fn models(scale: f64) -> Vec<Model> {
    let prizes: Vec<f64> = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0]
        .iter()
        .map(|x| x * scale)
        .collect();
    let heads: Vec<f64> = [12.0, 4.0, 7.0, 5.0, 5.0, 9.0]
        .iter()
        .map(|x| x * scale)
        .collect();
    let field = vec![33.0, 71.0, 18.0, 54.0];
    let m = |name, prizes: &[f64], field: &[f64], bounties, equity| Model {
        name,
        prizes: prizes.to_vec(),
        field: field.to_vec(),
        bounties,
        equity,
    };
    let pko = json!({"type": "progressive", "bounties": heads});
    let ko = json!({"type": "knockout", "amount": 6.0 * scale});
    vec![
        m(
            "icm",
            &prizes,
            &[],
            None,
            json!({"model": "icm", "payouts": prizes}),
        ),
        m(
            "pko",
            &prizes,
            &[],
            Some((heads.clone(), 0.5)),
            json!({"model": "icm", "payouts": prizes, "bounty": pko}),
        ),
        m(
            "ko",
            &prizes,
            &[],
            Some((vec![6.0 * scale; 6], 1.0)),
            json!({"model": "icm", "payouts": prizes, "bounty": ko}),
        ),
        m(
            "satellite",
            &[50.0 * scale; 3],
            &[],
            None,
            json!({"model": "satellite", "seats": 3, "seat_value": 50.0 * scale}),
        ),
        m(
            "mtt",
            &prizes[..4],
            &field,
            None,
            json!({"model": "mtt_icm", "payouts": &prizes[..4], "other_stacks": field, "method": "de"}),
        ),
    ]
}

impl Model {
    /// Every hand player's value. `start` / `behind`: every seat's chips (units) before the hand and at the flop;
    /// `put`: the players' (seats 0 to 2) chips in since; `hand`: their hands' ranks, `None` folded.
    fn value(
        &self,
        behind: &[i64],
        pot: i64,
        put: [i64; 3],
        hand: [Option<&(u32, Vec<u32>)>; 3],
    ) -> [f64; 3] {
        let mut left = behind.to_vec();
        (0..3).for_each(|p| left[p] -= put[p]);
        // An uncalled bet goes back.
        let mut put = put;
        let top = (0..3).max_by_key(|&p| put[p]).unwrap();
        let next = (0..3).filter(|&p| p != top).map(|p| put[p]).max().unwrap();
        left[top] += put[top] - next;
        put[top] = next;
        let all_in: Vec<bool> = (0..3).map(|p| left[p] == 0).collect();
        let mut wins: Vec<Vec<usize>> = vec![vec![]; 3];
        // One pot per depth of the live players' stakes, the starting pot in the first.
        let mut levels: Vec<i64> = (0..3)
            .filter(|&p| hand[p].is_some())
            .map(|p| put[p])
            .collect();
        levels.sort_unstable();
        levels.dedup();
        let mut from = 0;
        for (i, &to) in levels.iter().enumerate() {
            let pay: i64 = (0..3).map(|p| (put[p].min(to) - from).max(0)).sum::<i64>()
                + if i == 0 { pot } else { 0 };
            let in_it: Vec<usize> = (0..3)
                .filter(|&p| hand[p].is_some() && put[p] >= to)
                .collect();
            let best = in_it.iter().map(|&p| hand[p].unwrap()).max().unwrap();
            let mut won: Vec<usize> = in_it
                .iter()
                .copied()
                .filter(|&p| hand[p].unwrap() == best)
                .collect();
            // The odd chip: the smallest stake, then the later seat.
            won.sort_by_key(|&p| (put[p], std::cmp::Reverse(p)));
            won.iter().for_each(|&w| left[w] += pay / won.len() as i64);
            left[won[0]] += pay % won.len() as i64;
            // A player's last chips are in the deepest pot it paid into.
            (0..3)
                .filter(|&p| put[p] > from || i == 0)
                .for_each(|p| wins[p] = won.clone());
            from = to;
        }
        // Dead money above every live stake cannot be: the uncalled part went back.
        let seats = left.len();
        let mut heads = self.bounties.as_ref().map(|b| b.0.clone());
        let mut out = vec![0.0; seats];
        let bust: Vec<usize> = (0..3).filter(|&p| left[p] == 0).collect();
        for &b in &bust {
            assert!(all_in[b] && !wins[b].contains(&b));
            if let (Some((_, now)), Some(h)) = (&self.bounties, &mut heads) {
                for &w in &wins[b] {
                    out[w] += self.bounties.as_ref().unwrap().0[b] * now / wins[b].len() as f64;
                    if *now < 1.0 {
                        h[w] += self.bounties.as_ref().unwrap().0[b] * (1.0 - now)
                            / wins[b].len() as f64;
                    }
                }
                if *now < 1.0 {
                    h[b] = 0.0;
                }
            }
            // Its place: below everyone left, by its stack before the hand; equal stacks share.
            let more = bust.iter().filter(|&&x| behind[x] > behind[b]).count();
            let same = bust.iter().filter(|&&x| behind[x] == behind[b]).count();
            let alive = seats - bust.len() + self.field.len();
            out[b] += (0..same)
                .map(|i| self.prizes.get(alive + more + i).copied().unwrap_or(0.0))
                .sum::<f64>()
                / same as f64;
        }
        let live: Vec<usize> = (0..seats).filter(|&p| left[p] > 0).collect();
        let mut chips: Vec<f64> = live.iter().map(|&p| left[p] as f64 / 100.0).collect();
        chips.extend(&self.field);
        let eq = icm(&chips, &self.prizes);
        // The heads left, shared by chips (HRC's rule).
        let pool = match (&heads, &self.bounties) {
            (Some(h), Some((_, now))) if *now < 1.0 => h.iter().sum(),
            (Some(h), _) => live.len() as f64 * h[0],
            _ => 0.0,
        };
        let total: f64 = chips.iter().sum();
        for (i, &p) in live.iter().enumerate() {
            out[p] += eq[i] + pool * chips[i] / total;
        }
        [out[0], out[1], out[2]]
    }
}

/// The folded players' hands dealt out: the weight of each set of cards they can hold between them.
struct Folds {
    flop: u64,
    deals: std::collections::HashMap<u64, f64>,
    players: usize,
}

impl Folds {
    fn deal(ranges: &[&str], flop: u64) -> Folds {
        let mut deals = std::collections::HashMap::from([(0u64, 1f64)]);
        for r in ranges {
            let r = theta_postflop::range::Range::parse(r).unwrap();
            let hands: Vec<(u64, f64)> = (0..1326)
                .map(|i| (combo_cards(i), r.0[i] as f64))
                .map(|((a, b), w)| (1u64 << a | 1 << b, w))
                .filter(|&(m, w)| w > 0.0 && m & flop == 0)
                .collect();
            let mut next = std::collections::HashMap::new();
            for (used, w) in &deals {
                for (m, x) in hands.iter().filter(|(m, _)| m & used == 0) {
                    *next.entry(used | m).or_insert(0.0) += w * x;
                }
            }
            deals = next;
        }
        Folds { flop, deals, players: ranges.len() }
    }

    /// The deals' weight that leaves `dead` in the deck, against random folded hands' (1 with nothing dead but the flop).
    fn rho(&self, dead: u64) -> f64 {
        let dead = dead & !self.flop;
        let pairs = |left: u32| (left * (left - 1) / 2) as f64;
        let random = |n: u32| (0..self.players as u32).map(|i| pairs(49 - n - 2 * i)).product::<f64>();
        // (In whole steps of 2^-32, so that the order of the deals changes no bit: suit twins must weigh the same.)
        let step = |w: &f64| (w * 4294967296.0).round();
        let free: f64 = self.deals.iter().filter(|(m, _)| *m & dead == 0).map(|(_, w)| step(w)).sum();
        let all: f64 = self.deals.values().map(step).sum();
        free / all / (random(dead.count_ones()) / random(0))
    }
}

struct Spot {
    board: &'static str,
    stacks: [f64; 3],
    bets: Value,
    ranges: [&'static str; 3],
}

fn spots() -> Vec<Spot> {
    let river = json!({"bet": [50], "raise": [100], "allin": true});
    let turn = json!({"turn": {"bet": [], "raise": [], "allin": true}, "river": {"bet": [60], "raise": [], "allin": false}});
    let wide = [
        "AA,KK,88,AK,KQ,KJs,QJ,JTs,T9s",
        "KQ,KTs,87s,76s,A8s,QJ,JTs,44",
        "AK,AQ,K9s,88,77,JTs,T9s,A5s",
    ];
    // Few cards between the three ranges: most pairs of hands block each other.
    let tight = ["AK,KQs,AQs", "AK,KQ,QJs", "AQ,KJ,QQ,KK"];
    vec![
        Spot {
            board: "Ks8d4c7h2s",
            stacks: [40.0, 25.0, 60.0],
            bets: river.clone(),
            ranges: wide,
        },
        Spot {
            board: "Ks8d4c7h2s",
            stacks: [30.0, 30.0, 60.0],
            bets: river.clone(),
            ranges: wide,
        },
        Spot {
            board: "AhKdQsJc3d",
            stacks: [30.0, 30.0, 30.0],
            bets: river.clone(),
            ranges: tight,
        },
        Spot {
            board: "AsKsQsJsTs",
            stacks: [3.0, 50.0, 12.0],
            bets: river,
            ranges: ["99,88,77,65s,AhKh", "99,88,66,54s,KdQd", "98,87,55,22,AcQc"],
        },
        Spot {
            board: "Kh8d4c7h",
            stacks: [20.0, 35.0, 35.0],
            bets: turn,
            ranges: ["AK,88,65s", "KQs,T9s,77", "AhQh,JhTh,44,K8s"],
        },
    ]
}

/// Every terminal in the plan's order: the chips in, who folded, the river board.
fn terminals(g: &Game, board: &[u8]) -> Vec<Option<([i64; 3], [bool; 3], Vec<u8>)>> {
    struct At<'a> {
        n: &'a Node,
        put: [i64; 3],
        street: [i64; 3],
        folded: [bool; 3],
        board: Vec<u8>,
    }
    let stacks = &g.ctx.cfg.stacks;
    let mut queue = std::collections::VecDeque::from([At {
        n: &g.root,
        put: [0; 3],
        street: [0; 3],
        folded: [false; 3],
        board: board.to_vec(),
    }]);
    let mut out = vec![];
    while let Some(s) = queue.pop_front() {
        out.push(None);
        match s.n {
            Node::Terminal(_) => *out.last_mut().unwrap() = Some((s.put, s.folded, s.board)),
            Node::Chance(c) => {
                for (n, &card) in c.children.iter().zip(c.cards.iter()) {
                    let mut b = s.board.clone();
                    b.push(card);
                    queue.push_back(At {
                        n,
                        put: s.put,
                        street: [0; 3],
                        folded: s.folded,
                        board: b,
                    });
                }
            }
            Node::Action(a) => {
                let p = a.player;
                for (n, act) in a.children.iter().zip(a.actions.iter()) {
                    let mut t = At {
                        n,
                        put: s.put,
                        street: s.street,
                        folded: s.folded,
                        board: s.board.clone(),
                    };
                    let to = match *act {
                        Act::Fold => {
                            t.folded[p] = true;
                            s.street[p]
                        }
                        Act::Check => s.street[p],
                        Act::Call => (*s.street.iter().max().unwrap())
                            .min(s.street[p] + stacks[p] - s.put[p]),
                        Act::Bet(to) => to,
                    };
                    t.put[p] += to - s.street[p];
                    t.street[p] = to;
                    queue.push_back(t);
                }
            }
        }
    }
    out
}

/// The largest gap, relative to the terminal's scale (its largest value, or the pot's worth times the opponents' mass), and in the pot's worth (x the opponents' mass).
fn check(
    m: &Model,
    s: &Spot,
    folds: &[&str],
    make: &dyn Fn(&Game) -> GpuMultiwayCubecl,
    shapes: &mut Shapes,
) -> (f64, f64) {
    let names = ["SB", "BB", "CO"];
    let players: Vec<Value> = (0..3)
        .map(|p| json!({"name": names[p], "stack": s.stacks[p], "range": s.ranges[p]}))
        .collect();
    let args = json!({"board": s.board, "pot": 9.01, "ante": 0, "players": players, "others": [20, 45, 110], "equity": m.equity, "bets": s.bets, "cap": 2, "round_to": 0.01});
    let p = theta_api::postflop::multiway::parse(&args).unwrap();
    let (behind, pot) = (p.payoff.behind.clone(), p.cfg.pot);
    let mut g = Game::new_with(
        p.cfg,
        &p.ranges,
        &p.payoff,
        Kind::Fast,
        1 << 30,
        Some(false),
    )
    .unwrap();
    let cards = parse_board(s.board).unwrap();
    let dealt = Folds::deal(folds, cards[..3].iter().fold(0, |m, &c| m | 1 << c));
    if !folds.is_empty() {
        assert!(!dealt.deals.is_empty());
        if folds.len() <= 3 {
            use theta_postflop::bunching::{Bunching, BunchingMethod, Counting};
            let ranges: Vec<_> = folds.iter().map(|r| theta_postflop::range::Range::parse(r).unwrap()).collect();
            let b = Bunching::build(&ranges, &cards, BunchingMethod::Marginal, Counting::Auto).unwrap();
            g.set_bunching(folds.len(), &|dead| b.rho_mask(dead)).unwrap();
        } else {
            // (The engine samples or groups more than three: the kernels get this count.)
            g.set_bunching(folds.len(), &|dead| dealt.rho(dead)).unwrap();
        }
    }
    let host = plan::build(&g).unwrap();
    let ends = terminals(&g, &parse_board(s.board).unwrap());
    assert_eq!(ends.len(), host.nodes as usize);
    let mut gpu = make(&g);
    let worth = {
        let hands = [(1, vec![1]), (1, vec![0])];
        let v = |a: usize| {
            m.value(
                &behind,
                pot,
                [0; 3],
                [Some(&hands[a]), Some(&hands[1 - a]), None],
            )[0]
        };
        (v(0) - v(1)).abs()
    };
    let mut seed = 0x9e37_79b9u64;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let (mut worst, mut in_pots) = (0f64, 0f64);
    let mut done = std::collections::HashSet::new();
    let mut weights = std::collections::HashMap::new();
    // From the last: the boards of a flop with the highest numbers (their weights' places in the tables) come up.
    let all: Vec<u32> = host.term.iter().flat_map(|&(a, b)| a..b).collect();
    for at in all.into_iter().rev() {
        let (put, folded, board) = ends[host.list[at as usize] as usize].clone().unwrap();
        // One terminal per way to end; on a turn a few rivers of each.
        let river = *board.last().unwrap() % 13;
        // (Nines: the cards `folded` takes out whole.)
        let nine = !folds.is_empty() && board[cards.len()..].iter().any(|c| c / 4 == 7);
        if !done.insert((
            nine,
            put,
            folded,
            if board.len() == 5 && s.board.len() == 8 {
                river / 5
            } else if s.board.len() == 6 {
                board.len() as u8 * 8 + river / 7
            } else {
                0
            },
        )) {
            continue;
        }
        let strength: Vec<Vec<(u32, Vec<u32>)>> = (0..3)
            .map(|p| {
                let mine = |&c: &u16| {
                    let (a, b) = combo_cards(c as usize);
                    let seven: Vec<u8> = board.iter().copied().chain([a, b]).collect();
                    if board.len() == 5 {
                        rank7(&seven)
                    } else {
                        (0, vec![])
                    }
                };
                g.ctx.hands[p].iter().map(mine).collect()
            })
            .collect();
        let bits = |p: usize, h: usize| {
            let (a, b) = combo_cards(g.ctx.hands[p][h] as usize);
            1u64 << a | 1 << b
        };
        let dead = board.iter().fold(0u64, |m, &c| m | 1 << c);
        let reach: Vec<Vec<f32>> = (0..3)
            .map(|p| {
                (0..g.ctx.hands[p].len())
                    .map(|h| {
                        if bits(p, h) & dead != 0 || rnd() < 0.2 {
                            0.0
                        } else {
                            rnd()
                        }
                    })
                    .collect()
            })
            .collect();
        // The board's weight, and each hand's on it.
        let (whole, own) = weights.entry(dead).or_insert_with(|| {
            let whole = if folds.is_empty() { 1.0 } else { dealt.rho(dead) };
            let own: Vec<Vec<f64>> = (0..3)
                .map(|p| {
                    let w = |h| match bits(p, h) {
                        m if m & dead != 0 => 0.0,
                        _ if folds.is_empty() => 1.0,
                        _ if whole == 0.0 => 0.0,
                        m => dealt.rho(dead | m) / whole,
                    };
                    (0..g.ctx.hands[p].len()).map(w).collect()
                })
                .collect();
            shapes.blocked += own.iter().enumerate().flat_map(|(p, v)| v.iter().enumerate().map(move |(h, w)| (p, h, w))).filter(|&(p, h, w)| *w == 0.0 && bits(p, h) & dead == 0).count() as u64;
            shapes.dead_boards += (whole == 0.0) as u64;
            (whole, own)
        });
        // Each order of the three hands is valued once.
        let mut table = std::collections::HashMap::new();
        for trav in 0..3 {
            let got = gpu
                .eval_terminal(at, trav as u32, [&reach[0], &reach[1], &reach[2]])
                .unwrap();
            let opp: Vec<usize> = (0..3).filter(|&p| p != trav).collect();
            let mut want = vec![0f64; got.len()];
            for (h, v) in want
                .iter_mut()
                .enumerate()
                .filter(|&(h, _)| bits(trav, h) & dead == 0)
            {
                for (b, rb) in reach[opp[0]]
                    .iter()
                    .enumerate()
                    .filter(|&(b, r)| *r != 0.0 && bits(opp[0], b) & bits(trav, h) == 0)
                {
                    let used = bits(trav, h) | bits(opp[0], b);
                    for (c, rc) in reach[opp[1]]
                        .iter()
                        .enumerate()
                        .filter(|&(c, r)| *r != 0.0 && bits(opp[1], c) & used == 0)
                    {
                        let mut i = [0; 3];
                        (i[trav], i[opp[0]], i[opp[1]]) = (h, b, c);
                        let hand: [_; 3] =
                            std::array::from_fn(|p| (!folded[p]).then(|| &strength[p][i[p]]));
                        let order: Vec<_> = (0..3)
                            .map(|a| (0..3).map(|b| hand[a].cmp(&hand[b])).collect::<Vec<_>>())
                            .collect();
                        let x = table
                            .entry(order)
                            .or_insert_with(|| m.value(&behind, pot, put, hand));
                        shapes.see(&behind, put, hand);
                        *v += *rb as f64 * own[opp[0]][b] * *rc as f64 * own[opp[1]][c] * (x[trav] - g.ctx.add_back[trav]);
                    }
                }
                *v *= *whole * own[trav][h];
            }
            let mass: f64 = opp
                .iter()
                .map(|&p| reach[p].iter().zip(&own[p]).map(|(&x, w)| x as f64 * w).sum::<f64>())
                .product();
            // (Counted from losing the pot a value can nearly cancel; the f32 payoffs do not get finer with it.)
            let top = want.iter().fold((mass * *whole * worth).max(1e-30), |a, x| a.max(x.abs()));
            for (h, (a, b)) in got
                .iter()
                .zip(&want)
                .enumerate()
                .filter(|&(h, _)| bits(trav, h) & dead == 0)
            {
                let gap = (*a as f64 - b).abs();
                assert!(gap / top < 1e-3, "{} {} put {put:?} folded {folded:?} trav {trav} hand {h}: {a} vs {b} (top {top})", m.name, s.board);
                worst = worst.max(gap / top);
                in_pots = in_pots.max(gap / (mass * *whole * worth).max(1e-30));
            }
        }
    }
    (worst, in_pots)
}

/// Which hard cases came up.
#[derive(Default, Debug)]
struct Shapes {
    two_bust: u64,
    two_bust_same_stack: u64,
    split: u64,
    three_way_tie: u64,
    folded_put_in: u64,
    /// Bunching: live hands the folded players leave no room for, and whole boards.
    blocked: u64,
    dead_boards: u64,
}

impl Shapes {
    fn see(&mut self, behind: &[i64], put: [i64; 3], hand: [Option<&(u32, Vec<u32>)>; 3]) {
        let best = hand.iter().flatten().max().unwrap();
        let lost: Vec<usize> = (0..3)
            .filter(|&p| put[p] == behind[p] && hand[p].is_some_and(|h| h != *best))
            .collect();
        self.two_bust += (lost.len() == 2) as u64;
        self.two_bust_same_stack += (lost.len() == 2 && behind[lost[0]] == behind[lost[1]]) as u64;
        let ties = hand.iter().flatten().filter(|h| *h == best).count();
        self.split += (ties == 2) as u64;
        self.three_way_tie += (ties == 3) as u64;
        self.folded_put_in += (0..3).any(|p| hand[p].is_none() && put[p] > 0) as u64;
    }
}

/// What puts a game on the device, and whether its sums are double-float (software Vulkan: compensated f32).
fn device() -> Option<(impl Fn(&Game) -> GpuMultiwayCubecl, bool)> {
    match theta_postflop::gpu_cubecl::device() {
        Ok((c, _)) => {
            let df = theta_postflop::gpu_df_cube::df_refusal(&c).is_none();
            Some((move |g: &Game| GpuMultiwayCubecl::with_options(c.clone(), g, df).unwrap(), df))
        }
        Err(e) => {
            assert_ne!(
                std::env::var("THETA_GPU_TEST").as_deref(),
                Ok("1"),
                "no device: {e}"
            );
            eprintln!("skipped: {e}");
            None
        }
    }
}

#[test]
fn gpu3_terminals_match_the_rules_written_out() {
    let Some((make, df)) = device() else { return };
    let mut shapes = Shapes::default();
    // (And two of them with prizes 100,000 times as large.)
    for scale in [1.0, 1e5] {
        for m in models(scale)
            .into_iter()
            .filter(|m| scale == 1.0 || matches!(m.name, "pko" | "satellite"))
        {
            for (i, s) in spots().iter().enumerate() {
                let (e, pots) = check(&m, s, &[], &make, &mut shapes);
                eprintln!("{} x{scale} spot {i} {}: {e:.2e} of the terminal's scale, {pots:.2e} of the pot's worth (double-float {df})", m.name, s.board);
                // The tournament ICM of the engine is an integral good to about 1e-9.
                assert!(
                    e < if df { 1e-6 } else { 1e-5 },
                    "{} spot {i}: {e:.2e}",
                    m.name
                );
            }
        }
    }
    eprintln!("{shapes:?}");
    assert!(
        shapes.two_bust > 0
            && shapes.two_bust_same_stack > 0
            && shapes.split > 0
            && shapes.three_way_tie > 0
            && shapes.folded_put_in > 0
    );
}

/// Folded players whose hands leave some live hands less likely, and some impossible.
fn folded() -> Vec<Vec<&'static str>> {
    vec![
        vec!["88,QQ,A5s,KJ:0.4,T9s"],
        vec!["77,JJ,QT", "88,A9s:0.3,K6s"],
        vec!["66,J9s,A3s", "55,QTs:0.5,K7s", "88,T8s", "99,A6s"],
        vec!["66,J9s", "55,Q9s", "88:0.7,T8s", "99,A6s", "33,J5s:0.2", "22,Q6s"],
        // Every nine and every five, and 8s that leave no 88 on a board with one: hands and rivers that cannot be.
        vec!["99", "99", "88"],
        vec!["55", "99", "99", "55"],
    ]
}

/// With one, two, three, four and six folded players, whose hands are dealt out here.
#[test]
fn gpu3_terminals_match_the_rules_with_the_folded_hands_dealt() {
    let Some((make, df)) = device() else { return };
    let mut shapes = Shapes::default();
    let mut spots = spots();
    spots.push(Spot {
        board: "Jc7c6d",
        stacks: [20.0, 35.0, 28.0],
        bets: json!({"bet": [], "raise": [], "allin": true}),
        ranges: ["JJ,AcJd,87s", "77,QJs,Tc9c", "66,AcKc,KJs"],
    });
    for (n, folds) in folded().iter().enumerate() {
        for (j, m) in models(1.0).into_iter().enumerate() {
            for (i, s) in spots.iter().enumerate() {
                if (i + j + n) % 3 != 0 {
                    continue;
                }
                let (e, pots) = check(&m, s, folds, &make, &mut shapes);
                eprintln!("{} folded, {} spot {i} {}: {e:.2e} of the terminal's scale, {pots:.2e} of the pot's worth (double-float {df})", folds.len(), m.name, s.board);
                assert!(e < if df { 1e-6 } else { 1e-5 }, "{} folded, {} spot {i}: {e:.2e}", folds.len(), m.name);
            }
        }
    }
    eprintln!("{shapes:?}");
    assert!(shapes.two_bust > 0 && shapes.split > 0 && shapes.three_way_tie > 0 && shapes.folded_put_in > 0 && shapes.blocked > 0 && shapes.dead_boards > 0);
}
