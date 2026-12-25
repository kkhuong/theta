//! The fresh flop check of the averaging weights t^2, t^3 and t^4: a fixed list of spots, none left out for its size
//! (results/averaging_flop_check_2026-12-24: the rule, written before the run, and the result).
//!
//!   cargo run --release -p theta-postflop --example averaging_check -- sizes | run INDEX | verify
//!
//! `sizes`: every spot with the seconds an iteration takes and its memory (no result). `run INDEX`: one spot, one TSV line per weight. `verify`: the
//! three-in-one solve below against three ordinary solves.
//!
//! **Three averages in one solve.** Nothing reads the averages back, so the regrets are the same under every weight
//! (`averaging_exponent_leaves_the_regrets_alone`). One solve runs; before each iteration the strategy sums are cleared, so after it they hold
//! that iteration's own part `r`, and the three averages follow as the solver's loop does it: `S = S * factor + r`. Same bits as three solves
//! (`verify`). The 16-bit storage rounds its sums, so those spots are solved three times.
//!
//! Chips, pot 1,000, no ante (dead money is in the pot); chip EV unless the spot says otherwise.

use std::time::Instant;

use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::card_str;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::payoff::icm_equity;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const VARIANTS: [CfrVariant; 3] = [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4];
const TARGETS: [f64; 3] = [0.5, 0.3, 0.1];
const MOST: u32 = 2500;

/// The list: 126 general spots and 24 with bunching at 1 to 15 pots behind, 6 with GTO Wizard-size menus, 36 at half a pot behind.
const GENERAL: usize = 126;
const BUNCHING: usize = 24;
const WIZARD: usize = 6;
const SHALLOW: usize = 36;
/// Added while the list above ran, no result seen: monotone flops, of which it has 8. Shown apart, not part of the rule.
const MONOTONE: usize = 24;
const COUNT: usize = GENERAL + BUNCHING + WIZARD + SHALLOW + MONOTONE;

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }
}

struct Spot {
    /// group, board, ranges, pots behind, menu, game.
    text: [String; 6],
    game: Game,
    /// What the exploitability is a share of.
    scale: f64,
    sixteen: bool,
}

const RANGES: [(&str, &str, &str); 8] = [
    ("wide v wide", BB_DEF, BTN_OPEN),
    ("wide v narrow", BB_DEF, "88+,A9s+,KTs+,QTs+,JTs,ATo+,KJo+"),
    ("capped v wide", "TT-55,ATs-A6s,KTs-K8s,QTs-Q9s,J9s,T9s,98s,87s,AJo-ATo,KQo", "22+,A2s+,K9s+,QTs+,JTs,T9s,98s,ATo+,KQo"),
    ("narrow", "99-22,AJs-A8s,KTs-K9s,QTs,JTs,T9s,98s,87s,76s", "TT+,AJs+,KQs,AQo+,QJs,A5s"),
    ("3bet pot", "TT+,AQs+,AKo,A5s-A2s,K9s,K5s,76s,65s,T8s", "JJ-66,AJs-A9s,KQs-KTs,QJs,JTs,T9s,98s,AQo"),
    ("polar v condensed", "AA,KK,AKs,54s,43s,86s,J7s,Q6s,T2s", "JJ-88,AJs,ATs,KJs,QJs"),
    ("condensed v polar", "JJ-77,AJs,ATs,KJs,QTs", "AA,KK,QQ,AKs,A3s,A2s,64s,53s,97s,J5s"),
    ("4bet pot", "QQ+,AKs,AKo,A5s,A4s,KQs", "KK-TT,AKs,AQs,AKo,KQs"),
];

fn street(bets: &[f64], raises: &[f64], donk: Option<&[f64]>) -> StreetSizes {
    StreetSizes { bet: bets.to_vec(), raise: raises.to_vec(), reraise: vec![], donk: donk.map(<[f64]>::to_vec), allin: true }
}

