//! A decision of a solved game, opened to ask what its actions are worth against parts of the other player's range.
//!
//! [`Game::node_best_response`] and the node EVs say what an action is worth to a hand against everything the other player
//! can hold. [`OpenDecision::values`] says it against one group of his hands at a time: after these actions, by this way of
//! playing on ([`PlaysOn`]). With both strategies fixed a hand's value is linear in the other player's reach, so the values
//! against groups that make up his range add up to the value against all of it, later streets included; nothing is estimated.
//!
//! [`OpenDecision::smallest_groups`] are the groups to start from: one hand each, or on a suit-reduced tree a hand with its
//! suit twins, which the tree cannot tell apart. Many groups are walked at once (`fast::group_walk`).
//!
//! **Which hand is which.** Every list here is in the order of the tree's hands at the decision. Below a card that a
//! reduced tree holds only as its suit twin those are not the game's (`PathNode::perm`): [`OpenDecision::place`] says where
//! a hand of the game stands.

use super::fast::{self, group_walk, group_walk::Whole};
use super::{permute_in, Game, Node};
use crate::bunching::BunchingMethod;
use crate::cards::Card;
use crate::street::measure::Worth;
use crate::tree::{live_pairs, Action, ActionNode};
use rayon::prelude::*;
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::interrupt;

/// How the player plays on after the actions asked about.
#[derive(Clone, Copy)]
pub enum PlaysOn<'a> {
    /// By the average strategy.
    AsSolved,
    /// By the best reply to the other player's whole range there, the same against each group, so that the groups still add
    /// up. The hands marked here play on as solved ([`OpenDecision::plays_on_well`] gives such a list).
    Best { as_solved: &'a [bool] },
}

/// See the head of this module.
pub struct OpenDecision<'g> {
    game: &'g Game,
    node: &'g ActionNode,
    place: Option<[Vec<u32>; 2]>,
    /// Who acts: 0 out of position, 1 in position.
    pub player: usize,
    /// The cards on the board, by the suits of the tree's hands.
    pub board: Vec<Card>,
    /// How often each hand of each player gets here by his own play.
    pub reach: [Vec<f32>; 2],
    /// How often each hand of the player takes each action: `actions x hands`.
    pub strategy: Vec<f32>,
    /// How much of the other player's range each hand of the player meets (the cards they share taken out, the cards of
    /// those who folded counted): divide a value by it to have it per hand dealt.
    pub met: Vec<f64>,
}

impl Game {
    /// Opens the decision at `path`.
    pub fn open_decision(&self, path: &str) -> Result<OpenDecision<'_>, Error> {
        let at = self.walk_path(path)?;
        let Node::Action(node) = at.node else {
            return Err("nobody acts here".into());
        };
        let player = node.player;
        // Into the tree's hands (below a card the isomorphic build left out, hands relabelled).
        let reach = [0, 1].map(|who| match &at.perm {
            Some(place) => permute_in(&at.reach[who], &place[who]),
            None => at.reach[who].clone(),
        });
        let board: Vec<Card> = at.board.iter().map(|&c| at.map[c as usize]).collect();
        let met = self.match_weights(player, &reach[1 - player], &board);
        let strategy = self.average_at(node);
        Ok(OpenDecision {
            game: self,
            node,
            place: at.perm,
            player,
            board,
            reach,
            strategy,
            met,
        })
    }

    /// The average strategy of a decision.
    fn average_at(&self, a: &ActionNode) -> Vec<f32> {
        let hands = self.t.hands[a.player].len();
        let mut average = vec![0f32; a.actions.len() * hands];
        fast::average_of(a, hands, &mut average);
        average
    }
}

