//! 3,000 random trees for 2, 3 and 4 players, held to the bit: every decision, action, amount, pot, card and end, and what `Builder::count` says of them.
//! Odd stacks, thresholds, units and live caps; the 2-way ones with donk bets, raises by level, `allin_commit`, Pio's rounding, runout menus, reduced suits
//! and every storage. A refactor of the builders leaves the hashes alone; a change of the rules records them again (the failure prints them), with the reason.
//! One hash per tree: `cargo test ... --test pinned_trees -- --nocapture`.

use theta_postflop::multiway::tree as many;
use theta_postflop::tree::{Action, Builder, Node, RunoutRule, RunoutSizes, StreetCaps, StreetSizes, TreeConfig};

#[path = "common/pins.rs"]
mod pins;
#[path = "common/random_menus.rs"]
mod random_menus;
use pins::Hash;
use random_menus::Rng;

const BOARDS: [&[u8]; 3] = [&[0, 5, 10], &[0, 5, 10, 15], &[0, 5, 10, 15, 21]];

fn two_way(n: &Node, h: &mut Hash) {
    let money = |h: &mut Hash, pot: f64, invested: &[f64; 2]| [pot, invested[0], invested[1]].iter().for_each(|x| h.add(x.to_bits()));
    match n {
        Node::Action(a) => {
            h.add(1 + a.player as u64);
            h.add(a.id as u64);
            money(h, a.pot, &a.invested);
            for (act, c) in a.actions.iter().zip(a.children.iter()) {
                h.add(match act {
                    Action::Fold => 1,
                    Action::Check => 2,
                    Action::Call => 3,
                    Action::Bet(x) => x.to_bits(),
                });
                two_way(c, h);
            }
        }
        Node::Chance(c) => {
            h.add(10);
            c.cards.iter().for_each(|&x| h.add(x as u64));
            c.mirrors.iter().for_each(|m| h.add(m.card as u64));
            match c.shape() {
                Some(s) => two_way(s, h),
                None => c.built_children().iter().for_each(|x| two_way(x, h)),
            }
        }
        Node::Fold { folder, pot, invested } => {
            h.add(20 + *folder as u64);
            money(h, *pot, invested);
        }
        Node::Showdown { pot, invested, .. } => {
            h.add(30);
            money(h, *pot, invested);
        }
    }
}

fn multi(b: &many::Built, n: &many::Node, h: &mut Hash) {
    match n {
        many::Node::Action(a) => {
            h.add(1 + a.player as u64);
            h.add(a.pot as u64);
            for (act, c) in a.actions.iter().zip(a.children.iter()) {
                h.add(match act {
                    many::Act::Fold => 1,
                    many::Act::Check => 2,
                    many::Act::Call => 3,
                    many::Act::Bet(x) => 100 + *x as u64,
                });
                multi(b, c, h);
            }
        }
        many::Node::Chance(c) => {
            h.add(10);
            c.cards.iter().for_each(|&x| h.add(x as u64));
            c.iso.iter().for_each(|x| h.add(x.0 as u64));
            c.children.iter().for_each(|x| multi(b, x, h));
        }
        many::Node::Terminal(t) => {
            h.add(20 + t.active as u64);
            h.add(t.river as u64);
            let end = &b.ends[t.pay as usize];
            end.invested.iter().for_each(|&x| h.add(x as u64));
            end.folded.iter().for_each(|&x| h.add(x as u64));
        }
    }
}

/// Bets and raises a street, sizes a menu: smaller where more streets follow.
fn room(rng: &mut Rng, street: usize) -> (u32, usize) {
    let (cap, sizes) = [(2, 1), (3, 2), (6, 3)][street];
    (1 + rng.below(cap) as u32, 1 + rng.below(sizes) as usize)
}

fn two_way_tree(rng: &mut Rng, hands: &[Vec<(u8, u8)>; 2]) -> (String, u64) {
    let street = rng.pick(&[2, 2, 2, 2, 1, 1, 1, 2, 2, 0]);
    let (cap, most) = room(rng, street);
    let unit = rng.pick(&[1.0, 1.0, 0.01, 0.5, 1.0 / 3.0, 5.0, 0.125]);
    let odd = rng.pick(&[0.0, 0.0, 0.5, 0.37, 0.125, 1.0 / 3.0]);
    let mut cfg = TreeConfig {
        board: BOARDS[street].to_vec(),
        pot: 10.0 + rng.below(300) as f64 + odd,
        eff_stack: 5.0 + rng.below(900) as f64 + rng.pick(&[0.0, odd]),
        cap,
        allin_threshold: rng.pick(&[0.0, 0.1, 0.2, 0.333, 0.67]),
        chip_unit: unit,
        pio_rounding: rng.below(4) == 0,
        ..Default::default()
    };
    let menu = |rng: &mut Rng| StreetSizes {
        bet: rng.sizes(most),
        raise: rng.sizes(most),
        reraise: (0..rng.below(3)).map(|_| rng.sizes(most)).collect(),
        donk: (rng.below(3) == 0).then(|| rng.sizes(most)),
        allin: rng.below(2) == 0,
    };
    for s in cfg.sizes.iter_mut().flatten() {
        *s = menu(rng);
    }
    if rng.below(3) == 0 {
        cfg.allin_commit = [0.65, 0.5, 0.8];
    }
    if rng.below(2) == 0 {
        cfg.caps = StreetCaps {
            max_bet: rng.maybe(&[30.0, 100.5, 282.0]),
            max_bet_total: rng.maybe(&[90.0, 416.0]),
            max_raises: rng.maybe(&[0.0, 1.0, 3.0]).map(|x| x as u32),
            bet_increment: rng.maybe(&[1.0, 5.0, 0.25]),
            min_bet: rng.maybe(&[1.0, 2.5, 20.0]),
        };
    }
    if street == 1 && rng.below(4) == 0 {
        let rule = RunoutRule { street: 2, cards: vec![Some(30)], line: None, spr: None, sizes: [Some(menu(rng)), None] };
        let by_line = RunoutRule { cards: vec![], line: Some(vec!["c".into(), "c".into()]), sizes: [None, Some(menu(rng))], ..rule.clone() };
        cfg.runout = RunoutSizes { rules: vec![rule, by_line] };
    }
    let mut b = Builder::new(&cfg, hands).isomorphic((rng.below(2) == 0).then_some([true; 6]));
    b = match rng.below(3) {
        0 => b.compressed(true),
        1 => b.compact(true),
        _ => b,
    };
    let c = b.count();
    let mut h = Hash::default();
    [c.fold, c.showdown, c.chance, c.entries].iter().chain(&c.action).chain(&c.street_entries).for_each(|&x| h.add(x));
    if c.nodes() < 60_000 {
        two_way(&b.build(), &mut h);
    }
    (format!("{} {c:?}", h.text()), h.value())
}

