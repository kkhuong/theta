//! A river for the walk of many groups (`group_walk`): the street is planned once, then each group is valued on its own.
//!
//! On a river a group of the other player's hands (one hand, or a hand with its suit twins) tells our hands apart only by which
//! of its hands they beat and which they share a card with. So with our hands in the order of their strength, the end of a
//! hand is worth a few numbers ([`Meeting`]s), not one number a hand, and so is every play that ends without another decision of
//! ours. Our strategy is what parts hands of one meeting: from there on a value is a number a hand ([`Worth::Hands`]).
//!
//! [`Plan`] is what all groups share: both players' strategies, ours with the best replies to his whole range in it where they
//! are asked for.
//!
//! **Same answers.** Every number is what `street/measure.rs` gets for the group alone, to the bit: the same f64 sums at the
//! ends, the same f32 products and sums in the same order; only which hands are computed together differs. A hand that meets
//! the board is worth 0.

use super::group_walk::{play_best, Cols, Walk, Whole};
use super::{average_of, br_walk, marginal_scale, Buf, Measure, Pay};
use crate::solver::Tables;
use crate::tree::{Node, Showdown};
use std::cmp::Ordering;

/// A river street as all groups see it.
enum Plan {
    /// A fold: the worth of each of his hands that we can meet.
    Fold(f64),
    /// A showdown: what a hand of his adds if we beat it, if we lose to it, and in any case.
    Showdown { beaten: f64, lost: f64, any: f64 },
    /// We act: our strategy (`actions x hands`, the hands by strength).
    Ours { strategy: Buf, after: Vec<Plan> },
    /// He acts: his strategy (`actions x hands`).
    His { strategy: Buf, after: Vec<Plan> },
}

/// How a hand of ours stands to a hand of his.
#[derive(Clone, Copy, PartialEq)]
enum Against {
    SharesCard,
    Beats,
    Ties,
    Loses,
}

/// Our hands on this board, and the weights of folded players' cards (marginal bunching) where there are any.
struct Ours<'a> {
    /// The hands off the board, weakest first.
    by_strength: &'a [u32],
    /// The strength of each of them, in that order.
    strengths: Vec<u32>,
    /// Where a hand stands in that order; `u32::MAX` on the board.
    place: Vec<u32>,
    bunching: Option<Weights<'a>>,
}

/// The marginal bunching weights on this board.
struct Weights<'a> {
    board: f64,
    /// Of our hands, by strength.
    ours: Vec<f32>,
    his: &'a [f32],
}

/// A group of his hands on this board, and our hands by how they stand to it. (One of these is filled for each group in turn.)
#[derive(Default)]
struct Group {
    /// His hands that get here, and their places among the members of all groups.
    hands: Vec<(usize, usize)>,
    /// The ways our hands stand to the group: one [`Against`] for each of its hands, one way after the other. The last way:
    /// every hand of the group shares a card.
    meetings: Vec<Against>,
    /// Stretches of our hands by strength (from, to, way) that share no card with the group. (Hands of `apart` stand between them.)
    stretches: Vec<(usize, usize, usize)>,
    /// Hands that share a card with some of the group but not with all of it: (place by strength, way). One more entry, the last, stands for
    /// all that share a card with every hand of it.
    apart: Vec<(usize, usize)>,
}

/// What the numbers of a node's worth against one group stand for.
#[derive(Clone, Copy, PartialEq)]
enum Worth {
    /// The ways a hand can stand to the group.
    Ways,
    /// The hands by strength, then those of [`Group::apart`] (whose places in the first part hold nothing).
    Hands,
}

