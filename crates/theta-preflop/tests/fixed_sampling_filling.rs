//! Two small bugs of HRC (README "HRC bugs fixed"), fixed unless HRC mode is on:
//! - the range sampler (Commons RNG's guide table) returns index 0 when the generator gives
//!   exactly 0.0, whatever its weight;
//! - the range editor's percent field means to snap a share that is a whole number of classes
//!   to those classes, but tests `Math.abs(..) < 0`, never true, so the class at the boundary
//!   gets a weight of float noise (around 1e-7, or a hair below 1).
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::compat::{self, Compat};
use theta_preflop::hands::class_weight;
use theta_preflop::mc::{sample_weighted, Rng};
use theta_preflop::rangetools::RankedFiller;

/// xoshiro256** gives 0 as its first number when the second word of its state is 0.
fn zero_first() -> Rng {
    Rng::new([1, 0, 2, 3])
}

fn draws(mode: Compat) -> Vec<usize> {
    compat::set(mode);
    let mut rng = Rng::new([11, 22, 33, 44]);
    let weights: Vec<f64> = (0..50).map(|i| (i % 7) as f64).collect();
    (0..2_000).map(|_| sample_weighted(&weights, &mut rng, theta_preflop::compat::mode()).unwrap()).collect()
}

#[test]
fn sampler_and_percent_field() {
    let weights = [0.0, 1.0, 2.0];
    let filler = RankedFiller::sklansky();
    // Shares that are whole classes from the top (the slider fills in whole classes).
    let shares: Vec<f32> = [0.004f32, 0.01, 0.02, 0.05, 0.1, 0.17, 0.3, 0.55]
        .iter()
        .map(|&s| {
            let whole = filler.slide(s, &[0.0; 169]);
            (0..169).map(|c| whole[c] * class_weight(c)).sum::<f32>() / 1326.0
        })
        .collect();
    let noisy = |r: &[f32; 169]| r.iter().any(|&w| w > 0.0 && w < 1.0);

    compat::set(Compat::Hrc);
    assert_eq!(sample_weighted(&weights, &mut zero_first(), theta_preflop::compat::mode()), Some(0), "HRC draws the hand without weight");
    let hrc: Vec<_> = shares.iter().map(|&s| filler.top(s, theta_preflop::compat::mode()).unwrap()).collect();
    assert!(hrc.iter().any(noisy), "HRC leaves float noise at the boundary");

    compat::set(Compat::Fixed);
    assert_eq!(sample_weighted(&weights, &mut zero_first(), theta_preflop::compat::mode()), Some(1));
    for (share, old) in shares.iter().zip(&hrc) {
        let new = filler.top(*share, theta_preflop::compat::mode()).unwrap();
        assert!(!noisy(&new), "{share}: {new:?}");
        let combos: f32 = (0..169).map(|c| new[c] * class_weight(c)).sum();
        assert!((combos - share * 1326.0).abs() < 1e-3, "{share}: {combos}");
        // Only the boundary class differs, and only by float noise.
        for c in 0..169 {
            assert!((new[c] - old[c]).abs() < 1e-4, "{share} class {c}: {} vs {}", new[c], old[c]);
        }
    }
    // A share that is not a whole number of classes still gets its fraction.
    let part = filler.top(7.0 / 1326.0, theta_preflop::compat::mode()).unwrap();
    assert!(noisy(&part));

    // Every other draw is the same in both modes.
    assert_eq!(draws(Compat::Hrc), draws(Compat::Fixed));
}
