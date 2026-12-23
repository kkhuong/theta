//! The bunching effect at three-way all-in showdowns against an independent Monte Carlo
//! (results/bunching_3way_2026-12-22/).
//!
//!     cargo run --profile fast-test -p theta-preflop --example bunching_equity3 -- [DEALS] [ITERATIONS]
//!
//! Spot: 8-max, 20bb, chip EV, ante 0.125bb from every player taken from the stack (so 20bb behind after posting),
//! no rake. theta solves it (enumerated push/fold, fictitious play, ITERATIONS, `bunching: folded`), then the
//! ranges are read off the solve on the line UTG, UTG+1, LJ, HJ fold, the CO jams, the BTN calls, the SB folds:
//! the big blind's hand against the CO's jam range and the BTN's call range, with five folders (UTG..HJ with
//! their first-in fold ranges, the SB with its fold range facing the jam and the call).
//!
//! For each big-blind class it prints the equity (share of the pot, ties split) as
//! - `plain`: the three-way table (only the three live hands out of the deck);
//! - `model_*`: candidate three-way bunching models (below `main`): `range_only` who meets whom to the card pairs
//!   between the hands; `triple_fit*` that plus the board, each deal's outcomes fitted to the three pairwise
//!   two-way board shifts (`avail`: the moments scaled to the cards the third hand leaves; `no_bc`: the two
//!   villains' result left as it is); `class_fit*` the same fit applied once to the hero's whole outcome
//!   distribution with the two-way ratios aggregated over the ranges (the form a solver could afford);
//! - `mc_plain`, `mc_folded`, `mc_range_only`: a Monte Carlo that deals each folder a hand from the rest of the
//!   deck and keeps the deal with that hand's fold probability (rejection), then the two jammers' hands with
//!   their range weights, then the board (`range_only`: the folders' cards go back for the board). It shares
//!   nothing with the model but the hand evaluator.

use std::sync::atomic::{AtomicU64, Ordering};
use theta_preflop::betting::{HandSetup, OUTCOMES_3WAY};
use theta_preflop::bunching::{self, BoardTable, Bunching, FolderModel};
use theta_preflop::compat::Compat;
use theta_preflop::eval::evaluate;
use theta_preflop::hands::{class_index, class_name, class_of_cards, NUM_CLASSES};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::preflop3;

const N: usize = NUM_CLASSES;

