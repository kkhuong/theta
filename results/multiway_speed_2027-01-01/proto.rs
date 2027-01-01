//! A stand-alone trial, not part of Theta's solver: the three-player showdown with sums by pair of cards, so that a hand is read in
//! constant time, against Theta's lane kernels (`lanes.rs`, used as it is). See README.md.
#![allow(dead_code, unused)]
use std::{hint::black_box, time::Instant};
mod cards {
    pub fn combo_index(a: u8, b: u8) -> usize { let (lo, hi) = (a.min(b) as usize, a.max(b) as usize); hi * (hi - 1) / 2 + lo }
    pub fn combo_cards(i: usize) -> (u8, u8) { for a in 0..52u8 { for b in a + 1..52 { if combo_index(a, b) == i { return (a, b); } } } unreachable!() }
}
#[path = "simd.rs"] mod simd;
mod showdown { include!("stub.rs"); }
mod multiway { pub mod showdown { pub use crate::showdown::*; } pub mod lanes { include!("lanes_body.rs"); } }
use multiway::lanes;

mod trial { include!("trial.rs"); }
use trial::{Num, Work};
struct Hands { combo: Vec<u16>, order: Vec<u32> }
fn strength(c: &[u8; 7]) -> u32 { // 7 cards (rank * 4 + suit), larger is better
    let (mut n, mut su, mut by) = ([0u8; 13], [0u8; 4], [0u16; 4]); for &x in c { n[x as usize / 4] += 1; su[x as usize % 4] += 1; by[x as usize % 4] |= 1 << (x / 4); } let all = n.iter().enumerate().fold(0u16, |m, (i, &k)| if k > 0 { m | 1 << i } else { m });
    let straight = |m: u16| { let w = (m << 1) | (m >> 12); (0..10).rev().find(|&i| (w >> i) & 31 == 31).map(|i| i as u32 + 1) }; let top = |m: u16, k: usize| { let (mut r, mut left) = (0u32, k); for i in (0..13).rev() { if left > 0 && m >> i & 1 == 1 { r = r * 13 + i; left -= 1; } } r };
    let fl = (0..4).find(|&s| su[s] >= 5); if let Some(s) = fl { if let Some(x) = straight(by[s]) { return 8_000_000 + x; } } let of = |k: u8| (0..13).rev().filter(move |&i| n[i] == k).collect::<Vec<_>>(); let (q, t, p) = (of(4), of(3), of(2)); let wo = |m: u16, r: usize| m & !(1 << r);
    if let Some(&r) = q.first() { return 7_000_000 + r as u32 * 13 + top(wo(all, r), 1); } if let Some(&r) = t.first() { let s = t.get(1).copied().into_iter().chain(p.first().copied()).max(); if let Some(s) = s { return 6_000_000 + r as u32 * 13 + s as u32; } } if let Some(s) = fl { return 5_000_000 + top(by[s], 5); } if let Some(x) = straight(all) { return 4_000_000 + x; }
    if let Some(&r) = t.first() { return 3_000_000 + r as u32 * 169 + top(wo(all, r), 2); } if p.len() > 1 { return 2_000_000 + p[0] as u32 * 169 + p[1] as u32 * 13 + top(wo(wo(all, p[0]), p[1]), 1); } if let Some(&r) = p.first() { return 1_000_000 + r as u32 * 2197 + top(wo(all, r), 3); } top(all, 5) }
