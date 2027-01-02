//! The review of a finished hand: what each decision of the human was worth against the best one.

use std::sync::Arc;
use theta_cards::badugi::hand_text;
use theta_cards::cards::Card;
use theta_draw::hands::combos;
use theta_draw::hands::draw_value::discard_text;
use theta_draw::rules::Street;
use theta_draw::solve::blueprint::Blueprint;
use theta_draw::solve::last_round::LastRound;
use theta_draw::solve::tree::Act;
use theta_grade::verdict::{self, Choice, Verdict};

pub(super) enum Judge {
    Round(Arc<LastRound>, Vec<usize>),
    Blueprint(Arc<Blueprint>, usize),
    None,
}

/// One decision of the human, kept for review.
pub(super) struct Taken {
    pub(super) street: Street,
    /// Chips in the pot before it.
    pub(super) pot: u32,
    pub(super) hole: [Card; 4],
    pub(super) dead: u64,
    pub(super) act: Act,
    pub(super) judge: Judge,
    pub(super) opp: Vec<f32>,
}

/// What a decision was judged by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JudgedBy {
    /// The exact solve of the last round.
    ExactRound,
    /// A solve of an earlier round that takes the rest as checked down.
    CheckDown,
    Blueprint,
    /// The table's trained strategy, played out many times.
    Table,
    Nothing,
}

impl JudgedBy {
    pub fn word(self) -> &'static str {
        match self {
            JudgedBy::ExactRound => "exact",
            JudgedBy::CheckDown => "check-down",
            JudgedBy::Blueprint => "blueprint",
            JudgedBy::Table => "table",
            JudgedBy::Nothing => "none",
        }
    }
}

theta_draw::shown_by_word!(JudgedBy);

/// One reviewed decision. Values are net chips for the human.
#[derive(Clone, Debug)]
pub struct Reviewed {
    pub street: Street,
    pub draw: bool,
    /// Chips in the pot before it.
    pub pot: u32,
    pub cards: String,
    pub action: String,
    pub source: JudgedBy,
    /// Action, how often the solver takes it, its value.
    pub options: Vec<(String, f64, f64)>,
    /// Value of the best option less the value of the one taken; 0 for one that is as good
    /// as the best. None when not judged.
    pub loss: Option<f64>,
    /// Sampling error of the values; 0 for exact ones.
    pub error: f64,
    /// Judged by the exact solve of the last round: what a player could still win there by playing otherwise, as a share of its pot.
    pub off: Option<f64>,
    pub verdict: Verdict,
    /// Not judged, for it is a discard the solver was never offered.
    pub outside_choices: bool,
    /// The strategy never comes here with this hand, so what it makes of it is rough.
    pub rough: bool,
}

impl Reviewed {
    /// The decision `act` with `hole`, before anybody judged it.
    pub(super) fn not_yet(street: Street, pot: u32, hole: [Card; 4], act: Act) -> Self {
        Reviewed {
            street,
            draw: matches!(act, Act::Draw(_)),
            pot,
            cards: hand_text(hole),
            action: act_word(hole, act),
            source: JudgedBy::Nothing,
            options: vec![],
            loss: None,
            error: 0.0,
            off: None,
            verdict: Verdict::NotJudged,
            outside_choices: false,
            rough: false,
        }
    }
}

pub(super) fn act_word(hole: [Card; 4], a: Act) -> String {
    match a {
        Act::Bet(b) => b.word().into(),
        Act::Draw(0) => "stand pat".into(),
        Act::Draw(m) => format!("throw {}", discard_text(hole, m)),
    }
}