impl Walk<'_> {
    /// [`Walk::walk`] at a decision or a showdown of the river.
    pub(super) fn river(
        &self,
        node: &Node,
        reach: &[f32],
        whole: Option<Whole>,
        pay: Pay<'_>,
        out: &mut [f32],
    ) {
        let (tables, our_count) = (self.g, self.g.hands[self.trav].len());
        let (groups, all) = out.split_at_mut(self.cols.len() * our_count);
        let Some(table) = showdown_below(node) else {
            unreachable!("a river without a showdown")
        };
        let ours = Ours::on(self, table, pay);
        let plan = self.plan(node, &ours, whole, pay, all);
        if ours.by_strength.is_empty() {
            return groups.fill(0.0);
        }
        let mut group = Group::default();
        let mut scratch: Vec<f32> = Vec::new();
        for (at, out) in groups.chunks_exact_mut(our_count).enumerate() {
            let (from, to) = self.cols.place(at);
            group.meet(self.cols, from..to, reach, &ours, table, self.trav, tables);
            let size = group.size(&ours);
            scratch.resize(
                group.hands.len() + plan.depth() * (size + group.hands.len()),
                0.0,
            );
            let (coming, rest) = scratch.split_at_mut(group.hands.len());
            coming
                .iter_mut()
                .zip(&group.hands)
                .for_each(|(weight, &(_, place))| *weight = reach[place]);
            let (worth, rest) = rest.split_at_mut(size);
            let of = group.worth(&plan, &ours, coming, worth, rest);
            group.write(self, &ours, of, worth, out);
        }
    }

    /// The plan of what is below `node`; with `whole`, `worth` gets what our best reply to all his hands is worth.
    fn plan(
        &self,
        node: &Node,
        ours: &Ours,
        whole: Option<Whole>,
        pay: Pay<'_>,
        worth: &mut [f32],
    ) -> Plan {
        let Walk {
            g: tables,
            trav,
            apart,
            ..
        } = *self;
        let our_count = tables.hands[trav].len();
        match node {
            Node::Fold { .. } | Node::Showdown { .. } => {
                if let Some(range) = whole {
                    br_walk(
                        tables,
                        node,
                        trav,
                        range.reach,
                        pay,
                        Measure { avg: false, apart },
                        worth,
                    );
                }
                match node {
                    Node::Fold {
                        folder,
                        pot,
                        invested,
                        ..
                    } => Plan::Fold(pay.fold(trav, *folder, *pot, *invested)),
                    Node::Showdown { pot, invested, .. } => {
                        let (beaten, lost, any) = pay.showdown(trav, *pot, *invested);
                        Plan::Showdown { beaten, lost, any }
                    }
                    _ => unreachable!("a fold or a showdown"),
                }
            }
            Node::Action(decision) => {
                let (actions, size) = (decision.children.len(), worth.len());
                let acting = tables.hands[decision.player].len();
                let mut strategy = Buf::new(actions * acting);
                average_of(decision, acting, &mut strategy);
                let his_reach = whole.filter(|_| decision.player != trav).map(|range| {
                    let mut after = Buf::new(actions * acting);
                    crate::street::come_after(range.reach, &strategy, &mut after);
                    after
                });
                let mut rows = Buf::new(actions * size);
                let after = decision
                    .children
                    .iter()
                    .enumerate()
                    .map(|(action, child)| {
                        let whole = whole.map(|range| {
                            his_reach.as_ref().map_or(range, |after| Whole {
                                reach: &after[action * acting..(action + 1) * acting],
                                ..range
                            })
                        });
                        self.plan(
                            child,
                            ours,
                            whole,
                            pay,
                            &mut rows[action * size..(action + 1) * size],
                        )
                    })
                    .collect();
                if decision.player != trav {
                    if whole.is_some() {
                        add_up(rows.chunks_exact(our_count), worth);
                    }
                    return Plan::His { strategy, after };
                }
                if let Some(range) = whole {
                    let solved = Buf::copy_of(&strategy);
                    play_best(
                        decision,
                        |action| &rows[action * our_count..(action + 1) * our_count],
                        &mut strategy,
                    );
                    // All his hands are met by the best reply, whoever plays on as solved.
                    worth.fill(0.0);
                    for (row, play) in rows
                        .chunks_exact(our_count)
                        .zip(strategy.chunks_exact(our_count))
                    {
                        add_played(worth, row, play);
                    }
                    for hand in (0..our_count).filter(|&hand| range.own[hand]) {
                        (0..actions).for_each(|action| {
                            strategy[action * our_count + hand] = solved[action * our_count + hand]
                        });
                    }
                }
                let mut by_strength = Buf::new(actions * ours.by_strength.len());
                for (sorted, row) in by_strength
                    .chunks_exact_mut(ours.by_strength.len().max(1))
                    .zip(strategy.chunks_exact(our_count))
                {
                    sorted
                        .iter_mut()
                        .zip(ours.by_strength)
                        .for_each(|(share, &hand)| *share = row[hand as usize]);
                }
                Plan::Ours {
                    strategy: by_strength,
                    after,
                }
            }
            Node::Chance(_) => unreachable!("no card comes after the river"),
        }
    }
}

impl Plan {
    /// How many decisions and ends follow one another at most.
    fn depth(&self) -> usize {
        match self {
            Plan::Fold(_) | Plan::Showdown { .. } => 1,
            Plan::Ours { after, .. } | Plan::His { after, .. } => {
                1 + after.iter().map(Plan::depth).max().unwrap_or(0)
            }
        }
    }
}

