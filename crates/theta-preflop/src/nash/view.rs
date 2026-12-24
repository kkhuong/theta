//! What HRC's views read off a decision of the enumerated engine besides
//! its strategy (`NashDecisionNode` as a `DecisionNode`): the weight each
//! hand arrives with, the EV of each action per hand, and the lock flags.

use super::{combine_for_other_player, most_informative, own_evs, prior, Algorithm, AlgorithmKind, End, EndKind, HandEvs, Hands, NodeKind, Outweigh, Solver, EPS, N};

impl End {
    /// [`End::hand_evs`] with the EV of one player and the hands of another
    /// (`m2310_a(player, of)` of the end node classes); `local` is the
    /// position of `of` among the node's players.
    fn hand_evs_cross(&self, player: usize, of: usize, local: Option<usize>) -> HandEvs {
        let constant = |weight: Hands| {
            let ev = weight.iter().map(|&w| if w < EPS { f64::NAN } else { self.equity[player][0] }).collect();
            HandEvs { ev, weight, kind: 3 }
        };
        match (self.kind, local) {
            (EndKind::UncontestedTriple, _) => {
                let triple = self.triple.as_ref().expect("triple node without triple");
                if triple.players.contains(&of) {
                    constant(triple.weights(of))
                } else {
                    let reached = triple.total > EPS;
                    let ev = if reached { self.equity[player][0] } else { f64::NAN };
                    HandEvs::uniform(vec![ev; N], if reached { triple.total } else { 0.0 })
                }
            }
            (EndKind::Uncontested, Some(_)) => constant(prior().to_vec()),
            (EndKind::UncontestedPair, Some(local)) => constant(self.table[local].clone()),
            (_, local) => {
                let mut evs = match local {
                    None => {
                        let reached = self.total > EPS;
                        let ev = if reached { self.ev(player).ev } else { f64::NAN };
                        HandEvs::uniform(vec![ev; N], if reached { self.total } else { 0.0 })
                    }
                    Some(local) => {
                        let k = self.outcomes();
                        let equity = &self.equity[player];
                        let mut ev = vec![0.0; N];
                        let mut weight = vec![0.0; N];
                        for h in 0..N {
                            let row = &self.table[local][h * k..(h + 1) * k];
                            for o in 0..k {
                                ev[h] += row[o] * equity[o];
                                weight[h] += row[o];
                            }
                            if weight[h] > EPS {
                                ev[h] /= weight[h];
                            } else {
                                ev[h] = f64::NAN;
                                weight[h] = 0.0;
                            }
                        }
                        HandEvs { ev, weight, kind: 3 }
                    }
                };
                if let Some(triple) = &self.triple {
                    evs.weight = triple.weights(of);
                    evs.kind = 3;
                }
                evs
            }
        }
    }
}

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
            if let NodeKind::Decision(d) = &self.nodes[parent].kind {
                if d.actor == player {
                    for h in 0..N {
                        reach[h] *= d.strategy[child][h];
                    }
                }
            }
        }
        reach
    }

    /// The EV of each action of a decision for the acting player, per hand
    /// class: `[action][class]` (`NashDecisionNode.m1555_e` for each action;
    /// `m1554_d` is the same table read by class).
    pub fn action_evs(&self, node: usize) -> Result<Vec<Hands>, String> {
        let d = self.nodes.get(node).and_then(|n| n.decision()).ok_or("not a decision")?;
        d.children.iter().map(|&child| self.hand_evs_at(child, d.actor)).collect()
    }

    /// EV of `player` over all hands at a node (`NashNode.m2308_a`).
    pub fn node_ev(&self, node: usize, player: usize) -> Result<f64, String> {
        if node >= self.nodes.len() {
            return Err("no such node".into());
        }
        Ok(self.total_ev(node, player)?.ev)
    }

    /// The EV of `player` at a node for each hand class of the player `of`,
    /// and the weight of each of those classes (`NashNode.m2310_a(player, of)`).
    /// With the same player twice this is what the solver iterates on;
    /// HRC's node plots also ask how one player's hand moves another's EV.
    pub fn hand_evs_of(&self, node: usize, player: usize, of: usize) -> Result<(Hands, Hands), String> {
        if node >= self.nodes.len() {
            return Err("no such node".into());
        }
        let evs = self.cross_evs(node, player, of)?;
        Ok((evs.ev, evs.weight))
    }

    fn cross_evs(&self, index: usize, player: usize, of: usize) -> Result<HandEvs, String> {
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
            combine_for_other_player(&refs, d.rest_first, Outweigh::of(self.bunching), &node.path_string())
        }
    }

    /// The weight of a node in `player`'s EV: how likely the hand is to get
    /// there (`NashNode.m2308_a(player).b_double`).
    pub fn node_weight(&self, node: usize, player: usize) -> Result<f64, String> {
        if node >= self.nodes.len() {
            return Err("no such node".into());
        }
        Ok(self.total_ev(node, player)?.weight)
    }

    /// The EV of `player` at a decision for each hand class of the player
    /// who acts there, if that player took with every hand the unlocked
    /// action that is best for him now (`NashDecisionNode.m2311_a(player,
    /// actor, false)`), and the weights of those classes.
    pub fn response_evs(&self, node: usize, player: usize) -> Result<(Hands, Hands), String> {
        let d = self.nodes.get(node).and_then(|n| n.decision()).ok_or("not a decision")?;
        let of = d.actor;
        let mut shown = Vec::with_capacity(d.children.len());
        for &child in &d.children {
            shown.push(self.cross_evs(child, player, of)?);
        }
        let mut own = Vec::new();
        if player != of {
            for &child in &d.children {
                own.push(self.cross_evs(child, of, of)?);
            }
        }
        let own = if player == of { &shown } else { &own };
        let mut ev = vec![0.0; N];
        for h in 0..N {
            let mut best = usize::MAX;
            let mut locked_share = 0.0;
            for i in 0..shown.len() {
                if !d.locked[i] {
                    if best == usize::MAX || super::better(own[i].ev[h], own[best].ev[h]) {
                        best = i;
                    }
                } else if d.strategy[i][h] != 0.0 {
                    locked_share += d.strategy[i][h];
                    ev[h] += d.strategy[i][h] * shown[i].ev[h];
                }
            }
            if best != usize::MAX && locked_share < 1.0 {
                ev[h] += (1.0 - locked_share) * shown[best].ev[h];
            }
        }
        let refs: Vec<&HandEvs> = shown.iter().collect();
        Ok((ev, shown[most_informative(&refs)].weight.clone()))
    }

    /// Sets or clears the lock flag of an action without touching its
    /// strategy (`DecisionNode.m1549_a`).
    pub fn set_locked(&mut self, node: usize, action: usize, locked: bool) -> Result<(), String> {
        match self.nodes.get_mut(node).map(|n| &mut n.kind) {
            Some(NodeKind::Decision(d)) if action < d.locked.len() => {
                d.locked[action] = locked;
                Ok(())
            }
            _ => Err(format!("node {node} has no action {action}")),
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
    pub fn set_class_strategy(&mut self, node: usize, class: usize, strategy: &[f64]) -> Result<(), String> {
        let (actor, children) = match self.nodes.get(node).map(|n| &n.kind) {
            Some(NodeKind::Decision(d)) => (d.actor, d.children.clone()),
            _ => return Err(format!("node {node} is not a decision")),
        };
        if strategy.len() != children.len() || class >= N {
            return Err(format!("node {node} has {} actions", children.len()));
        }
        let reach = self.reach_classes(node, actor)[class];
        let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
        let moved = d.first_moved();
        let before: Vec<f64> = d.strategy.iter_mut().zip(strategy).map(|(row, &value)| std::mem::replace(&mut row[class], value)).collect();
        for i in moved..children.len() {
            let mut delta = vec![0.0; N];
            delta[class] = reach * (strategy[i] - before[i]);
            self.push_reach(children[i], actor, &delta)?;
        }
        Ok(())
    }

    /// Whether an action of a decision is locked (`DecisionNode.m1547_a`).
    pub fn is_locked(&self, node: usize, action: usize) -> bool {
        self.nodes.get(node).and_then(|n| n.decision()).is_some_and(|d| d.locked.get(action).copied().unwrap_or(false))
    }
}
