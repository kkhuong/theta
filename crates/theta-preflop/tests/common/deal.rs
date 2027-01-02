//! Dealt cards against the enumerated engine: hands dealt to every seat, the folders too, and played by the engine's strategies
//! (`tests/dealt.rs`, `examples/bunching_dealt.rs`). Own cards, boards and showdowns; the tree and what each end pays are the
//! engine's.

use theta_cards::eval::evaluate;
use theta_cards::hands::{class_of_cards, combos};
use theta_preflop::betting::{OUTCOMES_2WAY, OUTCOMES_3WAY};
use theta_preflop::nash::{NodeKind, Solver};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }
}

/// Alias table over the 1326 combos.
struct Alias(Vec<(f64, u16)>);

impl Alias {
    fn new(w: &[f64]) -> Option<Alias> {
        let n = w.len();
        let sum: f64 = w.iter().sum();
        if sum <= 1e-12 {
            return None;
        }
        let mut p: Vec<f64> = w.iter().map(|x| x * n as f64 / sum).collect();
        let mut t = vec![(1.0, 0u16); n];
        let (mut small, mut large): (Vec<usize>, Vec<usize>) = (0..n).partition(|&i| p[i] < 1.0);
        while let (Some(s), Some(&l)) = (small.pop(), large.last()) {
            t[s] = (p[s], l as u16);
            p[l] -= 1.0 - p[s];
            if p[l] < 1.0 {
                large.pop();
                small.push(l);
            }
        }
        for i in small.into_iter().chain(large) {
            t[i] = (1.0, i as u16);
        }
        Some(Alias(t))
    }

    fn draw(&self, r: &mut Rng) -> usize {
        let i = r.below(self.0.len());
        if r.unit() < self.0[i].0 {
            i
        } else {
            self.0[i].1 as usize
        }
    }
}

/// The cards of one deal.
struct Deal {
    class: Vec<usize>,
    strength: Vec<i16>,
}

/// Every player's result from a node on, the actions below weighed by their frequencies.
fn value(s: &Solver, at: usize, d: &Deal, out: &mut [f64], scale: f64) {
    let node = &s.nodes[at];
    match &node.kind {
        NodeKind::Decision(x) => {
            let h = d.class[x.actor];
            for (i, &c) in x.children.iter().enumerate() {
                let f = x.own.strategy[i][h];
                if f > 0.0 {
                    value(s, c, d, out, scale * f);
                }
            }
        }
        NodeKind::End(e) => {
            let o = match e.own.states.len() {
                1 => 0,
                3 => {
                    let (a, b) = (d.strength[node.players()[0]], d.strength[node.players()[1]]);
                    let place = if a == b {
                        [1, 1]
                    } else if a > b {
                        [1, 2]
                    } else {
                        [2, 1]
                    };
                    OUTCOMES_2WAY.iter().position(|x| *x == place).unwrap()
                }
                _ => {
                    let v: Vec<i16> = node.players().iter().map(|&p| d.strength[p]).collect();
                    let gt = |i: usize| v.iter().filter(|&&x| x > v[i]).count();
                    let place = [1 + gt(0) as u8, 1 + gt(1) as u8, 1 + gt(2) as u8];
                    OUTCOMES_3WAY.iter().position(|x| *x == place).unwrap()
                }
            };
            for (p, v) in out.iter_mut().enumerate() {
                *v += scale * e.own.equity[p][o];
            }
        }
    }
}

/// Averages and their standard errors.
pub struct Measured {
    pub mean: Vec<f64>,
    pub error: Vec<f64>,
}

#[derive(Clone)]
struct Sums {
    sum: Vec<f64>,
    squares: Vec<f64>,
}

impl Sums {
    fn new(n: usize) -> Self {
        Sums {
            sum: vec![0.0; n],
            squares: vec![0.0; n],
        }
    }

    fn add(&mut self, values: impl Iterator<Item = f64>) {
        for (i, v) in values.enumerate() {
            self.sum[i] += v;
            self.squares[i] += v * v;
        }
    }

    fn measured(parts: &[&Sums], count: f64) -> Measured {
        let total = |f: fn(&Sums) -> &Vec<f64>, i: usize| {
            parts.iter().map(|p| f(p)[i]).sum::<f64>() / count
        };
        let n = parts[0].sum.len();
        let mean: Vec<f64> = (0..n).map(|i| total(|p| &p.sum, i)).collect();
        let error = (0..n)
            .map(|i| ((total(|p| &p.squares, i) - mean[i] * mean[i]).max(0.0) / count).sqrt())
            .collect();
        Measured { mean, error }
    }
}

const THREADS: usize = 2;

