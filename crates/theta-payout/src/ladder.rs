//! Payout ladders: a standard ladder for a field (when the real one is not known yet) and the
//! lobby's own (the owner, 2026-12-17; ROADMAP "GTO Wizard-style ICM setup").
//!
//! **Real ladders always win.** A lobby's or a results page's ladder is exact; the standard one is
//! for a field whose ladder is not published yet, and for a Day 1 flight (below).
//!
//! **Standard ladder** ([`standard`]): `round(entries x paid_share)` places paid ([`DEFAULT_PAID_SHARE`]
//! 12.5 %, WSOP events [`WSOP_PAID_SHARE`] 15 %), the whole prize pool paid out. Its shape was fitted to
//! three real ladders (2025 WSOP Paradise $25K Super Main, 2,891 entries; 2026 WSOP Paradise $10K
//! GGMillion$, 1,866; a CoinPoker 6-max, 717 entries; `fixtures/gtow/icm/`), in log error per place:
//! - the final table (places 1-9) in fixed ratios to 9th place, [`FINAL_TABLE`] (the three ladders'
//!   mean: 1st is about 11 times 9th, 2nd 7 times);
//! - from 10th on, `min + (p9 - min) x ((9/i)^a - (9/n)^a) / (1 - (9/n)^a)` with `a` = [`TAIL_POWER`],
//!   which falls to the min cash at the last place paid;
//! - the min cash is twice the average buy-in (prize pool / entries), as all three ladders pay, but at
//!   most half of an even share (`pool / paid / 2`) so a field that pays many places stays decreasing, and
//!   where that would still pay more than the 9th place the pool leaves (few entries, many paid) every place from
//!   9th on pays the same;
//! - 9th place is what makes the sum the prize pool (the sum is linear in it);
//! - places from 10th on are paid in bands as lobbies do (10-11, 12-15, then bands of 8 up to 79th,
//!   then bands of about a quarter of the first place of the band), each band the mean of the curve
//!   over its places, so the band keeps its share of the pool;
//! - every prize but 1st is rounded to a unit of 1/100 of the min cash's leading power of ten
//!   (a $21,600 min cash: $100 steps), and 1st takes what rounding left so the sum is the pool.
//!
//! With 9 or fewer paid, the ladder is the first places of [`FINAL_TABLE`] scaled to the pool (3 paid:
//! 48 / 31 / 21 %).
//!
//! **Multi-flight events** (the owner's rule): a Day 1 flight is its own tournament: that flight's entries
//! and a standard ladder of that flight's prize pool, whether or not making Day 2 is a cash. From Day 2
//! on the field is all flights together, with the combined prize pool and the real ladder.
//!
//! **A lobby's ladder** ([`given`]): the prize of each place or range of places, as numbers. Reading the text of a lobby is the app's (`js/typed.js` `readLobby`).

use serde::Deserialize;
use std::fmt;
use theta_runtime::err;
use theta_runtime::error::{Case, Error};
use theta_runtime::fault::Fault;

/// The owner's default share of the field paid (2026-12-17).
pub const DEFAULT_PAID_SHARE: f64 = 0.125;
/// WSOP events pay 15 % of the field.
pub const WSOP_PAID_SHARE: f64 = 0.15;
/// Final-table prizes as multiples of 9th place (the mean of the three fitted real ladders).
pub const FINAL_TABLE: [f64; 9] = [11.3, 7.2, 5.05, 3.7, 2.77, 2.07, 1.57, 1.19, 1.0];
/// Power of the curve from 10th place to the min cash.
pub const TAIL_POWER: f64 = 1.15;
/// Min cash in average buy-ins (prize pool / entries).
pub const MIN_CASH_BUYINS: f64 = 2.0;

/// Most entries a standard ladder is made for: it has one prize per place.
pub const MOST_ENTRIES: usize = 10_000_000;

/// Places paid for `entries` at `paid_share`: the share rounded to the nearest place, at least 1, at
/// most `entries`.
pub fn places_paid(entries: usize, paid_share: f64) -> usize {
    ((entries as f64 * paid_share).round() as usize).clamp(1, entries.max(1))
}

