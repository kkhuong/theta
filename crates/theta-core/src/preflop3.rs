//! Three-way preflop all-in results between hand classes.
//!
//! Ported from the unobfuscated `HandEval3Way` and `EvalResultHandler`
//! classes of HRC's preflop data plugin. The table (`3wh.dat`, 85 MB) stores
//! 13 numbers for every unordered triple of hand classes: how often each of
//! the 13 possible showdown outcomes occurs (see
//! [`crate::betting::OUTCOMES_3WAY`]). Their sum is the probability of the
//! three classes being dealt together, so card removal is built in.
//!
//! theta keeps it as exact counts (`3wh.tdat`, 24 MB, [`crate::native::equity`]), built into the
//! program; `$THETA_DATA_DIR` or this crate's `data/` may hold `3wh.tdat` or HRC's `3wh.dat`
//! instead. It is read on first use.

use std::sync::OnceLock;

pub const OUTCOMES: usize = 13;

// How the 13 outcomes are renumbered when the three players are reordered.
const P123: [usize; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const P132: [usize; 13] = [0, 2, 1, 3, 5, 4, 7, 6, 9, 8, 10, 12, 11];
const P213: [usize; 13] = [0, 1, 10, 6, 8, 11, 3, 7, 4, 12, 2, 5, 9];
const P231: [usize; 13] = [0, 2, 10, 7, 9, 12, 3, 6, 5, 11, 1, 4, 8];
const P312: [usize; 13] = [0, 10, 1, 6, 11, 8, 7, 3, 12, 4, 2, 9, 5];
const P321: [usize; 13] = [0, 10, 2, 7, 12, 9, 6, 3, 11, 5, 1, 8, 4];

/// The six renumberings by number, for [`sorted_id`].
pub const PERMS: [[usize; 13]; 6] = [P123, P132, P213, P231, P312, P321];

/// [`sorted`] with the renumbering given by its number in [`PERMS`], so that a caller can pick
/// code specialised to each renumbering (constant offsets instead of a table of them).
#[inline]
pub fn sorted_id(h1: usize, h2: usize, h3: usize) -> ([usize; 3], usize) {
    if h1 >= h2 {
        if h2 >= h3 {
            ([h1, h2, h3], 0)
        } else if h1 >= h3 {
            ([h1, h3, h2], 1)
        } else {
            ([h3, h1, h2], 4)
        }
    } else if h2 < h3 {
        ([h3, h2, h1], 5)
    } else if h1 < h3 {
        ([h2, h3, h1], 3)
    } else {
        ([h2, h1, h3], 2)
    }
}

/// Seat orders used by the solver when it reorders a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    P123,
    P132,
    P213,
    P312,
}

impl Order {
    pub fn map(self) -> &'static [usize; 13] {
        match self {
            Order::P123 => &P123,
            Order::P132 => &P132,
            Order::P213 => &P213,
            Order::P312 => &P312,
        }
    }
}

pub struct Table {
    results: Vec<f64>,
}

/// The three indices in descending order, and how the 13 outcomes are
/// renumbered between that order and the given one
/// (`EvalResultHandler.getPermutation`).
#[inline]
pub fn sorted(h1: usize, h2: usize, h3: usize) -> ([usize; 3], &'static [usize; 13]) {
    if h1 >= h2 {
        if h2 >= h3 {
            ([h1, h2, h3], &P123)
        } else if h1 >= h3 {
            ([h1, h3, h2], &P132)
        } else {
            ([h3, h1, h2], &P312)
        }
    } else if h2 < h3 {
        ([h3, h2, h1], &P321)
    } else if h1 < h3 {
        ([h2, h3, h1], &P231)
    } else {
        ([h2, h1, h3], &P213)
    }
}

/// Offset of the block of triples whose largest class is `h`.
#[inline]
fn block(h: usize) -> usize {
    // 13 * sum_{i<h} (i+1)(i+2)/2
    OUTCOMES * h * (h + 1) * (h + 2) / 6
}

#[inline]
fn pair(hi: usize, lo: usize) -> usize {
    (hi * (hi + 1) / 2 + lo) * OUTCOMES
}

impl Table {
    /// Table position of a triple and the outcome renumbering for its seat order.
    #[inline]
    fn locate(h1: usize, h2: usize, h3: usize) -> (usize, &'static [usize; 13]) {
        let ([a, b, c], perm) = sorted(h1, h2, h3);
        (block(a) + pair(b, c), perm)
    }

    /// Outcome frequencies with the players seated as `(h1, h2, h3)`.
    pub fn results(&self, h1: usize, h2: usize, h3: usize) -> [f64; 13] {
        let (idx, perm) = Self::locate(h1, h2, h3);
        std::array::from_fn(|i| self.results[idx + perm[i]])
    }

    /// The 13 stored numbers of a triple (in its sorted order) and the renumbering for the seat
    /// order given: `results(h1, h2, h3)[i] == row[perm[i]]`.
    #[inline]
    pub fn row(&self, h1: usize, h2: usize, h3: usize) -> (&[f64], &'static [usize; 13]) {
        let (idx, perm) = Self::locate(h1, h2, h3);
        (&self.results[idx..idx + OUTCOMES], perm)
    }

