//! Tournament equity: chip EV and Malmuth-Harville ICM.
//!
//! Ported from HRC classes `kW` (ICM), `kC` (payouts for players busting in
//! the hand), `lD` (seating for the next hand), `kD`/`kE` (chip EV and ICM
//! calculators) and `kF` (chip units).
//!
//! Stacks are integers in hundredths of a chip, as HRC stores them. Seats are
//! in action order and end with the blinds: `.., BU, SB, BB`, or `.., BU, BB`
//! when the small blind is dead (`skip_sb`).

/// Converts HRC stack units (hundredths) to chips.
pub fn to_chips(stacks: &[i64]) -> Vec<f64> {
    stacks.iter().map(|&s| 0.01 * s as f64).collect()
}

/// Chip EV model: a player's equity is their stack in chips.
pub fn chip_ev(stacks: &[i64]) -> Vec<f64> {
    to_chips(stacks)
}

/// Malmuth-Harville finish probabilities weighted by prize:
/// `result[place][player] = P(player finishes in place) * payouts[place]`.
///
/// Exact subset recursion, `O(2^n * n)` time and `O(2^n)` memory.
pub fn icm_by_place(stacks: &[f64], payouts: &[f64]) -> Vec<Vec<f64>> {
    let n = stacks.len();
    let places = n.min(payouts.len());
    let mut by_place = vec![vec![0.0f64; n]; places];
    // top[mask] = probability that exactly the players in `mask` take the
    // first |mask| places, in any order.
    let mut top = vec![0.0f64; 1usize << n];
    top[0] = 1.0;
    for place in 1..=places {
        for mask in 1..top.len() {
            if mask.count_ones() as usize != place {
                continue;
            }
            let rest: f64 = (0..n).filter(|i| mask & (1 << i) == 0).map(|i| stacks[i]).sum();
            for i in 0..n {
                if mask & (1 << i) != 0 {
                    // Player i takes `place` after the others in mask took the places above.
                    let p = stacks[i] / (stacks[i] + rest) * top[mask ^ (1 << i)];
                    by_place[place - 1][i] += p;
                    top[mask] += p;
                }
            }
        }
    }
    for (place, row) in by_place.iter_mut().enumerate() {
        for v in row.iter_mut() {
            *v *= payouts[place];
        }
    }
    by_place
}

/// ICM equity of each player, in prize units.
pub fn icm(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    let by_place = icm_by_place(stacks, payouts);
    (0..stacks.len()).map(|i| by_place.iter().map(|row| row[i]).sum()).collect()
}

/// Prizes won by players who bust in this hand.
///
/// Busted players take the places directly below the survivors. Among them,
/// the larger stack at the start of the hand finishes higher, and equal
/// starting stacks split the prizes of the places they cover.
pub fn bustout_payouts(payouts: &[f64], start_stacks: &[i64], end_stacks: &[i64]) -> Vec<f64> {
    let n = end_stacks.len();
    let mut out = vec![0.0f64; n];
    let busted: Vec<usize> = (0..n).filter(|&i| end_stacks[i] <= 0).collect();
    let alive = n - busted.len();
    let prize = |place: usize| payouts.get(place).copied().unwrap_or(0.0);
    for &i in &busted {
        let bigger = busted.iter().filter(|&&j| start_stacks[j] > start_stacks[i]).count();
        let equal = busted.iter().filter(|&&j| start_stacks[j] == start_stacks[i]).count();
        let first = alive + bigger;
        out[i] = (first..first + equal).map(prize).sum::<f64>() / equal as f64;
    }
    out
}

/// Seating for the hand after this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextHand {
    /// Surviving stacks in next-hand seat order.
    pub stacks: Vec<i64>,
    /// Whether the next hand has a dead small blind.
    pub skip_sb: bool,
    /// For each current seat, its seat next hand, or `None` if busted.
    pub seat_map: Vec<Option<usize>>,
}

/// Removes busted players and advances the blinds.
///
/// With `moving_button` the button always moves to a live player and nobody
/// skips a blind; otherwise (dead button) a dead small blind is posted when
/// the big blind busts with more than two players left.
pub fn next_hand(end_stacks: &[i64], moving_button: bool, skip_sb: bool) -> NextHand {
    let n = end_stacks.len();
    if n < 2 {
        return NextHand { stacks: end_stacks.to_vec(), skip_sb, seat_map: (0..n).map(Some).collect() };
    }
    let mut order: Vec<usize> = (0..n).filter(|&i| end_stacks[i] > 0).collect();
    let mut next_skip_sb = false;
    let mut rotations = 1;
    if moving_button && n > 2 {
        // Each busted blind advances the button one more seat.
        rotations += (0..n).filter(|&i| end_stacks[i] <= 0 && n - i <= 2).count();
        if order.len() == 2 {
            rotations += 1;
        }
    } else {
        let bb_busted = end_stacks[n - 1] <= 0;
        next_skip_sb = bb_busted && order.len() > 2;
    }
    if !order.is_empty() {
        let k = rotations % order.len();
        order.rotate_left(k);
    }
    let mut seat_map = vec![None; n];
    for (new, &old) in order.iter().enumerate() {
        seat_map[old] = Some(new);
    }
    NextHand { stacks: order.iter().map(|&i| end_stacks[i]).collect(), skip_sb: next_skip_sb, seat_map }
}

