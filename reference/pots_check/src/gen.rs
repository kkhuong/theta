//! Random spots, fixed by their seed.
use crate::cards::*;
fn cls(i: usize) -> String { let r = |x: usize| &RANKS[x..x + 1]; let (a, b) = (i / 13, i % 13); if a == b { format!("{}{}", r(a), r(a)) } else if a > b { format!("{}{}s", r(a), r(b)) } else { format!("{}{}o", r(b), r(a)) } }
/// Classes from strong to weak by a rough score, for ranges that look like real ones.
fn order() -> Vec<usize> { let mut v: Vec<usize> = (0..169).collect(); let sc = |i: usize| { let (a, b) = (i / 13, i % 13); let (h, l) = (a.max(b) as f64, a.min(b) as f64); if a == b { 22.0 + 2.6 * h } else { 1.9 * h + 1.1 * l + if a > b { 4.0 } else { 0.0 } - (h - l - 1.0).min(4.0) } }; v.sort_by(|&x, &y| sc(y).total_cmp(&sc(x))); v }
fn combos(g: &mut Rng, bm: u64, n: usize) -> String { // n combos from a few classes, so that players share cards
    let mut v = vec![]; while v.len() < n { let c = range(&cls(g.below(169))); let k = 1 + g.below(4); for _ in 0..k { let h = c[g.below(c.len())]; if h.mask() & bm == 0 && !v.iter().any(|x: &String| x.starts_with(&h.name())) { v.push(if g.chance(0.2) { format!("{}:{}", h.name(), [0.25, 0.5, 0.75][g.below(3)]) } else { h.name() }); } } } v.truncate(n); v.join(",") }
