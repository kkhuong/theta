//! ICM numbers against an independent slow implementation (audit 2026-12-22): Malmuth-Harville by
//! enumerating every finishing order, and the prize pool that all equities of a field must sum to.

use theta_payout::{equity, mtt, mtt_de};

/// Malmuth-Harville by brute force: every finishing order, its probability the product of
/// `stack / stacks left` for the player taking each place from the top.
fn brute(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    fn walk(stacks: &[f64], payouts: &[f64], left: &mut Vec<usize>, place: usize, p: f64, out: &mut [f64]) {
        if left.is_empty() {
            return;
        }
        let total: f64 = left.iter().map(|&i| stacks[i]).sum();
        for k in 0..left.len() {
            let i = left[k];
            let q = p * stacks[i] / total;
            out[i] += q * payouts.get(place).copied().unwrap_or(0.0);
            left.remove(k);
            walk(stacks, payouts, left, place + 1, q, out);
            left.insert(k, i);
        }
    }
    let mut out = vec![0.0; stacks.len()];
    walk(stacks, payouts, &mut (0..stacks.len()).collect(), 0, 1.0, &mut out);
    out
}

fn cases() -> Vec<(Vec<f64>, Vec<f64>)> {
    vec![
        (vec![5000.0, 3000.0, 2000.0], vec![50.0, 30.0, 20.0]),
        (vec![1.0, 2.0, 3.0, 4.0, 5.0], vec![40.0, 25.0, 15.0]),
        (vec![12_000.0, 800.0, 800.0, 4500.0, 23_000.0, 9100.0], vec![100.0, 60.0, 40.0, 25.0, 0.0, 0.0]),
        (vec![300.0, 7.5, 1200.0, 640.0, 640.0, 91.0, 5000.0], vec![1000.0, 500.0, 300.0, 200.0, 150.0, 120.0, 100.0, 90.0]),
        (vec![10.0, 10.0], vec![1.0]),
        (vec![17.0, 1.0, 4.0, 9.0, 2.0, 33.0, 6.0, 8.0], vec![30.0, 20.0, 10.0, 5.0, 5.0, 5.0]),
    ]
}

#[test]
fn malmuth_harville_matches_enumeration() {
    for (stacks, payouts) in cases() {
        let want = brute(&stacks, &payouts);
        for (name, got) in [
            ("icm", equity::icm(&stacks, &payouts)),
            ("icm_with_busted", equity::icm_with_busted(&stacks, &payouts)),
            ("icm_many", equity::icm_many(std::slice::from_ref(&stacks), &payouts).remove(0)),
        ] {
            for (g, w) in got.iter().zip(&want) {
                assert!((g - w).abs() <= 1e-12 * w.abs().max(1.0), "{name} {stacks:?} {payouts:?}: {got:?} vs {want:?}");
            }
        }
        // The equities share out the prizes of the places there are players for.
        let pool: f64 = payouts.iter().take(stacks.len()).sum();
        assert!((want.iter().sum::<f64>() - pool).abs() < 1e-9 * pool);
    }
}

/// Busted players (stack 0) take the places below the live ones and share those prizes.
#[test]
fn busted_players_share_the_places_below() {
    let payouts = [50.0, 30.0, 15.0, 5.0];
    let eq = equity::icm_with_busted(&[0.0, 300.0, 0.0, 700.0], &payouts);
    let live = brute(&[300.0, 700.0], &payouts);
    assert!((eq[0] - 10.0).abs() < 1e-12 && (eq[2] - 10.0).abs() < 1e-12, "{eq:?}");
    assert!((eq[1] - live[0]).abs() < 1e-12 && (eq[3] - live[1]).abs() < 1e-12, "{eq:?}");
    assert!((eq.iter().sum::<f64>() - 100.0).abs() < 1e-9);
}

/// A table that is part of a field: HRC's integral (exact below 100 others) and DE-ICM give
/// each table player the Malmuth-Harville equity of the whole field.
#[test]
fn tournament_icm_matches_enumeration() {
    for (stacks, payouts) in cases() {
        if stacks.len() < 3 {
            continue;
        }
        let want = brute(&stacks, &payouts);
        for split in 1..stacks.len() {
            let (table, others) = stacks.split_at(split);
            let hrc = mtt::equities(&payouts, table, others).unwrap();
            let de = mtt_de::equities(&payouts, table, others).unwrap();
            for i in 0..split {
                assert!((hrc[i] - want[i]).abs() < 1e-5 * want[i].abs().max(1.0), "hrc {stacks:?} split {split}: {hrc:?} vs {want:?}");
                assert!((de[i] - want[i]).abs() < 1e-10 * want[i].abs().max(1.0), "de {stacks:?} split {split}: {de:?} vs {want:?}");
            }
        }
    }
}

/// In a large field (too large to enumerate) every player's equity, each worked out with their
/// table against the rest, sums to the prizes paid: DE-ICM near exactly, HRC's approximation
/// (from 100 others) roughly.
#[test]
fn large_field_sums_to_the_prize_pool() {
    let n = 230;
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let stacks: Vec<f64> = (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            1000.0 + (seed % 60_000) as f64
        })
        .collect();
    let payouts: Vec<f64> = (0..30).map(|i| 10_000.0 / (1.0 + i as f64).powf(1.1)).collect();
    let pool: f64 = payouts.iter().sum();
    let (mut de_sum, mut hrc_sum) = (0.0, 0.0);
    for start in (0..n).step_by(9) {
        let end = (start + 9).min(n);
        let table = &stacks[start..end];
        let others: Vec<f64> = stacks[..start].iter().chain(&stacks[end..]).copied().collect();
        de_sum += mtt_de::equities(&payouts, table, &others).unwrap().iter().sum::<f64>();
        hrc_sum += mtt::equities(&payouts, table, &others).unwrap().iter().sum::<f64>();
    }
    assert!((de_sum - pool).abs() < 1e-9 * pool, "DE-ICM sums to {de_sum}, pool {pool}");
    assert!((hrc_sum - pool).abs() < 1e-3 * pool, "HRC sums to {hrc_sum}, pool {pool}");
}
