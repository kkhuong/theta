//! Postflop: the tree is walked by the rules of the game from the actions of the answer; every end is counted over every deal.
use crate::{cards::*, json::J, pay::*};
use std::collections::HashMap;

#[derive(Clone)]
pub struct Bet { pub put: Vec<f64>, pub street: Vec<f64>, pub folded: Vec<bool>, pub acted: Vec<bool>, pub seen: Vec<f64>, pub cur: f64, pub raise: f64, pub count: usize, pub board: Vec<u8> }
pub enum Kind { Act { p: usize, strat: Vec<Vec<f64>>, kids: Vec<usize> }, Deal { #[cfg_attr(not(test), allow(dead_code))] cards: Vec<u8>, kids: Vec<usize> }, End { t: usize } }
pub struct Node { pub path: String, pub kind: Kind }
pub struct End { pub card: Option<u8>, pub runout: bool, pub reach: Vec<Vec<f64>>, pub put: Vec<f64>, pub folded: Vec<bool> }
pub struct Spot5 { pub sp: Spot, pub board: Vec<u8>, pub hands: Vec<Vec<Hand>>, pub names: Vec<String>, pub min_bet: f64, pub round: f64, pub call: J }

pub fn read(call: &J) -> Spot5 {
    let pl = call.get("players").arr(); let n = pl.len(); let board = cards(call.get("board").str());
    let bm: u64 = board.iter().map(|c| 1u64 << c).sum();
    let start: Vec<f64> = pl.iter().map(|p| p.get("stack").f(0.0)).collect();
    let hands = pl.iter().map(|p| range(p.get("range").str()).into_iter().filter(|h| h.mask() & bm == 0).collect()).collect();
    let model = Model::read(call.get("equity"), call.get("rake"), n, &call.get("others").nums());
    // a spot of the kind side says what each chip in the pot is: live, a dead ante, or left by a player who folded
    let rule = call.get("rule"); let (invested, ante) = if rule.is_null() { (pl.iter().map(|p| p.get("invested").f(0.0)).collect(), vec![0.0; n]) } else { (rule.get("live").nums(), rule.get("ante").nums()) };
    Spot5 { sp: Spot { start, invested, ante, gone: rule.get("folded").nums(), pot: call.get("pot").f(0.0), model }, board, hands,
        names: pl.iter().map(|p| p.get("name").str().to_string()).collect(), min_bet: call.get("big_blind").f(1.0), round: call.get("round_to").f(1.0), call: call.clone() }
}
pub struct Tree<'a> { pub s: &'a Spot5, pub nodes: Vec<Node>, pub ends: Vec<End>, pub missing: Vec<String>, pub faults: Vec<String>, map: HashMap<String, &'a J>, pub used: usize, /* decisions where a short all-in closed the raising */ pub closed: usize, index: Vec<HashMap<(u8, u8), usize>>, /* a suit asked for by its twin */ swap: Option<(u8, u8)> }
/// Swaps two suits in a card.
fn sw(c: u8, s: Option<(u8, u8)>) -> u8 { match s { Some((a, b)) if c % 4 == a => c - a + b, Some((a, b)) if c % 4 == b => c - b + a, _ => c } }
const E: f64 = 1e-6;
impl<'a> Tree<'a> {
    pub fn new(s: &'a Spot5, reports: &'a [&'a J]) -> Tree<'a> {
        let mut map = HashMap::new();
        for r in reports { for k in ["nodes", "lines"] { for x in r.get(k).arr() { if !x.get("actions").arr().is_empty() && !x.get("strategy").is_null() { map.insert(x.get("path").str().to_string(), x); } } } }
        let index = s.hands.iter().map(|h| h.iter().enumerate().map(|(i, x)| ((x.a.max(x.b), x.a.min(x.b)), i)).collect()).collect();
        let mut t = Tree { s, nodes: vec![], ends: vec![], missing: vec![], faults: vec![], map, used: 0, closed: 0, index, swap: None };
        let n = s.hands.len();
        let b = Bet { put: vec![0.0; n], street: vec![0.0; n], folded: vec![false; n], acted: vec![false; n], seen: vec![0.0; n], cur: 0.0, raise: s.min_bet, count: 0, board: s.board.clone() };
        let reach = s.hands.iter().map(|h| h.iter().map(|x| x.w).collect()).collect();
        t.walk(String::new(), b, 0, reach); t
    }
    /// Whether swapping two suits changes neither the board nor any range.
    fn twins(&self, a: u8, b: u8) -> bool {
        let s = Some((a, b)); if !self.s.call.get("locks").arr().is_empty() || self.s.board.iter().any(|&c| !self.s.board.contains(&sw(c, s))) { return false; }
        self.s.hands.iter().zip(&self.index).all(|(h, ix)| h.iter().all(|x| { let (p, q) = (sw(x.a, s), sw(x.b, s)); ix.get(&(p.max(q), p.min(q))).is_some_and(|&k| h[k].w == x.w) }))
    }
    fn fault(&mut self, s: String) { if self.faults.len() < 20 { self.faults.push(s); } }
    fn end(&mut self, path: String, b: &Bet, runout: bool, reach: Vec<Vec<f64>>) -> usize {
        self.ends.push(End { card: b.board.get(self.s.board.len()).copied(), runout, reach, put: b.put.clone(), folded: b.folded.clone() });
        self.nodes.push(Node { path, kind: Kind::End { t: self.ends.len() - 1 } }); self.nodes.len() - 1
    }
    fn walk(&mut self, path: String, b: Bet, from: usize, reach: Vec<Vec<f64>>) -> usize {
        let n = b.put.len(); let left = |i: usize| self.s.sp.start[i] - b.put[i];
        let live: Vec<usize> = (0..n).filter(|&i| !b.folded[i]).collect();
        if live.len() == 1 { return self.end(path, &b, false, reach); }
        let able = live.iter().filter(|&&i| left(i) > E).count();
        // who acts: the next live player with chips who owes something or has not acted; nobody to bet against means no action
        let next = (0..n).map(|k| (from + k) % n).find(|&i| !b.folded[i] && left(i) > E && (b.street[i] < b.cur - E || !b.acted[i] && able > 1));
        let Some(p) = next else {
            if b.board.len() == 5 { return self.end(path, &b, false, reach); }
            if able <= 1 { return self.end(path, &b, true, reach); }
            let me = self.nodes.len(); self.nodes.push(Node { path: path.clone(), kind: Kind::Deal { cards: vec![], kids: vec![] } });
            let (mut cs, mut kids) = (vec![], vec![]);
            for c in 0..52u8 { if b.board.contains(&c) { continue; }
                let mut nb = b.clone(); nb.board.push(c); nb.street = vec![0.0; n]; nb.acted = vec![false; n]; nb.seen = vec![0.0; n]; nb.cur = 0.0; nb.raise = self.s.min_bet; nb.count = 0;
                let r = reach.iter().zip(&self.s.hands).map(|(r, h)| r.iter().zip(h).map(|(x, h)| if h.mask() >> c & 1 == 1 { 0.0 } else { *x }).collect()).collect();
                self.swap = (0..c % 4).find(|&t| self.twins(t, c % 4)).map(|t| (t, c % 4));
                cs.push(c); kids.push(self.walk(format!("{path}-/{}", name(c)), nb, 0, r)); }
            self.swap = None; self.nodes[me].kind = Kind::Deal { cards: cs, kids }; return me;
        };
        let me = self.nodes.len(); self.nodes.push(Node { path: path.clone(), kind: Kind::Deal { cards: vec![], kids: vec![] } });
        // a river of a suit that is the twin of another is given under the other's name, with the suits of the hands swapped
        let ask = match (self.swap, path.find('/')) { (Some(_), Some(i)) => format!("{}{}{}", &path[..i + 1], name(sw(card(&path[i + 1..i + 3]), self.swap)), &path[i + 3..]), _ => path.clone() };
        let Some(x) = self.map.get(&ask).copied() else { if !self.missing.contains(&ask) { self.missing.push(ask); } return me };
        self.used += 1;
        if x.get("player").str() != self.s.names[p] { self.fault(format!("{path}: {} acts, by the rules {}", x.get("player").str(), self.s.names[p])); return me; }
        let pot = self.s.sp.pot + b.put.iter().sum::<f64>();
        if (x.get("pot").f(pot) - pot).abs() > 0.006 { self.fault(format!("{path}: pot {} should be {pot}", x.get("pot").f(0.0))); }
        let labels: Vec<String> = x.get("actions").arr().iter().map(|a| a.str().to_string()).collect();
        // strategies
        let mut strat = vec![vec![0.0; labels.len()]; self.s.hands[p].len()]; let mut seen = 0;
        for (h, v) in x.get("strategy").obj() {
            let v = v.nums(); let sum: f64 = v.iter().sum();
            let k = key(h); let (q, r) = (sw(k.0, self.swap), sw(k.1, self.swap));
            let Some(&i) = self.index[p].get(&(q.max(r), q.min(r))) else { self.fault(format!("{path}: {h} is not in the range")); continue };
            if self.s.hands[p][i].mask() & b.board.iter().map(|c| 1u64 << c).sum::<u64>() != 0 { self.fault(format!("{path}: {h} holds a card of the board")); continue; }
            if (sum - 1.0).abs() > 1e-4 * v.len() as f64 || v.iter().any(|q| !(-1e-9..=1.0 + 1e-9).contains(q)) { self.fault(format!("{path}: {h} plays {v:?}")); }
            seen += 1; strat[i] = v.iter().map(|q| q / sum).collect();
        }
        let dead: u64 = b.board.iter().map(|c| 1u64 << c).sum();
        let want = self.s.hands[p].iter().filter(|h| h.mask() & dead == 0).count();
        let gone = (0..self.s.hands[p].len()).filter(|&i| self.s.hands[p][i].mask() & dead == 0 && strat[i].iter().sum::<f64>() == 0.0 && reach[p][i] > 1e-3 * self.s.hands[p][i].w).count();
        if gone > 0 || seen > want { self.fault(format!("{path}: {gone} hands that get here have no strategy")); }
        for x in &mut strat { if x.iter().sum::<f64>() == 0.0 { let k = x.len() as f64; x.iter_mut().for_each(|q| *q = 1.0 / k); } }
        let tocall = b.cur - b.street[p];
        // no raise after a short all-in unless what p faces adds up to a full raise
        let open = !b.acted[p] || b.cur - b.seen[p] >= b.raise - E;
        let others = live.iter().any(|&i| i != p && left(i) + b.street[i] > b.cur + E);
        // the other way round: whoever may raise is offered it (all-in is on the menu, the cap not reached)
        if b.cur > 0.0 && !open { self.closed += 1; }
        let cap = self.s.call.get("cap").f(99.0) as usize; let menu = ["bet", "raise"].iter().any(|k| self.s.call.get("bets").get(k).arr().iter().any(|x| matches!(x, J::Str(s) if s == "a")));
        if menu && open && others && left(p) > tocall + E && b.count < cap && !labels.iter().any(|l| l.starts_with('b')) { self.fault(format!("{path}: no bet or raise offered")); }
        let mut kids = vec![];
        for (a, l) in labels.iter().enumerate() {
            let mut nb = b.clone(); nb.acted[p] = true;
            match &l[..1] {
                "f" => { if tocall <= E { self.fault(format!("{path}: a fold with nothing to call")); } nb.folded[p] = true; }
                "x" => { if tocall > E { self.fault(format!("{path}: a check facing a bet")); } }
                "c" => { if tocall <= E { self.fault(format!("{path}: a call of nothing")); } let c = tocall.min(left(p)); nb.put[p] += c; nb.street[p] += c; }
                "b" => {
                    let to: f64 = l[1..].parse().unwrap(); let add = to - b.street[p]; let eff = live.iter().filter(|&&i| i != p).map(|&i| left(i) + b.street[i]).fold(0.0, f64::max); let real = add >= left(p) - 0.006; let allin = real || to >= eff - 0.006;
                    let add = if real { left(p) } else { add }; let to = b.street[p] + add;
                    if add > left(p) + E { self.fault(format!("{path}: {l} is more than the stack")); }
                    if to <= b.cur + E { self.fault(format!("{path}: {l} does not raise")); }
                    if !allin && to - b.cur < b.raise - E { self.fault(format!("{path}: {l} is under the smallest raise (to {})", b.cur + b.raise)); }
                    if b.cur > 0.0 && !open { self.fault(format!("{path}: {l} raises although a short all-in did not reopen the betting")); }
                    if !others { self.fault(format!("{path}: {l} with nobody left who could call it")); }
                    self.size(&path, l, to, add, allin, &b, p, pot, tocall);
                    if to - b.cur >= b.raise - E { nb.raise = to - b.cur; }
                    nb.put[p] += add; nb.street[p] = to; nb.cur = to; nb.count += 1;
                }
                _ => self.fault(format!("{path}: action {l}")),
            }
            nb.seen[p] = nb.cur;
            let mut r = reach.clone(); for (h, q) in strat.iter().enumerate() { r[p][h] *= q[a]; }
            let np = if path.is_empty() { l.clone() } else { format!("{path}-{l}") };
            kids.push(self.walk(np, nb, (p + 1) % n, r));
        }
        self.nodes[me].kind = Kind::Act { p, strat, kids }; me
    }
    /// The amount against the menu: a listed share of the pot (after calling), rounded, never under the smallest raise, or all-in.
    fn size(&mut self, path: &str, l: &str, to: f64, _add: f64, allin: bool, b: &Bet, p: usize, pot: f64, tocall: f64) {
        if allin { return; }
        let m = self.s.call.get("bets"); let st = m.get(if b.board.len() == 4 { "turn" } else { "river" }); let m = if st.is_null() { m } else { st };
        let own = &self.s.call.get("bets").get(&self.s.call.get("players").arr()[p].get("name").str()).clone(); let m = if own.is_null() { m } else { own };
        let list = m.get(if b.cur > 0.0 { "raise" } else { "bet" }).nums(); let g = self.s.round;
        let ok = list.iter().any(|q| { let t = b.cur + q / 100.0 * (pot + tocall); (t - to).abs() <= g / 2.0 + E || (t < b.cur + b.raise && to <= b.cur + b.raise + g) });
        if !ok { self.fault(format!("{path}: {l} is no size of the menu {list:?} at a pot of {pot}")); }
    }
}
/// Whether every player can be dealt a hand of their range at once.
pub fn deals(h: &[Vec<Hand>], used: u64) -> bool { h.is_empty() || h[0].iter().any(|x| x.mask() & used == 0 && deals(&h[1..], used | x.mask())) }
/// Folded players: the weight of a live hand (marginal), or of a whole deal (exact).
pub struct Folded { pub combos: Vec<(u64, f64)> }
impl Folded {
    pub fn read(s: &Spot5) -> Option<Folded> {
        let f = s.call.get("bunching").get("folded").arr(); if f.is_empty() { return None; }
        let bm: u64 = s.board.iter().map(|c| 1u64 << c).sum(); let mut v = vec![(0u64, 1.0)];
        for x in f { let h = range(x.get("range").str()); let mut o = vec![]; for &(m, w) in &v { for k in &h { if (m | bm) & k.mask() == 0 { o.push((m | k.mask(), w * k.w)); } } } v = o; }
        Some(Folded { combos: v })
    }
    pub fn free(&self, m: u64) -> f64 { self.combos.iter().filter(|x| x.0 & m == 0).map(|x| x.1).sum() }
}
pub struct Out { pub ev: Vec<f64>, pub hand: Vec<Vec<f64>>, pub best: Vec<f64>, pub best_hand: Vec<Vec<f64>>, pub scale: f64, pub deals: usize,
    /// per node: chance of reaching it and every player's value there
    pub node: Vec<(f64, Vec<f64>)>, /* per node: each actor hand's value */ pub node_hand: Vec<Vec<f64>>, pub conserve: f64 }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bunch { Off, Marginal, Exact }

pub fn eval(s: &Spot5, t: &Tree, bunch: Bunch, threads: usize) -> Out {
    let n = s.hands.len(); let nt = t.ends.len(); let folded = Folded::read(s);
    let river = s.board.len() == 5; let bm: u64 = s.board.iter().map(|c| 1u64 << c).sum();
    // the value of every end for every order of the hands
    let codes = n.pow(n as u32); let mut scale = (f64::MAX, f64::MIN); let mut conserve = 0f64;
    let mut orders = vec![]; for c in 0..codes { let b: Vec<usize> = (0..n).map(|i| c / n.pow(i as u32) % n).collect(); if (0..n).all(|i| { let k = b[i]; (0..n).filter(|&j| b[j] < k).count() == k }) { orders.push((c, b)); } }
    let mut slot = vec![usize::MAX; codes]; for (k, o) in orders.iter().enumerate() { slot[o.0] = k; }
    let no = orders.len(); let mut pay = vec![vec![0.0; nt]; no * n];
    let mut cache: HashMap<String, Vec<Vec<f64>>> = HashMap::new();
    for (x, e) in t.ends.iter().enumerate() {
        let k = format!("{:?}{:?}", e.put, e.folded);
        let v = cache.entry(k).or_insert_with(|| orders.iter().map(|o| value(&s.sp, &e.put, &e.folded, &o.1)).collect());
        for (k, v) in v.iter().enumerate() {
            for i in 0..n { pay[k * n + i][x] = v[i]; scale.0 = scale.0.min(v[i]); scale.1 = scale.1.max(v[i]); }
            if !s.sp.model.tournament { let (fin, _, r) = finish(&s.sp, &e.put, &e.folded, &orders[k].1); conserve = conserve.max((fin.iter().sum::<f64>() + r - s.sp.pot - s.sp.start.iter().sum::<f64>()).abs()); }
        }
    }
    // reach by hand, then end
    let reach: Vec<Vec<Vec<f64>>> = (0..n).map(|i| (0..s.hands[i].len()).map(|h| t.ends.iter().map(|e| e.reach[i][h] / s.hands[i][h].w).collect()).collect()).collect();
    // ends grouped by river card
    let mut groups: Vec<(Option<u8>, std::ops::Range<usize>)> = vec![]; { let mut a = 0; while a < nt { let key = (t.ends[a].card, t.ends[a].runout); let mut b = a; while b < nt && (t.ends[b].card, t.ends[b].runout) == key { b += 1; } groups.push((key.0, a..b)); a = b; } }
    let ranks: Vec<Vec<Vec<u32>>> = (0..52u8).map(|c| if river && c > 0 { vec![] } else { let mut b = s.board.clone(); if !river { b.push(c); } let m = 1u64 << c;
        s.hands.iter().map(|hs| hs.iter().map(|h| if !river && (bm & m != 0 || h.mask() & m != 0) { 0 } else { let mut x = b.clone(); x.push(h.a); x.push(h.b); rank(&x) }).collect()).collect() }).collect();
    // marginal weights: [river card or 0][player][hand]
    let marg: Vec<Vec<Vec<f64>>> = if bunch != Bunch::Marginal { vec![] } else { let f = folded.as_ref().unwrap(); (0..=52u8).map(|c| { let m = if c < 52 { 1u64 << c } else { 0 }; if c < 52 && (river || bm & m != 0) { return vec![]; } let z = f.free(m).max(1e-300);
        s.hands.iter().map(|hs| hs.iter().map(|h| f.free(m | h.mask()) / z).collect()).collect() }).collect() };
    let base: Vec<f64> = if bunch == Bunch::Marginal && !river { let f = folded.as_ref().unwrap(); (0..52u8).map(|c| f.free(1 << c) / f.free(0)).collect() } else { vec![1.0; 52] };
    struct Acc { u: Vec<Vec<f64>>, m: Vec<Vec<f64>>, z: Vec<Vec<f64>>, deals: usize }
    let first = s.hands[0].len();
    let job = |lo: usize| {
        let mut a = Acc { u: s.hands.iter().map(|h| vec![0.0; h.len() * nt]).collect(), m: s.hands.iter().map(|h| vec![0.0; h.len() * nt]).collect(), z: s.hands.iter().map(|h| vec![0.0; h.len()]).collect(), deals: 0 };
        let mut ix = vec![0usize; n]; let mut h0 = lo;
        while h0 < first {
            ix.iter_mut().for_each(|x| *x = 0); ix[0] = h0; let mut p = 1; let mut used = vec![0u64; n + 1]; used[1] = s.hands[0][h0].mask();
            loop { // odometer over the other hands
                if ix[p] >= s.hands[p].len() { ix[p] = 0; p -= 1; if p == 0 { break; } ix[p] += 1; continue; }
                let m = s.hands[p][ix[p]].mask(); if used[p] & m != 0 { ix[p] += 1; continue; }
                used[p + 1] = used[p] | m; if p + 1 < n { p += 1; continue; }
                let um = used[n]; a.deals += 1;
                let mut w: f64 = (0..n).map(|i| s.hands[i][ix[i]].w).product();
                if bunch == Bunch::Exact { w *= folded.as_ref().unwrap().free(um); }
                let free = 52 - s.board.len() - 2 * n; let mut bw = [0.0f64; 53]; bw[52] = w;
                if !river { for c in 0..52u8 { if (um | bm) >> c & 1 == 0 {
                    let mut q = 1.0; if bunch == Bunch::Marginal { q = base[c as usize]; for i in 0..n { q *= marg[c as usize][i][ix[i]]; } }
                    if bunch == Bunch::Exact { let f = folded.as_ref().unwrap(); q = f.free(um | 1 << c) / f.free(um).max(1e-300); }
                    bw[c as usize] = w * q / free as f64; } } }
                if bunch == Bunch::Marginal { for i in 0..n { bw[52] *= marg[52][i][ix[i]]; } }
                if !river && bunch != Bunch::Off { bw[52] = bw[..52].iter().sum(); }
                for i in 0..n { a.z[i][ix[i]] += bw[52]; }
                let code = |c: usize| { let r: Vec<u32> = (0..n).map(|i| ranks[c][i][ix[i]]).collect(); let mut k = 0; for i in 0..n { k += (0..n).filter(|&j| r[j] > r[i]).count() * n.pow(i as u32); } slot[k] };
                for (card, g) in &groups {
                    let runs = !river && t.ends[g.start].runout;
                    let list: Vec<(usize, f64)> = match card { Some(c) => vec![(*c as usize, bw[*c as usize])], None if runs => (0..52).map(|c| (c, bw[c])).collect(), None => vec![(if river { 0 } else { 99 }, bw[52])] };
                    for (c, w) in list { if w == 0.0 { continue; }
                        let k = if c == 99 { 0 } else { code(c) };
                        for i in 0..n {
                            let (at, len) = (ix[i] * nt, g.len()); let py = &pay[k * n + i][g.clone()];
                            let mut r = [0usize; 8]; let mut q = 0; for j in 0..n { if j != i { r[q] = j; q += 1; } }
                            let (u, m) = (&mut a.u[i][at + g.start..at + g.end], &mut a.m[i][at + g.start..at + g.end]);
                            let row = |j: usize| &reach[r[j]][ix[r[j]]][g.clone()];
                            match n { 2 => { let x = row(0); for e in 0..len { let v = w * x[e]; m[e] += v; u[e] += v * py[e]; } }
                                3 => { let (x, y) = (row(0), row(1)); for e in 0..len { let v = w * x[e] * y[e]; m[e] += v; u[e] += v * py[e]; } }
                                4 => { let (x, y, z) = (row(0), row(1), row(2)); for e in 0..len { let v = w * x[e] * y[e] * z[e]; m[e] += v; u[e] += v * py[e]; } }
                                _ => for e in 0..len { let v = w * (0..n - 1).map(|j| row(j)[e]).product::<f64>(); m[e] += v; u[e] += v * py[e]; } }
                        }
                    }
                }
                ix[p] += 1;
            }
            h0 += threads;
        }
        a
    };
    let mut a = std::thread::scope(|sc| { let hs: Vec<_> = (0..threads).map(|k| { let j = &job; sc.spawn(move || j(k)) }).collect(); let mut it = hs.into_iter().map(|h| h.join().unwrap()); let mut a = it.next().unwrap();
        for b in it { for i in 0..n { a.u[i].iter_mut().zip(&b.u[i]).for_each(|(x, y)| *x += y); a.m[i].iter_mut().zip(&b.m[i]).for_each(|(x, y)| *x += y); a.z[i].iter_mut().zip(&b.z[i]).for_each(|(x, y)| *x += y); } a.deals += b.deals; } a });
    // the sums hold the own hand's weight too: that keeps the totals right; per hand they are divided by z
    let mut o = Out { ev: vec![], hand: vec![], best: vec![], best_hand: vec![], scale: (scale.1 - scale.0).max(1e-9), deals: a.deals, node: vec![(0.0, vec![0.0; n]); t.nodes.len()], node_hand: vec![vec![]; t.nodes.len()], conserve };
    for i in 0..n {
        let nh = s.hands[i].len(); let (mut ev, mut be) = (vec![], vec![]);
        // values below every node, by own hand: under the strategy, and best
        let mut v = vec![vec![0.0; nh]; t.nodes.len()]; let mut q = v.clone(); let mut mass = v.clone();
        for x in (0..t.nodes.len()).rev() { match &t.nodes[x].kind {
            Kind::End { t: e } => for h in 0..nh { v[x][h] = a.u[i][h * nt + e]; q[x][h] = v[x][h]; mass[x][h] = a.m[i][h * nt + e]; },
            Kind::Deal { kids, .. } => for &k in kids { for h in 0..nh { let (y, z, m) = (v[k][h], q[k][h], mass[k][h]); v[x][h] += y; q[x][h] += z; mass[x][h] += m; } },
            Kind::Act { p, strat, kids, .. } => for h in 0..nh { if *p == i { v[x][h] = kids.iter().enumerate().map(|(c, &k)| strat[h][c] * v[k][h]).sum(); mass[x][h] = kids.iter().enumerate().map(|(c, &k)| strat[h][c] * mass[k][h]).sum(); q[x][h] = kids.iter().map(|&k| q[k][h]).fold(f64::MIN, f64::max); }
                else { for &k in kids { let (y, z, m) = (v[k][h], q[k][h], mass[k][h]); v[x][h] += y; q[x][h] += z; mass[x][h] += m; } } },
        } }
        // own reach, from the top
        let mut own = vec![vec![1.0; nh]; t.nodes.len()];
        for x in 0..t.nodes.len() { match &t.nodes[x].kind { Kind::Act { p, strat, kids, .. } => for (c, &k) in kids.iter().enumerate() { for h in 0..nh { own[k][h] = own[x][h] * if *p == i { strat[h][c] } else { 1.0 }; } }, Kind::Deal { kids, .. } => for &k in kids { own[k] = own[x].clone(); }, _ => {} }
            let tot: f64 = (0..nh).map(|h| own[x][h] * v[x][h]).sum(); let ms: f64 = (0..nh).map(|h| own[x][h] * mass[x][h]).sum();
            if i == 0 { o.node[x].0 = ms; } o.node[x].1[i] = tot / ms.max(1e-300);
            if let Kind::Act { p, .. } = &t.nodes[x].kind { if *p == i { o.node_hand[x] = (0..nh).map(|h| if mass[x][h] > 1e-3 * a.z[i][h] { v[x][h] / mass[x][h] } else { f64::NAN }).collect(); } } }
        let z: f64 = a.z[i].iter().sum();
        for h in 0..nh { ev.push(v[0][h] / a.z[i][h]); be.push(q[0][h] / a.z[i][h]); }
        o.ev.push(v[0].iter().sum::<f64>() / z); o.best.push(q[0].iter().sum::<f64>() / z); o.hand.push(ev); o.best_hand.push(be);
    }
    let z: f64 = a.z[0].iter().sum(); o.node.iter_mut().for_each(|x| x.0 /= z); a.u.clear(); o
}