impl<'g> OpenDecision<'g> {
    /// The hands of `who`.
    pub fn hands(&self, who: usize) -> &'g [(Card, Card)] {
        &self.game.t.hands[who]
    }

    /// Where the game's hand `hand` of `who` stands in the lists here.
    pub fn place(&self, who: usize, hand: usize) -> usize {
        self.place
            .as_ref()
            .map_or(hand, |place| place[who][hand] as usize)
    }

    /// Who acts after the actions `after` (by their places, from this decision on), and what he can do; None: the betting of
    /// the street or the hand is over. Refused, here and below: actions that the tree does not have.
    pub fn next(&self, after: &[usize]) -> Result<Option<(usize, &'g [Action])>, Error> {
        Ok(match self.follow(after)?.0 {
            Node::Action(a) => Some((a.player, &a.actions)),
            _ => None,
        })
    }

    /// The actions here.
    pub fn actions(&self) -> &'g [Action] {
        &self.node.actions
    }

    /// The average strategy of the decision after `after` (`actions x hands`), where there is one.
    pub fn strategy_after(&self, after: &[usize]) -> Result<Option<Vec<f32>>, Error> {
        Ok(match self.follow(after)?.0 {
            Node::Action(a) => Some(self.game.average_at(a)),
            _ => None,
        })
    }

    /// What the pot at the start of the tree is worth to the player, in the units of the values.
    pub fn pot_worth(&self) -> f64 {
        let game = self.game;
        game.payoff
            .as_deref()
            .map_or(game.cfg.pot, |pays| pays.swing(self.player).abs())
    }

    /// The other player's hands that get here, each alone or with the suit twins the tree keeps together here. Twins only under the swaps
    /// this decision keeps (`tree::live_pairs`): below a turn that broke one, the two hands are different hands (on
    /// JsJd4c 3s, AsTs has a flush draw and AdTd nothing; results/why_hands_check_2026-12-23).
    pub fn smallest_groups(&self) -> Vec<Vec<usize>> {
        fn first_of(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        let (t, other) = (&self.game.t, 1 - self.player);
        let reach = &self.reach[other];
        let mut parent: Vec<usize> = (0..reach.len()).collect();
        if self.game.reduced || t.fast_iso {
            let holds = live_pairs(&self.board[t.root_cards..], &t.sym);
            for swap in (0..holds.len())
                .filter(|&pair| holds[pair])
                .filter_map(|pair| t.suit_perm[other][pair].as_ref())
            {
                for (hand, &twin) in swap.iter().enumerate() {
                    let (x, y) = (
                        first_of(&mut parent, hand),
                        first_of(&mut parent, twin as usize),
                    );
                    parent[x.max(y)] = x.min(y);
                }
            }
        }
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut group_of = vec![usize::MAX; reach.len()];
        for hand in (0..reach.len()).filter(|&hand| reach[hand] > 0.0) {
            let first = first_of(&mut parent, hand);
            if group_of[first] == usize::MAX {
                group_of[first] = groups.len();
                groups.push(Vec::new());
            }
            groups[group_of[first]].push(hand);
        }
        groups
    }

    /// Whether [`PlaysOn::Best`] can be asked for: not with the bunching weights that only the walk of one group at a time
    /// knows (every method but the marginal one). There [`Self::values`] refuses it.
    pub fn knows_best_play(&self) -> bool {
        let bunching = self.game.t.bunching.as_deref();
        bunching.is_none_or(|b| b.method == BunchingMethod::Marginal)
    }

    /// What each hand of the player is worth after the actions `after` (by their places, from this decision on, the other
    /// player's among them) against each of `groups` of the other player's hands: a list of values per group. A value counts
    /// the group by its reach, his actions in `after` included; over [`Self::met`] it is in the solver's units per hand dealt.
    /// A hand that meets the board has no value.
    ///
    /// The longest work here (on a flop seconds): it ends with [`interrupt::STOPPED`] soon after this thread's watch is told to stop.
    pub fn values(
        &self,
        after: &[usize],
        groups: &[Vec<usize>],
        plays_on: PlaysOn<'_>,
    ) -> Result<Vec<Vec<f32>>, Error> {
        if !self.knows_best_play() {
            return match plays_on {
                PlaysOn::AsSolved => self.values_group_by_group(after, groups),
                PlaysOn::Best { .. } => Err("the best play against a part of the range is not known with these bunching weights, only with the marginal ones".into()),
            };
        }
        let (game, player) = (self.game, self.player);
        let (node, reach) = self.follow(after)?;
        let hands = self.hands(player).len();
        let pay = game.pay_at(&self.board);
        let whole = match plays_on {
            PlaysOn::AsSolved => None,
            PlaysOn::Best { as_solved } => Some(Whole {
                reach: &reach,
                own: as_solved,
            }),
        };
        let masks = group_walk::masks(&game.t, player);
        let given_up = interrupt::asker();
        let values = groups
            .par_chunks(group_walk::MAX_COLS)
            .flat_map_iter(|batch| {
                let mut offsets = vec![0usize];
                let mut members: Vec<u32> = Vec::new();
                for group in batch {
                    members.extend(group.iter().map(|&hand| hand as u32));
                    offsets.push(members.len());
                }
                let group_reach: Vec<f32> =
                    members.iter().map(|&hand| reach[hand as usize]).collect();
                let columns = group_walk::Cols::new(&game.t, player, members, &offsets, &masks);
                let mut out = vec![0f32; (batch.len() + usize::from(whole.is_some())) * hands];
                let walk = group_walk::Walk {
                    g: &game.t,
                    trav: player,
                    cols: &columns,
                    apart: &game.apart,
                    given_up: &given_up,
                };
                walk.walk(node, &group_reach, whole, pay, &mut out);
                out.chunks_exact(hands)
                    .take(batch.len())
                    .map(<[f32]>::to_vec)
                    .collect::<Vec<_>>()
            })
            .collect();
        interrupt::check()?;
        Ok(values)
    }

    /// [`Self::values`] by the average strategy, with a walk of the tree for each group: the plain way, which knows every
    /// kind of bunching weights. The same numbers, to the bit (`many_groups_a_walk_give_the_numbers_of_one`).
    pub(crate) fn values_group_by_group(
        &self,
        after: &[usize],
        groups: &[Vec<usize>],
    ) -> Result<Vec<Vec<f32>>, Error> {
        let (node, reach) = self.follow(after)?;
        let given_up = interrupt::asker();
        let values = groups
            .par_iter()
            .map(|group| {
                let mut only = vec![0f32; reach.len()];
                if !given_up() {
                    group.iter().for_each(|&hand| only[hand] = reach[hand]);
                }
                self.values_against(node, &only, [Worth::Played])
            })
            .collect();
        interrupt::check()?;
        Ok(values)
    }

    /// Per hand of the player, whether after the action `action` its own play from there on loses no more than `may_lose`
    /// (per hand dealt) against the best reply to the other player's whole range. Suit twins alike: the walks read one from the other.
    pub fn plays_on_well(&self, action: usize, may_lose: f64) -> Result<Vec<bool>, Error> {
        let (node, reach) = self.follow(&[action])?;
        let values = self.values_against(node, &reach, [Worth::Played, Worth::Best]);
        let (own, best) = values.split_at(self.met.len());
        let mut well: Vec<bool> = own
            .iter()
            .zip(best)
            .zip(&self.met)
            .map(|((own, best), met)| (best - own) as f64 <= may_lose * met)
            .collect();
        super::decisions::twin_class(&self.game.t, self.player, &self.board).all_or_none(&mut well);
        Ok(well)
    }

    /// The player's values at `node` against `reach`, one list after the other for each way of playing on.
    fn values_against<const K: usize>(
        &self,
        node: &Node,
        reach: &[f32],
        plays_on: [Worth; K],
    ) -> Vec<f32> {
        let game = self.game;
        let mut values = vec![0f32; K * self.hands(self.player).len()];
        fast::measure(
            &game.t,
            node,
            self.player,
            reach,
            game.pay_at(&self.board),
            &game.apart,
            plays_on,
            &mut values,
        );
        values
    }

    /// The node after the actions `after`, and the other player's reach there.
    fn follow(&self, after: &[usize]) -> Result<(&'g Node, Vec<f32>), Error> {
        let other = 1 - self.player;
        let mut reach = self.reach[other].clone();
        let (mut at, mut node) = (Some(self.node), None);
        for &action in after {
            let a = at.ok_or("an action after the betting of the street or the hand is over")?;
            let next = a
                .children
                .get(action)
                .ok_or_else(|| err!("action {action}: the decision has {}", a.children.len()))?;
            if a.player == other {
                let strategy = self.game.average_at(a);
                let row = &strategy[action * reach.len()..][..reach.len()];
                reach.iter_mut().zip(row).for_each(|(r, s)| *r *= s);
            }
            at = match next {
                Node::Action(a) => Some(a),
                _ => None,
            };
            node = Some(next);
        }
        Ok((node.ok_or("at least one action is needed")?, reach))
    }
}

#[cfg(test)]
#[path = "open_decision_tests.rs"]
mod tests;
