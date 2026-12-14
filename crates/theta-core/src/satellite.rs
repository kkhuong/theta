//! Satellites (not in HRC): tournaments whose prizes are equal seats into a bigger event.
//!
//! **Regular satellite.** The top `seats` finishers each win a seat worth `seat_value`, and
//! some satellites pay cash to the next places (the "bubble" prize, or the leftover of the
//! prize pool). That is plain ICM with flat payouts, which is how GTO Wizard's satellite mode
//! and HRC model it, so it needs nothing new: [`payouts`] builds the prize list for
//! [`crate::nash::EquityModel::Icm`] (one table) or `MttIcm` (the whole field), and the
//! preflop, Monte Carlo and postflop solvers all use it through [`crate::nash::Valuation`].
//!
//! **Milestone ("American") satellite.** A player whose stack reaches `target` chips wins a
//! seat at once and leaves with it; their chips leave play. The seats still unclaimed go to
//! the last players standing as usual. [`milestone_values`] values the stacks at the end of a
//! hand that way: everyone at or above the target is paid a seat, the rest share what is left
//! under the model the caller gives (ICM over the remaining seats and prizes).
//!
//! Assumptions (stated so they can be checked against a room's rules):
//! - chips above the target are worth nothing (the player leaves with exactly one seat);
//! - each graduate takes a seat and leaves, so the seats left for everyone else drop by one;
//! - rooms set the target so that `target * seats >= chips in play` (e.g. 273 entries x 20k =
//!   5.46M chips, 25.5 seats, target 220k). Every graduate removes at least `target` chips and one
//!   seat, so the chips left never exceed `seats_left * target` and at most `seats_left` players
//!   can hold the target at once. Only a target set below chips / seats could let more players
//!   reach it than seats remain; then, as a safety net, the bigger stacks take the seats and equal
//!   stacks share them;
//! - extra cash prizes (bubble) are paid in place order right after the seats, as in
//!   [`payouts`].

/// Prize list of a satellite: `seats` places worth `seat_value`, then `extra` (cash for the
/// places right after the seats, best first).
pub fn payouts(seats: usize, seat_value: f64, extra: &[f64]) -> Vec<f64> {
    let mut out = vec![seat_value; seats];
    out.extend_from_slice(extra);
    out
}

/// Each player's value at the end of a hand of a milestone satellite.
///
/// `stacks` are in chips (a busted player has 0); `seats_left` seats are still unclaimed
/// before this hand's graduations; `rest` values the players below the target, given their
/// stacks and the prizes left (normally [`crate::equity::icm`] or an MTT ICM over the field).
pub fn milestone_values(
    stacks: &[f64],
    target: f64,
    seats_left: usize,
    seat_value: f64,
    extra: &[f64],
    rest: &dyn Fn(&[f64], &[f64]) -> Vec<f64>,
) -> Vec<f64> {
    let n = stacks.len();
    let mut out = vec![0.0; n];
    // Players at the target, biggest first.
    let mut reached: Vec<usize> = (0..n).filter(|&i| stacks[i] >= target && stacks[i] > 0.0).collect();
    reached.sort_by(|&a, &b| stacks[b].partial_cmp(&stacks[a]).unwrap());
    let mut seats = seats_left;
    let mut k = 0;
    while k < reached.len() && seats > 0 {
        // A group of equal stacks shares the seats that reach it.
        let mut end = k + 1;
        while end < reached.len() && stacks[reached[end]] == stacks[reached[k]] {
            end += 1;
        }
        let group = end - k;
        let won = group.min(seats);
        for &i in &reached[k..end] {
            out[i] = seat_value * won as f64 / group as f64;
        }
        seats -= won;
        k = end;
    }
    let graduated: Vec<bool> = (0..n).map(|i| reached[..k].contains(&i)).collect();
    // Players at the target who found no seat (all claimed this hand) keep playing with their chips.
    let others: Vec<usize> = (0..n).filter(|&i| !graduated[i] && stacks[i] > 0.0).collect();
    if !others.is_empty() {
        let left = payouts(seats, seat_value, extra);
        let s: Vec<f64> = others.iter().map(|&i| stacks[i]).collect();
        for (v, &i) in rest(&s, &left).into_iter().zip(&others) {
            out[i] += v;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equity::icm;

    #[test]
    fn regular_satellite_is_flat_icm() {
        let p = payouts(3, 100.0, &[40.0]);
        assert_eq!(p, vec![100.0, 100.0, 100.0, 40.0]);
        let v = icm(&[50_000.0, 20_000.0, 15_000.0, 10_000.0, 5_000.0], &p);
        let total: f64 = v.iter().sum();
        assert!((total - 340.0).abs() < 1e-9);
        // The big stack is nearly locked: worth almost a full seat, far less than its chip share.
        assert!(v[0] > 95.0 && v[0] < 100.0, "{v:?}");
        assert!(v[0] < 340.0 * 0.5);
    }

    #[test]
    fn a_satellite_bubble_punishes_risk_more_than_a_regular_payout() {
        // Two equal stacks flip for a third's... compare the value of doubling for the middle stack.
        let flat = payouts(2, 100.0, &[]);
        let steep = vec![120.0, 80.0];
        let before = [40.0, 30.0, 30.0];
        let after_win = [40.0, 60.0, 0.0];
        let gain = |p: &[f64]| icm(&after_win, p)[1] - icm(&before, p)[1];
        let loss = |p: &[f64]| icm(&before, p)[1];
        // Risk premium: equity needed to call it off = loss / (loss + gain).
        let need = |p: &[f64]| loss(p) / (loss(p) + gain(p));
        assert!(need(&flat) > need(&steep), "{} vs {}", need(&flat), need(&steep));
        assert!(need(&flat) > 0.5);
    }

    #[test]
    fn milestone_pays_a_seat_and_values_the_rest() {
        let rest = |s: &[f64], p: &[f64]| icm(s, p);
        // Target 220k, 2 seats left, a $6,175 bubble prize.
        let v = milestone_values(&[230_000.0, 100_000.0, 60_000.0, 40_000.0], 220_000.0, 2, 10_400.0, &[6_175.0], &rest);
        assert_eq!(v[0], 10_400.0);
        let total: f64 = v.iter().sum();
        assert!((total - (2.0 * 10_400.0 + 6_175.0)).abs() < 1e-6, "{v:?}");
        // The others play for one seat and the bubble prize under ICM.
        let r = icm(&[100_000.0, 60_000.0, 40_000.0], &[10_400.0, 6_175.0]);
        for k in 0..3 {
            assert!((v[k + 1] - r[k]).abs() < 1e-9);
        }
    }

    #[test]
    fn more_graduates_than_seats() {
        let rest = |s: &[f64], p: &[f64]| icm(s, p);
        let v = milestone_values(&[300.0, 250.0, 250.0, 10.0], 200.0, 2, 100.0, &[], &rest);
        assert_eq!(v[0], 100.0);
        // The two 250s share the last seat; nothing is left for the short stack.
        assert!((v[1] - 50.0).abs() < 1e-9 && (v[2] - 50.0).abs() < 1e-9, "{v:?}");
        assert_eq!(v[3], 0.0);
    }

    #[test]
    fn busted_players_get_nothing() {
        let rest = |s: &[f64], p: &[f64]| icm(s, p);
        let v = milestone_values(&[0.0, 150.0, 50.0], 1_000.0, 1, 100.0, &[], &rest);
        assert_eq!(v[0], 0.0);
        assert!((v[1] + v[2] - 100.0).abs() < 1e-9);
    }
}
