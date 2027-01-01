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
pub fn post(seed: u64, street: usize) -> String {
    let mut g = Rng(seed.wrapping_mul(7919).wrapping_add(street as u64 * 1_000_003)); let g = &mut g; for _ in 0..3 { g.next(); }
    let turn = street == 4; let n = if g.chance(0.6) { 3 } else { 4 }; let big = g.chance(if turn { 0.35 } else { 0.25 });
    let mut b: Vec<u8> = vec![]; while b.len() < street { let c = g.below(52) as u8; if !b.contains(&c) { b.push(c); } } if g.chance(0.12) { b = cards("TcJdQhKs2c")[..street].to_vec(); if !turn { b[4] = card("9h"); } }
    let bm: u64 = b.iter().map(|c| 1u64 << c).sum();
    let mut stacks: Vec<f64> = (0..n).map(|_| 6.0 + g.below(150) as f64).collect(); if g.chance(0.25) { let s = stacks[0]; stacks.iter_mut().for_each(|x| *x = s); }
    let allin = if g.chance(0.18) { let i = g.below(n); stacks[i] = 0.0; true } else { false };
    let same = g.chance(0.1); let one = g.chance(0.12);
    let size = |g: &mut Rng| if turn { [(5, 14), (3, 6)][n - 3] } else { [(5, 40), (3, 16)][n - 3] }.pick(g);
    let mut rs: Vec<String> = (0..n).map(|_| if big { if n == 3 { if turn { wide(g, 6, 12) } else { wide(g, 18, 60) } } else if turn { wide(g, 2, 3) } else { wide(g, 5, 10) } } else { let k = size(g); combos(g, bm, k) }).collect();
    if same { let r = rs[0].clone(); rs.iter_mut().for_each(|x| *x = r.clone()); } if one { let i = g.below(n); rs[i] = combos(g, bm, 1); }
    let inv = 5 + g.below(10); let pl: Vec<String> = (0..n).map(|i| format!("{{\"name\":\"{}\",\"stack\":{},\"invested\":{},\"range\":\"{}\"}}", &"ABCDE"[i..i + 1], stacks[i], inv, rs[i])).collect();
    let (bet, raise) = if turn { ([33, 50, 75, 120][g.below(4)].to_string(), ["", "60"][g.below(2)]) } else { (["33,75", "50", "25,100", "66,150"][g.below(4)].to_string(), ["", "50", "100"][g.below(3)]) };
    let k = (seed % 9) as usize; let (name, model) = model(g, k, n, big);
    let bun = if g.chance(0.3) && !turn { let f: Vec<String> = (0..1 + g.below(2)).map(|i| { let r = if big { wide(g, 4, 6) } else { let k = 2 + g.below(3); (0..k).map(|_| cls(g.below(169))).collect::<Vec<_>>().join(",") }; format!("{{\"seat\":\"{}\",\"range\":\"{r}\"}}", ["CO", "U8"][i]) }).collect(); format!(",\"bunching\":{{\"folded\":[{}]}}", if big { f[0].clone() } else { f.join(",") }) } else { ",\"bunching\":\"none\"".into() };
    let first = (0..n).find(|&i| stacks[i] > 0.0).unwrap(); let lock = if g.chance(0.12) { let h: Vec<String> = range(&rs[first]).iter().filter(|h| h.mask() & bm == 0).take(3).map(|h| h.name()).collect(); format!(",\"locks\":[{{\"line\":\"\",\"player\":\"{}\",\"strategy\":{{\"x\":\"{}\"}}}}]", &"ABCDE"[first..first + 1], h.join(",")) } else { String::new() };
    format!("{{\"tag\":\"{name}{}{}{}{}{}{}\",\"board\":\"{}\",\"pot\":{},\"players\":[{}],\"bets\":{{\"bet\":[{bet}{}],\"raise\":[{raise}]}},\"cap\":{},\"round_to\":{},\"iterations\":{},\"target_exploitability\":0.01{model}{bun}{lock},\"detail_depth\":99,\"hand_evs\":true,\"device\":\"cpu\"}}",
        if bun.contains("folded") { "+bunching" } else { "" }, if allin { "+allin" } else { "" }, if one { "+onehand" } else { "" }, if same { "+same" } else { "" }, if big { "+wide" } else { "" }, if lock.is_empty() { "" } else { "+lock" },
        b.iter().map(|&c| name_of(c)).collect::<String>(), inv * n + g.below(40), pl.join(","), if n < 4 || g.chance(0.7) { ",\"a\"" } else { "" }, 2 + g.below(2), [1.0, 0.1][g.below(2)], 40 + g.below(300))
}
fn name_of(c: u8) -> String { name(c) }
trait Pick { fn pick(self, g: &mut Rng) -> usize; }
impl Pick for (usize, usize) { fn pick(self, g: &mut Rng) -> usize { self.0 + g.below(self.1 - self.0 + 1) } }

