//! Learned flop values ("leaf net"): a small neural net that predicts what realization's exact
//! flop solves give, so a preflop solve can value 2-way flops without solving them.
//!
//! The idea is GTOpen's leaf net (github.com/MatthewPDingle/GTOpen, Apache-2.0: an ensemble of
//! two-hidden-layer MLPs trained on exact flop solves, docs/technical_reference.md "Preflop
//! continuation model"); this is theta's own, smaller design (docs/reference/leafnet.md):
//!
//! - one row per player and hand class: the class's features against the other range (the
//!   smoothing features of [`super::features`]: a cubic in all-in equity, pair, suited, ranks, gaps),
//!   where the class sits in its own range by that equity, both ranges' widths and strength, the
//!   stack-to-pot ratio, and whether the player is out of position;
//! - the target is the class's postflop minus check-down value, as a share of the pot (the
//!   [`super::Solved::delta`] an exact solve gives), learned from single-flop solves of random
//!   spots (theta-api's `examples/leafnet_data.rs`), so the net learns the mean over flops;
//! - an ensemble of MLPs (inputs normalised, two tanh hidden layers, linear output), averaged;
//!   `tanh` is [`tanh_det`] (plain arithmetic) and `ln` the pinned `libm` crate's (2026-12-18): the same bits on every
//!   OS (the C libraries' differed in the last bit and moved a golden frequency in its 9th digit on Linux;
//!   docs/PLATFORMS.md);
//!   pure Rust, trained by theta-preflop's `examples/leafnet_train.rs`, stored as a theta data file (`.tdat`,
//!   kind 3: the meta JSON holds the architecture, the normalisation and how it was trained; the
//!   `WGTS` section the f32 weights).

use super::{equity_vs, features, Solved, Spot};
use crate::hands::{combos, NUM_CLASSES};
use theta_runtime::compat::Compat;

/// Kind of a leaf-net data file (theta-preflop `native`).
pub const KIND_LEAFNET: u16 = 3;

/// Inputs per row.
pub const INPUTS: usize = 31;

/// Inputs per row of the ICM net: [`INPUTS`] and the two players' [`icm_features`].
pub const INPUTS_ICM: usize = INPUTS + 2;

/// Inputs per row of the tournament net: [`INPUTS`] and the [`tournament_features`] of the
/// player, then of the other (4 each).
pub const INPUTS_TOUR: usize = INPUTS + 8;

/// How a tournament valuation bends a 2-way flop's risks, from any value function of the
/// hand's end (`value(p, s)`: player `p`'s value when out of position ends the hand with `s`, the
/// two players' chips adding up; ICM, MTT ICM, FGS, bounties: [`super::EndCurve::value_at`]).
/// Per player (out of position first), with `s_p` what the pot is worth to the player (winning
/// it over losing it) and `E` the effective stack behind, each as a log ratio to a chip game's
/// (0 there):
///
/// 1. what winning the pot and `E` more adds over winning the pot, per `s_p`, against `E / pot`;
/// 2. what losing `E` more costs after losing the pot, likewise;
/// 3. and 4. the same for `E / 2` (the curve's bend between).
///
/// Negative where chips are worth less than a pot share (winning more adds little, losing more
/// costs much: the risk premium); `behind` and `pot` in the units of `value`'s stacks.
pub fn tournament_features(pot: f64, behind: [f64; 2], value: impl Fn(usize, f64) -> f64) -> [[f64; 4]; 2] {
    let eff = behind[0].min(behind[1]);
    let (lose0, win0) = (behind[0], behind[0] + pot);
    let ln_ratio = |x: f64, chips: f64| if x > 0.0 && chips > 0.0 { libm::log(x / chips).clamp(-5.0, 5.0) } else if chips > 0.0 { -5.0 } else { 0.0 };
    [0, 1].map(|p| {
        // Out of position's stack when the player wins / loses the pot, and which way more chips go.
        let (win, lose, dir) = if p == 0 { (win0, lose0, 1.0) } else { (lose0, win0, -1.0) };
        let swing = value(p, win) - value(p, lose);
        if !(swing > 0.0) || eff <= 0.0 {
            return [0.0; 4];
        }
        let mut f = [0.0; 4];
        for (k, part) in [1.0, 0.5].into_iter().enumerate() {
            let e = eff * part;
            let gain = (value(p, win + dir * e) - value(p, win)) / swing;
            let loss = (value(p, lose) - value(p, lose - dir * e)) / swing;
            f[k * 2] = ln_ratio(gain, e / pot);
            f[k * 2 + 1] = ln_ratio(loss, e / pot);
        }
        [f[0], f[1], f[2], f[3]]
    })
}

/// The ICM values of the two players in a pot, for the features (which only read differences of one player's values): up
/// to 10 players left the subset recursion's, above it DE-ICM's, counted from the prize next to a player's equity where
/// the pot hardly moves it (`mtt_de::pot_worth`). Without prizes every value is 0; stacks or prizes that cannot be valued (not
/// a number) give NaN.
fn icm_values<'a>(pot: f64, behind: [f64; 2], others: &'a [f64], payouts: &'a [f64]) -> impl Fn(usize, [f64; 2]) -> f64 + 'a {
    use theta_payout::mtt_de::{equities_less, pot_worth, SUBSETS_UP_TO};
    let base = if 2 + others.len() <= SUBSETS_UP_TO { [0.0; 2] } else { pot_worth(payouts, behind, pot, others).map_or([0.0; 2], |w| w.map(|w| w.base)) };
    move |p, stacks| {
        if payouts.is_empty() {
            return 0.0;
        }
        equities_less(payouts, &[stacks.to_vec()], others, base[p]).map_or(f64::NAN, |e| e[0][p])
    }
}

/// [`tournament_features`] of an ICM table: `behind` the two players' stacks, `others` everyone
/// else's still in the tournament (any number), `payouts` the prizes (the ICM net's training spots carry these).
pub fn tournament_features_icm(pot: f64, behind: [f64; 2], others: &[f64], payouts: &[f64]) -> [[f64; 4]; 2] {
    let total = behind[0] + behind[1] + pot;
    let value = icm_values(pot, behind, others, payouts);
    tournament_features(pot, behind, |p, s| value(p, [s.max(0.0), (total - s).max(0.0)]))
}

/// How tournament payouts bend a 2-way flop's risks, per player (out of position first):
/// `ln((V(win pot + E) - V(win pot)) / (V(lose pot) - V(lose pot + E)))`, with `V` the player's
/// ICM value, `E` the effective stack behind: what winning the stacks behind adds over what
/// losing them costs, in log. 0 in a chip game (and with one payout); negative where losing
/// hurts more than winning helps (the risk premium of ICM). `behind` and `others` in chips or
/// big blinds, `payouts` in prize units.
pub fn icm_features(pot: f64, behind: [f64; 2], others: &[f64], payouts: &[f64]) -> [f64; 2] {
    let eff = behind[0].min(behind[1]);
    let icm = icm_values(pot, behind, others, payouts);
    let value = |p: usize, winner: usize, extra: f64| {
        let mut stacks = behind;
        stacks[winner] += pot + extra;
        stacks[1 - winner] -= extra;
        icm(p, stacks)
    };
    [0, 1].map(|p| {
        let gain = value(p, p, eff) - value(p, p, 0.0);
        let loss = value(p, 1 - p, 0.0) - value(p, 1 - p, eff);
        if eff <= 0.0 || gain <= 0.0 || loss <= 0.0 {
            0.0
        } else {
            libm::log(gain / loss).clamp(-5.0, 5.0)
        }
    })
}

/// `e^y` for `0 <= y <= 18` from `+ - * /`, `floor` and an exponent built from bits: IEEE-exact operations only, so
/// the same bits on every machine and instruction set (no C library), and it vectorises. Relative error about 1e-7.
#[inline]
fn exp_det(y: f32) -> f32 {
    let k = (y * std::f32::consts::LOG2_E + 0.5).floor();
    // ln 2 in two parts (the first with 8 trailing zero bits, so k * LN2_HI is exact for |k| < 2^8).
    let r = (y - k * 0.693_145_751_953_125) - k * 1.428_606_765_330_187e-6;
    let p = 1.0 + r * (1.0 + r * (0.5 + r * (1.0 / 6.0 + r * (1.0 / 24.0 + r * (1.0 / 120.0 + r * (1.0 / 720.0))))));
    p * f32::from_bits(((k as i32 + 127) as u32) << 23)
}