/// The smooth curve (before bands and rounding): `paid` prizes summing to `pool`.
fn curve(entries: usize, pool: f64, paid: usize) -> Vec<f64> {
    if paid <= FINAL_TABLE.len() {
        let w = &FINAL_TABLE[..paid];
        let sum: f64 = w.iter().sum();
        return w.iter().map(|x| pool * x / sum).collect();
    }
    let min = (MIN_CASH_BUYINS * pool / entries as f64).min(0.5 * pool / paid as f64);
    let z = libm::pow(9.0 / paid as f64, TAIL_POWER);
    let tail: Vec<f64> = (10..=paid).map(|i| (libm::pow(9.0 / i as f64, TAIL_POWER) - z) / (1.0 - z)).collect();
    // pool = p9 * (sum FT + sum tail) + min * sum (1 - tail)
    let p9 = (pool - min * tail.iter().map(|t| 1.0 - t).sum::<f64>()) / (FINAL_TABLE.iter().sum::<f64>() + tail.iter().sum::<f64>());
    if p9 < min {
        // Few entries paying many places (WSOP's 15 % with 64 to 77 entries): two buy-ins from 10th on would pay more
        // than the 9th place the pool leaves. Every place from 9th on then pays the same.
        let p9 = pool / (FINAL_TABLE.iter().sum::<f64>() + (paid - 9) as f64);
        return FINAL_TABLE.iter().map(|r| p9 * r).chain(std::iter::repeat_n(p9, paid - 9)).collect();
    }
    FINAL_TABLE.iter().map(|r| p9 * r).chain(tail.iter().map(|t| min + (p9 - min) * t)).collect()
}

/// The bands of a standard ladder from 10th place on: (first place, last place), 1-based.
fn standard_bands(paid: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 10;
    while start <= paid {
        let size = match start {
            s if s < 12 => 2,
            s if s < 16 => 4,
            s if s < 80 => 8,
            s => ((s as f64 / 4.0 / 5.0).round() as usize * 5).max(5),
        };
        let end = (start + size - 1).min(paid);
        out.push((start, end));
        start = end + 1;
    }
    out
}

/// Why there is no standard ladder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LadderError {
    NoEntries,
    TooManyEntries(usize),
    PrizePool,
    PaidShare,
}

impl fmt::Display for LadderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use LadderError::*;
        match self {
            NoEntries => f.write_str("entries must be at least 1"),
            TooManyEntries(entries) => write!(f, "{entries} entries are too many (at most {MOST_ENTRIES})"),
            PrizePool => f.write_str("the prize pool must be a positive number"),
            PaidShare => f.write_str("the share paid must be above 0 and at most 1 (0.125 = 12.5 %)"),
        }
    }
}

impl std::error::Error for LadderError {}

impl Case for LadderError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

/// A standard ladder: `places_paid(entries, paid_share)` prizes from 1st down, summing to `prize_pool`
/// (module docs).
pub fn standard(entries: usize, prize_pool: f64, paid_share: f64) -> Result<Vec<f64>, LadderError> {
    if entries == 0 {
        return Err(LadderError::NoEntries);
    }
    if entries > MOST_ENTRIES {
        return Err(LadderError::TooManyEntries(entries));
    }
    if !(prize_pool.is_finite() && prize_pool > 0.0) {
        return Err(LadderError::PrizePool);
    }
    if !(paid_share.is_finite() && paid_share > 0.0 && paid_share <= 1.0) {
        return Err(LadderError::PaidShare);
    }
    let paid = places_paid(entries, paid_share);
    let mut p = curve(entries, prize_pool, paid);
    for (a, b) in standard_bands(paid) {
        let mean = p[a - 1..b].iter().sum::<f64>() / (b + 1 - a) as f64;
        p[a - 1..b].iter_mut().for_each(|x| *x = mean);
    }
    if paid > 1 {
        let min = p[paid - 1];
        // Steps of 10^k; below 1 by multiplying with 10^-k (0.1 is not exact in binary: 21.2, not 21.200000000000003).
        let k = libm::log10(min).floor() as i32 - 2;
        for x in p.iter_mut().skip(1) {
            *x = if k >= 0 { (*x / 10f64.powi(k)).round() * 10f64.powi(k) } else { (*x * 10f64.powi(-k)).round() / 10f64.powi(-k) };
        }
        let rest: f64 = p[1..].iter().sum();
        p[0] = prize_pool - rest;
    } else {
        p[0] = prize_pool;
    }
    Ok(p)
}

/// The prize of a place, or of each place from `first` to `last`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub first: usize,
    /// None: `first` alone.
    #[serde(default)]
    pub last: Option<usize>,
    pub prize: f64,
}

/// Runs of equal prizes from 1st down: (first place, last place, prize), 1-based.
pub fn bands(payouts: &[f64]) -> Vec<(usize, usize, f64)> {
    let mut out: Vec<(usize, usize, f64)> = Vec::new();
    for (i, &p) in payouts.iter().enumerate() {
        match out.last_mut() {
            Some(last) if last.2 == p => last.1 = i + 1,
            _ => out.push((i + 1, i + 1, p)),
        }
    }
    out
}