/// The showdown table of a river: that of any showdown below `node`.
fn showdown_below(node: &Node) -> Option<&Showdown> {
    match node {
        Node::Showdown { table, .. } => Some(table),
        Node::Action(decision) => decision.children.iter().find_map(showdown_below),
        _ => None,
    }
}

/// The cards of the other player's hand `his`, as a mask.
fn cards_of(tables: &Tables, trav: usize, his: usize) -> u64 {
    let (first, second) = tables.hands[1 - trav][his];
    1 << first | 1 << second
}

/// The hands of `trav` that share a card with the other player's hand `his` (one that shares both, twice).
fn sharing(tables: &Tables, trav: usize, his: usize) -> impl Iterator<Item = &u32> {
    let (first, second) = tables.hands[1 - trav][his];
    [first, second]
        .into_iter()
        .flat_map(move |card| &tables.card_hands[trav][card as usize])
}

/// `out += worth x play`, hand by hand.
fn add_played(out: &mut [f32], worth: &[f32], play: &[f32]) {
    for ((sum_here, &value_here), &share) in out.iter_mut().zip(worth).zip(play) {
        *sum_here += value_here * share;
    }
}

/// The sum of `rows`, added one after the other to the first.
fn add_up<'r>(mut rows: impl Iterator<Item = &'r [f32]>, out: &mut [f32]) {
    if let Some(first) = rows.next() {
        out.copy_from_slice(first);
    }
    for row in rows {
        out.iter_mut()
            .zip(row)
            .for_each(|(sum_here, &value_here)| *sum_here += value_here);
    }
}

impl<'a> Ours<'a> {
    fn on(walk: &Walk<'a>, table: &'a Showdown, pay: Pay<'_>) -> Ours<'a> {
        let (tables, trav) = (walk.g, walk.trav);
        let by_strength = &table.order[trav][..];
        let mut place = vec![u32::MAX; tables.hands[trav].len()];
        for (at, &hand) in by_strength.iter().enumerate() {
            place[hand as usize] = at as u32;
        }
        let strengths = by_strength
            .iter()
            .map(|&hand| table.strength[trav][hand as usize])
            .collect();
        let bunching = tables
            .bunching
            .as_deref()
            .and_then(|weights| weights.at(pay.board).marginal())
            .map(|(board, by_hand)| Weights {
                board,
                ours: by_strength
                    .iter()
                    .map(|&hand| by_hand[trav][hand as usize])
                    .collect(),
                his: &by_hand[1 - trav],
            });
        Ours {
            by_strength,
            strengths,
            place,
            bunching,
        }
    }
}

impl Group {
    /// Becomes the group of the members `members` on this board; `reach` of all members.
    #[allow(clippy::too_many_arguments)]
    fn meet(
        &mut self,
        cols: &Cols,
        members: std::ops::Range<usize>,
        reach: &[f32],
        ours: &Ours,
        table: &Showdown,
        trav: usize,
        tables: &Tables,
    ) {
        let Group {
            hands,
            meetings,
            stretches,
            apart,
        } = self;
        hands.clear();
        meetings.clear();
        stretches.clear();
        apart.clear();
        // (A hand without reach adds nothing anywhere.)
        hands.extend(
            members
                .filter(|&place| reach[place] != 0.0)
                .map(|place| (cols.hand(place), place)),
        );
        if hands.is_empty() {
            return;
        }
        let strength_of = |hand: usize| table.strength[1 - trav][hand];
        let stands = |strength: u32, hand: usize| match strength.cmp(&strength_of(hand)) {
            Ordering::Greater => Against::Beats,
            Ordering::Equal => Against::Ties,
            Ordering::Less => Against::Loses,
        };
        // Our hands between two strengths of his stand to all his hands alike.
        let mut from = 0;
        while from < ours.strengths.len() {
            let strength = ours.strengths[from];
            let his = || hands.iter().map(|&(hand, _)| strength_of(hand));
            let next = his()
                .filter(|&his_strength| his_strength > strength)
                .min()
                .unwrap_or(u32::MAX);
            let below = if his().any(|his_strength| his_strength == strength) {
                strength + 1
            } else {
                next
            };
            let to = from + ours.strengths[from..].partition_point(|&strength| strength < below);
            stretches.push((from, to, stretches.len()));
            meetings.extend(hands.iter().map(|&(hand, _)| stands(strength, hand)));
            from = to;
        }
        let shares = |hand: u32, his: usize| {
            cols.cards_of_ours(hand as usize) & cards_of(tables, trav, his) != 0
        };
        // (Hands that share a card with a lone hand share one with all the group.)
        for (at, &(his, _)) in hands.iter().enumerate().filter(|_| hands.len() > 1) {
            for &hand in sharing(tables, trav, his) {
                let place = ours.place[hand as usize];
                // (Here already, by an earlier hand of the group or by the other card.)
                let here = || {
                    hands[..at].iter().any(|&(before, _)| shares(hand, before))
                        || apart.iter().any(|&(other, _)| other == place as usize)
                };
                if place == u32::MAX || here() || hands.iter().all(|&(his, _)| shares(hand, his)) {
                    continue;
                }
                let strength = ours.strengths[place as usize];
                let (new, one) = (meetings.len(), hands.len());
                meetings.extend(hands.iter().map(|&(his, _)| {
                    if shares(hand, his) {
                        Against::SharesCard
                    } else {
                        stands(strength, his)
                    }
                }));
                let (known, way) = meetings.split_at(new);
                let same = known.chunks_exact(one).position(|known| known == way);
                if same.is_some() {
                    meetings.truncate(new);
                }
                apart.push((place as usize, same.unwrap_or(new / one)));
            }
        }
        apart.push((0, meetings.len() / hands.len()));
        meetings.extend(hands.iter().map(|_| Against::SharesCard));
    }