pub(super) fn review_one(t: &Taken, samples: usize, seed: u64) -> Reviewed {
    // The bot cannot hold a card the human threw.
    let opp: Vec<f64> = t
        .opp
        .iter()
        .zip(combos())
        .map(|(&x, c)| if c.mask & t.dead == 0 { x as f64 } else { 0.0 })
        .collect();
    let mut r = Reviewed::not_yet(t.street, t.pot, t.hole, t.act);
    let judged = match &t.judge {
        Judge::None => None,
        Judge::Round(g, line) => (|| {
            let st = g.strategy_for(g.follow(line).ok()?, t.hole).ok()?;
            let v = g.action_values(line, t.hole, &opp).ok()?;
            Some((
                if t.street == Street::Draw3 {
                    JudgedBy::ExactRound
                } else {
                    JudgedBy::CheckDown
                },
                st.iter()
                    .zip(v)
                    .map(|(s, v)| (s.0.word().to_string(), s.1, v.1))
                    .collect::<Vec<_>>(),
                0.0,
            ))
        })(),
        Judge::Blueprint(b, n) => (|| {
            let st = b.strategy(*n, t.hole)?;
            let v = b.values(*n, t.hole, t.dead, &opp, samples, seed)?;
            let err = v.iter().map(|x| x.2).fold(0.0, f64::max);
            Some((
                JudgedBy::Blueprint,
                st.iter()
                    .zip(v)
                    .map(|(s, v)| (act_word(t.hole, s.0), s.1, v.1))
                    .collect(),
                err,
            ))
        })(),
    };
    let Some((source, options, err)) = judged else {
        return r;
    };
    r.source = source;
    r.error = err;
    r.options = options;
    judge(&mut r);
    r
}

/// What the action taken loses against the best of the options, and what to call that.
pub(super) fn judge(reviewed: &mut Reviewed) {
    let Some(chosen) = reviewed
        .options
        .iter()
        .position(|option| option.0 == reviewed.action)
    else {
        reviewed.outside_choices = true;
        return;
    };
    let strategy: Vec<f64> = reviewed.options.iter().map(|option| option.1).collect();
    let evs: Vec<Option<f64>> = reviewed
        .options
        .iter()
        .map(|option| Some(option.2))
        .collect();
    let graded = verdict::judge(&Choice {
        strategy: &strategy,
        evs: &evs,
        chosen,
        pot: Some(f64::from(reviewed.pot)),
        standard_error: reviewed.error,
        // By value alone: where a strategy was hardly trained, how often it takes an action says nothing.
        fixed: true,
    });
    reviewed.verdict = graded.verdict;
    reviewed.loss = match graded.verdict {
        Verdict::Mistake => graded.ev_loss,
        _ => graded.ev_loss.map(|_| 0.0),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_draw::rules::BetAction;

    /// A call that loses `loss` chips against a raise, in a pot of 100 chips.
    fn called(loss: f64, error: f64) -> (Verdict, Option<f64>) {
        let mut reviewed =
            Reviewed::not_yet(Street::Draw3, 100, [0, 1, 2, 3], Act::Bet(BetAction::Call));
        let option = |act, often, value| (act_word([0, 1, 2, 3], Act::Bet(act)), often, value);
        reviewed.options = vec![
            option(BetAction::Call, 0.9, 20.0 - loss),
            option(BetAction::Raise, 0.1, 20.0),
        ];
        reviewed.error = error;
        judge(&mut reviewed);
        (reviewed.verdict, reviewed.loss)
    }

    /// The one rule's limit: 1 % of the pot or twice the sampling error, the larger; how often the strategy calls changes nothing.
    #[test]
    fn a_loss_counts_from_one_percent_of_the_pot_or_what_sampling_can_tell() {
        assert_eq!(called(0.0, 0.0), (Verdict::Best, Some(0.0)));
        assert_eq!(called(0.9, 0.0), (Verdict::Close, Some(0.0)));
        assert_eq!(called(1.5, 0.0), (Verdict::Mistake, Some(1.5)));
        assert_eq!(called(1.5, 1.0), (Verdict::Close, Some(0.0)));
        assert_eq!(called(2.5, 1.0), (Verdict::Mistake, Some(2.5)));
    }
}
