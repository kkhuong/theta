//! The review of imported hands against push/fold Nash ranges, HRC's "Quick Analyze": theta-history reads
//! the hands, this layer takes what the review needs of each ([`review_hand`]) and theta-preflop's FGS review
//! solves it (`theta_preflop::fgs::review`). Refactor phase 4 split it so that the engine does not know hand
//! histories.

use theta_history::Hand;
use theta_preflop::fgs::review::{self, Outcome, ReviewHand, Settings};

pub use theta_preflop::fgs::review::{Review, Verdict};

/// Why a hand is not reviewed: its antes follow no rule the solver has, or its text does not say who posted them (HRC mode takes every player, as HRC does).
fn not_reviewed(hand: &Hand) -> Option<String> {
    let unsaid = !theta_runtime::compat::hrc() && hand.ante_unsaid();
    hand.unsolvable.clone().or_else(|| unsaid.then(|| "the hand does not say who posted its ante".into())).map(|why| format!("not solvable: {why}"))
}

/// What the review reads of `hand` (its filters with the settings' `strict`).
pub fn review_hand(hand: &Hand, settings: &Settings) -> ReviewHand {
    let hero_seat = hand.hero.and_then(|h| hand.seats.get(h));
    ReviewHand {
        hero: hand.hero,
        hero_actions: hand.hero_actions().iter().map(|a| a.kind).collect(),
        blinds: hand.blinds(),
        effective_stack: hand.effective_stack(),
        hero_cards: hero_seat.map_or(0, |s| s.cards),
        hero_class: hero_seat.and_then(|s| s.hand_class()),
        push_fold: hand.is_push_fold(settings.strict),
        preflop: hand.street_actions(0).iter().map(|a| (a.player, a.kind)).collect(),
        players: hand.seats.len(),
        setup: hand.setup(),
        stacks: hand.stacks(),
        skip_sb: hand.skip_sb,
    }
}

/// Reviews one hand (`C_bW_.m305_a`); see [`theta_preflop::fgs::review::review`].
pub fn review(hand: &Hand, settings: &Settings) -> Result<Outcome, String> {
    if let Some(reason) = not_reviewed(hand) {
        return Err(reason);
    }
    review::review(&review_hand(hand, settings), settings)
}

/// Reviews every hand, on [`theta_runtime::resources::threads`] threads; the results do not depend on them.
pub fn review_all(hands: &[Hand], settings: &Settings) -> Vec<Result<Outcome, String>> {
    let spots: Vec<ReviewHand> = hands.iter().filter(|h| not_reviewed(h).is_none()).map(|h| review_hand(h, settings)).collect();
    let mut solved = review::review_all(&spots, settings).into_iter();
    hands
        .iter()
        .map(|h| match not_reviewed(h) {
            Some(reason) => Err(reason),
            None => solved.next().expect("a result for every hand reviewed"),
        })
        .collect()
}
