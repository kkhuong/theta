//! Terminal evaluation with exact card removal.
//!
//! For the traverser `i` with hand `h`, the counterfactual value at a terminal is
//!
//! ```text
//! cfv(h) = sum over opponents' hands (b, c, ...) pairwise disjoint and disjoint from h
//!          of reach_j(b) * reach_k(c) * ... * u_i(order of h, b, c, ...)
//! ```
//!
//! where `u_i` depends only on the weak order of the hands of the players still in (who beats whom).
//! Three evaluators:
//!
//! - `brute`: the sum as written, any number of players: O(n^(N-1)) per hand. Tests and 4-way spots.
//! - `fast` (2 or 3 players): when `u_i` depends only on how `h` compares with each opponent (always
//!   true for chip EV, with side pots and rake: a player's winnings only depend on the pots they win),
//!   the value is `sum_{a,c} U[a][c] * mass(b in a, c in c)` over the classes (weaker, tied, stronger
//!   than h) of the opponents' disjoint hands avoiding h. By inclusion-exclusion over shared cards, all
//!   of it but the opponents' hands that touch h comes from per-card masses kept up to date in one sweep
//!   in strength order (`sweep_u`), so a hand costs O(1) plus its ~4 (n_j + n_k) / 47 touching hands.
//!   When only one opponent's comparison matters (the other folded; the traverser folded), `two_way`:
//!   O(1) plus ~4 n_d / 47 per hand. Since 2026-12-16; the kernel before is `reference.rs`.
//! - `semi` (3 players in, any payoff: ICM, bounties, FGS): the `sweep_u` value for the payoff with
//!   b < c, plus the masses of ordered pairs (b > c, b = c) that correct it, from one merged sweep of
//!   the two opponents (`PairSweep`); the traverser folded: `folded_showdown`, the same way.
//! - `general` (3 players): any `u_i` (ICM, bounties: who busts whom changes everyone's value). For each
//!   pair (h, b), the third player's mass in each strength interval relative to h and b, avoiding the
//!   four cards, comes from the same prefix tables (inclusion-exclusion over 4 cards and their 6 pairs):
//!   O(n^2) per terminal.

use crate::multiway::payoff::code_of;

/// The kernel before 2026-12-16, for the tests and benchmarks that compare with it.
#[cfg(any(test, feature = "reference"))]
mod reference;

/// Everything a terminal evaluation needs.
pub struct Terminal<'a> {
    pub trav: usize,
    /// Combo index of every hand, per player.
    pub hands: &'a [Vec<u16>],
    /// Strength (dense rank, bigger wins) of every combo on this river; all 0 for a fold.
    pub strength: &'a [u16],
    pub n_strength: usize,
    /// Reach per player over its hands (the traverser's is not read).
    pub reach: &'a [&'a [f32]],
    /// `[code * n + player]` payoff table (see `payoff`).
    pub table: &'a [f32],
    pub folded: &'a [bool],
    /// Cards on the board (bit mask).
    pub board: u64,
    /// Each player's hands sorted by strength on this river (None: sorted here).
    pub order: Option<&'a [Vec<u32>]>,
}

/// Per-thread buffers of `two_way`, `heads_up` and `sweep_u` (no allocation per terminal); one struct for the three
/// since refactor phase 6 (they were `Scratch` and `SweepScratch`, with the same reach vectors twice). Each caller
/// takes it from `SCRATCH`, leaves `rj` / `rk` / `wt` zero again where it wrote them and puts it back; the dead rows
/// are reset (`len`) by whoever fills them.
struct Scratch {
    /// Reach by combo of the first and second opponent (`two_way`: the live one `l` and the dead one `d`).
    rj: Vec<f64>,
    rk: Vec<f64>,
    /// Live hands (indices) in strength order: the opponents' and the traverser's.
    tj: Vec<u32>,
    tk: Vec<u32>,
    ti: Vec<u32>,
    /// Hands by card: `sweep_u`'s j and k; `two_way`'s dead opponent is `jrow`.
    jrow: Box<DeadRows>,
    krow: Box<DeadRows>,
    /// `two_way`: per entry of `jrow`, the live opponent's reach and strength of the same combo.
    same: Box<SameCombo>,
    /// `sweep_u`: per entry of `jrow` (`krow`), the other opponent's reach of the same combo and its strength.
    jsame: Box<SameCombo>,
    ksame: Box<SameCombo>,
    /// `two_way`: per live hand (by combo) its reach times the dead player's mass touching it.
    wt: Vec<f64>,
}

impl Scratch {
    fn new() -> Scratch {
        Scratch {
            rj: vec![0.0; 1326],
            rk: vec![0.0; 1326],
            tj: vec![],
            tk: vec![],
            ti: vec![],
            jrow: DeadRows::new(),
            krow: DeadRows::new(),
            same: Box::new(SameCombo { r: [[0.0; 52]; 52], s: [[0; 52]; 52] }),
            jsame: Box::new(SameCombo { r: [[0.0; 52]; 52], s: [[0; 52]; 52] }),
            ksame: Box::new(SameCombo { r: [[0.0; 52]; 52], s: [[0; 52]; 52] }),
            wt: vec![0.0; 1326],
        }
    }
}

/// `two_way`: per card c, the other card y and the reach of every hand {c, y} of the dead opponent with
/// reach (`len[c]` of them).
struct DeadRows {
    len: [u8; 52],
    y: [[u8; 52]; 52],
    /// Reaches are f32 in the solver: stored as they are (exact), summed in f64.
    r: [[f32; 52]; 52],
}

impl DeadRows {
    fn new() -> Box<DeadRows> {
        Box::new(DeadRows { len: [0; 52], y: [[0; 52]; 52], r: [[0.0; 52]; 52] })
    }
}

/// `two_way`: per entry of the dead opponent's rows, the live opponent's reach and the strength of the same combo.
struct SameCombo {
    r: [[f32; 52]; 52],
    s: [[u16; 52]; 52],
}

/// `semi` and `folded_showdown`: one merged sweep of the two opponents j and k in strength order. For
/// j's hands b: k's mass weaker than / tied with / stronger than b avoiding b (`klt`, `keq`, `kgt`).
/// For k's strength groups: j's mass by card weaker than / tied with the group (`rows`); for k's hands c:
/// j's mass weaker / tied / stronger avoiding c (`alt`, `aeq`, `agt`). Per-combo vectors are indexed by
/// combo and valid only for the live hands (reach > 0); `clear` zeroes the reach vectors after use.
struct PairSweep {
    rj: Vec<f64>,
    rk: Vec<f64>,
    klt: Vec<f64>,
    keq: Vec<f64>,
    kgt: Vec<f64>,
    group: Vec<u32>,
    alt: Vec<f64>,
    aeq: Vec<f64>,
    agt: Vec<f64>,
    rows: Vec<[[f64; 53]; 2]>,
    /// j's and k's masses by card (52: all).
    jtot: [f64; 53],
    ktot: [f64; 53],
    /// j's and k's live hands (indices) in strength order; the traverser's hands (`semi`).
    tj: Vec<u32>,
    tk: Vec<u32>,
    ti: Vec<u32>,
    /// k's live hands by card.
    krow: Box<DeadRows>,
    /// `semi`: the separable part per traverser hand.
    sep: Vec<f64>,
}

thread_local! {
    static PAIRS: std::cell::RefCell<Option<Box<PairSweep>>> = const { std::cell::RefCell::new(None) };
}

impl PairSweep {
    fn new() -> PairSweep {
        PairSweep {
            rj: vec![0.0; 1326],
            rk: vec![0.0; 1326],
            klt: vec![0.0; 1326],
            keq: vec![0.0; 1326],
            kgt: vec![0.0; 1326],
            group: vec![0; 1326],
            alt: vec![0.0; 1326],
            aeq: vec![0.0; 1326],
            agt: vec![0.0; 1326],
            rows: vec![],
            jtot: [0.0; 53],
            ktot: [0.0; 53],
            tj: vec![],
            tk: vec![],
            ti: vec![],
            krow: DeadRows::new(),
            sep: vec![],
        }
    }