/// The hidden layers' `tanh`: `1 - 2 / (e^(2|x|) + 1)` with [`exp_det`], sign restored; |x| >= 9.1 gives +-1 (as tanh rounded to f32). Absolute
/// error under 2e-7 against the exact tanh (test below), the same bits on every OS (2026-12-18; Apple's, glibc's and
/// the `libm` crate's `tanhf` differ in the last bit). Measured under load, in-process (results/xplat_phase1_2026-12-18,
/// `libm_bench`): 1.0 ns per value over rows of 16 (forward_rows) against 2.7 ns for Apple's `tanhf`, 10.7 for libm's.
#[inline]
pub fn tanh_det(x: f32) -> f32 {
    let a = x.abs().min(9.5);
    let e = exp_det(2.0 * a);
    // From 9.1 on, tanh rounds to 1 in f32 (a select, so the loop still vectorises).
    let t = if a >= 9.1 { 1.0 } else { 1.0 - 2.0 / (e + 1.0) };
    t.copysign(x)
}

/// One MLP: layer sizes and, per layer, the weights (out x in, row-major) then the biases.
#[derive(Clone, Debug)]
pub struct Mlp {
    pub sizes: Vec<usize>,
    pub params: Vec<Vec<f32>>,
}

impl Mlp {
    /// A net with small random weights (Xavier-uniform from `seed`).
    pub fn new(sizes: &[usize], seed: u64) -> Mlp {
        let mut s = seed | 1;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let params = sizes
            .windows(2)
            .map(|w| {
                let (i, o) = (w[0], w[1]);
                let a = (6.0 / (i + o) as f64).sqrt();
                let mut p: Vec<f32> = (0..i * o).map(|_| ((rnd() * 2.0 - 1.0) * a) as f32).collect();
                p.extend(std::iter::repeat_n(0.0, o));
                p
            })
            .collect();
        Mlp { sizes: sizes.to_vec(), params }
    }

    /// Forward pass; `acts` gets every layer's output (tanh on hidden layers).
    pub fn forward(&self, x: &[f32], acts: &mut Vec<Vec<f32>>) -> f32 {
        acts.clear();
        acts.push(x.to_vec());
        let last = self.params.len() - 1;
        for (l, p) in self.params.iter().enumerate() {
            let (i, o) = (self.sizes[l], self.sizes[l + 1]);
            let input = &acts[l];
            let mut out = vec![0.0f32; o];
            for (k, y) in out.iter_mut().enumerate() {
                let row = &p[k * i..(k + 1) * i];
                let mut s = p[i * o + k];
                for (w, v) in row.iter().zip(input) {
                    s += w * v;
                }
                *y = s;
            }
            if l != last {
                // After the sums, so the loop vectorises (tanh_det is plain arithmetic).
                out.iter_mut().for_each(|y| *y = tanh_det(*y));
            }
            acts.push(out);
        }
        acts[last + 1][0]
    }

    /// [`Self::forward`] of `ROWS` rows at once (`x[i][r]`: input `i` of row `r`): every row gets
    /// the same operations in the same order as `forward` (bias first, then `+= w * v` in input
    /// order, `tanh`), so the same bits, but the rows' sums run side by side and vectorise (GTOpen
    /// PR #228's "every class's sums at once", applied to the net).
    pub fn forward_rows<const ROWS: usize>(&self, x: &[[f32; ROWS]]) -> [f32; ROWS] {
        let last = self.params.len() - 1;
        let mut input: Vec<[f32; ROWS]> = x.to_vec();
        for (l, p) in self.params.iter().enumerate() {
            let (i, o) = (self.sizes[l], self.sizes[l + 1]);
            let mut out = vec![[0.0f32; ROWS]; o];
            for (k, y) in out.iter_mut().enumerate() {
                let row = &p[k * i..(k + 1) * i];
                let mut s = [p[i * o + k]; ROWS];
                for (&w, v) in row.iter().zip(&input) {
                    for r in 0..ROWS {
                        s[r] += w * v[r];
                    }
                }
                *y = if l == last { s } else { s.map(tanh_det) };
            }
            input = out;
        }
        input[0]
    }

    /// Gradient of `0.5 * weight * (y - target)^2` added into `grad` (same shapes as `params`).
    pub fn backward(&self, acts: &[Vec<f32>], err: f32, grad: &mut [Vec<f32>]) {
        let last = self.params.len() - 1;
        let mut delta = vec![err];
        for l in (0..=last).rev() {
            let (i, o) = (self.sizes[l], self.sizes[l + 1]);
            let input = &acts[l];
            let g = &mut grad[l];
            for k in 0..o {
                let d = delta[k];
                if d == 0.0 {
                    continue;
                }
                for (gw, v) in g[k * i..(k + 1) * i].iter_mut().zip(input) {
                    *gw += d * v;
                }
                g[i * o + k] += d;
            }
            if l > 0 {
                let p = &self.params[l];
                let mut prev = vec![0.0f32; i];
                for k in 0..o {
                    let d = delta[k];
                    for (pv, w) in prev.iter_mut().zip(&p[k * i..(k + 1) * i]) {
                        *pv += d * w;
                    }
                }
                // tanh' = 1 - a^2
                for (pv, a) in prev.iter_mut().zip(input) {
                    *pv *= 1.0 - a * a;
                }
                delta = prev;
            }
        }
    }
}

/// A trained ensemble with its input normalisation.
#[derive(Clone, Debug)]
pub struct LeafNet {
    pub mean: Vec<f32>,
    pub std: Vec<f32>,
    pub nets: Vec<Mlp>,
    pub meta: serde_json::Value,
}

/// Each class's share of the 1,326 combos (computed once).
fn class_share() -> &'static [f64] {
    static SHARE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    SHARE.get_or_init(|| {
        let t = combos();
        (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect()
    })
}

/// Each class's all-in equity against a random hand (computed once).
fn strength(compat: Compat) -> &'static [f64] {
    static STRENGTH: [std::sync::OnceLock<Vec<f64>>; 2] = [std::sync::OnceLock::new(), std::sync::OnceLock::new()];
    STRENGTH[usize::from(compat.is_hrc())].get_or_init(|| equity_vs(&vec![1.0; NUM_CLASSES], compat))
}

/// The rows of one player: 169 input vectors, from his range, the other range, the stack-to-pot
/// ratio and whether he is out of position.
pub fn rows(own: &[f64], opp: &[f64], spr: f64, oop: bool, compat: Compat) -> Vec<Vec<f32>> {
    let share = class_share();
    let strength = strength(compat);
    let eq = equity_vs(opp, compat);
    let width = |r: &[f64]| r.iter().zip(share).map(|(w, s)| w * s).sum::<f64>().max(1e-9);
    let (own_w, opp_w) = (width(own), width(opp));
    let mean_strength = |r: &[f64], w: f64| r.iter().zip(share).zip(strength).map(|((x, s), e)| x * s * e).sum::<f64>() / w;
    let (own_s, opp_s) = (mean_strength(own, own_w), mean_strength(opp, opp_w));
    let range_eq = own.iter().zip(share).zip(&eq).map(|((x, s), e)| x * s * e).sum::<f64>() / own_w;
    let ln_spr = libm::log(spr.max(0.05));
    (0..NUM_CLASSES)
        .map(|c| {
            // Where the class sits in its own range by equity against the other range.
            let below: f64 = (0..NUM_CLASSES).filter(|&d| eq[d] < eq[c]).map(|d| own[d] * share[d]).sum::<f64>() + 0.5 * own[c] * share[c];
            let mut v: Vec<f32> = features(c, eq[c]).into_iter().map(|x| x as f32).collect();
            v.extend([
                own[c] as f32,
                own_w as f32,
                opp_w as f32,
                own_s as f32,
                opp_s as f32,
                (below / own_w) as f32,
                (range_eq - 0.5) as f32,
                ln_spr as f32,
                (1.0 / (1.0 + spr)) as f32,
                if oop { 1.0 } else { 0.0 },
                ((eq[c] - range_eq) * ln_spr) as f32,
            ]);
            debug_assert_eq!(v.len(), INPUTS);
            v
        })
        .collect()
}