fn multi_tree(rng: &mut Rng, n: usize) -> (String, u64) {
    let street = rng.pick(&[2, 2, 2, 2, 2, 2, 1]);
    let (cap, most) = room(rng, street);
    let (cap, most) = if n > 2 { (cap.min(4), most.min(2)) } else { (cap, most) };
    let chip = rng.pick(&[100, 100, 1000]);
    let odd = |rng: &mut Rng| rng.pick(&[0, 0, 50, 37]);
    let cfg = many::TreeConfig {
        board: BOARDS[street].to_vec(),
        pot: chip * (10 + rng.below(300) as i64) + odd(rng),
        stacks: (0..n).map(|_| if rng.below(12) == 0 { 0 } else { chip * (5 + rng.below(600) as i64) + odd(rng) }).collect(),
        menus: (0..n).map(|_| [0; 3].map(|_| StreetSizes { bet: rng.sizes(most), raise: rng.sizes(most), allin: rng.below(2) == 0, ..Default::default() })).collect(),
        cap,
        allin_threshold: rng.pick(&[0.0, 0.1, 0.2, 0.333, 0.67]),
        allin_commit: [0.0; 3],
        caps: if rng.below(2) == 0 {
            many::Caps::default()
        } else {
            many::Caps {
                max_bet: rng.maybe(&[3_000, 10_050, 28_200]),
                max_bet_total: rng.maybe(&[9_000, 41_600]),
                max_raises: rng.maybe(&[0, 1, 3]),
                bet_increment: rng.maybe(&[100, 500, 25]),
                min_bet: rng.maybe(&[100, 250, 2_000]),
            }
        },
        round_to: rng.pick(&[chip, chip, 1, 50, 500]),
        sit_out: (0..n).map(|_| rng.below(10) == 0).collect(),
        chip,
        iso_swaps: [rng.below(2) == 0; 6],
    };
    let mut h = Hash::default();
    match many::build(&cfg, 60_000) {
        Ok(b) => {
            h.add(b.action_nodes as u64);
            h.add(b.terminals as u64);
            multi(&b, &b.root, &mut h);
        }
        Err(e) => e.to_string().bytes().for_each(|x| h.add(x as u64)),
    }
    (h.text(), h.value())
}

#[test]
fn every_tree_is_the_one_of_before() {
    // Whole classes, so that suits can be reduced: AA, KK, 72 and QQ, AK, 33.
    let class = |r: &[(u8, u8)]| (0..52u8).flat_map(|b| (0..b).map(move |a| (a, b))).filter(|&(a, b)| r.contains(&(a / 4, b / 4))).collect::<Vec<_>>();
    let hands = [class(&[(12, 12), (11, 11), (0, 5)]), class(&[(10, 10), (11, 12), (1, 1)])];
    let mut rng = Rng(0x7ab1e);
    let mut got = [0u64; 4];
    for (group, count) in [1500, 500, 500, 500].into_iter().enumerate() {
        let mut all = Hash::default();
        for i in 0..count {
            let (text, hash) = if group == 0 { two_way_tree(&mut rng, &hands) } else { multi_tree(&mut rng, group + 1) };
            println!("{group} {i} {text}");
            all.add(hash);
        }
        got[group] = all.value();
    }
    // (Recorded again 2026-12-30 for four corrected rules: which of the 3,000 trees moved, and by which, is in results/betting_rules_2026-12-29/moved.tsv; and
    // for a smallest bet rounded up to the unit: moved_min_bet.tsv.)
    // And 2027-01-01 for no-limit's smallest raise, which 2-way trees without a smallest bet did not have: only trees with a raise below it moved.
    // The multiway ones the same day for the order of the sizes, as typed and no longer smallest first: hashed with sorted sizes, all three are as before.
    // The 2-way builder; the multiway one with 2, 3 and 4 players.
    assert_eq!(got, [0xf4b52671f24e433f, 0xb68dce2f61f1db2d, 0xd539ec0c45845915, 0xa6f9f07cadcc09ba], "{got:#x?}");
}
