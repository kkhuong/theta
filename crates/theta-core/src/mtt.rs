//! ICM for a table that is part of a larger tournament ("MTT ICM").
//!
//! Ported from HRC class `lg`. The players at the other tables are given by
//! their stacks only. First and second place are computed exactly as in
//! Malmuth-Harville; the lower places come from the integral form of the
//! model, in which a player with stack `s` finishes ahead of those whose
//! "exit time" `x^(1/s)` is smaller:
//!
//! `P(player i has exactly k players behind) = integral over x in 0..1 of
//!  P(k of the others have x_j^(s_i/s_j) below x)`.
//!
//! Up to 99 other players that distribution is built exactly; from 100 it is
//! approximated by a normal distribution with a skewness correction.

use crate::jmath;
use crate::quad::{integrate, normal_cdf, normal_density};

/// `DoubleStream.sum()`: Java sums streams with Kahan compensation.
pub(crate) fn stream_sum(values: &[f64]) -> f64 {
    let (mut sum, mut compensation) = (0.0f64, 0.0f64);
    for &v in values {
        let y = v - compensation;
        let t = sum + y;
        compensation = (t - sum) - y;
        sum = t;
    }
    sum - compensation
}

/// `jmath::exp(ln * stack / own)`, remembering the last stack: in a field where many players
/// have the same stack (the players at other tables are often given at the average) the value
/// is the same for each of them, so it is worked out once per run of equal stacks. The result
/// is bit for bit the value worked out again: same function, same arguments.
#[derive(Default)]
struct Repeat {
    last: Option<(u64, f64)>,
}

impl Repeat {
    fn exp(&mut self, ln: f64, stack: f64, own: f64) -> f64 {
        match self.last {
            Some((bits, p)) if bits == stack.to_bits() => p,
            _ => {
                let p = jmath::exp(ln * stack / own);
                self.last = Some((stack.to_bits(), p));
                p
            }
        }
    }
}

/// Payout-weighted probability of each finish, given `x`: exact distribution
/// of how many opponents are still behind (`lg.a(double[], double[], int, double)`).
fn exact_integrand(tail: &[f64], stacks: &[f64], player: usize, x: f64) -> f64 {
    let n = stacks.len();
    let mut ahead = vec![0.0; n];
    ahead[n - 1] = 1.0;
    let ln = jmath::ln(x);
    let mut same = Repeat::default();
    for j in (0..n).filter(|&j| j != player) {
        let p = same.exp(ln, stacks[j], stacks[player]);
        for k in (n - 1).saturating_sub(j + 1)..n - 1 {
            let moved = ahead[k + 1] * p;
            ahead[k] += moved;
            ahead[k + 1] -= moved;
        }
    }
    tail.iter().zip(&ahead).map(|(prize, p)| prize * p).fold(0.0, |a, b| a + b)
}

/// The same with the count of opponents behind approximated by a skewed normal.
fn approximate_integrand(tail: &[f64], stacks: &[f64], player: usize, x: f64) -> f64 {
    let n = stacks.len();
    let ln = jmath::ln(x);
    let (mut mean, mut variance, mut skew) = (0.0, 0.0, 0.0);
    let mut same = Repeat::default();
    for j in (0..n).filter(|&j| j != player) {
        let p = same.exp(ln, stacks[j], stacks[player]);
        mean += p;
        variance += p * (1.0 - p);
        skew += p * (1.0 - p) * (1.0 - p * 2.0);
    }
    let deviation = jmath::pow(variance, 0.5);
    skew *= jmath::pow(deviation, -3.0);
    let below = |count: f64| {
        let z = (count + 0.5 - mean) / deviation;
        normal_cdf(z) + skew * (1.0 - z * z) * normal_density(z) / 6.0
    };
    let mut sum = 0.0;
    let mut previous = below((n - 1) as f64);
    for k in 0..tail.len() {
        // Equal consecutive prizes are handled as one block.
        if k >= tail.len() - 1 || tail[k] != tail[k + 1] {
            let current = below(n as f64 - k as f64 - 2.0);
            sum += tail[k] * (previous - current);
            previous = current;
        }
    }
    if sum.is_nan() {
        exact_integrand(tail, stacks, player, x)
    } else {
        sum
    }
}

