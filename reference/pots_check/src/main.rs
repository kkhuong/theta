mod cards; mod gen; mod json; mod pay; mod pre; mod post;
#[cfg(test)] mod tests;
use json::*;
fn load(p: &str) -> J { parse(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))) }
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        // one line of side_spots.jsonl: the call, what the chips of the pot are, and the ends where most chips went in, worked by the rules
        Some("ends") => { let c = load(&a[1]); let r: Vec<J> = a[2..].iter().map(|p| load(p)).collect(); let r: Vec<&J> = r.iter().collect(); let s = post::read(&c); let t = post::Tree::new(&s, &r); ends(&c, &s, &t); }
        // the decisions the answers so far do not give, as a JSON list of lines
        Some("missing") => { let c = load(&a[1]); let r: Vec<J> = a[2..].iter().map(|p| load(p)).collect(); let r: Vec<&J> = r.iter().collect(); let s = post::read(&c); let t = post::Tree::new(&s, &r); println!("[{}]", t.missing.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(",")); }
        Some("check") => { let v = a.iter().any(|x| x == "-v"); let f: Vec<&String> = a[1..].iter().filter(|x| *x != "-v").collect(); let c = load(f[0]); let r: Vec<J> = f[1..].iter().map(|p| load(p)).collect(); check(&c, &r, v); }
        Some("gen") if a[1] == "side" => println!("{}", gen::side(a[2].parse().unwrap())),
        Some("gen") if a[1] == "nine" => println!("{}", pre::nine(a[2].parse().unwrap())),
        Some("gen") if a[1] == "short" => println!("{}", pre::short(a[2].parse().unwrap())),
        Some("gen") if a[1] == "pre" => println!("{}", pre::gen(a[2].parse().unwrap())),
        Some("checkpre") => pre::check(&load(&a[1]), &load(&a[2]), a.get(3).map_or(6_000_000, |x| x.parse().unwrap())),
        Some("gen") => println!("{}", gen::post(a[2].parse().unwrap(), if a[1] == "turn" { 4 } else { 5 })),
        // the arguments of the call that opens the file and asks for the decisions still missing
        _ => eprintln!("pots_check gen river|turn|side|pre|short|nine SEED | checkpre CALL ANSWER [DEALS] | missing CALL ANSWER.. | check CALL ANSWER.. [-v]"),
    }
}
fn check(c: &J, r: &[J], verbose: bool) {
    if r[0].is_null() { let s = post::read(c); let b = s.board.iter().map(|c| 1u64 << c).sum(); println!("{}", if post::deals(&s.hands, b) { "BAD no answer" } else { "ok refused: these ranges cannot be dealt together" }); return; }
    if !r[0].get("error").is_null() { println!("REFUSED {}", r[0].get("error").str()); return; }
    let s = post::read(c); let rr: Vec<&J> = r.iter().collect(); let t = post::Tree::new(&s, &rr);
    if !t.missing.is_empty() { println!("BAD {} decisions missing, first {:?}", t.missing.len(), t.missing[0]); return; }
    let th = std::thread::available_parallelism().map_or(1, |x| x.get()); let on = post::Folded::read(&s).is_some();
    let o = post::eval(&s, &t, if on { post::Bunch::Marginal } else { post::Bunch::Off }, th);
    let ex = on.then(|| post::eval(&s, &t, post::Bunch::Exact, th));
    let locked: Vec<&str> = c.get("locks").arr().iter().map(|l| l.get("player").str()).collect();
    // what is locked is played; a file opened again says what the solve said
    let mut extra = vec![];
    for l in c.get("locks").arr() { for (h, _) in l.get("strategy").get("x").str().split(',').map(|h| (h, 0)) { let v = r[0].get("nodes").arr()[0].get("strategy").get(h).nums(); if v.first() != Some(&1.0) { extra.push(format!("locked {h} plays {v:?}")); } } }
    for q in &r[1..] { for (a, b) in r[0].get("players").arr().iter().zip(q.get("players").arr()) { for k in ["ev", "best_response_gain"] { if (a.get(k).f(0.0) - b.get(k).f(1e9)).abs() > 1e-6 { extra.push(format!("opened again: {} {k} {} was {}", a.get("name").str(), b.get(k).text(), a.get(k).text())); } } } }
    let n = s.hands.len(); let (mut de, mut dh, mut dg, mut dx, mut gmax) = (0f64, (0f64, String::new()), 0f64, 0f64, 0f64);
    for i in 0..n {
        let p = &r[0].get("players").arr()[i]; let (e, g) = (p.get("ev").f(f64::NAN), p.get("best_response_gain").f(f64::NAN)); let mine = o.best[i] - o.ev[i];
        de = de.max((e - o.ev[i]).abs()); if !locked.contains(&s.names[i].as_str()) { dg = dg.max((g - mine).abs()); } gmax = gmax.max(mine);
        if e.is_nan() || g.is_nan() { de = f64::INFINITY; }
        for (h, x) in p.get("hand_evs").obj() { let k = cards::key(h); if let Some(j) = s.hands[i].iter().position(|q| (q.a.max(q.b), q.a.min(q.b)) == k) { if o.hand[i][j].is_nan() { continue; } let d = (x.f(f64::NAN) - o.hand[i][j]).abs(); if !(d <= dh.0) { dh = (d, format!("{}:{h} {} mine {:.4}", s.names[i], x.f(f64::NAN), o.hand[i][j])); } } }
        if verbose { println!("{}: ev {e:.5} mine {:.5}   gain {g:.5} mine {mine:.5}{}", s.names[i], o.ev[i], ex.as_ref().map_or(String::new(), |x| format!("   folded cards exact: ev {:.5} gain {:.5}", x.ev[i], x.best[i] - x.ev[i]))); }
        if let Some(x) = &ex { dx = dx.max((x.ev[i] - o.ev[i]).abs()); }
    }
    // node values where the node is reached
    let mut dn = (0f64, String::new()); let mut nh = (0f64, String::new());
    let by: std::collections::HashMap<&str, usize> = t.nodes.iter().enumerate().map(|(i, x)| (x.path.as_str(), i)).collect();
    for x in r.iter().flat_map(|r| r.get("nodes").arr().iter().chain(r.get("lines").arr())) { if let Some(&k) = by.get(x.get("path").str()) {
        if o.node[k].0 < 0.01 { continue; }
        for (i, v) in x.get("ev").nums().iter().enumerate() { let d = (v - o.node[k].1[i]).abs(); if !(d <= dn.0) { dn = (d, format!("{:?} {} {v} mine {:.4}", x.get("path").str(), s.names[i], o.node[k].1[i])); } }
        if let post::Kind::Act { p, .. } = &t.nodes[k].kind { for (h, v) in x.get("hand_ev").obj() { let q = cards::key(h); if let Some(j) = s.hands[*p].iter().position(|q2| (q2.a.max(q2.b), q2.a.min(q2.b)) == q) { let m = o.node_hand[k][j]; if m.is_nan() || v.is_null() { continue; } let d = (v.f(f64::NAN) - m).abs(); if !(d <= nh.0) { nh = (d, format!("{:?} {h} {} mine {m:.4}", x.get("path").str(), v.text())); } } } }
    } }
    let tol = 3e-4 * o.scale + 1e-4; let bad = !(de <= tol && dg <= 2.0 * tol && dh.0 <= 5.0 * tol) || !t.faults.is_empty() || !extra.is_empty() || o.conserve > 1e-6;
    println!("{} {} players={n} deals={} decisions={} closed={} scale={:.3} dEV={de:.5} dHand={:.5} dGain={dg:.5} gain={gmax:.5} dNode={:.5} dNodeHand={:.5}{}{}", if bad { "BAD" } else { "ok" }, c.get("tag").str(), o.deals, t.used, t.closed, o.scale, dh.0, dn.0, nh.0,
        if on { format!(" foldedExact={dx:.5}") } else { String::new() }, if t.faults.is_empty() && extra.is_empty() { String::new() } else { extra.truncate(4); format!(" RULES: {}", t.faults.iter().chain(&extra).cloned().collect::<Vec<_>>().join("; ")) });
    if verbose || bad { println!("  hand: {} | node: {} | node hand: {}", dh.1, dn.1, nh.1); }
}
fn ends(c: &J, s: &post::Spot5, t: &post::Tree) {
    let n = s.hands.len(); let list = |v: &[f64]| format!("[{}]", v.iter().map(|x| format!("{:.6}", x).trim_end_matches('0').trim_end_matches('.').to_string()).collect::<Vec<_>>().join(","));
    let all: Vec<(&str, &post::End)> = t.nodes.iter().filter_map(|x| if let post::Kind::End { t: e } = &x.kind { Some((x.path.as_str(), &t.ends[*e])) } else { None }).filter(|(_, e)| e.folded.iter().filter(|f| !**f).count() == n).collect();
    let most = all.iter().map(|(_, e)| e.put.iter().sum::<f64>()).fold(0.0, f64::max); let (path, e) = all.iter().find(|(_, e)| e.put.iter().sum::<f64>() == most).unwrap();
    // strongest to weakest: the players by what they put in, least first; the other way round; the two smallest tied for best; everyone tied
    let mut o: Vec<usize> = (0..n).collect(); let had = |i: usize| s.sp.invested[i] + e.put[i]; o.sort_by(|&a, &b| had(a).total_cmp(&had(b)));
    let at = |f: &dyn Fn(usize) -> usize| { let mut b = vec![0; n]; for (k, &i) in o.iter().enumerate() { b[i] = f(k); } b };
    let mut out = vec![]; for (what, b) in [("smallest stack best", at(&|k| k)), ("largest stack best", at(&|k| n - 1 - k)), ("two smallest tie for best", at(&|k| if k < 2 { 0 } else { k })), ("all tie", at(&|_| 0))] {
        out.push(format!("{{\"line\":\"{path}\",\"hands\":\"{what}\",\"players_ahead\":{},\"final_stacks\":{},\"value\":{}}}", list(&b.iter().map(|x| *x as f64).collect::<Vec<_>>()), list(&pay::finish(&s.sp, &e.put, &e.folded, &b).0), list(&pay::value(&s.sp, &e.put, &e.folded, &b)))); }
    println!("{{\"tag\":{},\"chips\":{},\"ends\":[{}],\"call\":{}}}", c.get("tag").text(), c.get("rule").text(), out.join(","), { let mut o = c.clone(); if let J::Obj(v) = &mut o { v.retain(|(k, _)| k != "tag" && k != "rule"); } o.text() });
}