fn main() {
    let board: Vec<u8> = { let s = "Qh9c5d2s7h".as_bytes(); s.chunks(2).map(|c| ("23456789TJQKA".find(c[0] as char).unwrap() * 4 + "cdhs".find(c[1] as char).unwrap()) as u8).collect() };
    let mut seed = 7u64; let mut rnd = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed >> 11) as f64 / (1u64 << 53) as f64 };
    let mut str5 = vec![0u32; 1326]; for i in 0..1326 { let (a, b) = cards::combo_cards(i); if !board.contains(&a) && !board.contains(&b) { str5[i] = 1 + strength(&[a, b, board[0], board[1], board[2], board[3], board[4]]); } }
    let mut lv: Vec<u32> = str5.clone(); lv.sort(); lv.dedup(); let st: Vec<u16> = str5.iter().map(|s| lv.binary_search(s).unwrap() as u16).collect();
    println!("hands kernel | theta alone us | K=4 us | K=8 us | new f64 us | new f32 us | worst gap of the values, of the scale: f64, f32 | zeros where theta has zero, f64 f32");
    for live in [0.5, 0.9] { println!("reached by an opponent: {live} of the hands"); for size in [40usize, 150, 400] {
        let hs: Vec<Hands> = (0..3).map(|_| { let mut c: Vec<u16> = (0..1326u16).filter(|&i| st[i as usize] > 0).collect(); // whole starting hands, so that suits come together as in real ranges
            let mut pick = vec![]; while pick.len() < size { let (a, b, su) = ((rnd() * 13.0) as u8, (rnd() * 13.0) as u8, rnd() < 0.5); for i in c.iter().copied() { let (x, y) = cards::combo_cards(i as usize); if ((x / 4, y / 4) == (a, b) || (y / 4, x / 4) == (a, b)) && (a == b || (x % 4 == y % 4) == su) && !pick.contains(&i) { pick.push(i); } } } pick.truncate(size); pick.sort();
             let s: Vec<u16> = pick.iter().map(|&i| st[i as usize]).collect(); let mut order: Vec<u32> = (0..pick.len() as u32).collect(); order.sort_by_key(|&i| s[i as usize]); Hands { combo: pick, order } }).collect();
        let hands: Vec<Vec<u16>> = hs.iter().map(|h| h.combo.clone()).collect(); let order: Vec<Vec<u32>> = hs.iter().map(|h| h.order.clone()).collect(); let zero = vec![0u16; 1326];
        let reach: Vec<Vec<Vec<f32>>> = (0..8).map(|_| (0..3).map(|p| (0..size).map(|_| if rnd() > live { 0.0 } else { rnd() as f32 }).collect()).collect()).collect();
        fn wide<const K: usize>(r: &[Vec<Vec<f32>>], p: usize) -> Vec<[f32; K]> { (0..r[0][p].len()).map(|h| std::array::from_fn(|k| r[k][p][h])).collect() }
        fn theta<const K: usize>(kind: usize, sc: &mut lanes::Scratch<K>, b: &lanes::Shared, x: &[[f32; K]], y: &[[f32; K]], u: &[[f64; 3]; 3], om: [f64; 3], out: &mut [[f32; K]]) { if kind == 0 { let u = u.map(|r| r.map(|x| [x; K])); lanes::sweep_u(b, sc, (1, x), (2, y), &u, |h, v| out[h] = v.map(|x| x as f32)); } else { lanes::two_way(b, sc, (1, x), (2, y), om.map(|x| [x; K]), kind == 2, out); } }
        let u = [[40.0, 10.0, -20.0], [10.0, 0.0, -20.0], [-20.0; 3]];
        for (kind, name, om) in [(0, "three in", [0.0; 3]), (1, "one folded", [40.0, 10.0, -20.0]), (2, "fold", [30.0; 3])] {
            let b = lanes::Shared { hands: &hands, strength: if kind == 2 { &zero } else { &st }, order: &order, trav: 0 };
            let med = |f: &mut dyn FnMut()| { let mut t: Vec<f64> = vec![]; let n = (40000 / size).max(20); for _ in 0..9 { let s = Instant::now(); for _ in 0..n { f(); } t.push(s.elapsed().as_secs_f64() * 1e6 / n as f64); } t.sort_by(|a, b| a.total_cmp(b)); t[4] };
            let (mut s4, mut s8) = (lanes::Scratch::<4>::new(), lanes::Scratch::<8>::new()); let (x4, y4, x8, y8) = (wide::<4>(&reach, 1), wide::<4>(&reach, 2), wide::<8>(&reach, 1), wide::<8>(&reach, 2)); let (mut o4, mut o8) = (vec![[0f32; 4]; size], vec![[0f32; 8]; size]);
            let bb = ((0..3).map(|p| trial::items(&hands[p], &order[p], b.strength, &showdown::combo_cards_table()[..])).collect::<Vec<_>>(), &order[..]); let (mut s1, x1, y1, mut o1) = (lanes::Scratch::<1>::new(), wide::<1>(&reach, 1), wide::<1>(&reach, 2), vec![[0f32; 1]; size]); let t1 = med(&mut || { theta(kind, &mut s1, &b, &x1, &y1, &u, om, &mut o1); black_box(&o1); }); let t4 = med(&mut || { theta(kind, &mut s4, &b, &x4, &y4, &u, om, &mut o4); black_box(&o4); }) / 4.0; let t8 = med(&mut || { theta(kind, &mut s8, &b, &x8, &y8, &u, om, &mut o8); black_box(&o8); }) / 8.0;
            fn new<T: Num>(kind: usize, w: &mut Work<T>, b: &(Vec<Vec<trial::Item>>, &[Vec<u32>]), r: &[Vec<f32>], u: &[[f64; 3]; 3], om: [f64; 3], snap: f64, out: &mut [f32]) { let sp = trial::Spot { items: &b.0, order: b.1, trav: 0 }; let u = if kind == 0 { *u } else { om.map(|x| [x; 3]) }; trial::values(w, &sp, (1, &r[1]), (2, &r[2]), &u, snap, out) }
            let mut w64 = Work::<f64>::new(); let mut w32 = Work::<f32>::new(); let (mut a, mut c) = (vec![0f32; size], vec![0f32; size]); let mut q = 0;
            let n64 = med(&mut || { q = (q + 1) % 8; new(kind, &mut w64, &bb, &reach[q], &u, om, 1e-12, &mut a); black_box(&a); }); let n32 = med(&mut || { q = (q + 1) % 8; new(kind, &mut w32, &bb, &reach[q], &u, om, 1e-6, &mut c); black_box(&c); });
            let (mut g, mut z) = ([0f64; 2], [0usize; 3]); for q in 0..8 { new(kind, &mut w64, &bb, &reach[q], &u, om, 1e-12, &mut a); new(kind, &mut w32, &bb, &reach[q], &u, om, 1e-6, &mut c); let sc: f64 = 40.0 * reach[q][1].iter().map(|&x| x as f64).sum::<f64>() * reach[q][2].iter().map(|&x| x as f64).sum::<f64>();
                for h in 0..size { let t = o8[h][q]; for (i, v) in [a[h], c[h]].into_iter().enumerate() { g[i] = g[i].max((v as f64 - t as f64).abs() / sc); if t == 0.0 && v == 0.0 { z[i + 1] += 1; } } if t == 0.0 { z[0] += 1; } } }
            println!("{size:4} {name:10} | {t1:7.1} | {t4:7.1} | {t8:7.1} | {n64:7.1} | {n32:7.1} | {:.1e} {:.1e} | {} {} {}", g[0], g[1], z[0], z[1], z[2]); } } } }
