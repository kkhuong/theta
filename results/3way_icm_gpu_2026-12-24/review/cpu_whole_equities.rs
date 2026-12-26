// The review's measurements (../README.md, "Whole equities in f32"): copy to crates/theta-api/tests/ and run with
// cargo test --profile fast-test -p theta-api --features gpu-cubecl --test cpu_whole_equities -- --nocapture --test-threads 1
#![cfg(feature = "gpu-cubecl")]
use serde_json::{json, Value};
use theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl;
use theta_postflop::gpu_multiway_plan as plan;
use theta_postflop::multiway::payoff::code_of;
use theta_postflop::multiway::run;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{EndKey, Node};

struct Case { name: &'static str, args: Value }
struct Made { g: Game, worth: f64, eq: Vec<f64> }

fn make(args: &Value, net: bool, compress: bool) -> Made {
    let mut p = theta_api::postflop::multiway::parse(args).unwrap();
    let mut cache = Default::default();
    let key = EndKey { invested: vec![0; 3], folded: vec![false; 3] };
    let t = p.payoff.table(&key, &mut cache).unwrap();
    let at = |s: [u32; 3], q: usize| t[code_of(&[Some(s[0]), Some(s[1]), Some(s[2])]) * 3 + q] as f64;
    let win = [[3, 1, 1], [1, 3, 1], [1, 1, 3]];
    let worth = (0..3).map(|q| at(win[q], q) - at(win[(q + 1) % 3], q)).fold(0.0, f64::max);
    // The equity with the pot not paid out: the smallest check-down value.
    let eq: Vec<f64> = (0..3).map(|q| at(win[(q + 1) % 3], q)).collect();
    if net { p.payoff.baseline = eq.clone(); }
    let g = Game::new_with(p.cfg, &p.ranges, &p.payoff, Kind::Fast, 4 << 30, Some(compress)).unwrap();
    Made { g, worth, eq }
}

fn copy_state(from: &Game, to: &mut Game) {
    let p = plan::build(from).unwrap();
    let (mut r, mut s) = (vec![0f32; p.state_len as usize], vec![0f32; p.state_len as usize]);
    plan::gather_state(from, &p, &mut r, &mut s);
    let q = plan::build(to).unwrap();
    plan::scatter_state(to, &q, &r, &s);
    to.iterations = from.iterations;
}

const RIV: &str = "Ks8d4c7h2s";
fn ranges() -> [&'static str; 3] { ["AA,KK,88,AK,KQ,KJ,QJ,JT,T9s,A8s,98s", "KQ,KT,87s,76s,A8s,QJ,JT,44,KJ,99,TT", "AK,AQ,K9s,88,77,JT,T9s,A5s,KQ,QQ"] }
fn args(board: &str, pot: f64, st: [f64; 3], others: Value, eq: Value, bets: Value) -> Value {
    let r = ranges();
    json!({"board": board, "pot": pot, "others": others, "equity": eq, "bets": bets, "cap": 2,
      "players": [{"name":"SB","stack":st[0],"range":r[0]},{"name":"BB","stack":st[1],"range":r[1]},{"name":"CO","stack":st[2],"range":r[2]}]})
}
fn cases() -> Vec<Case> {
    let b = json!({"bet": [50], "raise": [100], "allin": true});
    let c = |name, args| Case { name, args };
    let mtt: Vec<f64> = (0..60).map(|i| 10.0 + 2.0 * i as f64).collect();
    vec![
      c("icm", args(RIV, 9.0, [40.,25.,60.], json!([20,45,110]), json!({"model":"icm","payouts":[40,25,15,10,6,4]}), b.clone())),
      c("sat 5 of 6, one 1bb short", args(RIV, 9.0, [100.,90.,110.], json!([1,80,95]), json!({"model":"satellite","seats":5,"seat_value":50}), b.clone())),
      c("sat 5 of 6, short 0.1", args(RIV, 2.0, [400.,390.,410.], json!([0.1,480,495]), json!({"model":"satellite","seats":5,"seat_value":1000}), b.clone())),
      c("sat 5 of 6, short 0.01 deep", args(RIV, 2.0, [2000.,1990.,2010.], json!([0.01,2000,2000]), json!({"model":"satellite","seats":5,"seat_value":10000}), b.clone())),
      c("sat all paid but one tiny in hand", args(RIV, 3.0, [0.5,300.,400.], json!([200,300,350]), json!({"model":"satellite","seats":5,"seat_value":500}), b.clone())),
      c("mtt big prizes", args(RIV, 9.0, [40.,25.,60.], json!([]), json!({"model":"mtt_icm","payouts":[2e6,1.4e6,1e6,7e5,5e5,3.5e5,2.5e5,1.8e5,1.5e5,1.2e5,1e5,1e5,1e5,8e4,8e4,8e4,6e4,6e4,6e4],"other_stacks":mtt}), b.clone())),
      c("mtt min-cash deep field", args(RIV, 2.0, [400.,250.,600.], json!([]), json!({"model":"mtt_icm","payouts":[2000,1400,1000,700,500,350,250,180,150,120,100,100,100,80,80,80,60,60,60],"other_stacks":(0..60).map(|i| 100.0+20.0*i as f64).collect::<Vec<_>>()}), b)),
    ]
}

/// GPU loop's own checks: does it finish, or claim it is wrong?
#[test]
fn a_loop() {
    let (client, _) = theta_postflop::gpu_cubecl::device().unwrap();
    for c in cases() {
        for compress in [false, true] {
            let mut m = make(&c.args, false, compress);
            let mut s = GpuMultiwayCubecl::with_options(client.clone(), &m.g, false).unwrap();
            let guard = theta_postflop::convergence::GuardConfig::for_last_iterate(false);
            let pl = run::Plan { iterations: 400, every: 25, target_pct: 0.3, stop_at_target: false, pot: 9.0, mccfr_samples: 0, unlock_at: vec![], guard };
            let mut last = 0.0;
            let r = plan::run(&mut s, &mut m.g, &pl, true, &mut |k| last = k.max_gain);
            let mut n = make(&c.args, true, false);
            copy_state(&m.g, &mut n.g);
            let net = n.g.exploitability().1.into_iter().fold(0.0, f64::max);
            // the CPU's own solve
            let mut cpu = make(&c.args, false, compress);
            for _ in 0..400 { cpu.g.iterate() }
            let cg = cpu.g.exploitability().1.into_iter().fold(0.0, f64::max);
            copy_state(&cpu.g, &mut n.g);
            let cnet = n.g.exploitability().1.into_iter().fold(0.0, f64::max);
            println!("LOOP {} 16bit={compress}: eq {:.4} worth {:.3e}; gpu says {:.2e}; {}; as % of worth: gpu-solve true {:.4}% cpu-solve measured {:.4}% true {:.4}%", c.name, m.eq[0], m.worth, last,
              match &r { Ok(o) => format!("ok gain {:.2e}", o.gain.iter().cloned().fold(0.0, f64::max)), Err(e) => format!("ERR {e}") },
              100.0*net/m.worth, 100.0*cg/m.worth, 100.0*cnet/m.worth);
        }
    }
}

/// CPU issue: whole equities against net ones.
#[test]
fn b_cpu_whole_vs_net() {
    for c in cases() {
        for compress in [false, true] {
            let (mut w, mut n, mut n2) = (make(&c.args, false, compress), make(&c.args, true, compress), make(&c.args, true, false));
            // the band: net with its weights moved by 1e-6
            let mut b = make(&c.args, true, compress);
            let mut x = 1u64;
            for v in b.g.ctx.init.iter_mut().flat_map(|r| r.iter_mut()) { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); *v *= 1.0 + 1e-6 * ((x >> 40) as f32 / 16777216.0 - 0.5); }
            for it in 1..=1000u32 {
                w.g.iterate(); n.g.iterate(); b.g.iterate();
                if [100, 300, 1000].contains(&it) {
                    let mg = |g: &Game| g.exploitability().1.into_iter().fold(0.0, f64::max);
                    let wm = mg(&w.g);
                    copy_state(&w.g, &mut n2.g);
                    let wt = mg(&n2.g);
                    let evw = n2.g.ev();
                    let (nt, evn) = (mg(&n.g), n.g.ev());
                    let evd = (0..3).map(|p| (evw[p] - evn[p]).abs()).fold(0.0, f64::max);
                    println!("CPU {} 16bit={compress} it {it}: gain % of worth: whole measured {:.4} true {:.4}, net {:.4}; EV gap {:.4}%; freq gap whole-net {:?}, band {:?}", c.name,
                      100.0*wm/w.worth, 100.0*wt/w.worth, 100.0*nt/w.worth, 100.0*evd/w.worth, freq_gap(&w.g, &n.g), freq_gap(&b.g, &n.g));
                }
            }
        }
    }
}

/// (largest range-level gap in points, largest per-hand gap in points) at decisions reached in > 2% of deals.
fn freq_gap(a: &Game, b: &Game) -> (f64, f64) {
    fn go(a: &Node, b: &Node, reach: &mut Vec<Vec<f64>>, g: &Game, out: &mut (f64, f64)) {
        let (Node::Action(x), Node::Action(y)) = (a, b) else { return };
        let p = x.player; let nh = g.ctx.hands[p].len();
        let (sx, sy) = (x.average_strategy(nh), y.average_strategy(nh));
        let tot: f64 = reach[p].iter().sum();
        let share: f64 = (0..3).map(|q| reach[q].iter().sum::<f64>() / g.ctx.init[q].iter().map(|&v| v as f64).sum::<f64>()).product();
        if share < 0.02 { return }
        for i in 0..x.actions.len() {
            let f = |s: &[f32]| (0..nh).map(|h| reach[p][h] * s[i*nh+h] as f64).sum::<f64>() / tot;
            out.0 = out.0.max(100.0 * (f(&sx) - f(&sy)).abs());
            for h in 0..nh { if reach[p][h] > 0.05 * g.ctx.init[p][h] as f64 && g.ctx.init[p][h] > 0.0 { out.1 = out.1.max(100.0 * (sx[i*nh+h] - sy[i*nh+h]).abs() as f64); } }
        }
        for (i, (c, d)) in x.children.iter().zip(y.children.iter()).enumerate() {
            let save = reach[p].clone();
            for h in 0..nh { reach[p][h] *= sy[i*nh+h] as f64 }
            go(c, d, reach, g, out);
            reach[p] = save;
        }
    }
    let mut reach: Vec<Vec<f64>> = b.ctx.init.iter().map(|v| v.iter().map(|&x| x as f64).collect()).collect();
    let mut out = (0.0, 0.0);
    go(&a.root, &b.root, &mut reach, b, &mut out);
    ((out.0 * 100.0).round() / 100.0, (out.1 * 100.0).round() / 100.0)
}

/// Suit twins (hearts and clubs, on a board without them) on the CPU: whole equities against net ones.
#[test]
fn c_twins() {
    use theta_postflop::cards::{combo_cards, card_str};
    let spots = [("icm turn", "Ks8s4d7d", 10.0, [50., 35., 60.], json!([20,45,110]), json!({"model":"icm","payouts":[40,25,15,10,6,4]})),
      ("mtt turn", "Ks8s4d7d", 10.0, [50., 35., 60.], json!([]), json!({"model":"mtt_icm","payouts":[2000,1400,1000,700,500,350,250,180,150,120,100,100,100,80,80,80,60,60,60],"other_stacks":(0..40).map(|i| 20.0+4.0*i as f64).collect::<Vec<_>>()})),
      ("icm river", "Ks8s4d7d2s", 10.0, [50., 35., 60.], json!([20,45,110]), json!({"model":"icm","payouts":[40,25,15,10,6,4]})),
      ("satellite river", "Ks8s4d7d2s", 10.0, [50., 35., 60.], json!([5,95,110]), json!({"model":"satellite","seats":5,"seat_value":100}))];
    for (name, board, pot, st, others, eq) in spots {
        let mut a = args(board, pot, st, others, eq, json!({"bet": [50], "raise": [], "allin": true}));
        a["cap"] = json!(1);
        for q in 0..3 { a["players"][q]["range"] = json!(["AA,AK,AQ,KQ,QJ,JT,99", "KQ,QJ,JT,T9,77,AJ", "AK,AQ,KJ,QT,88,66"][q]); }
        for compress in [false, true] {
            for net in [false, true] {
                let mut m = make(&a, net, compress);
                for it in 1..=if board.len() == 8 { 300u32 } else { 1000 } {
                    m.g.iterate();
                    if ![40, 300, 1000].contains(&it) { continue }
                    let sw = |c: u8| match card_str(c).chars().nth(1).unwrap() { 'h' => 'c', 'c' => 'h', x => x };
                    let twin = |c: u16| -> u16 {
                        let (x, y) = combo_cards(c as usize);
                        let f = |c: u8| theta_postflop::cards::parse_card(&format!("{}{}", card_str(c).chars().next().unwrap(), sw(c))).unwrap();
                        theta_postflop::cards::combo_index(f(x), f(y)) as u16
                    };
                    let gain = m.g.exploitability().1.into_iter().fold(0.0, f64::max) / m.worth * 100.0;
                    // every decision before a card, own reach over 5 %
                    let (mut worst, mut live, mut sum, mut cnt, mut over10) = (0f64, 0f64, 0.0, 0usize, 0usize);
                    let mut stack = vec![(&m.g.root, m.g.ctx.init.iter().map(|v| v.iter().map(|&x| (x > 0.0) as u8 as f64).collect::<Vec<_>>()).collect::<Vec<_>>())];
                    while let Some((n, reach)) = stack.pop() {
                        let Node::Action(x) = n else { continue };
                        let hs = &m.g.ctx.hands[x.player]; let nh = hs.len(); let s = x.average_strategy(nh);
                        for h in 0..nh {
                            let t = twin(hs[h]); if t == hs[h] { continue }
                            let k = hs.iter().position(|&c| c == t).unwrap();
                            let d = (0..x.actions.len()).map(|i| (s[i*nh+h] - s[i*nh+k]).abs() as f64).fold(0.0, f64::max);
                            worst = worst.max(d);
                            if reach[x.player][h].min(reach[x.player][k]) > 0.05 && reach.iter().all(|r| r.iter().sum::<f64>() / r.len() as f64 > 0.05) { live = live.max(d); sum += d; cnt += 1; over10 += (d > 0.1) as usize; }
                        }
                        for (i, c) in x.children.iter().enumerate() { let mut r = reach.clone(); for h in 0..nh { r[x.player][h] *= s[i*nh+h] as f64 } stack.push((c, r)); }
                    }
                    // hand EVs of twins at the root
                    let mut evgap = 0f64;
                    for p in 0..3 { let e = m.g.hand_evs(p); let hs = &m.g.ctx.hands[p]; for h in 0..hs.len() { let k = hs.iter().position(|&c| c == twin(hs[h])).unwrap(); if e[h].is_finite() && e[k].is_finite() { evgap = evgap.max((e[h] - e[k]).abs()); } } }
                    println!("TWINS {name} net={net} 16bit={compress} it {it}: gain {gain:.4}% of worth; worst twin gap {worst:.2e}; reached {live:.2e} mean {:.2e}, {over10} of {cnt} over 10 points; hand EV gap {:.2e}% of worth", sum / cnt as f64, 100.0 * evgap / m.worth);
                }
            }
        }
    }
}

/// The reduced tree's strategy written out on the full tree (hand and card suits followed through the swaps).
fn expand(red: &Game, full: &mut Game) {
    use theta_postflop::cards::{combo_cards, combo_index};
    use theta_postflop::multiway::tree::swap_card;
    fn go(r: &Node, f: &mut Node, sig: [u8; 4], g: &Game, hands: &[Vec<u16>]) {
        let sc = |c: u8| c / 4 * 4 + sig[(c % 4) as usize];
        match (r, f) {
            (Node::Action(a), Node::Action(b)) => {
                let (rh, fh) = (&g.ctx.hands[a.player], &hands[a.player]);
                let at: std::collections::HashMap<u16, usize> = rh.iter().enumerate().map(|(i, &c)| (c, i)).collect();
                let map: Vec<usize> = fh.iter().map(|&c| { let (x, y) = combo_cards(c as usize); at[&(combo_index(sc(x), sc(y)) as u16)] }).collect();
                let (_, s) = a.state();
                let nh = rh.len();
                b.update(|_, t| for i in 0..a.actions.len() { for (h, &m) in map.iter().enumerate() { t[i * nh + h] = s[i * nh + m]; } });
                for (x, y) in a.children.iter().zip(b.children.iter_mut()) { go(x, y, sig, g, hands) }
            }
            (Node::Chance(a), Node::Chance(b)) => {
                let cards: Vec<u8> = b.cards.iter().copied().collect();
                for (y, &c) in b.children.iter_mut().zip(&cards) {
                    let k = sc(c);
                    if let Some(i) = a.cards.iter().position(|&x| x == k) { go(&a.children[i], y, sig, g, hands) }
                    else {
                        let &(_, i, sw) = a.iso.iter().find(|x| x.0 == k).unwrap();
                        let s2 = std::array::from_fn(|q| swap_card(sig[q], sw as usize));
                        go(&a.children[i as usize], y, s2, g, hands)
                    }
                }
            }
            _ => {}
        }
    }
    let hands = full.ctx.hands.clone();
    go(&red.root, &mut full.root, [0, 1, 2, 3], red, &hands);
    full.iterations = red.iterations;
}

#[test]
fn d_iso_true_gain() {
    let icm = || json!({"model":"icm","payouts":[40,25,15,10,6,4]});
    let two = json!({"turn": {"bet": [50], "raise": [], "allin": true}, "river": {"bet": [50], "raise": [], "allin": true}});
    let flop = json!({"flop": {"bet": [50], "raise": [], "allin": true}, "turn": {"bet": [], "raise": [], "allin": true}, "river": {"bet": [], "raise": [], "allin": false}});
    let gpu = theta_postflop::gpu_cubecl::device().unwrap().0;
    let spots = [("turn icm", "Ks8s4d7d", icm(), json!([20,45,110]), &two, 1000u32),
        ("turn satellite", "Ks8s4d7d", json!({"model":"satellite","seats":4,"seat_value":100}), json!([20,45,110]), &two, 300),
        ("turn chip ev", "Ks8s4d7d", json!({"model":"chip_ev"}), json!([]), &two, 300),
        ("flop icm", "Ks8s4d", icm(), json!([20,45,110]), &flop, 300)];
    for (name, board, eq, others, bets, iters) in spots {
        let mk = |net: bool, iso: bool| {
            let mut a = args(board, 10.0, [50., 35., 60.], others.clone(), eq.clone(), bets.clone());
            a["cap"] = json!(1); a["isomorphism"] = json!(iso);
            for q in 0..3 { a["players"][q]["range"] = json!(["AA,AK,AQ,KQ,QJ,JT,99", "KQ,QJ,JT,T9,77,AJ", "AK,AQ,KJ,QT,88,66"][q]); }
            make(&a, net && name != "turn chip ev", false)
        };
        let worst = |g: &Game| g.exploitability().1.into_iter().fold(0.0, f64::max);
        let mut reference: Vec<Option<Vec<f64>>> = vec![None; 3];
        for (what, net, iso, on_gpu) in [("cpu net, reduced", true, true, false), ("cpu whole, reduced", false, true, false), ("cpu whole, full tree", false, false, false), ("gpu whole, reduced", false, true, true)] {
            if on_gpu && name.starts_with("flop") { continue }
            let mut m = mk(net, iso);
            let mut s = on_gpu.then(|| GpuMultiwayCubecl::with_options(gpu.clone(), &m.g, false).unwrap());
            for it in 1..=iters {
                match &mut s { Some(s) => s.iterate(1).unwrap(), None => m.g.iterate() }
                let Some(k) = [40, 300, 1000].iter().position(|&x| x == it) else { continue };
                if let Some(s) = &mut s { s.write_back(&mut m.g).unwrap() }
                let mut full = mk(true, false);
                if iso { expand(&m.g, &mut full.g) } else { copy_state(&m.g, &mut full.g) }
                let ev = full.g.ev();
                let base = reference[k].get_or_insert(ev.clone()).clone();
                let gap = (0..3).map(|p| (ev[p] - base[p]).abs()).fold(0.0, f64::max);
                println!("ISO {name}: {what} it {it}: reports a gain of {:.4}% of the pot's worth, the true one on the full tree {:.4}%; EV {:.4}% from the first; worth {:.3}", 100.0 * worst(&m.g) / m.worth, 100.0 * worst(&full.g) / m.worth, 100.0 * gap / m.worth, m.worth);
            }
        }
    }
}
