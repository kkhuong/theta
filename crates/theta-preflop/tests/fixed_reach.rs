//! Reach ranges and the board (README "HRC bugs fixed"): HRC's `lq` removes from a range only
//! the cards of the street of the player's last decision (only the flop below a preflop
//! decision), so the turn card stays in a range at a turn decision that follows the player's own
//! flop decision. The port removes every card of the node's board unless HRC mode is on.
//!
//! Both modes in one test: the mode is the hand's (`HandSetup::compat`), not the process's.

use theta_preflop::betting::HandSetup;
use theta_preflop::cards::{parse_cards, CardSet};
use theta_preflop::compat::Compat;
use theta_preflop::hands::combos;
use theta_preflop::mc::{ClassBuckets, McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::{BasicPostflop, CheckRules, PostflopRules, SimpleRules, TreeRules};

#[test]
fn reach_ranges_never_hold_blocked_hands() {
    let setup = HandSetup::new(vec![60_000, 60_000], 10_000, 5_000, 0).with_compat(Compat::Hrc);
    let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..SimpleRules::default() });
    let postflop = PostflopRules::Basic(BasicPostflop::default());
    let mut mc = McSolver::with_postflop(
        setup,
        EquityModel::ChipEv { rake: None },
        2,
        &rules,
        &postflop,
        CheckRules::default(),
        Box::new(ClassBuckets),
        Sampling::Pruned,
        Rng::new([1, 2, 3, 4]),
    )
    .unwrap();
    // A turn decision right after the same player's flop decision.
    let parents = mc.parents();
    let (node, player) = (0..mc.nodes.len())
        .find_map(|i| {
            let d = mc.nodes[i].decision()?;
            let p = mc.nodes[parents[i]?].decision()?;
            (d.street == 2 && p.street == 1).then_some((i, p.actor))
        })
        .expect("a turn decision below a flop decision");
    let flop = parse_cards("AsKsQs").unwrap();
    let turn = parse_cards("2c").unwrap();
    let boards: Vec<CardSet> = vec![0, flop, flop | turn];
    let table = combos();
    let mut buckets = |_street: usize, _player: usize| Ok((0..table.cards.len()).map(|c| i32::from(table.class[c])).collect());
    let blocked = |range: &[f64], cards: CardSet| -> f64 {
        range.iter().enumerate().filter(|&(c, _)| table.cards[c] & cards != 0).map(|(_, w)| w).sum()
    };

    // HRC mode.
    let range = mc.reach_combos(node, player, &boards, &mut buckets).unwrap();
    assert_eq!(blocked(&range, flop), 0.0);
    assert!(blocked(&range, turn) > 0.0, "HRC keeps the turn card in this range");
    let other = 1 - player;
    let range = mc.reach_combos(node, other, &boards, &mut buckets).unwrap();
    assert_eq!(blocked(&range, flop | turn), 0.0);

    // Fixed: the same tree (nothing is learned yet) as a hand in fixed mode.
    mc.setup.compat = Compat::Fixed;
    for p in [player, other] {
        let range = mc.reach_combos(node, p, &boards, &mut buckets).unwrap();
        assert_eq!(blocked(&range, flop | turn), 0.0);
        assert!(range.iter().sum::<f64>() > 0.0);
    }
}