/// A lobby's ladder, as its lines say it: from place `first` to `last` the prize `prize` each, in any order. One prize per place, 1st first; the places run from 1
/// without gaps or repeats, and no place pays more than the one above it.
pub fn given(mut bands: Vec<Band>) -> Result<Vec<f64>, Error> {
    if bands.is_empty() {
        return Err(err!("prizes: at least one place"));
    }
    bands.sort_by_key(|band| band.first);
    let mut out: Vec<f64> = Vec::new();
    for Band { first, last, prize } in bands {
        let last = last.unwrap_or(first);
        if first == 0 || last < first || last > MOST_ENTRIES {
            return Err(err!("prizes: {first} to {last} are no places"));
        }
        if !(prize.is_finite() && prize >= 0.0) {
            return Err(err!("prizes: place {first} needs a prize of 0 or more"));
        }
        if first <= out.len() {
            return Err(err!("place {first} appears twice"));
        }
        if first > out.len() + 1 {
            return Err(err!("places {} to {} are missing", out.len() + 1, first - 1));
        }
        if out.last().is_some_and(|above| prize > *above) {
            return Err(err!("place {first} pays more than place {}", first - 1));
        }
        out.extend(std::iter::repeat_n(prize, last + 1 - first));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn standard_pays_the_share_and_the_pool() {
        for &(entries, pool, share) in &[
            (2891usize, 70_106_750.0, WSOP_PAID_SHARE),
            (1866, 18_978_000.0, WSOP_PAID_SHARE),
            (717, 7499.45, DEFAULT_PAID_SHARE),
            (1000, 100_000.0, DEFAULT_PAID_SHARE),
            (45, 4500.0, DEFAULT_PAID_SHARE),
            (9, 900.0, DEFAULT_PAID_SHARE),
            (8000, 8_000_000.0, DEFAULT_PAID_SHARE),
            (100, 1000.0, 0.5),
            (3, 30.0, 1.0),
        ] {
            let p = standard(entries, pool, share).unwrap();
            assert_eq!(p.len(), places_paid(entries, share), "{entries}");
            assert_eq!(p.len(), ((entries as f64 * share).round() as usize).max(1));
            assert!(close(p.iter().sum::<f64>(), pool), "{entries}: {} vs {pool}", p.iter().sum::<f64>());
            assert!(p.windows(2).all(|w| w[0] >= w[1]), "{entries}: not decreasing {:?}", &p[..p.len().min(20)]);
            assert!(p.iter().all(|&x| x > 0.0));
        }
        assert_eq!(places_paid(1000, DEFAULT_PAID_SHARE), 125);
        assert_eq!(places_paid(1000, WSOP_PAID_SHARE), 150);
        assert_eq!(places_paid(4, DEFAULT_PAID_SHARE), 1);
        assert_eq!(standard(4, 400.0, DEFAULT_PAID_SHARE).unwrap(), vec![400.0]);
    }

    #[test]
    fn standard_is_close_to_real_ladders() {
        // 2026 WSOP Paradise $10K GGMillion$ (1,866 entries, 281 paid): 1st $5,038,000, 9th $447,900, min $41,000.
        let p = standard(1866, 18_978_000.0, WSOP_PAID_SHARE).unwrap();
        assert_eq!(p.len(), 280);
        let avg = 18_978_000.0 / 1866.0;
        assert!((p[0] / avg - 265.5).abs() < 30.0, "1st {}", p[0] / avg);
        assert!((p[8] / avg - 23.6).abs() < 3.0, "9th {}", p[8] / avg);
        assert!((p[p.len() - 1] / avg - 2.0).abs() < 0.3, "min {}", p[p.len() - 1] / avg);
        // banded from 10th: 10-11, 12-15, 16-23
        assert_eq!(p[9], p[10]);
        assert_ne!(p[10], p[11]);
        assert_eq!(p[11], p[14]);
        assert_eq!(p[15], p[22]);
        let b = bands(&p);
        assert_eq!(&b[9..11].iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), &[(10, 11), (12, 15)]);
    }

    #[test]
    fn standard_rejects_bad_input() {
        assert!(standard(0, 100.0, 0.125).is_err());
        assert!(standard(10, 0.0, 0.125).is_err());
        assert!(standard(10, 100.0, 0.0).is_err());
        assert!(standard(10, 100.0, 1.5).is_err());
    }

    #[test]
    fn a_lobbys_ladder_has_every_place_once() {
        let given = |bands: Vec<(usize, usize, f64)>| given(bands.into_iter().map(|(first, last, prize)| Band { first, last: Some(last), prize }).collect());
        assert_eq!(super::given(vec![Band { first: 1, last: None, prize: 7.0 }]).unwrap(), [7.0]);
        assert_eq!(given(vec![(10, 12, 40.0), (1, 1, 100.0), (2, 9, 50.0)]).unwrap(), [vec![100.0], vec![50.0; 8], vec![40.0; 3]].concat());
        for (bands, why) in [
            (vec![], "at least one"), (vec![(1, 1, 100.0), (3, 3, 50.0)], "missing"), (vec![(1, 2, 100.0), (2, 2, 50.0)], "twice"), (vec![(2, 1, 5.0)], "no places"), (vec![(0, 1, 5.0)], "no places"),
            (vec![(1, 1, f64::NAN)], "needs a prize"), (vec![(1, 1, 50.0), (2, 2, 60.0)], "pays more"),
        ] {
            assert!(given(bands).unwrap_err().to_string().contains(why), "{why}");
        }
    }
}
