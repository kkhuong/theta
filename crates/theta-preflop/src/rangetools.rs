//! What HRC's range tools compute: all-in equity between two or three
//! ranges, and filling a range to a share of hands by a ranking.
//!
//! - [`two_way`], [`three_way`], [`equities`], [`class_equity`]: HRC's equity
//!   view (`RangeEquityCalculator`, obfuscated `pk`; shown by `dN`, per hand
//!   class by `dp`).
//! - [`RankedFiller`]: the slider and the percent field of HRC's range editor
//!   (`RankedRangeFiller`, `pK`, with its comparator `pL`; the percent
//!   field's arithmetic is in the dialog's key listener `aq`).
//!
//! The arithmetic is HRC's, operation for operation: a pair's weight is the
//! product of the two range weights in single precision, the sums run over
//! the classes in index order, and the fill adds combos up in single
//! precision. Results are equal to HRC's bit for bit.


use crate::betting::Compat;
use crate::hands::NUM_CLASSES;
use crate::preflop;
use crate::preflop3;
use crate::range::Range;

/// The showdown outcomes of two players in the order of [`two_way`]: each
/// digit is a player's place (`EvalResultHandler.ResultIndex2w`).
pub const OUTCOMES_2: [u16; 3] = [11, 12, 21];
/// The same for three players and [`three_way`] (`ResultIndex3w`).
pub const OUTCOMES_3: [u16; 13] = [111, 113, 131, 122, 123, 132, 212, 221, 213, 231, 311, 312, 321];