fn spot(index: usize) -> Spot {
    // A stream of its own: no seed of averaging_bench gives these spots.
    let mut r = Rng((index as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ 0x2026_1224_0F10_9C4E);
    let mut deck: Vec<u8> = (0..52).collect();
    // Any of the 22,100 flops, each as likely: textures come up as often as they are dealt.
    let mut board: Vec<u8> = (0..3).map(|_| deck.swap_remove(r.below(deck.len()))).collect();
    let group = [("general", GENERAL), ("bunching", BUNCHING), ("wizard menu", WIZARD), ("half pot behind", SHALLOW), ("monotone extra", MONOTONE)]
        .into_iter()
        .scan(0, |at, (g, n)| {
            *at += n;
            Some((g, *at))
        })
        .find(|&(_, end)| index < end)
        .expect("an index of the list")
        .0;
    if group == "monotone extra" {
        // Three ranks of one suit (a card is rank x 4 + suit).
        let mut ranks: Vec<u8> = (0..13).collect();
        let suit = r.below(4) as u8;
        board = (0..3).map(|_| 4 * ranks.swap_remove(r.below(ranks.len())) + suit).collect();
    }
    let (style, oop, ip) = RANGES[if group == "wizard menu" { [4, 0, 5, 4, 2, 7][index % 6] } else { index % 8 }];
    let depth = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 10.0, 15.0];
    let spr = match group {
        "half pot behind" => 0.5,
        "monotone extra" => [1.0, 2.0, 4.0, 8.0, 15.0][index % 5],
        "wizard menu" => [2.0, 1.5, 3.0, 4.0, 1.0, 1.5][index % 6],
        _ => depth[r.below(8)],
    };
    let none: &[f64] = &[];
    let menus = [("33 75", vec![33.0, 75.0], vec![], false), ("33 75 125", vec![33.0, 75.0, 125.0], vec![], false), ("33 75, raise 60", vec![33.0, 75.0], vec![60.0], false), ("50 100, donk 33", vec![50.0, 100.0], vec![], true)];
    let (menu, bets, raises, donk) = &menus[r.below(4)];
    // OOP's own bets, IP's; donk bets for OOP only.
    let mut sizes = [0, 1].map(|p| [0; 3].map(|_| street(bets, raises, if p == 0 { Some(if *donk { &[33.0] } else { none }) } else { None })));
    let mut menu = menu.to_string();
    if group == "wizard menu" {
        // Five sizes for IP on the flop, one for OOP, one or two later: the shape of a GTO Wizard tree (warm_bench's flop_gtow_light).
        menu = "wizard".into();
        let later = [street(&[50.0], &[55.0], Some(&[50.0])), street(&[50.0], &[75.0], None)];
        sizes = [[street(&[33.0], &[33.0, 55.0], Some(&[33.0])), later[0].clone(), later[1].clone()], [street(&[20.0, 33.0, 55.0, 83.0, 125.0], &[], None), street(&[55.0], &[55.0], None), later[1].clone()]];
    }
    let s = 1000.0 * spr;
    let cfg = TreeConfig { board: board.clone(), pot: 1000.0, eff_stack: s, sizes, cap: if group == "wizard menu" { 3 } else { 2 }, ..Default::default() };
    let twist = match group {
        "bunching" => "bunching",
        "wizard menu" => "plain",
        _ => ["plain", "plain", "rake", "icm", "nodelock", "16bit", "plain"][(index / 8 + index) % 7],
    };
    let sixteen = twist == "16bit";
    let ranges = [oop, ip].map(|x| Range::parse(x).unwrap());
    let mut g = Game::with_options(cfg, [&ranges[0], &ranges[1]], BuildOptions { compressed: sixteen, isomorphic: true }).unwrap();
    let mut scale = 1000.0;
    match twist {
        "rake" => (g.rake_fraction, g.rake_cap) = (0.05, 60.0),
        "icm" => {
            let (others, prizes, start) = ([0.7 * s + 300.0, 2.0 * s + 900.0], [50.0, 30.0, 20.0], [s, 1.4 * s + 200.0]);
            g.set_icm(start, &others, &prizes).unwrap();
            // What OOP gains by winning the pot uncontested, in prize money.
            let worth = |x: f64| icm_equity(&[x, start[1], others[0], others[1]], &prizes)[0];
            scale = worth(s + 1000.0) - worth(s);
        }
        "nodelock" => {
            // OOP checks for good with every second hand, or with all.
            let n = g.t.hands[0].len();
            let k = g.strategy_at("r:0").unwrap().1.len();
            let all = r.unit() < 0.5;
            let row: Vec<f32> = (0..k).map(|i| if i < n { 1.0 } else { 0.0 }).collect();
            let mask: Vec<bool> = (0..n).map(|h| all || h % 2 == 0).collect();
            g.lock_strategy("r:0", &row, Some(&mask)).unwrap();
        }
        "bunching" => {
            // The six folded players of BTN against BB, 8-max; the cheap model.
            let folded: Vec<Range> = default_folded("8max", &["BTN", "BB"], [20.0, 100.0][index % 2]).unwrap().0.into_iter().map(|(_, r)| r).collect();
            g.set_bunching(&Bunching::build(&folded, &board, BunchingMethod::Marginal, Counting::Auto).unwrap()).unwrap();
        }
        _ => {}
    }
    let board: String = board.iter().map(|&c| card_str(c)).collect();
    Spot { text: [group.into(), board, style.into(), spr.to_string(), menu, twist.into()], game: g, scale, sixteen }
}

