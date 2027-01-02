//! Ranges: a weight in [0, 1] per combo (combo order from `cards`).
//!
//! Accepted text: either 1326 numbers separated by spaces/commas, or a comma-separated list of
//! terms with an optional `:weight` suffix:
//! `AA`, `TT+`, `TT-77`, `AKs`, `AKo`, `AK`, `ATs+`, `A5s-A2s`, `KQo+` (up to below the top
//! card), `AhKh` (one combo). Later terms overwrite earlier ones.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

use crate::cards::{
    all_combos, combo_index, parse_card, rank, rank_from_char, suit, Card, NUM_COMBOS, RANKS,
};

/// Why a text is no range of combos: the part of it that cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComboRangeError {
    /// One of 1326 numbers is no share.
    WeightsOutside,
    /// The number behind the colon cannot be read.
    Weight(String),
    WeightOutside(String),
    Hand(String),
    /// One combo of the same card twice.
    CardTwice(String),
    /// A span from a suited hand to an offsuit one.
    MixedKinds(String),
    /// A span between hands without a common card.
    Span(String),
}

impl fmt::Display for ComboRangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ComboRangeError::*;
        match self {
            WeightsOutside => f.write_str("weights must be in [0, 1]"),
            Weight(part) => write!(f, "bad weight in '{part}'"),
            WeightOutside(part) => write!(f, "weight out of [0, 1] in '{part}'"),
            Hand(part) => write!(f, "bad hand '{part}'"),
            CardTwice(part) => write!(f, "bad combo '{part}'"),
            MixedKinds(part) => write!(f, "mixed kinds in '{part}'"),
            Span(part) => write!(f, "bad span '{part}'"),
        }
    }
}

impl std::error::Error for ComboRangeError {}

impl Case for ComboRangeError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComboRange(pub Vec<f32>);

impl Default for ComboRange {
    fn default() -> Self {
        ComboRange(vec![0.0; NUM_COMBOS])
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Suited,
    Offsuit,
    Any,
}

impl ComboRange {
    pub fn parse(text: &str) -> Result<ComboRange, ComboRangeError> {
        let nums: Vec<&str> = text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .collect();
        if nums.len() == NUM_COMBOS && nums.iter().all(|s| s.parse::<f32>().is_ok()) {
            let w: Vec<f32> = nums.iter().map(|s| s.parse::<f32>().unwrap()).collect();
            if w.iter().any(|x| !(0.0..=1.0).contains(x)) {
                return Err(ComboRangeError::WeightsOutside);
            }
            return Ok(ComboRange(w));
        }
        let mut r = ComboRange::default();
        for term in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (body, w) = match term.split_once(':') {
                Some((b, w)) => (
                    b.trim(),
                    w.trim()
                        .parse::<f32>()
                        .map_err(|_| ComboRangeError::Weight(term.into()))?,
                ),
                None => (term, 1.0),
            };
            if !(0.0..=1.0).contains(&w) {
                return Err(ComboRangeError::WeightOutside(term.into()));
            }
            for i in expand(body)? {
                r.0[i] = w;
            }
        }
        Ok(r)
    }

    /// Combos with weight > 0, as compact text (one term per combo class where possible).
    pub fn to_text(&self) -> String {
        let all = all_combos();
        let mut out = Vec::new();
        for (i, &w) in self.0.iter().enumerate() {
            if w > 0.0 {
                let s = crate::cards::combo_str(all[i]);
                if (w - 1.0).abs() < 1e-6 {
                    out.push(s)
                } else {
                    out.push(format!("{s}:{w}"))
                }
            }
        }
        out.join(",")
    }

    pub fn combos(&self) -> f64 {
        self.0.iter().map(|&w| w as f64).sum()
    }
}

fn class_combos(hi: u8, lo: u8, kind: Kind) -> Vec<usize> {
    let mut v = Vec::new();
    for s1 in 0..4u8 {
        for s2 in 0..4u8 {
            let (a, b): (Card, Card) = (hi * 4 + s1, lo * 4 + s2);
            if a == b {
                continue;
            }
            if hi == lo {
                if s1 < s2 {
                    v.push(combo_index(a, b));
                }
                continue;
            }
            let ok = match kind {
                Kind::Suited => s1 == s2,
                Kind::Offsuit => s1 != s2,
                Kind::Any => true,
            };
            if ok {
                v.push(combo_index(a, b));
            }
        }
    }
    v
}

