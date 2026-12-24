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

/// Any field size (`mtt_de::equities_with_busted`): up to 10 players the subset recursion's bits, from 11 to 15 DE-ICM
/// within 1e-11 of the prize pool of it, zero stacks at the table and elsewhere included; a field of 60 against HRC's
/// exact integral.
#[test]
fn fields_of_any_size_with_busted_players() {
    use theta_payout::mtt_de::{equities_with_busted, SUBSETS_UP_TO};
    let mut x = 77u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    for n in 2..=15usize {
        for case in 0..12 {
            let others: Vec<f64> = (2..n).map(|_| if next() < 0.1 { 0.0 } else { (next() * 400.0).round() + 1.0 }).collect();
            let (a, b) = ((next() * 100.0).round() + 1.0, (next() * 100.0).round() + 1.0);
            let mut tables = vec![vec![a, b], vec![a + b, 0.0], vec![0.0, a + b]];
            // Chips left by rounding count as busted. (With another player busted the two share their places' prizes, which
            // the subset recursion does not see: it ranks the crumb above a zero.)
            if others.iter().all(|&s| s > 0.0) {
                tables.push(vec![a + b - 1e-13, 1e-13]);
            }
            let payouts: Vec<f64> = (0..1 + case % n).map(|k| 10.0 / (k + 1) as f64).collect();
            let got = equities_with_busted(&payouts, &tables, &others).unwrap();
            for (t, e) in tables.iter().zip(&got) {
                let want = icm_with_busted(&[&t[..], &others[..]].concat(), &payouts);
                assert_eq!(e.len(), 2);
                for p in 0..2 {
                    if n <= SUBSETS_UP_TO {
                        assert_eq!(e[p].to_bits(), want[p].to_bits(), "{n} players {t:?}");
                    } else {
                        assert!((e[p] - want[p]).abs() < 1e-11 * payouts.iter().sum::<f64>(), "{n} players {t:?} {others:?} {payouts:?}: {} vs {}", e[p], want[p]);
                    }
                }
            }
        }
    }
    let others: Vec<f64> = (0..60).map(|k| 20.0 + (k * 29 % 90) as f64).collect();
    let payouts: Vec<f64> = (0..12).map(|k| 1.0 / (k + 1) as f64).collect();
    let e = &equities_with_busted(&payouts, &[vec![35.0, 80.0]], &others).unwrap()[0];
    let hrc = theta_payout::mtt::equities(&payouts, &[35.0, 80.0], &others).unwrap();
    assert!((0..2).all(|p| (e[p] - hrc[p]).abs() < 1e-6), "{e:?} vs {hrc:?}");
    assert!(equities_with_busted(&[], &[vec![1.0, 2.0]], &others).is_err());
    assert!(equities_with_busted(&payouts, &[vec![1.0, f64::NAN]], &others).is_err());
}

/// A stack too small for the quadrature counts as busted, whoever holds the most chips: until 2026-12-24 a stack between a
/// billionth of the average and a billionth of the largest was neither, and the whole tree was refused.
#[test]
fn a_crumb_is_busted_or_valued_never_refused() {
    use theta_payout::mtt_de::equities_with_busted;
    let mut others: Vec<f64> = (0..60).map(|k| 20.0 + (k * 29 % 90) as f64).collect();
    others.push(20_000.0);
    let payouts: Vec<f64> = (0..70).map(|k| 1.0 / (k + 1) as f64).collect();
    let busted = &equities_with_busted(&payouts, &[vec![100.0, 0.0]], &others).unwrap()[0];
    assert_eq!(busted[1], payouts[62]);
    let mut last = f64::NAN;
    // The average is about 390, the largest stack 20 000.
    for crumb in [1e-9, 1e-7, 3e-7, 1e-6, 1e-5, 1.99e-5, 2.01e-5, 1e-4, 1e-2] {
        let e = &equities_with_busted(&payouts, &[vec![100.0 - crumb, crumb]], &others).unwrap_or_else(|e| panic!("{crumb}: {e}"))[0];
        // Too little to ever be worth more than the last place, or the place above it.
        assert!(e[1] >= payouts[62] * (1.0 - 1e-9) && e[1] < payouts[61], "{crumb}: {e:?}");
        assert!((e[0] - busted[0]).abs() < 1e-3 * busted[0], "{crumb}: {e:?} vs {busted:?}");
        last = e[1];
    }
    assert!(last > payouts[62]);
}