/// [`rows`] with the two [`icm_features`] (the player's, then the other's) at the end.
pub fn rows_icm(own: &[f64], opp: &[f64], spr: f64, oop: bool, icm: [f64; 2], compat: Compat) -> Vec<Vec<f32>> {
    let mut r = rows(own, opp, spr, oop, compat);
    for v in &mut r {
        v.extend([icm[0] as f32, icm[1] as f32]);
    }
    r
}

/// [`rows`] with the [`tournament_features`] of the player, then of the other, at the end.
pub fn rows_tour(own: &[f64], opp: &[f64], spr: f64, oop: bool, f: [[f64; 4]; 2], compat: Compat) -> Vec<Vec<f32>> {
    let mut r = rows(own, opp, spr, oop, compat);
    for v in &mut r {
        v.extend(f[0].iter().chain(&f[1]).map(|&x| x as f32));
    }
    r
}

impl LeafNet {
    /// [`Self::predict`] of the tournament net, with the spot's [`tournament_features`] (out of
    /// position first): per player and class, postflop minus check-down value as a share of what
    /// the pot is worth to the player under the active valuation.
    pub fn predict_tour(&self, spot: &Spot, f: [[f64; 4]; 2], compat: Compat) -> Solved {
        let spr = spot.spr();
        let mut delta = vec![vec![0.0; NUM_CLASSES]; 2];
        for (k, &i) in spot.order.iter().enumerate().take(2) {
            let own = &spot.reach[i];
            let opp = &spot.reach[spot.order[1 - k]];
            // Held to what the training data spans: in prize units a class can lose more than the pot's
            // swing (the stacks behind), so the chip net's +-1 does not apply.
            for (c, y) in self.predict_rows(&rows_tour(own, opp, spr, k == 0, [f[k], f[1 - k]], compat)).into_iter().enumerate() {
                delta[i][c] = (y as f64).clamp(-3.0, 3.0);
            }
        }
        Solved { delta, checkdown_class: vec![], noise: vec![], checkdown: vec![0.0; 2], postflop: vec![0.0; 2], exploitability_pct: 0.0, largest_gain_pct: None, iterations: 0, seconds: 0.0 }
    }

    /// Inputs per row: [`INPUTS`] (chip net), [`INPUTS_ICM`] (ICM net) or [`INPUTS_TOUR`]
    /// (tournament net).
    pub fn inputs(&self) -> usize {
        self.mean.len()
    }

    /// [`Self::predict`] of the ICM net, with the spot's [`icm_features`] (out of position
    /// first, in `spot.order`): per player and class, postflop minus check-down value as a share
    /// of what the pot is worth to the player in prize money.
    pub fn predict_icm(&self, spot: &Spot, icm: [f64; 2], compat: Compat) -> Solved {
        let spr = spot.spr();
        let mut delta = vec![vec![0.0; NUM_CLASSES]; 2];
        for (k, &i) in spot.order.iter().enumerate().take(2) {
            let own = &spot.reach[i];
            let opp = &spot.reach[spot.order[1 - k]];
            for (c, y) in self.predict_rows(&rows_icm(own, opp, spr, k == 0, [icm[k], icm[1 - k]], compat)).into_iter().enumerate() {
                delta[i][c] = (y as f64).clamp(-1.0, 1.0);
            }
        }
        Solved { delta, checkdown_class: vec![], noise: vec![], checkdown: vec![0.0; 2], postflop: vec![0.0; 2], exploitability_pct: 0.0, largest_gain_pct: None, iterations: 0, seconds: 0.0 }
    }

    /// The ensemble's mean prediction for one row (already built by [`rows`]).
    pub fn predict_row(&self, x: &[f32]) -> f32 {
        let z: Vec<f32> = x.iter().zip(self.mean.iter().zip(&self.std)).map(|(v, (m, s))| (v - m) / s).collect();
        let mut acts = Vec::new();
        self.nets.iter().map(|n| n.forward(&z, &mut acts)).sum::<f32>() / self.nets.len() as f32
    }

    /// [`Self::predict_row`] of many rows, 8 at a time through [`Mlp::forward_rows`]: the same
    /// bits as one row at a time (test `batched_rows_predict_the_same_bits`).
    pub fn predict_rows(&self, xs: &[Vec<f32>]) -> Vec<f32> {
        const R: usize = 8;
        let n = self.mean.len();
        let mut out = Vec::with_capacity(xs.len());
        for chunk in xs.chunks(R) {
            let mut z = vec![[0.0f32; R]; n];
            for (r, x) in chunk.iter().enumerate() {
                for (j, (v, (m, s))) in x.iter().zip(self.mean.iter().zip(&self.std)).enumerate() {
                    z[j][r] = (v - m) / s;
                }
            }
            let each: Vec<[f32; R]> = self.nets.iter().map(|net| net.forward_rows(&z)).collect();
            for r in 0..chunk.len() {
                out.push(each.iter().map(|y| y[r]).sum::<f32>() / self.nets.len() as f32);
            }
        }
        out
    }

    /// Per player of a 2-way spot (in `players` order) and class: the predicted postflop minus
    /// check-down value, share of the pot, as an exact solve's [`Solved`] would hold it.
    pub fn predict(&self, spot: &Spot, compat: Compat) -> Solved {
        let spr = spot.spr();
        let mut delta = vec![vec![0.0; NUM_CLASSES]; 2];
        for (k, &i) in spot.order.iter().enumerate().take(2) {
            let own = &spot.reach[i];
            let opp = &spot.reach[spot.order[1 - k]];
            for (c, y) in self.predict_rows(&rows(own, opp, spr, k == 0, compat)).into_iter().enumerate() {
                // A prediction is held to what a class can win or lose against the check-down.
                delta[i][c] = (y as f64).clamp(-1.0, 1.0);
            }
        }
        Solved { delta, checkdown_class: vec![], noise: vec![], checkdown: vec![0.0; 2], postflop: vec![0.0; 2], exploitability_pct: 0.0, largest_gain_pct: None, iterations: 0, seconds: 0.0 }
    }

    /// Sets every weight and bias below the smallest normal f32 (1.2e-38) to 0 (GTOpen PR #227's
    /// first step, re-implemented): x86 processors multiply subnormal numbers on a slow path, and
    /// a term that small cannot move a sum of the net's sizes. The shipped file has 56 of 19,685
    /// and no dead hidden unit (test `shipped_net_has_no_dead_weight`); the outputs are the same
    /// to the bit (`flushing_subnormals_keeps_every_output`). The file itself is not changed.
    pub fn flush_subnormals(&mut self) {
        for x in self.nets.iter_mut().flat_map(|n| n.params.iter_mut().flatten()) {
            if x.is_subnormal() {
                *x = 0.0;
            }
        }
    }

