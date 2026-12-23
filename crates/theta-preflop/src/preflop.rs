//! Heads-up preflop all-in equities between hand classes.
//!
//! Ported from the unobfuscated `HandEval2Way` and `EvalResultHandler`
//! classes of HRC's preflop data plugin. The table (HRC's `2wh.dat`, theta's `2wh.tdat`) stores, for
//! every unordered pair of hand classes, three numbers: how often the
//! matchup ties, how often the higher-indexed class wins, and how often the
//! lower-indexed class wins. Their sum is the number of ways the two classes
//! can be dealt together, so card removal is built in.

use crate::hands::NUM_CLASSES;
use crate::range::Range;
use theta_runtime::compat::Compat;
use std::sync::OnceLock;

/// theta's two-way table (`data/2wh.tdat`, [`crate::native::equity`]): the counts theta enumerated
/// (`theta-data gen2`) and the corrections that give HRC's doubles.
static DATA: &[u8] = include_bytes!("../data/2wh.tdat");

static TABLES: [OnceLock<Vec<f64>>; 2] = [OnceLock::new(), OnceLock::new()];

/// HRC's doubles in HRC mode, theta's `count / total` otherwise.
fn table(compat: Compat) -> &'static [f64] {
    let hrc = compat.is_hrc();
    TABLES[usize::from(hrc)].get_or_init(|| {
        crate::native::equity::table_doubles(DATA, hrc).expect("the two-way table built into the program")
    })
}

/// Bytes of the two-way table: the file inside the program and, once a
/// matchup was asked for, its numbers.
pub fn loaded_bytes() -> usize {
    DATA.len() + TABLES.iter().map(|t| t.get().map_or(0, |t| t.capacity() * std::mem::size_of::<f64>())).sum::<usize>()
}

/// Outcome weights of one class against another.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Matchup {
    pub tie: f64,
    pub win: f64,
    pub lose: f64,
}

impl Matchup {
    /// Number of ways the two classes can be dealt together.
    pub fn frequency(&self) -> f64 {
        self.tie + self.win + self.lose
    }

    /// Equity of the first hand, or `None` if the matchup is impossible.
    pub fn equity(&self) -> Option<f64> {
        let f = self.frequency();
        (f > 0.0).then(|| (self.win + 0.5 * self.tie) / f)
    }

    fn add(&mut self, other: Matchup, weight: f64) {
        self.tie += weight * other.tie;
        self.win += weight * other.win;
        self.lose += weight * other.lose;
    }
}

/// Matchup of hand class `hero` against hand class `villain`, from the table of mode `compat` (HRC's
/// doubles or theta's `count / total`).
pub fn matchup(hero: usize, villain: usize, compat: Compat) -> Matchup {
    let t = table(compat);
    if hero >= villain {
        let i = 3 * (hero * (hero + 1) / 2 + villain);
        Matchup { tie: t[i], win: t[i + 1], lose: t[i + 2] }
    } else {
        let i = 3 * (villain * (villain + 1) / 2 + hero);
        Matchup { tie: t[i], win: t[i + 2], lose: t[i + 1] }
    }
}

/// Matchup of one range against another, weighting every class pair by both
/// range frequencies.
pub fn range_matchup(hero: &Range, villain: &Range, compat: Compat) -> Matchup {
    let mut total = Matchup::default();
    for h in 0..NUM_CLASSES {
        if hero[h] == 0.0 {
            continue;
        }
        for v in 0..NUM_CLASSES {
            if villain[v] != 0.0 {
                total.add(matchup(h, v, compat), hero[h] as f64 * villain[v] as f64);
            }
        }
    }
    total
}

/// Equity of each hero class against the villain range (`None` where the
/// class cannot be dealt against it).
pub fn class_equities(villain: &Range, compat: Compat) -> Vec<Option<f64>> {
    (0..NUM_CLASSES)
        .map(|h| {
            let mut m = Matchup::default();
            for v in 0..NUM_CLASSES {
                if villain[v] != 0.0 {
                    m.add(matchup(h, v, compat), villain[v] as f64);
                }
            }
            m.equity()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;
    use crate::range::parse_range;

    fn eq(a: &str, b: &str) -> f64 {
        matchup(class_index(a).unwrap(), class_index(b).unwrap(), Compat::Hrc).equity().unwrap()
    }

    #[test]
    fn known_matchups() {
        assert!((eq("AA", "KK") - 0.8195).abs() < 0.002, "{}", eq("AA", "KK"));
        assert!((eq("KK", "AA") - 0.1805).abs() < 0.002);
        assert!((eq("AKs", "QQ") - 0.4605).abs() < 0.003, "{}", eq("AKs", "QQ"));
        assert!((eq("AKo", "AKo") - 0.5).abs() < 1e-9);
    }

    #[test]
    fn frequencies_count_deals() {
        let total = |a: &str, b: &str| matchup(class_index(a).unwrap(), class_index(b).unwrap(), Compat::Hrc).frequency();
        // The table may be scaled; ratios must reflect card removal.
        let unit = total("AA", "KK") / 36.0;
        assert!((total("AA", "AA") / unit - 6.0).abs() < 1e-6);
        assert!((total("AKs", "AKs") / unit - 12.0).abs() < 1e-6);
        assert!((total("AKo", "QQ") / unit - 72.0).abs() < 1e-6);
    }

    #[test]
    fn ranges() {
        let any = parse_range("100.0%", Compat::Hrc).unwrap();
        assert!((range_matchup(&any, &any, Compat::Hrc).equity().unwrap() - 0.5).abs() < 1e-9);
        let aa = parse_range("AA", Compat::Hrc).unwrap();
        let e = range_matchup(&aa, &any, Compat::Hrc).equity().unwrap();
        assert!((e - 0.852).abs() < 0.002, "{e}");
        let by_class = class_equities(&any, Compat::Hrc);
        assert!((by_class[class_index("72o").unwrap()].unwrap() - 0.346).abs() < 0.003);
    }
}
