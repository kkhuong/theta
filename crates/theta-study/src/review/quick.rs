//! Review of an imported hand against push/fold Nash ranges: HRC's "Quick
//! Analyze" (`C_bW_`, run per hand by `C_cr`/`C_ct`, shown through
//! `ImportedHandRow`).
//!
//! The hero's first preflop decision is treated as push or fold (or call or
//! fold facing a push, or overcall or fold). The hand is solved with the
//! threshold solver of Future Game Simulation ([`PushFoldHand`],
//! plain ICM or ICM with knockout bounties at the end states), and the
//! result is the range for the hero's decision and, per hand class, the
//! equity of playing minus the equity of folding. "EQDiff" is that number
//! for the hero's hand, negated if he folded: what his play gained over the
//! alternative.
//!
//! HRC works in stages, and so does this port:
//!
//! 1. 50 iterations, then the result from the thresholds (`qG`: every
//!    range is the top of one ranking).
//! 2. If EQDiff is within 1.5 tolerances of the warning limit, 100 more.
//! 3. If it is still within one tolerance, 350 more, and then the ranges of
//!    the decision and of the decisions right behind it are replaced by the
//!    hands that gain from playing, with exact card removal (`qJ`/`qK`,
//!    [`PushFoldHand::exact_values`]), and the result is read from that.
//!
//! Tolerances are 0.0015, 0.004 and 0.008 for a push, a call and an overcall.

use theta_library::structure::stream_sum;
use theta_preflop::betting::{ActionKind, HandSetup};
use theta_preflop::fgs::decision::{PushFoldHand, RangeEv};
use theta_preflop::nash::{icm_value, Bounty};
use theta_runtime::resources;

/// What HRC's "Quick Analyze Settings" dialog (`C_t`) and its preferences supply.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Prizes from first place down.
    pub payouts: Vec<f64>,
    /// Knockout bounty on every player, in the unit of the prizes; 0 for none.
    pub bounty: f64,
    /// Hands whose effective stack is deeper than this many big blinds are skipped (HRC: 10).
    pub max_effective_bb: f64,
    /// HRC's "Strict all-in filter": skip hands in which anybody acted twice
    /// before the flop or anything happened after it (HRC: on).
    pub strict: bool,
    /// Express EQDiff as a fraction of the prizes in play, HRC's "Table
    /// Equity" display (its default); otherwise in the unit of the prizes.
    pub normalize: bool,
    /// EQDiff below this is a mistake (HRC: -0.2%, given here as -0.002).
    pub mistake: f64,
    /// EQDiff below this is a warning (HRC: +0.1%, 0.001).
    pub warning: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            payouts: vec![50.0, 30.0, 20.0],
            bounty: 0.0,
            max_effective_bb: 10.0,
            strict: true,
            normalize: true,
            mistake: -0.002,
            warning: 0.001,
        }
    }
}

/// How HRC colours a reviewed hand (`C_pm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Warning,
    Mistake,
}

/// The review of one hand (`C_pl`).
#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    /// The seats of the decision: the players who put chips in before the
    /// hero and the hero, in action order. One seat: the hero decides
    /// whether to push; two: whether to call the first one's push; three:
    /// whether to overcall.
    pub seats: Vec<usize>,
    /// The hero's hand class.
    pub hero_class: usize,
    /// Whether the hero played (anything but a fold).
    pub played: bool,
    /// What the hero's play gained over the alternative. Infinite when the
    /// hero had no decision to get wrong (big blind, nobody in before him).
    pub eq_diff: f64,
    pub verdict: Verdict,
    /// The decision's range and values; `None` in the infinite case.
    pub result: Option<RangeEv>,
    /// Which stage produced the result: 1 to 3 (see the module text), 0 in the infinite case.
    pub stage: u8,
}

/// A hand's review, or HRC's reason for not reviewing it.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Reviewed(Review),
    Skipped(String),
}

/// Tolerance of the staged search by number of players in the pot (`C_bW_.b_doubleArr`).
const TOLERANCE: [f64; 3] = [0.0015, 0.004, 0.008];

fn verdict(eq_diff: f64, settings: &Settings) -> Verdict {
    if eq_diff < settings.mistake {
        Verdict::Mistake
    } else if eq_diff < settings.warning {
        Verdict::Warning
    } else {
        Verdict::Good
    }
}

/// What the review reads of an imported hand. theta-history parses the hand (`Hand`), [`super::review_hand`]
/// builds this from it. Stacks and blinds are in hundredths of a chip.
#[derive(Debug, Clone)]
pub struct ReviewHand {
    /// The hero's seat, if found.
    pub hero: Option<usize>,
    /// The kinds of the hero's preflop actions, in order.
    pub hero_actions: Vec<ActionKind>,
    /// Big blind, small blind, ante.
    pub blinds: [i64; 3],
    /// The hero's effective stack (`Hand::effective_stack`).
    pub effective_stack: i64,
    /// The hero's hole cards (`Seat::cards`; 0 if unknown).
    pub hero_cards: u64,
    /// Their hand class (`Seat::hand_class`).
    pub hero_class: Option<usize>,
    /// `Hand::is_push_fold` with the settings' `strict`.
    pub push_fold: bool,
    /// Every preflop action: (player, kind), in order.
    pub preflop: Vec<(usize, ActionKind)>,
    /// Players dealt in.
    pub players: usize,
    /// The hand as its history has it (`Hand::setup`), button included.
    pub setup: HandSetup,
}