    /// The `.tdat` bytes: meta JSON (architecture, normalisation, provenance) and the weights.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut meta = self.meta.clone();
        meta["inputs"] = serde_json::json!(self.mean.len());
        let shape = Shape { mean: self.mean.clone(), std: self.std.clone(), nets: self.nets.iter().map(|n| n.sizes.clone()).collect() };
        if let (Some(m), serde_json::Value::Object(shape)) = (meta.as_object_mut(), serde_json::json!(shape)) {
            m.extend(shape);
        }
        let mut weights: Vec<u8> = Vec::new();
        let mut count = 0u64;
        for n in &self.nets {
            for p in &n.params {
                for x in p {
                    weights.extend(x.to_le_bytes());
                    count += 1;
                }
            }
        }
        let mut c = crate::native::Container::new(KIND_LEAFNET, meta);
        c.sections.push(crate::native::Section {
            tag: *b"WGTS",
            codec: crate::native::CODEC_RAW,
            filter: crate::native::FILTER_NONE,
            width: 4,
            count,
            raw_len: weights.len() as u64,
            stored: std::borrow::Cow::Owned(weights),
        });
        c.to_bytes()
    }

    /// A hash of everything a prediction uses: the layer sizes, the inputs' scales and every weight.
    pub fn fingerprint(&self) -> String {
        let mut bits = String::new();
        let mut add = |v: &[f32]| v.iter().for_each(|x| bits.push_str(&format!("{:08x}", x.to_bits())));
        add(&self.mean);
        add(&self.std);
        self.nets.iter().flat_map(|n| &n.params).for_each(|p| add(p));
        super::key_of(&format!("{:?}|{bits}", self.nets.iter().map(|n| &n.sizes).collect::<Vec<_>>()))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<LeafNet, String> {
        let c = crate::native::Container::parse(bytes)?;
        if c.kind != KIND_LEAFNET {
            return Err("not a leaf-net file".into());
        }
        let Shape { mean, std, nets: layers } = theta_runtime::words::part(&c.meta).map_err(|e| format!("the leaf net's file: {e}"))?;
        if !(mean.len() == INPUTS || mean.len() == INPUTS_ICM || mean.len() == INPUTS_TOUR || mean.len() == super::leafnet3::INPUTS3) || std.len() != mean.len() {
            return Err(format!("the leaf net has {} inputs; this theta builds {INPUTS} (chips), {INPUTS_ICM} (ICM), {INPUTS_TOUR} (tournament) or {} (three players)", mean.len(), super::leafnet3::INPUTS3));
        }
        let s = c.section(b"WGTS")?;
        if s.codec != crate::native::CODEC_RAW {
            return Err("leaf-net weights must be stored raw".into());
        }
        let w: Vec<f32> = s.stored.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut at = 0;
        let mut nets = Vec::new();
        for sizes in layers {
            let mut params = Vec::new();
            for l in sizes.windows(2) {
                let n = l[0] * l[1] + l[1];
                params.push(w.get(at..at + n).ok_or("the weights end early")?.to_vec());
                at += n;
            }
            nets.push(Mlp { sizes, params });
        }
        let mut net = LeafNet { mean, std, nets, meta: c.meta.clone() };
        net.flush_subnormals();
        Ok(net)
    }
}

/// What a leaf net's file says that a prediction needs, beside the words on how it was trained.
#[derive(serde::Serialize, serde::Deserialize)]
struct Shape {
    mean: Vec<f32>,
    std: Vec<f32>,
    /// By net, the sizes of its layers.
    nets: Vec<Vec<usize>>,
}

/// The nets this process values flops with, by their contents (each net's weights and scales hashed): a part of every
/// cache key whose answer a net made. The nets can change without the program changing (`THETA_LEAFNET`, `_ICM`, `_TOUR`,
/// `THETA_LEAFNET3`; the three-player net also reads the chip net, for its 2-way prior).
pub fn identity() -> String {
    let name = |net: Result<Option<&LeafNet>, String>| match net {
        Ok(Some(n)) => n.fingerprint(),
        Ok(None) => "none".into(),
        Err(e) => e,
    };
    format!(
        "{}|{}|{}|{}",
        name(shipped().map(Some)),
        name(shipped_icm().map(Some)),
        name(shipped_tour()),
        name(super::leafnet3::shipped3().map(Some))
    )
}

/// The leaf net theta ships (`data/leafnet.tdat`), or the file named by `THETA_LEAFNET`.
pub fn shipped() -> Result<&'static LeafNet, String> {
    static NET: std::sync::OnceLock<Result<LeafNet, String>> = std::sync::OnceLock::new();
    NET.get_or_init(|| match theta_runtime::environment::LEAFNET.get() {
        Some(path) => std::fs::read(&path)
            .map_err(|e| format!("THETA_LEAFNET: {e}"))
            .and_then(|b| LeafNet::from_bytes(&b))
            .and_then(|n| if n.inputs() == INPUTS { Ok(n) } else { Err(format!("THETA_LEAFNET: a net of {} inputs, not the chip net's {INPUTS}", n.inputs())) }),
        None => LeafNet::from_bytes(include_bytes!("../../data/leafnet.tdat")),
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// The ICM leaf net theta ships (`data/leafnet_icm.tdat`, [`INPUTS_ICM`] inputs), or the file named by
/// `THETA_LEAFNET_ICM`: per class, postflop minus check-down value as a share of what the pot is worth to
/// the player in prize money, learned from exact flop solves under tournament payouts
/// (results/gtopen2_2026-12-16, section 4).
pub fn shipped_icm() -> Result<&'static LeafNet, String> {
    static NET: std::sync::OnceLock<Result<LeafNet, String>> = std::sync::OnceLock::new();
    NET.get_or_init(|| {
        let net = match theta_runtime::environment::LEAFNET_ICM.get() {
            Some(path) => std::fs::read(&path).map_err(|e| format!("THETA_LEAFNET_ICM: {e}")).and_then(|b| LeafNet::from_bytes(&b)),
            None => LeafNet::from_bytes(include_bytes!("../../data/leafnet_icm.tdat")),
        }?;
        if net.inputs() != INPUTS_ICM {
            return Err(format!("the ICM leaf net has {} inputs, not {INPUTS_ICM}", net.inputs()));
        }
        Ok(net)
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// The tournament leaf net ([`INPUTS_TOUR`] inputs, fed [`tournament_features`] of any valuation's value
/// curve: ICM, MTT ICM, FGS, bounties), from `THETA_LEAFNET_TOUR`, else the one theta ships
/// (`data/leafnet_tour.tdat`); `None` when neither exists.
pub fn shipped_tour() -> Result<Option<&'static LeafNet>, String> {
    static NET: std::sync::OnceLock<Result<Option<LeafNet>, String>> = std::sync::OnceLock::new();
    NET.get_or_init(|| {
        let net = match theta_runtime::environment::LEAFNET_TOUR.get() {
            Some(path) => std::fs::read(&path).map_err(|e| format!("THETA_LEAFNET_TOUR: {e}")).and_then(|b| LeafNet::from_bytes(&b))?,
            None => match SHIPPED_TOUR {
                Some(bytes) => LeafNet::from_bytes(bytes)?,
                None => return Ok(None),
            },
        };
        if net.inputs() != INPUTS_TOUR {
            return Err(format!("the tournament leaf net has {} inputs, not {INPUTS_TOUR}", net.inputs()));
        }
        Ok(Some(net))
    })
    .as_ref()
    .map(|n| n.as_ref())
    .map_err(|e| e.clone())
}

/// The tournament net compiled in (results/leafnet_fgs_2026-12-20, "Step 2": v2, 60 epochs).
const SHIPPED_TOUR: Option<&[u8]> = Some(include_bytes!("../../data/leafnet_tour.tdat"));

/// The fingerprint of the `net` ("chip", "icm", "tournament") compiled in, whatever file is in use: whether a hand was solved with the net whose errors
/// were measured.
pub fn compiled_in(net: &str) -> Option<&'static str> {
    static PRINTS: std::sync::OnceLock<[Option<String>; 3]> = std::sync::OnceLock::new();
    let print = |bytes: &[u8]| LeafNet::from_bytes(bytes).ok().map(|n| n.fingerprint());
    let prints = PRINTS.get_or_init(|| {
        [print(include_bytes!("../../data/leafnet.tdat")), print(include_bytes!("../../data/leafnet_icm.tdat")), SHIPPED_TOUR.and_then(print)]
    });
    let at = ["chip", "icm", "tournament"].iter().position(|n| *n == net)?;
    prints[at].as_deref()
}

/// The training / held-out split of the leaf net's spots (after GTOpen PR #222, "held-out
/// positions never reach training"; theta's own rule). A **position** is the pair of ranges
/// (`oop`, `ip`, the weights to 1e-6): the same ranges at another stack-to-pot ratio, on another
/// flop or under other solver settings are the same position. Rules, with no switch to turn them
/// off:
///
/// - exact repeats (same ranges, SPR and flop, and the same tournament if any: the same spot solved
///   again) are kept once;
/// - a position is held out when any of its spots is (spot number `n % 10 == 9`), so a position
///   is never on both sides;
/// - `keep_training` (the learning curve's subsampling) only ever drops training spots;
/// - a subgame sample (`source: sub`, with its parent's `n` and `parent`) is in its parent's position.
///
/// The counts are printed by the trainer and stored in the net's meta (`split`).
pub struct Split {
    /// Index into the input lines and whether it is held out, for every spot kept.
    pub spots: Vec<(usize, bool)>,
    pub read: usize,
    pub duplicates_dropped: usize,
    pub positions: usize,
    pub heldout_positions: usize,
    pub heldout_spots: usize,
    /// Training spots held out only because their position also has a held-out spot.
    pub moved_to_heldout: usize,
    pub subsampled_out: usize,
}

impl Split {
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({"rule": "a position (the two ranges) is held out when any of its spots has n % 10 == 9; exact repeats (ranges, SPR, flop) kept once",
            "spots_read": self.read, "duplicates_dropped": self.duplicates_dropped, "positions": self.positions,
            "heldout_positions": self.heldout_positions, "heldout_spots": self.heldout_spots,
            "moved_to_heldout": self.moved_to_heldout, "subsampled_out": self.subsampled_out,
            "training_spots": self.spots.iter().filter(|s| !s.1).count()})
    }
}

/// The form of a training line (`theta datagen export`). A line of another form, or without a number, is refused.
pub const LINE_FORM: u64 = 1;

/// What a label was made for: `theta datagen export` writes it into every line, and a net trained on lines says it of itself.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct MadeFor {
    pub poker_game: String,
    pub betting: String,
    pub net: String,
    /// Who see the flop.
    pub pot_players: usize,
    pub start: String,
    pub payoff: String,
    pub game: String,
    pub tree: String,
    pub ante: f64,
    pub ante_type: String,
    pub rake: bool,
    pub bunching: String,
    /// The payoff model, the method its solve used and who chose it. None: chips.
    pub model: Option<String>,
    pub method: Option<String>,
    pub method_chosen: Option<String>,
    pub rules: String,
}

