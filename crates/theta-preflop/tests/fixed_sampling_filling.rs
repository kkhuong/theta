//! Two small bugs of HRC (docs/reference/hrc-differences.md, "HRC bugs fixed") that are not here:
//! - the range sampler (Commons RNG's guide table) returns index 0 when the generator gives
//!   exactly 0.0, whatever its weight;
//! - the range editor's percent field means to snap a share that is a whole number of classes
//!   to those classes, but tests `Math.abs(..) < 0`, never true, so the class at the boundary
//!   gets a weight of float noise (around 1e-7, or a hair below 1).

use theta_preflop::compat::Compat;
use theta_preflop::hands::class_weight;
use theta_preflop::mc::{sample_weighted, Rng};
use theta_preflop::rangetools::RankedFiller;

/// xoshiro256** gives 0 as its first number when the second word of its state is 0.
fn zero_first() -> Rng {
    Rng::new([1, 0, 2, 3])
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

    assert_eq!(sample_weighted(&weights, &mut zero_first()), Some(1));
    for share in &shares {
        let new = filler.top(*share, Compat::Fixed).unwrap();
        assert!(!noisy(&new), "{share}: {new:?}");
        let combos: f32 = (0..169).map(|c| new[c] * class_weight(c)).sum();
        assert!((combos - share * 1326.0).abs() < 1e-3, "{share}: {combos}");
    }
    // A share that is not a whole number of classes still gets its fraction.
    let part = filler.top(7.0 / 1326.0, Compat::Fixed).unwrap();
    assert!(noisy(&part));
}