    /// [`Self::row`] with the renumbering by its number in [`PERMS`].
    #[inline]
    pub fn row_id(&self, h1: usize, h2: usize, h3: usize) -> (&[f64; 13], usize) {
        let ([a, b, c], id) = sorted_id(h1, h2, h3);
        let idx = block(a) + pair(b, c);
        (self.results[idx..idx + OUTCOMES].try_into().unwrap(), id)
    }

    /// Probability that the three classes are dealt together.
    pub fn frequency(&self, h1: usize, h2: usize, h3: usize) -> f64 {
        let (idx, _) = Self::locate(h1, h2, h3);
        self.results[idx..idx + OUTCOMES].iter().sum()
    }

    /// `out[i] += weight * results(h1, h2, h3)[i]`.
    #[inline]
    pub fn add_results(&self, h1: usize, h2: usize, h3: usize, out: &mut [f64; 13], weight: f64) {
        if weight != 0.0 {
            let (idx, perm) = Self::locate(h1, h2, h3);
            let r = &self.results[idx..idx + OUTCOMES];
            for i in 0..OUTCOMES {
                out[i] += weight * r[perm[i]];
            }
        }
    }
}

/// The table in one of two forms: `hrc` for HRC's own doubles, else theta's `count / total`
/// (see [`crate::native::equity`]). Looked for in each data directory as theta's `3wh.tdat`, then
/// HRC's `3wh.dat`; then the theta file built into the program.
pub(crate) fn load(hrc: bool) -> Result<Table, String> {
    let dirs = crate::native::data_dirs();
    let expected = block(crate::hands::NUM_CLASSES);
    let checked = |results: Vec<f64>, what: &str| {
        if results.len() == expected {
            Ok(Table { results })
        } else {
            Err(format!("{what} has {} entries, expected {expected}", results.len()))
        }
    };
    let counts = |bytes: &[u8], what: &str| {
        crate::native::equity::table_doubles(bytes, hrc).map_err(|e| format!("{what}: {e}")).and_then(|d| checked(d, what))
    };
    for dir in &dirs {
        let path = dir.join("3wh.tdat");
        if let Ok(bytes) = std::fs::read(&path) {
            return counts(&bytes, &path.display().to_string());
        }
        let path = dir.join("3wh.dat");
        if let Ok(bytes) = std::fs::read(&path) {
            if bytes.len() != expected * 8 {
                return Err(format!("{} has {} bytes, expected {}", path.display(), bytes.len(), expected * 8));
            }
            let what = path.display().to_string();
            if hrc {
                return checked(bytes.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect(), &what);
            }
            let c = crate::native::equity::Counts::from_hrc(&bytes).map_err(|e| format!("{what}: {e}"))?;
            return checked(c.doubles(false), &what);
        }
    }
    if let Some(bytes) = crate::embedded::THREE_WAY {
        return counts(bytes, "the 3wh.tdat built into the program");
    }
    Err(format!(
        "3wh.tdat or 3wh.dat not found (looked in {}); set THETA_DATA_DIR to the directory that holds it",
        dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")
    ))
}

/// The three-way table, loaded on first use: HRC's numbers in HRC mode ([`crate::compat`]), theta's
/// own otherwise. The two differ by one unit in the last place in 42% of the entries.
pub fn table() -> Result<&'static Table, String> {
    let hrc = crate::compat::hrc();
    TABLES[usize::from(hrc)].get_or_init(|| load(hrc)).as_ref().map_err(Clone::clone)
}

static TABLES: [OnceLock<Result<Table, String>>; 2] = [OnceLock::new(), OnceLock::new()];

/// Bytes of the three-way table, 0 while it is not loaded.
pub fn loaded_bytes() -> usize {
    TABLES
        .iter()
        .map(|t| match t.get() {
            Some(Ok(table)) => table.results.capacity() * std::mem::size_of::<f64>(),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;

    #[test]
    fn sorted_id_is_sorted() {
        for a in 0..6 {
            for b in 0..6 {
                for c in 0..6 {
                    let (s, map) = sorted(a, b, c);
                    let (t, id) = sorted_id(a, b, c);
                    assert_eq!(s, t);
                    assert_eq!(map, &PERMS[id]);
                }
            }
        }
    }

    #[test]
    fn frequencies_and_symmetry() {
        let Ok(t) = table() else {
            eprintln!("3wh.dat not available; skipping");
            return;
        };
        let (aa, kk, qq) = (class_index("AA").unwrap(), class_index("KK").unwrap(), class_index("QQ").unwrap());
        // AA cannot be dealt to three players.
        assert_eq!(t.frequency(aa, aa, aa), 0.0);
        // All triples together are every possible deal.
        let mut total = 0.0;
        for a in 0..169 {
            for b in 0..169 {
                for c in 0..169 {
                    total += t.frequency(a, b, c);
                }
            }
        }
        assert!((total - 1.0).abs() < 1e-9, "{total}");
        // Reordering the players reorders the outcomes: outcome 4 is "first
        // player wins, second is runner-up" and outcome 12 the reverse.
        let r = t.results(aa, kk, qq);
        let s = t.results(qq, kk, aa);
        assert_eq!(r[4], s[12]);
        assert!(r[4] > r[12]);
        assert_eq!(t.results(kk, aa, qq)[8], r[4]);
    }
}