/// `f` on every decision's strategy sums, always in the same order.
fn sums(n: &mut Node, f: &mut dyn FnMut(&mut [f32])) {
    match n {
        Node::Action(a) => {
            f(&mut a.strat_sum);
            a.children.iter_mut().for_each(|c| sums(c, f));
        }
        Node::Chance(c) => c.children_mut().iter_mut().for_each(|c| sums(c, f)),
        _ => {}
    }
}

/// Iterations to the next check, as averaging_bench: 5 up to 200, then 2.5 % of what is done.
fn gap(done: u32) -> u32 {
    if done < 200 { 5 } else { (done / 200) * 5 }
}

fn pct(g: &Game, scale: f64) -> f64 {
    100.0 * g.exploitability_fast().0 / scale
}

fn note(hit: &mut [u32; 3], e: f64, done: u32) {
    for (h, t) in hit.iter_mut().zip(TARGETS) {
        if *h == 0 && e <= t {
            *h = done;
        }
    }
}

/// An ordinary solve: iterations to each target (0: not reached), and the seconds an iteration took.
fn alone(mut g: Game, scale: f64, v: CfrVariant) -> ([u32; 3], f64) {
    g.set_kernel_options(KernelOptions { variant: v, prune: None, last_iterate: false });
    let (mut hit, mut done, mut secs) = ([0; 3], 0, 0.0);
    while hit.contains(&0) && done < MOST {
        let n = gap(done);
        let t = Instant::now();
        (0..n).for_each(|_| g.iterate());
        secs += t.elapsed().as_secs_f64();
        done += n;
        note(&mut hit, pct(&g, scale), done);
    }
    (hit, secs / done as f64)
}

