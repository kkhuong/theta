//! FGS's values taken out of a hand and put into it again: what a `.theta` file holds, so that opening it does not simulate the next hands once more
//! (docs/reference/theta-format.md, `next_hands`).
//!
//! Only the hands right after the one being solved (depth 1) are kept: the ends of the tree and the starting values ask for nothing deeper. A value goes
//! back only into a calculator that would work out the same ([`worked_out_from`]); a hand that is not among them is worked out as ever.

use super::{Calculator, NextLevel};
use crate::betting::HandSetup;
use crate::nash::EquityModel;
use serde_json::{json, Value};
use std::sync::Arc;

/// The number of the way the values are worked out. One more whenever a change of the code changes a value by more than a rounding: the values in older
/// files are then worked out again, and that is said (`the_way_fgs_values_are_worked_out_has_a_number` fails when it was forgotten).
/// 2 (2026-12-30): what a split pot leaves over goes a unit each to the tied players ([`theta_cards::pots::chop`]).
pub const METHOD: u32 = 2;

/// The rules of play the values are of; a file whose values are of HRC's own ("hrc") has them worked out again.
const RULES: &str = "fixed";

/// One next hand: what tells it from the others, and what it is worth to each player.
#[derive(Debug, Clone, PartialEq)]
pub struct Next {
    /// By seat, in the parts of a chip the hand is counted in.
    pub stacks: Vec<i64>,
    pub skip_sb: bool,
    /// The bits of the bounties: none, one amount (knockout), or one per seat and the factor (progressive).
    pub bounty: Vec<u64>,
    pub values: Vec<f64>,
}

/// The values of next hands and what they were worked out from.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub from: Value,
    /// In the order of their stacks: the same solve gives the same bytes.
    pub hands: Vec<Next>,
}

thread_local! {
    static KNOWN: std::cell::RefCell<Option<Arc<Known>>> = const { std::cell::RefCell::new(None) };
}

/// `build` with calculators that know the values of `known`, those of them that are worked out from the same.
pub fn with_known<T>(known: Option<Arc<Known>>, build: impl FnOnce() -> T) -> T {
    struct Back(Option<Arc<Known>>);
    impl Drop for Back {
        fn drop(&mut self) {
            KNOWN.with(|k| *k.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(KNOWN.with(|k| k.replace(known)));
    build()
}

/// Everything the values of the next hands depend on, but for the next hand itself; None: the model simulates none.
pub fn worked_out_from(setup: &HandSetup, model: &EquityModel) -> Option<Value> {
    match model {
        EquityModel::Fgs { payouts, depth, depth_3way, next_level, .. } => Some(from(setup, payouts, *depth, *depth_3way, next_level.as_ref())),
        _ => None,
    }
}

fn from(setup: &HandSetup, payouts: &[f64], depth: usize, depth_3way: usize, next_level: Option<&NextLevel>) -> Value {
    // (Taken apart by name: a setting added to the hand does not compile until it is here. The splash pot is of the hand being solved only.)
    let HandSetup { stacks, big_blind, small_blind, ante, ante_type, straddle, splash: _, skip_sb, moving_button, caps, compat: _, grain } = setup;
    json!({
        "method": METHOD, "rules": RULES, "parts_of_a_chip": grain.times() * 100,
        "stacks": stacks, "big_blind": big_blind, "small_blind": small_blind, "ante": ante, "ante_type": format!("{ante_type:?}"),
        "straddle": format!("{straddle:?}"), "dead_small_blind": skip_sb, "moving_button": moving_button,
        "bet_caps": if caps.is_off() { Value::Null } else { json!(format!("{caps:?}")) },
        "payouts": payouts, "depth": depth, "depth_3way": depth_3way,
        "next_level": next_level.map(|l| json!({"at_depth": l.at_depth, "big_blind": l.big_blind, "small_blind": l.small_blind, "ante": l.ante})),
    })
}

/// The names of what two hands' values are worked out from that are not the same.
pub fn differences(a: &Value, b: &Value) -> Vec<String> {
    let names = |v: &Value| v.as_object().map_or(vec![], |o| o.keys().cloned().collect::<Vec<_>>());
    let mut all = names(a);
    all.extend(names(b).into_iter().filter(|k| a.get(k).is_none()));
    all.retain(|k| a.get(k) != b.get(k));
    all
}

impl Calculator {
    fn from(&self) -> Value {
        from(&self.template, &self.payouts, self.depth, self.depth_3way, self.next_level.as_ref())
    }

    /// Takes over the values [`with_known`] gives on this thread.
    pub(super) fn take_known(&self) {
        let Some(known) = KNOWN.with(|k| k.borrow().clone()) else { return };
        if self.depth == 0 || known.from != self.from() {
            return;
        }
        let mut cache = self.cache[1].lock().unwrap();
        cache.extend(known.hands.iter().map(|h| ((h.stacks.clone(), h.skip_sb, h.bounty.clone()), h.values.clone())));
    }

    /// The values of the hands right after this one that are known by now; None: there are none.
    pub fn known(&self) -> Option<Known> {
        let cache = self.cache.get(1)?.lock().unwrap();
        if cache.is_empty() {
            return None;
        }
        let one = |((stacks, skip_sb, bounty), values): (&super::CacheKey, &Vec<f64>)| Next { stacks: stacks.clone(), skip_sb: *skip_sb, bounty: bounty.clone(), values: values.clone() };
        let mut hands: Vec<Next> = cache.iter().map(one).collect();
        hands.sort_unstable_by(|a, b| (a.stacks.len(), &a.stacks, a.skip_sb, &a.bounty).cmp(&(b.stacks.len(), &b.stacks, b.skip_sb, &b.bounty)));
        Some(Known { from: self.from(), hands })
    }

    /// How many future hands, of any depth, this calculator has simulated.
    pub fn simulated(&self) -> usize {
        self.simulated.load(std::sync::atomic::Ordering::Relaxed)
    }
}