/// Hands dealt at a decision: the share of each of its actions and each player's value (`None`: hardly any deal fits the
/// ranges).
pub fn dealt(s: &Solver, at: usize, deals: usize, seed: u64) -> Option<(Measured, Measured)> {
    let n = s.setup.players();
    let t = combos();
    let alias: Vec<Alias> = (0..n)
        .map(|p| {
            let r = s.reach_classes(at, p);
            Alias::new(
                &(0..1326)
                    .map(|c| r[t.class[c] as usize])
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Option<_>>()?;
    let d = s.nodes[at].decision()?;
    let parts: Vec<(Sums, Sums)> = std::thread::scope(|scope| {
        let work: Vec<_> = (0..THREADS)
            .map(|w| {
                let alias = &alias;
                scope.spawn(move || {
                    let mut r = Rng(seed ^ (w as u64 + 1).wrapping_mul(0xD1B54A32D192ED03));
                    let (mut shares, mut values) = (Sums::new(d.children.len()), Sums::new(n));
                    let mut deal = Deal {
                        class: vec![0; n],
                        strength: vec![0; n],
                    };
                    let mut hole = vec![0u64; n];
                    let mut tries = 0u64;
                    for _ in 0..deals / THREADS {
                        let mut dead;
                        'draw: loop {
                            tries += 1;
                            if tries > 400_000_000 {
                                return None;
                            }
                            dead = 0u64;
                            for p in 0..n {
                                let c = alias[p].draw(&mut r);
                                if t.cards[c] & dead != 0 {
                                    continue 'draw;
                                }
                                dead |= t.cards[c];
                                hole[p] = t.cards[c];
                                deal.class[p] = t.class[c] as usize;
                            }
                            break;
                        }
                        let mut board = 0u64;
                        while board.count_ones() < 5 {
                            let c = 1u64 << r.below(52);
                            if c & (dead | board) == 0 {
                                board |= c;
                            }
                        }
                        for (strength, cards) in deal.strength.iter_mut().zip(&hole) {
                            *strength = evaluate(cards | board);
                        }
                        shares.add(d.own.strategy.iter().map(|row| row[deal.class[d.actor]]));
                        let mut v = vec![0.0; n];
                        value(s, at, &deal, &mut v, 1.0);
                        values.add(v.into_iter());
                    }
                    Some((shares, values))
                })
            })
            .collect();
        work.into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Option<Vec<_>>>()
    })?;
    let count = (deals / THREADS * THREADS) as f64;
    let (shares, values): (Vec<&Sums>, Vec<&Sums>) = parts.iter().map(|p| (&p.0, &p.1)).unzip();
    Some((
        Sums::measured(&shares, count),
        Sums::measured(&values, count),
    ))
}

/// Whole hands dealt and played: each player's result, and how often every node was reached.
pub fn play(s: &Solver, hands: usize, seed: u64) -> (Measured, Vec<u32>) {
    let n = s.setup.players();
    let parts: Vec<(Sums, Vec<u32>)> = std::thread::scope(|scope| {
        let work: Vec<_> = (0..THREADS)
            .map(|w| {
                scope.spawn(move || {
                    let mut r = Rng(seed ^ (w as u64 + 7).wrapping_mul(0xD1B54A32D192ED03));
                    let (mut values, mut visits) = (Sums::new(n), vec![0u32; s.nodes.len()]);
                    let mut deck: Vec<u8> = (0..52).collect();
                    let mut deal = Deal {
                        class: vec![0; n],
                        strength: vec![0; n],
                    };
                    for _ in 0..hands / THREADS {
                        for i in 0..2 * n + 5 {
                            let j = i + r.below(52 - i);
                            deck.swap(i, j);
                        }
                        let board: u64 = deck[2 * n..2 * n + 5].iter().map(|&c| 1u64 << c).sum();
                        for p in 0..n {
                            deal.class[p] = class_of_cards(deck[2 * p], deck[2 * p + 1]);
                        }
                        let mut at = 0;
                        while let NodeKind::Decision(d) = &s.nodes[at].kind {
                            visits[at] += 1;
                            at = d.children[pick(&d.own.strategy, deal.class[d.actor], r.unit())];
                        }
                        visits[at] += 1;
                        for &p in s.nodes[at].players() {
                            deal.strength[p] =
                                evaluate((1u64 << deck[2 * p]) | (1u64 << deck[2 * p + 1]) | board);
                        }
                        let mut v = vec![0.0; n];
                        value(s, at, &deal, &mut v, 1.0);
                        values.add(v.into_iter());
                    }
                    (values, visits)
                })
            })
            .collect();
        work.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut visits = vec![0u32; s.nodes.len()];
    for (_, part) in &parts {
        visits.iter_mut().zip(part).for_each(|(x, y)| *x += y);
    }
    (
        Sums::measured(
            &parts.iter().map(|p| &p.0).collect::<Vec<_>>(),
            (hands / THREADS * THREADS) as f64,
        ),
        visits,
    )
}

/// The action a class takes at `u` of the way through its frequencies.
fn pick(strategy: &[Vec<f64>], class: usize, mut u: f64) -> usize {
    let mut last = 0;
    for (i, row) in strategy
        .iter()
        .enumerate()
        .filter(|(_, row)| row[class] > 0.0)
    {
        u -= row[class];
        last = i;
        if u < 0.0 {
            break;
        }
    }
    last
}