    /// The most numbers a node's worth has.
    fn size(&self, ours: &Ours) -> usize {
        self.meetings
            .len()
            .max(ours.by_strength.len() + self.apart.len())
    }

    /// What `plan` is worth against the group, its hands coming with `reach`: into `worth`. `scratch`: a worth and a reach for each step below.
    fn worth(
        &self,
        plan: &Plan,
        ours: &Ours,
        reach: &[f32],
        worth: &mut [f32],
        scratch: &mut [f32],
    ) -> Worth {
        if !reach.iter().any(|&weight| weight != 0.0) {
            worth.fill(0.0);
            return Worth::Ways;
        }
        let count = ours.by_strength.len();
        match plan {
            Plan::Fold(each) => self.end(ours, reach, |met, _, _| each * met, worth),
            Plan::Showdown { beaten, lost, any } => self.end(
                ours,
                reach,
                |met, weaker, stronger| beaten * weaker + lost * stronger + any * met,
                worth,
            ),
            Plan::His { strategy, after } => {
                let (coming, rest) = scratch.split_at_mut(reach.len());
                let (next, rest) = rest.split_at_mut(worth.len());
                let mut of = None;
                for (play, plan) in strategy
                    .chunks_exact(strategy.len() / after.len())
                    .zip(after)
                {
                    for ((weight, &(hand, _)), &before) in
                        coming.iter_mut().zip(&self.hands).zip(reach)
                    {
                        *weight = play[hand];
                        *weight *= before;
                    }
                    of = Some(match of {
                        None => self.worth(plan, ours, coming, worth, rest),
                        Some(of) => {
                            let more = self.worth(plan, ours, coming, next, rest);
                            self.add(of, worth, more, next, count)
                        }
                    });
                }
                of.expect("a decision has actions")
            }
            Plan::Ours { strategy, after } => {
                let (next, rest) = scratch.split_at_mut(worth.len());
                worth.fill(0.0);
                let (by_strength, apart) = worth.split_at_mut(count);
                for (play, plan) in strategy.chunks_exact(count).zip(after) {
                    match self.worth(plan, ours, reach, next, rest) {
                        Worth::Ways => {
                            for &(from, to, way) in &self.stretches {
                                let value_here = next[way];
                                by_strength[from..to]
                                    .iter_mut()
                                    .zip(&play[from..to])
                                    .for_each(|(sum_here, &share)| *sum_here += value_here * share);
                            }
                            apart.iter_mut().zip(&self.apart).for_each(
                                |(sum_here, &(place, way))| *sum_here += next[way] * play[place],
                            );
                        }
                        Worth::Hands => {
                            add_played(by_strength, next, play);
                            apart
                                .iter_mut()
                                .zip(&next[count..])
                                .zip(&self.apart)
                                .for_each(|((sum_here, &value_here), &(place, _))| {
                                    *sum_here += value_here * play[place]
                                });
                        }
                    }
                }
                Worth::Hands
            }
        }
    }

