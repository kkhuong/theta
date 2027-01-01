//! Bets on the flop of a preflop tree (theta-preflop `betting.rs`) and on the same spot after the flop (theta-postflop `betting_rules.rs`) go by the same
//! rules, though each solver has its own code: 2, 3 and 4 players who limped in with stacks of their own, over random bet sizes. At every decision of a
//! street the same player acts, may or may not raise, and is offered the same totals; and the street ends in the same place.

use theta_postflop::multiway::inputs::plain;
use theta_postflop::multiway::tree::{build, Act, Caps, Node, UNIT};
use theta_postflop::tree::StreetSizes;
use theta_preflop::betting::{HandSetup, Position};

/// Bets and raises of the street: a tree's setting, and no rule.
const WAGERS: u32 = 4;
/// Cards on the board: the river, so that the tree is one street.
const RIVER: [u8; 5] = [0, 5, 10, 15, 21];

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// A hand in which everybody limps, at the start of the flop.
fn limped(setup: &HandSetup) -> Position<'_> {
    let mut at = Position::new(setup);
    while at.actor.is_some() {
        at = if at.can_check() {
            at.check()
        } else {
            at.call()
        };
    }
    at.next_street()
}

/// The totals a menu's `percents` of the pot after calling come to by the preflop solver's rules, smallest first.
fn totals(at: &Position, percents: &[f64]) -> Vec<i64> {
    if !at.can_raise() || at.state.raises >= WAGERS {
        return vec![];
    }
    let (faced, own) = (at.state.max_bet(), at.state.bets[at.actor.unwrap()]);
    let pot = at.state.pot() + faced - own;
    let mut out = vec![];
    for percent in percents {
        let total = at.clamp_raise((faced as f64 + percent / 100.0 * pot as f64).round() as i64);
        if !out.contains(&total) {
            out.push(total);
        }
    }
    out.sort_unstable();
    out
}

/// Where the two part, in words. `seats`: the players' seats before the flop, in the order they act after it.
fn parted(
    path: &str,
    before: &Position,
    after: &Node,
    seats: &[usize],
    percents: &[f64],
    decisions: &mut usize,
) -> Option<String> {
    let Some(actor) = before.actor else {
        return matches!(after, Node::Action(_)).then(|| {
            format!("{path}: the street is over before the flop's rules, and goes on after")
        });
    };
    let Node::Action(node) = after else {
        return Some(format!(
            "{path}: seat {actor} acts by the preflop solver's rules, and nobody after the flop"
        ));
    };
    *decisions += 1;
    // (The order of the sizes is the menu's, and no rule.)
    let mut offered: Vec<i64> = node
        .actions
        .iter()
        .filter_map(|a| if let Act::Bet(t) = a { Some(*t) } else { None })
        .collect();
    offered.sort_unstable();
    let (ours, theirs) = (
        (seats[node.player], offered),
        (actor, totals(before, percents)),
    );
    if ours != theirs {
        return Some(format!(
            "{path}: after the flop {ours:?}, the preflop solver {theirs:?}"
        ));
    }
    node.actions
        .iter()
        .zip(node.children.iter())
        .find_map(|(act, child)| {
            let next = match act {
                Act::Fold => before.fold(),
                Act::Check => before.check(),
                Act::Call => before.call(),
                Act::Bet(total) => before.raise_to(*total),
            };
            parted(
                &format!("{path} {}", act.token(UNIT)),
                &next,
                child,
                seats,
                percents,
                decisions,
            )
        })
}

#[test]
fn the_preflop_solvers_flop_is_bet_by_the_same_rules() {
    const BIG_BLIND: i64 = 100;
    let mut dice = Dice(0x5eed);
    let (mut decisions, mut bad) = (0, vec![]);
    for spot in 0..600 {
        let players = 2 + spot % 3;
        let stacks: Vec<i64> = (0..players)
            .map(|_| BIG_BLIND + dice.pick(&[1, 40, 100, 150, 237, 500, 1_000, 2_050, 6_000]))
            .collect();
        let setup = HandSetup::new(stacks.clone(), BIG_BLIND, BIG_BLIND / 2, 0);
        let flop = limped(&setup);
        let mut seats: Vec<usize> = (0..players).collect();
        seats.sort_by_key(|&seat| setup.postflop_place(seat));
        let percents: Vec<f64> = (0..1 + dice.below(3))
            .map(|_| dice.pick(&[1.0, 10.0, 33.0, 50.0, 75.0, 130.0, 400.0]))
            .collect();
        let menu = StreetSizes {
            bet: percents.clone(),
            raise: percents.clone(),
            ..Default::default()
        };
        let behind = seats.iter().map(|&seat| flop.state.stacks[seat]).collect();
        let mut cfg = plain(
            RIVER.to_vec(),
            flop.state.pot(),
            behind,
            [0; 3].map(|_| menu.clone()),
            WAGERS,
            UNIT,
            [false; 6],
        );
        cfg.caps = Caps {
            min_bet: Some(BIG_BLIND),
            ..Default::default()
        };
        let tree = build(&cfg, 4_000_000).unwrap();
        if let Some(why) = parted("", &flop, &tree.root, &seats, &percents, &mut decisions) {
            bad.push(format!("{spot}: stacks {stacks:?}, {percents:?} %:{why}"));
        }
    }
    println!("{decisions} decisions");
    assert!(
        bad.is_empty(),
        "{} of 600 spots differ:\n{}",
        bad.len(),
        bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n")
    );
}
