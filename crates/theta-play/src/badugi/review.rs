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

pub(super) enum Judge {
    Round(Arc<LastRound>, Vec<usize>),
    Blueprint(Arc<Blueprint>, usize),
    None,
}

/// One decision of the human, kept for review.
pub(super) struct Taken {
    pub(super) street: Street,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    SmallMistake,
    Mistake,
    /// A discard the solver was never offered.
    OutsideChoices,
    NotJudged,
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Good => "good",
            Verdict::SmallMistake => "small mistake",
            Verdict::Mistake => "mistake",
            Verdict::OutsideChoices => "outside the solver's choices",
            Verdict::NotJudged => "not judged",
        }
    }
}

theta_draw::shown_by_word!(JudgedBy, Verdict);

/// One reviewed decision. Values are net chips for the human.
#[derive(Clone, Debug)]
pub struct Reviewed {
    pub street: Street,
    pub draw: bool,
    pub cards: String,
    pub action: String,
    pub source: JudgedBy,
    /// Action, how often the solver takes it, its value.
    pub options: Vec<(String, f64, f64)>,
    /// Value of the best option less the value of the one taken; 0 when too small to tell
    /// apart. None when not judged.
    pub loss: Option<f64>,
    /// Sampling error of the values; 0 for exact ones.
    pub error: f64,
    /// Judged by the exact solve of the last round: what a player could still win there by playing otherwise, as a share of its pot.
    pub off: Option<f64>,
    pub verdict: Verdict,
    /// The strategy never comes here with this hand, so what it makes of it is rough.
    pub rough: bool,
}

impl Reviewed {
    /// The decision `act` with `hole`, before anybody judged it.
    pub(super) fn not_yet(street: Street, hole: [Card; 4], act: Act) -> Self {
        Reviewed {
            street,
            draw: matches!(act, Act::Draw(_)),
            cards: hand_text(hole),
            action: act_word(hole, act),
            source: JudgedBy::Nothing,
            options: vec![],
            loss: None,
            error: 0.0,
            off: None,
            verdict: Verdict::NotJudged,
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
    let mut r = Reviewed::not_yet(t.street, t.hole, t.act);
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
pub(super) fn judge(r: &mut Reviewed) {
    let Some(mine) = r.options.iter().find(|o| o.0 == r.action) else {
        r.verdict = Verdict::OutsideChoices;
        return;
    };
    let best = r
        .options
        .iter()
        .map(|o| o.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let loss = best - mine.2;
    r.loss = Some(loss);
    // By value alone: where a strategy was hardly trained, how often it takes an action says nothing.
    r.verdict = if loss <= (2.0 * r.error).max(0.5) {
        r.loss = Some(0.0);
        Verdict::Good
    } else if loss < 5.0 {
        Verdict::SmallMistake
    } else {
        Verdict::Mistake
    };
}