/// What a pot is worth to a player almost sure of a seat keeps its digits (`mtt_de::pot_worth`), against the subset
/// recursion with 0 for a seat and -1 for none (values of one sign: nothing cancels there). Plain equities have no digit
/// left from a swing of about 1e-16 on.
#[test]
fn the_worth_of_a_pot_to_a_player_almost_sure_of_a_seat() {
    use theta_payout::mtt_de::{equities_less, equities_with_busted, pot_worth};
    let (pot, mut smallest) = (6.0, 1.0f64);
    for n in [9usize, 11, 14] {
        for seats in [n - 1, n - 2, n / 2] {
            for times in [1.0, 10.0, 30.0, 100.0, 1000.0] {
                let others: Vec<f64> = (0..n - 2).map(|k| 10.0 + (k * 53 % 60) as f64).collect();
                let behind = [40.0 * times, 55.0 * times];
                let missing: Vec<f64> = (0..n).map(|k| if k < seats { 0.0 } else { -1.0 }).collect();
                let risk = |oop: f64, ip: f64, p: usize| icm_with_busted(&[&[oop, ip], &others[..]].concat(), &missing)[p];
                let worth = pot_worth(&vec![1.0; seats], behind, pot, &others).unwrap();
                for p in 0..2 {
                    let ends = [risk(behind[0] + pot, behind[1], p), risk(behind[0], behind[1] + pot, p)];
                    let (win, lose) = (ends[p], ends[1 - p]);
                    let w = worth[p];
                    let what = format!("{n} left, {seats} seats, {behind:?}, player {p}: {w:?} vs {lose:e} {:e}", win - lose);
                    assert!((w.swing / (win - lose) - 1.0).abs() < 1e-7, "{what}");
                    assert!(((w.base - 1.0 + w.lose) - lose).abs() < 1e-15 + 1e-10 * lose.abs(), "{what}");
                    smallest = smallest.min(w.swing);
                }
            }
        }
    }
    assert!(smallest < 1e-30, "{smallest:e}");
    // Prizes that differ: the plain equities less the prize.
    let others: Vec<f64> = (0..40).map(|k| 20.0 + (k * 29 % 90) as f64).collect();
    let payouts: Vec<f64> = (0..12).map(|k| 1.0 / (k + 1) as f64).collect();
    let tables = [vec![35.0, 80.0], vec![115.0, 0.0]];
    let (plain, less) = (equities_with_busted(&payouts, &tables, &others).unwrap(), equities_less(&payouts, &tables, &others, 0.125).unwrap());
    for (a, b) in plain.iter().flatten().zip(less.iter().flatten()) {
        assert!((a - 0.125 - b).abs() < 1e-14, "{a} {b}");
    }
    assert!(equities_less(&payouts, &tables, &others, f64::NAN).is_err());
    assert!(pot_worth(&[], [10.0, 10.0], 6.0, &others).is_err());
}

/// Raked ends hold different totals; where the two players have the most chips they are valued on one field together, to
/// the numbers each has on its own.
#[test]
fn ends_with_different_totals_share_a_field() {
    use theta_payout::mtt_de::equities_with_busted;
    let others: Vec<f64> = (0..100).map(|k| 5.0 + (k * 37 % 60) as f64).collect();
    let payouts: Vec<f64> = (0..20).map(|k| 1.0 / (k + 3) as f64).collect();
    let tables: Vec<Vec<f64>> = (0..12).map(|k| vec![60.0 + 3.0 * k as f64, 90.0 - 3.3 * k as f64]).collect();
    let together = equities_with_busted(&payouts, &tables, &others).unwrap();
    for (t, e) in tables.iter().zip(&together) {
        let own = &equities_with_busted(&payouts, std::slice::from_ref(t), &others).unwrap()[0];
        assert!((0..2).all(|p| (own[p] - e[p]).abs() < 1e-14), "{t:?}: {own:?} vs {e:?}");
    }
}
