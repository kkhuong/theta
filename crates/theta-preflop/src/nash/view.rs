//! What HRC's views read off a decision of the enumerated engine besides
//! its strategy (`NashDecisionNode` as a `DecisionNode`): the weight each
//! hand arrives with, the EV of each action per hand, and the lock flags.

use theta_runtime::err;
use crate::node_error::NodeError;
use theta_runtime::error::Error;
use super::{combine_for_other_player, most_informative, own_evs, Algorithm, AlgorithmKind, Decision, HandEvs, Hands, Node, NodeKind, Solver, N};

impl Solver {
    /// The weight of each hand class in `player`'s range at `node`
    /// (`TreeNode.m1709_f`): all ones at the root, times the strategy of the
    /// action taken at each of the player's own decisions on the way.
    pub fn reach_classes(&self, node: usize, player: usize) -> Hands {
        let mut steps = Vec::new();
        let mut at = node;
        while let Some((parent, child)) = self.nodes[at].parent {
            steps.push((parent, child));
            at = parent;
        }
        let mut reach = vec![1.0; N];
        // From the root down, as HRC multiplies.
        for &(parent, child) in steps.iter().rev() {
            if let NodeKind::Decision(decision) = &self.nodes[parent].kind {
                if decision.actor == player {
                    for h in 0..N {
                        reach[h] *= decision.strategy[child][h];
                    }
                }
            }
        }
        reach
    }

    /// The node `node`, if the tree has it.
    pub(super) fn node_at(&self, node: usize) -> Result<&Node, NodeError> {
        self.nodes.get(node).ok_or(NodeError::NoNode(node))
    }

    /// The decision `node`, or why it is none.
    pub(crate) fn find_decision(&self, node: usize) -> Result<&Decision, NodeError> {
        self.nodes.get(node).and_then(Node::decision).ok_or(NodeError::NotADecision(node))
    }

    /// The EV of each action of a decision for the acting player, per hand
    /// class: `[action][class]` (`NashDecisionNode.m1555_e` for each action;
    /// `m1554_d` is the same table read by class).
    pub fn action_evs(&self, node: usize) -> Result<Vec<Hands>, Error> {
        let decision = self.find_decision(node)?;
        decision.children.iter().map(|&child| self.hand_evs_at(child, decision.actor)).collect()
    }

    /// EV of `player` over all hands at a node (`NashNode.m2308_a`).
    pub fn node_ev(&self, node: usize, player: usize) -> Result<f64, Error> {
        self.node_at(node)?;
        Ok(self.total_ev(node, player)?.ev)
    }

    /// The EV of `player` at a node for each hand class of the player `of`,
    /// and the weight of each of those classes (`NashNode.m2310_a(player, of)`).
    /// With the same player twice this is what the solver iterates on;
    /// HRC's node plots also ask how one player's hand moves another's EV.
    pub fn hand_evs_of(&self, node: usize, player: usize, of: usize) -> Result<(Hands, Hands), Error> {
        self.node_at(node)?;
        let mut evs = self.cross_evs(node, player, of)?;
        self.arrive(node, of, &mut [&mut evs]);
        Ok((evs.ev, evs.weight))
    }

    fn cross_evs(&self, index: usize, player: usize, of: usize) -> Result<HandEvs, Error> {
        let node = &self.nodes[index];
        let d = match &node.kind {
            NodeKind::End(end) => return Ok(end.hand_evs_cross(player, of, node.local(of))),
            NodeKind::Decision(d) => d,
        };
        let mut evs = Vec::with_capacity(d.children.len());
        for &child in &d.children {
            evs.push(self.cross_evs(child, player, of)?);
        }
        let refs: Vec<&HandEvs> = evs.iter().collect();
        if d.actor == of {
            Ok(own_evs(d, &refs))
        } else {
            combine_for_other_player(&refs, d.rest_first, self.reading_check(), &node.path_string(), d.tilt.as_deref())
        }
    }

    /// The weight of a node in `player`'s EV: how likely the hand is to get
    /// there (`NashNode.m2308_a(player).b_double`).
    pub fn node_weight(&self, node: usize, player: usize) -> Result<f64, Error> {
        self.node_at(node)?;
        Ok(self.total_ev(node, player)?.weight * self.arrival(node))
    }

    /// How much `player` could gain at a node and below it by playing his best, over the hands that get there. Not finite: nobody does.
    pub fn gain_at(&self, node: usize, player: usize) -> Result<f64, theta_runtime::error::Error> {
        if node >= self.nodes.len() {
            return Err(theta_runtime::err!("no such node"));
        }
        Ok(self.best_response_ev(node, player)?.ev - self.total_ev(node, player)?.ev)
    }