/// What a training line says of itself beside its numbers, which the trainers read.
#[derive(serde::Deserialize)]
struct Line {
    net: String,
    pot_players: usize,
    payoff: String,
    start: String,
    mix: serde_json::Value,
    label_version: LabelVersion,
    made_for: MadeFor,
    /// Anything but false: no label.
    trial: Option<bool>,
}

#[derive(serde::Deserialize)]
struct LabelVersion {
    version: serde_json::Value,
}

impl Line {
    /// Err: a line `theta datagen export` did not write.
    fn read(line: &serde_json::Value) -> Result<Line, String> {
        #[derive(serde::Deserialize)]
        struct Form {
            form: Option<serde_json::Value>,
        }
        let of_form = match theta_runtime::words::part::<Form>(line)?.form {
            Some(f) if f == LINE_FORM => None,
            Some(f) => Some(format!("it is of form {f}, this program reads form {LINE_FORM}")),
            None => Some("it has no form number: a line of an older generator, whose data are not trained on any more".into()),
        };
        if let Some(why) = of_form {
            return Err(why + " (make the data with theta datagen worker and theta datagen export)");
        }
        let l: Line = theta_runtime::words::part(line)?;
        let m = &l.made_for;
        if (&l.net, l.pot_players, &l.payoff, &l.start) != (&m.net, m.pot_players, &m.payoff, &m.start) {
            return Err(format!("the line says {} {} {}, it was made for {}", l.net, l.pot_players, l.payoff, serde_json::json!(m)));
        }
        Ok(l)
    }

    /// The net it is data for. What no net of today has seen (a spot that starts on the turn, rake, the folded players' cards out of the deck) stands in it.
    fn kind(&self) -> String {
        let MadeFor { net, start, rake, bunching, .. } = &self.made_for;
        let unseen = [(format!(" from the {start}"), start != "flop"), (" with rake".into(), *rake), (format!(" with bunching ({bunching})"), bunching != "none")];
        unseen.into_iter().filter(|(_, is)| *is).fold(net.clone(), |net, (what, _)| net + &what)
    }
}

/// Refuses data of another kind than the net being trained: a flop leaf net for `pot_players`-way pots that
/// learns from `payoffs` (e.g. 3-way ICM lines fed to a 2-way chip net), and lines made with other bets or other rules than
/// the first one's. Err names how many lines and the first. Ok: what the lines were made for, for the net's own meta: the
/// bets and rules they share, and every payoff method, ante and mix among them.
pub fn refuse_other_kinds(lines: &[serde_json::Value], pot_players: usize, payoffs: &[&str]) -> Result<serde_json::Value, String> {
    let wrong = |what: &str, k: usize, i: usize, why: String| Err(format!("wrong_net: {k} of {} lines {what} (flop-leaf, {pot_players}-way pots, payoffs {}); the first: line {}, number {}: {why}", lines.len(), payoffs.join("/"), i + 1, lines[i]["n"]));
    let (mut read, mut bad) = (Vec::with_capacity(lines.len()), vec![]);
    for (i, l) in lines.iter().enumerate() {
        match Line::read(l) {
            Err(why) => bad.push((i, why)),
            Ok(l) if l.kind() != "flop-leaf" || l.pot_players != pot_players || !payoffs.contains(&l.payoff.as_str()) => bad.push((i, format!("{}, {}-way pot, {}", l.kind(), l.pot_players, l.payoff))),
            Ok(l) => read.push(l),
        }
    }
    if let Some((i, why)) = bad.first() {
        return wrong("are not data for this net", bad.len(), *i, why.clone());
    }
    let trials = |l: &Line| l.trial != Some(false);
    if let Some(i) = read.iter().position(trials).filter(|_| std::env::var("LEAFNET_TRIAL").as_deref() != Ok("1")) {
        return wrong("are trials, no labels", read.iter().filter(|l| trials(l)).count(), i, "its solver is on no list of label versions (LEAFNET_TRIAL=1 trains a net on trials, to see that it can)".into());
    }
    let Some(Line { made_for: first, .. }) = read.first() else { return Err("no lines of data".into()) };
    type Word = fn(&MadeFor) -> &String;
    let one_of: [(&str, Word); 4] = [("poker_game", |m| &m.poker_game), ("betting", |m| &m.betting), ("tree", |m| &m.tree), ("rules", |m| &m.rules)];
    for (k, of) in one_of {
        let other: Vec<usize> = (0..read.len()).filter(|&i| of(&read[i].made_for) != of(first)).collect();
        if let Some(&i) = other.first() {
            return wrong(&format!("were made with another {k} than the first line's, and one net learns one"), other.len(), i, format!("{:?} beside {:?}", of(&read[i].made_for), of(first)));
        }
    }
    let all = |f: &dyn Fn(&Line) -> String| read.iter().map(f).collect::<std::collections::BTreeSet<String>>();
    let word = |v: &serde_json::Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    Ok(serde_json::json!({
        "net": "flop-leaf", "poker_game": first.poker_game, "betting": first.betting, "pot_players": pot_players, "tree": first.tree, "rules": first.rules, "line_form": LINE_FORM, "trials": read.iter().any(trials),
        "payoffs": all(&|l| l.payoff.clone()), "methods": all(&|l| match (&l.made_for.model, &l.made_for.method) {
            (None, _) => "chips".into(),
            (Some(m), None) => m.clone(),
            (Some(m), Some(by)) => format!("{m} {by}"),
        }),
        "antes": all(&|l| l.made_for.ante_type.clone()), "mixes": all(&|l| word(&l.mix)), "label_versions": all(&|l| word(&l.label_version.version)),
    }))
}

/// The position key of a spot line (the two ranges, to 1e-6).
pub fn position_key(line: &serde_json::Value) -> Vec<i64> {
    let q = |v: &serde_json::Value| -> Vec<i64> { v.as_array().map(|a| a.iter().map(|x| (x.as_f64().unwrap_or(0.0) * 1e6).round() as i64).collect()).unwrap_or_default() };
    let mut k = q(&line["oop"]);
    k.push(i64::MIN);
    k.extend(q(&line["ip"]));
    k
}