/// xoshiro256** seeded by splitmix64.
struct Rng([u64; 4]);
impl Rng {
    fn new(mut seed: u64) -> Self {
        let mut s = [0u64; 4];
        for v in s.iter_mut() {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            *v = z ^ (z >> 31);
        }
        Rng(s)
    }
    fn next(&mut self) -> u64 {
        let s = &mut self.0;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }
    fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Hero's share of the pot in outcome `o` (ranks of hero, villain 1, villain 2).
fn share(o: &[u8; 3]) -> f64 {
    if o[0] != 1 {
        return 0.0;
    }
    1.0 / o.iter().filter(|&&r| r == 1).count() as f64
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Plain,
    Folded,
    RangeOnly,
}

/// Monte Carlo equity of `hero` against villains drawn from `v1` and `v2` (weights in [0, 1]), with the folders
/// dealt first (`Mode::Plain`: no folders). Returns (mean, standard error, deals).
#[allow(clippy::too_many_arguments)]
fn monte_carlo(
    hero: usize,
    v1: &[f64],
    v2: &[f64],
    folds: &[Vec<f64>],
    deals: u64,
    seed: u64,
    mode: Mode,
    threads: usize,
) -> (f64, f64, u64) {
    let combos: Vec<(u8, u8)> = (0..52u8)
        .flat_map(|a| (0..a).map(move |b| (a, b)))
        .filter(|&(a, b)| class_of_cards(a, b) == hero)
        .collect();
    let done = AtomicU64::new(0);
    let parts: Vec<(f64, f64, u64)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let (combos, done) = (&combos, &done);
                scope.spawn(move || {
                    let mut rng = Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(t as u64));
                    let (mut sum, mut sq, mut n) = (0.0, 0.0, 0u64);
                    let mut deck = [0u8; 52];
                    let per = deals / threads as u64 + 1;
                    while n < per {
                        let (h1, h2) = combos[rng.below(combos.len())];
                        let mut len = 0;
                        for c in 0..52u8 {
                            if c != h1 && c != h2 {
                                deck[len] = c;
                                len += 1;
                            }
                        }
                        let mut draw = |len: &mut usize, rng: &mut Rng| {
                            let i = rng.below(*len);
                            let c = deck[i];
                            deck[i] = deck[*len - 1];
                            *len -= 1;
                            c
                        };
                        let mut kept = true;
                        if mode != Mode::Plain {
                            for f in folds {
                                let (a, b) = (draw(&mut len, &mut rng), draw(&mut len, &mut rng));
                                if rng.unit() >= f[class_of_cards(a, b)] {
                                    kept = false;
                                    break;
                                }
                            }
                        }
                        if !kept {
                            continue;
                        }
                        let (a1, a2) = (draw(&mut len, &mut rng), draw(&mut len, &mut rng));
                        if rng.unit() >= v1[class_of_cards(a1, a2)] {
                            continue;
                        }
                        let (b1, b2) = (draw(&mut len, &mut rng), draw(&mut len, &mut rng));
                        if rng.unit() >= v2[class_of_cards(b1, b2)] {
                            continue;
                        }
                        let mut board = 0u64;
                        if mode == Mode::RangeOnly {
                            let used = 1u64 << h1
                                | 1u64 << h2
                                | 1u64 << a1
                                | 1u64 << a2
                                | 1u64 << b1
                                | 1u64 << b2;
                            while board.count_ones() < 5 {
                                let c = rng.below(52);
                                if (used | board) >> c & 1 == 0 {
                                    board |= 1u64 << c;
                                }
                            }
                        } else {
                            for _ in 0..5 {
                                board |= 1u64 << draw(&mut len, &mut rng);
                            }
                        }
                        let s = [
                            evaluate(board | 1u64 << h1 | 1u64 << h2),
                            evaluate(board | 1u64 << a1 | 1u64 << a2),
                            evaluate(board | 1u64 << b1 | 1u64 << b2),
                        ];
                        let best = s[0].max(s[1]).max(s[2]);
                        let x = if s[0] == best {
                            1.0 / s.iter().filter(|&&v| v == best).count() as f64
                        } else {
                            0.0
                        };
                        sum += x;
                        sq += x * x;
                        n += 1;
                    }
                    done.fetch_add(n, Ordering::Relaxed);
                    (sum, sq, n)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let (sum, sq, n) = parts
        .iter()
        .fold((0.0, 0.0, 0u64), |a, p| (a.0 + p.0, a.1 + p.1, a.2 + p.2));
    let mean = sum / n as f64;
    (mean, ((sq / n as f64 - mean * mean) / n as f64).sqrt(), n)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let deals: u64 = args
        .get(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_500_000);
    let iterations: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(300);
    let threads: usize = std::env::var("MC_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4);
    let heroes: Vec<String> = std::env::var("HEROES")
        .unwrap_or_else(|_| "TT,AKo,76s,22".into())
        .split(',')
        .map(String::from)
        .collect();

    // 8-max, 20bb (2000 chips), blinds 100/50, ante 12.5 chips from every player; engine units are 1/100 chip.
    let setup = HandSetup::new(vec![200_000; 8], 10_000, 5_000, 1_250).with_compat(Compat::Fixed);
    let mut s = Solver::new(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        AlgorithmKind::FictitiousPlay,
    )
    .unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(iterations).unwrap();
    let dec = |node: usize| s.nodes[node].decision().expect("a decision");
    // Seats 0 UTG .. 5 BTN, 6 SB, 7 BB; action 0 folds, 1 jams or calls.
    let mut node = 0;
    let mut folds: Vec<Vec<f64>> = Vec::new();
    for seat in 0..4 {
        assert_eq!(dec(node).actor, seat);
        folds.push(dec(node).strategy[0].clone());
        node = dec(node).children[0];
    }
    assert_eq!(dec(node).actor, 4);
    let co = dec(node).strategy[1].clone();
    node = dec(node).children[1];
    assert_eq!(dec(node).actor, 5);
    let btn = dec(node).strategy[1].clone();
    node = dec(node).children[1];
    assert_eq!(dec(node).actor, 6);
    folds.push(dec(node).strategy[0].clone());
    node = dec(node).children[0];
    assert_eq!(dec(node).actor, 7);
    let pct = |r: &[f64]| {
        100.0
            * (0..N)
                .map(|c| r[c] * theta_preflop::hands::class_weight(c) as f64)
                .sum::<f64>()
            / 1326.0
    };
    eprintln!(
        "ranges: folds {:?} %, CO jam {:.1} %, BTN call {:.1} %",
        folds
            .iter()
            .map(|f| format!("{:.1}", pct(f)))
            .collect::<Vec<_>>(),
        pct(&co),
        pct(&btn)
    );
    let ranges_out = std::env::var("RANGES_OUT").unwrap_or_else(|_| "/dev/null".into());
    std::fs::write(
        &ranges_out,
        format!(
            "{{\"ranges\": {{\"folds\": {}, \"co_jam\": {}, \"btn_call\": {}}}}}\n",
            serde_json::to_string(&folds).unwrap(),
            serde_json::to_string(&co).unwrap(),
            serde_json::to_string(&btn).unwrap()
        ),
    )
    .unwrap();

    let table = preflop3::table(Compat::Fixed).unwrap();
    let models: Vec<FolderModel> = folds.iter().map(|f| FolderModel::new(f)).collect();
    let mut results = vec![0.0; N * N * 3];
    for a in 0..N {
        for b in 0..N {
            let m = theta_preflop::preflop::matchup(a, b, Compat::Fixed);
            results[(a * N + b) * 3..(a * N + b) * 3 + 3].copy_from_slice(&[m.tie, m.win, m.lose]);
        }
    }
    let board = BoardTable::get().unwrap();
    let model = Model::new(&models, &results, board);
    let fits = [(true, false), (true, true), (false, true)];

    for h in &heroes {
        let a = class_index(h).expect("hero class");
        let t = std::time::Instant::now();
        // Triple level: every deal (a, b, c) of the two ranges weighed and fitted on its own.
        let triple = |deal: bool, board: Option<(bool, bool)>| {
            let (mut num, mut den) = (0.0, 0.0);
            for b in (0..N).filter(|&b| co[b] > 0.0) {
                for c in (0..N).filter(|&c| btn[c] > 0.0) {
                    let r = table.results(a, b, c);
                    let w = co[b]
                        * btn[c]
                        * if deal {
                            model.deal_weight(a, b, c)
                        } else {
                            1.0
                        };
                    let r = match board {
                        None => r,
                        Some((with_bc, avail)) => {
                            let ratio = |x, y, z| {
                                if avail {
                                    model.scaled_ratio(x, y, z)
                                } else {
                                    model.ratio[x * N + y]
                                }
                            };
                            let bc = if with_bc { ratio(b, c, a) } else { [1.0; 3] };
                            fit(&r, &ratio(a, b, c), &ratio(a, c, b), &bc)
                        }
                    };
                    for (k, o) in OUTCOMES_3WAY.iter().enumerate() {
                        num += w * r[k] * share(o);
                        den += w * r[k];
                    }
                }
            }
            num / den
        };
        let plain = triple(false, None);
        let range_only = triple(true, None);
        let triples: Vec<f64> = fits
            .iter()
            .map(|&(bc, avail)| triple(true, Some((bc, avail))))
            .collect();
        // Class level: the hero's plain outcome distribution against the two ranges, fitted to the two-way
        // bunched/plain ratios of its three pairwise results aggregated over the ranges (what a solver could
        // afford per end node).
        let mut d = [0.0; 13];
        for (b, &rb) in co.iter().enumerate() {
            for (c, &rc) in btn.iter().enumerate() {
                let w = rb * rc;
                if w > 0.0 {
                    table.add_results(a, b, c, &mut d, w);
                }
            }
        }
        let (ab, ac, bc) = (
            model.ratio_vs(a, &co),
            model.ratio_vs(a, &btn),
            model.ratio_ranges(&co, &btn),
        );
        let class_eq = |q: &[f64; 13]| {
            let num: f64 = OUTCOMES_3WAY
                .iter()
                .enumerate()
                .map(|(k, o)| q[k] * share(o))
                .sum();
            num / q.iter().sum::<f64>()
        };
        let class_fit = class_eq(&fit(&d, &ab, &ac, &bc));
        let class_fit_no_bc = class_eq(&fit(&d, &ab, &ac, &[1.0; 3]));

        // DEALS = 0: the models only.
        let mc = |seed, mode| {
            if deals == 0 {
                (f64::NAN, 0.0, 0)
            } else {
                monte_carlo(a, &co, &btn, &folds, deals, seed, mode, threads)
            }
        };
        let (mp, sp, np) = mc(11, Mode::Plain);
        let (mf, sf, nf) = mc(12, Mode::Folded);
        let (mr, sr, _) = mc(13, Mode::RangeOnly);
        println!(
            "{{\"hero\": \"{}\", \"plain\": {plain:.4}, \"model_range_only\": {range_only:.4}, \"model_triple_fit\": {:.4}, \"model_triple_fit_avail\": {:.4}, \"model_triple_fit_avail_no_bc\": {:.4}, \"model_class_fit\": {class_fit:.4}, \"model_class_fit_no_bc\": {class_fit_no_bc:.4}, \"mc_plain\": {mp:.4}, \"mc_plain_se\": {sp:.4}, \"mc_folded\": {mf:.4}, \"mc_folded_se\": {sf:.4}, \"mc_range_only\": {mr:.4}, \"mc_range_only_se\": {sr:.4}, \"deals\": [{np}, {nf}], \"seconds\": {:.0}}}",
            class_name(a),
            triples[0],
            triples[1],
            triples[2],
            t.elapsed().as_secs_f64()
        );
    }
}

// ---------------------------------------------------------------------------------------------------
// The candidate three-way models (validation only; the solver keeps the plain three-way table)
// ---------------------------------------------------------------------------------------------------

/// The pairwise result each three-way outcome implies for the seat pairs (0, 1), (0, 2), (1, 2): two-way outcome
/// index (0 tie, 1 the first of the pair wins, 2 the second).
fn relations() -> [[usize; 3]; 13] {
    std::array::from_fn(|k| {
        let o = OUTCOMES_3WAY[k];
        let pairs = [(0, 1), (0, 2), (1, 2)];
        std::array::from_fn(|p| {
            let (x, y) = pairs[p];
            if o[x] == o[y] {
                0
            } else if o[x] < o[y] {
                1
            } else {
                2
            }
        })
    })
}

/// Iterative proportional fitting (the log-linear model with pairwise terms): the distribution closest to `p`
/// whose three pairwise-result marginals are `p`'s times the ratios (`[tie, first wins, second wins]` of seats
/// (0, 1), (0, 2), (1, 2)), each renormalised to `p`'s total.
fn fit(p: &[f64; 13], r01: &[f64; 3], r02: &[f64; 3], r12: &[f64; 3]) -> [f64; 13] {
    let rel = relations();
    let total: f64 = p.iter().sum();
    if total <= 0.0 {
        return *p;
    }
    let ratios = [r01, r02, r12];
    let mut target = [[0.0f64; 3]; 3];
    for (pair, t) in target.iter_mut().enumerate() {
        for (k, &v) in p.iter().enumerate() {
            t[rel[k][pair]] += v;
        }
        for r in 0..3 {
            t[r] *= ratios[pair][r];
        }
        let sum: f64 = t.iter().sum();
        if sum > 0.0 {
            t.iter_mut().for_each(|v| *v *= total / sum);
        }
    }
    let mut q = *p;
    for _ in 0..8 {
        for (pair, t) in target.iter().enumerate() {
            let mut m = [0.0f64; 3];
            for (k, &v) in q.iter().enumerate() {
                m[rel[k][pair]] += v;
            }
            for (k, v) in q.iter_mut().enumerate() {
                let r = rel[k][pair];
                if m[r] > 0.0 {
                    *v *= t[r] / m[r];
                }
            }
        }
    }
    q
}

/// Cards of rank `r` in a hand of class `c` (row and column of the 13 x 13 grid are the two ranks).
fn rank_count(c: usize, r: usize) -> usize {
    usize::from(c / 13 == r) + usize::from(c % 13 == r)
}

struct Model<'a> {
    /// `prod_j P(j folds | the class's two cards dead) / P(j folds)`.
    single: Vec<f64>,
    /// `bunching::pair_weights`, index `i (i + 1) / 2 + j` with `i >= j`.
    pair: Vec<f64>,
    /// The folders' board weights with six live cards out.
    eps: [f64; 13],
    /// Board-only shift of `x` against `y`, `[tie, x wins, y wins]`: `P'(outcome) / P(outcome)`.
    ratio: Vec<[f64; 3]>,
    /// The two-way bunched table (who meets whom and the board).
    two: Vec<f64>,
    results: &'a [f64],
    board: &'a BoardTable,
}

impl<'a> Model<'a> {
    fn new(folders: &[FolderModel], results: &'a [f64], board: &'a BoardTable) -> Self {
        let mut single = vec![1.0; N];
        for f in folders.iter().filter(|f| f.folds()) {
            for (x, v) in single.iter_mut().enumerate() {
                *v *= f.single(x);
            }
        }
        let pair = bunching::pair_weights(folders);
        let mut q = [0.0; 13];
        for f in folders.iter().filter(|f| f.folds()) {
            for (r, v) in q.iter_mut().enumerate() {
                *v += f.holds(r) * 52.0 / 46.0;
            }
        }
        let eps = bunching::board_weights(&q);
        let mut m = Model {
            single,
            pair,
            eps,
            ratio: vec![[1.0; 3]; N * N],
            two: bunching::two_way(results, folders, board).table,
            results,
            board,
        };
        for x in 0..N {
            for y in 0..N {
                m.ratio[x * N + y] = m.board_ratio(x, y, &eps);
            }
        }
        m
    }

    fn board_ratio(&self, x: usize, y: usize, eps: &[f64; 13]) -> [f64; 3] {
        let r = &self.results[(x * N + y) * 3..(x * N + y) * 3 + 3];
        let f = r[0] + r[1] + r[2];
        if f <= 0.0 {
            return [1.0; 3];
        }
        let n = bunching::board_outcomes(self.board, x, y, [r[0], r[1], r[2]], eps);
        std::array::from_fn(|k| if r[k] > 0.0 { n[k] * f / r[k] } else { 1.0 })
    }

    /// Who meets whom, to the pairs of cards between the hands: `M(a, b) M(a, c) M(b, c) / (s(a) s(b) s(c))`.
    fn deal_weight(&self, a: usize, b: usize, c: usize) -> f64 {
        let m = |x: usize, y: usize| {
            let (i, j) = (x.max(y), x.min(y));
            self.pair[i * (i + 1) / 2 + j]
        };
        m(a, b) * m(a, c) * m(b, c) / (self.single[a] * self.single[b] * self.single[c])
    }

    /// [`Self::ratio`] of `x` against `y` with the board moments scaled to the cards of each rank the third hand
    /// `z` leaves in the deck.
    fn scaled_ratio(&self, x: usize, y: usize, z: usize) -> [f64; 3] {
        let mut e = [0.0; 13];
        for (r, e) in e.iter_mut().enumerate() {
            let avail = 4.0 - (rank_count(x, r) + rank_count(y, r)) as f64;
            let left = avail - rank_count(z, r) as f64;
            *e = if avail > 0.0 {
                self.eps[r] * left / avail
            } else {
                0.0
            };
        }
        self.board_ratio(x, y, &e)
    }

    /// The two-way bunched/plain ratio of class `a` against a range, per outcome.
    fn ratio_vs(&self, a: usize, range: &[f64]) -> [f64; 3] {
        let (mut num, mut den) = ([0.0; 3], [0.0; 3]);
        for (b, &w) in range.iter().enumerate() {
            for k in 0..3 {
                num[k] += w * self.two[(a * N + b) * 3 + k];
                den[k] += w * self.results[(a * N + b) * 3 + k];
            }
        }
        std::array::from_fn(|k| if den[k] > 0.0 { num[k] / den[k] } else { 1.0 })
    }

    /// The same for one range against another.
    fn ratio_ranges(&self, x: &[f64], y: &[f64]) -> [f64; 3] {
        let (mut num, mut den) = ([0.0; 3], [0.0; 3]);
        for (a, &xa) in x.iter().enumerate() {
            for (b, &yb) in y.iter().enumerate() {
                let w = xa * yb;
                for k in 0..3 {
                    num[k] += w * self.two[(a * N + b) * 3 + k];
                    den[k] += w * self.results[(a * N + b) * 3 + k];
                }
            }
        }
        std::array::from_fn(|k| if den[k] > 0.0 { num[k] / den[k] } else { 1.0 })
    }
}
