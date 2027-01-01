//! Heads-up showdown with card removal.
//!
//! Inclusion-exclusion over the four cards. The four-card term is required: without it the
//! compatible mass is wrong. Brute force is the checker.
//!
//! The solver works with counterfactual sums: a hand's value times the compatible opponent
//! reach. Sums add across branches, so an opponent's action is weighted by how much of the
//! opponent's range takes it.

use crate::hands::Combo;

const PAIRS: usize = 52 * 51 / 2;
const TRIPLES: usize = 52 * 51 * 50 / 6;

/// Card-set reach sums for one opponent reach vector.
#[derive(Clone)]
struct Tables {
    total: f64,
    card: [f64; 52],
    pair: Vec<f64>,
    triple: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Slots {
    card: [u8; 4],
    pair: [u16; 6],
    triple: [u16; 4],
}

fn pair_id(a: u8, b: u8) -> u16 {
    let b = b as u16;
    b * b.saturating_sub(1) / 2 + a as u16
}

fn triple_id(a: u8, b: u8, c: u8) -> u16 {
    let c = c as u32;
    (c * c.saturating_sub(1) * c.saturating_sub(2) / 6) as u16 + pair_id(a, b)
}

impl Slots {
    fn new(cards: [u8; 4]) -> Self {
        let [a, b, c, d] = cards;
        Self {
            card: cards,
            pair: [
                pair_id(a, b),
                pair_id(a, c),
                pair_id(a, d),
                pair_id(b, c),
                pair_id(b, d),
                pair_id(c, d),
            ],
            triple: [
                triple_id(a, b, c),
                triple_id(a, b, d),
                triple_id(a, c, d),
                triple_id(b, c, d),
            ],
        }
    }
}

impl Tables {
    fn empty() -> Self {
        Self {
            total: 0.0,
            card: [0.0; 52],
            pair: vec![0.0; PAIRS],
            triple: vec![0.0; TRIPLES],
        }
    }

    #[inline]
    fn add(&mut self, s: &Slots, r: f64) {
        if r == 0.0 {
            return;
        }
        self.total += r;
        for &x in &s.card {
            self.card[x as usize] += r;
        }
        for &p in &s.pair {
            self.pair[p as usize] += r;
        }
        for &t in &s.triple {
            self.triple[t as usize] += r;
        }
    }

    /// Compatible reach. `own` is the reach this same hand has put into the table.
    #[inline]
    fn mass(&self, s: &Slots, own: f64) -> f64 {
        let mut m = self.total + own;
        for &x in &s.card {
            m -= self.card[x as usize];
        }
        for &p in &s.pair {
            m += self.pair[p as usize];
        }
        for &t in &s.triple {
            m -= self.triple[t as usize];
        }
        m
    }
}

/// How a leaf that reaches the end of the betting round is scored.
#[derive(Clone)]
enum Leaf {
    /// Exact showdown on the hand keys.
    Exact,
    /// Approximation for earlier streets: each hand has an expected showdown score in -1..1,
    /// and a pair scores `slope * (mine - theirs)`.
    Expected { score: Vec<f64>, slope: f64 },
}

/// Prepared showdown kernel for one hand list. Hands must be distinct.
#[derive(Clone)]
pub struct Kernel {
    slots: Vec<Slots>,
    /// Hand indices, weakest first.
    order: Vec<u32>,
    /// `slots` in that order.
    sorted: Vec<Slots>,
    /// Start of each equal-strength group in `order`, plus the end.
    groups: Vec<u32>,
    leaf: Leaf,
}

impl Kernel {
    pub fn new(combos: &[Combo]) -> Self {
        let mut order: Vec<u32> = (0..combos.len() as u32).collect();
        order.sort_by_key(|&i| combos[i as usize].key);
        let mut groups = vec![0u32];
        for k in 1..order.len() {
            if combos[order[k] as usize].key != combos[order[k - 1] as usize].key {
                groups.push(k as u32);
            }
        }
        if !order.is_empty() {
            groups.push(order.len() as u32);
        }
        let slots: Vec<Slots> = combos.iter().map(|c| Slots::new(c.cards)).collect();
        let sorted = order.iter().map(|&i| slots[i as usize]).collect();
        Self {
            slots,
            order,
            sorted,
            groups,
            leaf: Leaf::Exact,
        }
    }

