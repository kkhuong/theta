//! A nodelock to shares of the range before the flop, in a solve that is counted out (push/fold): which hand classes take each action. The rule is
//! the one of `postflop_lock` ([`give_out`]), the rest of a hand goes as there ([`share_rest`]), and the app sends only the numbers typed.
//! (The Monte Carlo engine keeps HRC's way: it steers the sampling until the shares are met.)

use crate::pot::Pots;
use crate::spots::by_frequency::{fitted, give_out, Hand};
use crate::spots::{rest_without_ev, share_rest};
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::nash::Solver;
use theta_preflop::table::Line;
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::warnings::Warning;

/// The shares typed for a decision with this many actions (None: left to the others), or the refusal: one rule for both engines.
pub fn shares(asked: &[Option<f64>], actions: usize) -> Result<Vec<Option<f64>>, Error> {
    fitted(asked, actions).ok_or_else(|| {
        theta_runtime::fault::said::lock_frequency().error(format!(
            "frequency lock: a share for each of the {actions} actions, between 0 and 1, adding up to 1; negative for one left to the others"
        ))
    })
}

/// The hands of a share are chosen by EV. An EV carries that far once nobody can gain more than this share of the pot by playing better: what the quiz
/// calls close.
const MAY_STILL_GAIN: f64 = theta_grade::quiz::CLOSE;

/// How many iterations are solved between two looks at whether the EVs carry.
const ITERATIONS_BETWEEN_LOOKS: usize = 10;

/// Solves until the EVs say which hands to choose at each of `decisions`; no further than `most` iterations.
pub fn solve_until_evs_carry(
    solver: &mut Solver,
    decisions: &[usize],
    most: usize,
) -> Result<(), Error> {
    let first = solver.iterations;
    loop {
        let Err(why) = evs_carry(solver, decisions) else {
            return Ok(());
        };
        let left = most.saturating_sub(solver.iterations - first);
        if left == 0 {
            return Err(why);
        }
        solver.iterate(left.min(ITERATIONS_BETWEEN_LOOKS))?;
    }
}

/// Refuses, in one sentence, a solve whose EVs do not say yet which hands to choose at `decisions`.
pub fn evs_carry(solver: &Solver, decisions: &[usize]) -> Result<(), Error> {
    let setup = &solver.setup;
    let pots = Pots::of(&solver.valuation.model, setup)?;
    // (The first decision too: what gets to the others comes from there.)
    for &node in [0].iter().chain(decisions) {
        let path = solver.nodes[node].path_string();
        let table = Line::new(setup).follow(path.trim_matches(['[', ']']))?.at;
        let Some(player) = table.actor else { continue };
        let Some(Some(pot)) = pots.swings(setup, &[(player, &table.state)]).pop() else {
            continue;
        };
        for seat in (0..setup.players()).filter(|&seat| !table.state.is_folded(seat)) {
            // (Not finite: no hand gets there, and the first decision alone can say.)
            let gain = solver.gain_at(node, seat)? / pot;
            if solver.iterations == 0 || gain > MAY_STILL_GAIN {
                let place = if node == 0 {
                    "the first decision"
                } else {
                    &path
                };
                return Err(err!(
                    "frequency lock: after {} iterations the EVs at {place} do not say yet which hands to choose (a player can still gain {:.1}% of the pot, {:.0}% is the most): solve more iterations before it",
                    solver.iterations,
                    gain * 100.0,
                    MAY_STILL_GAIN * 100.0
                ));
            }
        }
    }
    Ok(())
}

