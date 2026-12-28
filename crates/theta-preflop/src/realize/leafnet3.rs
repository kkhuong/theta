//! The three-player leaf net: learned values of flops that three players see with chips behind (open + flat +
//! big blind, called squeezes, limped pots), so a preflop solve can value its three-way ends without the averages of
//! the heads-up ends ("kind means") it uses otherwise. Design, data and accuracy: results/leafnet3_2026-12-20.
//!
//! The idea is GTOpen's three-player leaf net (github.com/MatthewPDingle/GTOpen PR #268, Apache-2.0): a flop-blind
//! student that learns a **correction on top of the check-down** (so a net that outputs zero is exactly the plain
//! check-down solve), taught by flop-aware values. This is theta's own design, the heads-up net's
//! ([`super::leafnet`]) extended to three players:
//!
//! - one row per player and hand class (as the heads-up net, not GTOpen's one 517-input row per spot): the class's
//!   [`super::features`] against the first opponent's range, its all-in equity against each opponent and their
//!   product, where it sits in its own range, the three ranges' widths and strengths, each seat's chips behind as a
//!   share of the pot, the player's position (first, middle, last to act after the flop), and the **heads-up net's
//!   value of the class against each opponent alone** (the "teacher" prior: what theta already knows about each
//!   two-way fight; the three-way net learns how the third player changes it);
//! - the target is the class's postflop minus check-down value, as a share of the pot, from exact single-flop
//!   three-way solves of random spots (theta-postflop `realize3`, theta-api's `examples/leafnet3_data.rs`), so the
//!   net learns the mean over flops;
//! - the weights are a [`LeafNet`] (same file format, an ensemble of two-hidden-layer tanh MLPs) with
//!   [`INPUTS3`] inputs, trained by theta-preflop's `examples/leafnet3_train.rs`.
//!
//! Chip EV only (the tournament models keep the kind means at three-way ends); four-way ends stay kind means.

use super::leafnet::{self, LeafNet};
use super::{equity_vs, features, Solved, Spot};
use crate::hands::{combos, NUM_CLASSES};
use theta_runtime::compat::Compat;

/// Inputs per row of the three-player net.
pub const INPUTS3: usize = 45;

fn class_share() -> &'static [f64] {
    static SHARE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    SHARE.get_or_init(|| {
        let t = combos();
        (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect()
    })
}

fn strength(compat: Compat) -> &'static [f64] {
    static STRENGTH: [std::sync::OnceLock<Vec<f64>>; 2] = [std::sync::OnceLock::new(), std::sync::OnceLock::new()];
    STRENGTH[usize::from(compat.is_hrc())].get_or_init(|| equity_vs(&vec![1.0; NUM_CLASSES], compat))
}

/// The heads-up net's value of every class of `own` against `opp` alone (share of the pot), at the two players'
/// stack-to-pot ratio, `oop` when `own` acts first of the two. Zero when the heads-up net is unavailable.
pub fn heads_up_prior(own: &[f64], opp: &[f64], spr: f64, oop: bool, compat: Compat) -> Vec<f64> {
    match leafnet::shipped() {
        Ok(net) => net.predict_rows(&leafnet::rows(own, opp, spr, oop, compat)).into_iter().map(|y| (y as f64).clamp(-1.0, 1.0)).collect(),
        Err(_) => vec![0.0; NUM_CLASSES],
    }
}

