//! Cards (rank*4+suit, suits c d h s), hand ranking by plain counting, ranges.
pub const RANKS: &str = "23456789TJQKA";
pub fn card(s: &str) -> u8 {
    let mut c = s.chars();
    let r = RANKS.find(c.next().unwrap()).unwrap_or_else(|| panic!("card {s}"));
    (r * 4 + "cdhs".find(c.next().unwrap()).unwrap()) as u8
}
pub fn name(c: u8) -> String { format!("{}{}", &RANKS[(c / 4) as usize..(c / 4) as usize + 1], &"cdhs"[(c % 4) as usize..(c % 4) as usize + 1]) }
pub fn cards(s: &str) -> Vec<u8> { let t: String = s.chars().filter(|c| !c.is_whitespace() && *c != ',').collect(); (0..t.len() / 2).map(|i| card(&t[2 * i..2 * i + 2])).collect() }

/// High card of the best straight in a 13-bit rank set (3 = five high), if any.
fn straight(m: u32) -> Option<u32> {
    for hi in (4..13).rev() { if m >> (hi - 4) & 31 == 31 { return Some(hi); } }
    if m & 0x100f == 0x100f { Some(3) } else { None }
}
/// Bigger is better; equal is a tie. Any 5 to 7 cards.
pub fn rank(cs: &[u8]) -> u32 {
    let (mut cnt, mut suit) = ([0u8; 13], [0u32; 4]);
    for &c in cs { cnt[(c / 4) as usize] += 1; suit[(c % 4) as usize] |= 1 << (c / 4); }
    let all = suit[0] | suit[1] | suit[2] | suit[3];
    let top = |mut m: u32, k: usize| { let mut v = 0; for _ in 0..k { v *= 13; if m != 0 { let h = 31 - m.leading_zeros(); v += h; m &= !(1 << h); } } v };
    let cat = |c: u32, v: u32| c * 400_000 + v;
    let fl = suit.iter().find(|m| m.count_ones() >= 5);
    if let Some(&m) = fl { if let Some(h) = straight(m) { return cat(8, h); } }
    let of = |k: u8| (0..13).filter(|&r| cnt[r] >= k).fold(0u32, |a, r| a | 1 << r);
    let (p, t, q) = (of(2), of(3), of(4));
    let hi = |m: u32| 31 - m.leading_zeros();
    if q != 0 { let h = hi(q); return cat(7, h * 13 + top(all & !(1 << h), 1)); }
    if t != 0 { let h = hi(t); let r = p & !(1 << h); if r != 0 { return cat(6, h * 13 + hi(r)); } }
    if let Some(&m) = fl { return cat(5, top(m, 5)); }
    if let Some(h) = straight(all) { return cat(4, h); }
    if t != 0 { let h = hi(t); return cat(3, h * 169 + top(all & !(1 << h), 2)); }
    if p.count_ones() >= 2 { let a = hi(p); let b = hi(p & !(1 << a)); return cat(2, (a * 13 + b) * 13 + top(all & !(1 << a) & !(1 << b), 1)); }
    if p != 0 { let a = hi(p); return cat(1, a * 2197 + top(all & !(1 << a), 3)); }
    cat(0, top(all, 5))
}
/// Hand class 0..169 in the documented cell order.
pub fn class(a: u8, b: u8) -> usize {
    let (h, l) = ((a / 4).max(b / 4) as usize, (a / 4).min(b / 4) as usize);
    if h == l { 14 * h } else if a % 4 == b % 4 { 13 * h + l } else { 13 * l + h }
}
#[derive(Clone, Copy, Debug)]
pub struct Hand { pub a: u8, pub b: u8, pub w: f64 }
impl Hand {
    pub fn mask(&self) -> u64 { 1 << self.a | 1 << self.b }
    pub fn name(&self) -> String { format!("{}{}", name(self.a.max(self.b)), name(self.a.min(self.b))) }
}
pub fn key(s: &str) -> (u8, u8) { let c = cards(s); (c[0].max(c[1]), c[0].min(c[1])) }
/// Range text: AA, TT+, 99-66, AKs, AK, A2s+, K8o-K2o, AsKd, each with an optional :weight.
pub fn range(text: &str) -> Vec<Hand> {
    let mut w = vec![0f64; 52 * 52];
    for part in text.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()) {
        let (t, wt) = match part.split_once(':') { Some((a, b)) => (a.trim(), b.trim().parse().unwrap()), None => (part, 1.0) };
        let r = |c: char| RANKS.find(c);
        let ch: Vec<char> = t.chars().collect();
        if ch.len() == 4 && r(ch[1]).is_none() && ch[1].is_ascii_lowercase() { let k = key(t); w[k.0 as usize * 52 + k.1 as usize] = wt; continue; }
        let (one, two) = (r(ch[0]).unwrap(), r(ch[1]).unwrap());
        let (h, l) = (one.max(two), one.min(two));
        let suit = ch.get(2).copied().filter(|c| "so".contains(*c));
        let lows: Vec<(usize, usize)> = if let Some((_, e)) = t.split_once('-') {
            let e: Vec<char> = e.chars().collect(); let (eh, el) = (r(e[0]).unwrap(), r(e[1]).unwrap());
            if h == l { (el.min(l)..=el.max(l)).map(|x| (x, x)).collect() } else { assert!(eh == h, "span {t}"); (el.min(l)..=el.max(l)).map(|x| (h, x)).collect() }
        } else if t.ends_with('+') { if h == l { (l..13).map(|x| (x, x)).collect() } else { (l..h).map(|x| (h, x)).collect() } } else { vec![(h, l)] };
        for (h, l) in lows { for a in 0..4 { for b in 0..4 {
            if h == l && a <= b { continue; }
            if h != l && (suit == Some('s') && a != b || suit == Some('o') && a == b) { continue; }
            w[(h * 4 + a) * 52 + l * 4 + b] = wt;
        } } }
    }
    (0..52 * 52).filter(|&i| w[i] > 0.0).map(|i| Hand { a: (i / 52) as u8, b: (i % 52) as u8, w: w[i] }).collect()
}
/// splitmix64
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 { self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15); let mut z = self.0; z = (z ^ z >> 30).wrapping_mul(0xbf58476d1ce4e5b9); z = (z ^ z >> 27).wrapping_mul(0x94d049bb133111eb); z ^ z >> 31 }
    pub fn below(&mut self, n: usize) -> usize { ((self.next() >> 32) * n as u64 >> 32) as usize }
    pub fn chance(&mut self, p: f64) -> bool { (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p }
}
