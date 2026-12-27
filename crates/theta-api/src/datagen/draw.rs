//! The deterministic spot draw of the fleet's mixes (`draw: "int-v1"` and `"int-v2"`): spot number `n` of a mix gives the same
//! spot on every machine, because the draw uses integers only (no floating point, no `ln`/`exp` from the
//! platform's maths library, whose last bits differ between chips). Every drawn value is quantised: range weights
//! in 1/10,000, the stack-to-pot ratio in hundredths, stacks in hundredths of a big blind, payouts as integer
//! weights. The solver converts them to f64 with one division each (IEEE, the same on every chip).
//!
//! The shapes follow leafnet_data's draw (examples/leafnet_spots, the legacy mix 0): ranges 6-65 % wide from the
//! top of a frozen strength order, sometimes capped, a mixed last tenth, noisy weights; a log-uniform SPR; a flop
//! class by weight; and, for tournament mixes, a final table, its bubble, a satellite or winner-take-all.
//!
//! int-v1 draws one of the 44 flop classes of realization (`FLOPS44`) and class ranges (169 weights). int-v2 draws
//! one of all 1,755 canonical flops by frequency, deals it under one of the 24 suit permutations, and gives every
//! combo its own weight (1,326): its class's, and in a share of the spots a suit-dependent, per-combo noise on top,
//! so exact combos matter. Both give a [`Spot`] with the draw's hidden choices ([`Provenance`]).

use serde::{Deserialize, Serialize};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::FLOPS44;

/// SplitMix64: integer only, the same sequence on every machine.
pub struct IntRng(u64);

