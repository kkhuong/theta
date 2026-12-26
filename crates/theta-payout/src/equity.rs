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
/// Exact subset recursion, `O(2^n * n)` time and `O(2^n)` memory. The subsets are visited once
/// each in increasing order (a subset comes after every subset of it) and the stacks left
/// outside a subset are summed by a recursion over subsets; every sum is the one of
/// [`icm_by_place_classic`], term by term in the same order, so the results are identical to
/// the last bit. For [`TABLES_MOST`] players at the most.
pub fn icm_by_place(stacks: &[f64], payouts: &[f64]) -> Vec<Vec<f64>> {
    let n = stacks.len();
    tables_fit(n);
    let places = n.min(payouts.len());
    let mut by_place = vec![vec![0.0f64; n]; places];
    let full = (1usize << n) - 1;
    // rest[outside] = the stacks of the players in `outside`, summed in seat order: the sum of
    // `outside` without its last player, plus that player (a left-to-right fold).
    let mut rest = vec![0.0f64; 1usize << n];
    rest[0] = std::iter::empty::<f64>().sum();
    for outside in 1..rest.len() {
        let last = usize::BITS - 1 - outside.leading_zeros();
        rest[outside] = rest[outside ^ (1 << last)] + stacks[last as usize];
    }
    // top[mask] = probability that exactly the players in `mask` take the
    // first |mask| places, in any order.
    let mut top = vec![0.0f64; 1usize << n];
    top[0] = 1.0;
    for mask in 1..top.len() {
        let place = mask.count_ones() as usize;
        if place > places {
            continue;
        }
        let rest = rest[full ^ mask];
        let mut sum = 0.0f64;
        let mut bits = mask;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            // Player i takes `place` after the others in mask took the places above.
            let p = stacks[i] / (stacks[i] + rest) * top[mask ^ (1 << i)];
            by_place[place - 1][i] += p;
            sum += p;
        }
        top[mask] = sum;
    }
    for (place, row) in by_place.iter_mut().enumerate() {
        for v in row.iter_mut() {
            *v *= payouts[place];
        }
    }
    by_place
}

/// `THETA_ICM=classic`: [`icm`] with [`icm_by_place_classic`] (the same numbers, slower; for comparisons).
pub fn classic_icm() -> bool {
    static CLASSIC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CLASSIC.get_or_init(|| std::env::var("THETA_ICM").is_ok_and(|v| v == "classic"))
}

/// [`icm_by_place`] as first ported: each place in its own pass over the subsets, the stacks
/// outside summed for each subset. Kept as the reference the faster one is tested against.
pub fn icm_by_place_classic(stacks: &[f64], payouts: &[f64]) -> Vec<Vec<f64>> {
    let n = stacks.len();
    tables_fit(n);
    let places = n.min(payouts.len());
    let mut by_place = vec![vec![0.0f64; n]; places];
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

/// Up to this many players [`icm`] takes the subset recursion's tables ([`icm_by_place`]): 2^16 of them are 1 MB. Above it
/// the same values come from DE-ICM ([`crate::mtt_de::whole_field`]): the tables double with every player (30 at other tables took 51 GB, and
/// from 64 players on their size does not fit a number). Tested against the tables from 12 to 20 players.
pub const TABLES_UP_TO: usize = 16;

/// The most players [`icm_by_place`] makes its tables for: 2^20 of them, 16 MB.
pub const TABLES_MOST: usize = 20;

/// Stops before any memory is taken.
fn tables_fit(players: usize) {
    assert!(players <= TABLES_MOST, "ICM by every order of finish is made for up to {TABLES_MOST} players, not {players}: use the equity model mtt_icm for a field");
}

/// How [`icm`] values this many players, where it is not the exact tables: what an answer says.
pub fn icm_method(players: usize) -> Option<&'static str> {
    (players > TABLES_UP_TO).then_some("de_icm")
}

