//! The proof, on the host, that every index FGS's kernels form lies inside its buffer. No device checks one: CubeCL's
//! "checked" launch checks nothing on CUDA and SPIR-V, and native Metal has no checked launch (results/no_wgsl_2026-12-24,
//! results/preflop_kernel_bounds_2026-12-24). A backend cannot launch without it: the launches take their numbers from a [`Fits`],
//! which only [`admit`] (the batch, the rounds and the tables that are uploaded) and [`Admitted::fits`] (the buffers as made) give.
//!
//! **Every index** (`cubecl_backend.rs` and `fgs.metal`; both have the same). `element = search * hands + hand`.
//!
//! | buffer | index | bounded by |
//! |---|---|---|
//! | `ix` | `i n + jj`, `n n + i n + jj` | [`shape`]: each search's `(i, jj, kk)` names seats below `n`; the loops walk seats between them and `n` |
//! | `ix` | `2 n n + 13 perm + m`, `2 n n + 78 + search` | `perm` <= 5, `m` < 13; `search` < `searches`, tested first |
//! | `tab` | pair row `+ 0..3`, `TAB_CUM + t`, triple row `+ ix[..]`, `+ 13` | thresholds at most 168 ([`TOP`]) and outcome numbers below 13 ([`shape`]); constants below |
//! | `eq` | `(hand / 32 size + e) 32 + hand % 32` | `hand` < `hands` (tested, or read back from `list`); `e` < `size`: [`shape`], and the largest `e` of one, two and three players all-in (below) |
//! | `thr` | `element`, `ix[..] hands + hand`, `(first + k) hands + hand` | [`shape`]: the calls' and overcalls' numbers are below `searches` |
//! | `avg`, `answer` | `element` | as `thr` |
//! | `list` | `element` (read), `search hands + k` (written) | `k` < `hands`: a counter serves one round and one search, and each hand adds at most one to it. Read only below that count, so never where nothing was written |
//! | `count` | `first + search` | `first = round * searches` |
//! | `out` | `hand n + player` | position < `hands n`, tested first |
//!
//! A double-float number is two words, `2 i` and `2 i + 1`. Every sum and product is 32-bit in the kernels, and [`admit`] bounds each; none goes
//! below 0 (`ix[..] - n`, `slot - n - pairs`, `n - i - jj - 2`: [`shape`]).
//!
//! **Values the kernels compute and index with:**
//! - *Thresholds*, in every round. The first ones are checked. A search proves itself: it starts at a threshold `t` <= 168, goes down to 0 at most, then up
//!   and stops before 169, so its answer is one of these, whatever the numbers it compares (NaN too). `settle`'s average is **clamped** to 168 in the
//!   kernel, so no rounding, fused product or NaN of a device gets through; [`rounds_settle`] shows the clamp never changes a right answer. So
//!   nothing has to be read back between rounds.
//! - *`list`'s hands*: the kernel wrote its own `pos % hands` there. *Counters*: compared, never an index without that test.
//!
//! Threads past the last element (the grid is rounded up) test their position before any other buffer read; CubeCL's `&&` does not evaluate its right side when
//! the left one is false.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::*;

/// The largest threshold: a table row past it is outside.
pub(super) const TOP: u32 = N as u32 - 1;

const fn pair_row(a: u32, b: u32) -> u32 {
    4 * (a * (a + 1) / 2 + b)
}
const fn triple_row(x: u32, y: u32, w: u32) -> u32 {
    TAB_TRIPLE + 14 * (x * (x + 1) * (x + 2) / 6 + y * (y + 1) / 2 + w)
}
const _: () = {
    assert!(pair_row(TOP, TOP) + 3 < TAB_CUM);
    assert!(TAB_CUM + TOP < TAB_TRIPLE);
    assert!(triple_row(TOP, TOP, TOP) + 13 < TABLE_LEN as u32);
    // A double-float's second word.
    assert!(2 * TABLE_LEN < u32::MAX as usize);
};

/// The most groups of 64 threads side by side (CubeCL's grid).
const GRID: usize = 65_535;

fn bad<T>(what: String) -> Result<T, Error> {
    Err(err!("the FGS kernel's bounds: {what}"))
}

