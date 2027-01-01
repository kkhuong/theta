//! The public tree of a two-player hand, grown on demand from the rules engine.
//!
//! Betting actions and payoffs come from [`Hand`]. A draw shows only its count. Payoffs are
//! net chips for player 0 over the whole hand. On a larger table folded to two players,
//! player 1 is the one who acts first after the draw, and half the folded players' chips
//! are taken off, so the two players' payoffs still sum to zero.

use super::error::SolveError;
use crate::rules::{BetAction, Hand, Phase, Street};

/// One action. In a public line a draw holds the number of cards drawn; in a decision it
/// holds the discard mask over the cards in ascending order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Bet(BetAction),
    Draw(u8),
}

#[derive(Clone, Debug)]
pub enum Node {
    /// `children` follow `bets`, or the draw count when `bets` is empty.
    Decide {
        player: usize,
        bets: Vec<BetAction>,
        children: Vec<Option<usize>>,
    },
    /// Net chips for seat 0 when it loses, ties, wins.
    End([f64; 3]),
}

/// What a decision looks like when earlier lines are forgotten.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Shape {
    pub left: u8,
    pub draw: bool,
    pub player: u8,
    /// Chips each player put in before this round.
    pub before: u32,
    pub put: [u32; 2],
    pub acted: [bool; 2],
    /// Cards each player drew on the latest draw; 9 when not drawn yet.
    pub counts: [u8; 2],
    /// What a [`Memory`] keeps besides; 9 where it keeps nothing or there is nothing.
    pub kept: Kept,
}

/// Parts of the line before the present round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Kept {
    /// The player who bet last in the round before.
    pub bettor: u8,
    /// Cards each player drew on the draw before the latest.
    pub older: [u8; 2],
}

/// How much of a line is remembered where lines that reach the same chips and latest draws are merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Memory {
    pub bettor: bool,
    pub older_draw: bool,
}

const NOTHING: u8 = 9;

/// The table seats of players 0 and 1. Heads-up these are seats 0 and 1.
pub fn seats(h: &Hand) -> Result<[usize; 2], SolveError> {
    if h.n() == 2 {
        return Ok([0, 1]);
    }
    let live: Vec<usize> = (1..=h.n())
        .map(|k| (h.button() + k) % h.n())
        .filter(|&s| !h.folded(s))
        .collect();
    match live[..] {
        [oop, ip] => Ok([ip, oop]),
        _ => Err(SolveError::PlayersLeft {
            found: live.len(),
            want: 2,
        }),
    }
}

/// Chips the folded players left in the pot.
pub fn dead_money(h: &Hand) -> u32 {
    (0..h.n())
        .filter(|&s| h.folded(s))
        .map(|s| h.contrib(s))
        .sum()
}

impl Shape {
    /// The shape of a heads-up hand, with seat 0 meaning the button.
    pub fn of(h: &Hand, memory: Memory) -> Option<Shape> {
        let b = h.button();
        Self::with(h, [b, 1 - b], memory)
    }

    fn with(h: &Hand, seats: [usize; 2], memory: Memory) -> Option<Shape> {
        let player = h.actor()?;
        let seat = |k: usize| seats[k];
        let i = match h.street() {
            Street::PreDraw => 0,
            Street::Draw1 => 1,
            Street::Draw2 => 2,
            Street::Draw3 => 3,
        };
        let draw = h.phase() == Phase::Drawing;
        let counts = [0, 1].map(seat).map(|s| {
            if draw {
                if h.has_acted(s) {
                    h.draw_count(s, i)
                } else {
                    9
                }
            } else if i > 0 {
                h.draw_count(s, i - 1)
            } else {
                9
            }
        });
        let put = if draw {
            [0, 0]
        } else {
            [h.street_put(seat(0)), h.street_put(seat(1))]
        };
        // At a draw the round just played is the one before; in a round, the round before the draw.
        let rounds = [Street::PreDraw, Street::Draw1, Street::Draw2, Street::Draw3];
        let past = if draw { Some(i) } else { i.checked_sub(1) };
        let bettor = past
            .filter(|_| memory.bettor)
            .and_then(|r| h.bettor(rounds[r]));
        let older = (if draw {
            i.checked_sub(1)
        } else {
            i.checked_sub(2)
        })
        .filter(|_| memory.older_draw);
        let kept = Kept {
            bettor: bettor.map_or(NOTHING, |s| u8::from(s == seats[1])),
            older: [0, 1].map(|k| older.map_or(NOTHING, |d| h.draw_count(seats[k], d))),
        };
        Some(Shape {
            kept,
            left: 3 - i as u8,
            draw,
            player: u8::from(player == seats[1]),
            before: h.contrib(seat(0)) - put[0],
            put,
            acted: if draw {
                [false; 2]
            } else {
                [h.has_acted(seat(0)), h.has_acted(seat(1))]
            },
            counts,
        })
    }
}

