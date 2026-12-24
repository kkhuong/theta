//! The tournament ICM of the flop solver's payoffs (`mtt_de::equities_with_busted`, `pot_worth`) against computations that
//! share no code with it (second review, 2026-12-24): a recursion over who finishes first, second, ... with each place's
//! prize, and for big fields the exponential-clock integral by a plain dense Simpson rule in ln t with the places counted
//! player by player (every term positive, so a tiny chance of missing a seat keeps its digits), and a Monte Carlo draw of
//! finishing orders with its standard error.

use theta_payout::mtt_de::{equities_with_busted, pot_worth};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn prize(p: &[f64], k: usize) -> f64 {
    p.get(k).copied().unwrap_or(0.0)
}

/// Every finishing order from first place down, memorised on who is already placed. Busted players share the last places.
fn recursion(stacks: &[f64], prizes: &[f64]) -> Vec<f64> {
    let live: Vec<usize> = (0..stacks.len()).filter(|&i| stacks[i] > 0.0).collect();
    let (m, n) = (live.len(), stacks.len());
    // reach[set]: the chance that exactly `set` holds the first places.
    let mut reach = vec![0.0f64; 1 << m];
    reach[0] = 1.0;
    let mut eq = vec![0.0; n];
    for set in 0..1usize << m {
        if reach[set] == 0.0 {
            continue;
        }
        let left: f64 = (0..m).filter(|k| set >> k & 1 == 0).map(|k| stacks[live[k]]).sum();
        for k in (0..m).filter(|k| set >> k & 1 == 0) {
            let q = reach[set] * stacks[live[k]] / left;
            eq[live[k]] += q * prize(prizes, set.count_ones() as usize);
            reach[set | 1 << k] += q;
        }
    }
    if m < n {
        let share = (m..n).map(|k| prize(prizes, k)).sum::<f64>() / (n - m) as f64;
        (0..n).filter(|&i| stacks[i] <= 0.0).for_each(|i| eq[i] = share);
    }
    eq
}

/// Player 0's equity in a field of live stacks: the integral over its clock t of the density times the prize of the place
/// it then gets, by Simpson's rule on `nodes` steps of ln t.
fn dense(stacks: &[f64], prizes: &[f64], nodes: usize) -> f64 {
    let s0 = stacks[0];
    // The density is s0 t exp(-s0 t) in ln t.
    let (a, b) = ((1e-22 / s0).ln(), (60.0 / s0).ln());
    let h = (b - a) / nodes as f64;
    let places = prizes.len().min(stacks.len());
    let mut total = 0.0;
    for k in 0..=nodes {
        let t = (a + h * k as f64).exp();
        // ahead[r]: exactly r of the others finish ahead of player 0 (r < places); the rest of the mass is beyond the prizes.
        let mut ahead = vec![0.0f64; places];
        ahead[0] = 1.0;
        for &s in &stacks[1..] {
            let q = (-s * t).exp();
            let p = -(-s * t).exp_m1();
            for r in (1..places).rev() {
                ahead[r] = ahead[r] * q + ahead[r - 1] * p;
            }
            ahead[0] *= q;
        }
        let v: f64 = ahead.iter().zip(prizes).map(|(x, y)| x * y).sum();
        let w = if k == 0 || k == nodes { 1.0 } else if k % 2 == 1 { 4.0 } else { 2.0 };
        total += w * s0 * t * (-s0 * t).exp() * v;
    }
    total * h / 3.0
}

#[test]
fn small_fields_with_busts_and_ties() {
    let mut r = Rng(5);
    let mut worst = 0.0f64;
    for case in 0..400 {
        let n: usize = 2 + case % 13;
        // Equal stacks, ordinary ones, and stacks over seven orders of magnitude.
        let stack = |r: &mut Rng| match case % 3 {
            0 => 25.0,
            1 => 1.0 + 200.0 * r.next(),
            _ => 10f64.powf(-2.0 + 7.0 * r.next()),
        };
        let mut others: Vec<f64> = (2..n).map(|_| stack(&mut r)).collect();
        if n > 5 && case % 4 == 0 {
            others[1] = 0.0;
        }
        let (a, b, pot) = (stack(&mut r), stack(&mut r), 6.0);
        // Both bust at once too (an all-in split with nothing behind does not, a table of zeros is the kernel's edge).
        let tables = vec![vec![a, b + pot], vec![a + pot, b], vec![a + pot / 2.0, b + pot / 2.0], vec![a + b + pot, 0.0], vec![0.0, a + b + pot]];
        let prizes: Vec<f64> = match case % 5 {
            0 => vec![1.0],
            1 => vec![1.0; n.div_ceil(2)],
            2 => vec![1.0; n - 1],
            3 => (0..n).map(|k| 0.5f64.powi(k as i32)).collect(),
            _ => (0..n + 3).map(|k| 10.0 - k as f64 / 4.0).collect(),
        };
        let got = equities_with_busted(&prizes, &tables, &others).unwrap();
        for (t, e) in tables.iter().zip(&got) {
            let want = recursion(&[&t[..], &others[..]].concat(), &prizes);
            for p in 0..2 {
                let gap = (e[p] - want[p]).abs() / prizes[0];
                worst = worst.max(gap);
                assert!(gap < 2e-13, "{n} left, {prizes:?}, {t:?}, {others:?}: {} vs {}", e[p], want[p]);
            }
        }
    }
    println!("largest gap {worst:e} of first prize");
}

