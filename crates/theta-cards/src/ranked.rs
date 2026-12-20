//! Filling a range to a share of hands by a ranking: the slider and the percent field of HRC's range editor
//! (`RankedRangeFiller`, `pK`, with its comparator `pL`; the percent field's arithmetic is in the dialog's key
//! listener `aq`), and HRC's `sklansky.range` ranking. Moved from theta-preflop's `rangetools` (refactor phase 1).
//! The fill adds combos up in single precision, as HRC does.

use std::cmp::Ordering;
use std::sync::OnceLock;

use crate::hands::{class_index, class_weight, NUM_CLASSES};
use crate::range::Range;
use theta_runtime::compat::Compat;

/// Position of each class in HRC's `sklansky.range` (`HandRanking.b_intArr`
/// of the ranking `rF.a()`).
pub fn sklansky_rank() -> &'static [usize; NUM_CLASSES] {
    static R: OnceLock<[usize; NUM_CLASSES]> = OnceLock::new();
    R.get_or_init(|| {
        let mut rank = [usize::MAX; NUM_CLASSES];
        for (i, line) in include_str!("../../theta-preflop/data/sklansky.range").lines().take(NUM_CLASSES).enumerate() {
            rank[class_index(line.trim()).expect("bad class in sklansky.range")] = i;
        }
        assert!(rank.iter().all(|&r| r != usize::MAX), "sklansky.range must list all 169 classes");
        rank
    })
}

/// `Float.compare`: numeric order, -0.0 before 0.0, every NaN equal and last.
fn float_compare(a: f32, b: f32) -> Ordering {
    if a < b {
        Ordering::Less
    } else if a > b {
        Ordering::Greater
    } else {
        let bits = |x: f32| if x.is_nan() { 0x7fc0_0000 } else { x.to_bits() as i32 };
        bits(a).cmp(&bits(b))
    }
}

/// The hand classes in the order a range is filled (`pK`).
#[derive(Debug, Clone, PartialEq)]
pub struct RankedFiller {
    /// Classes from first filled to last (`pK.a_IntegerArr`).
    pub order: [usize; NUM_CLASSES],
}

impl RankedFiller {
    /// Orders the classes by `values` from high to low (HRC passes the EV of
    /// each hand in the range being edited). Classes without a value (NaN)
    /// come last, in the order of HRC's `sklansky.range`; classes with equal
    /// values keep their index order (`pL` under Java's stable sort).
    pub fn new(values: &[f32; NUM_CLASSES]) -> Self {
        let rank = sklansky_rank();
        let mut order: [usize; NUM_CLASSES] = std::array::from_fn(|i| i);
        order.sort_by(|&a, &b| {
            if values[a].is_nan() && values[b].is_nan() {
                rank[a].cmp(&rank[b])
            } else {
                float_compare(-values[a], -values[b])
            }
        });
        RankedFiller { order }
    }

    /// The order of `sklansky.range`: what HRC uses for a range without EVs.
    pub fn sklansky() -> Self {
        Self::new(&[f32::NAN; NUM_CLASSES])
    }

    /// The range editor's slider (`pK.a(float, float[])`): `range` brought to
    /// `share` of all hands (0 to 1) in whole classes. Below the share, the
    /// best classes are set to 1 until it is reached or passed; above it, the
    /// worst classes are set to 0 until it is reached or undercut. A share of
    /// exactly 0 is the empty range.
    pub fn slide(&self, share: f32, range: &Range) -> Range {
        if share == 0.0 {
            return [0.0; NUM_CLASSES];
        }
        let mut out = *range;
        let target = share * 1326.0f32;
        let mut combos = 0.0f32;
        for c in 0..NUM_CLASSES {
            combos += class_weight(c) * out[c];
        }
        if combos < target {
            let mut i = 0;
            while combos < target && i < NUM_CLASSES {
                let class = self.order[i];
                let missing = 1.0 - out[class];
                combos += missing * class_weight(class);
                out[class] = 1.0;
                i += 1;
            }
        } else {
            let mut i = NUM_CLASSES;
            while combos > target && i > 0 {
                let class = self.order[i - 1];
                combos -= out[class] * class_weight(class);
                out[class] = 0.0;
                i -= 1;
            }
        }
        out
    }

    /// The range editor's percent field (`aq`): the best classes in full
    /// while they fit below `share` of all hands, and the next one with the
    /// weight that makes up the rest. HRC limits the share to 0..1 before;
    /// above 1 its loop runs off the list (`ArrayIndexOutOfBoundsException`),
    /// which is `None` here.
    pub fn top(&self, share: f32, compat: Compat) -> Option<Range> {
        let mut out = [0.0f32; NUM_CLASSES];
        let target = share * 1326.0f32;
        let mut combos = 0.0f32;
        let mut i = 0;
        loop {
            let class = *self.order.get(i)?;
            if !(combos + class_weight(class) < target) {
                break;
            }
            combos += class_weight(class);
            out[class] = 1.0;
            i += 1;
        }
        // HRC tests two rounding cases first, both `Math.abs(..) < 0.0F` and so never true
        // (and the second divides by the target instead of 1326): in HRC mode
        // (`compat`) the class at the boundary always gets the fraction. Otherwise a
        // share within a millionth of all hands of the classes taken so far leaves it out, and
        // one within a millionth of those and this class takes it in full.
        let class = self.order[i];
        let weight = class_weight(class);
        const CLOSE: f32 = 1e-6;
        out[class] = if compat.is_hrc() {
            (target - combos) / weight
        } else if (share - combos / 1326.0).abs() < CLOSE {
            0.0
        } else if (share - (combos + weight) / 1326.0).abs() < CLOSE {
            1.0
        } else {
            (target - combos) / weight
        };
        Some(out)
    }
}
