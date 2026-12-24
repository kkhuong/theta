use super::*;
use crate::cards::parse_board;
use crate::range::Range;

fn words(n: &Node) -> u64 {
    match n {
        Node::Action(a) => {
            a.packed.as_ref().filter(|_| a.board.len() == 5).map_or(0, |p| p.regrets.len() as u64) + a.children.iter().map(words).sum::<u64>()
        }
        Node::Chance(c) => c.built_children().iter().map(words).sum(),
        _ => 0,
    }
}

/// The compact storage's river words with runout rules (each river card its own menu): the count is exact.
#[test]
fn compact_river_words_are_counted_exactly() {
    for board in ["Ks7d2c4h", "Qs8s3s"] {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 300.0, cap: 3, ..Default::default() };
        for p in 0..2 {
            cfg.sizes[p][1] = StreetSizes { bet: vec![50.0], allin: true, ..Default::default() };
            cfg.sizes[p][2] = StreetSizes { bet: vec![33.0], raise: vec![100.0], allin: true, ..Default::default() };
        }
        cfg.runout = RunoutSizes {
            rules: (0..52u8)
                .map(|c| RunoutRule {
                    street: 2,
                    cards: if board.len() == 8 { vec![Some(c)] } else { vec![None, Some(c)] },
                    line: Some(vec!["c".into(), "c".into()]),
                    spr: None,
                    sizes: [Some(StreetSizes { bet: vec![[20.0, 75.0, 100.0][c as usize % 3]], allin: c % 2 == 0, ..Default::default() }), None],
                })
                .collect(),
        };
        let r = Range::parse("AA,KK,QQ,77,AK,KQ,T9s,98s,65s").unwrap();
        let g = crate::Game::new(cfg.clone(), [&r, &r]).unwrap();
        let hands = &g.t.hands;
        for iso in [None, Some(crate::solver::symmetric_pairs(hands, &g.t.weights))] {
            for levers in [CompactLevers::ON, CompactLevers::OFF] {
                let count = Builder::new(&cfg, hands).isomorphic(iso).compact(true).levers(levers).count();
                let built = build_compact_with(levers, || Builder::new(&cfg, hands).isomorphic(iso).build());
                let want = if levers.trim { count.river_words } else { count.river_words_full([hands[0].len(), hands[1].len()]) };
                assert_eq!(words(&built), want, "{board} iso {} {levers:?}", iso.is_some());
            }
        }
    }
}
