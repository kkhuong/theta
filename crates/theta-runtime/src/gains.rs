//! The accuracy numbers of a solve, read so that a NaN or an infinity is an error and never a small gain.
//!
//! `fold(0.0, f64::max)` skips NaN: a solve whose gains were all NaN would read "0 % of the pot", count its target as
//! met and return a result. Every loop that stops on a gain takes the largest one from [`worst_gain`] (or checks its
//! numbers with [`all_finite`]) once per check, so a broken solve ends with an error. A best response takes its
//! maximum over the actions with [`max32`] / [`max64`], which keep a NaN: `f32::max` would drop the broken action and
//! the exploitability would read too low.

/// An error naming the first of `values` that is not a finite number (`what`: what they are).
pub fn all_finite(what: &str, values: &[f64]) -> Result<(), String> {
    let Some(i) = values.iter().position(|x| !x.is_finite()) else { return Ok(()) };
    let which = if values.len() > 1 { format!(" ({} of {})", i + 1, values.len()) } else { String::new() };
    Err(crate::fault::said::broke_down().text(format!("the solve broke down: {what}{which} is {}, not a finite number. No result is given: its strategies cannot be trusted", values[i])))
}

/// The largest best-response gain of a player, 0 where none is above 0 (rounding can put a gain just below 0).
/// An error when any gain is not a finite number.
pub fn worst_gain(gains: &[f64]) -> Result<f64, String> {
    all_finite("a player's best-response gain", gains)?;
    Ok(gains.iter().copied().fold(0.0, f64::max))
}

/// `a.max(b)` (the same bits), but NaN when either is NaN.
#[inline(always)]
pub fn max32(a: f32, b: f32) -> f32 {
    if a.is_nan() | b.is_nan() { f32::NAN } else { a.max(b) }
}

/// `a.max(b)` (the same bits), but NaN when either is NaN.
#[inline(always)]
pub fn max64(a: f64, b: f64) -> f64 {
    if a.is_nan() | b.is_nan() { f64::NAN } else { a.max(b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_gain_is_an_error_wherever_it_stands() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(worst_gain(&[bad, bad, bad]).is_err());
            for i in 0..3 {
                let mut g = [0.5, 0.0, 2.0];
                g[i] = bad;
                let e = worst_gain(&g).unwrap_err();
                assert!(e.contains(&format!("({} of 3)", i + 1)), "{e}");
            }
        }
        assert_eq!(worst_gain(&[0.5, -1e-9, 2.0]), Ok(2.0));
        assert_eq!(worst_gain(&[-1e-9, -3.0]), Ok(0.0));
        assert_eq!(worst_gain(&[]), Ok(0.0));
    }

    #[test]
    fn the_maximum_keeps_a_nan() {
        assert!(max32(f32::NAN, 1.0).is_nan() && max32(1.0, f32::NAN).is_nan());
        assert!(max64(f64::NAN, 1.0).is_nan() && max64(1.0, f64::NAN).is_nan());
        for (a, b) in [(1.0, 2.0), (2.0, 1.0), (-0.0, 0.0), (0.0, -0.0), (f64::NEG_INFINITY, -3.0)] {
            assert_eq!(max64(a, b).to_bits(), a.max(b).to_bits());
            assert_eq!(max32(a as f32, b as f32).to_bits(), (a as f32).max(b as f32).to_bits());
        }
    }
}
