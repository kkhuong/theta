//! Payout properties, and Future Game Simulation held against real solves of the next hand.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::prizes;
use super::spec::{Dice, Spec, BB};
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::fgs::Calculator;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver, Valuation};
use theta_preflop::equity;

macro_rules! check {
    ($cond:expr, $($arg:tt)*) => {{ let holds: bool = $cond; if !holds { return Err(err!($($arg)*)); } }};
}

/// The next hand's seats by the blind rules (seats in action order, the big blind last), and whether its small blind is
/// dead. Dead button: the big blind moves to the next player and whoever just had it owes the small blind, a busted
/// player's stays unposted. Moving button: the button goes to the next player, the blinds to the two after.
pub fn next_seats(end: &[i64], moving: bool) -> (Vec<usize>, bool) {
    let n = end.len();
    let alive = |s: usize| end[s % n] > 0;
    let after = |s: usize| (s + 1..=s + n).find(|&t| alive(t)).unwrap() % n;
    let left = (0..n).filter(|&s| alive(s)).count();
    if left < 2 {
        return ((0..n).filter(|&s| alive(s)).collect(), false);
    }
    let (big, dead) = if moving {
        let button = after(if n == 2 { 0 } else { n - 3 });
        // With two left the button has the small blind.
        (if left == 2 { after(button) } else { after(after(button)) }, false)
    } else {
        (after(n - 1), !alive(n - 1) && left > 2)
    };
    let mut seats = vec![big];
    while seats[0] != big || seats.len() == 1 {
        let first = seats[0];
        let before = (1..=n).map(|k| (first + n - k) % n).find(|&s| alive(s)).unwrap();
        if before == big {
            break;
        }
        seats.insert(0, before);
    }
    (seats, dead)
}

pub fn payouts(seed: u64) -> Result<(), Error> {
    let s = Spec::random(seed, 9);
    let mut d = Dice(seed ^ 0x51);
    let n = s.n();
    // The next hand's seats, everyone's own.
    let mut end = s.setup.stacks.clone();
    for x in &mut end {
        if d.chance(0.35) {
            *x = 0;
        }
    }
    end[d.below(n)] = 5 * BB;
    for moving in [false, true] {
        let (seats, dead) = next_seats(&end, moving);
        let next = equity::next_hand(&end, moving, false);
        check!(next.stacks == seats.iter().map(|&p| end[p]).collect::<Vec<_>>(), "next hand after {end:?}, moving {moving}: {:?}, by the rules {seats:?}", next.stacks);
        check!(next.skip_sb == dead, "next hand after {end:?}: dead small blind {}", next.skip_sb);
        check!(seats.iter().enumerate().all(|(k, &p)| next.seat_map[p] == Some(k)), "next hand after {end:?}: seats {:?}", next.seat_map);
    }
    // ICM: the definition; seats renamed; chips scaled; more chips are never worth less.
    let (EquityModel::Icm { payouts, .. } | EquityModel::MttIcm { payouts, .. } | EquityModel::Fgs { payouts, .. }) = &s.model else { return Ok(()) };
    let chips = equity::to_chips(&s.setup.stacks);
    let top = payouts.iter().fold(0.0f64, |a, &b| a.max(b)).max(1e-9);
    let base = equity::icm(&chips, payouts);
    let close = |a: &[f64], b: &[f64], bar: f64| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= bar * top);
    check!(close(&base, &prizes::icm(&chips, payouts), 1e-9), "icm {chips:?} {payouts:?}: {base:?}");
    let turned: Vec<f64> = (0..n).map(|i| chips[(i + 1) % n]).collect();
    let back: Vec<f64> = { let e = equity::icm(&turned, payouts); (0..n).map(|i| e[(i + n - 1) % n]).collect() };
    check!(close(&base, &back, 1e-9), "icm depends on the seats: {chips:?} {payouts:?}");
    let scaled: Vec<f64> = chips.iter().map(|c| c * 1000.0).collect();
    check!(close(&base, &equity::icm(&scaled, payouts), 1e-9), "icm depends on the chip unit");
    if payouts.windows(2).all(|w| w[0] >= w[1]) {
        let (p, q) = (d.below(n), d.below(n));
        let mut more = chips.clone();
        more[p] *= 1.0 + d.unit();
        check!(equity::icm(&more, payouts)[p] >= base[p] - 1e-9 * top, "icm: more chips are worth less");
        if p != q {
            let mut won = chips.clone();
            let part = won[q] * d.unit() * 0.99;
            won[q] -= part;
            won[p] += part;
            check!(equity::icm(&won, payouts)[p] >= base[p] - 1e-9 * top, "icm: chips won are worth less");
        }
        // A bust pays no more than the smallest stack left is worth.
        check!(base.iter().all(|x| *x >= payouts.get(n - 1).copied().unwrap_or(0.0) - 1e-9 * top && *x <= top * (1.0 + 1e-9)), "icm outside the prizes: {base:?}");
    }
    Ok(())
}