/// ICM equity of each player, in prize units (over [`TABLES_UP_TO`] players by DE-ICM). Stacks or prizes that are not numbers give NaN.
pub fn icm(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    if stacks.len() > TABLES_UP_TO {
        // One end of a solve after another, inside the solve's own threads: threads of its own cost ten times the values.
        return theta_runtime::resources::as_worker(|| crate::mtt_de::whole_field(stacks, payouts));
    }
    let by_place = if classic_icm() { icm_by_place_classic(stacks, payouts) } else { icm_by_place(stacks, payouts) };
    (0..stacks.len()).map(|i| by_place.iter().map(|row| row[i]).sum()).collect()
}

/// [`icm`] where some stacks may be zero (players who busted in the hand): they finish below every live player
/// and share those places' prizes equally; the live players are valued by [`icm`] over the places above.
/// `payouts[k]` is the prize for place `k` (0 = first); missing places pay 0. (theta-postflop's terminal
/// utility, `Game::set_icm`; its own subset recursion `icm_equity` gave the same numbers up to rounding in the
/// last bits.)
pub fn icm_with_busted(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    let n = stacks.len();
    let prize = |k: usize| payouts.get(k).copied().unwrap_or(0.0);
    let live: Vec<usize> = (0..n).filter(|&i| stacks[i] > 0.0).collect();
    let m = live.len();
    let mut eq = vec![0.0; n];
    if m < n {
        let share = (m..n).map(prize).sum::<f64>() / (n - m) as f64;
        for i in 0..n {
            if stacks[i] <= 0.0 {
                eq[i] = share;
            }
        }
    }
    if m == 0 {
        return eq;
    }
    let s: Vec<f64> = live.iter().map(|&i| stacks[i]).collect();
    for (k, e) in icm(&s, payouts).into_iter().enumerate() {
        eq[live[k]] = e;
    }
    eq
}

/// [`icm`] of many sets of stacks at once (each its own number of players), the same numbers to
/// the last bit: sets with the same number of players are worked on side by side, one per lane
/// of [`LANES`], so that every step of the recursion is one vector operation across the lanes
/// (the operations of each lane are those of [`icm_by_place`], in the same order).
pub fn icm_many(states: &[Vec<f64>], payouts: &[f64]) -> Vec<Vec<f64>> {
    let mut out: Vec<Vec<f64>> = vec![Vec::new(); states.len()];
    let mut by_size: Vec<Vec<usize>> = Vec::new();
    for (k, s) in states.iter().enumerate() {
        let n = s.len();
        // Few players: the subsets are few, the lanes would not pay.
        if n < 5 || n > 12 || classic_icm() {
            out[k] = icm(s, payouts);
            continue;
        }
        if by_size.len() <= n {
            by_size.resize(n + 1, Vec::new());
        }
        by_size[n].push(k);
    }
    // Knob `icm.lanes` (crate::tuning): 4, 8 or 16 lanes, the same bits.
    match crate::tuning::number("icm.lanes", None, LANES) {
        4 => icm_lanes::<4>(states, payouts, &by_size, &mut out),
        16 => icm_lanes::<16>(states, payouts, &by_size, &mut out),
        _ => icm_lanes::<LANES>(states, payouts, &by_size, &mut out),
    }
    out
}

fn icm_lanes<const L: usize>(states: &[Vec<f64>], payouts: &[f64], by_size: &[Vec<usize>], out: &mut [Vec<f64>]) {
    for (n, members) in by_size.iter().enumerate() {
        if members.is_empty() {
            continue;
        }
        let mut work = IcmLanes::<L>::new(n, payouts);
        for chunk in members.chunks(L) {
            let lanes: Vec<&[f64]> = chunk.iter().map(|&k| &states[k][..]).collect();
            for (&k, equities) in chunk.iter().zip(work.compute(&lanes)) {
                out[k] = equities;
            }
        }
    }
}

/// States worked on side by side by [`icm_many`] by default (knob `icm.lanes`: 4, 8 or 16).
pub const LANES: usize = 8;