/// Equity of each player at the table (`lg.a(double[])`). Stacks in chips.
pub fn equities(payouts: &[f64], table: &[f64], others: &[f64]) -> Result<Vec<f64>, String> {
    if payouts.is_empty() {
        return Err("at least one prize is required".into());
    }
    let stacks: Vec<f64> = table.iter().chain(others).copied().collect();
    let approximate = others.len() >= 100;
    // The first two places are added in closed form below.
    let mut tail = payouts.to_vec();
    tail[0] = 0.0;
    if tail.len() > 1 {
        tail[1] = 0.0;
    }
    let total = stream_sum(&stacks);
    let mut out = Vec::with_capacity(table.len());
    for player in 0..table.len() {
        let mut value = 0.0;
        if stream_sum(&tail) > 0.0 {
            let rough = |x: f64| approximate_integrand(&tail, &stacks, player, x);
            let exact = |x: f64| exact_integrand(&tail, &stacks, player, x);
            let integrand: &dyn Fn(f64) -> f64 = if approximate { &rough } else { &exact };
            // Step over the part near zero where the integrand vanishes.
            let mut lower = 0.0;
            let mut attempts = 20;
            while rough((1.0 - lower) * 0.75) == 0.0 && value == 0.0 {
                attempts -= 1;
                if attempts < 0 {
                    break;
                }
                let upper = lower + (1.0 - lower) * 0.75;
                value += integrate(integrand, lower, upper, 1e-10, 1e-10);
                lower = upper;
            }
            value += integrate(integrand, lower, 1.0, 1e-10, 1e-10);
        }
        value += stacks[player] / total * payouts[0];
        if payouts.len() > 1 {
            let mut second = 0.0;
            for j in (0..stacks.len()).filter(|&j| j != player) {
                second += stacks[j] / total * stacks[player] / (total - stacks[j]);
            }
            value += payouts[1] * second;
        }
        if value.is_nan() {
            return Err("MTT ICM equity is not a number; check the stacks".into());
        }
        out.push(value);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equity::icm;

    #[test]
    fn agrees_with_malmuth_harville_on_one_table() {
        let stacks = [5000.0, 3000.0, 2000.0, 1200.0];
        let payouts = [50.0, 30.0, 15.0, 5.0];
        let plain = icm(&stacks, &payouts);
        let mtt = equities(&payouts, &stacks, &[]).unwrap();
        // HRC integrates with a fixed rule, good to about six digits.
        for (a, b) in plain.iter().zip(&mtt) {
            assert!((a - b).abs() < 1e-5, "{plain:?} vs {mtt:?}");
        }
        // Splitting the field into "table" and "others" does not change a player's equity.
        let split = equities(&payouts, &stacks[..2], &stacks[2..]).unwrap();
        assert!((split[0] - plain[0]).abs() < 1e-5 && (split[1] - plain[1]).abs() < 1e-5);
    }

    #[test]
    fn large_fields_use_the_approximation() {
        let payouts: Vec<f64> = (0..30).map(|i| 100.0 / (i as f64 + 2.0)).collect();
        let others: Vec<f64> = (0..150).map(|i| 3000.0 + 40.0 * i as f64).collect();
        let table = [9000.0, 6000.0, 2500.0];
        let approx = equities(&payouts, &table, &others).unwrap();
        assert!(approx[0] > approx[1] && approx[1] > approx[2] && approx[2] > 0.0);
        // Close to the exact integrand for the same field.
        let stacks: Vec<f64> = table.iter().chain(&others).copied().collect();
        let mut tail = payouts.clone();
        tail[0] = 0.0;
        tail[1] = 0.0;
        for x in [0.2, 0.6, 0.95] {
            let (a, e) = (approximate_integrand(&tail, &stacks, 0, x), exact_integrand(&tail, &stacks, 0, x));
            assert!((a - e).abs() < 0.05 * e.abs().max(1e-3), "x={x}: {a} vs {e}");
        }
    }

    /// Reusing the value for equal stacks ([`Repeat`]) gives the bits of working each out.
    #[test]
    fn repeated_stacks_give_the_same_bits() {
        let mut stacks: Vec<f64> = vec![9000.0, 6000.0, 2500.0];
        stacks.extend(std::iter::repeat_n(2844.7, 60));
        stacks.extend([1200.0, 1200.0, 5000.0, 2844.7, 2844.7]);
        let tail: Vec<f64> = (0..stacks.len()).map(|i| if i < 2 { 0.0 } else { 100.0 / (i as f64 + 1.0) }).collect();
        // The integrands as they were, each value worked out again.
        let exact_plain = |player: usize, x: f64| {
            let n = stacks.len();
            let mut ahead = vec![0.0; n];
            ahead[n - 1] = 1.0;
            let ln = jmath::ln(x);
            for j in (0..n).filter(|&j| j != player) {
                let p = jmath::exp(ln * stacks[j] / stacks[player]);
                for k in (n - 1).saturating_sub(j + 1)..n - 1 {
                    let moved = ahead[k + 1] * p;
                    ahead[k] += moved;
                    ahead[k + 1] -= moved;
                }
            }
            tail.iter().zip(&ahead).map(|(prize, p)| prize * p).fold(0.0, |a, b| a + b)
        };
        let moments_plain = |player: usize, x: f64| {
            let ln = jmath::ln(x);
            let (mut mean, mut variance) = (0.0, 0.0);
            for j in (0..stacks.len()).filter(|&j| j != player) {
                let p = jmath::exp(ln * stacks[j] / stacks[player]);
                mean += p;
                variance += p * (1.0 - p);
            }
            (mean, variance)
        };
        for player in [0, 2, 4, 63, 66] {
            for x in [0.05, 0.3, 0.77, 0.999] {
                assert_eq!(exact_integrand(&tail, &stacks, player, x).to_bits(), exact_plain(player, x).to_bits());
                let ln = jmath::ln(x);
                let mut same = Repeat::default();
                let (mut mean, mut variance) = (0.0, 0.0);
                for j in (0..stacks.len()).filter(|&j| j != player) {
                    let p = same.exp(ln, stacks[j], stacks[player]);
                    mean += p;
                    variance += p * (1.0 - p);
                }
                let (m, v) = moments_plain(player, x);
                assert_eq!((mean.to_bits(), variance.to_bits()), (m.to_bits(), v.to_bits()));
            }
        }
    }

    #[test]
    fn compensated_sum() {
        assert_eq!(stream_sum(&[1.0, 2.0, 3.5]), 6.5);
        assert_eq!(stream_sum(&[0.1; 10]), 1.0);
    }
}
