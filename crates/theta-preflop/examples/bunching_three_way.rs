//! Three-way showdowns with the folders counted, as the solver measures them ([`theta_preflop::bunching::three_way`]), against a Monte Carlo that
//! deals the folders (results/bunching_3way_2026-12-29/).
//!
//!     cargo run --release -p theta-preflop --example bunching_three_way -- [MC_DEALS] [ITERATIONS]
//!
//! Each spot is a push/fold table solved with chip EV; its ranges are read off the solve on one line: one player jams, two call, the others fold. The
//! Monte Carlo deals the looked-at hand, the two others' hands from their ranges, every folder two of the cards left (kept as often as that folder folds
//! them), then the board. It shares nothing with the measured correction but the hand evaluator and the ranges.

use theta_preflop::betting::{ActionKind, HandSetup, OUTCOMES_3WAY};
use theta_preflop::bunching::{three_way, Bunching, FolderModel};
use theta_preflop::compat::Compat;
use theta_preflop::eval::evaluate;
use theta_preflop::hands::{class_index, class_of_cards, class_weight, combos, NUM_CLASSES};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::preflop3::{self, Order};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// A combo of a range (rejection from all of them).
    fn of(&mut self, range: &[f64], most: f64) -> usize {
        loop {
            let c = self.below(1326);
            if self.unit() * most < range[combos().class[c] as usize] {
                return c;
            }
        }
    }
}