#[derive(Clone)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub shapes: Vec<Shape>,
    hands: Vec<Option<Hand>>,
    /// When set, lines that reach the same shape continue in one shared node.
    merged: Option<(Memory, std::collections::HashMap<Shape, usize>)>,
    max_draw: u8,
    max_bets: u8,
    seats: [usize; 2],
    dead: f64,
}

fn passive(h: &mut Hand) {
    while h.phase() == Phase::Betting {
        let l = h.legal_bets();
        h.bet(if l.contains(&BetAction::Check) {
            BetAction::Check
        } else {
            BetAction::Call
        })
        .unwrap();
    }
}

/// Play `h` passively up to the betting round that has `draws` draws after it.
pub fn skip_to(h: &mut Hand, draws: u8) -> Result<(), SolveError> {
    let target = *[Street::Draw3, Street::Draw2, Street::Draw1, Street::PreDraw]
        .get(draws as usize)
        .ok_or(SolveError::Draws(draws))?;
    while h.street() != target {
        if h.phase() == Phase::Betting {
            passive(h);
        } else {
            h.draw(0)?;
        }
    }
    Ok(())
}

/// Every discard mask that throws at most `max` cards, fewest first.
pub fn draw_masks(max: u8) -> Vec<u8> {
    let mut m: Vec<u8> = (0u8..16).filter(|m| m.count_ones() <= max as u32).collect();
    m.sort_by_key(|m| m.count_ones());
    m
}

impl Tree {
    pub fn new(h: Hand, max_draw: u8, max_bets: u8) -> Result<Self, SolveError> {
        let seats = seats(&h)?;
        if h.actor().is_none() {
            return Err(SolveError::NoDecision);
        }
        let dead = dead_money(&h) as f64;
        let mut t = Tree {
            nodes: vec![],
            shapes: vec![],
            hands: vec![],
            merged: None,
            max_draw,
            max_bets,
            seats,
            dead,
        };
        t.push(h);
        Ok(t)
    }

    /// Grow every line. Refused past two million nodes.
    pub fn grow_all(&mut self) -> Result<(), SolveError> {
        let mut n = 0;
        while n < self.nodes.len() {
            if let Node::Decide { children, .. } = &self.nodes[n] {
                for c in 0..children.len() {
                    self.child(n, c);
                }
                self.hands[n] = None;
            }
            if self.nodes.len() > 2_000_000 {
                return Err(SolveError::TreeTooLarge);
            }
            n += 1;
        }
        Ok(())
    }