/// The three weights in one solve (module docs).
fn together(mut g: Game, scale: f64) -> ([[u32; 3]; 3], f64) {
    // Before the first iteration only a nodelock's rows hold anything: they stay in the sums, and in every average.
    let mut locked: Vec<f32> = vec![];
    sums(&mut g.root, &mut |s| locked.extend_from_slice(s));
    let mut averages = [locked.clone(), locked.clone(), locked.clone()];
    if locked.iter().all(|&x| x == 0.0) {
        locked = vec![];
    }
    // The last exploitability of each average, for `far`.
    let mut last = [0.0f64; 3];
    let (mut hits, mut done, mut secs) = ([[0u32; 3]; 3], 0u32, 0.0);
    while hits.iter().any(|h| h.contains(&0)) && done < MOST {
        for _ in 0..gap(done) {
            let mut at = 0;
            sums(&mut g.root, &mut |s| {
                if locked.is_empty() { s.fill(0.0) } else { s.copy_from_slice(&locked[at..at + s.len()]) }
                at += s.len();
            });
            let t = Instant::now();
            g.iterate();
            secs += t.elapsed().as_secs_f64();
            done += 1;
            let ratio = (done as f64 - 1.0) / done as f64;
            let factors = [2, 3, 4].map(|p| (0..p).fold(1.0f64, |x, _| x * ratio) as f32);
            let mut at = 0;
            sums(&mut g.root, &mut |s| {
                let end = at + s.len();
                for (a, f) in averages.iter_mut().zip(factors) {
                    if locked.is_empty() {
                        a[at..end].iter_mut().zip(s.iter()).for_each(|(a, &r)| *a = *a * f + r);
                        continue;
                    }
                    for ((a, &r), &l) in a[at..end].iter_mut().zip(s.iter()).zip(&locked[at..end]) {
                        if l == 0.0 {
                            *a = *a * f + r;
                        }
                    }
                }
                at = end;
            });
        }
        for ((hit, a), last) in hits.iter_mut().zip(&averages).zip(&mut last) {
            // Far from the next target at the last check: this one is left out (from 50 iterations on, the exploitability does not fall by a
            // third between two checks), the next one is made.
            let next = TARGETS.iter().zip(&*hit).find(|(_, h)| **h == 0).map_or(0.0, |(t, _)| *t);
            if done >= 50 && *last > 1.5 * next {
                *last = 0.0;
                continue;
            }
            if hit.contains(&0) {
                let mut at = 0;
                sums(&mut g.root, &mut |s| {
                    s.copy_from_slice(&a[at..at + s.len()]);
                    at += s.len();
                });
                *last = pct(&g, scale);
                note(hit, *last, done);
            }
        }
    }
    (hits, secs / done as f64)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("sizes") => {
            println!("index\tgroup\tboard\tranges\tspr\tmenu\tgame\tsecs_per_it\tmegabytes");
            for i in 0..COUNT {
                let mut s = spot(i);
                s.game.iterate();
                let t = Instant::now();
                (0..2).for_each(|_| s.game.iterate());
                println!("{i}\t{}\t{:.5}\t{:.0}", s.text.join("\t"), t.elapsed().as_secs_f64() / 2.0, s.game.storage_bytes() as f64 / 1e6);
            }
        }
        Some("run") => {
            let i: usize = args[1].parse().unwrap();
            let s = spot(i);
            let text = s.text.join("\t");
            let (hits, secs) = if s.sixteen {
                let (scale, first) = (s.scale, alone(s.game, s.scale, VARIANTS[0]));
                let rest = [1, 2].map(|k| alone(spot(i).game, scale, VARIANTS[k]).0);
                ([first.0, rest[0], rest[1]], first.1)
            } else {
                together(s.game, s.scale)
            };
            // All three lines at once: a stopped run leaves no half spot.
            let lines: Vec<String> = VARIANTS.iter().zip(hits).map(|(v, h)| format!("{i}\t{text}\t{}\t{}\t{secs:.6}", v.name(), h.map(|x| x.to_string()).join("\t"))).collect();
            println!("{}", lines.join("\n"));
        }
        Some("verify") => {
            // The smallest spots of each kind of game: the same iterations as three ordinary solves.
            for i in args[1..].iter().map(|x| x.parse::<usize>().unwrap()) {
                let s = spot(i);
                assert!(!s.sixteen, "spot {i} is solved three times anyway");
                let (one, _) = together(s.game, s.scale);
                let three = VARIANTS.map(|v| { let s = spot(i); alone(s.game, s.scale, v).0 });
                println!("{i} {} {one:?}", s.text.join(", "));
                assert_eq!(one, three, "spot {i}");
            }
            println!("the same");
        }
        _ => panic!("sizes | run INDEX | verify INDEX.. (see the file's header)"),
    }
}