/// Each player's share of the pot per outcome (`EvalResultHandler.Equity2Way`).
const EQUITY_2: [[f32; 3]; 2] = [[0.5, 1.0, 0.0], [0.5, 0.0, 1.0]];
/// `EvalResultHandler.Equity3Way`; a third is the single-precision 0.33333334.
const EQUITY_3: [[f32; 13]; 3] = [
    [0.33333334, 0.5, 0.5, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [0.33333334, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.5, 1.0, 0.0],
    [0.33333334, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.5, 0.0, 1.0],
];

/// The first player's share of each three-way outcome (for `eqr`).
pub(crate) const FIRST_SHARE_3: [f32; 13] = EQUITY_3[0];

/// The classes a range plays (`pk.a(float[])`): weight above zero.
fn played(range: &Range) -> Vec<usize> {
    (0..NUM_CLASSES).filter(|&c| range[c] > 0.0).collect()
}

/// Divides by the sum (`pk.a(double[])`). Ranges that cannot be dealt
/// together sum to zero and give NaN, as in HRC.
fn normalise(out: &mut [f64]) {
    let mut total = 0.0;
    for x in out.iter() {
        total += *x;
    }
    for x in out.iter_mut() {
        *x /= total;
    }
}

/// How often each outcome of [`OUTCOMES_2`] occurs when the two ranges are
/// all-in before the flop, with card removal (`pk.a(float[], float[])`).
/// All NaN if no hand of one range can be dealt against the other. `compat`: the two-way table of that mode.
pub fn two_way(a: &Range, b: &Range, compat: Compat) -> [f64; 3] {
    let mut out = [0.0f64; 3];
    let (first, second) = (played(a), played(b));
    for &x in &first {
        for &y in &second {
            let weight = (a[x] * b[y]) as f64;
            if weight != 0.0 {
                let m = preflop::matchup(x, y, compat);
                out[0] += weight * m.tie;
                out[1] += weight * m.win;
                out[2] += weight * m.lose;
            }
        }
    }
    normalise(&mut out);
    out
}

/// The same for three ranges and [`OUTCOMES_3`] (`pk.a(float[], float[], float[])`).
/// Needs the three-way table (`3wh.dat`); `compat`: the table of that mode.
pub fn three_way(a: &Range, b: &Range, c: &Range, compat: Compat) -> Result<[f64; 13], String> {
    let table = preflop3::table(compat)?;
    let mut out = [0.0f64; 13];
    let (first, second, third) = (played(a), played(b), played(c));
    for &x in &first {
        for &y in &second {
            for &z in &third {
                table.add_results(x, y, z, &mut out, (a[x] * b[y] * c[z]) as f64);
            }
        }
    }
    normalise(&mut out);
    Ok(out)
}

/// Each player's equity from the outcome frequencies of [`two_way`] or
/// [`three_way`], as the equity view adds them up (`dN`).
pub fn equities(outcomes: &[f64]) -> Vec<f64> {
    let shares: Vec<&[f32]> = match outcomes.len() {
        3 => EQUITY_2.iter().map(|row| &row[..]).collect(),
        13 => EQUITY_3.iter().map(|row| &row[..]).collect(),
        n => panic!("{n} outcomes are neither two-way nor three-way"),
    };
    shares
        .iter()
        .map(|row| {
            let mut equity = 0.0;
            for (o, share) in outcomes.iter().zip(row.iter()) {
                equity += o * *share as f64;
            }
            equity
        })
        .collect()
}

/// Equity of one hand class against one or two ranges, as HRC's "H/C
/// Distribution" view computes it (`dp`): the class alone as a range.
/// `None` where the class cannot be dealt against the ranges.
pub fn class_equity(class: usize, first: &Range, second: Option<&Range>, compat: Compat) -> Result<Option<f64>, String> {
    let mut alone = [0.0f32; NUM_CLASSES];
    alone[class] = 1.0;
    let (outcomes, shares): (Vec<f64>, &[f32]) = match second {
        None => (two_way(&alone, first, compat).to_vec(), &EQUITY_2[0]),
        Some(second) => (three_way(&alone, first, second, compat)?.to_vec(), &EQUITY_3[0]),
    };
    let (mut equity, mut total) = (0.0, 0.0);
    for (o, share) in outcomes.iter().zip(shares) {
        equity += o * *share as f64;
        total += o;
    }
    Ok((total > 0.0).then(|| equity / total))
}

pub use theta_cards::ranked::RankedFiller;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;
    use crate::range::{fraction, parse_range};

    #[test]
    fn two_ranges() {
        let (aa, kk) = (parse_range("AA", Compat::Hrc).unwrap(), parse_range("KK", Compat::Hrc).unwrap());
        let o = two_way(&aa, &kk, Compat::Hrc);
        assert!((o.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        let e = equities(&o);
        assert!((e[0] - 0.82).abs() < 0.01 && (e[0] + e[1] - 1.0).abs() < 1e-12, "{e:?}");
        // AA against AA: always a split or a flush; never both aces twice against a third pair.
        assert!(two_way(&aa, &aa, Compat::Hrc)[0] > 0.95);
        let none = [0.0f32; NUM_CLASSES];
        assert!(two_way(&aa, &none, Compat::Hrc)[0].is_nan());
        let alone = class_equity(class_index("AA").unwrap(), &kk, None, Compat::Hrc).unwrap().unwrap();
        assert!((alone - e[0]).abs() < 1e-12);
    }

    #[test]
    fn three_ranges() {
        if preflop3::table(Compat::Hrc).is_err() {
            eprintln!("3wh.dat not available; skipping");
            return;
        }
        let r = |s| parse_range(s, Compat::Hrc).unwrap();
        let o = three_way(&r("AA"), &r("KK"), &r("QQ"), Compat::Hrc).unwrap();
        let e = equities(&o);
        assert!((e.iter().sum::<f64>() - 1.0).abs() < 1e-7, "{e:?}");
        assert!(e[0] > 0.6 && e[1] > e[2], "{e:?}");
        // Three players cannot all hold aces.
        assert!(three_way(&r("AA"), &r("AA"), &r("AA"), Compat::Hrc).unwrap()[0].is_nan());
        assert_eq!(class_equity(class_index("AA").unwrap(), &r("AA"), Some(&r("AA")), Compat::Hrc).unwrap(), None);
    }

    #[test]
    fn filling() {
        let filler = RankedFiller::sklansky();
        assert_eq!(filler.order[0], class_index("AA").unwrap());
        let empty = [0.0f32; NUM_CLASSES];
        // Up to 6 of 1326 combos is AA; a little more needs KK as a whole class on the slider.
        let aa = filler.slide(0.004, &empty);
        assert_eq!(aa.iter().filter(|&&x| x > 0.0).count(), 1);
        let more = filler.slide(7.0 / 1326.0, &empty);
        assert_eq!(more.iter().sum::<f32>(), 2.0);
        // The percent field takes a part of KK instead.
        let exact = filler.top(7.0 / 1326.0, Compat::Hrc).unwrap();
        assert!((fraction(&exact) - 7.0 / 1326.0).abs() < 1e-6);
        assert!((exact[class_index("KK").unwrap()] - 1.0 / 6.0).abs() < 1e-5);
        // Shrinking removes from the bottom of the ranking.
        let all = [1.0f32; NUM_CLASSES];
        let half = filler.slide(0.5, &all);
        assert!(fraction(&half) <= 0.5 && half[class_index("AA").unwrap()] == 1.0);
        assert_eq!(filler.slide(0.0, &all), empty);
        assert_eq!(filler.top(1.0, Compat::Hrc).unwrap(), all);
        assert!(filler.top(1.5, Compat::Hrc).is_none());
        // Values rank before the fallback; ties keep index order.
        let mut values = [f32::NAN; NUM_CLASSES];
        values[5] = 1.0;
        values[3] = 2.0;
        values[9] = 1.0;
        let by_value = RankedFiller::new(&values);
        assert_eq!(by_value.order[..4], [3, 5, 9, class_index("AA").unwrap()]);
    }
}