/// 180 to 2,000 left: flat, top-heavy and satellite prizes, even and very uneven stacks.
#[test]
fn big_fields_against_a_dense_integral() {
    let mut r = Rng(11);
    let sizes: &[usize] = if std::env::var_os("ICM_2000").is_some() { &[180, 600, 2000] } else { &[180, 420] };
    for &n in sizes {
        let paid = n * 3 / 20;
        for (name, prizes) in [
            ("top-heavy", (0..paid).map(|k| 1000.0 / (k + 1) as f64).collect::<Vec<f64>>()),
            ("flat", vec![7.0; paid]),
            ("satellite, one off", vec![1.0; n - 1]),
        ] {
            // Every place but the last at 2,000 left costs the plain sum minutes: up to 600 covers it.
            if n > 1000 && prizes.len() > 1000 {
                continue;
            }
            let nodes = if n > 500 { 6000 } else { 1200 };
            for uneven in [false, true] {
                // Uneven: from 0.001 to 10,000 times the smallest ordinary stack.
                let others: Vec<f64> = (2..n).map(|_| if uneven { 10f64.powf(-3.0 + 7.0 * r.next()) } else { 5.0 + 60.0 * r.next() }).collect();
                let tables = [vec![26.0, 32.0], vec![20.0, 38.0], vec![0.05, 57.95]];
                let got = equities_with_busted(&prizes, &tables, &others).unwrap();
                for (t, e) in tables.iter().zip(&got) {
                    let want = dense(&[&t[..], &others[..]].concat(), &prizes, nodes);
                    let coarse = dense(&[&t[..], &others[..]].concat(), &prizes, nodes * 2 / 3);
                    let error = (want - coarse).abs();
                    assert!((e[0] - want).abs() < 1e-9 * prizes[0] + 2.0 * error, "{n} left, {name}, uneven {uneven}, {t:?}: {} vs {want} (its own error {error:e})", e[0]);
                    assert!(error < 1e-7 * prizes[0], "the reference is not accurate: {error:e}");
                }
            }
        }
    }
}

/// Finishing orders drawn at random (the first `paid` arrivals of exponential clocks): within 4.5 standard errors.
#[test]
fn a_field_of_300_by_monte_carlo() {
    let mut r = Rng(3);
    let others: Vec<f64> = (0..298).map(|k| 5.0 + (k * 37 % 60) as f64).collect();
    let prizes: Vec<f64> = (0..45).map(|k| 100.0 / (k + 2) as f64).collect();
    let stacks = [&[60.0, 20.0][..], &others[..]].concat();
    let e = &equities_with_busted(&prizes, &[vec![60.0, 20.0]], &others).unwrap()[0];
    let draws = 60_000;
    let (mut sum, mut square) = ([0.0; 2], [0.0; 2]);
    for _ in 0..draws {
        let clock: Vec<f64> = stacks.iter().map(|s| -(1.0 - r.next()).ln() / s).collect();
        for p in 0..2 {
            let x = prize(&prizes, clock.iter().filter(|&&c| c < clock[p]).count());
            sum[p] += x;
            square[p] += x * x;
        }
    }
    for p in 0..2 {
        let mean = sum[p] / draws as f64;
        let se = ((square[p] / draws as f64 - mean * mean) / draws as f64).sqrt();
        println!("player {p}: {} drawn {mean} +- {se}", e[p]);
        assert!((e[p] - mean).abs() < 4.5 * se, "player {p}: {} vs {mean} +- {se}", e[p]);
    }
}

/// What a pot is worth to a safe seat in a big field: against the chance of missing it, which the dense integral sums from
/// positive terms.
#[test]
fn the_worth_of_a_pot_to_a_safe_stack_in_a_big_field() {
    let others: Vec<f64> = (0..148).map(|k| 10.0 + (k * 53 % 60) as f64).collect();
    let seats = 100;
    for behind in [[60.0, 90.0], [400.0, 500.0], [800.0, 900.0]] {
        let w = pot_worth(&[1.0; 100], behind, 6.0, &others).unwrap();
        for p in 0..2 {
            // The chance of missing: at least `seats` of the others ahead, the places from `seats` on paying 1.
            let missing: Vec<f64> = (0..150).map(|k| if k < seats { 0.0 } else { 1.0 }).collect();
            let miss = |own: f64, other: f64| dense(&[&[own, other][..], &others[..]].concat(), &missing, 3000);
            let (win, lose) = (miss(behind[p] + 6.0, behind[1 - p]), miss(behind[p], behind[1 - p] + 6.0));
            assert!((w[p].swing / (lose - win) - 1.0).abs() < 1e-5, "{behind:?} player {p}: {:e} vs {:e}", w[p].swing, lose - win);
        }
    }
}