    /// Same kernel with the approximate leaf for streets that still have draws to come.
    pub fn with_expected(&self, score: Vec<f64>, slope: f64) -> Self {
        assert_eq!(score.len(), self.slots.len());
        Self {
            slots: self.slots.clone(),
            order: Vec::new(),
            sorted: Vec::new(),
            groups: Vec::new(),
            leaf: Leaf::Expected { score, slope },
        }
    }

    fn table(&self, reach: &[f64]) -> Tables {
        let mut t = Tables::empty();
        for (s, &r) in self.slots.iter().zip(reach) {
            t.add(s, r);
        }
        t
    }

    /// Compatible opponent reach for every hand.
    pub fn masses(&self, opp: &[f64]) -> Vec<f64> {
        let t = self.table(opp);
        let floor = t.total * 1e-12;
        self.slots
            .iter()
            .zip(opp)
            .map(|(s, &r)| {
                let m = t.mass(s, r);
                if m > floor {
                    m
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// `payoff` times the compatible opponent reach, for every hand.
    pub fn fold_sums(&self, opp: &[f64], payoff: f64) -> Vec<f64> {
        let mut v = self.masses(opp);
        for x in &mut v {
            *x *= payoff;
        }
        v
    }

    /// `half` times (winning reach - losing reach), for every hand.
    pub fn showdown_sums(&self, opp: &[f64], half: f64) -> Vec<f64> {
        let n = self.slots.len();
        let mut out = vec![0.0; n];
        match &self.leaf {
            Leaf::Expected { score, slope } => {
                let all = self.table(opp);
                let mut weighted = Tables::empty();
                for i in 0..n {
                    weighted.add(&self.slots[i], opp[i] * score[i]);
                }
                for i in 0..n {
                    let m = all.mass(&self.slots[i], opp[i]);
                    let w = weighted.mass(&self.slots[i], opp[i] * score[i]);
                    out[i] = half * slope * (score[i] * m - w);
                }
            }
            Leaf::Exact => {
                let r: Vec<f64> = self.order.iter().map(|&i| opp[i as usize]).collect();
                let mut all = Tables::empty();
                for (s, &r) in self.sorted.iter().zip(&r) {
                    all.add(s, r);
                }
                if all.total <= 0.0 {
                    return out;
                }
                let mut seen = Tables::empty();
                let mut win = vec![0.0; n];
                for g in self.groups.windows(2) {
                    let (lo, hi) = (g[0] as usize, g[1] as usize);
                    for k in lo..hi {
                        win[k] = seen.mass(&self.sorted[k], 0.0);
                    }
                    for k in lo..hi {
                        seen.add(&self.sorted[k], r[k]);
                    }
                    for k in lo..hi {
                        let s = &self.sorted[k];
                        // win - lose = win + (win + tie) - compat
                        out[self.order[k] as usize] =
                            half * (win[k] + seen.mass(s, r[k]) - all.mass(s, r[k]));
                    }
                }
            }
        }
        out
    }
}

/// Compatible opponent reach for every hand.
#[cfg(test)]
pub fn masses(combos: &[Combo], reach: &[f64]) -> Vec<f64> {
    Kernel::new(combos).masses(reach)
}

/// Showdown values per hand: winner nets `half`, loser nets `-half`, split nets 0.
#[cfg(test)]
pub fn showdown(
    combos: &[Combo],
    reach0: &[f64],
    reach1: &[f64],
    half: f64,
) -> (Vec<f64>, Vec<f64>) {
    let k = Kernel::new(combos);
    let one = |opp: &[f64]| -> Vec<f64> {
        let m = k.masses(opp);
        k.showdown_sums(opp, half)
            .into_iter()
            .zip(m)
            .map(|(v, m)| if m > 0.0 { v / m } else { 0.0 })
            .collect()
    };
    (one(reach1), one(reach0))
}

/// Win / tie / lose / compatible masses against `villain_reach`. Brute-force checker.
#[cfg(test)]
pub fn brute_wdl(combos: &[Combo], hero: usize, villain_reach: &[f64]) -> (f64, f64, f64, f64) {
    let h = combos[hero];
    let mut win = 0.0;
    let mut tie = 0.0;
    let mut lose = 0.0;
    for (j, v) in combos.iter().enumerate() {
        let r = villain_reach[j];
        if r == 0.0 || h.mask & v.mask != 0 {
            continue;
        }
        match h.key.cmp(&v.key) {
            std::cmp::Ordering::Greater => win += r,
            std::cmp::Ordering::Equal => tie += r,
            std::cmp::Ordering::Less => lose += r,
        }
    }
    (win, tie, lose, win + tie + lose)
}

#[cfg(test)]
pub fn brute_mass(combos: &[Combo], hero: usize, reach: &[f64]) -> f64 {
    brute_wdl(combos, hero, reach).3
}

#[cfg(test)]
pub fn brute_showdown(
    combos: &[Combo],
    reach0: &[f64],
    reach1: &[f64],
    half: f64,
) -> (Vec<f64>, Vec<f64>) {
    let n = combos.len();
    let mut v0 = vec![0.0; n];
    let mut v1 = vec![0.0; n];
    for i in 0..n {
        let (w, _t, l, mass) = brute_wdl(combos, i, reach1);
        if mass > 0.0 {
            v0[i] = half * (w - l) / mass;
        }
        let (w, _t, l, mass) = brute_wdl(combos, i, reach0);
        if mass > 0.0 {
            v1[i] = half * (w - l) / mass;
        }
    }
    (v0, v1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::all_combos;
    use crate::solve::last_round::sample_combos;

    #[test]
    fn brute_matches_known_nuts() {
        let combos = all_combos();
        let nuts = crate::hands::combo_index(theta_cards::badugi::parse_hand("As2h3d4c").unwrap());
        let reach = vec![1.0; combos.len()];
        let (w, t, l, mass) = brute_wdl(&combos, nuts, &reach);
        assert!(mass > 0.0);
        assert_eq!(l, 0.0, "nuts never loses");
        assert!(w > t);
    }

    #[test]
    fn ie_matches_brute_on_a_sample() {
        let combos = sample_combos(250);
        let n = combos.len();
        let mut reach0 = vec![0.0; n];
        let mut reach1 = vec![0.0; n];
        for i in 0..n {
            reach0[i] = 0.3 + (i % 7) as f64 * 0.1;
            reach1[i] = 0.2 + (i % 5) as f64 * 0.15;
        }
        let (a0, a1) = showdown(&combos, &reach0, &reach1, 4.0);
        let (b0, b1) = brute_showdown(&combos, &reach0, &reach1, 4.0);
        let mut max = 0.0f64;
        for i in 0..n {
            max = max.max((a0[i] - b0[i]).abs()).max((a1[i] - b1[i]).abs());
        }
        assert!(max < 1e-9, "IE vs brute max abs {max}");
        let m = masses(&combos, &reach1);
        for i in 0..n {
            assert!((m[i] - brute_mass(&combos, i, &reach1)).abs() < 1e-9);
        }
    }

    #[test]
    fn expected_leaf_matches_brute_force() {
        let combos = sample_combos(120);
        let n = combos.len();
        let score: Vec<f64> = (0..n)
            .map(|i| ((i * 37) % 101) as f64 / 50.0 - 1.0)
            .collect();
        let opp: Vec<f64> = (0..n).map(|i| (i % 4) as f64 * 0.5).collect();
        let k = Kernel::new(&combos).with_expected(score.clone(), 0.8);
        let got = k.showdown_sums(&opp, 3.0);
        for i in 0..n {
            let mut want = 0.0;
            for j in 0..n {
                if combos[i].mask & combos[j].mask == 0 {
                    want += opp[j] * 3.0 * 0.8 * (score[i] - score[j]);
                }
            }
            assert!((got[i] - want).abs() < 1e-9);
        }
    }

    #[test]
    fn ie_matches_brute_on_full_list_sample_heroes() {
        let combos = all_combos();
        let reach = vec![1.0; combos.len()];
        let (ie, _) = showdown(&combos, &reach, &reach, 1.0);
        for hero in (0..combos.len()).step_by(9000) {
            let (w, _t, l, mass) = brute_wdl(&combos, hero, &reach);
            let want = if mass > 0.0 { (w - l) / mass } else { 0.0 };
            assert!(
                (ie[hero] - want).abs() < 1e-8,
                "hero {hero}: {} vs {want}",
                ie[hero]
            );
        }
    }
}