/// One or two players all-in before the board for less than the others put in, and stacks that go in one after another after it.
/// Big blind 2, small blind 1. "rule" says what the chips of the pot are; even seeds also tell Theta the blinds, the ante and the seats.
pub fn side(seed: u64) -> String {
    let mut g = Rng(seed.wrapping_mul(32_452_843) + 3); let g = &mut g; for _ in 0..3 { g.next(); }
    let told = seed % 2 == 0; let turn = seed % 4 >= 2; let n = 3 + (seed % 3 != 0) as usize; let two = n == 4 && seed % 3 == 1;
    let sets: &[&[&str]] = if n == 3 { &[&["SB", "BB", "BTN"], &["BB", "CO", "BTN"], &["SB", "CO", "BTN"], &["HJ", "CO", "BTN"]] } else { &[&["SB", "BB", "CO", "BTN"], &["BB", "HJ", "CO", "BTN"], &["LJ", "HJ", "CO", "BTN"], &["SB", "HJ", "CO", "BTN"]] };
    let seats = sets[g.below(4)]; let level = 5.0 + g.below(9) as f64; let ante: f64 = if g.chance(0.7) { 2.0 } else { 0.0 }; let first = g.chance(0.5);
    let mut b: Vec<u8> = vec![]; while b.len() < if turn { 4 } else { 5 } { let c = g.below(52) as u8; if !b.contains(&c) { b.push(c); } } let bm: u64 = b.iter().map(|c| 1u64 << c).sum();
    let mut short: Vec<usize> = vec![]; while short.len() < 1 + two as usize { let i = g.below(n); if !short.contains(&i) && (told || seats[i] != "BB") { short.push(i); } }
    let mut st: Vec<f64> = vec![]; while st.len() < n { let x = 6.0 + g.below(if turn { 30 } else { 60 }) as f64; if !st.contains(&x) { st.push(x); } }
    let (mut live, mut dead) = (vec![level; n], vec![0.0; n]); let mut used = vec![];
    for i in 0..n { let bb = seats[i] == "BB"; if bb { dead[i] = ante; }
        if short.contains(&i) { st[i] = 0.0; let mut s; loop { s = if told { [1.0, 1.5, 2.0, 3.0, 4.0][g.below(5)] } else { 2.0 + g.below(3) as f64 }; if !used.contains(&s) { break; } } used.push(s); live[i] = s;
            if bb { let all: f64 = [2.0, 3.0, 3.5][g.below(3)]; if first { dead[i] = ante.min(all); live[i] = all - dead[i]; } else { live[i] = 2f64.min(all); dead[i] = all - live[i]; if ante == 0.0 { dead[i] = 0.0; } } } } }
    let mut gone = vec![]; let mut lost = 0.0; if !seats.contains(&"SB") { gone.push(1.0); } if !seats.contains(&"BB") { gone.push(2.0); lost = ante; }
    let pot = live.iter().chain(&dead).chain(&gone).sum::<f64>() + lost;
    let pl: Vec<String> = (0..n).map(|i| { let k = if turn { [9, 5][n - 3] } else { [22, 11][n - 3] }; format!("{{\"name\":\"{}\",\"stack\":{},\"invested\":{},\"range\":\"{}\"}}", &"ABCD"[i..i + 1], st[i], live[i] + dead[i], combos(g, bm, k)) }).collect();
    let (name, eq) = match seed % 5 { 0 | 1 | 3 => ("chip", ""), 2 => ("icm", ",\"equity\":{\"model\":\"icm\",\"payouts\":[50,30,20]}"), _ => ("knockout", ",\"equity\":{\"model\":\"icm\",\"payouts\":[50,30,20],\"bounty\":{\"type\":\"knockout\",\"amount\":8}}") };
    let tell = if told { format!(",\"small_blind\":1,\"big_blind\":2,\"ante\":{ante}{},\"seats\":{{\"in_pot\":[{}]}}", if ante > 0.0 { format!(",\"ante_type\":\"{}\"", if first { "bb_ante_first" } else { "bb_blind_first" }) } else { String::new() }, seats.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(",")) } else { String::new() };
    format!("{{\"tag\":\"{name}{}{}{}\",\"rule\":{{\"seats\":\"{}\",\"live\":{},\"ante\":{},\"folded\":{}}},\"board\":\"{}\",\"pot\":{pot},\"players\":[{}],\"bets\":{{\"bet\":[60,\"a\"],\"raise\":[]}},\"cap\":3,\"round_to\":1,\"iterations\":200,\"target_exploitability\":0.01{eq}{tell},\"bunching\":\"none\",\"detail_depth\":99,\"hand_evs\":true,\"device\":\"cpu\"}}",
        if turn { "+turn" } else { "+river" }, if two { "+two" } else { "+one" }, if told { "+told" } else { "" }, seats.join(" "), list(&live), list(&dead), list(&gone), b.iter().map(|&c| name_of(c)).collect::<String>(), pl.join(","))
}
