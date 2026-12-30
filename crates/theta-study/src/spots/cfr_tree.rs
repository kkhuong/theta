//! The tree of a `.cfr`, beyond what the format shows. Pio's file counts what is in the pot in whole chips, so a bet to 3 and one to 2.5 look the same: a file
//! solved on one tree opened on the other where a rule of the tree had changed in between, the play of one size shown for another. Theta's settings beside it
//! carry a digest of every line with its chips to 0.0001.

use super::{said, sidecar, Engine};
use serde_json::Value;
use std::collections::HashSet;
use theta_postflop::tree::Node;
use theta_runtime::amount::Step;

/// In the settings beside a `.cfr`.
pub(super) const KEY: &str = "tree";

fn mix(h: u64, x: u64) -> u64 {
    x.to_le_bytes().iter().fold(h, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

const START: u64 = 0xcbf2_9ce4_8422_2325;

/// Every betting line of the tree once, whatever the cards: the reduced and the full tree of a spot have the same ones.
pub(super) fn digest(e: &Engine) -> Result<String, String> {
    fn walk(n: &Node, line: u64, seen: &mut HashSet<u64>) {
        let to = |invested: &[f64; 2]| invested.iter().fold(line, |h, x| mix(h, (x * 1e4).round() as u64));
        match n {
            Node::Action(a) => {
                let line = mix(to(&a.invested), a.player as u64);
                seen.insert(line);
                a.children.iter().for_each(|c| walk(c, line, seen));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|n| walk(n, mix(line, 7), seen)),
            Node::Fold { invested, .. } => drop(seen.insert(mix(to(invested), 8))),
            Node::Showdown { invested, .. } => drop(seen.insert(mix(to(invested), 9))),
        }
    }
    let mut seen = HashSet::new();
    e.with_game(|g| walk(&g.root, START, &mut seen))?;
    let mut lines: Vec<u64> = seen.into_iter().collect();
    lines.sort_unstable();
    Ok(format!("{:016x}", lines.into_iter().fold(START, mix)))
}

/// What to do with such a file.
pub(super) fn again(path: &str) -> String {
    format!("Solve it again (postflop_load with resolve: true, from {})", sidecar(path))
}

/// Refuses the `.cfr` just loaded into `e` where its tree was another one by less than the format shows. A file from before 2026-12-26 has no digest: its
/// tree can be another one where a largest bet, or caps beside `allin_threshold`, had other rules until 2026-12-30, or a smallest
/// bet that is no multiple of the unit beside an increment, and where that is in whole chips throughout the format has shown it already.
pub(super) fn check(e: &Engine, meta: &Value, path: &str) -> Result<(), String> {
    let why = match meta[KEY].as_str() {
        Some(then) if then == digest(e)? => return Ok(()),
        Some(_) => "the sizes differ by less than a .cfr shows, which counts whole chips",
        None => {
            let unsure = e.with_game(|g| {
                let (c, whole) = (&g.cfg, |x: f64| x.fract() == 0.0);
                let largest = c.caps.max_bet.is_some() || c.caps.max_bet_total.is_some();
                let unit = Step::new(if c.chip_unit > 0.0 { c.chip_unit } else { 1.0 });
                let odd = c.caps.bet_increment.is_some() && c.caps.min_bet.is_some_and(|x| unit.up(unit.count(x)) != unit.count(x));
                (largest || odd || c.allin_threshold > 0.0 && !c.caps.is_off()) && !(whole(c.chip_unit) && c.caps.bet_increment.is_none_or(whole))
            })?;
            if !unsure {
                return Ok(());
            }
            "a spot with a largest bet, a smallest bet between two steps, or caps and an all-in threshold, saved before 2026-12-26 can have had other sizes, and a .cfr counts whole chips and cannot show which"
        }
    };
    Err(said::file_tree().text(format!("loading {path}: {}: {why}. {}", theta_pio::OTHER_TREE, again(path))))
}
