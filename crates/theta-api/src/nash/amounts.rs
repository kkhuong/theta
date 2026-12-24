//! The amounts of chips in a `nash` call and how finely its hand is counted ([`theta_preflop::grain`]): hundredths of a chip
//! where they hold every amount, else 100 or 10,000 times finer. The one place that decides it for `nash`, live sessions,
//! `tree_preview` and `hand_config`.

use super::*;
use theta_preflop::grain::Grain;
use theta_preflop::tree::notation::Unit;
use theta_study::equity::{check_table, grain_of, table_amounts};

/// Every amount of the call that the engine keeps in whole units, by name. Sizes in big blinds are amounts of chips too;
/// those that follow the action ("3x", "90%") are not known before the tree is built, and are rounded as chips are.
pub(super) fn of_call(a: &NashArgs) -> Vec<(String, f64)> {
    let mut out = table_amounts(&a.stacks, a.big_blind, a.small_blind, a.ante, a.splash);
    // A cap above the chips in play is no cap, whatever its size.
    let in_play = a.stacks.iter().sum::<f64>() + a.splash;
    out.extend(a.equity.amounts().into_iter().filter(|(name, x)| name != "rake.cap" || *x < in_play));
    if theta_preflop::compat::hrc() {
        return out;
    }
    out.extend(caps::amounts(&a.tree, &a.postflop));
    let add = a.add_branch.as_ref();
    let trees = [Some(&a.tree), add.and_then(|b| b.tree.as_ref())];
    let postflops = [Some(&a.postflop), add.and_then(|b| b.postflop.as_ref())];
    for text in trees.into_iter().flatten().flat_map(TreeArgs::size_texts) {
        if let Ok(sizes) = Sizings::parse(text) {
            sizes_of(text, sizes.terms().into_iter().flatten(), a.big_blind, &mut out);
        }
    }
    for text in trees.into_iter().flatten().flat_map(TreeArgs::script_texts).chain(postflops.into_iter().flatten().flat_map(PostflopArgs::size_texts)) {
        if let Ok(sizes) = PostflopSizings::parse(text) {
            sizes_of(text, sizes.terms().into_iter(), a.big_blind, &mut out);
        }
    }
    let raises = a.subtree.iter().map(|s| ("subtree.start", s.start.as_str())).chain(add.map(|b| ("add_branch.action", b.action.as_str())));
    for (name, text) in raises {
        for token in strip(text).split(|c: char| c == ',' || c == '|') {
            if let Some(chips) = token.trim().strip_prefix(['R', 'r']).and_then(|x| x.trim().parse::<f64>().ok()) {
                out.push((name.to_string(), chips));
            }
        }
    }
    out
}

fn sizes_of(text: &str, terms: impl Iterator<Item = (Unit, f64)>, big_blind: f64, out: &mut Vec<(String, f64)>) {
    for (unit, x) in terms {
        if unit == Unit::BigBlinds {
            out.push((format!("the size {text}"), x * big_blind));
        }
    }
}

/// Whether hundredths of a chip cannot hold the amounts of this `nash` call: until 2026-12-24 it was solved with the nearest
/// ones. The solve cache's key says so ([`crate::cache`]).
pub(crate) fn finer_than_hundredths(args: &Value) -> bool {
    NashArgs::deserialize(args).is_ok_and(|a| of_call(&a).iter().any(|(_, x)| x.is_finite() && Grain::ONE.rounded(*x).is_some()))
}

/// The grain of the call's hand, its table checked.
pub(super) fn grain(a: &NashArgs) -> Result<Grain, String> {
    let grain = grain_of(&of_call(a), theta_preflop::compat::mode());
    check_table(&a.stacks, a.big_blind, a.small_blind, a.ante, a.splash, grain)?;
    Ok(grain)
}