    /// The EV of `player` at a decision for each hand class of the player
    /// who acts there, if that player took with every hand the unlocked
    /// action that is best for him now (`NashDecisionNode.m2311_a(player,
    /// actor, false)`), and the weights of those classes.
    pub fn response_evs(&self, node: usize, player: usize) -> Result<(Hands, Hands), Error> {
        let decision = self.find_decision(node)?;
        let of = decision.actor;
        let mut shown = Vec::with_capacity(decision.children.len());
        for &child in &decision.children {
            shown.push(self.cross_evs(child, player, of)?);
        }
        let mut own = Vec::new();
        if player != of {
            for &child in &decision.children {
                own.push(self.cross_evs(child, of, of)?);
            }
        }
        let own = if player == of { &shown } else { &own };
        let mut ev = vec![0.0; N];
        for class in 0..N {
            let mut best = usize::MAX;
            let mut locked_share = 0.0;
            for action in 0..shown.len() {
                if !decision.locked[action] {
                    if best == usize::MAX || super::better(own[action].ev[class], own[best].ev[class]) {
                        best = action;
                    }
                } else if decision.strategy[action][class] != 0.0 {
                    locked_share += decision.strategy[action][class];
                    ev[class] += decision.strategy[action][class] * shown[action].ev[class];
                }
            }
            if best != usize::MAX && locked_share < 1.0 {
                ev[class] += (1.0 - locked_share) * shown[best].ev[class];
            }
        }
        let source = most_informative(&shown.iter().collect::<Vec<_>>());
        let mut source = shown.swap_remove(source);
        self.arrive(node, of, &mut [&mut source]);
        Ok((ev, source.weight))
    }

    /// Sets or clears the lock flag of an action without touching its
    /// strategy (`DecisionNode.m1549_a`).
    pub fn set_locked(&mut self, node: usize, action: usize, locked: bool) -> Result<(), Error> {
        match self.nodes.get_mut(node).map(|node| &mut node.kind) {
            Some(NodeKind::Decision(decision)) if action < decision.locked.len() => {
                decision.locked[action] = locked;
                Ok(())
            }
            _ => Err(NodeError::NoActionAt { node, action }.into()),
        }
    }

    /// Whether the solver runs Fictitious Play (else CFR+).
    pub fn is_fictitious_play(&self) -> bool {
        matches!(self.algorithm, Algorithm::FictitiousPlay { .. })
    }

    /// Changes the algorithm, as choosing the other one in HRC's "Nash
    /// Calculation" dialog does (`FictitiousplayhandlerHandler`): a new
    /// algorithm object, so its step schedule starts over; what the nodes
    /// keep for either algorithm stays.
    pub fn set_algorithm(&mut self, kind: AlgorithmKind) {
        self.algorithm = Algorithm::new(kind);
    }

    /// Sets how one hand class plays at a decision (`NashDecisionNode.m2329_b`):
    /// `strategy` has a frequency per action. The end nodes below take the
    /// change of the player's reach at once, as for a lock. HRC's node plots
    /// rebuild a range hand by hand with this.
    pub fn set_class_strategy(&mut self, node: usize, class: usize, strategy: &[f64]) -> Result<(), Error> {
        self.put_class(node, class, strategy)?;
        self.strategies_set();
        self.refresh_tilts(node)?;
        Ok(())
    }

    /// [`Self::set_class_strategy`] for every class in turn (`rows[class]`), the decisions' tilts brought up to date once, after the
    /// last: one refresh walks every decision below, which for 169 classes took nearly all of a plot's time.
    pub fn set_class_strategies<R: AsRef<[f64]>>(&mut self, node: usize, rows: &[R]) -> Result<(), Error> {
        if rows.len() != N {
            return Err(err!("node {node}: a strategy for each of {N} classes"));
        }
        let done = rows.iter().enumerate().try_for_each(|(class, row)| self.put_class(node, class, row.as_ref()));
        self.strategies_set();
        self.refresh_tilts(node)?;
        done
    }

    /// One class's strategy and the end nodes below, the tilts left as they are.
    fn put_class(&mut self, node: usize, class: usize, strategy: &[f64]) -> Result<(), Error> {
        let decision = self.find_decision(node)?;
        let (actor, children) = (decision.actor, decision.children.clone());
        if strategy.len() != children.len() || class >= N {
            return Err(NodeError::ActionsAt { node, actions: children.len() }.into());
        }
        let reach = self.reach_classes(node, actor)[class];
        let NodeKind::Decision(decision) = &mut self.nodes[node].kind else { unreachable!() };
        let moved = decision.first_moved();
        let before: Vec<f64> = decision.strategy.iter_mut().zip(strategy).map(|(row, &value)| std::mem::replace(&mut row[class], value)).collect();
        for i in moved..children.len() {
            let mut delta = vec![0.0; N];
            delta[class] = reach * (strategy[i] - before[i]);
            self.push_reach(children[i], actor, &delta)?;
        }
        Ok(())
    }

    /// Whether any action of the hand is nodelocked.
    pub fn has_nodelocks(&self) -> bool {
        self.nodes.iter().filter_map(|node| node.decision()).any(|decision| decision.locked.contains(&true))
    }

    /// Whether an action of a decision is locked (`DecisionNode.m1547_a`).
    pub fn is_locked(&self, node: usize, action: usize) -> bool {
        self.nodes.get(node).and_then(|node| node.decision()).is_some_and(|decision| decision.locked.get(action).copied().unwrap_or(false))
    }
}
