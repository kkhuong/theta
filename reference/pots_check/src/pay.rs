//! What the end of a hand is worth: pots, splits, rake, busts, ICM (Malmuth-Harville), bounties.
use crate::json::J;

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub tournament: bool,
    pub payouts: Vec<f64>,
    pub others: Vec<f64>,       // stacks that take no part (table and field)
    pub bounties: Vec<f64>,     // per seat of the hand, then the others
    pub cash_share: f64,        // share of a bounty paid at once (knockout 1, progressive: factor)
    pub rake: f64,
    pub rake_cap: f64,
}
impl Model {
    pub fn read(eq: &J, rake: &J, n: usize, others: &[f64]) -> Model {
        let mut m = Model { cash_share: 1.0, rake: rake.get("fraction").f(0.0), rake_cap: rake.get("cap").f(f64::INFINITY), others: others.to_vec(), ..Default::default() };
        let r2 = eq.get("rake");
        if !r2.is_null() { m.rake = r2.get("fraction").f(0.0); m.rake_cap = r2.get("cap").f(f64::INFINITY); }
        match eq.get("model").str() {
            "" | "chip_ev" => {}
            "icm" | "mtt_icm" => { m.tournament = true; m.payouts = eq.get("payouts").nums(); m.others.extend(eq.get("other_stacks").nums()); }
            "satellite" => {
                m.tournament = true;
                m.payouts = vec![eq.get("seat_value").f(0.0); eq.get("seats").f(0.0) as usize];
                m.payouts.extend(eq.get("extra").nums()); m.others.extend(eq.get("other_stacks").nums());
            }
            x => panic!("model {x} is not in this calculator"),
        }
        let b = eq.get("bounty"); let all = n + m.others.len();
        match b.get("type").str() {
            "knockout" => m.bounties = vec![b.get("amount").f(0.0); all],
            "progressive" => { m.bounties = b.get("bounties").nums(); m.bounties.resize(all, eq.get("other_bounty").f(0.0)); m.cash_share = b.get("factor").f(0.5); }
            _ => {}
        }
        m
    }
}
/// Chance of each place, by an integral: every stack s "arrives" after an exponential time with rate s; the order of arrival is
/// Malmuth-Harville's order of finish.
pub fn icm(stacks: &[f64], prizes: &[f64]) -> Vec<f64> {
    let tot: f64 = stacks.iter().sum(); let n = stacks.len();
    let mut ev = vec![0.0; n];
    // Integrated over u = ln t by the trapezoid rule, which is exact to rounding for such smooth, fast-falling functions.
    let least = stacks.iter().fold(f64::MAX, |a, &b| a.min(b)) / tot; let (lo, hi, h) = (-34.0, (40.0 / least).ln(), 0.08);
    let mut poly = vec![0.0; n + 1]; let mut wo = vec![0.0; n + 1];
    for step in 0..((hi - lo) / h) as usize { {
        let t = (lo + step as f64 * h).exp();
        let late: Vec<f64> = stacks.iter().map(|s| (-s / tot * t).exp()).collect();
        // the number arrived by t, as a product polynomial
        poly.iter_mut().for_each(|x| *x = 0.0); poly[0] = 1.0;
        for (j, q) in late.iter().enumerate() { for k in (0..=j).rev() { poly[k + 1] += poly[k] * (1.0 - q); poly[k] *= q; } }
        for i in 0..n {
            let q = late[i];
            // take i out of the product, from the stable side
            if q >= 0.5 { let mut c = 0.0; for k in 0..n { wo[k] = (poly[k] - c * (1.0 - q)) / q; c = wo[k]; } }
            else { let mut c = 0.0; for k in (0..n).rev() { wo[k] = (poly[k + 1] - c * q) / (1.0 - q); c = wo[k]; } }
            let v: f64 = prizes.iter().take(n).enumerate().map(|(k, z)| z * wo[k]).sum();
            ev[i] += h * t * stacks[i] / tot * q * v;
        }
    } }
    ev
}
#[derive(Clone, Debug)]
pub struct Spot { pub start: Vec<f64>, pub invested: Vec<f64>, /* antes: paid, but they win nothing back */ pub ante: Vec<f64>, /* live chips of players who folded before the start */ pub gone: Vec<f64>, pub pot: f64, pub model: Model }
/// One end of the hand: chips put in since the start, who folded, and for a showdown `better[i]` = how many live players beat i.
/// Gives every player's final stack; and per busted player who takes the knockout.
pub fn finish(sp: &Spot, put: &[f64], folded: &[bool], better: &[usize]) -> (Vec<f64>, Vec<Vec<f64>>, f64) {
    // chips put in before the start count for the pots a player can win; what is left of the pot is dead money for the main pot
    let n = put.len(); let mut c: Vec<f64> = (0..n).map(|i| put[i] + sp.invested[i]).collect(); let dead = sp.pot - sp.invested.iter().chain(&sp.gone).sum::<f64>();
    let mut s: Vec<f64> = (0..n).map(|i| sp.start[i] - put[i]).collect();
    // uncalled part of the largest bet goes back
    let top = (0..n).max_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap();
    let second = (0..n).filter(|&i| i != top).map(|i| c[i]).chain(sp.gone.iter().copied()).fold(0.0, f64::max).min(c[top]);
    s[top] += c[top] - second; c[top] = second;
    let live: Vec<usize> = (0..n).filter(|&i| !folded[i]).collect();
    let mut lv: Vec<f64> = live.iter().map(|&i| c[i]).collect(); lv.sort_by(f64::total_cmp); lv.dedup();
    let mut ko = vec![vec![0.0; n]; n]; let (mut lo, mut raked) = (0.0, 0.0);
    let last = lv.len() - 1;
    for (k, &l) in lv.iter().enumerate() {
        let mut m: f64 = c.iter().chain(&sp.gone).map(|c| c.min(if k == last { f64::INFINITY } else { l }) - c.min(lo)).sum();
        if k == 0 { m += dead; }
        let el: Vec<usize> = live.iter().copied().filter(|&i| c[i] >= l).collect();
        let r = (m * sp.model.rake).min(sp.model.rake_cap - raked).max(0.0); raked += r; m -= r;
        let best = el.iter().map(|&i| better[i]).min().unwrap();
        let w: Vec<usize> = el.iter().copied().filter(|&i| better[i] == best).collect();
        for &i in &w { s[i] += m / w.len() as f64; }
        // the last pot a player stood in decides their knockout (a later level overwrites)
        for &j in &el { ko[j] = vec![0.0; n]; for &i in &w { ko[j][i] = 1.0 / w.len() as f64; } }
        lo = l;
    }
    (s, ko, raked)
}
/// Value per player.
pub fn value(sp: &Spot, put: &[f64], folded: &[bool], better: &[usize]) -> Vec<f64> {
    let n = put.len(); let (s, ko, _) = finish(sp, put, folded, better);
    if !sp.model.tournament { return (0..n).map(|i| s[i] - sp.start[i]).collect(); }
    let m = &sp.model; let eps = 1e-9;
    let mut all: Vec<f64> = s.clone(); all.extend(&m.others);
    let mut head = m.bounties.clone(); let mut v = vec![0.0; n];
    let bust: Vec<usize> = (0..n).filter(|&i| s[i] < eps).collect();
    if !head.is_empty() { for &j in &bust { for i in 0..n { if ko[j][i] > 0.0 && i != j { v[i] += ko[j][i] * m.cash_share * m.bounties[j]; head[i] += ko[j][i] * (1.0 - m.cash_share) * m.bounties[j]; } } } }
    let alive: Vec<usize> = (0..all.len()).filter(|&i| i >= n || s[i] >= eps).collect();
    let st: Vec<f64> = alive.iter().map(|&i| all[i]).collect();
    let e = icm(&st, &m.payouts);
    // found with a spot worked by hand (README, "Meanings"): the bounties still alive are shared out by chips
    let (chips, heads) = (st.iter().sum::<f64>(), if head.is_empty() { 0.0 } else { alive.iter().map(|&i| head[i]).sum::<f64>() });
    for (k, &i) in alive.iter().enumerate() { if i < n { v[i] += e[k]; v[i] += heads * st[k] / chips; } }
    // out together: more chips before the hand finishes higher; equal stacks share the places
    let before = |i: usize| sp.start[i] + sp.invested[i] + sp.ante[i];
    let mut b = bust.clone(); b.sort_by(|&x, &y| before(y).total_cmp(&before(x)));
    let prize = |p: usize| m.payouts.get(p).copied().unwrap_or(0.0);
    let mut k = 0;
    while k < b.len() {
        let mut e = k; while e < b.len() && (before(b[e]) - before(b[k])).abs() < eps { e += 1; }
        let sum: f64 = (k..e).map(|q| prize(alive.len() + q)).sum();
        for q in k..e { v[b[q]] += sum / (e - k) as f64; }
        k = e;
    }
    v
}