/// Splits the spot lines (see [`Split`]). `keep_training(n)` says whether a training spot of
/// number `n` is used (always true outside a learning curve).
pub fn split(lines: &[serde_json::Value], keep_training: impl Fn(u64) -> bool) -> Split {
    use std::collections::{HashMap, HashSet};
    // Subgame samples (`source: sub`, results/leafnet_fast_2026-12-21) belong to their parent's family: they take the
    // parent's position key (its ranges), so a parent and its children are always on the same side.
    let is_sub = |l: &serde_json::Value| l["source"].as_str() == Some("sub");
    let parent_key: HashMap<u64, Vec<i64>> =
        lines.iter().filter(|l| !is_sub(l)).filter_map(|l| Some((l["n"].as_u64()?, position_key(l)))).collect();
    let key_of = |l: &serde_json::Value| -> Vec<i64> {
        if is_sub(l) {
            if let Some(k) = l["parent"].as_u64().and_then(|n| parent_key.get(&n)) {
                return k.clone();
            }
        }
        position_key(l)
    };
    let keys: Vec<Vec<i64>> = lines.iter().map(key_of).collect();
    let mut seen: HashSet<(Vec<i64>, i64, String)> = HashSet::new();
    let mut unique = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let spr = (l["spr"].as_f64().unwrap_or(0.0) * 1e6).round() as i64;
        // A spot under tournament payouts (the ICM net's data) is another spot than the chip game
        // on the same ranges, SPR and flop.
        let mut flop = l["flop"].as_str().unwrap_or("").to_string();
        for k in ["icm", "tour"] {
            if let Some(t) = l.get(k).filter(|t| !t.is_null()) {
                flop = format!("{flop}|{k}|{t}|{}", l["pot"]);
            }
        }
        if is_sub(l) {
            flop = format!("{flop}|sub|{}", l["path"].as_str().unwrap_or(""));
        }
        if seen.insert((keys[i].clone(), spr, flop)) {
            unique.push(i);
        }
    }
    let mut held: HashMap<Vec<i64>, bool> = HashMap::new();
    for &i in &unique {
        let h = lines[i]["n"].as_u64().unwrap_or(0) % 10 == 9;
        *held.entry(keys[i].clone()).or_insert(false) |= h;
    }
    let (mut spots, mut moved, mut sub) = (Vec::new(), 0, 0);
    for &i in &unique {
        let n = lines[i]["n"].as_u64().unwrap_or(0);
        let h = held[&keys[i]];
        if h && n % 10 != 9 {
            moved += 1;
        }
        if !h && !keep_training(n) {
            sub += 1;
            continue;
        }
        spots.push((i, h));
    }
    Split {
        read: lines.len(),
        duplicates_dropped: lines.len() - unique.len(),
        positions: held.len(),
        heldout_positions: held.values().filter(|&&h| h).count(),
        heldout_spots: spots.iter().filter(|s| s.1).count(),
        moved_to_heldout: moved,
        subsampled_out: sub,
        spots,
    }
}

#[cfg(test)]
mod tests {
    /// A line as `theta datagen export` writes it, of a two-player chip flop.
    fn exported(n: u64) -> serde_json::Value {
        serde_json::json!({"form": super::LINE_FORM, "n": n, "mix": 3, "net": "flop-leaf", "pot_players": 2, "payoff": "chip", "start": "flop", "oop": [], "ip": [], "label_version": {"version": 1}, "trial": false,
            "made_for": {"poker_game": "holdem", "betting": "no_limit", "net": "flop-leaf", "pot_players": 2, "start": "flop", "payoff": "chip", "game": "any", "tree": "t", "rules": "fixed", "rake": false, "bunching": "none", "ante": 1.0, "ante_type": "big_blind_ante_first", "model": null, "method": null, "method_chosen": null}})
    }

    fn of(n: u64, players: usize, payoff: &str) -> serde_json::Value {
        let mut l = exported(n);
        for part in ["", "/made_for"] {
            let p = l.pointer_mut(part).unwrap();
            (p["pot_players"], p["payoff"]) = (players.into(), payoff.into());
        }
        l
    }

    /// Each net takes lines of its own kind, made with one bet tree and one set of rules, and says in its meta what they were made for.
    #[test]
    fn data_of_another_kind_is_refused() {
        use serde_json::json;
        let refused = |l: serde_json::Value, players: usize, pays: &[&str]| super::refuse_other_kinds(&[of(1, players, pays[0]), l], players, pays).unwrap_err();
        let m = super::refuse_other_kinds(&[exported(1), exported(2)], 2, &["chip"]).unwrap();
        assert_eq!((&m["tree"], &m["antes"]), (&json!("t"), &json!(["big_blind_ante_first"])));
        super::refuse_other_kinds(&[exported(1), of(2, 2, "icm")], 2, &["chip", "icm"]).unwrap();
        super::refuse_other_kinds(&[of(1, 3, "chip")], 3, &["chip"]).unwrap();
        for bad in [of(2, 2, "icm"), of(2, 2, "fgs"), of(2, 3, "chip"), of(2, 3, "icm")] {
            assert!(refused(bad, 2, &["chip"]).starts_with("wrong_net: 1 of 2"));
        }
        assert!(refused(exported(2), 3, &["chip"]).contains("2-way pot"));
        for (k, v) in [("start", json!("turn")), ("net", json!("turn-leaf")), ("rake", json!(true)), ("bunching", json!("exact"))] {
            let mut l = exported(2);
            l["made_for"][k] = v.clone();
            if l.get(k).is_some() {
                l[k] = v;
            }
            assert!(refused(l, 2, &["chip", "icm", "fgs"]).contains("wrong_net"), "{k}");
        }
        for (k, v) in [("poker_game", json!("omaha")), ("betting", json!("pot_limit")), ("tree", json!("other bets")), ("rules", json!("hrc"))] {
            let mut l = exported(2);
            l["made_for"][k] = v;
            assert!(refused(l, 2, &["chip"]).contains(&format!("another {k}")), "{k}");
        }
    }

    /// A line of an older generator, or one that does not say what it was made for, is refused in words.
    #[test]
    fn lines_the_exporter_did_not_write_are_refused() {
        use serde_json::json;
        let refused = |l: serde_json::Value| super::refuse_other_kinds(&[l], 2, &["chip"]).unwrap_err();
        assert!(refused(json!({"n": 1, "flop": "Kc9d5h", "oop": [], "ip": []})).contains("older generator"));
        assert!(refused(json!({"n": 5, "tags": {"net": "flop-leaf", "pot_players": 2, "payoff": "chip"}})).contains("older generator"));
        let mut l = exported(1);
        l["form"] = json!(2);
        assert!(refused(l).contains("form 2"));
        for k in ["poker_game", "betting", "net", "pot_players", "start", "payoff", "tree", "rules", "rake", "bunching"] {
            let mut l = exported(1);
            l["made_for"].as_object_mut().unwrap().remove(k);
            assert!(refused(l).contains(&format!("made_for: missing field `{k}`")), "{k}");
        }
        for t in [json!(true), json!(null)] {
            let mut l = exported(1);
            l["trial"] = t;
            assert!(refused(l).contains("no labels"));
        }
        let mut l = exported(1);
        l["payoff"] = json!("icm");
        assert!(refused(l).contains("it was made for"));
        assert!(super::refuse_other_kinds(&[], 2, &["chip"]).is_err());
    }

    /// The same ranges, SPR and flop for chips, under ICM and under FGS are three spots; each a second time is a repeat.
    #[test]
    fn a_split_keeps_spots_that_differ_only_in_what_they_pay() {
        use serde_json::json;
        let line = |n: u64, k: &str| {
            let mut l = json!({"n": n, "oop": [1.0], "ip": [0.5], "spr": 2.0, "flop": "Kc9d5h", "pot": 10.0});
            if !k.is_empty() {
                l[k] = json!({"features": [[0.1], [0.2]]});
            }
            l
        };
        let s = super::split(&[line(1, ""), line(2, "icm"), line(3, "tour"), line(4, "tour"), line(5, "")], |_| true);
        assert_eq!((s.spots.len(), s.duplicates_dropped), (3, 2));
    }