/// Parse `AK`, `AKs`, `AKo`, `TT` into (hi, lo, kind).
fn class(s: &str) -> Result<(u8, u8, Kind), ComboRangeError> {
    let c: Vec<char> = s.chars().collect();
    let bad = || ComboRangeError::Hand(s.into());
    if c.len() < 2 || c.len() > 3 {
        return Err(bad());
    }
    let a = rank_from_char(c[0]).ok_or_else(bad)?;
    let b = rank_from_char(c[1]).ok_or_else(bad)?;
    let kind = match c.get(2).map(|ch| ch.to_ascii_lowercase()) {
        None => Kind::Any,
        Some('s') => Kind::Suited,
        Some('o') => Kind::Offsuit,
        _ => return Err(bad()),
    };
    if a == b && kind != Kind::Any {
        return Err(bad());
    }
    Ok((a.max(b), a.min(b), kind))
}

fn expand(t: &str) -> Result<Vec<usize>, ComboRangeError> {
    // A single combo such as AhKh.
    if t.len() == 4 {
        if let (Some(a), Some(b)) = (parse_card(&t[0..2]), parse_card(&t[2..4])) {
            if a == b {
                return Err(ComboRangeError::CardTwice(t.into()));
            }
            return Ok(vec![combo_index(a, b)]);
        }
    }
    let mut out = Vec::new();
    if let Some(base) = t.strip_suffix('+') {
        let (hi, lo, kind) = class(base)?;
        if hi == lo {
            for r in hi..13 {
                out.extend(class_combos(r, r, kind));
            }
        } else {
            for r in lo..hi {
                out.extend(class_combos(hi, r, kind));
            }
        }
        return Ok(out);
    }
    if let Some((a, b)) = t.split_once('-') {
        let (h1, l1, k1) = class(a)?;
        let (h2, l2, k2) = class(b)?;
        if k1 != k2 {
            return Err(ComboRangeError::MixedKinds(t.into()));
        }
        if h1 == l1 && h2 == l2 {
            for r in h1.min(h2)..=h1.max(h2) {
                out.extend(class_combos(r, r, k1));
            }
        } else if h1 == h2 {
            for r in l1.min(l2)..=l1.max(l2) {
                out.extend(class_combos(h1, r, k1));
            }
        } else {
            return Err(ComboRangeError::Span(t.into()));
        }
        return Ok(out);
    }
    let (hi, lo, kind) = class(t)?;
    Ok(class_combos(hi, lo, kind))
}

/// The 169 hand classes in 13x13 grid order (AA AKs .. A2s / AKo KK .. / .. 22).
pub fn grid_class_name(row: usize, col: usize) -> String {
    let (r1, r2) = (12 - row, 12 - col);
    let (a, b) = (RANKS[r1.max(r2)] as char, RANKS[r1.min(r2)] as char);
    match row.cmp(&col) {
        std::cmp::Ordering::Equal => format!("{a}{b}"),
        std::cmp::Ordering::Less => format!("{a}{b}s"),
        std::cmp::Ordering::Greater => format!("{a}{b}o"),
    }
}

/// Grid index (row * 13 + col) of a combo's class.
pub fn grid_index(c: (Card, Card)) -> usize {
    let (r1, r2) = (
        rank(c.0).max(rank(c.1)) as usize,
        rank(c.0).min(rank(c.1)) as usize,
    );
    let (hi, lo) = (12 - r1, 12 - r2);
    if r1 == r2 {
        hi * 13 + hi
    } else if suit(c.0) == suit(c.1) {
        hi * 13 + lo
    } else {
        lo * 13 + hi
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> f64 {
        ComboRange::parse(s).unwrap().combos()
    }

    #[test]
    fn counts() {
        assert_eq!(n("AA"), 6.0);
        assert_eq!(n("AKs"), 4.0);
        assert_eq!(n("AKo"), 12.0);
        assert_eq!(n("AK"), 16.0);
        assert_eq!(n("TT+"), 30.0);
        assert_eq!(n("ATs+"), 16.0);
        assert_eq!(n("A5s-A2s"), 16.0);
        assert_eq!(n("99-77"), 18.0);
        assert_eq!(n("AhKh,AA:0.5"), 4.0);
        assert_eq!(n("KQo+"), 12.0);
    }

    #[test]
    fn weights_list() {
        let text = vec!["0.5"; NUM_COMBOS].join(" ");
        assert_eq!(ComboRange::parse(&text).unwrap().combos(), 663.0);
    }

    #[test]
    fn grid() {
        assert_eq!(grid_class_name(0, 0), "AA");
        assert_eq!(grid_class_name(0, 1), "AKs");
        assert_eq!(grid_class_name(1, 0), "AKo");
        assert_eq!(grid_class_name(12, 12), "22");
    }
}
