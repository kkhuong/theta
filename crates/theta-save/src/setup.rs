//! The one place a new hand before the flop is set up for its solver, from the list it is built from ([`Inputs`]): the same list its file holds. (A file's
//! hand has its tree already: theta-hrc's `HrcSave::solver`, from the same list.) scripts/check-setup.sh looks for others.

use crate::inputs::{Engine, Inputs, Rules};
use theta_preflop::abstraction::AbstractionSet;
use theta_preflop::mc::{Buckets, ClassBuckets, McSolver, Rng, Sampling};
use theta_preflop::nash::{AlgorithmKind, Solver};

/// The card groups as the engine takes them; None: the 169 hands on every street.
pub fn buckets(groups: Option<&AbstractionSet>) -> Box<dyn Buckets> {
    match groups {
        Some(set) => Box::new(set.clone()),
        None => Box::new(ClassBuckets),
    }
}

/// A hand dealt by the Monte Carlo engine. `script`: the tree's rules where they are a script's; `groups`: the card groups the list names ([`Inputs::groups`]);
/// `seed`: the call's, which the hand goes on with; `rng`: what its first deals are drawn from.
pub fn monte_carlo(list: &Inputs, script: Option<&Rules>, groups: Option<&AbstractionSet>, sampling: Sampling, seed: u64, rng: Rng) -> Result<McSolver, String> {
    if list.engine()? != Engine::MonteCarlo {
        return Err("a hand of the enumerated engine".into());
    }
    let (setup, model) = list.hand()?;
    let r = list.rules(script)?;
    let mut solver = match list.subtree()? {
        None => McSolver::with_postflop(setup, model, r.players_in_a_pot, &r.before, &r.after, r.check, buckets(groups), sampling, rng),
        Some(start) => {
            let groups = groups.ok_or("a postflop calculation without card groups")?;
            let stores = McSolver::subtree_stores([169, groups.num_buckets(1), groups.num_buckets(2), groups.num_buckets(3)]);
            McSolver::with_subtree(setup, model, r.players_in_a_pot, &r.before, &r.after, r.check, buckets(Some(groups)), sampling, rng, &list.line()?, start, stores)
        }
    }?;
    solver.seed = seed;
    Ok(solver)
}

/// A hand of the enumerated engine, the folded players' cards as the list says. `seed`: of `cfr_plus`.
pub fn enumerated(list: &Inputs, script: Option<&Rules>, seed: u64) -> Result<Solver, String> {
    let Engine::Enumerated(kind, folded) = list.engine()? else { return Err("a hand of the Monte Carlo engine".into()) };
    let kind = match kind {
        AlgorithmKind::CfrPlus { .. } => AlgorithmKind::CfrPlus { seed },
        kind => kind,
    };
    let (setup, model) = list.hand()?;
    let r = list.rules(script)?;
    let mut solver = Solver::with_rules(setup, model, r.players_in_a_pot, kind, &r.before, r.check)?;
    solver.set_bunching(folded)?;
    solver.seed = seed;
    Ok(solver)
}

/// The hand of a file of the enumerated engine on the file's own tree, before its numbers are in it; whether FGS's values of the next hands came from the
/// file, and what is said where they could not.
pub(crate) fn enumerated_of_a_file(list: &Inputs, save: &crate::Save) -> Result<(Solver, bool, Vec<String>), String> {
    let Engine::Enumerated(kind, folded) = list.engine()? else { return Err("a hand of the Monte Carlo engine".into()) };
    let (setup, model) = list.hand()?;
    let (known, told) = crate::next_hands::of_the_hand(save, &setup, &model);
    let from_the_file = known.is_some();
    let solver = theta_preflop::fgs::known::with_known(known, || Solver::from_tree(setup, model, &save.tree()?, list.check_rules()?.as_ref(), kind, folded))
        .map_err(|e| format!("the file's tree cannot be played with the stacks, blinds and ante it names: {e}"))?;
    Ok((solver, from_the_file, told))
}