    /// Chips (a linear value) and winner-take-all heads-up (ICM = chips) give features 0; the
    /// ICM features of a table agree with the curve read off the same formula; a bubble makes
    /// losing the stack behind cost more than winning it adds (feature 2 above feature 1).
    #[test]
    fn tournament_features_measure_the_payoff_pressure() {
        let chips = super::tournament_features(6.0, [30.0, 40.0], |p, s| if p == 0 { s } else { 76.0 - s });
        assert!(chips.iter().flatten().all(|x| x.abs() < 1e-12), "{chips:?}");
        let wta = super::tournament_features_icm(6.0, [30.0, 40.0], &[], &[1.0]);
        assert!(wta.iter().flatten().all(|x| x.abs() < 1e-9), "{wta:?}");
        let bubble = super::tournament_features_icm(6.0, [30.0, 30.0], &[30.0, 30.0], &[0.5, 0.3, 0.2]);
        for p in 0..2 {
            assert!(bubble[p][1] > bubble[p][0], "losing costs more than winning adds: {bubble:?}");
            assert!(bubble[p].iter().all(|x| x.is_finite() && x.abs() <= 5.0));
        }
    }

    /// The features of a whole field: a 180-player field is valued (until 2026-12-24 the subset recursion was asked for
    /// 2^180 states and the process aborted), 11 to 14 players as the recursion does, and up to 10 the recursion's bits.
    #[test]
    fn features_of_a_field_of_any_size() {
        let (pot, behind) = (6.0, [20.0, 32.0]);
        for left in [2usize, 3, 6, 10, 11, 14, 180] {
            let others: Vec<f64> = (0..left - 2).map(|k| 5.0 + (k * 37 % 60) as f64).collect();
            let payouts: Vec<f64> = (0..(left * 3 / 20).max(2)).map(|k| 1.0 / (k + 3) as f64).collect();
            let icm = super::icm_features(pot, behind, &others, &payouts);
            let tour = super::tournament_features_icm(pot, behind, &others, &payouts);
            assert!(icm.iter().chain(tour.iter().flatten()).all(|x| x.is_finite() && x.abs() < 5.0), "{left}: {icm:?} {tour:?}");
            if left > 14 {
                continue;
            }
            let subsets = |stacks: [f64; 2], p: usize| crate::equity::icm_with_busted(&[&stacks[..], &others[..]].concat(), &payouts)[p];
            let old = super::tournament_features(pot, behind, |p, s| subsets([s.max(0.0), (behind[0] + behind[1] + pot - s).max(0.0)], p));
            let value = |p: usize, winner: usize, extra: f64| {
                let mut s = behind;
                s[winner] += pot + extra;
                s[1 - winner] -= extra;
                subsets(s, p)
            };
            for p in 0..2 {
                let ratio = (value(p, p, 20.0) - value(p, p, 0.0)) / (value(p, 1 - p, 0.0) - value(p, 1 - p, 20.0));
                let want = libm::log(ratio).clamp(-5.0, 5.0);
                let same = |x: f64, y: f64| if left <= 10 { x.to_bits() == y.to_bits() } else { (x - y).abs() < 1e-9 };
                assert!(same(icm[p], want), "{left}: {} vs {want}", icm[p]);
                assert!((0..4).all(|k| same(tour[p][k], old[p][k])), "{left}: {tour:?} vs {old:?}");
            }
        }
    }

    /// The shipped tournament net loads, has the tournament inputs, and gives finite values for a
    /// chip-like and a bubble spot.
    #[test]
    fn shipped_tournament_net_loads() {
        let net = super::shipped_tour().unwrap().expect("a shipped tournament net");
        assert_eq!(net.inputs(), super::INPUTS_TOUR);
        let range: Vec<f64> = (0..crate::hands::NUM_CLASSES).map(|c| if c % 3 == 0 { 1.0 } else { 0.3 }).collect();
        let spot = super::Spot { node: 0, path: "t".into(), players: vec![0, 1], order: vec![1, 0], pot: 6.0, behind: vec![27.0, 27.0], reach: vec![range.clone(), range], frequency: 1.0 };
        for f in [[[0.0; 4]; 2], super::tournament_features_icm(6.0, [27.0, 27.0], &[30.0, 30.0], &[0.5, 0.3, 0.2])] {
            let s = net.predict_tour(&spot, f, super::Compat::Fixed);
            assert!(s.delta.iter().flatten().all(|x| x.is_finite() && x.abs() <= 3.0));
        }
    }

    #[test]
    fn tanh_det_is_close_to_tanh() {
        let mut worst = 0.0f64;
        for i in 0..400_000 {
            let x = -12.0 + i as f32 * 6e-5;
            worst = worst.max((super::tanh_det(x) as f64 - (x as f64).tanh()).abs());
        }
        assert!(worst < 2e-7, "{worst}");
        assert_eq!(super::tanh_det(0.0), 0.0);
        assert_eq!(super::tanh_det(20.0), 1.0);
        assert_eq!(super::tanh_det(-20.0), -1.0);
        // Pinned bits: plain IEEE arithmetic gives these on every machine (a change here is a change of answers).
        let bits: Vec<u32> = [-3.0f32, -0.5, 0.001, 0.25, 1.0, 2.5].iter().map(|&x| super::tanh_det(x).to_bits()).collect();
        assert_eq!(bits, PINNED_TANH_BITS, "{bits:x?}");
    }
    const PINNED_TANH_BITS: [u32; 6] = [0xbf7e_bbe9, 0xbeec_9a9e, 0x3a83_1200, 0x3e7a_cbf4, 0x3f42_f7d6, 0x3f7c_92c1];

    use super::*;

    fn line(n: u64, oop: f64, ip: f64, spr: f64, flop: &str) -> serde_json::Value {
        serde_json::json!({"n": n, "oop": vec![oop; NUM_CLASSES], "ip": vec![ip; NUM_CLASSES], "spr": spr, "flop": flop})
    }

    /// No position is ever on both sides: the same ranges solved again (another seed, another SPR,
    /// another flop) follow a held-out spot, exact repeats are dropped, subsampling never touches
    /// the held-out side.
    #[test]
    fn split_keeps_held_out_positions_out_of_training() {
        let lines = vec![
            line(0, 0.5, 0.4, 3.0, "Kc9d5c"),
            line(1, 0.5, 0.4, 3.0, "Kc9d5c"),  // exact repeat of 0: dropped
            line(9, 0.5, 0.4, 6.0, "2s2d7h"),  // held out, so the position of 0 is held out
            line(2, 0.3, 0.3, 3.0, "Kc9d5c"),  // training
            line(12, 0.3, 0.3, 5.0, "AhKd2c"), // same position, training
            line(19, 0.2, 0.9, 1.0, "Qs8h3d"), // held out alone
        ];
        let s = split(&lines, |_| true);
        assert_eq!(s.duplicates_dropped, 1);
        assert_eq!(s.positions, 3);
        assert_eq!(s.heldout_positions, 2);
        assert_eq!(s.moved_to_heldout, 1);
        assert_eq!(s.spots, vec![(0, true), (2, true), (3, false), (4, false), (5, true)]);
        let side: std::collections::HashMap<Vec<i64>, bool> = s.spots.iter().map(|&(i, h)| (position_key(&lines[i]), h)).collect();
        for &(i, h) in &s.spots {
            assert_eq!(side[&position_key(&lines[i])], h, "spot {i} on both sides");
        }
        // A learning curve drops only training spots.
        let s = split(&lines, |_| false);
        assert_eq!(s.spots.iter().filter(|x| !x.1).count(), 0);
        assert_eq!(s.heldout_spots, 3);
    }

    /// Subgame samples go where their parent goes (its position, whatever their own ranges), and a child's
    /// own number never moves a family: a held-out parent takes its children with it.
    #[test]
    fn split_keeps_subgame_families_together() {
        let sub = |parent: u64, r: f64, path: &str| {
            let mut l = line(parent, r, r, 1.0, "Kc9d5c");
            l["source"] = "sub".into();
            l["parent"] = parent.into();
            l["path"] = path.into();
            l
        };
        let lines = vec![
            line(9, 0.5, 0.4, 3.0, "Kc9d5c"), // held out
            sub(9, 0.11, "r:0:c:c:2h"),
            sub(9, 0.12, "r:0:c:c:3h"),
            line(3, 0.3, 0.3, 3.0, "Kc9d5c"), // training
            sub(3, 0.13, "r:0:c:c:2h"),
            sub(3, 0.13, "r:0:c:c:2h"), // exact repeat: dropped
        ];
        let s = split(&lines, |_| true);
        assert_eq!(s.duplicates_dropped, 1);
        assert_eq!(s.positions, 2);
        assert_eq!(s.spots, vec![(0, true), (1, true), (2, true), (3, false), (4, false)]);
    }