impl IntRng {
    /// The generator of spot `n` under the mix's `seed`.
    pub fn for_spot(seed: u64, n: u64) -> Self {
        let mut r = IntRng(seed ^ n.wrapping_add(1).wrapping_mul(0xD1B5_4A32_D192_ED03));
        r.next_u64();
        r
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..m` (`m >= 1`; multiply-high, no rejection: a bias below 2^-40 for every `m` used here).
    pub fn below(&mut self, m: u64) -> u64 {
        debug_assert!(m >= 1);
        ((self.next_u64() as u128 * m as u128) >> 64) as u64
    }

    /// Uniform in `lo..=hi`.
    pub fn between(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
}

/// The draw parameters of a mix (`mixes.json`, `draw`), all integers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawV1 {
    /// "int-v1".
    pub version: String,
    /// Seeds the generator together with the spot number.
    pub seed: u64,
    /// The 169 hand classes, strongest first (frozen: all-in equity against a random hand when the mix was made).
    pub class_order: Vec<usize>,
    /// Range width, 1/10,000 of the 1,326 combos (inclusive).
    pub width_bp: [u64; 2],
    /// Per player (out of position first): chance in 1/1,000 that the range is capped.
    pub capped_permille: [u64; 2],
    /// The cap (the top share of combos taken out), 1/10,000 of the combos (inclusive).
    pub cap_bp: [u64; 2],
    /// The last part of a range is mixed at half weight: from this share of its width, 1/10,000.
    pub mixed_from_bp: u64,
    /// Chance in 1/1,000 that a class's weight is multiplied by 0.5-1.0.
    pub noise_permille: u64,
    /// Stack-to-pot ratio in hundredths (inclusive), log-uniform.
    pub spr_centi: [u64; 2],
    /// The pot in big blinds.
    pub pot_bb: u64,
    /// Tournament mixes: the tournament around the pot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tournament: Option<TournamentV1>,
    /// The blinds and the ante the spots say they have.
    pub stakes: super::drawn::Stakes,
}

/// The tournament draw of an ICM / FGS mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TournamentV1 {
    /// Players left (inclusive).
    pub players: [u64; 2],
    /// Payout weights of the top places (first place first), un-normalised.
    pub top_weights: Vec<u64>,
    /// Kind thresholds in 1/1,000: below the first a final table, then a bubble, then a satellite, else
    /// winner-take-all.
    pub kind_permille: [u64; 3],
    /// Average stack of the others, hundredths of a big blind (inclusive).
    pub average_centi: [u64; 2],
    /// The others' log-normal spread: (u1 + u2 + u3 - 1.5) times this, in 1/1,000 (1,200: sigma about 0.6).
    pub spread_permille: u64,
}

/// A drawn spot: the inputs of a record come from it, and the validator redraws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    /// The flop as dealt ("Kd9h5d").
    pub board: String,
    /// Its canonical flop (int-v1: the same) and the suits the canonical flop's c, d, h, s were dealt as ("hdcs").
    pub canonical: String,
    pub suit_perm: String,
    /// Index of the canonical flop in the draw's list (int-v1: FLOPS44; int-v2: [`canonical_flops`]), its weight
    /// there and the list's total: the chance it was drawn is weight / total.
    pub flop_index: usize,
    pub flop_weight: u64,
    pub flop_total: u64,
    /// Stack-to-pot ratio, hundredths; both players have `spr * pot` behind.
    pub spr_centi: u64,
    pub pot_bb: u64,
    /// class169 (169 class weights) or combo1326 (1,326 combo weights, theta-cards combo order), 1/10,000.
    pub range_format: String,
    /// Per player in action order (out of position first).
    pub ranges: Vec<Vec<u16>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tour: Option<TourV1>,
    /// int-v3: the tournament around the spot (stage, field, venue, table, ladder, ...); None for every older draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v3: Option<super::draw_v3::SpotV3>,
    pub provenance: Provenance,
}

/// The draw's hidden choices, as integers, per player in action order: so a record says how it was drawn (for
/// reweighting and coverage audits) without the draw code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    /// Range width drawn, 1/10,000 of the combos.
    pub width_bp: Vec<u64>,
    /// The cap drawn (0: not capped), 1/10,000.
    pub cap_bp: Vec<u64>,
    /// Classes whose weight the class noise scaled.
    pub class_noise: Vec<u64>,
    /// int-v2: whether this spot got the per-combo noise, and per player the four suit offsets (permille, c d h s
    /// as dealt) and how many combos changed.
    pub combo_noise: bool,
    pub suit_offsets_permille: Vec<[i64; 4]>,
    pub combo_noise_count: Vec<u64>,
    /// Tournament mixes: the kind drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tournament_kind: Option<String>,
}

/// The tournament of a drawn spot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TourV1 {
    /// final_table, bubble, satellite, winner_take_all.
    pub kind: String,
    /// Chips behind of the two players (out of position first), hundredths of a big blind.
    pub behind_centi: [u64; 2],
    /// The stacks of every other player left, hundredths of a big blind: the others at the table first, then (int-v3's
    /// large fields) the players at the other tables.
    pub others_centi: Vec<u64>,
    /// Payout weights, first place first (normalised by the solver).
    pub payout_weights: Vec<u64>,
}

impl Spot {
    /// The canonical bytes of the spot (compact JSON in field order: integers and strings only).
    pub fn canonical_json(&self) -> String {
        serde_json::to_string(self).expect("a spot serialises")
    }

    pub fn spr(&self) -> f64 {
        self.spr_centi as f64 / 100.0
    }

    /// The tournament for the solver: stacks in big blinds, payouts as shares of the prize pool.
    pub fn flop_icm(&self) -> Option<theta_postflop::realize::FlopIcm> {
        let t = self.tour.as_ref()?;
        let sum: u64 = t.payout_weights.iter().sum();
        Some(theta_postflop::realize::FlopIcm {
            behind: [t.behind_centi[0] as f64 / 100.0, t.behind_centi[1] as f64 / 100.0],
            others: t.others_centi.iter().map(|&c| c as f64 / 100.0).collect(),
            payouts: t.payout_weights.iter().map(|&w| w as f64 / sum as f64).collect(),
        })
    }
}

/// The class weights of one player's range, with what was drawn (shared by int-v1 and int-v2).
pub(super) struct ClassRange {
    pub weights: Vec<u16>,
    pub width_bp: u64,
    pub cap_bp: u64,
    pub noise: u64,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn class_range(rng: &mut IntRng, class_order: &[usize], width_bp: [u64; 2], capped_permille: u64, cap_bp: [u64; 2], mixed_from_bp: u64, noise_permille: u64) -> ClassRange {
    let table = theta_preflop::hands::combos();
    // Widths compared as 2 * midpoint * 10,000 against bp * 2 * 1,326 (all integers).
    let wbp = rng.between(width_bp[0], width_bp[1]);
    let width = wbp * 2 * 1326;
    // A cap takes out at most half the range (a cap wider than the range would leave it empty).
    let cbp = if rng.below(1000) < capped_permille { rng.between(cap_bp[0], cap_bp[1]).min(wbp / 2) } else { 0 };
    let cap = cbp * 2 * 1326;
    let mixed = width * mixed_from_bp / 10_000;
    let mut w = vec![0u16; NUM_CLASSES];
    let (mut cum, mut noise) = (0u64, 0u64);
    for &c in class_order {
        let k = table.class_combos[c].len() as u64;
        let mid = (2 * cum + k) * 10_000;
        cum += k;
        if mid < cap || mid > width {
            continue;
        }
        let mut v: u64 = if mid > mixed { 5000 } else { 10_000 };
        if rng.below(1000) < noise_permille {
            v = v * rng.between(5000, 10_000) / 10_000;
            noise += 1;
        }
        w[c] = v as u16;
    }
    ClassRange { weights: w, width_bp: wbp, cap_bp: cbp, noise }
}

impl DrawV1 {
    /// Checks the parameters once (the draw itself then cannot fail).
    pub fn check(&self) -> Result<(), String> {
        self.stakes.check()?;
        if self.version != "int-v1" {
            return Err(format!("draw version {:?}: this build knows int-v1", self.version));
        }
        let mut seen = [false; NUM_CLASSES];
        if self.class_order.len() != NUM_CLASSES || !self.class_order.iter().all(|&c| c < NUM_CLASSES && !std::mem::replace(&mut seen[c], true)) {
            return Err("class_order is not a permutation of the 169 classes".into());
        }
        let ordered = |r: [u64; 2], max: u64| r[0] <= r[1] && r[1] <= max;
        if !ordered(self.width_bp, 10_000) || !ordered(self.cap_bp, 10_000) || self.mixed_from_bp > 10_000 {
            return Err("width_bp / cap_bp / mixed_from_bp out of 0..=10,000".into());
        }
        if self.capped_permille.iter().any(|&c| c > 1000) || self.noise_permille > 1000 {
            return Err("capped_permille / noise_permille above 1,000".into());
        }
        if self.spr_centi[0] == 0 || !ordered(self.spr_centi, 100_000) || self.pot_bb == 0 {
            return Err("spr_centi must be 1..=100,000 and ordered; pot_bb above 0".into());
        }
        if let Some(t) = &self.tournament {
            if t.players[0] < 3 || t.players[1] > t.top_weights.len() as u64 || t.players[0] > t.players[1] {
                return Err("tournament players must be 3.. and at most the number of top_weights".into());
            }
            if t.top_weights.contains(&0) || !(t.kind_permille[0] <= t.kind_permille[1] && t.kind_permille[1] <= t.kind_permille[2] && t.kind_permille[2] <= 1000) {
                return Err("tournament top_weights must be positive and kind_permille ordered".into());
            }
            if t.average_centi[0] == 0 || t.average_centi[0] > t.average_centi[1] || t.spread_permille > 3000 {
                return Err("tournament average_centi / spread_permille out of range".into());
            }
        }
        Ok(())
    }

    /// Spot `n`. Call [`DrawV1::check`] once first.
    pub fn draw(&self, n: u64) -> Spot {
        let mut rng = IntRng::for_spot(self.seed, n);
        let mut prov = Provenance::default();
        let mut ranges = Vec::new();
        for p in 0..2 {
            let r = class_range(&mut rng, &self.class_order, self.width_bp, self.capped_permille[p], self.cap_bp, self.mixed_from_bp, self.noise_permille);
            prov.width_bp.push(r.width_bp);
            prov.cap_bp.push(r.cap_bp);
            prov.class_noise.push(r.noise);
            ranges.push(r.weights);
        }
        let spr_centi = log_uniform(&mut rng, self.spr_centi[0], self.spr_centi[1]);
        let total: u64 = FLOPS44.iter().map(|f| f.1 as u64).sum();
        let mut x = rng.below(total);
        let mut flop_index = 0;
        for (i, f) in FLOPS44.iter().enumerate() {
            if x < f.1 as u64 {
                flop_index = i;
                break;
            }
            x -= f.1 as u64;
        }
        let tour = self.tournament.as_ref().map(|t| tournament(&mut rng, t, spr_centi * self.pot_bb));
        prov.tournament_kind = tour.as_ref().map(|t| t.kind.clone());
        let flop = FLOPS44[flop_index].0.to_string();
        Spot {
            board: flop.clone(),
            canonical: flop,
            suit_perm: "cdhs".into(),
            flop_index,
            flop_weight: FLOPS44[flop_index].1 as u64,
            flop_total: total,
            spr_centi,
            pot_bb: self.pot_bb,
            range_format: super::drawn::CLASS169.into(),
            ranges,
            tour,
            v3: None,
            provenance: prov,
        }
    }
}

/// The draw parameters of an int-v2 mix: int-v1's (ranges by class, SPR, tournament) over all 1,755 canonical
/// flops by frequency, dealt under a random suit permutation, with per-combo ranges and, in `combo_noise_permille`
/// of the spots, a suit-dependent per-combo noise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawV2 {
    /// "int-v2".
    pub version: String,
    pub seed: u64,
    pub class_order: Vec<usize>,
    pub width_bp: [u64; 2],
    pub capped_permille: [u64; 2],
    pub cap_bp: [u64; 2],
    pub mixed_from_bp: u64,
    pub noise_permille: u64,
    pub spr_centi: [u64; 2],
    pub pot_bb: u64,
    /// Chance in 1/1,000 that a spot gets the per-combo noise.
    pub combo_noise_permille: u64,
    /// That noise: per player and suit an offset in -suit..=suit permille (a combo takes both its suits'), plus
    /// per combo -jitter..=jitter permille; a weight w becomes w * (1000 + offsets + jitter) / 1000, at most 1.
    pub suit_offset_permille: u64,
    pub combo_jitter_permille: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tournament: Option<TournamentV1>,
    /// As int-v1's.
    pub stakes: super::drawn::Stakes,
}

/// The 24 permutations of the four suits, in lexicographic order.
pub fn suit_perms() -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for a in 0..4u8 {
        for b in 0..4u8 {
            for c in 0..4u8 {
                for d in 0..4u8 {
                    let p = [a, b, c, d];
                    if (0..4).all(|i| (0..4).filter(|&j| p[j] == i).count() == 1) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

/// The 1,755 canonical flops (cards rank * 4 + suit, c d h s; highest card first), each with how many of the
/// 22,100 flops it stands for; frozen order: by the canonical cards (the smallest suit relabelling of each flop,
/// compared as the three card numbers sorted high to low), ascending.
pub fn canonical_flops() -> &'static [([u8; 3], u64)] {
    static F: std::sync::OnceLock<Vec<([u8; 3], u64)>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let perms = suit_perms();
        let mut count: std::collections::BTreeMap<[u8; 3], u64> = Default::default();
        for a in 0..52u8 {
            for b in 0..a {
                for c in 0..b {
                    let key = perms
                        .iter()
                        .map(|p| {
                            let mut k = [a, b, c].map(|x| (x / 4) * 4 + p[(x % 4) as usize]);
                            k.sort_unstable_by(|x, y| y.cmp(x));
                            k
                        })
                        .min()
                        .expect("24 perms");
                    *count.entry(key).or_default() += 1;
                }
            }
        }
        count.into_iter().collect()
    })
}

pub(super) fn cards_text(cards: &[u8]) -> String {
    cards.iter().map(|&c| theta_postflop::cards::card_name(c)).collect()
}

/// A range per combo from its class weights; with `noise` (permille: suit offset, jitter) each suit gets an offset of up to
/// the first and each combo one of up to the second on top (then the offsets and how many combos changed).
pub(super) fn per_combo(rng: &mut IntRng, class: &[u16], noise: Option<[u64; 2]>) -> (Vec<u16>, Option<([i64; 4], u64)>) {
    let table = theta_preflop::hands::combos();
    let mut w: Vec<u16> = (0..1326).map(|i| class[table.class[i] as usize]).collect();
    let Some([a, e]) = noise.map(|x| x.map(|v| v as i64)) else { return (w, None) };
    let offs = [0; 4].map(|_| rng.between(0, 2 * a as u64) as i64 - a);
    let mut changed = 0;
    for (i, x) in w.iter_mut().enumerate() {
        if *x == 0 {
            continue;
        }
        let (h, l) = (table.high[i], table.low[i]);
        let f = 1000 + offs[(h % 4) as usize] + offs[(l % 4) as usize] + rng.between(0, 2 * e as u64) as i64 - e;
        let v = (*x as i64 * f.max(0) / 1000).clamp(0, 10_000) as u16;
        changed += u64::from(v != *x);
        *x = v;
    }
    (w, Some((offs, changed)))
}

/// One of the 1,755 canonical flops by its count: its index, and the list's total.
pub(super) fn pick_flop(rng: &mut IntRng) -> (usize, u64) {
    let flops = canonical_flops();
    let total: u64 = flops.iter().map(|f| f.1).sum();
    let mut x = rng.below(total);
    let at = flops.iter().position(|f| {
        let here = x < f.1;
        x = x.saturating_sub(f.1);
        here
    });
    (at.expect("below the total"), total)
}

impl DrawV2 {
    pub fn check(&self) -> Result<(), String> {
        self.stakes.check()?;
        if self.version != "int-v2" {
            return Err(format!("draw version {:?}: int-v2 expected", self.version));
        }
        let v1 = DrawV1 {
            stakes: self.stakes.clone(),
            version: "int-v1".into(),
            seed: self.seed,
            class_order: self.class_order.clone(),
            width_bp: self.width_bp,
            capped_permille: self.capped_permille,
            cap_bp: self.cap_bp,
            mixed_from_bp: self.mixed_from_bp,
            noise_permille: self.noise_permille,
            spr_centi: self.spr_centi,
            pot_bb: self.pot_bb,
            tournament: self.tournament.clone(),
        };
        v1.check()?;
        if self.combo_noise_permille > 1000 || self.suit_offset_permille > 500 || self.combo_jitter_permille > 500 {
            return Err("combo_noise_permille above 1,000 or suit_offset / combo_jitter above 500".into());
        }
        Ok(())
    }

    /// Spot `n`. Call [`DrawV2::check`] once first.
    pub fn draw(&self, n: u64) -> Spot {
        let mut rng = IntRng::for_spot(self.seed, n);
        let mut prov = Provenance::default();
        let mut classes = Vec::new();
        for p in 0..2 {
            let r = class_range(&mut rng, &self.class_order, self.width_bp, self.capped_permille[p], self.cap_bp, self.mixed_from_bp, self.noise_permille);
            prov.width_bp.push(r.width_bp);
            prov.cap_bp.push(r.cap_bp);
            prov.class_noise.push(r.noise);
            classes.push(r.weights);
        }
        let spr_centi = log_uniform(&mut rng, self.spr_centi[0], self.spr_centi[1]);
        let flops = canonical_flops();
        let (flop_index, total) = pick_flop(&mut rng);
        let perm = suit_perms()[rng.below(24) as usize];
        let canonical = flops[flop_index].0;
        let dealt = canonical.map(|c| (c / 4) * 4 + perm[(c % 4) as usize]);
        // Per combo: its class's weight, then (in some spots) the suit-dependent noise.
        prov.combo_noise = rng.below(1000) < self.combo_noise_permille;
        let mut ranges = Vec::new();
        for class in &classes {
            let (w, noise) = per_combo(&mut rng, class, prov.combo_noise.then_some([self.suit_offset_permille, self.combo_jitter_permille]));
            if let Some((offs, changed)) = noise {
                prov.suit_offsets_permille.push(offs);
                prov.combo_noise_count.push(changed);
            }
            ranges.push(w);
        }
        let tour = self.tournament.as_ref().map(|t| tournament(&mut rng, t, spr_centi * self.pot_bb));
        prov.tournament_kind = tour.as_ref().map(|t| t.kind.clone());
        let suits = ['c', 'd', 'h', 's'];
        Spot {
            board: cards_text(&dealt),
            canonical: cards_text(&canonical),
            suit_perm: perm.iter().map(|&s| suits[s as usize]).collect(),
            flop_index,
            flop_weight: flops[flop_index].1,
            flop_total: total,
            spr_centi,
            pot_bb: self.pot_bb,
            range_format: super::drawn::COMBO1326.into(),
            ranges,
            tour,
            v3: None,
            provenance: prov,
        }
    }
}

/// Log-uniform on the integers `lo..=hi`: each value weighted 2^40 / v (integer division).
pub(super) fn log_uniform(rng: &mut IntRng, lo: u64, hi: u64) -> u64 {
    let weight = |v: u64| (1u64 << 40) / v;
    let total: u64 = (lo..=hi).map(weight).sum();
    let mut x = rng.below(total);
    for v in lo..=hi {
        let w = weight(v);
        if x < w {
            return v;
        }
        x -= w;
    }
    hi
}

/// e^(m / 1000) in fixed point (scale 2^40), integers only (Taylor series; |m| up to 3,000).
pub(super) fn exp_milli(m: i64) -> u128 {
    const S: u128 = 1 << 40;
    let x = (m.unsigned_abs() as u128) * S / 1000;
    let (mut sum, mut term, mut k) = (S, S, 1u128);
    loop {
        term = term * x / (S * k);
        if term == 0 {
            break;
        }
        sum += term;
        k += 1;
    }
    if m < 0 {
        S * S / sum
    } else {
        sum
    }
}

/// The kind of a tournament of `left` players and its prize weights.
pub(super) fn prizes(rng: &mut IntRng, t: &TournamentV1, left: usize) -> (&'static str, Vec<u64>) {
    let x = rng.below(1000);
    let top = &t.top_weights;
    if x < t.kind_permille[0] {
        ("final_table", top[..left.min(top.len())].to_vec())
    } else if x < t.kind_permille[1] {
        ("bubble", top[..(left - 1).min(top.len())].to_vec())
    } else if x < t.kind_permille[2] {
        let seats = left - 1 - usize::from(left > 4 && rng.below(2) == 0);
        ("satellite", vec![1; seats])
    } else {
        ("winner_take_all", vec![1])
    }
}

/// A stack around `average` (hundredths of a big blind), log-normal by three uniforms, at least 1 bb.
pub(super) fn other_stack(rng: &mut IntRng, average: u64, spread_permille: u64) -> u64 {
    let u = rng.below(1001) + rng.below(1001) + rng.below(1001);
    let g = (u as i64 - 1500) * spread_permille as i64 / 1000;
    ((average as u128 * exp_milli(g)) >> 40).max(100) as u64
}

fn tournament(rng: &mut IntRng, t: &TournamentV1, eff_centi: u64) -> TourV1 {
    let left = rng.between(t.players[0], t.players[1]) as usize;
    let (kind, payout_weights) = prizes(rng, t, left);
    // Who covers whom: 1 + 2 * u1 * u2 (in 1/10,000).
    let (a, b) = (rng.below(10_001), rng.below(10_001));
    let cover = 10_000 + 2 * a * b / 10_000;
    let big = eff_centi * cover / 10_000;
    let behind_centi = if rng.below(2) == 0 { [eff_centi, big] } else { [big, eff_centi] };
    let average = rng.between(t.average_centi[0], t.average_centi[1]);
    let others_centi = (0..left - 2)
        .map(|_| other_stack(rng, average, t.spread_permille))
        .collect();
    TourV1 { kind: kind.into(), behind_centi, others_centi, payout_weights }
}

/// The class order of today's code: all-in equity against a random hand, strongest first (what `class_order`
/// in a new mix is frozen from; ties keep the class index order).
pub fn strength_order() -> Vec<usize> {
    let strength = theta_preflop::realize::equity_vs(&vec![1.0; NUM_CLASSES], theta_preflop::compat::mode());
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| strength[b].total_cmp(&strength[a]));
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_milli_matches_the_float_function_closely() {
        for m in [-1800i64, -600, -1, 0, 1, 250, 1000, 1800] {
            let got = exp_milli(m) as f64 / (1u64 << 40) as f64;
            let want = (m as f64 / 1000.0).exp();
            assert!((got / want - 1.0).abs() < 1e-9, "{m}: {got} vs {want}");
        }
    }

    #[test]
    fn there_are_1755_canonical_flops_for_22100() {
        let f = canonical_flops();
        assert_eq!(f.len(), 1755);
        assert_eq!(f.iter().map(|x| x.1).sum::<u64>(), 22_100);
        assert!(f.iter().all(|x| [4, 12, 24].contains(&x.1)), "a flop class is 4 (monotone or trips), 12 or 24");
        assert_eq!(suit_perms().len(), 24);
    }

    #[test]
    fn below_stays_in_range_and_log_uniform_favours_small_values() {
        let mut r = IntRng::for_spot(1, 2);
        let mut low = 0;
        for _ in 0..10_000 {
            let v = log_uniform(&mut r, 60, 1500);
            assert!((60..=1500).contains(&v));
            // Median of a log-uniform on 0.6..15: 0.6 * 25^0.5 = 3.0.
            low += usize::from(v < 300);
        }
        assert!((4600..5400).contains(&low), "{low}");
    }
}
