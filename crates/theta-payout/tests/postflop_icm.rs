//! Refactor phase 1: theta-postflop's terminal ICM (`Game::set_icm`) now uses theta-payout's
//! [`icm_with_busted`] instead of its own subset recursion. The old function is kept below, frozen; the two give
//! the same numbers up to rounding in the last bits (the sums are taken in another order), and the same
//! treatment of busted players.

use theta_payout::equity::icm_with_busted;

/// Malmuth-Harville ICM: each player's expected payout. `payouts[k]` is the prize for place
/// `k` (0 = first); missing places pay 0. Players with a zero stack finish below every live
/// player and share those places' prizes equally. Exact subset recursion, O(2^n * n): fine up
/// to about 20 live players.
fn old_icm_equity(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    let n = stacks.len();
    let prize = |k: usize| payouts.get(k).copied().unwrap_or(0.0);
    let live: Vec<usize> = (0..n).filter(|&i| stacks[i] > 0.0).collect();
    let m = live.len();
    let mut eq = vec![0.0; n];
    // Busted players share places m..n.
    let busted = n - m;
    if busted > 0 {
        let share = (m..n).map(prize).sum::<f64>() / busted as f64;
        for i in 0..n {
            if stacks[i] <= 0.0 {
                eq[i] = share;
            }
        }
    }
    if m == 0 {
        return eq;
    }
    assert!(m <= 24, "icm_equity: too many live players ({m})");
    let s: Vec<f64> = live.iter().map(|&i| stacks[i]).collect();
    let full = (1usize << m) - 1;
    // prob[mask] = probability that exactly the players in `mask` took the top places.
    let mut prob = vec![0.0f64; 1 << m];
    prob[0] = 1.0;
    for mask in 0..full {
        let p = prob[mask];
        if p == 0.0 {
            continue;
        }
        let place = mask.count_ones() as usize;
        let rest: f64 = (0..m).filter(|j| mask & (1 << j) == 0).map(|j| s[j]).sum();
        for j in 0..m {
            if mask & (1 << j) == 0 {
                let q = p * s[j] / rest;
                eq[live[j]] += q * prize(place);
                prob[mask | (1 << j)] += q;
            }
        }
    }
    eq
}


#[test]
fn postflop_icm_matches_its_former_recursion() {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut worst = 0.0f64;
    let mut identical = 0;
    let mut cases = 0;
    for n in 2..=9 {
        for _ in 0..400 {
            let stacks: Vec<f64> = (0..n).map(|_| if next() < 0.1 { 0.0 } else { (next() * 400.0).round() + 1.0 }).collect();
            let places = 1 + (next() * n as f64) as usize;
            let mut payouts: Vec<f64> = (0..places).map(|_| next() * 100.0).collect();
            payouts.sort_by(|a, b| b.partial_cmp(a).unwrap());
            let (a, b) = (old_icm_equity(&stacks, &payouts), icm_with_busted(&stacks, &payouts));
            cases += 1;
            if a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()) {
                identical += 1;
            }
            let total: f64 = payouts.iter().sum();
            for (p, q) in a.iter().zip(&b) {
                worst = worst.max((p - q).abs() / total);
            }
        }
    }
    println!("{identical} of {cases} cases bit-identical; largest difference {worst:e} of the prize pool");
    assert!(worst < 1e-14, "{worst}");
    // Busted players: the same shares.
    let (a, b) = (old_icm_equity(&[0.0, 60.0, 40.0, 0.0], &[0.5, 0.3, 0.2, 0.1]), icm_with_busted(&[0.0, 60.0, 40.0, 0.0], &[0.5, 0.3, 0.2, 0.1]));
    assert_eq!(a[0], b[0]);
    assert_eq!(a[3], b[3]);
}