    /// The shipped data (results/leafnet_2026-12-14): clean today, and the cost benchmark's spots,
    /// solved five times each, count once.
    #[test]
    fn shipped_data_split_is_clean() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../results/leafnet_2026-12-14");
        let mut lines = Vec::new();
        for f in ["data.jsonl", "data_bench.jsonl"] {
            let Ok(text) = std::fs::read_to_string(dir.join(f)) else { eprintln!("no {f}: skipped"); return };
            lines.extend(text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()));
        }
        let s = split(&lines, |_| true);
        assert_eq!(s.read, 204);
        assert_eq!(s.duplicates_dropped, 24, "B-E of the benchmark are byte-identical solves");
        assert_eq!(s.moved_to_heldout, 0, "no position had a spot on each side");
        assert_eq!(s.heldout_spots, 16);
        let mut side: std::collections::HashMap<Vec<i64>, bool> = Default::default();
        for &(i, h) in &s.spots {
            assert_eq!(*side.entry(position_key(&lines[i])).or_insert(h), h);
        }
    }

    /// The shipped file as written (no flush).
    fn shipped_raw() -> LeafNet {
        let c = crate::native::Container::parse(include_bytes!("../../data/leafnet.tdat")).unwrap();
        let mut net = LeafNet::from_bytes(include_bytes!("../../data/leafnet.tdat")).unwrap();
        let w: Vec<f32> = c.section(b"WGTS").unwrap().stored.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut at = 0;
        for p in net.nets.iter_mut().flat_map(|n| n.params.iter_mut()) {
            let len = p.len();
            p.copy_from_slice(&w[at..at + len]);
            at += len;
        }
        net
    }

    /// GTOpen PR #227 found nine in ten of its shipped nets' weights subnormal (about 1e-40, left
    /// by weight decay on unused units). theta's trainer decays weights lightly (1e-5) on small
    /// nets: the shipped file has 56 subnormal weights in 19,685 (flushed at load) and no dead
    /// hidden unit (every unit fed and read).
    #[test]
    fn shipped_net_has_no_dead_weight() {
        let raw = shipped_raw();
        let (mut total, mut subnormal, mut dead) = (0usize, 0usize, 0usize);
        for m in &raw.nets {
            for p in &m.params {
                total += p.len();
                subnormal += p.iter().filter(|x| x.is_subnormal()).count();
            }
            for l in 1..m.sizes.len() - 1 {
                let (i, o, next) = (m.sizes[l - 1], m.sizes[l], m.sizes[l + 1]);
                for u in 0..o {
                    let fed = m.params[l - 1][u * i..(u + 1) * i].iter().any(|&w| w.abs() >= f32::MIN_POSITIVE);
                    let read = (0..next).any(|k| m.params[l][k * o + u].abs() >= f32::MIN_POSITIVE);
                    dead += usize::from(!(fed && read));
                }
            }
        }
        assert_eq!((total, subnormal, dead), (19685, 56, 0));
        let loaded = shipped().unwrap();
        assert!(loaded.nets.iter().flat_map(|n| n.params.iter().flatten()).all(|x| !x.is_subnormal()));
    }

    /// Flushing the subnormal weights changes no output bit: every row of 400 made-up spots
    /// (thin and wide ranges, SPR 0.3-20, both positions).
    #[test]
    fn flushing_subnormals_keeps_every_output() {
        let (raw, flushed) = (shipped_raw(), shipped().unwrap());
        let mut k = 12345u64;
        let mut rnd = move || {
            k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (k >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut rows_checked = 0;
        for n in 0..400 {
            let (wa, wb) = (0.05 + 0.9 * rnd(), 0.05 + 0.9 * rnd());
            let own: Vec<f64> = (0..NUM_CLASSES).map(|_| if rnd() < wa { rnd() } else { 0.0 }).collect();
            let opp: Vec<f64> = (0..NUM_CLASSES).map(|_| if rnd() < wb { 1.0 } else { 0.0 }).collect();
            let spr = 0.3 * (20.0f64 / 0.3).powf(rnd());
            for x in rows(&own, &opp, spr, n % 2 == 0, Compat::Hrc) {
                assert_eq!(raw.predict_row(&x).to_bits(), flushed.predict_row(&x).to_bits());
                rows_checked += 1;
            }
        }
        assert_eq!(rows_checked, 400 * NUM_CLASSES);
    }

    /// `predict_rows` (8 rows side by side) gives `predict_row`'s bits, row by row, on 300
    /// made-up spots' rows (169 per spot, so the last chunk of each is partial).
    #[test]
    fn batched_rows_predict_the_same_bits() {
        let net = shipped().unwrap();
        let mut k = 99u64;
        let mut rnd = move || {
            k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (k >> 11) as f64 / (1u64 << 53) as f64
        };
        for n in 0..300 {
            let own: Vec<f64> = (0..NUM_CLASSES).map(|_| if rnd() < 0.5 { rnd() } else { 0.0 }).collect();
            let opp: Vec<f64> = (0..NUM_CLASSES).map(|_| if rnd() < 0.4 { 1.0 } else { 0.0 }).collect();
            let xs = rows(&own, &opp, 0.5 + 10.0 * rnd(), n % 2 == 1, Compat::Hrc);
            let batched = net.predict_rows(&xs);
            for (x, y) in xs.iter().zip(batched) {
                assert_eq!(net.predict_row(x).to_bits(), y.to_bits());
            }
        }
    }

    #[test]
    fn gradient_matches_finite_differences() {
        let net = Mlp::new(&[4, 5, 3, 1], 7);
        let x = [0.3f32, -0.7, 1.1, 0.2];
        let target = 0.4f32;
        let mut acts = Vec::new();
        let y = net.forward(&x, &mut acts);
        let mut grad: Vec<Vec<f32>> = net.params.iter().map(|p| vec![0.0; p.len()]).collect();
        net.backward(&acts, y - target, &mut grad);
        for l in 0..net.params.len() {
            for j in (0..net.params[l].len()).step_by(3) {
                let eps = 1e-3f32;
                let mut a = net.clone();
                a.params[l][j] += eps;
                let mut b = net.clone();
                b.params[l][j] -= eps;
                let la = 0.5 * (a.forward(&x, &mut Vec::new()) - target).powi(2);
                let lb = 0.5 * (b.forward(&x, &mut Vec::new()) - target).powi(2);
                let num = (la - lb) / (2.0 * eps);
                assert!((num - grad[l][j]).abs() < 2e-3, "layer {l} param {j}: {num} vs {}", grad[l][j]);
            }
        }
    }

    #[test]
    fn file_round_trip() {
        let net = LeafNet { mean: vec![0.1; INPUTS], std: vec![2.0; INPUTS], nets: vec![Mlp::new(&[INPUTS, 6, 6, 1], 1), Mlp::new(&[INPUTS, 6, 6, 1], 2)], meta: serde_json::json!({"note": "test"}) };
        let back = LeafNet::from_bytes(&net.to_bytes()).unwrap();
        let x: Vec<f32> = (0..INPUTS).map(|i| i as f32 * 0.05).collect();
        assert_eq!(net.predict_row(&x), back.predict_row(&x));
        // A spot: one row per class and player, every prediction finite and within the clamp.
        let range: Vec<f64> = (0..NUM_CLASSES).map(|c| if c % 3 == 0 { 1.0 } else { 0.0 }).collect();
        let spot = Spot { node: 0, path: String::new(), players: vec![0, 1], order: vec![0, 1], pot: 5.0, behind: vec![20.0, 20.0], reach: vec![range.clone(), range], frequency: 1.0 };
        let s = back.predict(&spot, Compat::Hrc);
        assert!(s.delta.iter().flatten().all(|x| x.is_finite() && x.abs() <= 1.0));
    }
}
