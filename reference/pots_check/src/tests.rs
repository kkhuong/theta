use crate::{cards::*, json::parse, pay::*, post::*};
fn near(a: f64, b: f64, e: f64) { assert!((a - b).abs() <= e, "{a} should be {b}"); }
#[test] fn ranking() {
    let order = ["2c3d4h5s7c", "AcKdQhJs9c", "2c2d3h4s5c", "AcAdKhQsJc", "2c2d3h3s4c", "AcAdKhKs2c", "2c2d2h3s4c", "AcAdAh2s3c", "Ac2d3h4s5c", "2d3h4s5c6c", "AcKdQhJsTc", "2c3c4c5c7c", "AcKcQcJc9c", "2c2d2h3s3c", "AcAdAhKsKc", "2c2d2h2s3c", "AcAdAhAsKc", "Ac2c3c4c5c", "AcKcQcJcTc"];
    for w in order.windows(2) { assert!(rank(&cards(w[0])) < rank(&cards(w[1])), "{w:?}"); }
    // how many of the 2,598,960 five-card hands are of each kind (known counts)
    let mut n = [0; 9]; let mut distinct = std::collections::HashSet::new();
    for a in 0..52u8 { for b in 0..a { for c in 0..b { for d in 0..c { for e in 0..d { let r = rank(&[a, b, c, d, e]); n[(r / 400_000) as usize] += 1; distinct.insert(r); } } } } }
    assert_eq!(n, [1302540, 1098240, 123552, 54912, 10200, 5108, 3744, 624, 40]); assert_eq!(distinct.len(), 7462);
    // seven cards = the best five of them
    let mut g = Rng(1);
    for _ in 0..20000 { let mut h = vec![]; while h.len() < 7 { let c = g.below(52) as u8; if !h.contains(&c) { h.push(c); } }
        let mut b = 0; for i in 0..7 { for j in 0..i { let f: Vec<u8> = (0..7).filter(|&k| k != i && k != j).map(|k| h[k]).collect(); b = b.max(rank(&f)); } } assert_eq!(rank(&h), b); }
}
#[test] fn ranges() {
    assert_eq!(range("AA").len(), 6); assert_eq!(range("AK").len(), 16); assert_eq!(range("A2s+").len(), 48); assert_eq!(range("TT+,K8o-K2o:0.5").len(), 30 + 84); assert_eq!(range("AsKd,99-66").len(), 25);
    assert_eq!(class(card("As"), card("Kd")), 13 * 11 + 12); assert_eq!(class(card("As"), card("Ks")), 13 * 12 + 11);
}
/// Malmuth-Harville the slow way: every order of finish.
fn slow_icm(s: &[f64], prizes: &[f64]) -> Vec<f64> {
    fn go(s: &[f64], left: Vec<usize>, p: f64, k: usize, z: &[f64], o: &mut Vec<f64>) { if k >= z.len() { return; } let t: f64 = left.iter().map(|&i| s[i]).sum();
        for &i in &left { let q = p * s[i] / t; o[i] += q * z[k]; go(s, left.iter().copied().filter(|&j| j != i).collect(), q, k + 1, z, o); } }
    let mut o = vec![0.0; s.len()]; go(s, (0..s.len()).collect(), 1.0, 0, prizes, &mut o); o
}
#[test] fn icm_ways() {
    for (s, z) in [(vec![5000., 3000., 2000.], vec![50., 30., 20.]), (vec![1., 200., 35., 80., 12.], vec![40., 25., 15., 10.]), (vec![1., 1., 1., 1., 1000., 3., 7.], vec![9., 9., 9., 2., 1., 1.]), (vec![10., 20.], vec![5.])] {
        for (a, b) in icm(&s, &z).iter().zip(slow_icm(&s, &z)) { near(*a, b, 1e-10 * z[0]); } }
}
#[test] fn pots_by_hand() {
    let sp = |m: Model| Spot { start: vec![40., 100., 70.], invested: vec![0.; 3], ante: vec![0.; 3], gone: vec![], pot: 30., model: m };
    // all in: main 150, side 60, 30 back to the second player. The short one wins the main pot, the third the side pot.
    let (s, ko, _) = finish(&sp(Model::default()), &[40., 100., 70.], &[false; 3], &[0, 2, 1]);
    assert_eq!(s, vec![150., 30., 60.]); assert_eq!(ko[2], vec![0., 0., 1.]);
    // three ways tied: the main pot in three, the side pot in two
    assert_eq!(finish(&sp(Model::default()), &[40., 100., 70.], &[false; 3], &[0, 0, 0]).0, vec![50., 110., 80.]);
    // a folded player's chips stay in; an uncalled bet goes back
    assert_eq!(finish(&sp(Model::default()), &[10., 50., 0.], &[true, false, true], &[0, 0, 0]).0, vec![30., 140., 70.]);
    // rake 5 % to a cap of 4: of 150 (7.5) the cap, nothing of the side pot
    let m = Model { rake: 0.05, rake_cap: 4., ..Default::default() };
    assert_eq!(finish(&sp(m), &[40., 100., 70.], &[false; 3], &[0, 2, 1]).0, vec![146., 30., 60.]);
    // two out in one hand: the larger stack before the hand is second; a 5 knockout each and the pool of 5 to the last player
    let m = Model { tournament: true, payouts: vec![50., 30., 20.], bounties: vec![5.; 3], cash_share: 1., ..Default::default() };
    let v = value(&Spot { start: vec![100., 40., 70.], invested: vec![0.; 3], ante: vec![0.; 3], gone: vec![], pot: 30., model: m }, &[70., 40., 70.], &[false; 3], &[0, 1, 1]);
    for (a, b) in v.iter().zip([65., 20., 30.]) { near(*a, b, 1e-9); }
}
/// A made-up answer with random strategies for a call: what a solver would print.
fn answer(call: &str, seed: u64) -> (Spot5, crate::json::J) {
    let s = read(&parse(call)); let mut g = Rng(seed); let mut nodes: Vec<String> = vec![];
    loop { let j = parse(&format!("{{\"nodes\":[{}]}}", nodes.join(","))); let miss: Vec<String> = { let r = [&j]; Tree::new(&s, &r).missing };
        if miss.is_empty() { return (s, j); }
        for p in miss { // the menu of these tests: check or bet 10; fold, call, or (first bet only) all-in
            let last: Vec<&str> = p.rsplit('/').next().unwrap().split('-').filter(|x| !x.is_empty() && x.len() != 2 || *x == "").collect();
            let bets: Vec<&&str> = last.iter().filter(|x| x.starts_with('b')).collect();
            let (who, pot) = actor(&s, &p);
            let acts: Vec<&str> = match bets.len() { 0 => vec!["x", "b10"], 1 if bets[0].to_string() == "b10" && s.sp.start[who] > 20.0 && p.len() < 9 => vec!["f", "c", "b30"], _ => vec!["f", "c"] };
            let dead = cards(&p.split('/').nth(1).map(|x| x[..2].to_string()).unwrap_or_default());
            let st: Vec<String> = s.hands[who].iter().filter(|h| !dead.contains(&h.a) && !dead.contains(&h.b)).map(|h| { let w: Vec<f64> = acts.iter().map(|_| 1.0 + g.below(99) as f64).collect(); let t: f64 = w.iter().sum(); format!("\"{}\":[{}]", h.name(), w.iter().map(|x| format!("{}", x / t)).collect::<Vec<_>>().join(",")) }).collect();
            nodes.push(format!("{{\"path\":\"{p}\",\"player\":\"{}\",\"pot\":{pot},\"actions\":[{}],\"strategy\":{{{}}}}}", s.names[who], acts.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(","), st.join(",")));
        } }
}
/// A second small walk of the rules (equal or unequal stacks, bets of 10 and 30): who acts and the pot.
fn actor(s: &Spot5, p: &str) -> (usize, f64) {
    let n = s.names.len(); let (mut st, mut f, mut left) = (vec![0.0; n], vec![false; n], s.sp.start.clone()); let mut pot = s.sp.pot; let mut i = 0; let mut cur = 0.0;
    for a in p.split('-').filter(|x| !x.is_empty()) {
        if a.starts_with('/') { st = vec![0.0; n]; cur = 0.0; i = 0; continue; }
        while f[i] || left[i] <= 0.0 { i = (i + 1) % n; }
        let to = match &a[..1] { "f" => { f[i] = true; st[i] } "x" => st[i], "c" => cur, _ => a[1..].parse().unwrap() };
        let add = (to - st[i] as f64).min(left[i]); st[i] += add; left[i] -= add; pot += add; if st[i] > cur { cur = st[i]; } i = (i + 1) % n;
    }
    while f[i] || left[i] <= 0.0 { i = (i + 1) % n; } (i, pot)
}
/// The second slow way: deal every hand and card, play every line of play one deal at a time, by recursion; the best response by trying the
/// actions at each decision with the value of each summed over all deals that look the same to the player.
fn slow(s: &Spot5, t: &Tree) -> (Vec<f64>, Vec<f64>) {
    let n = s.hands.len(); let mut deals: Vec<(Vec<usize>, Option<u8>, f64)> = vec![];
    fn rec(s: &Spot5, ix: &mut Vec<usize>, used: u64, w: f64, o: &mut Vec<(Vec<usize>, Option<u8>, f64)>) {
        if ix.len() == s.hands.len() { if s.board.len() == 5 { o.push((ix.clone(), None, w)); } else { let free: Vec<u8> = (0..52).filter(|c| used >> c & 1 == 0).collect(); for &c in &free { o.push((ix.clone(), Some(c), w / free.len() as f64)); } } return; }
        for (k, h) in s.hands[ix.len()].iter().enumerate() { if used & h.mask() == 0 { ix.push(k); rec(s, ix, used | h.mask(), w * h.w, o); ix.pop(); } } }
    rec(s, &mut vec![], s.board.iter().map(|c| 1u64 << c).sum(), 1.0, &mut deals);
    let z: f64 = deals.iter().map(|d| d.2).sum();
    let end = |e: usize, d: &(Vec<usize>, Option<u8>, f64)| { let mut b = s.board.clone(); b.extend(d.1); let r: Vec<u32> = (0..n).map(|i| if t.ends[e].folded[i] { 0 } else { let mut x = b.clone(); x.push(s.hands[i][d.0[i]].a); x.push(s.hands[i][d.0[i]].b); rank(&x) }).collect();
        value(&s.sp, &t.ends[e].put, &t.ends[e].folded, &(0..n).map(|i| r.iter().filter(|x| **x > r[i]).count()).collect::<Vec<_>>()) };
    // value of node x for player i over the deals listed (weights carry the others' play); best: i chooses freely
    fn go(t: &Tree, x: usize, i: usize, ds: Vec<(usize, f64)>, deals: &[(Vec<usize>, Option<u8>, f64)], best: bool, end: &dyn Fn(usize, &(Vec<usize>, Option<u8>, f64)) -> Vec<f64>) -> f64 {
        if ds.is_empty() { return 0.0; }
        match &t.nodes[x].kind {
            Kind::End { t: e } => ds.iter().map(|(d, w)| w * end(*e, &deals[*d])[i]).sum(),
            Kind::Deal { cards, kids } => cards.iter().zip(kids).map(|(c, &k)| go(t, k, i, ds.iter().copied().filter(|d| deals[d.0].1 == Some(*c)).collect(), deals, best, end)).sum(),
            Kind::Act { p, strat, kids, .. } if *p == i && best => { let mut hs: Vec<usize> = ds.iter().map(|d| deals[d.0].0[i]).collect(); hs.sort(); hs.dedup();
                hs.iter().map(|&h| { let my: Vec<(usize, f64)> = ds.iter().copied().filter(|d| deals[d.0].0[i] == h).collect(); let _ = strat; kids.iter().map(|&k| go(t, k, i, my.clone(), deals, best, end)).fold(f64::MIN, f64::max) }).sum() }
            Kind::Act { p, strat, kids, .. } => kids.iter().enumerate().map(|(a, &k)| go(t, k, i, ds.iter().map(|d| (d.0, d.1 * strat[deals[d.0].0[*p]][a])).filter(|d| d.1 > 0.0).collect(), deals, best, end)).sum(),
        } }
    let all: Vec<(usize, f64)> = deals.iter().enumerate().map(|(k, d)| (k, d.2 / z)).collect();
    ((0..n).map(|i| go(t, 0, i, all.clone(), &deals, false, &end)).collect(), (0..n).map(|i| go(t, 0, i, all.clone(), &deals, true, &end)).collect())
}
fn both(call: &str, seed: u64) { let (s, j) = answer(call, seed); let r = [&j]; let t = Tree::new(&s, &r); let o = eval(&s, &t, Bunch::Off, 2); let (e, b) = slow(&s, &t);
    for i in 0..e.len() { near(o.ev[i], e[i], 1e-9 * o.scale); near(o.best[i], b[i], 1e-9 * o.scale); assert!(o.best[i] >= o.ev[i] - 1e-9); } }