    /// An end of the hand: `value` of the reach we meet, and of that the weaker and the stronger hands'.
    fn end(
        &self,
        ours: &Ours,
        reach: &[f32],
        value: impl Fn(f64, f64, f64) -> f64,
        worth: &mut [f32],
    ) -> Worth {
        for (out, way) in worth
            .iter_mut()
            .zip(self.meetings.chunks_exact(reach.len()))
        {
            let (mut met, mut weaker, mut stronger) = (0.0f64, 0.0f64, 0.0f64);
            for ((&weight, &(hand, _)), &against) in reach.iter().zip(&self.hands).zip(way) {
                let weight = ours
                    .bunching
                    .as_ref()
                    .map_or(weight, |weights| weight * weights.his[hand])
                    as f64;
                met += if against == Against::SharesCard {
                    0.0
                } else {
                    weight
                };
                weaker += if against == Against::Beats {
                    weight
                } else {
                    0.0
                };
                stronger += if against == Against::Loses {
                    weight
                } else {
                    0.0
                };
            }
            *out = value(met, weaker, stronger) as f32;
        }
        let Some(weights) = &ours.bunching else {
            return Worth::Ways;
        };
        // The cards of those who folded weigh each of our hands on its own.
        self.hand_by_hand(worth, ours.by_strength.len());
        let (by_strength, apart) = worth.split_at_mut(ours.by_strength.len());
        marginal_scale(by_strength, weights.board, &weights.ours);
        for (sum_here, &(place, _)) in apart.iter_mut().zip(&self.apart) {
            marginal_scale(
                std::slice::from_mut(sum_here),
                weights.board,
                &weights.ours[place..=place],
            );
        }
        Worth::Hands
    }

    /// A worth by the ways, made one by the `count` hands.
    fn hand_by_hand(&self, worth: &mut [f32], count: usize) {
        let ways = Buf::copy_of(&worth[..self.meetings.len() / self.hands.len()]);
        self.stretches
            .iter()
            .for_each(|&(from, to, way)| worth[from..to].fill(ways[way]));
        worth[count..]
            .iter_mut()
            .zip(&self.apart)
            .for_each(|(sum_here, &(_, way))| *sum_here = ways[way]);
    }

    /// `worth += more`, what the numbers of each stand for given; says what the sum's do.
    fn add(
        &self,
        of: Worth,
        worth: &mut [f32],
        more_of: Worth,
        more: &mut [f32],
        count: usize,
    ) -> Worth {
        let (by_way, by_hand) = match (of, more_of) {
            (Worth::Ways, Worth::Hands) => (&*worth, &mut *more),
            (Worth::Hands, Worth::Ways) => (&*more, &mut *worth),
            _ => {
                let numbers = if of == Worth::Ways {
                    self.meetings.len() / self.hands.len()
                } else {
                    count + self.apart.len()
                };
                let (worth, more) = (&mut worth[..numbers], &more[..numbers]);
                worth
                    .iter_mut()
                    .zip(more.iter())
                    .for_each(|(sum_here, &value_here)| *sum_here += value_here);
                return of;
            }
        };
        for &(from, to, way) in &self.stretches {
            let value_here = by_way[way];
            by_hand[from..to]
                .iter_mut()
                .for_each(|sum_here| *sum_here += value_here);
        }
        by_hand[count..]
            .iter_mut()
            .zip(&self.apart)
            .for_each(|(sum_here, &(_, way))| *sum_here += by_way[way]);
        if of == Worth::Ways {
            worth.copy_from_slice(more);
        }
        Worth::Hands
    }

    /// `worth` into `out`, a number for each of our hands in the tree's order.
    fn write(&self, walk: &Walk, ours: &Ours, of: Worth, worth: &mut [f32], out: &mut [f32]) {
        out.fill(0.0);
        let Some((_, apart)) = self.apart.split_last() else {
            return;
        };
        let count = ours.by_strength.len();
        if of == Worth::Ways {
            self.hand_by_hand(worth, count);
        }
        ours.by_strength
            .iter()
            .zip(&*worth)
            .for_each(|(&hand, &value_here)| out[hand as usize] = value_here);
        apart
            .iter()
            .zip(&worth[count..])
            .for_each(|(&(place, _), &value_here)| {
                out[ours.by_strength[place] as usize] = value_here
            });
        let (first, others) = (self.hands[0].0, &self.hands[1..]);
        for &hand in sharing(walk.g, walk.trav, first) {
            let cards = walk.cols.cards_of_ours(hand as usize);
            if ours.place[hand as usize] != u32::MAX
                && others
                    .iter()
                    .all(|&(his, _)| cards & cards_of(walk.g, walk.trav, his) != 0)
            {
                out[hand as usize] = worth[count + apart.len()];
            }
        }
    }
}
