//! Short all-ins in 3- and 4-way pots after the flop by TDA rules 45-A and 49-A: every decision of many small trees against a
//! ledger kept here from the path alone (what each player had in front when he last acted, and the street's wagers one by one).
//! The stacks are short and a little apart, so most trees have several all-ins for less than a raise.

use theta_postflop::multiway::tree::{build, walk, Act, Caps, TreeConfig, UNIT};
use theta_postflop::tree::StreetSizes;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[test]
fn raises_in_every_decision_by_a_ledger() {
    let mut rng = Rng(0x7da_0349);
    let (mut decisions, mut closed, mut added_up, mut open_again) = (0, 0, 0, 0);
    for _ in 0..400 {
        let n = 3 + rng.below(2) as usize;
        // In hundredths of a chip.
        let mut stacks: Vec<i64> = (0..n).map(|_| 100 * (20 + rng.below(60) as i64)).collect();
        stacks[rng.below(n as u64) as usize] = 40_000;
        stacks[rng.below(n as u64) as usize] = 30_000;
        let min_bet = [None, Some(1_000), Some(3_000)][rng.below(3) as usize];
        // A raise of 0 % is lifted to the least legal one, so the smallest raise offered is that.
        let menu = StreetSizes { bet: vec![[25.0, 50.0][rng.below(2) as usize]], raise: vec![0.0], allin: true, ..Default::default() };
        let cfg = TreeConfig {
            board: vec![0, 5, 10, 15, 20],
            pot: 8_000,
            stacks: stacks.clone(),
            menus: vec![[menu.clone(), menu.clone(), menu]; n],
            cap: 6,
            allin_threshold: 0.0,
            allin_commit: [0.0; 3],
            caps: Caps { min_bet, ..Caps::default() },
            round_to: 1,
            chip: UNIT,
            sit_out: vec![false; n],
            iso_swaps: [false; 6],
        };
        let built = build(&cfg, 2_000_000).unwrap();
        // Each player's chips in front and the player to act follow from the path: the walk names who acts.
        let mut who: std::collections::HashMap<Vec<String>, usize> = Default::default();
        walk(&built.root, UNIT, &mut vec![], &mut |path, node| {
            who.insert(path.to_vec(), node.player);
            let mut front = vec![0i64; n];
            let mut settled: Vec<Option<i64>> = vec![None; n];
            let mut out = vec![false; n];
            let mut levels = vec![0i64];
            let size = |levels: &[i64]| levels.windows(2).fold(min_bet.unwrap_or(0), |size, w| if w[1] - w[0] >= size { w[1] - w[0] } else { size });
            for (i, token) in path.iter().enumerate() {
                let p = who[&path[..i]];
                match token.as_bytes()[0] {
                    b'f' => out[p] = true,
                    b'c' => front[p] = stacks[p].min(*levels.last().unwrap()),
                    b'b' => {
                        front[p] = (token[1..].parse::<f64>().unwrap() * 100.0).round() as i64;
                        levels.push(front[p]);
                    }
                    _ => {}
                }
                settled[p] = Some(front[p]);
            }
            let p = node.player;
            let top = *levels.last().unwrap();
            let reach = (0..n).filter(|&q| q != p && !out[q]).map(|q| stacks[q]).max().unwrap();
            let need = size(&levels);
            let open = !theta_runtime::rules::TDA_RAISES || settled[p].is_none_or(|mine| top - mine >= need);
            let possible = stacks[p] > top && reach > top && levels.len() <= 6;
            let offered: Vec<i64> = node.actions.iter().filter_map(|a| if let Act::Bet(t) = a { Some(*t) } else { None }).collect();
            let at = || format!("{stacks:?}, min_bet {min_bet:?}, {path:?}, seat {p}: offered {offered:?}, wagers {levels:?}, settled {settled:?}");
            assert_eq!(!offered.is_empty(), possible && open, "who may raise: {}", at());
            if !offered.is_empty() && levels.len() > 1 {
                assert_eq!(offered.iter().min(), Some(&(top + need).min(stacks[p]).min(reach)), "the least raise: {}", at());
            }
            decisions += 1;
            if possible && levels.len() > 1 && settled[p].is_some() {
                let short = levels.windows(2).rev().take_while(|w| w[1] - w[0] < need).count();
                closed += usize::from(top - settled[p].unwrap() < need);
                open_again += usize::from(open);
                added_up += usize::from(open && short > 1);
            }
        });
    }
    println!("{decisions} decisions: {closed} closed, {open_again} open again, {added_up} by several short all-ins");
    assert!(closed > 1_000 && added_up > 100, "the trees hardly meet the rule");
}