/// Nodelocks the actions of the decision `node` that are `asked` to those shares of the hands that get there. Another action's nodelock stays while
/// that leaves one free; the rest stay free. Every one None: takes the decision's nodelocks away. Gives what there is to say of it.
pub fn to_shares(
    solver: &mut Solver,
    node: usize,
    asked: &[Option<f64>],
) -> Result<Vec<Warning>, Error> {
    let Some(decision) = solver.nodes.get(node).and_then(|node| node.decision()) else {
        return Err(err!("node {node} is not a decision"));
    };
    let (actor, mut strategy) = (decision.actor, decision.own.strategy.clone());
    let actions = strategy.len();
    let asked = shares(asked, actions)?;
    if asked.iter().all(Option::is_none) {
        for action in 0..actions {
            solver.set_locked(node, action, false)?;
        }
        return Ok(vec![]);
    }
    let reach = solver.reach_classes(node, actor);
    let weight: Vec<f64> = (0..NUM_CLASSES)
        .map(|class| reach[class] * f64::from(class_weight(class)))
        .collect();
    let all: f64 = weight.iter().sum();
    if all <= 0.0 {
        return Err(err!(
            "no hand gets to this decision: no share of them can be set"
        ));
    }
    let mut said = vec![];
    let nodelocked: Vec<usize> = (0..actions)
        .filter(|&action| asked[action].is_none() && solver.is_locked(node, action))
        .collect();
    let kept = if leaves_room(&asked, &nodelocked, &strategy, &weight) {
        nodelocked
    } else {
        said.push(Warning {
            code: "nodelock_replaced",
            message: "the nodelocks that this decision had leave no room for these shares: they are taken away".into(),
        });
        vec![]
    };
    // What a hand has left beside the nodelocks that stay: the shares are given out of that.
    let left = |strategy: &[Vec<f64>], class: usize| {
        (1.0 - kept
            .iter()
            .map(|&action| strategy[action][class])
            .sum::<f64>())
        .max(0.0)
    };
    let free: Vec<usize> = (0..actions)
        .filter(|action| !kept.contains(action))
        .collect();
    let worth = solver.action_evs(node)?;
    let known = |ev: f64| ev.is_finite().then_some(ev);
    let hands: Vec<Hand> = (0..NUM_CLASSES)
        .filter(|&class| weight[class] > 0.0 && left(&strategy, class) > NOTHING_LEFT)
        .map(|class| Hand {
            at: class,
            first_twin: class,
            weight: weight[class] * left(&strategy, class),
            worth: free
                .iter()
                .map(|&action| known(worth[action][class]))
                .collect(),
            call_over_fold: None,
            never_folds: false,
        })
        .collect();
    let of_the_range = all / hands.iter().map(|hand| hand.weight).sum::<f64>();
    let shares: Vec<Option<f64>> = free
        .iter()
        .map(|&action| asked[action].map(|share| (share * of_the_range).min(1.0)))
        .collect();
    let mut rest: Vec<Vec<f64>> = free
        .iter()
        .map(|&action| strategy[action].clone())
        .collect();
    let mut without_ev = 0;
    // (No fold is named: what sets it apart, hands that never fold and a bet hardly ever made, is known after the flop only.)
    for given in give_out(&hands, &shares, None, false) {
        let hand = &hands[given.hand];
        let part = left(&strategy, hand.at);
        rest.iter_mut().for_each(|action| action[hand.at] /= part);
        let blind = share_rest(&mut rest, hand.at, &given.taken, &hand.worth);
        rest.iter_mut().for_each(|action| action[hand.at] *= part);
        without_ev += usize::from(blind || hand.worth.iter().all(Option::is_none));
    }
    for (&action, row) in free.iter().zip(rest) {
        strategy[action] = row;
    }
    if without_ev == hands.len() && without_ev > 0 {
        said.push(Warning {
            code: "no_ev_here",
            message: "nobody gets to this decision, so no hand has an EV here: each hand takes the shares alike".into(),
        });
    } else if without_ev > 0 {
        said.push(Warning {
            code: "rest_without_ev",
            message: rest_without_ev(without_ev),
        });
    }
    let by_class: Vec<Vec<f64>> = (0..NUM_CLASSES)
        .map(|class| strategy.iter().map(|action| action[class]).collect())
        .collect();
    solver.set_class_strategies(node, &by_class)?;
    for (action, share) in asked.iter().enumerate() {
        solver.set_locked(node, action, share.is_some() || kept.contains(&action))?;
    }
    Ok(said)
}

/// A hand that other nodelocks leave less of than this has nothing left to give.
const NOTHING_LEFT: f64 = 1e-9;

/// Whether the shares `asked` can be had while the actions `nodelocked` stay as they are played, with an action left free.
fn leaves_room(
    asked: &[Option<f64>],
    nodelocked: &[usize],
    strategy: &[Vec<f64>],
    weight: &[f64],
) -> bool {
    let open = asked.iter().filter(|share| share.is_none()).count() > nodelocked.len();
    let taken: f64 = nodelocked
        .iter()
        .map(|&action| {
            strategy[action]
                .iter()
                .zip(weight)
                .map(|(played, weight)| played * weight)
                .sum::<f64>()
        })
        .sum();
    let wanted: f64 = asked.iter().flatten().sum();
    nodelocked.is_empty() || open && wanted + taken / weight.iter().sum::<f64>() <= 1.0
}