    /// From now on, merge lines that reach the same [`Shape`], which holds what `memory` keeps. Before the tree grows.
    pub fn merge_lines(&mut self, memory: Memory) {
        let mut m = std::collections::HashMap::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if matches!(n, Node::Decide { .. }) {
                // Only the start is here, which has no past.
                m.entry(self.shapes[i]).or_insert(i);
            }
        }
        self.merged = Some((memory, m));
    }

    /// The decision that stands for this hand, in a merged tree.
    pub fn find(&self, h: &Hand) -> Option<usize> {
        let (memory, nodes) = self.merged.as_ref()?;
        nodes.get(&Shape::of(h, *memory)?).copied()
    }

    fn push(&mut self, h: Hand) -> usize {
        let player = usize::from(h.actor().unwrap() == self.seats[1]);
        let (bets, n) = if h.phase() == Phase::Drawing {
            (vec![], self.max_draw as usize + 1)
        } else {
            let mut b = h.legal_bets();
            if h.bets_made() >= self.max_bets {
                b.retain(|a| !matches!(a, BetAction::Bet | BetAction::Raise));
            }
            let n = b.len();
            (b, n)
        };
        let memory = self.merged.as_ref().map_or(Memory::default(), |m| m.0);
        let shape = Shape::with(&h, self.seats, memory).unwrap();
        if let Some((_, m)) = &mut self.merged {
            let k = *m.entry(shape).or_insert(self.nodes.len());
            if k != self.nodes.len() {
                return k;
            }
        }
        self.shapes.push(shape);
        self.nodes.push(Node::Decide {
            player,
            bets,
            children: vec![None; n],
        });
        self.hands.push(Some(h));
        self.nodes.len() - 1
    }

    /// Child `c` of decision `node`, grown if new.
    pub fn child(&mut self, node: usize, c: usize) -> usize {
        let Node::Decide { bets, children, .. } = &self.nodes[node] else {
            unreachable!()
        };
        if let Some(k) = children[c] {
            return k;
        }
        let bet = bets.get(c).copied();
        let go = |x: &mut Hand| match bet {
            Some(a) => x.bet(a).unwrap(),
            None => x.draw((1u8 << c) - 1).unwrap(),
        };
        let h = self.hands[node].as_ref().unwrap();
        let mut x = h.clone();
        go(&mut x);
        let k = if x.actor().is_some() {
            self.push(x)
        } else {
            let [s0, s1] = self.seats;
            let half = self.dead / 2.0;
            let pay = if x.phase() == Phase::Over {
                [x.payouts()[s0] as f64 - x.contrib(s0) as f64 - half; 3]
            } else {
                // With two players the matched chips change hands. Read from the chips,
                // because a final draw would replace any cards planted to probe the engine.
                let m = x.contrib(s0).min(x.contrib(s1)) as f64 + half;
                [-m, 0.0, m]
            };
            self.nodes.push(Node::End(pay));
            self.hands.push(None);
            self.shapes.push(Shape::default());
            self.nodes.len() - 1
        };
        if let Node::Decide { children, .. } = &mut self.nodes[node] {
            children[c] = Some(k);
        }
        k
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Setup;
    use theta_cards::badugi::parse_hand;

    fn check(t: &mut Tree, n: usize, h: &Hand, seen: &mut usize) {
        let Node::Decide { bets, children, .. } = t.nodes[n].clone() else {
            return;
        };
        for c in 0..children.len() {
            let go = |x: &mut Hand| {
                if bets.is_empty() {
                    x.draw((1 << c) - 1).unwrap()
                } else {
                    x.bet(bets[c]).unwrap()
                }
            };
            let k = t.child(n, c);
            let mut x = h.clone();
            go(&mut x);
            if let Node::End(pay) = t.nodes[k] {
                if !bets.is_empty() {
                    let net = |a: &str, b: &str| {
                        let mut y = h.clone();
                        y.set_hole(0, parse_hand(a).unwrap());
                        y.set_hole(1, parse_hand(b).unwrap());
                        go(&mut y);
                        y.payouts()[0] as f64 - y.contrib(0) as f64
                    };
                    let (hi, lo, tie) = ("As2h3d4c", "KsQhJdTc", "Ah2d3c4s");
                    assert_eq!(pay, [net(lo, hi), net(hi, tie), net(hi, lo)]);
                    *seen += 1;
                } else {
                    assert_eq!(pay[0], -pay[2]);
                    assert_eq!(pay[1], 0.0);
                }
            } else {
                check(t, k, &x, seen);
            }
        }
    }

    #[test]
    fn a_table_folded_to_two_matches_the_rules_engine() {
        fn walk(t: &mut Tree, n: usize, h: &Hand, seats: [usize; 2], dead: f64, seen: &mut usize) {
            let Node::Decide {
                player,
                bets,
                children,
            } = t.nodes[n].clone()
            else {
                return;
            };
            assert_eq!(h.actor(), Some(seats[player]));
            for c in 0..children.len() {
                let go = |x: &mut Hand| {
                    if bets.is_empty() {
                        x.draw((1 << c) - 1).unwrap()
                    } else {
                        x.bet(bets[c]).unwrap()
                    }
                };
                let k = t.child(n, c);
                let mut x = h.clone();
                go(&mut x);
                if let Node::End(pay) = t.nodes[k] {
                    if !bets.is_empty() {
                        let net = |a: &str, b: &str| {
                            let mut y = h.clone();
                            y.set_hole(seats[0], parse_hand(a).unwrap());
                            y.set_hole(seats[1], parse_hand(b).unwrap());
                            go(&mut y);
                            let r = seats.map(|s| y.payouts()[s] as f64 - y.contrib(s) as f64);
                            assert_eq!(r[0] + r[1], dead);
                            (r[0] - r[1]) / 2.0
                        };
                        let (hi, lo, tie) = ("As2h3d4c", "KsQhJdTc", "Ah2d3c4s");
                        assert_eq!([pay[0], pay[2]], [net(lo, hi), net(hi, lo)]);
                        assert!((pay[1] - net(hi, tie)).abs() <= 0.5);
                        *seen += 1;
                    }
                } else {
                    walk(t, k, &x, seats, dead, seen);
                }
            }
        }
        // Button on seat 0: seat 3 opens, everyone folds to the big blind in seat 2.
        let mut s = Setup::six_max(1);
        s.stacks = vec![45; 6];
        let mut h = Hand::start(s).unwrap();
        assert!(matches!(
            Tree::new(h.clone(), 1, 3),
            Err(SolveError::PlayersLeft { found: 6, want: 2 })
        ));
        h.bet(BetAction::Raise).unwrap();
        while seats(&h).is_err() {
            h.bet(BetAction::Fold).unwrap();
        }
        assert_eq!(seats(&h).unwrap(), [3, 2]);
        assert_eq!(dead_money(&h), 5);
        let mut t = Tree::new(h.clone(), 1, 3).unwrap();
        let mut seen = 0;
        walk(&mut t, 0, &h, [3, 2], 5.0, &mut seen);
        assert!(seen > 10);
    }

    #[test]
    fn payoffs_match_the_rules_engine() {
        for stack in [10, 25, 45] {
            let mut s = Setup::heads_up(1);
            s.stacks = vec![stack; 2];
            let h = Hand::start(s).unwrap();
            let mut t = Tree::new(h.clone(), 2, 3).unwrap();
            let mut seen = 0;
            check(&mut t, 0, &h, &mut seen);
            assert!(seen > 0 || stack == 10);
        }
    }
}