/// ICM equity when the hand starts (no chips moved yet).
pub fn icm_start(stacks: &[i64], payouts: &[f64]) -> Vec<f64> {
    icm(&to_chips(stacks), payouts)
}

/// ICM equity at the end of a hand: prizes for players who busted plus the
/// ICM value of the survivors' stacks.
pub fn icm_end(
    payouts: &[f64],
    start_stacks: &[i64],
    end_stacks: &[i64],
    moving_button: bool,
    skip_sb: bool,
) -> Vec<f64> {
    let mut out = bustout_payouts(payouts, start_stacks, end_stacks);
    let next = next_hand(end_stacks, moving_button, skip_sb);
    let survivors = icm(&to_chips(&next.stacks), payouts);
    for (i, seat) in next.seat_map.iter().enumerate() {
        if let Some(s) = seat {
            out[i] += survivors[*s];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn icm_three_players() {
        let e = icm(&[5000.0, 3000.0, 2000.0], &[50.0, 30.0, 20.0]);
        // P(2nd) for the chip leader = 0.3 * 5/7 + 0.2 * 5/8.
        let second = 0.3 * 5.0 / 7.0 + 0.2 * 5.0 / 8.0;
        let expect = 0.5 * 50.0 + second * 30.0 + (0.5 - second) * 20.0;
        assert!(close(e[0], expect), "{e:?}");
        assert!(close(e.iter().sum::<f64>(), 100.0));
    }

    #[test]
    fn icm_edge_cases() {
        // Equal stacks share equally; winner-take-all is proportional to chips.
        let e = icm(&[1000.0; 4], &[50.0, 30.0, 20.0]);
        assert!(e.iter().all(|&x| close(x, 25.0)));
        let e = icm(&[6000.0, 4000.0], &[1.0]);
        assert!(close(e[0], 0.6) && close(e[1], 0.4));
        // More prizes than players: only the top places count.
        let e = icm(&[1.0, 1.0], &[10.0, 6.0, 4.0]);
        assert!(close(e[0], 8.0));
    }

    #[test]
    fn bustouts_take_places_below_survivors() {
        let payouts = [50.0, 30.0, 20.0];
        // One player busts with three left: third place.
        assert_eq!(bustout_payouts(&payouts, &[100, 200, 300], &[0, 250, 350]), [20.0, 0.0, 0.0]);
        // Two bust at once: the bigger starting stack gets second.
        assert_eq!(bustout_payouts(&payouts, &[100, 200, 900], &[0, 0, 1200]), [20.0, 30.0, 0.0]);
        // Equal starting stacks split second and third.
        assert_eq!(bustout_payouts(&payouts, &[200, 200, 900], &[0, 0, 1300]), [25.0, 25.0, 0.0]);
        // Out of the money.
        assert_eq!(bustout_payouts(&payouts, &[1, 5, 5, 5, 5], &[0, 4, 5, 5, 7])[0], 0.0);
    }

    #[test]
    fn next_hand_rotation() {
        // Seats: UTG, BU, SB, BB. Nobody busts: UTG becomes BB.
        let h = next_hand(&[10, 20, 30, 40], false, false);
        assert_eq!(h.stacks, [20, 30, 40, 10]);
        assert_eq!(h.seat_map, [Some(3), Some(0), Some(1), Some(2)]);
        assert!(!h.skip_sb);
        // Dead button: the big blind busts, so next hand has a dead small blind.
        let h = next_hand(&[10, 20, 30, 0], false, false);
        assert_eq!(h.stacks, [20, 30, 10]);
        assert!(h.skip_sb);
        // Moving button: the button skips ahead instead.
        let h = next_hand(&[10, 20, 30, 0], true, false);
        assert_eq!(h.stacks, [30, 10, 20]);
        assert!(!h.skip_sb);
    }

    #[test]
    fn icm_end_conserves_prize_pool() {
        let payouts = [50.0, 30.0, 20.0];
        let e = icm_end(&payouts, &[1000, 2000, 3000, 4000], &[0, 3000, 3000, 4000], false, false);
        assert_eq!(e[0], 0.0);
        assert!(close(e.iter().sum::<f64>(), 100.0));
        // Equal survivors have equal equity regardless of seat.
        assert!(close(e[1], e[2]));
    }
}
