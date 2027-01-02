//! The `line_stats` operation: HRC's "Line EV Sampling" of a decision of a solved Monte Carlo hand. The
//! sampling, its sessions and its text are theta-study's (`theta_study::linestats`); here the hand is opened
//! (a saved hand, or a live session's hand read where it is).

use theta_hrc::HrcSave;
use crate::Output;
use theta_preflop::mc::{Rng, Sampling};
use theta_study::linestats::Args;

pub fn run(a: Args) -> Result<Output, String> {
    let started = theta_study::linestats::begin(&a, crate::control::current().is_some())?;
    // "live:<id>": the hand of a live session, read where it is.
    let held = crate::live::live_hand(&a.path)?;
    let live = held.as_ref().map(|h| h.read()).transpose()?;
    let save = match &live {
        Some(hand) => hand.header(),
        None => theta_save::Save::read_file(&a.path)?,
    };
    if !save.is_complete() {
        return Err("this is a viewer save: its hands cannot be played out".into());
    }
    let solver = crate::live::Solved::of(live.as_ref(), || {
        let (abstraction, _) = crate::nash::abstraction_of(&save.settings)?;
        save.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))
    })?;
    let node = crate::nash::decision_named(&*solver, &a.node)?;
    let bucket_source = || crate::nash::bucket_source(&save.settings);
    let unit_of = |display: &str| crate::library::mc_unit_of(&solver, display);
    let quality = match &live {
        Some(_) => crate::nash::quality::of_solver(&solver)?,
        None => crate::nash::quality::of_save(&save)?,
    };
    let mut out = theta_study::linestats::sample(a, started, &solver, node, &bucket_source, &unit_of)?;
    quality.put(&mut out.json, &mut out.text);
    Ok(out.into())
}