fn wide(g: &mut Rng, lo: usize, hi: usize) -> String { let o = order(); let a = g.below(12); let k = lo + g.below(hi - lo + 1); o[a..(a + k).min(169)].iter().map(|&c| if g.chance(0.15) { format!("{}:0.5", cls(c)) } else { cls(c) }).collect::<Vec<_>>().join(",") }
fn list(v: &[f64]) -> String { format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")) }
fn payouts(g: &mut Rng, n: usize) -> Vec<f64> { let mut v = vec![40.0 + g.below(20) as f64]; while v.len() < n { let l = *v.last().unwrap(); v.push((l * (0.5 + 0.1 * g.below(6) as f64) * 10.0).round() / 10.0); } v }
/// The end-of-hand model for n players: JSON fields to add.
pub fn model(g: &mut Rng, k: usize, n: usize, big: bool) -> (String, String) {
    let others: Vec<f64> = (0..1 + g.below(4)).map(|_| 5.0 + g.below(150) as f64).collect(); let o = format!(",\"others\":{}", list(&others)); let m = n + others.len();
    if big && n > 3 && k > 2 { return ("chip".into(), String::new()); }
    let pays = |g: &mut Rng, m: usize| { let q = 2 + g.below(m - 1); list(&payouts(g, q)) };
    match k {
        0 | 1 => ("chip".into(), String::new()),
        2 => { let c = [1, 3, 1000][g.below(3)]; ("rake".into(), format!(",\"rake\":{{\"fraction\":0.05,\"cap\":{c}}}")) }
        3 => ("icm".into(), format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":{}}}", pays(g, n))),
        4 => ("icm+others".into(), format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":{}}}{o}", pays(g, m))),
        5 => { let f: Vec<f64> = (0..12 + g.below(40)).map(|_| 10.0 + g.below(200) as f64).collect(); let p = payouts(g, 9); ("mtt_icm".into(), format!(",\"equity\":{{\"model\":\"mtt_icm\",\"payouts\":{},\"other_stacks\":{}}}", list(&p), list(&f))) }
        6 => ("satellite".into(), format!(",\"equity\":{{\"model\":\"satellite\",\"seats\":{},\"seat_value\":100,\"extra\":[{}]}}{o}", 1 + g.below(m - 1), g.below(30))),
        7 => ("knockout".into(), format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":{},\"bounty\":{{\"type\":\"knockout\",\"amount\":{}}}}}{o}", pays(g, m), 2 + g.below(20))),
        _ => { let b: Vec<f64> = (0..m).map(|_| 2.0 + g.below(30) as f64).collect(); ("progressive".into(), format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":{},\"bounty\":{{\"type\":\"progressive\",\"bounties\":{},\"factor\":{}}}}}{o}", pays(g, m), list(&b), [0.5, 0.25, 1.0][g.below(3)])) }
    }
}
pub fn post(seed: u64, street: usize, side: bool) -> String {
    let mut g = Rng(seed.wrapping_mul(7919).wrapping_add(street as u64 * 1_000_003)); let g = &mut g; for _ in 0..3 { g.next(); }
    let turn = street == 4; let n = if g.chance(0.6) { 3 } else { 4 }; let big = g.chance(if turn { 0.35 } else { 0.25 });
    let mut b: Vec<u8> = vec![]; while b.len() < street { let c = g.below(52) as u8; if !b.contains(&c) { b.push(c); } } if g.chance(0.12) { b = cards("TcJdQhKs2c")[..street].to_vec(); if !turn { b[4] = card("9h"); } }
    let bm: u64 = b.iter().map(|c| 1u64 << c).sum();
    let mut stacks: Vec<f64> = (0..n).map(|_| 6.0 + g.below(150) as f64).collect(); if g.chance(0.25) { let s = stacks[0]; stacks.iter_mut().for_each(|x| *x = s); }
    let allin = if side || g.chance(0.18) { let i = g.below(n); stacks[i] = 0.0; true } else { false };
    let same = g.chance(0.1); let one = g.chance(0.12);
    let size = |g: &mut Rng| if turn { [(5, 14), (3, 6)][n - 3] } else { [(5, 40), (3, 16)][n - 3] }.pick(g);
    let mut rs: Vec<String> = (0..n).map(|_| if big { if n == 3 { if turn { wide(g, 6, 12) } else { wide(g, 18, 60) } } else if turn { wide(g, 2, 3) } else { wide(g, 5, 10) } } else { let k = size(g); combos(g, bm, k) }).collect();
    if same { let r = rs[0].clone(); rs.iter_mut().for_each(|x| *x = r.clone()); } if one { let i = g.below(n); rs[i] = combos(g, bm, 1); }
    let inv = 5 + g.below(10); let pl: Vec<String> = (0..n).map(|i| format!("{{\"name\":\"{}\",\"stack\":{},\"invested\":{},\"range\":\"{}\"}}", &"ABCDE"[i..i + 1], stacks[i], if side && stacks[i] == 0.0 { inv / 2 } else { inv }, rs[i])).collect();
    let (bet, raise) = if turn { ([33, 50, 75, 120][g.below(4)].to_string(), ["", "60"][g.below(2)]) } else { (["33,75", "50", "25,100", "66,150"][g.below(4)].to_string(), ["", "50", "100"][g.below(3)]) };
    let k = (seed % 9) as usize; let (name, model) = model(g, k, n, big);
    let bun = if g.chance(0.3) && !turn { let f: Vec<String> = (0..1 + g.below(2)).map(|i| { let r = if big { wide(g, 4, 6) } else { let k = 2 + g.below(3); (0..k).map(|_| cls(g.below(169))).collect::<Vec<_>>().join(",") }; format!("{{\"seat\":\"{}\",\"range\":\"{r}\"}}", ["CO", "U8"][i]) }).collect(); format!(",\"bunching\":{{\"folded\":[{}]}}", if big { f[0].clone() } else { f.join(",") }) } else { ",\"bunching\":\"none\"".into() };
    let first = (0..n).find(|&i| stacks[i] > 0.0).unwrap(); let lock = if g.chance(0.12) { let h: Vec<String> = range(&rs[first]).iter().filter(|h| h.mask() & bm == 0).take(3).map(|h| h.name()).collect(); format!(",\"locks\":[{{\"line\":\"\",\"player\":\"{}\",\"strategy\":{{\"x\":\"{}\"}}}}]", &"ABCDE"[first..first + 1], h.join(",")) } else { String::new() };
    format!("{{\"tag\":\"{name}{}{}{}{}{}{}\",\"board\":\"{}\",\"pot\":{},\"players\":[{}],\"bets\":{{\"bet\":[{bet}],\"raise\":[{raise}],\"allin\":{}}},\"cap\":{},\"round_to\":{},\"iterations\":{},\"target_exploitability\":0.01{model}{bun}{lock},\"detail_depth\":99,\"hand_evs\":true,\"device\":\"cpu\"}}",
        if bun.contains("folded") { "+bunching" } else { "" }, if allin { "+allin" } else { "" }, if one { "+onehand" } else { "" }, if same { "+same" } else { "" }, if big { "+wide" } else { "" }, if lock.is_empty() { "" } else { "+lock" },
        b.iter().map(|&c| name_of(c)).collect::<String>(), inv * n + g.below(40), pl.join(","), n < 4 || g.chance(0.7), 2 + g.below(2), [1.0, 0.1][g.below(2)], 40 + g.below(300))
}
fn name_of(c: u8) -> String { name(c) }
trait Pick { fn pick(self, g: &mut Rng) -> usize; }
impl Pick for (usize, usize) { fn pick(self, g: &mut Rng) -> usize { self.0 + g.below(self.1 - self.0 + 1) } }
