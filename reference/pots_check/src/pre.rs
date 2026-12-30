//! Preflop, all-in or fold: every seat is dealt real cards, the folded ones too, and each deal is played down every line at once.
use crate::{cards::*, gen::model, json::*, pay::*};
use std::collections::HashMap;
pub fn gen(seed: u64) -> String {
    let mut g = Rng(seed.wrapping_mul(104_729) + 5); let g = &mut g; for _ in 0..3 { g.next(); }
    let mc = seed % 2 == 0; let n = if mc { 4 + g.below(3) } else { 3 + g.below(6) };
    let mut st: Vec<f64> = (0..n).map(|_| 3.0 + g.below(if mc { 8 } else { 13 }) as f64).collect(); if g.chance(0.3) { let s = st[0]; st.iter_mut().for_each(|x| *x = s); }
    let k = [0, 3, 0, 7, 5, 8, 6][(seed / 2 % 7) as usize]; let (name, mut m) = model(g, k, n, false);
    if let Some(i) = m.find(",\"others\"") { m.truncate(i); } // nash has no such field: the table is all there is
    if k == 8 { let b: Vec<String> = (0..n).map(|_| (2 + g.below(30)).to_string()).collect(); m = format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":[50,30,20],\"bounty\":{{\"type\":\"progressive\",\"bounties\":[{}]}}}}", b.join(",")); }
    if k == 7 { m = format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":[50,30,20],\"bounty\":{{\"type\":\"knockout\",\"amount\":{}}}}}", 2 + g.below(15)); }
    if k == 6 { m = format!(",\"equity\":{{\"model\":\"satellite\",\"seats\":{},\"seat_value\":100}}", 1 + g.below(n - 2)); }
    let ante = [",\"ante\":0", ",\"ante\":0.125,\"ante_type\":\"regular\"", ",\"ante\":1,\"ante_type\":\"bb_blind_first\""][g.below(3)];
    format!("{{\"tag\":\"{}+{name}\",\"stacks\":[{}],\"big_blind\":1,\"small_blind\":0.5{ante}{m},\"engine\":\"{}\",\"iterations\":{},\"seed\":{seed},\"full\":true,\"detail\":[\"evs\"],\"device\":\"cpu\"}}", if mc { "monte_carlo" } else { "exact" },
        st.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","), if mc { "monte_carlo" } else { "enumerated" }, if mc { 3_000_000 } else { 200 })
}
/// 7 to 9 seats, all of whom may be in, for different stacks. Odd seeds have so little behind that everybody goes in often.
pub fn nine(seed: u64) -> String {
    let mut g = Rng(seed.wrapping_mul(86_028_121) + 17); let g = &mut g; for _ in 0..3 { g.next(); }
    let n = [9, 9, 8, 9, 7][seed as usize % 5]; let low = seed % 2 == 1;
    let (ante, at): (f64, &str) = [(1.0, "bb_ante_first"), (0.125, "regular"), (1.0, "bb_blind_first"), (0.0, "")][(seed / 2 % 4) as usize];
    let mut st: Vec<f64> = vec![]; while st.len() < n { let x = if low { 1.05 + g.below(30) as f64 * 0.1 } else { 2.0 + g.below(40) as f64 * 0.5 }; if !st.contains(&x) { st.push(x); } }
    let mut tag = String::new(); for q in 0..1 + g.below(3) { let i = (seed as usize + q * 4) % n; let c = [0.05, 0.1, 0.25, 0.4, 0.5, 0.7, 0.99, 1.0, 1.5][g.below(9)]; if !st.contains(&c) { st[i] = c; tag += &format!("+s{i}:{c}"); } }
    let (name, m) = match seed % 4 { 0 | 1 => ("chip", String::new()), 2 => ("icm", ",\"equity\":{\"model\":\"icm\",\"payouts\":[40,25,15,10,6,4]}".to_string()),
        _ => ("progressive", format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":[50,30,20],\"bounty\":{{\"type\":\"progressive\",\"bounties\":[{}]}}}}", (0..n).map(|_| (2 + g.below(30)).to_string()).collect::<Vec<_>>().join(","))) };
    let sp = if low && g.chance(0.7) || g.chance(0.2) { format!(",\"splash\":{}", 20000 + 10000 * g.below(4)) } else { String::new() };
    format!("{{\"tag\":\"monte_carlo+{name}+{at}{}{tag}\",\"stacks\":[{}],\"big_blind\":10000,\"small_blind\":5000,\"ante\":{}{}{m}{sp},\"engine\":\"monte_carlo\",\"iterations\":1000000,\"seed\":{seed},\"full\":true,\"detail\":[\"evs\"],\"device\":\"cpu\"}}", if sp.is_empty() { "" } else { "+splash" },
        st.iter().map(|x| ((x * 1e4).round()).to_string()).collect::<Vec<_>>().join(","), (ante * 1e4).round(), if at.is_empty() { String::new() } else { format!(",\"ante_type\":\"{at}\"") })
}
/// Every order of k hands with ties, as the number of players ahead of each: f(places).
fn orders(k: usize, f: &mut dyn FnMut(&[usize])) {
    fn go(b: &mut Vec<usize>, left: u32, ahead: usize, f: &mut dyn FnMut(&[usize])) { if left == 0 { f(b); return; }
        let mut s = left; while s != 0 { for i in 0..b.len() { if s >> i & 1 == 1 { b[i] = ahead; } } go(b, left & !s, ahead + s.count_ones() as usize, f); s = (s - 1) & left; } }
    go(&mut vec![0; k], (1 << k) - 1, 0, f)
}
type Ends = (HashMap<usize, usize>, Vec<Vec<f64>>, usize);
/// The values of one end: for every order of the hands (its code gives the place in the list, up to 6 players), each different result once.
fn outcomes(sp: &Spot, p: &[f64], o: &[bool]) -> Ends {
    let n = p.len(); let live: Vec<usize> = (0..n).filter(|&i| !o[i]).collect(); let k = live.len();
    let (mut at, mut list, mut seen, mut count) = (HashMap::new(), vec![], HashMap::<Vec<u64>, usize>::new(), 0); let mut bt = vec![0; n];
    orders(k, &mut |b| { count += 1; for q in 0..k { bt[live[q]] = b[q]; } let (s, ko, _) = finish(sp, p, o, &bt);
        let mut key: Vec<u64> = s.iter().map(|x| (x * 1e4).round() as u64).collect(); if !sp.model.bounties.is_empty() { for (j, v) in ko.iter().enumerate() { if s[j] < 1e-9 { key.push(j as u64); key.extend(v.iter().map(|x| (x * 5040.0).round() as u64)); } } }
        let x = *seen.entry(key).or_insert_with(|| { list.push(value(sp, p, o, &bt).iter().enumerate().map(|(i, v)| if sp.model.tournament { *v } else { v + sp.start[i] }).collect()); list.len() - 1 });
        if k <= 6 { at.insert((0..k).map(|q| b[q] * k.pow(q as u32)).sum(), x); } });
    (at, list, count)
}
/// Many all-ins for different stacks, with players who start with less than a blind or the ante. The ends are compared exactly, so few deals do.
pub fn short(seed: u64) -> String {
    let mut g = Rng(seed.wrapping_mul(15_485_863) + 11); let g = &mut g; for _ in 0..3 { g.next(); }
    let n = if seed % 6 == 0 { 7 + g.below(3) } else { 3 + g.below(4) }; let exact = n == 3 || g.chance(0.15);
    let (ante, at) = [(0.0, ""), (0.125, "regular"), (1.0, "bb_ante_first"), (1.0, "bb_blind_first"), (0.6, "bb_ante_first"), (0.25, "regular")][g.below(6)];
    let mut st: Vec<f64> = vec![]; while st.len() < n { let x = 1.5 + g.below(26) as f64 * 0.5; if !st.contains(&x) { st.push(x); } }
    let mut seats = String::new(); if seed % 4 != 0 { for q in 0..1 + g.below(2) { let i = (seed as usize + q * 2) % n; let c = [0.1, 0.3, 0.5, 0.6, 0.75, 0.99, 1.0, 1.5, 0.05, if ante > 0.0 { ante } else { 0.4 }]; st[i] = c[g.below(10)]; seats += &format!("+s{i}:{}", st[i]); } }
    let m = match seed % 5 { 0 | 1 => String::new(), 2 => format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":{}}}", ["[50,30,20]", "[60,40]", "[45,27,18]"][g.below(3)]),
        3 => format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":[50,30,20],\"bounty\":{{\"type\":\"knockout\",\"amount\":{}}}}}", 2 + g.below(15)),
        _ => format!(",\"equity\":{{\"model\":\"icm\",\"payouts\":[50,30,20],\"bounty\":{{\"type\":\"progressive\",\"bounties\":[{}]}}}}", (0..n).map(|_| (2 + g.below(30)).to_string()).collect::<Vec<_>>().join(",")) };
    let sp = if g.chance(0.25) { format!(",\"splash\":{}", 10000 + 10000 * g.below(3)) } else { String::new() };
    format!("{{\"tag\":\"{}+{}{}{}{seats}\",\"stacks\":[{}],\"big_blind\":10000,\"small_blind\":5000,\"ante\":{}{}{m}{sp}{},\"engine\":\"{}\",\"iterations\":{},\"seed\":{seed},\"full\":true,\"detail\":[\"evs\"],\"device\":\"cpu\"}}", if exact { "exact" } else { "monte_carlo" }, ["chip", "chip", "icm", "knockout", "progressive"][seed as usize % 5], if at.is_empty() { String::new() } else { format!("+{at}") }, if sp.is_empty() { "" } else { "+splash" },
        st.iter().map(|x| ((x * 1e4).round()).to_string()).collect::<Vec<_>>().join(","), (ante * 1e4).round(), if at.is_empty() { String::new() } else { format!(",\"ante_type\":\"{at}\"") }, if n > 6 && !exact { ",\"max_active\":5" } else { "" }, if exact { "enumerated" } else { "monte_carlo" }, if exact { 100 } else { 1_000_000 })
}
struct Act { p: usize, strat: Vec<Vec<f64>>, theirs: Vec<Vec<f64>>, kids: Vec<usize>, path: String }
enum N { Act(Act), End(usize) }
struct T<'a> { map: HashMap<String, &'a J>, nodes: Vec<N>, ends: Vec<(Vec<f64>, Vec<bool>)>, paths: Vec<String>, faults: Vec<String>, sp: &'a Spot, bb: f64, cap: usize, most: usize }
impl T<'_> {
    fn walk(&mut self, path: Vec<String>, put: Vec<f64>, out: Vec<bool>, acted: Vec<bool>, from: usize) -> usize {
        let n = put.len(); let cur = put.iter().cloned().fold(self.bb, f64::max); let left = |i: usize| self.sp.start[i] - put[i];
        let live = (0..n).filter(|&i| !out[i]).count(); let inn = (0..n).filter(|&i| !out[i] && (acted[i] || left(i) <= 1e-9)).count();
        // nobody owes more than another live player can still show
        let owed = |i: usize| cur.min((0..n).filter(|&j| j != i && !out[j]).map(|j| self.sp.start[j]).fold(0.0, f64::max));
        let next = if live == 1 { None } else { (0..n).map(|k| (from + k) % n).find(|&i| !out[i] && !acted[i] && left(i) > 1e-9 && (put[i] < owed(i) - 1e-9 || (0..n).all(|j| j == i || !acted[j] || out[j]))) };
        let name = format!("[{}]", path.join(", "));
        let end = |t: &mut Self| { t.most = t.most.max(live); t.paths.push(name.clone()); t.ends.push((put.clone(), out.clone())); t.nodes.push(N::End(t.ends.len() - 1)); t.nodes.len() - 1 };
        let Some(p) = next else { return end(self) };
        let Some(x) = self.map.get(&name).copied().filter(|x| x.get("type").str() == "decision") else {
            if put[p] >= owed(p) - 1e-9 { let mut a = acted.clone(); a[p] = true; return self.walk(path, put, out, a, (p + 1) % n); } // nothing to call, nothing to win by a bet
            if self.cap > 0 && inn >= self.cap { let mut o = out.clone(); o[p] = true; return self.walk(path, put, o, acted, (p + 1) % n); } // the exact engine's limit: the rest fold
            if live > 1 && inn + 1 < 2 && (0..n).filter(|&i| !out[i]).count() == 1 { return end(self); }
            self.faults.push(format!("{name}: no decision, seat {p} should act")); return end(self);
        };
        if x.get("player").f(-1.0) as usize != p { self.faults.push(format!("{name}: seat {} acts, by the rules {p}", x.get("player").text())); }
        let me = self.nodes.len(); self.nodes.push(N::End(0)); let mut a = Act { p, strat: vec![], theirs: vec![], kids: vec![], path: name.clone() };
        for y in x.get("actions").arr() {
            let l = y.get("action").str(); let (mut np, mut no, mut na) = (put.clone(), out.clone(), acted.clone()); na[p] = true; let v: f64 = l[1..].split(',').next().unwrap().parse().unwrap_or(0.0);
            match &l[..1] { "F" => { no[p] = true; if put[p] >= cur - 1e-9 { self.faults.push(format!("{name}: a fold with nothing to call")); } } "X" => {}
                "C" => { let c = (cur - put[p]).min(left(p)); let need = (0..n).filter(|&i| i != p && !out[i]).map(|i| self.sp.start[i]).fold(0.0, f64::max) - put[p]; if (c - v).abs() > 0.006 && (c.min(need) - v).abs() > 0.006 { self.faults.push(format!("{name}: {l} should call {c}")); } np[p] += c; }
                _ => { let eff = (0..n).filter(|&i| i != p && !out[i]).map(|i| self.sp.start[i]).fold(0.0, f64::max); let to = self.sp.start[p]; if (v - to).abs() > 0.006 && (v - to.min(eff)).abs() > 0.006 { self.faults.push(format!("{name}: {l} is not all-in ({to})")); } np[p] = to; } }
            a.strat.push(y.get("strategy").nums()); a.theirs.push(y.get("ev").arr().iter().map(|z| z.f(f64::NAN)).collect());
            let mut q = path.clone(); q.push(l.into()); let k = self.walk(q, np, no, na, (p + 1) % n); a.kids.push(k);
        }
        for h in 0..169 { let s: f64 = a.strat.iter().map(|v| v[h]).sum(); if (s - 1.0).abs() > 2e-3 { self.faults.push(format!("{name}: class {h} plays {s} in all")); break; } for v in &mut a.strat { v[h] /= s; } }
        self.nodes[me] = N::Act(a); me
    }
}
/// Moves that are no choice, as they stand in the name of a line: a check with nothing to win, an all-in player's call of nothing.
fn forced(q: &str) -> bool { q.trim_end_matches(']').split(", ").all(|x| ["", "X", "C0"].contains(&x)) }
pub fn check(c: &J, r: &J, deals: usize) {
    if !r.get("error").is_null() { println!("REFUSED {}", r.get("error").str()); return; }
    let st = c.get("stacks").nums(); let n = st.len(); let (bb, sb, an) = (c.get("big_blind").f(1.0), c.get("small_blind").f(0.5), c.get("ante").f(0.0));
    // what is posted, from short stacks too: antes of every seat count for the pots a seat can win, the big blind's ante is dead money for the main pot
    let ty = c.get("ante_type").str(); let each: Vec<f64> = st.iter().map(|s| if ty == "regular" { an.min(*s) } else { 0.0 }).collect();
    let mut put = vec![0.0; n]; let mut dead = vec![0.0; n]; let z = n - 1;
    if ty == "bb_ante_first" { dead[z] = an.min(st[z]); } put[z] = bb.min(st[z] - each[z] - dead[z]); if ty == "bb_blind_first" { dead[z] = an.min(st[z] - put[z]); }
    put[n - 2] = sb.min(st[n - 2] - each[n - 2]);
    let sp = Spot { start: (0..n).map(|i| st[i] - each[i] - dead[i]).collect(), pot: each.iter().chain(&dead).sum::<f64>() + c.get("splash").f(0.0), invested: each, ante: dead, gone: vec![], model: Model::read(c.get("equity"), &J::Null, n, &[]) };
    let map = r.get("nodes").arr().iter().map(|x| (x.get("path").str().to_string(), x)).collect();
    let mut t = T { map, nodes: vec![], ends: vec![], paths: vec![], faults: vec![], sp: &sp, bb, cap: if c.get("engine").str() == "monte_carlo" { c.get("max_active").f(0.0) as usize } else { 3 }, most: 0 };
    // a first seat all-in from the ante stands in the name of the first decision
    let first: Vec<String> = r.get("nodes").arr().first().map_or("", |x| x.get("path").str()).trim_matches(|c| c == '[' || c == ']').split(", ").filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
    let first = if first.iter().all(|x| x == "C0") { first } else { vec![] };
    t.walk(first, put, vec![false; n], vec![false; n], 0); let nt = t.ends.len();
    // values by the order of the hands that are in, over the live players only
    let th = std::thread::available_parallelism().map_or(1, |x| x.get());
    let todo = std::sync::atomic::AtomicUsize::new(0); let work = || { let mut v = vec![]; loop { let e = todo.fetch_add(1, std::sync::atomic::Ordering::Relaxed); if e >= nt { return v; } let e = nt - 1 - e; v.push((e, outcomes(&sp, &t.ends[e].0, &t.ends[e].1))); } };
    let mut pay: Vec<(usize, Ends)> = std::thread::scope(|s| { let h: Vec<_> = (0..th).map(|_| s.spawn(work)).collect(); h.into_iter().flat_map(|x| x.join().unwrap()).collect() }); pay.sort_by_key(|x| x.0); let pay: Vec<Ends> = pay.into_iter().map(|x| x.1).collect();
    let (counted, listed): (usize, usize) = pay.iter().fold((0, 0), |a, x| (a.0 + x.2, a.1 + x.1.len()));
    // every end exactly: the values for every order of the hands in, ties too, against the values Theta lists
    let by: HashMap<&str, &J> = r.get("nodes").arr().iter().filter(|x| x.get("type").str() != "decision").map(|x| (x.get("path").str(), x)).collect(); let (mut ends, mut multi, mut big) = (0, 0, 0);
    // splits are rounded to a hundredth of a chip, and that moves the prizes a little
    let unit = if sp.model.tournament { (sp.model.payouts[0] + sp.model.bounties.iter().sum::<f64>()) * (1e-6 + 0.04 / st.iter().sum::<f64>()) } else { 0.03 }; let mut wrong = vec![];
    for (e, m) in pay.iter().enumerate() { let own = t.paths[e].trim_end_matches(']'); let Some(x) = by.get(t.paths[e].as_str()).or_else(|| by.iter().find(|(k, _)| k.strip_prefix(own).is_some_and(|q| forced(q))).map(|(_, v)| v)) else { t.faults.push(format!("{}: no such end", t.paths[e])); continue };
        let eq: Vec<Vec<f64>> = x.get("equity").arr().iter().map(|v| v.nums()).collect(); if eq.len() != n { t.faults.push(format!("{}: {} rows", t.paths[e], eq.len())); continue; }
        ends += 1; let k = t.ends[e].1.iter().filter(|x| !**x).count(); if k > 3 { multi += 1; } if k > 6 { big += 1; } let unit = unit * (k as f64 / 3.0).max(1.0); let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= unit * 2.0);
        let theirs: Vec<Vec<f64>> = (0..eq[0].len()).map(|k| eq.iter().map(|r| r[k]).collect()).collect(); let mine: Vec<&Vec<f64>> = m.1.iter().collect();
        let show = |v: &[f64]| v.iter().map(|x| format!("{x:.4}")).collect::<Vec<_>>().join(" ");
        if let Some(v) = theirs.iter().find(|v| !mine.iter().any(|w| near(v, w))) { wrong.push(format!("{} gives ({}), by the rules never", t.paths[e], show(v))); }
        if let Some(v) = mine.iter().find(|v| !theirs.iter().any(|w| near(v, w))) { wrong.push(format!("{} never gives ({})", t.paths[e], show(v))); } }
    let nw = wrong.len(); if nw > 0 { t.faults.push(format!("{nw} ends differ")); t.faults.extend(wrong); }
    let flat: Vec<(Vec<usize>, Vec<Vec<f64>>)> = t.ends.iter().zip(&pay).map(|((_, o), m)| { let live: Vec<usize> = (0..n).filter(|&i| !o[i]).collect(); let k = live.len(); (live, if k > 6 { vec![] } else { (0..k.pow(k as u32)).map(|c| m.0.get(&c).map(|&x| m.1[x].clone()).unwrap_or_default()).collect() }) }).collect();
    // each seat's own play on the way to every end
    let mut own = vec![vec![1.0f64; nt * 169]; n];
    fn down(t: &T, x: usize, w: &mut Vec<Vec<f64>>, own: &mut Vec<Vec<f64>>, nt: usize) { match &t.nodes[x] { N::End(e) => for (o, w) in own.iter_mut().zip(w.iter()) { for h in 0..169 { o[h * nt + e] = w[h]; } },
        N::Act(a) => for (s, &k) in a.strat.iter().zip(&a.kids) { let keep = w[a.p].clone(); for h in 0..169 { w[a.p][h] *= s[h]; } down(t, k, w, own, nt); w[a.p] = keep; } } }
    down(&t, 0, &mut vec![vec![1.0; 169]; n], &mut own, nt);
    const B: usize = 16; const RUN: usize = 4;
    let next = std::sync::atomic::AtomicUsize::new(0);
    type U = Vec<Vec<f64>>; // per seat: class * ends
    let often = std::sync::atomic::AtomicU64::new(0); // deals that end with 7 or more in, in millionths
    let job = || { let mut o: Vec<(usize, U, Vec<Vec<f64>>)> = vec![]; loop { let b = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed); if b >= B { return o; }
        let mut g = Rng(c.get("seed").f(1.0) as u64 * 1000 + b as u64 + 77); let mut u = vec![vec![0.0; 169 * nt]; n]; let mut z = vec![vec![0.0; 169]; n]; let mut d: Vec<u8> = (0..52).collect();
        let mut rk = vec![0u32; n]; let mut cl = vec![0usize; n]; let mut many: HashMap<(usize, usize), Vec<f64>> = HashMap::new();
        for _ in 0..deals / B {
            for i in 0..2 * n { let j = i + g.below(52 - i); d.swap(i, j); } for i in 0..n { cl[i] = class(d[2 * i], d[2 * i + 1]); z[i][cl[i]] += 1.0; }
            for _ in 0..RUN { for i in 2 * n..2 * n + 5 { let j = i + g.below(52 - i); d.swap(i, j); }
                for i in 0..n { let q = 2 * n; rk[i] = rank(&[d[2 * i], d[2 * i + 1], d[q], d[q + 1], d[q + 2], d[q + 3], d[q + 4]]); }
                for (e, (live, pay)) in flat.iter().enumerate() {
                    let mut r = [0.0f64; 10]; let mut zero = 0; for i in 0..n { r[i] = own[i][cl[i] * nt + e]; if r[i] == 0.0 { zero += 1; } } if zero > 1 { continue; }
                    let k = live.len(); if k > 6 { often.fetch_add((r[..n].iter().product::<f64>() * 1e6) as u64, std::sync::atomic::Ordering::Relaxed); } let mut code = 0; for q in 0..k { code += (0..k).filter(|&j| rk[live[j]] > rk[live[q]]).count() * k.pow(q as u32); } let v = if k <= 6 { &pay[code] } else { many.entry((e, code)).or_insert_with(|| { let mut bt = vec![0; n]; for q in 0..k { bt[live[q]] = code / k.pow(q as u32) % k; } value(&sp, &t.ends[e].0, &t.ends[e].1, &bt).iter().enumerate().map(|(i, v)| if sp.model.tournament { *v } else { v + sp.start[i] }).collect() }) };
                    for i in 0..n { let mut w = 1.0; for j in 0..n { if j != i { w *= r[j]; } } if w != 0.0 { u[i][cl[i] * nt + e] += w * v[i] / RUN as f64; } }
                } } }
        o.push((b, u, z)); } };
    let mut out: Vec<(usize, U, Vec<Vec<f64>>)> = std::thread::scope(|s| { let h: Vec<_> = (0..th).map(|_| s.spawn(job)).collect(); h.into_iter().flat_map(|x| x.join().unwrap()).collect() }); out.sort_by_key(|x| x.0);
    let per = (deals / B) as f64;
    // value for seat i under choice: 0 the given strategy, 1 the best by `by`
    fn val(t: &T, x: usize, i: usize, h: usize, nt: usize, u: &[f64], by: Option<&[f64]>) -> (f64, f64) { match &t.nodes[x] { N::End(e) => (u[h * nt + e], by.map_or(0.0, |b| b[h * nt + e])),
        N::Act(a) => { let v: Vec<(f64, f64)> = a.kids.iter().map(|&k| val(t, k, i, h, nt, u, by)).collect();
            if a.p != i { v.iter().fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1)) } else if by.is_some() { v.into_iter().fold((0.0, f64::MIN), |s, x| if x.1 > s.1 { x } else { s }) } else { (v.iter().zip(&a.strat).map(|(x, s)| x.0 * s[h]).sum(), 0.0) } } } }
    let sum = |i: usize, f: &dyn Fn(usize) -> bool| { let mut s = vec![0.0; 169 * nt]; let mut k = 0.0; for (b, u, _) in &out { if f(*b) { s.iter_mut().zip(&u[i]).for_each(|(x, y)| *x += y); k += 1.0; } } s.iter_mut().for_each(|x| *x /= k * per); s };
    let (mut line, mut bad) = (String::new(), !t.faults.is_empty()); let (mut de, mut worst, mut gm) = (0f64, 0f64, (0f64, 0f64)); let scale = if sp.model.tournament { sp.model.payouts[0] } else { bb * 10.0 };
    for i in 0..n {
        let ev = |u: &[f64]| (0..169).map(|h| val(&t, 0, i, h, nt, u, None).0).sum::<f64>();
        let bs: Vec<f64> = out.iter().map(|o| ev(&o.1[i]) / per).collect(); let m = bs.iter().sum::<f64>() / B as f64; let se = (bs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (B * (B - 1)) as f64).sqrt();
        let (a, b, all) = (sum(i, &|b| b % 2 == 0), sum(i, &|b| b % 2 == 1), sum(i, &|_| true));
        let bst = |u: &[f64], by: &[f64]| (0..169).map(|h| val(&t, 0, i, h, nt, u, Some(by)).0).sum::<f64>();
        let lo = (bst(&a, &b) + bst(&b, &a)) / 2.0 - m; let hi = bst(&all, &all) - m; let e = r.get("ev").arr()[i].f(f64::NAN);
        line += &format!("\n  seat {i}: ev {e:.4} mine {m:.4} +-{se:.4}   gain {} mine {lo:.4}..{hi:.4}", r.get("exploitability").arr().get(i).map_or("-".into(), |x| format!("{:.4}", x.f(f64::NAN))));
        let d = (e - m).abs(); let noise = if c.get("engine").str() == "monte_carlo" { 2.5 * scale / c.get("iterations").f(1e6).sqrt() } else { 0.0 }; if !(d <= 4.0 * se + 5e-4 * scale + noise) { bad = true; } if d > de { de = d; worst = se; } if hi > gm.1 { gm = (lo, hi); } if lo > 3e-3 * scale { bad = true; }
    }
    // the value of going in against folding, hand by hand, where the decision is reached often
    let mut dh = (0f64, String::new()); for x in &t.nodes { if let N::Act(a) = x { if a.kids.len() != 2 || a.theirs[1].is_empty() { continue; } let i = a.p; let all = sum(i, &|_| true); 
        fn mass(t: &T, x: usize, u: &[f64], h: usize, nt: usize) -> f64 { val(t, x, usize::MAX, h, nt, u, None).0 }
        // chance that the others bring it here: value of a constant 1 is not summed, so take the fold's known worth
        let N::End(_) = &t.nodes[a.kids[0]] else { continue }; // last to act: the fold ends the hand
        for h in 0..169 { let f = |u: &[f64], k: usize| mass(&t, a.kids[k], u, h, nt); let w = f(&all, 0); let e = match &t.nodes[a.kids[0]] { N::End(e) => *e, _ => 0 }; let v = &flat[e]; if v.0.len() > 1 { continue; } let fv = v.1[0][i]; if fv.abs() < 1e-9 { continue; } let q = w / fv; if q < 2e-5 { continue; }
            let ds: Vec<f64> = out.iter().map(|o| (f(&o.1[i], 1) - f(&o.1[i], 0)) / per / q).collect(); let m = ds.iter().sum::<f64>() / B as f64; let se = (ds.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (B * (B - 1)) as f64).sqrt();
            let d = ((a.theirs[1][h] - m).abs() - 5.0 * se).max(0.0); if d > dh.0 { dh = (d, format!("{} class {h}: {:.4} mine {m:.4} +-{se:.4}", a.path, a.theirs[1][h])); } } } }
    println!("{} {} seats={n} inpot={} ends={ends} over3={multi} over6={big} orders={counted} payouts={listed} in7={:.4} deals={deals} dEV={de:.4} (se {worst:.4}) gain={:.4}..{:.4} dHand={:.4}{}", if bad { "BAD" } else { "ok" }, c.get("tag").str(), t.most, often.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6 / (deals * RUN) as f64, gm.0, gm.1, dh.0, if t.faults.is_empty() { String::new() } else { format!(" RULES: {}", t.faults[..t.faults.len().min(5)].join("; ")) });
    println!("  hand: {}{line}", dh.1);
}