/// Words of each buffer of a batch's launches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Buffers {
    pub ix: usize,
    pub tab: usize,
    pub eq: usize,
    pub thr: usize,
    pub avg: usize,
    pub answer: usize,
    pub list: usize,
    pub count: usize,
    pub out: usize,
}

/// The index table of a [`Shape`], for the reads the searches make: its fields are public, and one that was not made by
/// [`Shape::new`] is judged by what it holds.
fn shape(s: &Shape) -> Result<(), Error> {
    let n = s.n;
    if !(2..=15).contains(&n) {
        return bad(format!("{n} players"));
    }
    let (pairs, triples) = (n * (n - 1) / 2, n * (n - 1) * (n - 2) / 6);
    let searches = n + pairs + triples;
    if (s.pairs, s.searches) != (pairs, searches) {
        return bad(format!(
            "{n} players with {} calls, {} searches",
            s.pairs, s.searches
        ));
    }
    // One past the largest end number of one player all-in, of two (3 outcomes each) and of three (13).
    let one = (n - 1) * n + (n - 1) + 1;
    let two = (n + 3 * (pairs - 1)) * n + (n - 1) * 3 + 2 + 1;
    let three = match triples {
        0 => 0,
        t => (n + 3 * pairs + 13 * (t - 1)) * n + (n - 1) * 13 + 12 + 1,
    };
    let most = one.max(two).max(three);
    if s.size != most {
        return bad(format!("{} end equities of {most}", s.size));
    }
    let defs = 2 * n * n + 78;
    if s.ix.len() != defs + searches {
        return bad(format!("an index table of {} words", s.ix.len()));
    }
    if let Some(at) = s.ix[2 * n * n..defs].iter().position(|&m| m >= 13) {
        return bad(format!("outcome order {at} is past the table's row"));
    }
    // Every call `(i, jj)` and what follows it: also those the loops reach from another search.
    for i in 0..n {
        for jj in 0..n - i - 1 {
            let call = s.ix[i * n + jj] as usize;
            if !(n..n + pairs).contains(&call) {
                return bad(format!("the call ({i}, {jj}) is search {call}"));
            }
            let after = n - i - jj - 2;
            let first = s.ix[n * n + i * n + jj] as usize;
            if after > 0 && (first < n + pairs || first + after > searches) {
                return bad(format!(
                    "the overcalls after ({i}, {jj}) are searches {first} + {after} of {searches}"
                ));
            }
        }
    }
    for (search, &def) in s.ix[defs..].iter().enumerate() {
        let field = |shift: u32| ((def >> shift) & 15) as usize;
        let (kind, i, jj, kk) = (def & 3, field(2), field(6), field(10));
        let inside = def >> 14 == 0
            && match kind {
                0 => i < n && jj == 0 && kk == 0,
                1 => i + jj + 1 < n && kk == 0,
                2 => i + jj + kk + 2 < n,
                _ => false,
            };
        if !inside {
            return bad(format!(
                "search {search} is of kind {kind} at ({i}, {jj}, {kk}) with {n} players"
            ));
        }
    }
    Ok(())
}

/// The averages of the rounds round to a threshold: `settle`'s clamp to [`TOP`] then never changes one. The largest average there can be,
/// followed round by round with every operation rounded up twice: it has to stay under 168.5.
fn rounds_settle(rounds: &[Round]) -> Result<(), Error> {
    let up = |x: f32| x.next_up().next_up();
    let mut most = TOP as f32;
    for (k, r) in rounds.iter().enumerate() {
        let weight = |x: f32| (0.0..=1.0).contains(&x);
        if !weight(r.step) || !weight(r.keep) {
            return bad(format!("round {k}: weights {} and {}", r.step, r.keep));
        }
        most = up(up(TOP as f32 * r.step) + up(most * r.keep)).max(TOP as f32);
        if most >= TOP as f32 + 0.5 {
            return bad(format!(
                "round {k}: weights {} and {} let an average reach {most}",
                r.step, r.keep
            ));
        }
    }
    Ok(())
}

