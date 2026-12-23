//! The bunching effect's all-in equity against an independent Monte Carlo (results/pushfold_bunching_2026-12-22/).
//!
//!     cargo run --profile fast-test -p theta-preflop --example bunching_equity -- SPEC.json
//!
//! SPEC: `{"folds": [{"AA": 0.0, "72o": 1.0, ...}, ...], "villain": {"AA": 1.0, ...}, "hero": ["TT", ...],
//! "deals": 2000000, "seed": 7}`: each folder's fold probability per class (a class left out folds 0), the
//! villain's range (weight per class), the hero classes. For each hero class it prints the equity against
//! the villain range:
//! - `plain`: the two-way table (only the two live hands out of the deck);
//! - `model`: theta's bunching model (`theta_preflop::bunching::two_way`);
//! - `mc_plain` / `mc_folded`: a Monte Carlo that deals every folder a hand from the rest of the deck and keeps
//!   the deal with the fold probability of that hand (rejection), then the villain hand with its range weight,
//!   then the board, and evaluates the showdown. It shares nothing with the model but the hand evaluator.
//!
//! The Monte Carlo is exact for the joint deal (folders' hands disjoint from each other), the model treats the
//! folders as independent and the board to first order: the difference is the model's error.

use serde_json::Value;
use theta_preflop::bunching::{self, BoardTable, FolderModel};
use theta_preflop::compat::Compat;
use theta_preflop::eval::evaluate;
use theta_preflop::hands::{class_index, class_name, class_of_cards, NUM_CLASSES};
use theta_preflop::preflop;

const N: usize = NUM_CLASSES;

fn classes(v: &Value) -> Vec<f64> {
    let mut out = vec![0.0; N];
    for (name, w) in v.as_object().expect("a map of class names to numbers") {
        let c = class_index(name).unwrap_or_else(|| panic!("not a hand class: {name}"));
        out[c] = w.as_f64().expect("a number");
    }
    out
}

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

/// Monte Carlo equity of `hero` against `villain` with `folds` dealt first (empty: no folders).
fn monte_carlo(hero: usize, villain: &[f64], folds: &[Vec<f64>], deals: u64, seed: u64, range_only: bool) -> (f64, f64) {
    let vmax = villain.iter().cloned().fold(0.0, f64::max);
    let combos: Vec<(u8, u8)> = (0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).filter(|&(a, b)| class_of_cards(a, b) == hero).collect();
    let mut rng = Rng::new(seed);
    let (mut sum, mut sq, mut n) = (0.0, 0.0, 0u64);
    let mut deck = [0u8; 52];
    while n < deals {
        let (h1, h2) = combos[rng.below(combos.len())];
        let mut len = 0;
        for c in 0..52u8 {
            if c != h1 && c != h2 {
                deck[len] = c;
                len += 1;
            }
        }
        // Partial Fisher-Yates: draw cards one at a time from the rest of the deck.
        let mut draw = |len: &mut usize, rng: &mut Rng| {
            let i = rng.below(*len);
            let c = deck[i];
            deck[i] = deck[*len - 1];
            *len -= 1;
            c
        };
        let mut kept = true;
        for f in folds {
            let (a, b) = (draw(&mut len, &mut rng), draw(&mut len, &mut rng));
            if rng.unit() >= f[class_of_cards(a, b)] {
                kept = false;
                break;
            }
        }
        if !kept {
            continue;
        }
        let (v1, v2) = (draw(&mut len, &mut rng), draw(&mut len, &mut rng));
        if rng.unit() * vmax >= villain[class_of_cards(v1, v2)] {
            continue;
        }
        let mut board = 0u64;
        if range_only {
            // The folders' cards go back into the deck: only whom the hero meets is conditioned.
            let used = 1u64 << h1 | 1u64 << h2 | 1u64 << v1 | 1u64 << v2;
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
        let mine = evaluate(board | 1u64 << h1 | 1u64 << h2);
        let theirs = evaluate(board | 1u64 << v1 | 1u64 << v2);
        let x = if mine > theirs { 1.0 } else if mine == theirs { 0.5 } else { 0.0 };
        sum += x;
        sq += x * x;
        n += 1;
    }
    let mean = sum / n as f64;
    (mean, ((sq / n as f64 - mean * mean) / n as f64).sqrt())
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: bunching_equity SPEC.json");
    let spec: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("read the spec")).expect("JSON");
    let folds: Vec<Vec<f64>> = spec["folds"].as_array().expect("folds").iter().map(classes).collect();
    let villain = classes(&spec["villain"]);
    let deals = spec["deals"].as_u64().unwrap_or(1_000_000);
    let seed = spec["seed"].as_u64().unwrap_or(7);
    // "range_check": true also runs the Monte Carlo with the folders' cards back in the deck for the board.
    let range_check = spec["range_check"].as_bool().unwrap_or(false);
    let mut results = vec![0.0; N * N * 3];
    for a in 0..N {
        for b in 0..N {
            let m = preflop::matchup(a, b, Compat::Fixed);
            results[(a * N + b) * 3..(a * N + b) * 3 + 3].copy_from_slice(&[m.tie, m.win, m.lose]);
        }
    }
    let models: Vec<FolderModel> = folds.iter().map(|f| FolderModel::new(f)).collect();
    let board = BoardTable::get().expect("board table");
    let two = bunching::two_way(&results, &models, board);
    let range_part = bunching::two_way_parts(&results, &models, None);
    let equity = |table: &[f64], a: usize| {
        let (mut num, mut den) = (0.0, 0.0);
        for b in 0..N {
            let r = &table[(a * N + b) * 3..(a * N + b) * 3 + 3];
            num += villain[b] * (r[1] + 0.5 * r[0]);
            den += villain[b] * (r[0] + r[1] + r[2]);
        }
        num / den
    };
    for h in spec["hero"].as_array().expect("hero") {
        let a = class_index(h.as_str().unwrap()).expect("hero class");
        let (mp, sp) = monte_carlo(a, &villain, &[], deals, seed, false);
        let (mf, sf) = monte_carlo(a, &villain, &folds, deals, seed + 1, false);
        let (mr, _) = if range_check { monte_carlo(a, &villain, &folds, deals, seed + 2, true) } else { (f64::NAN, 0.0) };
        println!(
            "{{\"hero\": \"{}\", \"plain\": {:.4}, \"model\": {:.4}, \"model_range_only\": {:.4}, \"mc_plain\": {:.4}, \"mc_plain_se\": {:.4}, \"mc_folded\": {:.4}, \"mc_folded_se\": {:.4}, \"mc_range_only\": {:.4}, \"deals\": {deals}}}",
            class_name(a),
            equity(&results, a),
            equity(&two.table, a),
            equity(&range_part.table, a),
            mp,
            sp,
            mf,
            sf,
            mr
        );
    }
}
