//! Hands that reach a decision, dealt one after the other and played to the end by the solved strategies
//! ([`HandsFrom`]): what the decision is worth, and what happens after it, can be counted from them.
//!
//! As [`super::playout::SelfPlay`], which writes whole hands down, with two differences: the board may be given in part, and the sampled decision says which action was
//! taken. One [`HandsFrom`] serves many threads, each with its own [`Rng`] and [`Room`].

use theta_runtime::err;
use theta_runtime::error::Error;
use super::branch::{Branch, NoDeal, Stop};
use super::playout::{choose, play};
use super::ranges::{deal_board_around, RangeDealer, Subtree};
use super::{combos, Deal, McSolver, NodeKind, Rng};
use crate::betting::Action;
use crate::cards::CardSet;
use crate::hands::NUM_CLASSES;

enum Dealing {
    /// A decision before the flop: ranges by hand class.
    Classes(Branch),
    /// A decision after the flop: ranges by combo on the board.
    Ranges(RangeDealer),
}

/// The hands that reach one decision of a solved hand.
pub struct HandsFrom<'a> {
    solver: &'a McSolver,
    node: usize,
    dealing: Dealing,
    /// Given board cards, cumulative per street; empty without.
    boards: Vec<CardSet>,
    /// The decision's strategy per hand class (a decision before the flop) or per combo; `None` for a combo the board
    /// excludes.
    strategy: Vec<Option<Vec<f64>>>,
}

/// One hand, played from the decision to its end.
pub struct PlayedHand<'s> {
    /// Which action the decision took, by its place.
    pub action: usize,
    /// What the end is worth to each player.
    pub equity: &'s [f64],
    /// Every action of the hand, those before the decision too.
    pub line: &'s [Action],
}

/// The lists one thread deals into, hand after hand.
pub struct Room {
    hands: Vec<usize>,
    deal: Deal,
}

impl<'a> HandsFrom<'a> {
    /// `boards`: cumulative board cards `[0, flop, ..]`, required up to the
    /// decision's street and otherwise optional; a postflop calculation's
    /// own board when `None`. `buckets(street, player)` is asked for the
    /// bucket of every combo on a street of the board (-1 for none) when
    /// the decision is after the flop.
    ///
    /// As in HRC a decision that some player never reaches cannot be sampled.
    pub fn new(
        solver: &'a McSolver,
        node: usize,
        boards: Option<&[CardSet]>,
        buckets: &mut super::BucketsOf,
    ) -> Result<Self, Error> {
        let players = solver.setup.players();
        let decision = solver.find_decision(node)?;
        let boards = solver.board_for_hands(boards)?.unwrap_or_default();
        // `C_V_.m38_a`: "Select a valid board".
        if decision.street > 0 && boards.len() <= decision.street {
            return Err(err!(
                "the decision is on street {}: a board of at least {} cards is needed",
                decision.street,
                decision.street + 2
            ));
        }
        let unreachable = || err!("This line can't be reached, sampling is not available.");
        let (dealing, strategy) = if decision.street == 0 {
            let mut branch = solver
                .class_branch(node)
                .map_err(|_| unreachable())?;
            branch.check_fits(
                &[None],
                boards.last().copied().unwrap_or(0),
                &solver.seats(),
            )?;
            let strategy = (0..NUM_CLASSES)
                .map(|class| Some(decision.average(class)))
                .collect();
            (Dealing::Classes(branch), strategy)
        } else {
            let ranges = solver.ranges_to_deal(node, &boards, buckets, |_| unreachable())?;
            let mask = boards[decision.street];
            let dealer = RangeDealer::with_mask(
                Subtree {
                    boards: boards.clone(),
                    ranges,
                },
                players,
                mask,
            )
            .map_err(|_| unreachable())?;
            // `ReachRanges.m1741_a`: the strategy of every combo that has a bucket.
            let strategy = buckets(decision.street, decision.actor)?
                .iter()
                .map(|&bucket| (bucket >= 0).then(|| decision.average(bucket as usize)))
                .collect();
            (Dealing::Ranges(dealer), strategy)
        };
        Ok(HandsFrom {
            solver,
            node,
            dealing,
            boards,
            strategy,
        })
    }

    /// `stop` is asked while hands that fit together are looked for ([`Branch::stop_when`]).
    pub fn stop_when(&mut self, stop: Stop) {
        if let Dealing::Classes(branch) = &mut self.dealing {
            branch.stop_when(stop);
        }
    }

    /// The decision.
    pub fn node(&self) -> usize {
        self.node
    }

    /// The given board cards, cumulative per street; empty without.
    pub fn boards(&self) -> &[CardSet] {
        &self.boards
    }

    /// Room for one thread.
    pub fn room(&self) -> Room {
        let players = self.solver.setup.players();
        let list = || Vec::with_capacity(players + 16);
        Room {
            hands: vec![0; players],
            deal: Deal {
                buckets: [Some(list()), None, None, None],
                hands: list(),
                boards: [0; 4],
                strength: Vec::new(),
                runouts: None,
            },
        }
    }

    /// Deals one hand and plays it to the end. `None`: stopped while it looked for a deal ([`Self::stop_when`]).
    pub fn play(&self, rng: &mut Rng, room: &mut Room) -> Result<Option<PlayedHand<'a>>, Error> {
        let solver = self.solver;
        let decision = solver.nodes[self.node].decision().expect("a decision");
        let table = combos();
        // One deal, filled anew for every hand: its lists keep their memory.
        let Room { hands, deal } = room;
        let boards = match &self.dealing {
            Dealing::Classes(branch) => {
                let used =
                    match McSolver::deal_branch_hands(branch, &branch.dealings[0], rng, hands) {
                        Ok(used) => used,
                        Err(NoDeal::Stopped) => return Ok(None),
                        Err(never @ NoDeal::NeverFits) => return Err(never.into()),
                    };
                // `lu.a(rng, long[], long)` without a board; the same draws as around an empty one.
                deal_board_around(rng, used, &self.boards)
            }
            Dealing::Ranges(dealer) => dealer.deal(rng, hands),
        };
        let mut classes = deal.buckets[0].take().unwrap_or_default();
        classes.clear();
        classes.extend(hands.iter().map(|&hand| table.class[hand] as usize));
        let key = if decision.street == 0 {
            classes[decision.actor]
        } else {
            hands[decision.actor]
        };
        let strategy = self.strategy[key]
            .as_ref()
            .ok_or_else(|| err!("a hand without a bucket was dealt (HRC fails here too)"))?;
        let action = choose(strategy, rng.next_double());
        deal.buckets = [Some(classes), None, None, None];
        deal.hands.clone_from(hands);
        deal.boards = boards;
        deal.strength.clear();
        let end_index = play(solver, rng, deal, decision.children[action]);
        let NodeKind::End(end) = &solver.nodes[end_index].kind else {
            unreachable!()
        };
        let outcome = deal.outcome(end);
        Ok(Some(PlayedHand {
            action,
            equity: end.equity(outcome),
            line: &solver.nodes[end_index].path,
        }))
    }
}