    fn fill(&mut self, t: &Terminal<'_>, j: usize, k: usize) {
        let cc = combo_cards_table();
        let st = |c: usize| t.strength[c];
        let live = |p: usize, v: &mut Vec<u32>| {
            v.clear();
            let keep = |i: &u32| t.reach[p][*i as usize] != 0.0;
            match t.order {
                Some(o) => v.extend(o[p].iter().copied().filter(keep)),
                None => {
                    v.extend((0..t.hands[p].len() as u32).filter(keep));
                    v.sort_unstable_by_key(|&i| st(t.hands[p][i as usize] as usize));
                }
            }
        };
        live(j, &mut self.tj);
        live(k, &mut self.tk);
        let add = |acc: &mut [f64; 53], c: usize, x: f64| {
            let (a, b) = cc[c];
            acc[a as usize] += x;
            acc[b as usize] += x;
            acc[52] += x;
        };
        let (jh, kh) = (&t.hands[j], &t.hands[k]);
        self.jtot = [0.0; 53];
        let mut ktot = [0f64; 53];
        for &i in &self.tj {
            let c = jh[i as usize] as usize;
            let r = t.reach[j][i as usize] as f64;
            self.rj[c] = r;
            add(&mut self.jtot, c, r);
        }
        self.krow.len = [0; 52];
        for &i in &self.tk {
            let c = kh[i as usize] as usize;
            let r = t.reach[k][i as usize] as f64;
            self.rk[c] = r;
            add(&mut ktot, c, r);
            let (a, b) = cc[c];
            for (x, y) in [(a as usize, b), (b as usize, a)] {
                let n = self.krow.len[x] as usize;
                self.krow.y[x][n] = y;
                self.krow.r[x][n] = r as f32;
                self.krow.len[x] += 1;
            }
        }
        self.ktot = ktot;
        // Merged sweep: jl / kl = mass by card strictly weaker than v; je / ke = at v.
        self.rows.clear();
        let (mut jl, mut kl) = ([0f64; 53], [0f64; 53]);
        let (mut a, mut b) = (0usize, 0usize);
        let (tj, tk) = (&self.tj, &self.tk);
        while a < tj.len() || b < tk.len() {
            let sa = if a < tj.len() { st(jh[tj[a] as usize] as usize) } else { u16::MAX };
            let sb = if b < tk.len() { st(kh[tk[b] as usize] as usize) } else { u16::MAX };
            let v = sa.min(sb);
            let (mut a1, mut b1) = (a, b);
            let (mut je, mut ke) = ([0f64; 53], [0f64; 53]);
            while a1 < tj.len() && st(jh[tj[a1] as usize] as usize) == v {
                let c = jh[tj[a1] as usize] as usize;
                add(&mut je, c, self.rj[c]);
                a1 += 1;
            }
            while b1 < tk.len() && st(kh[tk[b1] as usize] as usize) == v {
                let c = kh[tk[b1] as usize] as usize;
                add(&mut ke, c, self.rk[c]);
                b1 += 1;
            }
            for &i in &tj[a..a1] {
                let c = jh[i as usize] as usize;
                let (c1, c2) = cc[c];
                let (c1, c2) = (c1 as usize, c2 as usize);
                let above = |y: usize| ktot[y] - kl[y] - ke[y];
                self.klt[c] = kl[52] - kl[c1] - kl[c2];
                self.keq[c] = ke[52] - ke[c1] - ke[c2] + self.rk[c];
                self.kgt[c] = above(52) - above(c1) - above(c2);
            }
            if b1 > b {
                let g = self.rows.len() as u32;
                self.rows.push([jl, je]);
                for &i in &tk[b..b1] {
                    let c = kh[i as usize] as usize;
                    let (c1, c2) = cc[c];
                    let (c1, c2) = (c1 as usize, c2 as usize);
                    let above = |y: usize| self.jtot[y] - jl[y] - je[y];
                    self.group[c] = g;
                    self.alt[c] = jl[52] - jl[c1] - jl[c2];
                    self.aeq[c] = je[52] - je[c1] - je[c2] + self.rj[c];
                    self.agt[c] = above(52) - above(c1) - above(c2);
                }
            }
            for y in 0..53 {
                jl[y] += je[y];
                kl[y] += ke[y];
            }
            a = a1;
            b = b1;
        }
    }

    fn clear(&mut self, t: &Terminal<'_>, j: usize, k: usize) {
        for &c in t.hands[j].iter() {
            self.rj[c as usize] = 0.0;
        }
        for &c in t.hands[k].iter() {
            self.rk[c as usize] = 0.0;
        }
    }
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Option<Box<Scratch>>> = const { std::cell::RefCell::new(None) };
}

/// Values below this fraction of a terminal's scale (largest payoff x the two opponents' total masses)
/// are cancellation noise of the f64 sums (~1e-14 of the scale); they are set to exactly 0, so that a hand
/// whose true value is 0 (every opponent pair blocked) gets 0, as with direct sums. Regret matching sees
/// exact ties there instead of signs of noise.
pub(super) const SNAP: f64 = 1e-12;

fn snap(v: f64, tol: f64) -> f64 {
    if v.abs() <= tol {
        0.0
    } else {
        v
    }
}

/// The traverser's opponents (at most 3; no allocation per terminal).
struct Opponents {
    p: [usize; 3],
    n: usize,
}

impl std::ops::Deref for Opponents {
    type Target = [usize];
    fn deref(&self) -> &[usize] {
        &self.p[..self.n]
    }
}

/// The kernel a terminal runs (`Terminal::route`), with what it needs from the payoff table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Route {
    Brute,
    /// Four players, chip EV (`four`).
    Four,
    /// Two players (`heads_up`).
    HeadsUp,
    /// One opponent's comparison matters (`two_way`): the live opponent, the other, the payoff by class.
    TwoWay { l: u8, d: u8, om: [f64; 3] },
    /// Three players in, chip EV (`sweep_u`): the two opponents and the payoff by their classes.
    Sweep { j: u8, k: u8, u: [[f64; 3]; 3] },
    /// Three players in, any payoff (`semi`): the two opponents and its weights (`semi_weights`).
    Semi { j: u8, k: u8, w: SemiWeights },
    /// The traverser folded, the two opponents in, any payoff (`folded_showdown`): the opponents, and the payoff when
    /// j wins, at a tie, when k wins.
    Folded { j: u8, k: u8, u: [f64; 3] },
    /// Three players, any payoff (`general`).
    General,
}

/// `semi`'s payoffs: the separable part's by class (`sweep_u`), and the weights of the masses of ordered pairs: b > c
/// and b = c both weaker than h (`lg`, `le`), and all (`ag`, `ae`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemiWeights {
    pub ub: [[f64; 3]; 3],
    pub lg: f64,
    pub le: f64,
    pub ag: f64,
    pub ae: f64,
}

impl SemiWeights {
    /// The largest payoff (the scale of `snap`).
    pub(super) fn max(&self) -> f64 {
        self.ub.iter().flatten().chain(&[self.lg, self.le, self.ag, self.ae]).fold(0f64, |m, x| m.max(x.abs()))
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Fast,
    General,
    Brute,
}

pub fn combo_table() -> &'static [[u16; 52]; 52] {
    static T: std::sync::OnceLock<Box<[[u16; 52]; 52]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([[u16::MAX; 52]; 52]);
        for a in 0..52u8 {
            for b in 0..52u8 {
                if a != b {
                    t[a as usize][b as usize] = crate::cards::combo_index(a, b) as u16;
                }
            }
        }
        t
    })
}

pub fn combo_cards_table() -> &'static [(u8, u8); 1326] {
    static T: std::sync::OnceLock<Box<[(u8, u8); 1326]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([(0u8, 0u8); 1326]);
        for (i, x) in t.iter_mut().enumerate() {
            *x = crate::cards::combo_cards(i);
        }
        t
    })
}

/// `two_way`'s per-hand value (see `two_way`), generic over a constant payoff (`FLAT`: folds and the folded traverser
/// under chip EV, no classes needed) so that each of `two_way`'s two loops gets its own copy without a per-entry test.
struct TwoWayRows<'a> {
    ad: &'a [f64; 53],
    rd: &'a [f64],
    rl: &'a [f64],
    wt: &'a [f64],
    dead: &'a DeadRows,
    same: &'a SameCombo,
    strength: &'a [u16],
    om: [f64; 3],
    tol: f64,
}

impl TwoWayRows<'_> {
    #[inline(always)]
    fn value<const FLAT: bool>(&self, ch: usize, s: u16, lm: &[f64; 53], lt: &[f64; 53]) -> f64 {
        let cc = combo_cards_table();
        let ct = combo_table();
        let (ad, rd, rl, wt, dead, same, om) = (self.ad, self.rd, self.rl, self.wt, self.dead, self.same, self.om);
        let cls = |x: u16, s: u16| if x < s { 0usize } else if x == s { 1 } else { 2 };
        let (h1, h2) = cc[ch];
        let (h1, h2) = (h1 as usize, h2 as usize);
        let kh = ad[52] - ad[h1] - ad[h2] + rd[ch];
        // h itself is tied with h.
        let m = lm[52] - lm[h1] - lm[h2] + om[1] * rl[ch];
        let t = lt[52] - lt[h1] - lt[h2] + om[1] * wt[ch];
        let mut v = kh * m - t;
        // d's hands c = {hi, y}, y not in h: l's {y, hi} = c (stored with the row) and {y, ho}.
        for (hi, ho) in [(h1, h2), (h2, h1)] {
            let n = dead.len[hi] as usize;
            for i in 0..n {
                let y = dead.y[hi][i] as usize;
                if y == ho {
                    continue;
                }
                let q = ct[y][ho] as usize;
                let rs = same.r[hi][i] as f64;
                let own = if FLAT { om[2] * rs } else { om[cls(same.s[hi][i], s)] * rs };
                let other = if FLAT { om[2] * rl[q] } else { om[cls(self.strength[q], s)] * rl[q] };
                v += dead.r[hi][i] as f64 * (lm[y] - own - other);
            }
        }
        snap(v, self.tol)
    }
}