#[test] fn two_ways_river() {
    both(r#"{"board":"Kc Qd 7h 4s 2c","pot":30,"players":[{"name":"A","stack":30,"range":"KsKh,AsAh,6s5s,Kd9d"},{"name":"B","stack":100,"range":"AhAd,KdQh,7s7c"},{"name":"C","stack":20,"range":"QsQh,AsKd:0.5,Th9h"}]}"#, 1);
    both(r#"{"board":"Kc Qd 7h 4s 2c","pot":30,"rake":{"fraction":0.05,"cap":2},"players":[{"name":"A","stack":30,"range":"KsKh,6s5s,Kd9d"},{"name":"B","stack":100,"range":"AhAd,KdQh"},{"name":"C","stack":20,"range":"QsQh,AsKd:0.5"},{"name":"D","stack":50,"range":"Ks9s,AhQs"}]}"#, 2);
    both(r#"{"board":"Kc Qd 7h 4s 2c","pot":30,"equity":{"model":"icm","payouts":[50,30,20],"bounty":{"type":"progressive","bounties":[4,5,6,7,8]}},"players":[{"name":"A","stack":30,"range":"KsKh,6s5s"},{"name":"B","stack":100,"range":"AhAd,KdQh"},{"name":"C","stack":20,"range":"QsQh,AsKd"},{"name":"D","stack":50,"range":"Ks9s,AhQs"},{"name":"E","stack":30,"range":"JsJh,Kh9h"}]}"#, 3);
}
#[test] fn two_ways_turn() { both(r#"{"board":"Kc Qd 7h 4s","pot":30,"players":[{"name":"A","stack":30,"range":"KsKh,6s5s"},{"name":"B","stack":100,"range":"AhAd,KdQh"},{"name":"C","stack":20,"range":"QsQh,AcTc"}]}"#, 4); }
#[test] fn by_hand() {
    // no decisions to make but one: A bets 10 into 30 with the best hand half the time, B always calls, C always folds
    let c = r#"{"board":"Kc Qd 7h 4s 2c","pot":30,"players":[{"name":"A","stack":10,"range":"KsKh,6s5s"},{"name":"B","stack":10,"range":"AhAd"},{"name":"C","stack":10,"range":"JsJh"}]}"#;
    let a = parse(r#"{"nodes":[{"path":"","player":"A","actions":["b10"],"strategy":{"KsKh":[1],"6s5s":[1]}},{"path":"b10","player":"B","actions":["f","c"],"strategy":{"AhAd":[0,1]}},{"path":"b10-c","player":"C","actions":["f"],"strategy":{"JsJh":[1]}},{"path":"b10-f","player":"C","actions":["f"],"strategy":{"JsJh":[1]}}]}"#);
    let s = read(&parse(c)); let r = [&a]; let t = Tree::new(&s, &r); let o = eval(&s, &t, Bunch::Off, 1);
    near(o.ev[0], 0.5 * 40.0 - 0.5 * 10.0, 1e-12); near(o.ev[1], 0.5 * 40.0 - 0.5 * 10.0, 1e-12); near(o.ev[2], 0.0, 1e-12); near(o.best[1], 15.0, 1e-12);
}
#[test] fn pots_from_before_the_board() {
    // big blind 2. A put in 12, B all-in for 3, C all-in for 6, D 12 and a dead ante of 2, a folded small blind of 1. On the board A 10 and D 20 all-in.
    let sp = Spot { start: vec![10., 0., 0., 20.], invested: vec![12., 3., 6., 12.], ante: vec![0., 0., 0., 2.], gone: vec![1.], pot: 36., model: Model::default() };
    // main 4 x 3 + 1 + 2 = 15, second 3 x 3 = 9, third 2 x 6 + 2 x 10 = 32, 10 back to D
    assert_eq!(finish(&sp, &[10., 0., 0., 20.], &[false; 4], &[2, 0, 1, 3]).0, vec![32., 15., 9., 10.]);
    // B 1 of a chip all-in under a folded blind of 2: 4 x 1 + the ante 2; the rest of the blind goes on
    let sp = Spot { start: vec![0., 9., 9.], invested: vec![1., 6., 6.], ante: vec![0.; 3], gone: vec![2.], pot: 17., model: Model::default() };
    assert_eq!(finish(&sp, &[0.; 3], &[false; 3], &[0, 1, 2]).0, vec![6., 9. + 11., 9.]);
}