/// The looked-at class's share of the pot, over `deals` kept deals.
fn monte_carlo(class: usize, others: [&[f64]; 2], folds: &[Vec<f64>], deals: usize, seed: u64) -> (f64, f64) {
    let t = combos();
    let most = others.map(|r| r.iter().copied().fold(0.0, f64::max));
    let mine = &t.class_combos[class];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let parts: Vec<(f64, f64, usize)> = std::thread::scope(|s| {
        let run: Vec<_> = (0..threads)
            .map(|i| {
                s.spawn(move || {
                    let mut rng = Rng(seed.wrapping_mul(0xD134_2543_DE82_EF95).wrapping_add(i as u64) ^ 0x5555);
                    let (mut sum, mut sq, mut n) = (0.0, 0.0, 0);
                    'deal: while n < deals / threads {
                        let h = t.cards[mine[rng.below(mine.len())] as usize];
                        let a = t.cards[rng.of(others[0], most[0])];
                        let b = t.cards[rng.of(others[1], most[1])];
                        if h & a != 0 || h & b != 0 || a & b != 0 {
                            continue;
                        }
                        let mut used = h | a | b;
                        let mut card = |rng: &mut Rng| loop {
                            let c = rng.below(52) as u8;
                            if used >> c & 1 == 0 {
                                used |= 1 << c;
                                return c;
                            }
                        };
                        for f in folds {
                            let hand = class_of_cards(card(&mut rng), card(&mut rng));
                            if rng.unit() >= f[hand] {
                                continue 'deal;
                            }
                        }
                        let board = (0..5).fold(0u64, |b, _| b | 1 << card(&mut rng));
                        let v = [h, a, b].map(|x| evaluate(board | x));
                        let best = v.into_iter().max().unwrap();
                        let x = if v[0] == best { 1.0 / v.iter().filter(|&&x| x == best).count() as f64 } else { 0.0 };
                        sum += x;
                        sq += x * x;
                        n += 1;
                    }
                    (sum, sq, n)
                })
            })
            .collect();
        run.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let (sum, sq, n) = parts.iter().fold((0.0, 0.0, 0), |t, p| (t.0 + p.0, t.1 + p.1, t.2 + p.2));
    let mean = sum / n as f64;
    (mean, ((sq / n as f64 - mean * mean) / n as f64).sqrt())
}

fn main() {
    let arg = |i: usize, d: usize| std::env::args().nth(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (deals, iterations) = (arg(1, 2_000_000), arg(2, 300));
    // Name, stacks in bb behind the ante, ante a player in bb, who is in (the first jams).
    let table: Vec<(&str, Vec<f64>, f64, [usize; 3])> = vec![
        ("8 players 20bb, CO jams, BTN and BB call", vec![20.0; 8], 0.125, [4, 5, 7]),
        ("4 players 5bb, CO jams, BTN and BB call", vec![5.0; 4], 0.125, [0, 1, 3]),
        ("4 players 10bb, CO jams, SB and BB call", vec![10.0; 4], 0.0, [0, 2, 3]),
        ("5 players 8bb, BTN jams, SB and BB call", vec![8.0; 5], 0.125, [2, 3, 4]),
        ("6 players 15bb, LJ jams, CO and BB call", vec![15.0; 6], 0.125, [0, 2, 5]),
        ("7 players 12bb, HJ jams, BTN and SB call", vec![12.0; 7], 0.125, [2, 4, 5]),
        ("8 players 30bb, UTG jams, HJ and BB call", vec![30.0; 8], 0.125, [0, 3, 7]),
        ("8 players 10bb, BTN jams, SB and BB call", vec![10.0; 8], 0.125, [5, 6, 7]),
        ("8 players, HJ 3.7bb jams, BTN 1.6bb and BB 7.4bb call", vec![45.5, 10.0, 12.5, 3.67, 9.27, 1.63, 12.55, 7.4], 0.125, [3, 5, 7]),
    ];
    let heroes: Vec<String> = std::env::var("HEROES").unwrap_or_else(|_| "AA,TT,AKo,76s,22,65o,K5o,KTs,A5s,Q8o".into()).split(',').map(String::from).collect();
    let only = std::env::var("ONLY").ok();
    let three = preflop3::table(Compat::Fixed).unwrap();
    let mut all: Vec<(f64, f64)> = Vec::new();
    for (index, (name, stacks, ante, seats)) in table.iter().enumerate().filter(|(i, _)| only.as_ref().is_none_or(|o| o.split(',').any(|x| x == i.to_string()))) {
        let setup = HandSetup::new(stacks.iter().map(|s| (s * 10_000.0) as i64).collect(), 10_000, 5_000, (ante * 10_000.0) as i64).with_compat(Compat::Fixed);
        let mut s = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
        s.set_bunching(Bunching::Folded).unwrap();
        s.iterate(iterations).unwrap();
        let (mut node, mut folds, mut ranges) = (0, Vec::new(), Vec::new());
        while let Some(d) = s.nodes[node].decision() {
            let on = seats.contains(&d.actor);
            let is = |c: usize| s.nodes[d.children[c]].edge.iter().find(|a| a.player as usize == d.actor).is_some_and(|a| (a.kind == ActionKind::Fold) != on);
            let c = (0..d.children.len()).find(|&c| is(c)).expect("that action");
            if on { &mut ranges } else { &mut folds }.push(d.strategy[c].clone());
            node = d.children[c];
        }
        assert_eq!(ranges.len(), 3, "{name}");
        let pct = |r: &[f64]| (0..NUM_CLASSES).map(|c| r[c] * class_weight(c) as f64).sum::<f64>() / 13.26;
        println!("{index}. {name}: in {:.1?} %, fold {:.1?} %", ranges.iter().map(|r| pct(r)).collect::<Vec<_>>(), folds.iter().map(|r| pct(r)).collect::<Vec<_>>());
        let models: Vec<FolderModel> = folds.iter().map(|f| FolderModel::new(f)).collect();
        let start = std::time::Instant::now();
        let mut here = Vec::new();
        let mut rows = Vec::new();
        for local in 0..3 {
            let shift = three_way::measure(local, [&ranges[0], &ranges[1], &ranges[2]], &models, three_way::NOISE).expect("folders");
            rows.push((local, shift));
        }
        let ms = start.elapsed().as_secs_f64() * 1e3;
        println!("deals measured: {:?}", rows.iter().map(|r| r.1.deals).collect::<Vec<_>>());
        for (local, shift) in &rows {
            let (first, second, order) = [(1, 2, Order::P123), (0, 2, Order::P213), (0, 1, Order::P312)][*local];
            for (n, h) in heroes.iter().enumerate() {
                let x = class_index(h).unwrap();
                let mut plain = [0.0; 13];
                for (b, rb) in ranges[first].iter().enumerate().filter(|r| *r.1 > 0.0) {
                    for (c, rc) in ranges[second].iter().enumerate().filter(|r| *r.1 > 0.0) {
                        three.add_results(x, b, c, &mut plain, rb * rc);
                    }
                }
                let sum: f64 = plain.iter().sum();
                // The looked-at player first in the table's row, the seats' order in the solver's.
                let of = |k: usize, seat: usize| {
                    let o = OUTCOMES_3WAY[k];
                    if o[seat] == 1 { 1.0 / o.iter().filter(|&&r| r == 1).count() as f64 } else { 0.0 }
                };
                let before: f64 = (0..13).map(|k| plain[k] / sum * of(k, 0)).sum();
                let after: f64 = (0..13).map(|k| (plain[order.map()[k]] / sum + shift.share[x * 13 + k]) * of(k, *local)).sum();
                let (mc, se) = monte_carlo(x, [&ranges[first], &ranges[second]], &folds, deals, (index * 100 + local * 20 + n) as u64 + 1);
                println!("{{\"spot\": {index}, \"seat\": {local}, \"hand\": \"{h}\", \"mc\": {mc:.4}, \"se\": {se:.4}, \"plain\": {before:.4}, \"measured\": {after:.4}}}");
                here.push(((before - mc).abs(), (after - mc).abs()));
            }
        }
        let say = |name: &str, v: &[(f64, f64)]| {
            let of = |f: &dyn Fn(&(f64, f64)) -> f64| (v.iter().map(f).sum::<f64>() / v.len() as f64, v.iter().map(f).fold(0.0, f64::max));
            let (p, m) = (of(&|x| x.0), of(&|x| x.1));
            println!("== {name}: plain mean {:.4} max {:.4}, measured mean {:.4} max {:.4}", p.0, p.1, m.0, m.1);
        };
        say(&format!("{index} ({ms:.0} ms for the three seats)"), &here);
        all.extend(here);
        if index + 1 == table.len() {
            say("all", &all);
        }
    }
}
