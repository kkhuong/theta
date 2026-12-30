//! The amounts of chips in a `nash` call and how finely its hand is counted ([`theta_preflop::grain`]). The one place that asks for
//! it for `nash`, live sessions, `tree_preview` and `hand_config`.

use super::*;
use theta_preflop::grain::Grain;
use theta_preflop::tree::notation::Unit;
use theta_study::equity::{check_table, grain_of, table_amounts};
use theta_study::spots::min_bet::MinBet;

/// Every amount of the call that the engine keeps in whole units, by name. Sizes in big blinds are amounts of chips too;
/// those that follow the action ("3x", "90%") are not known before the tree is built, and are rounded as chips are.
pub(super) fn of_call(a: &NashArgs) -> Vec<(String, f64)> {
    let mut out = table_amounts(&a.stacks, a.big_blind, a.small_blind, a.ante.unwrap_or(0.0), a.splash);
    // A cap above the chips in play is no cap, whatever its size.
    let in_play = a.stacks.iter().sum::<f64>() + a.splash;
    out.extend(a.equity.amounts().into_iter().filter(|(name, x)| name != "rake.cap" || *x < in_play));
    if theta_preflop::compat::hrc() {
        return out;
    }
    out.extend(caps::amounts(&a.tree, &a.postflop));
    out.extend(a.postflop.flop_min_bet().and_then(MinBet::chips).map(|x| ("postflop.caps.min_bet".into(), x)));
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
        for token in strip(text).split([',', '|']) {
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

/// How finely the hand of this `nash` call is counted (hundredths: of one that cannot be read), for the solve cache's key ([`crate::cache`]).
pub(crate) fn grain_of_call(args: &Value) -> Grain {
    NashArgs::deserialize(args).map_or(Grain::ONE, |a| counted(&a))
}

fn counted(a: &NashArgs) -> Grain {
    a.parts_of_a_chip.unwrap_or_else(|| grain_of(&of_call(a), Some(a.big_blind), theta_preflop::compat::mode()))
}

/// Why no path of `paths` is `label`: `what` names it; with the path that is the same but for an amount written with fewer
/// decimals (R11.87 for R11.875), if there is one.
pub(crate) fn not_found(what: &str, label: &str, paths: impl Iterator<Item = String>) -> String {
    let tokens = |s: &str| strip(s).split(',').map(|t| t.trim().to_string()).collect::<Vec<_>>();
    let amount = |t: &str| t.strip_prefix(['R', 'r', 'C', 'c']).and_then(|x| x.trim().parse::<f64>().ok());
    let near = |a: &str, b: &str| {
        a.eq_ignore_ascii_case(b)
            || (a[..1].eq_ignore_ascii_case(&b[..1]) && matches!((amount(a), amount(b)), (Some(x), Some(y)) if (x - y).abs() <= 0.01 + 1e-9))
    };
    let wanted = tokens(label);
    let meant = paths.into_iter().find(|p| {
        let have = tokens(p);
        have.len() == wanted.len() && have.iter().zip(&wanted).all(|(a, b)| !a.is_empty() && b.is_char_boundary(1) && !b.is_empty() && near(a, b))
    });
    match meant {
        Some(path) => format!("{what} \"{label}\"; this hand has \"{}\"", strip(&path)),
        None => format!("{what} \"{label}\""),
    }
}

/// The grain of the call's hand, its table checked. Every way to a hand from `nash` arguments comes by here, so an ante that is not said is refused here.
pub(super) fn grain(a: &NashArgs) -> Result<Grain, String> {
    theta_study::spots::blinds::ante_is_said(a.ante, a.ante_type, a.equity.raised_ante(), true)?;
    let grain = counted(a);
    check_table(&a.stacks, a.big_blind, a.small_blind, a.ante.unwrap_or(0.0), a.splash, grain)?;
    Ok(grain)
}