impl Terminal<'_> {
    fn n(&self) -> usize {
        self.hands.len()
    }

    fn u(&self, strength: &[Option<u32>]) -> f64 {
        self.table[code_of(strength) * self.n() + self.trav] as f64
    }

    fn opponents(&self) -> Opponents {
        let mut o = Opponents { p: [0; 3], n: 0 };
        for p in (0..self.n()).filter(|&p| p != self.trav) {
            o.p[o.n] = p;
            o.n += 1;
        }
        o
    }

    /// Whether `u_i` depends only on the traverser's comparisons with each opponent (the fast path
    /// applies). Always true with two players.
    pub fn separable(&self) -> bool {
        let n = self.n();
        if n == 2 {
            return true;
        }
        if n != 3 {
            return false;
        }
        let opp = self.opponents();
        let me = if self.folded[self.trav] { None } else { Some(2u32) };
        // Opponent classes: weaker {0, 1}, tie {2}, stronger {3, 4}.
        let class: [&[u32]; 3] = [&[0, 1], &[2], &[3, 4]];
        for x in 0..3 {
            for y in 0..3 {
                let mut first = None;
                for &sb in class[x] {
                    for &sc in class[y] {
                        let mut s = [None; 3];
                        s[self.trav] = me;
                        s[opp[0]] = (!self.folded[opp[0]]).then_some(sb);
                        s[opp[1]] = (!self.folded[opp[1]]).then_some(sc);
                        let v = self.u(&s);
                        match first {
                            None => first = Some(v),
                            Some(f) => {
                                if f != v {
                                    return false;
                                }
                            }
                        }
                    }
                }
            }
        }
        true
    }

    pub fn eval(&self, kind: Kind, out: &mut [f32]) {
        self.eval_routed(&self.route(kind), out);
    }

    /// The kernel `eval` runs for this terminal. It depends only on the payoff table, the folds, the traverser and
    /// `kind`, not on the reaches, so the solver works it out once per (payoff table, traverser) when the game is
    /// built (`solver::Ctx::routes`) instead of at every evaluation (results/3way_speed_2026-12-21: the separability
    /// test and the payoff cells were ~45 payoff-code lookups per terminal).
    pub fn route(&self, kind: Kind) -> Route {
        match kind {
            Kind::Brute => Route::Brute,
            Kind::Fast if self.n() == 4 && self.separable4() => Route::Four,
            _ if self.n() > 3 => Route::Brute,
            Kind::Fast if self.separable() => self.fast_route(),
            Kind::Fast if self.n() == 3 && self.folded.iter().all(|f| !f) => self.semi_route(),
            Kind::Fast | Kind::General => {
                if self.n() == 2 {
                    self.fast_route()
                } else {
                    self.folded_route().unwrap_or(Route::General)
                }
            }
        }
    }

    /// Run the kernel `route` names (`route` must be this terminal's `route(kind)`: same table, folds, traverser).
    pub fn eval_routed(&self, route: &Route, out: &mut [f32]) {
        match *route {
            Route::Brute => self.brute(out),
            Route::Four => self.four(out),
            Route::HeadsUp => self.heads_up(out),
            Route::TwoWay { l, d, om } => self.two_way(out, l as usize, d as usize, om),
            Route::Sweep { j, k, u } => self.sweep_u(j as usize, k as usize, &u, |h, v| out[h] = v as f32),
            Route::Semi { j, k, w } => self.semi_weighted(j as usize, k as usize, &w, out),
            Route::Folded { j, k, u } => self.folded_showdown(out, j as usize, k as usize, u),
            Route::General => self.general(out),
        }
    }

    /// `fast`'s choice of kernel (see `fast`).
    fn fast_route(&self) -> Route {
        let opp = self.opponents();
        if opp.len() == 1 {
            return Route::HeadsUp;
        }
        let u = self.payoff_by_class(&opp);
        let at = |x: usize, z: usize| if x < 3 && z < 3 { u[x][z] } else { 0.0 };
        let w: [[f64; 3]; 3] = std::array::from_fn(|x| std::array::from_fn(|z| at(x, z) - at(x + 1, z) - at(x, z + 1) + at(x + 1, z + 1)));
        let col_only = (0..3).all(|x| (0..2).all(|z| w[x][z] == 0.0));
        let row_only = (0..2).all(|x| (0..3).all(|z| w[x][z] == 0.0));
        if col_only {
            return Route::TwoWay { l: opp[0] as u8, d: opp[1] as u8, om: [u[0][2], u[1][2], u[2][2]] };
        }
        if row_only {
            return Route::TwoWay { l: opp[1] as u8, d: opp[0] as u8, om: [u[2][0], u[2][1], u[2][2]] };
        }
        Route::Sweep { j: opp[0] as u8, k: opp[1] as u8, u }
    }

    /// `semi`'s opponents and weights.
    fn semi_route(&self) -> Route {
        let opp = self.opponents();
        let (j, k) = (opp[0], opp[1]);
        let uu = |sh: u32, sb: u32, sc: u32| -> f64 {
            let mut s = [None; 3];
            s[self.trav] = Some(sh);
            s[j] = Some(sb);
            s[k] = Some(sc);
            self.u(&s)
        };
        // Representatives: h = 3; weaker 1 / 2, tie 3, stronger 4 / 5.
        let rep = [1u32, 3, 5];
        let mut ubase = [[0f64; 3]; 3];
        for x in 0..3 {
            for y in 0..3 {
                ubase[x][y] = match (x, y) {
                    (0, 0) => uu(3, 1, 2),
                    (2, 2) => uu(3, 4, 5),
                    _ => uu(3, rep[x], rep[y]),
                };
            }
        }
        let ll = [uu(3, 2, 1) - ubase[0][0], uu(3, 1, 1) - ubase[0][0]]; // b > c, b = c
        let ww = [uu(3, 5, 4) - ubase[2][2], uu(3, 4, 4) - ubase[2][2]];
        // v = sum U M + ll . LL + ww . (ALL - LL - between): the between cells' payoffs absorb -ww.
        let mut ub = ubase;
        ub[2][0] -= ww[0];
        ub[2][1] -= ww[0];
        ub[1][0] -= ww[0];
        ub[1][1] -= ww[1];
        let w = SemiWeights { ub, lg: ll[0] - ww[0], le: ll[1] - ww[1], ag: ww[0], ae: ww[1] };
        Route::Semi { j: j as u8, k: k as u8, w }
    }

    /// `folded_showdown`'s opponents and payoffs by the order of j's hand against k's, when it applies.
    fn folded_route(&self) -> Option<Route> {
        let opp = self.opponents();
        if self.n() != 3 || !self.folded[self.trav] || opp.iter().any(|&p| self.folded[p]) {
            return None;
        }
        let u = |sb: u32, sc: u32| {
            let mut s = [None; 3];
            s[opp[0]] = Some(sb);
            s[opp[1]] = Some(sc);
            self.u(&s)
        };
        Some(Route::Folded { j: opp[0] as u8, k: opp[1] as u8, u: [u(2, 1), u(2, 2), u(1, 2)] })
    }

    /// Brute force over all opponents' hands.
    pub fn brute(&self, out: &mut [f32]) {
        let n = self.n();
        let cc = combo_cards_table();
        let opp = self.opponents();
        for (h, o) in out.iter_mut().enumerate() {
            let ch = self.hands[self.trav][h] as usize;
            let (a, b) = cc[ch];
            let used = 1u64 << a | 1u64 << b;
            let mut s = vec![None; n];
            if !self.folded[self.trav] {
                s[self.trav] = Some(self.strength[ch] as u32);
            }
            *o = self.brute_rec(&opp, 0, used, &mut s) as f32;
        }
    }

    fn brute_rec(&self, opp: &[usize], k: usize, used: u64, s: &mut Vec<Option<u32>>) -> f64 {
        if k == opp.len() {
            return self.u(s);
        }
        let p = opp[k];
        let cc = combo_cards_table();
        let mut total = 0.0;
        for (i, &c) in self.hands[p].iter().enumerate() {
            let r = self.reach[p][i];
            if r == 0.0 {
                continue;
            }
            let (a, b) = cc[c as usize];
            let m = 1u64 << a | 1u64 << b;
            if used & m != 0 {
                continue;
            }
            s[p] = if self.folded[p] { None } else { Some(self.strength[c as usize] as u32) };
            total += r as f64 * self.brute_rec(opp, k + 1, used | m, s);
        }
        s[p] = None;
        total
    }

    /// Prefix table over strength x card: `[t * 53 + y]` = reach of hands weaker than strength `t`
    /// holding card y (y = 52: all of them).
    fn prefix(&self, weight: impl Iterator<Item = (u16, f64)>) -> Vec<f64> {
        let ns = self.n_strength;
        let cc = combo_cards_table();
        let mut t = vec![0f64; (ns + 1) * 53];
        for (c, w) in weight {
            if w == 0.0 {
                continue;
            }
            let s = self.strength[c as usize] as usize + 1;
            let (a, b) = cc[c as usize];
            t[s * 53 + a as usize] += w;
            t[s * 53 + b as usize] += w;
            t[s * 53 + 52] += w;
        }
        for s in 1..=ns {
            let (lo, hi) = t.split_at_mut(s * 53);
            for (x, y) in hi[..53].iter_mut().zip(&lo[(s - 1) * 53..]) {
                *x += y;
            }
        }
        t
    }

    fn scatter(&self, p: usize) -> Vec<f64> {
        let mut v = vec![0f64; 1326];
        for (i, &c) in self.hands[p].iter().enumerate() {
            v[c as usize] = self.reach[p][i] as f64;
        }
        v
    }

    /// The traverser's payoff `U[a][c]` by the classes of the two opponents' hands relative to its own
    /// (0 weaker, 1 tied, 2 stronger).
    fn payoff_by_class(&self, opp: &[usize]) -> [[f64; 3]; 3] {
        let n = self.n();
        let me = if self.folded[self.trav] { None } else { Some(2u32) };
        let rep = [1u32, 2, 3];
        std::array::from_fn(|x| {
            std::array::from_fn(|y| {
                let mut s = [None; 4];
                s[self.trav] = me;
                s[opp[0]] = (!self.folded[opp[0]]).then_some(rep[x]);
                s[opp[1]] = (!self.folded[opp[1]]).then_some(rep[y]);
                self.u(&s[..n])
            })
        })
    }

    /// Weights `W[X][Y]` of `G(X, Y)` (2D difference of the payoff by comparison class).
    fn weights(&self, opp: &[usize]) -> [[f64; 3]; 3] {
        let n = self.n();
        let me = if self.folded[self.trav] { None } else { Some(2u32) };
        let rep = [1u32, 2, 3]; // weaker, tie, stronger
        let mut u = [[0f64; 4]; 4];
        for x in 0..3 {
            for y in 0..3 {
                let mut s = [None; 4];
                s[self.trav] = me;
                s[opp[0]] = (!self.folded[opp[0]]).then_some(rep[x]);
                if opp.len() > 1 {
                    s[opp[1]] = (!self.folded[opp[1]]).then_some(rep[y]);
                }
                u[x][y] = self.u(&s[..n]);
            }
        }
        let mut w = [[0f64; 3]; 3];
        for x in 0..3 {
            for y in 0..3 {
                w[x][y] = u[x][y] - u[x + 1][y] - u[x][y + 1] + u[x + 1][y + 1];
            }
        }
        if opp.len() == 1 {
            // Only Y = all matters.
            for x in 0..3 {
                let col: f64 = u[x][0] - u[x + 1][0];
                w[x] = [0.0, 0.0, col];
            }
        }
        w
    }

    /// The separable (chip-EV) path. With two opponents, the cells `W[X][Y]` (cumulative classes) the
    /// payoff needs decide the kernel: when only one opponent's comparison matters (the other folded, or
    /// the traverser folded: only `W[all][all]`), `two_way`; else the three-way sweep `sweep_u`. One
    /// opponent: `heads_up`.
    pub fn fast(&self, out: &mut [f32]) {
        self.eval_routed(&self.fast_route(), out);
    }

    /// Chip EV when the traverser's payoff depends only on how its hand compares with the live opponent
    /// `l`'s (the other opponent `d` folded, or holds cards only): `om[a]` is the payoff when l's hand b is
    /// weaker than / tied with / stronger than h (a = 0, 1, 2). For hand h:
    ///
    /// ```text
    /// v(h) = sum over b avoiding h of reach_l(b) om[cl b] K(b + h),    K(S) = d's mass avoiding the cards S
    /// K(b + h) = K(h) - t(b) + sum_{i,j} reach_d({b_i, h_j}),          t(b) = d's mass touching b
    /// v(h) = K(h) M - T + sum_{c = {h_i, y}, y not in h} reach_d(c) (L[y] - sum_{q = {y, h1}, {y, h2}} om[cl q] reach_l(q))
    /// ```
    ///
    /// with, per card y, `L[y] = sum_{b holding y} om[cl b] reach_l(b)` and the same of
    /// `om[cl b] reach_l(b) t(b)`, kept up to date over a sweep in strength order as l's hands change class
    /// (each at most twice); `M`, `T` are their totals avoiding h. The last sum runs over d's hands holding
    /// h1 or h2 only (about 2 x 2 n_d / 47), so a hand costs O(1 + n_d / 12). With `om` constant (folds; the
    /// traverser folded under chip EV) no sweep is needed. All sums in f64.
    fn two_way(&self, out: &mut [f32], l: usize, d: usize, om: [f64; 3]) {
        let cc = combo_cards_table();
        let mut scratch = SCRATCH.with(|t| t.borrow_mut().take()).unwrap_or_else(|| Box::new(Scratch::new()));
        let Scratch { rj: rl, rk: rd, tj: tl, ti, jrow: dead, same, wt, .. } = &mut *scratch;
        // d: reach by combo, mass per card.
        let mut ad = [0f64; 53];
        for (&c, &r) in self.hands[d].iter().zip(self.reach[d]) {
            if r == 0.0 {
                continue;
            }
            let r = r as f64;
            rd[c as usize] = r;
            let (a, b) = cc[c as usize];
            ad[a as usize] += r;
            ad[b as usize] += r;
            ad[52] += r;
        }
        // l: reach and reach x t(b) by combo; payoff-weighted sums by card, everything in class 2 at first.
        let mut lm = [0f64; 53];
        let mut lt = [0f64; 53];
        let mut ltot = 0.0;
        for (&c, &r) in self.hands[l].iter().zip(self.reach[l]) {
            if r == 0.0 {
                continue;
            }
            let r = r as f64;
            let (a, b) = cc[c as usize];
            let t = ad[a as usize] + ad[b as usize] - rd[c as usize];
            rl[c as usize] = r;
            wt[c as usize] = r * t;
            ltot += r;
            for (acc, x) in [(&mut lm, om[2] * r), (&mut lt, om[2] * r * t)] {
                acc[a as usize] += x;
                acc[b as usize] += x;
                acc[52] += x;
            }
        }
        let tol = SNAP * om.iter().fold(0f64, |m, x| m.max(x.abs())) * ltot * ad[52];
        // d's hands by card: for {x, y}, the card y, d's reach and l's reach and strength of the same combo
        // (the combo {y, h_i} of the per-hand sum that does not depend on h's other card).
        dead.len = [0; 52];
        for (&c, &r) in self.hands[d].iter().zip(self.reach[d]) {
            if r == 0.0 {
                continue;
            }
            let (a, b) = cc[c as usize];
            for (x, y) in [(a as usize, b), (b as usize, a)] {
                let n = dead.len[x] as usize;
                dead.y[x][n] = y;
                dead.r[x][n] = r;
                same.r[x][n] = rl[c as usize] as f32;
                same.s[x][n] = self.strength[c as usize];
                dead.len[x] += 1;
            }
        }
        let (rl, rd, wt): (&[f64], &[f64], &[f64]) = (rl, rd, wt);
        let (dead, same): (&DeadRows, &SameCombo) = (dead, same);
        let st = |c: usize| self.strength[c];
        let hands = &self.hands[self.trav];
        let flat = om[0] == om[2] && om[1] == om[2];
        let rows = TwoWayRows { ad: &ad, rd, rl, wt, dead, same, strength: self.strength, om, tol };
        if flat {
            for (o, &ch) in out.iter_mut().zip(hands.iter()) {
                *o = rows.value::<true>(ch as usize, 0, &lm, &lt) as f32;
            }
        } else {
            // Sweep in strength order; l's hands move from class 2 to 1 (tied with s) to 0 (weaker).
            let sorted = |p: usize, v: &mut Vec<u32>| {
                v.clear();
                let keep = |i: &u32| p == self.trav || self.reach[p][*i as usize] != 0.0;
                match self.order {
                    Some(o) => v.extend(o[p].iter().copied().filter(keep)),
                    None => {
                        v.extend((0..self.hands[p].len() as u32).filter(keep));
                        v.sort_unstable_by_key(|&i| st(self.hands[p][i as usize] as usize));
                    }
                }
            };
            sorted(l, tl);
            sorted(self.trav, ti);
            let lh = &self.hands[l];
            let shift = |lm: &mut [f64; 53], lt: &mut [f64; 53], c: usize, old: usize, new: usize| {
                let dm = om[new] - om[old];
                let (a, b) = cc[c];
                for (acc, x) in [(lm, dm * rl[c]), (lt, dm * wt[c])] {
                    acc[a as usize] += x;
                    acc[b as usize] += x;
                    acc[52] += x;
                }
            };
            let (mut pl, mut pe) = (0usize, 0usize);
            let mut g0 = 0;
            while g0 < ti.len() {
                let s = st(hands[ti[g0] as usize] as usize);
                let mut g1 = g0;
                while g1 < ti.len() && st(hands[ti[g1] as usize] as usize) == s {
                    g1 += 1;
                }
                while pl < tl.len() && st(lh[tl[pl] as usize] as usize) < s {
                    shift(&mut lm, &mut lt, lh[tl[pl] as usize] as usize, if pl < pe { 1 } else { 2 }, 0);
                    pl += 1;
                }
                pe = pl;
                while pe < tl.len() && st(lh[tl[pe] as usize] as usize) == s {
                    shift(&mut lm, &mut lt, lh[tl[pe] as usize] as usize, 2, 1);
                    pe += 1;
                }
                for &hi in &ti[g0..g1] {
                    out[hi as usize] = rows.value::<false>(hands[hi as usize] as usize, s, &lm, &lt) as f32;
                }
                g0 = g1;
            }
        }
        for &c in self.hands[l].iter() {
            scratch.rj[c as usize] = 0.0;
            scratch.wt[c as usize] = 0.0;
        }
        for &c in self.hands[d].iter() {
            scratch.rk[c as usize] = 0.0;
        }
        SCRATCH.with(|t| *t.borrow_mut() = Some(scratch));
    }

    /// Two players: `sum_X W[X][all] M(X)`, M the opponent's mass in the cumulative class X avoiding h, as
    /// a sweep in strength order (the same arithmetic as before the 2026-12-16 kernel stream).
    fn heads_up(&self, out: &mut [f32]) {
        let cc = combo_cards_table();
        let opp = self.opponents();
        let w = self.weights(&opp);
        let j = opp[0];
        let mut scratch = SCRATCH.with(|t| t.borrow_mut().take()).unwrap_or_else(|| Box::new(Scratch::new()));
        let Scratch { rj, tj, ti, .. } = &mut *scratch;
        for (&c, &r) in self.hands[j].iter().zip(self.reach[j]) {
            rj[c as usize] = r as f64;
        }
        let rj: &[f64] = rj;
        let st = |c: u16| self.strength[c as usize];
        let sorted = |p: usize, v: &mut Vec<u32>| {
            v.clear();
            let keep = |i: &u32| p == self.trav || self.reach[p][*i as usize] != 0.0;
            match self.order {
                Some(o) => v.extend(o[p].iter().copied().filter(keep)),
                None => {
                    v.extend((0..self.hands[p].len() as u32).filter(keep));
                    v.sort_unstable_by_key(|&i| st(self.hands[p][i as usize]));
                }
            }
        };
        sorted(j, tj);
        sorted(self.trav, ti);
        let mut aj = [[0f64; 53]; 3];
        let add = |acc: &mut [f64; 53], c: u16, x: f64| {
            let (a, b) = cc[c as usize];
            acc[a as usize] += x;
            acc[b as usize] += x;
            acc[52] += x;
        };
        for &i in tj.iter() {
            add(&mut aj[2], self.hands[j][i as usize], self.reach[j][i as usize] as f64);
        }
        let hands = &self.hands[self.trav];
        let (mut pj, mut g0) = (0usize, 0usize);
        while g0 < ti.len() {
            let s = st(hands[ti[g0] as usize]);
            let mut g1 = g0;
            while g1 < ti.len() && st(hands[ti[g1] as usize]) == s {
                g1 += 1;
            }
            while pj < tj.len() && st(self.hands[j][tj[pj] as usize]) < s {
                add(&mut aj[0], self.hands[j][tj[pj] as usize], self.reach[j][tj[pj] as usize] as f64);
                pj += 1;
            }
            aj[1] = aj[0];
            let mut qj = pj;
            while qj < tj.len() && st(self.hands[j][tj[qj] as usize]) == s {
                add(&mut aj[1], self.hands[j][tj[qj] as usize], self.reach[j][tj[qj] as usize] as f64);
                qj += 1;
            }
            for &hi in &ti[g0..g1] {
                let ch = hands[hi as usize] as usize;
                let (h1, h2) = cc[ch];
                let (h1, h2) = (h1 as usize, h2 as usize);
                let mut muj = [0.0; 3];
                for x in 0..3 {
                    muj[x] = aj[x][52] - aj[x][h1] - aj[x][h2] + if x >= 1 { rj[ch] } else { 0.0 };
                }
                out[hi as usize] = (0..3).map(|x| w[x][2] * muj[x]).sum::<f64>() as f32;
            }
            g0 = g1;
        }
        for &c in self.hands[j].iter() {
            scratch.rj[c as usize] = 0.0;
        }
        SCRATCH.with(|t| *t.borrow_mut() = Some(scratch));
    }

    /// `sum_{a,c} U[a][c] mass(b in a, c in c)` for every traverser hand h (`emit(hand, value)`): b and c
    /// the hands of j and k, pairwise disjoint and avoiding h, `a`, `c` their classes relative to h's
    /// strength s (0 weaker, 1 tied, 2 stronger). A sweep in strength order keeps, per card y, each
    /// side's mass by class and the payoff-weighted masses `psi[a][y] = sum_c U[a][c] k_c[y]`,
    /// `phi[c][y] = sum_a U[a][c] j_a[y]` (updated as hands change class: each hand at most twice). Per hand,
    /// with `M`, `K` the masses by class avoiding h:
    ///
    /// ```text
    /// v(h) = sum U[a][c] M_a K_c - SW + sum_{b touching h} reach_j(b) (psi[cl b][b1] + psi[cl b][b2] - reach_k(b) U[cl b][cl b])
    ///        + sum_{c = {h_i, y}, y not in h} reach_k(c) (phi[cl c][y] - sum_{q = {y, h1}, {y, h2}} U[cl q][cl c] reach_j(q))
    /// SW   = sum_y sum_a j_a[y] psi[a][y] - sum_b reach_j(b) reach_k(b) U[cl b][cl b]   (once per strength group)
    /// ```
    ///
    /// (inclusion-exclusion over shared cards: the pairs (b, c) sharing a card, b's and c's hands touching
    /// h). The per-hand sums run over j's and k's hands holding h1 or h2 only (about 2 x 2 (n_j + n_k) / 47),
    /// and no per-group dot products are needed. All sums in f64.
    fn sweep_u(&self, j: usize, k: usize, u: &[[f64; 3]; 3], emit: impl FnMut(usize, f64)) {
        self.sweep_u_impl::<true>(j, k, u, emit)
    }

    /// `sweep_u` as before 2026-12-21: the per-hand loops look up the combo of each row entry and its strength and
    /// reach and recompute every strength group's sums (`EMBED = false`), where `sweep_u` reads them stored with the
    /// row (`jsame`, `ksame`) and reuses a group's sums when no opponent hand moved (same values, same order of
    /// operations, the same bits). The reference of the differential test.
    #[cfg(test)]
    fn sweep_u_plain(&self, j: usize, k: usize, u: &[[f64; 3]; 3], emit: impl FnMut(usize, f64)) {
        self.sweep_u_impl::<false>(j, k, u, emit)
    }

    fn sweep_u_impl<const EMBED: bool>(&self, j: usize, k: usize, u: &[[f64; 3]; 3], mut emit: impl FnMut(usize, f64)) {
        let cc = combo_cards_table();
        let ct = combo_table();
        let mut scratch = SCRATCH.with(|t| t.borrow_mut().take()).unwrap_or_else(|| Box::new(Scratch::new()));
        let Scratch { rj, rk, tj, tk, ti, jrow, krow, jsame, ksame, .. } = &mut *scratch;
        let st = |c: usize| self.strength[c];
        let sorted = |p: usize, v: &mut Vec<u32>| {
            v.clear();
            let keep = |i: &u32| p == self.trav || self.reach[p][*i as usize] != 0.0;
            match self.order {
                Some(o) => v.extend(o[p].iter().copied().filter(keep)),
                None => {
                    v.extend((0..self.hands[p].len() as u32).filter(keep));
                    v.sort_unstable_by_key(|&i| st(self.hands[p][i as usize] as usize));
                }
            }
        };
        sorted(j, tj);
        sorted(k, tk);
        sorted(self.trav, ti);
        let add = |acc: &mut [f64; 53], c: usize, x: f64| {
            let (a, b) = cc[c];
            acc[a as usize] += x;
            acc[b as usize] += x;
            acc[52] += x;
        };
        // Reach by combo, totals by card, hands by card.
        let (mut jt, mut kt) = ([0f64; 53], [0f64; 53]);
        for (p, list, dense, rows, tot) in [(j, &*tj, &mut *rj, &mut **jrow, &mut jt), (k, &*tk, &mut *rk, &mut **krow, &mut kt)] {
            rows.len = [0; 52];
            for &i in list {
                let c = self.hands[p][i as usize] as usize;
                let r = self.reach[p][i as usize] as f64;
                dense[c] = r;
                add(tot, c, r);
                let (a, b) = cc[c];
                for (x, y) in [(a as usize, b), (b as usize, a)] {
                    let n = rows.len[x] as usize;
                    rows.y[x][n] = y;
                    rows.r[x][n] = r as f32;
                    rows.len[x] += 1;
                }
            }
        }
        if EMBED {
            // Each row entry's combo, seen from the other opponent: its reach and the combo's strength.
            for (rows, same, other) in [(&**jrow, &mut **jsame, &*rk), (&**krow, &mut **ksame, &*rj)] {
                for x in 0..52 {
                    for i in 0..rows.len[x] as usize {
                        let c = ct[x][rows.y[x][i] as usize] as usize;
                        // Reaches are f32 in the solver (`dense` holds them as f64, exactly).
                        same.r[x][i] = other[c] as f32;
                        same.s[x][i] = st(c);
                    }
                }
            }
        }
        let (rj, rk, jrow, krow, jsame, ksame): (&[f64], &[f64], &DeadRows, &DeadRows, &SameCombo, &SameCombo) = (rj, rk, jrow, krow, jsame, ksame);
        // Everything starts in class 2 (stronger than h).
        let mut psi = [[0f64; 53]; 3];
        let mut phi = [[0f64; 53]; 3];
        for y in 0..52 {
            for a in 0..3 {
                psi[a][y] = u[a][2] * kt[y];
                phi[a][y] = u[2][a] * jt[y];
            }
        }
        let mut diag = 0.0;
        for &i in tj.iter() {
            let c = self.hands[j][i as usize] as usize;
            diag += rj[c] * rk[c];
        }
        diag *= u[2][2];
        // Class changes. j first, then k, so that the pairs of identical combos (both sides move together)
        // go (old, old) -> (new, old) -> (new, new).
        let jmove = |phi: &mut [[f64; 53]; 3], diag: &mut f64, c: usize, old: usize, new: usize| {
            let r = rj[c];
            let (a, b) = cc[c];
            for z in 0..3 {
                let d = r * (u[new][z] - u[old][z]);
                phi[z][a as usize] += d;
                phi[z][b as usize] += d;
            }
            *diag += r * rk[c] * (u[new][old] - u[old][old]);
        };
        let kmove = |psi: &mut [[f64; 53]; 3], diag: &mut f64, c: usize, old: usize, new: usize| {
            let r = rk[c];
            let (a, b) = cc[c];
            for x in 0..3 {
                let d = r * (u[x][new] - u[x][old]);
                psi[x][a as usize] += d;
                psi[x][b as usize] += d;
            }
            *diag += rj[c] * r * (u[new][new] - u[new][old]);
        };
        // Per side: mass by card weaker than s (`l`), tied (`e`); [pl, pe) = the tied hands' positions.
        let (mut jl, mut kl) = ([0f64; 53], [0f64; 53]);
        let (mut jpl, mut jpe, mut kpl, mut kpe) = (0usize, 0usize, 0usize, 0usize);
        let (jh, kh, hands) = (&self.hands[j], &self.hands[k], &self.hands[self.trav]);
        let cls = |x: u16, s: u16| (x >= s) as usize + (x > s) as usize;
        let tol = SNAP * u.iter().flatten().fold(0f64, |m, x| m.max(x.abs())) * jt[52] * kt[52];
        let (mut jg, mut kg, mut sw) = ([0f64; 53], [0f64; 53], 0.0);
        let mut last = (usize::MAX, 0, 0, 0);
        let mut g0 = 0;
        while g0 < ti.len() {
            let s = st(hands[ti[g0] as usize] as usize);
            let mut g1 = g0;
            while g1 < ti.len() && st(hands[ti[g1] as usize] as usize) == s {
                g1 += 1;
            }
            // Hands below s go to class 0 (the last group's ties first), then the ties of s to class 1.
            while jpl < tj.len() && st(jh[tj[jpl] as usize] as usize) < s {
                let c = jh[tj[jpl] as usize] as usize;
                jmove(&mut phi, &mut diag, c, if jpl < jpe { 1 } else { 2 }, 0);
                add(&mut jl, c, rj[c]);
                jpl += 1;
            }
            let mut je = [0f64; 53];
            jpe = jpl;
            while jpe < tj.len() && st(jh[tj[jpe] as usize] as usize) == s {
                let c = jh[tj[jpe] as usize] as usize;
                jmove(&mut phi, &mut diag, c, 2, 1);
                add(&mut je, c, rj[c]);
                jpe += 1;
            }
            while kpl < tk.len() && st(kh[tk[kpl] as usize] as usize) < s {
                let c = kh[tk[kpl] as usize] as usize;
                kmove(&mut psi, &mut diag, c, if kpl < kpe { 1 } else { 2 }, 0);
                add(&mut kl, c, rk[c]);
                kpl += 1;
            }
            let mut ke = [0f64; 53];
            kpe = kpl;
            while kpe < tk.len() && st(kh[tk[kpe] as usize] as usize) == s {
                let c = kh[tk[kpe] as usize] as usize;
                kmove(&mut psi, &mut diag, c, 2, 1);
                add(&mut ke, c, rk[c]);
                kpe += 1;
            }
            // When no opponent hand changed class since the last group (the same positions in both sweeps, so no
            // ties at either s), jl, je, psi and diag are as they were and so are jg, kg and sw: reuse them (the
            // 52-term sum is a dependent chain of adds, ~150 cycles per group).
            let at = (jpl, jpe, kpl, kpe);
            if !EMBED || at != last {
                last = at;
                jg = std::array::from_fn(|y| jt[y] - jl[y] - je[y]);
                kg = std::array::from_fn(|y| kt[y] - kl[y] - ke[y]);
                sw = 0.0;
                for y in 0..52 {
                    sw += jl[y] * psi[0][y] + je[y] * psi[1][y] + jg[y] * psi[2][y];
                }
                sw -= diag;
            }
            for &hi in &ti[g0..g1] {
                let ch = hands[hi as usize] as usize;
                let (h1, h2) = cc[ch];
                let (h1, h2) = (h1 as usize, h2 as usize);
                let (rjh, rkh) = (rj[ch], rk[ch]);
                let mj = [jl[52] - jl[h1] - jl[h2], je[52] - je[h1] - je[h2] + rjh, jg[52] - jg[h1] - jg[h2]];
                let mk = [kl[52] - kl[h1] - kl[h2], ke[52] - ke[h1] - ke[h2] + rkh, kg[52] - kg[h1] - kg[h2]];
                let mut v = 0.0;
                for a in 0..3 {
                    v += mj[a] * (u[a][0] * mk[0] + u[a][1] * mk[1] + u[a][2] * mk[2]);
                }
                v -= sw;
                // b = h (tied with h).
                v += rjh * (psi[1][h1] + psi[1][h2] - rkh * u[1][1]);
                for (hi, ho) in [(h1, h2), (h2, h1)] {
                    if EMBED {
                        // j's b = {hi, y}: k's reach of b and b's strength stored with the row.
                        let n = jrow.len[hi] as usize;
                        let rows = jrow.y[hi][..n].iter().zip(&jrow.r[hi][..n]).zip(jsame.r[hi][..n].iter().zip(&jsame.s[hi][..n]));
                        for ((&y, &r), (&o, &sb)) in rows {
                            let (y, r) = (y as usize, r as f64);
                            if y == ho {
                                continue;
                            }
                            let a = cls(sb, s);
                            v += r * (psi[a][hi] + psi[a][y] - o as f64 * u[a][a]);
                        }
                        // k's c = {hi, y}: of q1 = {y, h1} and q2 = {y, h2} one is c itself (j's reach of c and
                        // c's strength stored with the row), the other {y, ho} is looked up.
                        let n = krow.len[hi] as usize;
                        let rows = krow.y[hi][..n].iter().zip(&krow.r[hi][..n]).zip(ksame.r[hi][..n].iter().zip(&ksame.s[hi][..n]));
                        for ((&y, &r), (&o, &sc)) in rows {
                            let (y, r) = (y as usize, r as f64);
                            if y == ho {
                                continue;
                            }
                            let c = cls(sc, s);
                            let q = ct[y][ho] as usize;
                            let same = u[c][c] * o as f64;
                            let other = u[cls(st(q), s)][c] * rj[q];
                            let (t1, t2) = if hi == h1 { (same, other) } else { (other, same) };
                            v += r * (phi[c][y] - t1 - t2);
                        }
                        continue;
                    }
                    // j's b = {hi, y}.
                    let n = jrow.len[hi] as usize;
                    for (&y, &r) in jrow.y[hi][..n].iter().zip(&jrow.r[hi][..n]) {
                        let (y, r) = (y as usize, r as f64);
                        if y == ho {
                            continue;
                        }
                        let b = ct[hi][y] as usize;
                        let a = cls(st(b), s);
                        v += r * (psi[a][hi] + psi[a][y] - rk[b] * u[a][a]);
                    }
                    // k's c = {hi, y}.
                    let n = krow.len[hi] as usize;
                    for (&y, &r) in krow.y[hi][..n].iter().zip(&krow.r[hi][..n]) {
                        let (y, r) = (y as usize, r as f64);
                        if y == ho {
                            continue;
                        }
                        let c = cls(st(ct[hi][y] as usize), s);
                        let (q1, q2) = (ct[y][h1] as usize, ct[y][h2] as usize);
                        v += r * (phi[c][y] - u[cls(st(q1), s)][c] * rj[q1] - u[cls(st(q2), s)][c] * rj[q2]);
                    }
                }
                emit(hi as usize, snap(v, tol));
            }
            g0 = g1;
        }
        for &c in self.hands[j].iter() {
            scratch.rj[c as usize] = 0.0;
        }
        for &c in self.hands[k].iter() {
            scratch.rk[c as usize] = 0.0;
        }
        SCRATCH.with(|t| *t.borrow_mut() = Some(scratch));
    }

    /// Any payoff, three players: O(n_i * n_j) with prefix tables for the third player.
    pub fn general(&self, out: &mut [f32]) {
        use rayon::prelude::*;
        let n = self.n();
        assert_eq!(n, 3);
        let opp = self.opponents();
        let (j, k) = (opp[0], opp[1]);
        let ns = self.n_strength;
        let ct = combo_table();
        let cc = combo_cards_table();
        let hands = &self.hands[self.trav];
        let me_in = !self.folded[self.trav];
        let j_in = !self.folded[j];
        let k_in = !self.folded[k];
        // u for doubled strengths (so intervals between two strengths have a representative).
        let u3 = |sh: u32, sb: u32, sc: u32| -> f64 {
            let mut s = [None; 3];
            s[self.trav] = me_in.then_some(sh);
            s[j] = j_in.then_some(sb);
            s[k] = k_in.then_some(sc);
            self.u(&s)
        };
        if let Some(Route::Folded { u, .. }) = self.folded_route() {
            return self.folded_showdown(out, j, k, u);
        }
        let pk = self.prefix(self.hands[k].iter().zip(self.reach[k]).map(|(&c, &r)| (c, r as f64)));
        let rk = self.scatter(k);
        let jh: Vec<(u16, f32)> = self.hands[j].iter().copied().zip(self.reach[j].iter().copied()).filter(|x| x.1 != 0.0).collect();
        let body = |h: usize| -> f32 {
            let ch = hands[h] as usize;
            let (h1, h2) = cc[ch];
            let sh = self.strength[ch] as usize;
            let hm = 1u64 << h1 | 1u64 << h2;
            let mut total = 0.0f64;
            for &(cb, rb) in &jh {
                let (b1, b2) = cc[cb as usize];
                if hm & (1u64 << b1 | 1u64 << b2) != 0 {
                    continue;
                }
                let sb = self.strength[cb as usize] as usize;
                let (lo, hi) = (sh.min(sb), sh.max(sb));
                let (dh, db) = (2 * sh as u32 + 2, 2 * sb as u32 + 2);
                // Intervals [t0, t1) of the third player's strength, with a representative.
                let mut iv: [(usize, usize, u32); 5] = [(0, 0, 0); 5];
                let mut m = 0;
                iv[m] = (0, lo, 2 * lo as u32 + 1);
                m += 1;
                iv[m] = (lo, lo + 1, 2 * lo as u32 + 2);
                m += 1;
                if hi > lo {
                    iv[m] = (lo + 1, hi, 2 * lo as u32 + 3);
                    m += 1;
                    iv[m] = (hi, hi + 1, 2 * hi as u32 + 2);
                    m += 1;
                }
                iv[m] = (hi + 1, ns, 2 * hi as u32 + 3);
                m += 1;
                let cards = [h1 as usize, h2 as usize, b1 as usize, b2 as usize];
                let mut acc = 0.0;
                for &(t0, t1, rep) in &iv[..m] {
                    if t1 <= t0 {
                        continue;
                    }
                    let (a0, a1) = (t0 * 53, t1 * 53);
                    let mut mass = pk[a1 + 52] - pk[a0 + 52];
                    for &y in &cards {
                        mass -= pk[a1 + y] - pk[a0 + y];
                    }
                    if mass != 0.0 {
                        acc += mass * u3(dh, db, rep);
                    }
                }
                // Add back the six combos made of two of the four cards (removed twice).
                let pairs = [
                    ch as u16,
                    cb,
                    ct[cards[0]][cards[2]],
                    ct[cards[0]][cards[3]],
                    ct[cards[1]][cards[2]],
                    ct[cards[1]][cards[3]],
                ];
                for q in pairs {
                    let r = rk[q as usize];
                    if r != 0.0 {
                        let sq = self.strength[q as usize] as u32;
                        acc += r * u3(dh, db, 2 * sq + 2);
                    }
                }
                total += rb as f64 * acc;
            }
            total as f32
        };
        if out.len() >= 64 {
            out.par_iter_mut().enumerate().for_each(|(h, o)| *o = body(h));
        } else {
            for (h, o) in out.iter_mut().enumerate() {
                *o = body(h);
            }
        }
    }

    /// The traverser has folded; j and k go to showdown and the traverser's value depends only on who
    /// wins (ICM: the other stacks change; `u` = [b wins, tie, c wins]). Per hand: the total over all
    /// (b, c), `sum_b reach_j(b) f(b)` with `f(b) = sum_{c avoiding b} reach_k(c) u(b vs c)` (`PairSweep`),
    /// avoiding h by card, minus the pairs where c touches h: k's hands {h_i, y} (about 2 x 2 n_k / 47),
    /// each priced from its strength group's per-card masses of j (3-card inclusion-exclusion, `PairSweep`).
    /// O(n_k / 12) per hand.
    fn folded_showdown(&self, out: &mut [f32], j: usize, k: usize, u: [f64; 3]) {
        let cc = combo_cards_table();
        let ct = combo_table();
        let mut ps = PAIRS.with(|t| t.borrow_mut().take()).unwrap_or_else(|| Box::new(PairSweep::new()));
        ps.fill(self, j, k);
        let p: &PairSweep = &ps;
        let st = |c: usize| self.strength[c];
        // f(b) and its sums by card.
        let mut g = [0f64; 53];
        for &i in &p.tj {
            let c = self.hands[j][i as usize] as usize;
            let f = u[0] * p.klt[c] + u[1] * p.keq[c] + u[2] * p.kgt[c];
            let x = p.rj[c] * f;
            let (a, b) = cc[c];
            g[a as usize] += x;
            g[b as usize] += x;
            g[52] += x;
        }
        // m(c) = sum over j's b avoiding c of reach_j(b) u(b vs c), b weaker than c: c wins.
        let bm = |c: usize| u[2] * p.alt[c] + u[1] * p.aeq[c] + u[0] * p.agt[c];
        let ucls = |sb: u16, sc: u16| if sb < sc { u[2] } else if sb == sc { u[1] } else { u[0] };
        let tol = SNAP * u.iter().fold(0f64, |m, x| m.max(x.abs())) * p.jtot[52] * p.ktot[52];
        for (o, &ch) in out.iter_mut().zip(self.hands[self.trav].iter()) {
            let ch = ch as usize;
            let (h1, h2) = cc[ch];
            let (h1, h2) = (h1 as usize, h2 as usize);
            let (rjh, rkh, sh) = (p.rj[ch], p.rk[ch], st(ch));
            let fh = if rjh != 0.0 { u[0] * p.klt[ch] + u[1] * p.keq[ch] + u[2] * p.kgt[ch] } else { 0.0 };
            let mut v = g[52] - g[h1] - g[h2] + rjh * fh;
            if rkh != 0.0 {
                v -= rkh * bm(ch);
            }
            // c = {hi, y}: b also avoids ho (the other card of h); add back j's {hi, ho} = h and {y, ho}.
            for (hi, ho) in [(h1, h2), (h2, h1)] {
                let n = p.krow.len[hi] as usize;
                for (&y, &r) in p.krow.y[hi][..n].iter().zip(&p.krow.r[hi][..n]) {
                    let (y, r) = (y as usize, r as f64);
                    if y == ho {
                        continue;
                    }
                    let c = ct[hi][y] as usize;
                    let sc = st(c);
                    let [lt, eq] = &p.rows[p.group[c] as usize];
                    let q = ct[y][ho] as usize;
                    let m = bm(c) - (u[2] * lt[ho] + u[1] * eq[ho] + u[0] * (p.jtot[ho] - lt[ho] - eq[ho])) + rjh * ucls(sh, sc) + p.rj[q] * ucls(st(q), sc);
                    v -= r * m;
                }
            }
            *o = snap(v, tol) as f32;
        }
        ps.clear(self, j, k);
        PAIRS.with(|t| *t.borrow_mut() = Some(ps));
    }

    /// Three players in, any payoff (ICM, bounties): O(n x 100 / 12) per hand. The payoff depends on how h
    /// compares with b and with c, and on b vs c only when b and c are on the same side of h. So the
    /// value is the separable part (masses `M[x][y]` of the 9 comparison cells with the payoff for b < c,
    /// `sweep_u` as for chip EV) plus corrections for b > c and b = c inside the "both weaker" (LL) and
    /// "both stronger" (WW) cells. WW = all - LL - the cells between, so the corrections are four masses
    /// of ordered pairs: b > c and b = c, all and both weaker than h (the "between" cells go into the
    /// separable weights). Those come from `reach_j(b) K(b)` (`K(b)`: k's mass weaker than / tied with
    /// b and disjoint from it, `PairSweep`) summed by card (all; and running over the strength sweep for
    /// LL), minus the pairs where c touches h: k's hands {h_i, y} only (about 2 x 2 n_k / 47 per hand),
    /// each priced from its strength group's per-card masses of j.
    pub fn semi(&self, out: &mut [f32]) {
        self.eval_routed(&self.semi_route(), out);
    }

    /// `semi` with its weights (`semi_weights`).
    fn semi_weighted(&self, j: usize, k: usize, w: &SemiWeights, out: &mut [f32]) {
        let ct = combo_table();
        let cc = combo_cards_table();
        let &SemiWeights { ub, lg, le, ag, ae } = w;
        let mut ps = PAIRS.with(|t| t.borrow_mut().take()).unwrap_or_else(|| Box::new(PairSweep::new()));
        let mut sep = std::mem::take(&mut ps.sep);
        sep.clear();
        sep.resize(out.len(), 0.0);
        self.sweep_u(j, k, &ub, |h, v| sep[h] = v);
        let mut ti = std::mem::take(&mut ps.ti);
        ps.fill(self, j, k);
        let p: &PairSweep = &ps;
        let tol = SNAP * w.max() * p.jtot[52] * p.ktot[52];
        let st = |c: usize| self.strength[c];
        let add = |acc: &mut [f64; 53], c: usize, x: f64| {
            let (a, b) = cc[c];
            acc[a as usize] += x;
            acc[b as usize] += x;
            acc[52] += x;
        };
        // reach_j(b) K(b) by card: all of j (static), and j's hands weaker than s (running).
        let (mut qa_lt, mut qa_eq) = ([0f64; 53], [0f64; 53]);
        for &i in &p.tj {
            let c = self.hands[j][i as usize] as usize;
            add(&mut qa_lt, c, p.rj[c] * p.klt[c]);
            add(&mut qa_eq, c, p.rj[c] * p.keq[c]);
        }
        let (mut ql_lt, mut ql_eq, mut jl) = ([0f64; 53], [0f64; 53], [0f64; 53]);
        let hands = &self.hands[self.trav];
        ti.clear();
        match self.order {
            Some(o) => ti.extend_from_slice(&o[self.trav]),
            None => {
                ti.extend(0..hands.len() as u32);
                ti.sort_unstable_by_key(|&i| st(hands[i as usize] as usize));
            }
        }
        let jh = &self.hands[j];
        let tj = &p.tj;
        let mut pj = 0usize;
        let mut g0 = 0;
        while g0 < ti.len() {
            let s = st(hands[ti[g0] as usize] as usize);
            let mut g1 = g0;
            while g1 < ti.len() && st(hands[ti[g1] as usize] as usize) == s {
                g1 += 1;
            }
            while pj < tj.len() && st(jh[tj[pj] as usize] as usize) < s {
                let c = jh[tj[pj] as usize] as usize;
                add(&mut jl, c, p.rj[c]);
                add(&mut ql_lt, c, p.rj[c] * p.klt[c]);
                add(&mut ql_eq, c, p.rj[c] * p.keq[c]);
                pj += 1;
            }
            // j's hands tied with s, by card.
            let mut je = [0f64; 53];
            let mut qj = pj;
            while qj < tj.len() && st(jh[tj[qj] as usize] as usize) == s {
                let c = jh[tj[qj] as usize] as usize;
                add(&mut je, c, p.rj[c]);
                qj += 1;
            }
            // j's mass at strength >= s and > s by card.
            let ge: [f64; 53] = std::array::from_fn(|y| p.jtot[y] - jl[y]);
            for &hi in &ti[g0..g1] {
                let ch = hands[hi as usize] as usize;
                let (h1, h2) = cc[ch];
                let (h1, h2) = (h1 as usize, h2 as usize);
                let (rjh, rkh) = (p.rj[ch], p.rk[ch]);
                let mut all_gt = qa_lt[52] - qa_lt[h1] - qa_lt[h2] + rjh * p.klt[ch];
                let mut all_eq = qa_eq[52] - qa_eq[h1] - qa_eq[h2] + rjh * p.keq[ch];
                let mut ll_gt = ql_lt[52] - ql_lt[h1] - ql_lt[h2];
                let mut ll_eq = ql_eq[52] - ql_eq[h1] - ql_eq[h2];
                // c = h: b stronger than / tied with h, avoiding h.
                if rkh != 0.0 {
                    let gt = (ge[52] - je[52]) - (ge[h1] - je[h1]) - (ge[h2] - je[h2]);
                    let eq = je[52] - je[h1] - je[h2] + rjh;
                    all_gt -= rkh * gt;
                    all_eq -= rkh * eq;
                }
                let base_ge = ge[52] - ge[h1] - ge[h2] + rjh;
                // c = {hi, y}: j's b avoiding hi, y and ho, by c's strength group; add back j's h and {y, ho}.
                for (hi, ho) in [(h1, h2), (h2, h1)] {
                    let n = p.krow.len[hi] as usize;
                    for (&y, &r) in p.krow.y[hi][..n].iter().zip(&p.krow.r[hi][..n]) {
                        let (y, r) = (y as usize, r as f64);
                        if y == ho {
                            continue;
                        }
                        let c = ct[hi][y] as usize;
                        let sc = st(c);
                        let [lt, eq] = &p.rows[p.group[c] as usize];
                        let q = ct[y][ho] as usize;
                        let (rjq, sq) = (p.rj[q], st(q));
                        let pgt = p.agt[c] - (p.jtot[ho] - lt[ho] - eq[ho]) + if s > sc { rjh } else { 0.0 } + if sq > sc { rjq } else { 0.0 };
                        let peq = p.aeq[c] - eq[ho] + if s == sc { rjh } else { 0.0 } + if sq == sc { rjq } else { 0.0 };
                        all_gt -= r * pgt;
                        all_eq -= r * peq;
                        if sc < s {
                            // b in (sc, s): above sc minus at least s.
                            let pge = base_ge - ge[y] + if sq >= s { rjq } else { 0.0 };
                            ll_gt -= r * (pgt - pge);
                            ll_eq -= r * peq;
                        }
                    }
                }
                let v = sep[hi as usize] + lg * ll_gt + le * ll_eq + ag * all_gt + ae * all_eq;
                out[hi as usize] = snap(v, tol) as f32;
            }
            g0 = g1;
        }
        ps.ti = ti;
        ps.sep = sep;
        ps.clear(self, j, k);
        PAIRS.with(|t| *t.borrow_mut() = Some(ps));
    }

    /// Four players: whether the traverser's payoff depends only on how its hand compares with each
    /// opponent's (chip EV), checked on every weak order.
    pub fn separable4(&self) -> bool {
        let opp = self.opponents();
        let me = if self.folded[self.trav] { None } else { Some(4u32) };
        // Opponent classes: weaker {1, 2, 3}, tie {4}, stronger {5, 6, 7}.
        let class: [&[u32]; 3] = [&[1, 2, 3], &[4], &[5, 6, 7]];
        for x in 0..3 {
            for y in 0..3 {
                for z in 0..3 {
                    let mut first = None;
                    for &a in class[x] {
                        for &b in class[y] {
                            for &c in class[z] {
                                let mut st = [None; 4];
                                st[self.trav] = me;
                                for (o, v) in opp.iter().zip([a, b, c]) {
                                    st[*o] = (!self.folded[*o]).then_some(v);
                                }
                                let v = self.u(&st);
                                match first {
                                    None => first = Some(v),
                                    Some(f) if f != v => return false,
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// Four players, separable payoff: condition on the last opponent's hand d. For each d, the other two
    /// opponents' reaches lose the hands touching d, and the 3-player fast path runs once per class of d
    /// relative to h (d weaker, tied, stronger: the payoff table sliced accordingly); each hand takes the
    /// slice of its own class. O(n_d x 3 x n x 52) per terminal.
    pub fn four(&self, out: &mut [f32]) {
        let opp = self.opponents();
        // Condition on the opponent with the fewest live hands.
        let l = *opp.iter().min_by_key(|&&p| self.reach[p].iter().filter(|&&x| x != 0.0).count()).unwrap();
        let rest: Vec<usize> = opp.iter().copied().filter(|&p| p != l).collect();
        let view = [self.trav, rest[0], rest[1]];
        let hands3: Vec<Vec<u16>> = view.iter().map(|&p| self.hands[p].clone()).collect();
        let folded3: Vec<bool> = view.iter().map(|&p| self.folded[p]).collect();
        let order3: Option<Vec<Vec<u32>>> = self.order.map(|o| view.iter().map(|&p| o[p].clone()).collect());
        // Three tables for the 3-player view (players 0 = traverser, 1, 2), d weaker / tied / stronger than h.
        let n4 = 4;
        let mut tables = vec![vec![0f32; crate::multiway::payoff::codes(3) * 3]; 3];
        let reps: [Option<u32>; 4] = [None, Some(1), Some(2), Some(3)];
        for (cls, table) in tables.iter_mut().enumerate() {
            for &a in &reps {
                for &b in &reps {
                    for &c in &reps {
                        let s3 = [a, b, c];
                        // Consistent with folds; the traverser's strength (when in) decides d's.
                        if (0..3).any(|i| folded3[i] != s3[i].is_none()) {
                            continue;
                        }
                        let mut st = [None; 4];
                        for i in 0..3 {
                            st[view[i]] = s3[i].map(|v| 2 * v);
                        }
                        let base = a.map_or(4, |v| 2 * v);
                        st[l] = (!self.folded[l]).then_some(match cls {
                            0 => base - 1,
                            1 => base,
                            _ => base + 1,
                        });
                        let code3 = code_of(&s3);
                        for i in 0..3 {
                            table[code3 * 3 + i] = self.table[code_of(&st) * n4 + view[i]];
                        }
                    }
                }
            }
        }
        use rayon::prelude::*;
        let cc = combo_cards_table();
        let n_out = out.len();
        let trav_hands = &self.hands[self.trav];
        let classes = if self.folded[l] { 1 } else { 3 };
        // One conditioning hand d: its contribution to every traverser hand.
        let one = |di: usize, acc: &mut Vec<f64>, tmp: &mut Vec<Vec<f32>>| {
            let cd = self.hands[l][di];
            let rd = self.reach[l][di];
            if rd == 0.0 {
                return;
            }
            let (d1, d2) = cc[cd as usize];
            let dm = 1u64 << d1 | 1u64 << d2;
            let masked: Vec<Vec<f32>> = rest
                .iter()
                .map(|&p| {
                    self.hands[p]
                        .iter()
                        .zip(self.reach[p])
                        .map(|(&c, &r)| {
                            let (a, b) = cc[c as usize];
                            if dm & (1u64 << a | 1u64 << b) != 0 { 0.0 } else { r }
                        })
                        .collect()
                })
                .collect();
            if masked.iter().any(|m| m.iter().all(|&x| x == 0.0)) {
                return;
            }
            let empty: Vec<f32> = vec![];
            let refs: Vec<&[f32]> = vec![&empty, &masked[0], &masked[1]];
            for (cls, t) in tmp.iter_mut().enumerate().take(classes) {
                let term = Terminal {
                    trav: 0,
                    hands: &hands3,
                    strength: self.strength,
                    n_strength: self.n_strength,
                    reach: &refs,
                    table: &tables[cls],
                    folded: &folded3,
                    board: self.board | dm,
                    order: order3.as_deref(),
                };
                term.fast(t);
            }
            let sd = self.strength[cd as usize];
            for (h, a) in acc.iter_mut().enumerate() {
                let ch = trav_hands[h] as usize;
                let (h1, h2) = cc[ch];
                if dm & (1u64 << h1 | 1u64 << h2) != 0 {
                    continue;
                }
                let cls = if classes == 1 {
                    0
                } else {
                    let sh = self.strength[ch];
                    if sd < sh { 0 } else if sd == sh { 1 } else { 2 }
                };
                *a += rd as f64 * tmp[cls][h] as f64;
            }
        };
        let nd = self.hands[l].len();
        let acc: Vec<f64> = (0..nd)
            .into_par_iter()
            .with_min_len(8)
            .fold(
                || (vec![0f64; n_out], vec![vec![0f32; n_out]; 3]),
                |(mut acc, mut tmp), di| {
                    one(di, &mut acc, &mut tmp);
                    (acc, tmp)
                },
            )
            .map(|(acc, _)| acc)
            .reduce(|| vec![0f64; n_out], |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x += y;
                }
                a
            });
        for (o, a) in out.iter_mut().zip(acc) {
            *o = a as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    /// Every kernel `route` picks, with its payoffs in the `Route`, against brute force on random payoff tables (as under
    /// ICM: no structure to lean on): three in, one opponent folded, the traverser folded; each traverser.
    #[test]
    fn routed_kernels_give_the_brute_values() {
        let cc = combo_cards_table();
        let mut s = 0x51a3_77c1_u64;
        let mut seen = [false; 4];
        for case in 0..60 {
            let mut cards = vec![];
            while cards.len() < 5 {
                let c = (rng(&mut s) % 52) as u8;
                if !cards.contains(&c) {
                    cards.push(c);
                }
            }
            let board = cards.iter().fold(0u64, |m, &c| m | 1 << c);
            let (strength, n_strength) = crate::multiway::solver::river_strengths(&cards);
            let hands: Vec<Vec<u16>> = (0..3)
                .map(|_| (0..1326u16).filter(|&c| (1u64 << cc[c as usize].0 | 1 << cc[c as usize].1) & board == 0 && rng(&mut s) % 100 < 4).collect())
                .collect();
            let reach: Vec<Vec<f32>> = hands.iter().map(|h| h.iter().map(|_| (rng(&mut s) % 5) as f32 / 4.0).collect()).collect();
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let table: Vec<f32> = (0..crate::multiway::payoff::codes(3) * 3).map(|_| (rng(&mut s) % 2000) as f32 / 10.0 - 100.0).collect();
            for folded in [[false; 3], [true, false, false], [false, true, false], [false, false, true]] {
                let t = Terminal { trav: case % 3, hands: &hands, strength: &strength, n_strength, reach: &refs, table: &table, folded: &folded, board, order: None };
                let mut want = vec![0.0; hands[case % 3].len()];
                t.eval(Kind::Brute, &mut want);
                let size = want.iter().fold(1.0f32, |m, x| m.max(x.abs()));
                for kind in [Kind::Fast, Kind::General] {
                    seen[match t.route(kind) {
                        Route::Semi { .. } => 0,
                        Route::Folded { .. } => 1,
                        Route::TwoWay { .. } => 2,
                        _ => 3,
                    }] = true;
                    let mut got = vec![0.0; want.len()];
                    t.eval(kind, &mut got);
                    for (g, w) in got.iter().zip(&want) {
                        assert!((g - w).abs() <= 1e-5 * size, "{kind:?} {:?}, folded {folded:?}, traverser {}: {g} against {w}", t.route(kind), t.trav);
                    }
                }
            }
        }
        assert!(seen[0] && seen[1], "the ICM kernels were not used: {seen:?}");
    }

    /// `sweep_u` (row entries carry the other opponent's reach and the combo's strength) gives the same bits as
    /// the plain loops it replaced, on random rivers, ranges (zeros included), reaches and payoffs.
    #[test]
    fn sweep_u_embedded_rows_same_bits() {
        let cc = combo_cards_table();
        let mut s = 0x9e3779b97f4a7c15u64;
        for case in 0..200 {
            // A random river.
            let mut board = 0u64;
            let mut cards = vec![];
            while cards.len() < 5 {
                let c = (rng(&mut s) % 52) as u8;
                if board >> c & 1 == 0 {
                    board |= 1 << c;
                    cards.push(c);
                }
            }
            let (strength, ns) = crate::multiway::solver::river_strengths(&cards);
            // Ranges of 20 to 100 % of the combos off the board; reaches with zeros and repeated values (ties of mass).
            let mut hands = vec![];
            let mut reach = vec![];
            for _ in 0..3 {
                let keep = 20 + rng(&mut s) % 81;
                let mut h = vec![];
                let mut r = vec![];
                for c in 0..1326u16 {
                    let (a, b) = cc[c as usize];
                    if board >> a & 1 != 0 || board >> b & 1 != 0 || rng(&mut s) % 100 >= keep {
                        continue;
                    }
                    h.push(c);
                    let x = rng(&mut s);
                    r.push(match x % 5 {
                        0 => 0.0,
                        1 => 0.5,
                        _ => (x >> 40) as f32 / (1u64 << 24) as f32,
                    });
                }
                hands.push(h);
                reach.push(r);
            }
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let u: [[f64; 3]; 3] = std::array::from_fn(|_| std::array::from_fn(|_| ((rng(&mut s) >> 40) as f32 / 1e5 - 50.0) as f64));
            let table = vec![0f32; crate::multiway::payoff::codes(3) * 3];
            let folded = [false; 3];
            let trav = case % 3;
            let (j, k) = match trav {
                0 => (1, 2),
                1 => (0, 2),
                _ => (0, 1),
            };
            let order = case % 2 == 0;
            let sorted: Vec<Vec<u32>> = hands
                .iter()
                .map(|h| {
                    let mut v: Vec<u32> = (0..h.len() as u32).collect();
                    v.sort_by_key(|&i| strength[h[i as usize] as usize]);
                    v
                })
                .collect();
            let t = Terminal {
                trav,
                hands: &hands,
                strength: &strength,
                n_strength: ns,
                reach: &refs,
                table: &table,
                folded: &folded,
                board,
                order: order.then_some(&sorted[..]),
            };
            let n = hands[trav].len();
            let (mut a, mut b) = (vec![f64::NAN; n], vec![f64::NAN; n]);
            t.sweep_u(j, k, &u, |h, v| a[h] = v);
            t.sweep_u_plain(j, k, &u, |h, v| b[h] = v);
            for h in 0..n {
                assert_eq!(a[h].to_bits(), b[h].to_bits(), "case {case} hand {h}: {} vs {}", a[h], b[h]);
            }
        }
    }
}