/// The rows of one player of a three-way flop: 169 input vectors. `ranges` are the three players' class weights in
/// postflop order, `behind` their chips behind as a share of the pot (same order), `me` the player's position
/// (0 acts first). The opponents come in postflop order (the earlier one first).
pub fn rows3(ranges: [&[f64]; 3], behind: [f64; 3], me: usize, compat: Compat) -> Vec<Vec<f32>> {
    let (a, b) = match me {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let own = ranges[me];
    let share = class_share();
    let strength = strength(compat);
    let (eq_a, eq_b) = (equity_vs(ranges[a], compat), equity_vs(ranges[b], compat));
    let width = |r: &[f64]| r.iter().zip(share).map(|(w, s)| w * s).sum::<f64>().max(1e-9);
    let mean_strength = |r: &[f64]| r.iter().zip(share).zip(strength).map(|((x, s), e)| x * s * e).sum::<f64>() / width(r);
    // The class's chance to beat both, if the two fights were independent (a proxy for its three-way equity).
    let both: Vec<f64> = (0..NUM_CLASSES).map(|c| eq_a[c] * eq_b[c]).collect();
    let own_w = width(own);
    let range_both = own.iter().zip(share).zip(&both).map(|((x, s), e)| x * s * e).sum::<f64>() / own_w;
    // Stack-to-pot ratios: the player's effective one (against the deeper opponent) and each pair's.
    let spr_with = |o: usize| behind[me].min(behind[o]);
    let eff = spr_with(a).max(spr_with(b));
    let ln_spr = libm::log(eff.max(0.05));
    let prior_a = heads_up_prior(own, ranges[a], spr_with(a), me < a, compat);
    let prior_b = heads_up_prior(own, ranges[b], spr_with(b), me < b, compat);
    (0..NUM_CLASSES)
        .map(|c| {
            let below: f64 = (0..NUM_CLASSES).filter(|&d| both[d] < both[c]).map(|d| own[d] * share[d]).sum::<f64>() + 0.5 * own[c] * share[c];
            let mut v: Vec<f32> = features(c, eq_a[c]).into_iter().map(|x| x as f32).collect();
            v.extend([
                (eq_a[c] - 0.5) as f32,
                (eq_b[c] - 0.5) as f32,
                (both[c] - 0.25) as f32,
                own[c] as f32,
                own_w as f32,
                width(ranges[a]) as f32,
                width(ranges[b]) as f32,
                mean_strength(own) as f32,
                mean_strength(ranges[a]) as f32,
                mean_strength(ranges[b]) as f32,
                (below / own_w) as f32,
                (range_both - 0.25) as f32,
                ln_spr as f32,
                (1.0 / (1.0 + eff)) as f32,
                libm::log(behind[a].max(0.05) / behind[me].max(0.05)) as f32,
                libm::log(behind[b].max(0.05) / behind[me].max(0.05)) as f32,
                (me == 0) as u8 as f32,
                (me == 1) as u8 as f32,
                (me == 2) as u8 as f32,
                prior_a[c] as f32,
                prior_b[c] as f32,
                ((prior_a[c] + prior_b[c]) * 0.5) as f32,
                ((both[c] - range_both) * ln_spr) as f32,
                (prior_a[c] * prior_b[c]) as f32,
                (eq_a[c] - eq_b[c]) as f32,
            ]);
            debug_assert_eq!(v.len(), INPUTS3);
            v
        })
        .collect()
}

/// Per player of a three-way end (in `spot.players` order) and class: the net's postflop minus check-down value,
/// share of the pot, held to +-1, as an exact solve's [`Solved`] would hold it.
pub fn predict3(net: &LeafNet, spot: &Spot, compat: Compat) -> Solved {
    let k = spot.players.len();
    let mut delta = vec![vec![0.0; NUM_CLASSES]; k];
    if k == 3 && spot.pot > 0.0 {
        let o = &spot.order;
        let ranges = [&spot.reach[o[0]][..], &spot.reach[o[1]][..], &spot.reach[o[2]][..]];
        let behind = [o[0], o[1], o[2]].map(|i| spot.behind[i] / spot.pot);
        for (me, &i) in o.iter().enumerate() {
            for (c, y) in net.predict_rows(&rows3(ranges, behind, me, compat)).into_iter().enumerate() {
                delta[i][c] = (y as f64).clamp(-1.0, 1.0);
            }
        }
    }
    Solved { delta, checkdown_class: vec![], noise: vec![], checkdown: vec![0.0; k], postflop: vec![0.0; k], exploitability_pct: 0.0, largest_gain_pct: None, iterations: 0, seconds: 0.0 }
}

/// The three-player net: the file named by `THETA_LEAFNET3`, else the one theta ships (`data/leafnet3.tdat`).
pub fn shipped3() -> Result<&'static LeafNet, String> {
    static NET: std::sync::OnceLock<Result<LeafNet, String>> = std::sync::OnceLock::new();
    NET.get_or_init(|| {
        let net = match std::env::var_os("THETA_LEAFNET3") {
            Some(path) => std::fs::read(&path).map_err(|e| format!("THETA_LEAFNET3: {e}")).and_then(|b| LeafNet::from_bytes(&b))?,
            None => match SHIPPED3 {
                Some(bytes) => LeafNet::from_bytes(bytes)?,
                None => return Err("no three-player leaf net: set THETA_LEAFNET3 to a net file (results/leafnet3_2026-12-20)".into()),
            },
        };
        if net.inputs() != INPUTS3 {
            return Err(format!("the three-player leaf net has {} inputs, not {INPUTS3}", net.inputs()));
        }
        Ok(net)
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// The three-player net compiled in (None until one is shipped).
const SHIPPED3: Option<&[u8]> = None;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::leafnet::Mlp;

    fn spot() -> Spot {
        let r = |k: usize| -> Vec<f64> { (0..NUM_CLASSES).map(|c| if (c + k) % 3 == 0 { 1.0 } else { 0.2 }).collect() };
        Spot { node: 0, path: "t".into(), players: vec![0, 3, 5], order: vec![1, 2, 0], pot: 7.5, behind: vec![40.0, 30.0, 60.0], reach: vec![r(0), r(1), r(2)], frequency: 1.0 }
    }

    /// A net whose weights are all zero: every value is 0, the check-down: "a zero net is the plain solve".
    #[test]
    fn zero_net_gives_the_checkdown() {
        let mut m = Mlp::new(&[INPUTS3, 8, 8, 1], 1);
        m.params.iter_mut().flatten().for_each(|x| *x = 0.0);
        let net = LeafNet { mean: vec![0.0; INPUTS3], std: vec![1.0; INPUTS3], nets: vec![m], meta: serde_json::json!({}) };
        let s = predict3(&net, &spot(), Compat::Fixed);
        assert_eq!(s.delta.len(), 3);
        assert!(s.delta.iter().flatten().all(|&x| x == 0.0));
    }

    /// Rows are finite, of the right size, and name the position; a net file round-trips.
    #[test]
    fn rows_and_file_round_trip() {
        let s = spot();
        let ranges = [&s.reach[1][..], &s.reach[2][..], &s.reach[0][..]];
        for me in 0..3 {
            let rows = rows3(ranges, [4.0, 8.0, 5.3], me, Compat::Fixed);
            assert_eq!(rows.len(), NUM_CLASSES);
            assert!(rows.iter().all(|r| r.len() == INPUTS3 && r.iter().all(|x| x.is_finite())));
            assert_eq!(rows[0][36 + me], 1.0);
        }
        let net = LeafNet { mean: vec![0.1; INPUTS3], std: vec![1.0; INPUTS3], nets: vec![Mlp::new(&[INPUTS3, 4, 4, 1], 3)], meta: serde_json::json!({"players": 3}) };
        let back = LeafNet::from_bytes(&net.to_bytes()).unwrap();
        assert_eq!(back.inputs(), INPUTS3);
        let a = predict3(&net, &s, Compat::Fixed);
        let b = predict3(&back, &s, Compat::Fixed);
        assert_eq!(a.delta, b.delta);
    }
}
