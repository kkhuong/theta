//! What a `nash` call asks for, everything it left out filled in: the one reading of the arguments, for a solve, the tree's preview and the list the hand is
//! built from ([`Called::list`]).

use super::*;
use theta_save::inputs::{Engine, From, Inputs, Parts, Rules};

pub(super) struct Called {
    pub setup: HandSetup,
    pub model: EquityModel,
    pub rules: Rules,
    pub script: Option<std::rc::Rc<theta_script::ScriptRules>>,
    pub engine: Engine,
    pub realization: Option<realize::RealizeOptions>,
    /// The call's own numbers of chips, by name.
    pub typed: Vec<(String, f64)>,
}

/// Reads the hand out of `a` (its equity, tree and postflop are taken).
pub(super) fn called(a: &mut NashArgs) -> Result<Called, String> {
    let setup = handconfig::hand_of_arguments(a)?;
    let typed = amounts::of_call(a);
    let players = setup.players();
    let model = std::mem::take(&mut a.equity).into_model(players, setup.grain)?;
    let monte_carlo = a.engine == EngineArg::MonteCarlo;
    let realization = a.postflop.realization();
    if realization.is_some() && !monte_carlo {
        return Err("the realization postflop model needs the monte_carlo engine".into());
    }
    if realization.as_ref().is_some_and(|r| r.settings.leafnet_icm) {
        // The tournament net serves every tournament model (fed each end's value curve); without
        // one, the ICM net serves plain ICM only.
        let tour = theta_preflop::realize::leafnet::shipped_tour()?.is_some();
        if matches!(model, EquityModel::ChipEv { .. }) {
            return Err("the tournament leaf net (postflop leafnet icm: true) needs a tournament equity model (icm, mtt_icm, fgs, ...)".into());
        }
        if !tour && !matches!(model, EquityModel::Icm { bounty: None, .. }) {
            return Err("the ICM leaf net (postflop leafnet icm: true) needs ICM payouts without bounties (equity model icm); other tournament models need the tournament net (THETA_LEAFNET_TOUR)".into());
        }
    }
    let (tree, postflop) = (std::mem::take(&mut a.tree), std::mem::take(&mut a.postflop));
    let script = tree.script_rules()?;
    let (before, after) = match &script {
        Some(script) => {
            if !matches!(postflop, PostflopArgs::Off | PostflopArgs::Realization { .. } | PostflopArgs::Leafnet { .. }) {
                return Err("a tree script supplies the postflop rules too: leave \"postflop\" out (or give the realization model)".into());
            }
            // The enumerated engine stops at the flop and uses the preflop functions only; so does the
            // realization model, which values the flop with exact solves instead.
            (script.tree_rules(), if monte_carlo && realization.is_none() { script.postflop_rules() } else { PostflopRules::Off })
        }
        None => (tree.into_rules()?, postflop.into_rules()?),
    };
    if !monte_carlo && after != PostflopRules::Off {
        return Err("betting after the flop needs the monte_carlo engine".into());
    }
    let rules = Rules { before, after, players_in_a_pot: a.max_active.unwrap_or(if monte_carlo { players } else { 3 }), check: a.check_nodes.rules(model.has_bounty()) };
    let engine = if monte_carlo {
        Engine::MonteCarlo
    } else {
        let kind = match a.algorithm {
            AlgorithmArg::FictitiousPlay => AlgorithmKind::FictitiousPlay,
            AlgorithmArg::CfrPlus => AlgorithmKind::CfrPlus { seed: a.seed },
        };
        Engine::Enumerated(kind, a.bunching.map_or_else(|| theta_preflop::bunching::Bunching::default_for(setup.compat), BunchingArg::engine))
    };
    Ok(Called { setup, model, rules, script, engine, realization, typed })
}

impl Called {
    /// The tree's rules where the list cannot hold them.
    pub fn scripted(&self) -> Option<&Rules> {
        self.script.is_some().then_some(&self.rules)
    }

    /// The list the hand is built from, and its file holds.
    pub fn list(&self, start: Option<From>, groups: Option<theta_save::groups::Groups>, flop_values: Option<theta_save::inputs::FlopValues>) -> Result<Inputs, String> {
        Inputs::of(Parts {
            setup: &self.setup,
            model: &self.model,
            rules: Some(&self.rules),
            players_in_a_pot: self.rules.players_in_a_pot,
            engine: self.engine,
            start,
            groups,
            flop_values,
            typed: &self.typed,
        })
    }
}