/// One simulated hand of FGS against the enumerated engine's solve of the same hand: its thresholds are cruder, so
/// the bar is a share of the prizes, but a wrong seat, blind or ante moves far more.
pub fn next_hand_value(seed: u64) -> Result<f64, Error> {
    let mut d = Dice(seed.wrapping_mul(77) ^ 0xf65);
    let n = 2 + d.below(3);
    let mut setup = HandSetup::new(vec![0; n], BB, BB / 2, d.pick(&[0, BB / 8, BB]));
    setup.ante_type = if setup.ante == BB { d.pick(&[AnteType::BigBlindBlindFirst, AnteType::BigBlindAnteFirst]) } else { AnteType::Regular };
    setup.stacks = (0..n).map(|_| d.pick(&[BB / 2, BB, 3 * BB, 6 * BB, 9 * BB, 14 * BB]) + d.below(BB as usize) as i64).collect();
    let skip = n > 2 && d.chance(0.3);
    let prizes = d.pick(&[vec![100.0], vec![60.0, 40.0], vec![50.0, 30.0, 20.0], vec![50.0, 50.0]]);
    let calculator = Calculator::new(&setup, prizes.clone(), 1, 9, None)?;
    let got = calculator.value(&setup.stacks, skip, 1, None)?;
    let mut hand = setup.clone();
    hand.skip_sb = skip;
    let model = EquityModel::Icm { payouts: prizes.clone(), bounty: None };
    let Ok(mut solver) = Solver::new(hand, model, 3, AlgorithmKind::FictitiousPlay) else { return Ok(0.0) };
    solver.iterate(150)?;
    let mut worst = 0.0f64;
    for (p, value) in got.iter().enumerate() {
        worst = worst.max((value - solver.ev(p)?).abs());
    }
    let bar = 1.5;
    check!(worst < bar, "fgs {got:?}, solved {:?}, stacks {:?} skip {skip} ante {} {:?} prizes {prizes:?}", (0..n).map(|p| solver.ev(p).unwrap()).collect::<Vec<_>>(), setup.stacks, setup.ante, setup.ante_type);
    // And through the end of a hand: the winner of the blinds, everyone moved on by one seat.
    let v = Valuation::new(EquityModel::Fgs { payouts: prizes.clone(), bounty: None, depth: 1, depth_3way: 9, next_level: None }, &setup)?;
    let end = &theta_preflop::betting::end_states_of(&theta_preflop::betting::all_in_state(&setup, &[n - 1]), None, &[])[0];
    let after = v.end(&setup, end)?;
    if end.stacks.iter().all(|&x| x > 0) {
        let (seats, dead) = next_seats(&end.stacks, false);
        let next = calculator.value(&seats.iter().map(|&p| end.stacks[p]).collect::<Vec<_>>(), dead, 1, None)?;
        for (k, &p) in seats.iter().enumerate() {
            check!((next[k] - after[p]).abs() < 1e-9, "fgs end: seat {p} worth {}, in the next hand {}", after[p], next[k]);
        }
    }
    Ok(worst)
}
