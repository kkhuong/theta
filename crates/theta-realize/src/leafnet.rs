//! Learned flop values ("leaf net"): a small neural net that predicts what theta-realize's exact
//! flop solves give, so a preflop solve can value heads-up flops without solving them.
//!
//! The idea is GTOpen's leaf net (github.com/MatthewPDingle/GTOpen, Apache-2.0: an ensemble of
//! two-hidden-layer MLPs trained on exact flop solves, docs/technical_reference.md "Preflop
//! continuation model"); this is theta's own, smaller design (docs/reference/leafnet.md):
//!
//! - one row per player and hand class: the class's features against the other range (the
//!   smoothing features of [`crate::features`]: a cubic in all-in equity, pair, suited, ranks, gaps),
//!   where the class sits in its own range by that equity, both ranges' widths and strength, the
//!   stack-to-pot ratio, and whether the player is out of position;
//! - the target is the class's postflop minus check-down value, as a share of the pot (the
//!   [`crate::Solved::delta`] an exact solve gives), learned from single-flop solves of random
//!   spots (`examples/leafnet_data.rs`), so the net learns the mean over flops;
//! - an ensemble of MLPs (inputs normalised, two tanh hidden layers, linear output), averaged;
//!   pure Rust, trained by `examples/leafnet_train.rs`, stored as a theta data file (`.tdat`,
//!   kind 3: the meta JSON holds the architecture, the normalisation and how it was trained; the
//!   `WGTS` section the f32 weights).

use crate::{equity_vs, features, Solved, Spot};
use theta_core::hands::{combos, NUM_CLASSES};

/// Kind of a leaf-net data file (theta-core `native`).
pub const KIND_LEAFNET: u16 = 3;

/// Inputs per row.
pub const INPUTS: usize = 31;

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
                *y = if l == last { s } else { s.tanh() };
            }
            acts.push(out);
        }
        acts[last + 1][0]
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

fn class_share() -> Vec<f64> {
    let t = combos();
    (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect()
}

/// The rows of one player: 169 input vectors, from his range, the other range, the stack-to-pot
/// ratio and whether he is out of position.
pub fn rows(own: &[f64], opp: &[f64], spr: f64, oop: bool) -> Vec<Vec<f32>> {
    let share = class_share();
    let strength = equity_vs(&vec![1.0; NUM_CLASSES]);
    let eq = equity_vs(opp);
    let width = |r: &[f64]| r.iter().zip(&share).map(|(w, s)| w * s).sum::<f64>().max(1e-9);
    let (own_w, opp_w) = (width(own), width(opp));
    let mean_strength = |r: &[f64], w: f64| r.iter().zip(&share).zip(&strength).map(|((x, s), e)| x * s * e).sum::<f64>() / w;
    let (own_s, opp_s) = (mean_strength(own, own_w), mean_strength(opp, opp_w));
    let range_eq = own.iter().zip(&share).zip(&eq).map(|((x, s), e)| x * s * e).sum::<f64>() / own_w;
    let ln_spr = spr.max(0.05).ln();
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

impl LeafNet {
    /// The ensemble's mean prediction for one row (already built by [`rows`]).
    pub fn predict_row(&self, x: &[f32]) -> f32 {
        let z: Vec<f32> = x.iter().zip(self.mean.iter().zip(&self.std)).map(|(v, (m, s))| (v - m) / s).collect();
        let mut acts = Vec::new();
        self.nets.iter().map(|n| n.forward(&z, &mut acts)).sum::<f32>() / self.nets.len() as f32
    }

    /// Per player of a heads-up spot (in `players` order) and class: the predicted postflop minus
    /// check-down value, share of the pot, as an exact solve's [`Solved`] would hold it.
    pub fn predict(&self, spot: &Spot) -> Solved {
        let spr = spot.spr();
        let mut delta = vec![vec![0.0; NUM_CLASSES]; 2];
        for (k, &i) in spot.order.iter().enumerate().take(2) {
            let own = &spot.reach[i];
            let opp = &spot.reach[spot.order[1 - k]];
            for (c, x) in rows(own, opp, spr, k == 0).iter().enumerate() {
                // A prediction is held to what a class can win or lose against the check-down.
                delta[i][c] = (self.predict_row(x) as f64).clamp(-1.0, 1.0);
            }
        }
        Solved { delta, checkdown_class: vec![], noise: vec![], checkdown: vec![0.0; 2], postflop: vec![0.0; 2], exploitability_pct: 0.0, iterations: 0, seconds: 0.0 }
    }

    /// The `.tdat` bytes: meta JSON (architecture, normalisation, provenance) and the weights.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut meta = self.meta.clone();
        meta["inputs"] = serde_json::json!(INPUTS);
        meta["mean"] = serde_json::json!(self.mean);
        meta["std"] = serde_json::json!(self.std);
        meta["nets"] = serde_json::json!(self.nets.iter().map(|n| n.sizes.clone()).collect::<Vec<_>>());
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
        let mut c = theta_core::native::Container::new(KIND_LEAFNET, meta);
        c.sections.push(theta_core::native::Section {
            tag: *b"WGTS",
            codec: theta_core::native::CODEC_RAW,
            filter: theta_core::native::FILTER_NONE,
            width: 4,
            count,
            raw_len: weights.len() as u64,
            stored: std::borrow::Cow::Owned(weights),
        });
        c.to_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<LeafNet, String> {
        let c = theta_core::native::Container::parse(bytes)?;
        if c.kind != KIND_LEAFNET {
            return Err("not a leaf-net file".into());
        }
        let f32s = |v: &serde_json::Value| -> Vec<f32> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default() };
        let mean = f32s(&c.meta["mean"]);
        let std = f32s(&c.meta["std"]);
        if mean.len() != INPUTS || std.len() != INPUTS {
            return Err(format!("the leaf net has {} inputs; this theta builds {INPUTS}", mean.len()));
        }
        let s = c.section(b"WGTS")?;
        if s.codec != theta_core::native::CODEC_RAW {
            return Err("leaf-net weights must be stored raw".into());
        }
        let w: Vec<f32> = s.stored.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut at = 0;
        let mut nets = Vec::new();
        for sizes in c.meta["nets"].as_array().ok_or("nets")? {
            let sizes: Vec<usize> = sizes.as_array().ok_or("nets")?.iter().map(|x| x.as_u64().unwrap_or(0) as usize).collect();
            let mut params = Vec::new();
            for l in sizes.windows(2) {
                let n = l[0] * l[1] + l[1];
                params.push(w.get(at..at + n).ok_or("the weights end early")?.to_vec());
                at += n;
            }
            nets.push(Mlp { sizes, params });
        }
        Ok(LeafNet { mean, std, nets, meta: c.meta.clone() })
    }
}

/// The leaf net theta ships (`data/leafnet.tdat`), or the file named by `THETA_LEAFNET`.
pub fn shipped() -> Result<&'static LeafNet, String> {
    static NET: std::sync::OnceLock<Result<LeafNet, String>> = std::sync::OnceLock::new();
    NET.get_or_init(|| match std::env::var_os("THETA_LEAFNET") {
        Some(path) => std::fs::read(&path).map_err(|e| format!("THETA_LEAFNET: {e}")).and_then(|b| LeafNet::from_bytes(&b)),
        None => LeafNet::from_bytes(include_bytes!("../data/leafnet.tdat")),
    })
    .as_ref()
    .map_err(|e| e.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let s = back.predict(&spot);
        assert!(s.delta.iter().flatten().all(|x| x.is_finite() && x.abs() <= 1.0));
    }
}