/// The arrays of [`icm_many`] for one number of players, reused from one group of lanes to the next.
struct IcmLanes<const L: usize> {
    n: usize,
    places: usize,
    payouts: Vec<f64>,
    rest: Vec<[f64; L]>,
    top: Vec<[f64; L]>,
    /// `[place * n + player]`.
    by_place: Vec<[f64; L]>,
}

impl<const L: usize> IcmLanes<L> {
    fn new(n: usize, payouts: &[f64]) -> Self {
        let places = n.min(payouts.len());
        IcmLanes {
            n,
            places,
            payouts: payouts.to_vec(),
            rest: vec![[0.0; L]; 1 << n],
            top: vec![[0.0; L]; 1 << n],
            by_place: vec![[0.0; L]; places * n],
        }
    }

    /// The equities of each of `lanes` (at most [`L`] sets of `n` stacks).
    fn compute(&mut self, lanes: &[&[f64]]) -> Vec<Vec<f64>> {
        let (n, places) = (self.n, self.places);
        // stacks[i][l]; lanes beyond the group repeat its first state.
        let mut stacks = vec![[0.0f64; L]; n];
        for (i, row) in stacks.iter_mut().enumerate() {
            for (l, v) in row.iter_mut().enumerate() {
                *v = lanes.get(l).unwrap_or(&lanes[0])[i];
            }
        }
        let full = (1usize << n) - 1;
        let zero: f64 = std::iter::empty::<f64>().sum();
        self.rest[0] = [zero; L];
        for outside in 1..=full {
            let last = (usize::BITS - 1 - outside.leading_zeros()) as usize;
            let (before, add) = (self.rest[outside ^ (1 << last)], stacks[last]);
            let r = &mut self.rest[outside];
            for l in 0..L {
                r[l] = before[l] + add[l];
            }
        }
        for v in self.by_place.iter_mut() {
            *v = [0.0; L];
        }
        self.top[0] = [1.0; L];
        for mask in 1..=full {
            let place = mask.count_ones() as usize;
            if place > places {
                continue;
            }
            let rest = self.rest[full ^ mask];
            let mut sum = [0.0f64; L];
            let mut bits = mask;
            while bits != 0 {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let (s, above) = (stacks[i], self.top[mask ^ (1 << i)]);
                let row = &mut self.by_place[(place - 1) * n + i];
                for l in 0..L {
                    let p = s[l] / (s[l] + rest[l]) * above[l];
                    row[l] += p;
                    sum[l] += p;
                }
            }
            self.top[mask] = sum;
        }
        // As `icm`: each place's probability times its prize, summed over the places in order.
        (0..lanes.len())
            .map(|l| {
                (0..n)
                    .map(|i| (0..places).map(|place| self.by_place[place * n + i][l] * self.payouts[place]).sum())
                    .collect()
            })
            .collect()
    }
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

/// [`next_hand`] for a hand that is played (FGS, continuation values), where who posts what counts: nobody posts
/// the big blind twice in a row. [`next_hand`], as HRC, breaks that in one case: with a moving button, when a hand
/// leaves only the two blinds, the big blind is the big blind again. Here the seats swap, as the rules of play
/// have it when a table becomes heads-up (docs/reference/hrc-differences.md).
pub fn next_hand_played(end_stacks: &[i64], moving_button: bool, skip_sb: bool) -> NextHand {
    let mut next = next_hand(end_stacks, moving_button, skip_sb);
    if next.stacks.len() == 2 && next.seat_map.last() == Some(&Some(1)) {
        next.stacks.swap(0, 1);
        for seat in next.seat_map.iter_mut().flatten() {
            *seat = 1 - *seat;
        }
    }
    next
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

    /// The single-pass recursion gives the classic one's numbers to the last bit.
    #[test]
    fn icm_matches_classic_bit_for_bit() {
        let mut seed = 0x9e3779b97f4a7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for n in 1..=10 {
            for round in 0..40 {
                let stacks: Vec<f64> = (0..n)
                    .map(|_| if round % 7 == 0 { 1000.0 } else { 0.01 * (1 + next() % 5_000_000) as f64 })
                    .collect();
                let places = 1 + (next() as usize % (n + 2));
                let payouts: Vec<f64> = (0..places).map(|p| 100.0 / (1.0 + p as f64) + (next() % 100) as f64 * 0.37).collect();
                let fast = icm_by_place(&stacks, &payouts);
                let classic = icm_by_place_classic(&stacks, &payouts);
                for (a, b) in fast.iter().flatten().zip(classic.iter().flatten()) {
                    assert_eq!(a.to_bits(), b.to_bits(), "n {n} stacks {stacks:?} payouts {payouts:?}");
                }
            }
        }
    }

    /// Many sets at once give each set's own numbers to the last bit.
    #[test]
    fn icm_many_matches_one_at_a_time() {
        let mut seed = 0x2545f4914f6cdd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for places in [1, 3, 6, 9, 12] {
            let payouts: Vec<f64> = (0..places).map(|p| 100.0 / (1.0 + p as f64)).collect();
            let states: Vec<Vec<f64>> =
                (0..77).map(|k| (0..2 + k % 9).map(|_| 0.01 * (1 + next() % 3_000_000) as f64).collect()).collect();
            // Every lane count of the tuning knob icm.lanes.
            for lanes in [8, 4, 16] {
                let many = crate::tuning::with_override("icm.lanes", serde_json::json!(lanes), || icm_many(&states, &payouts));
                for (s, m) in states.iter().zip(&many) {
                    let one = icm(s, &payouts);
                    assert_eq!(one.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), m.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "{s:?} {lanes} lanes");
                }
            }
        }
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

    /// Every way players can bust at tables of 2 to 7, with both button rules: the survivors keep their order around
    /// the table, nobody posts the big blind twice in a row, and with a dead button the big blind goes to the next
    /// player still in while the small blind is dead exactly when the big blind busted (and three or more are left).
    #[test]
    fn nobody_posts_the_big_blind_twice() {
        for n in 2..=7usize {
            for busted in 0..(1u32 << n) - 1 {
                let stacks: Vec<i64> = (0..n).map(|i| if busted & (1 << i) != 0 { 0 } else { 100 + i as i64 }).collect();
                let left: Vec<usize> = (0..n).filter(|&i| stacks[i] > 0).collect();
                for moving in [false, true] {
                    let next = next_hand_played(&stacks, moving, false);
                    let m = left.len();
                    let at = format!("{n} players, {stacks:?}, moving {moving}: {next:?}");
                    assert_eq!(next.stacks.len(), m, "{at}");
                    for (i, seat) in next.seat_map.iter().enumerate() {
                        assert_eq!(seat.is_some(), stacks[i] > 0, "{at}");
                        if let Some(s) = seat {
                            assert_eq!(next.stacks[*s], stacks[i], "{at}");
                        }
                    }
                    if m < 2 {
                        continue;
                    }
                    let who = |seat: usize| next.seat_map.iter().position(|&s| s == Some(seat)).unwrap();
                    assert_ne!(who(m - 1), n - 1, "the big blind twice: {at}");
                    let first = left.iter().position(|&i| i == who(0)).unwrap();
                    assert!((0..m).all(|k| who(k) == left[(first + k) % m]), "out of order: {at}");
                    let bb_busted = stacks[n - 1] == 0;
                    assert_eq!(next.skip_sb, !moving && bb_busted && m > 2, "{at}");
                    if !moving {
                        assert_eq!(who(m - 1), left[0], "the big blind moves one player on: {at}");
                    }
                    // The only difference from HRC's rule.
                    let hrc = next_hand(&stacks, moving, false);
                    let only_blinds_left = moving && n > 2 && left == [n - 2, n - 1];
                    assert_eq!(hrc != next, only_blinds_left, "{at} against {hrc:?}");
                }
            }
        }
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