/// Everything about a batch but the buffers: `tables`, `batch` and `rounds` are what the backend uploads.
pub(super) fn admit(tables: &Tables, batch: &Batch, rounds: &[Round]) -> Result<Admitted, Error> {
    let s = batch.shape;
    shape(s)?;
    rounds_settle(rounds)?;
    if tables.pair.data.len() != TAB_CUM as usize
        || tables.pair.cumulative.len() != N
        || tables.triple.data.len() != TABLE_LEN - TAB_TRIPLE as usize
    {
        return bad("the range tables have the wrong size".into());
    }
    let (lanes, groups) = (LANES as usize, batch.groups.len());
    for (k, g) in batch.groups.iter().enumerate() {
        // Hand `h` is lane `h % 32` of group `h / 32`: every group but the last is full.
        let full = if k + 1 == groups {
            (1..=lanes).contains(&g.lanes)
        } else {
            g.lanes == lanes
        };
        if !full || g.eq.len() != s.size * lanes || g.thr.len() != s.searches * lanes {
            return bad(format!(
                "group {k} of {groups}: {} hands, {} equities, {} thresholds",
                g.lanes,
                g.eq.len(),
                g.thr.len()
            ));
        }
        let wrong = |&w: &u32| w & 255 > TOP || w & !(255 | FIXED) != 0;
        if let Some(at) = g.thr.iter().position(wrong) {
            return bad(format!(
                "group {k}: search {} starts at threshold word {:#x}",
                at / lanes,
                g.thr[at]
            ));
        }
    }
    let hands = batch.hands();
    if hands == 0 {
        return bad("no hands".into());
    }
    // The 32-bit numbers of the kernels: positions (also of the threads past the last element: fewer than one more row of the
    // grid), and the doubled indices of the numbers.
    let grid = |elements: usize| {
        let groups = elements.div_ceil(64);
        let rows = groups.div_ceil(GRID);
        (rows <= GRID).then(|| groups.div_ceil(rows) * rows * 64)
    };
    let need = Buffers {
        ix: s.ix.len(),
        tab: 2 * TABLE_LEN,
        eq: 2 * groups * s.size * lanes,
        thr: s.searches * hands,
        avg: s.searches * hands,
        answer: s.searches * hands,
        list: s.searches * hands,
        count: s.searches * rounds.len(),
        out: 2 * hands * s.n,
    };
    let positions = [grid(need.thr), grid(hands * s.n)];
    if positions
        .into_iter()
        .chain([Some(need.eq), Some(need.count), Some(need.out)])
        .any(|x| x.is_none_or(|x| x > u32::MAX as usize))
    {
        return bad(format!("{hands} hands of {} players: past 32 bits", s.n));
    }
    Ok(Admitted {
        need,
        go: Fits {
            n: s.n as u32,
            pairs: s.pairs as u32,
            size: s.size as u32,
            searches: s.searches as u32,
            hands: hands as u32,
            _proven: (),
        },
    })
}

/// A batch that may go once its buffers are known to be long enough.
#[derive(Debug)]
pub(super) struct Admitted {
    /// What the kernels read and write, in words.
    pub need: Buffers,
    go: Fits,
}

impl Admitted {
    /// The last step, on the lengths of the buffers as they were made.
    pub fn fits(self, have: &Buffers) -> Result<Fits, Error> {
        let n = &self.need;
        for (what, need, have) in [
            ("ix", n.ix, have.ix),
            ("tab", n.tab, have.tab),
            ("eq", n.eq, have.eq),
            ("thr", n.thr, have.thr),
            ("avg", n.avg, have.avg),
            ("answer", n.answer, have.answer),
            ("list", n.list, have.list),
            ("count", n.count, have.count),
            ("out", n.out, have.out),
        ] {
            if have < need {
                return bad(format!("the buffer `{what}` has {have} words of {need}"));
            }
        }
        Ok(self.go)
    }
}

/// The sizes of a batch that is proven: a backend launches with these.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fits {
    pub n: u32,
    pub pairs: u32,
    pub size: u32,
    pub searches: u32,
    pub hands: u32,
    /// Private: only this module can make one.
    _proven: (),
}

#[cfg(test)]
mod tests;