/// Reviews one hand (`C_bW_.m305_a`).
///
/// `Err` is returned when the three-way equity table (`3wh.dat`) is
/// missing, and for the hands on which HRC's own review dies with an
/// exception and leaves the hand unreviewed (see the text of the error).
pub fn review(hand: &ReviewHand, settings: &Settings) -> Result<Outcome, String> {
    let skipped = |reason: &str| Ok(Outcome::Skipped(reason.to_string()));
    let Some(hero) = hand.hero else { return skipped("Hero seat not found") };
    let hero_actions = &hand.hero_actions;
    if hero_actions.is_empty() {
        return skipped("Hero does not have any decisions in this hand.");
    }
    let blinds = hand.blinds;
    if hand.effective_stack as f64 / blinds[0] as f64 > settings.max_effective_bb {
        return Ok(Outcome::Skipped(format!(
            "Effective stacks are deeper than {:.2}BB",
            settings.max_effective_bb
        )));
    }
    if hand.hero_cards as i64 <= 0 {
        return skipped("Unknown holecards");
    }
    if !hand.push_fold {
        return skipped("Hand action is not push-or-fold.");
    }
    // The players in before the hero, and the hero, in the order they acted.
    // The list ends with the hero's first action, the decision that is reviewed:
    // a player before the hero may act again after him.
    let preflop = &hand.preflop;
    let until = preflop.iter().position(|a| a.0 == hero).map_or(preflop.len(), |p| p + 1);
    let seats: Vec<usize> = preflop[..until]
        .iter()
        .filter(|a| (a.1 != ActionKind::Fold && a.0 < hero) || a.0 == hero)
        .map(|a| a.0)
        .collect();
    if seats.len() > 3 {
        return skipped("More than 3 active players");
    }
    let n = hand.players;
    let hero_class = hand.hero_class.ok_or("the hero's cards are not two cards (HRC fails on this hand)")?;
    let played = hero_actions[0] != ActionKind::Fold;
    if seats.is_empty() || seats == [n - 1] {
        return Ok(Outcome::Reviewed(Review {
            seats,
            hero_class,
            played: true,
            eq_diff: f64::INFINITY,
            verdict: Verdict::Good,
            result: None,
            stage: 0,
        }));
    }

    let mut sign = if played { 1.0 } else { -1.0 };
    let setup = &hand.setup;
    let bounty = (settings.bounty > 0.0).then_some(Bounty::Knockout(settings.bounty));
    let mut solved = PushFoldHand::new(setup, &settings.payouts, bounty.as_ref())?;
    if settings.normalize {
        let total = stream_sum(&icm_value(&settings.payouts, &setup.stacks, bounty.as_ref()));
        sign *= 1.0 / total;
    }
    if seats.windows(2).any(|w| w[1] <= w[0]) {
        return Err("a player acted twice before the hero's decision was complete; \
                    HRC's review fails on such a hand (array index out of bounds) and leaves it unreviewed"
            .to_string());
    }

    solved.folded_before(seats[0]);

    let no_value = || skipped("No valid EQDiff could be calculated.");
    let limit = settings.warning.max(settings.mistake);
    let tolerance = TOLERANCE[seats.len() - 1];
    let scale = (sign as f32).abs();
    let finish = |result: RangeEv, eq_diff: f64, stage: u8| {
        let mut result = result;
        for v in result.ev.iter_mut() {
            *v *= scale;
        }
        Ok(Outcome::Reviewed(Review {
            seats: seats.clone(),
            hero_class,
            played,
            eq_diff,
            verdict: verdict(eq_diff, settings),
            result: Some(result),
            stage,
        }))
    };

    solved.iterate(50);
    let mut stage = 1;
    let mut result = solved.values(&seats);
    let mut eq_diff = sign * result.ev[hero_class] as f64;
    if eq_diff.is_nan() {
        return no_value();
    }
    if eq_diff < limit + 1.5 * tolerance {
        solved.iterate(100);
        stage = 2;
        result = solved.values(&seats);
        eq_diff = sign * result.ev[hero_class] as f64;
        if eq_diff.is_nan() {
            return no_value();
        }
    }
    if !(eq_diff < limit + tolerance) {
        return finish(result, eq_diff, stage);
    }

    solved.iterate(350);
    let result = solved.exact_values(&seats)?;
    let eq_diff = sign * result.ev[hero_class] as f64;
    finish(result, eq_diff, 3)
}

/// Reviews every hand, on [`resources::threads`] threads (`C_cr` with "Use Multi-Threading"); the
/// reviews are independent, so the results do not depend on the threads.
pub fn review_all(hands: &[ReviewHand], settings: &Settings) -> Vec<Result<Outcome, String>> {
    let threads = resources::threads().min(hands.len());
    if threads <= 1 {
        return hands.iter().map(|h| review(h, settings)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Result<Outcome, String>>>> =
        hands.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                resources::as_worker(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(hand) = hands.get(i) else { break };
                    *slots[i].lock().unwrap() = Some(review(hand, settings));
                })
            });
        }
    });
    slots.into_iter().map(|slot| slot.into_inner().unwrap().expect("every hand was reviewed")).collect()
}
