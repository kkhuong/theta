//! A nodelock to shares of the range before the flop, in a solve that is counted out (push/fold): which hand classes take each action. The rule is
//! the one of `postflop_lock` ([`give_out`]), the rest of a hand goes as there ([`share_rest`]), and the app sends only the numbers typed.
//! (The Monte Carlo engine keeps HRC's way: it steers the sampling until the shares are met.)

use crate::spots::by_frequency::{fitted, give_out, Hand};
use crate::spots::share_rest;
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::nash::Solver;
use theta_runtime::err;
use theta_runtime::error::Error;

/// Nodelocks the actions of the decision `node` that are `asked` to those shares of the hands that get there; the others stay free. Every one None:
/// takes the decision's nodelocks away.
pub fn to_shares(solver: &mut Solver, node: usize, asked: &[Option<f64>]) -> Result<(), Error> {
    let Some(decision) = solver.nodes.get(node).and_then(|node| node.decision()) else {
        return Err(err!("node {node} is not a decision"));
    };
    let (actor, mut strategy) = (decision.actor, decision.strategy.clone());
    let asked = fitted(asked, strategy.len()).ok_or_else(|| {
        theta_runtime::fault::said::lock_frequency().text(format!(
            "frequency lock: a share for each of the {} actions, between 0 and 1, adding up to 1; negative for one left to the others",
            strategy.len()
        ))
    })?;
    if asked.iter().any(Option::is_some) {
        let reach = solver.reach_classes(node, actor);
        let worth = solver.action_evs(node)?;
        let known = |ev: f64| ev.is_finite().then_some(ev);
        let hands: Vec<Hand> = (0..NUM_CLASSES)
            .filter(|&class| reach[class] > 0.0)
            .map(|class| Hand {
                at: class,
                first_twin: class,
                weight: reach[class] * f64::from(class_weight(class)),
                worth: worth.iter().map(|evs| known(evs[class])).collect(),
                call_over_fold: None,
                never_folds: false,
            })
            .collect();
        if hands.is_empty() {
            return Err(err!(
                "no hand gets to this decision: no share of them can be set"
            ));
        }
        // (No fold is named: what sets it apart, hands that never fold and a bet hardly ever made, is known after the flop only.)
        for given in give_out(&hands, &asked, None, false) {
            let hand = &hands[given.hand];
            share_rest(&mut strategy, hand.at, &given.taken, &hand.worth);
        }
        let by_class: Vec<Vec<f64>> = (0..NUM_CLASSES)
            .map(|class| strategy.iter().map(|action| action[class]).collect())
            .collect();
        solver.set_class_strategies(node, &by_class)?;
    }
    for (action, share) in asked.iter().enumerate() {
        solver.set_locked(node, action, share.is_some())?;
    }
    Ok(())
}
