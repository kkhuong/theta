//! Play: a game's table, its moves and the review.

use super::*;

fn play_view_json(session: u64, v: &theta_play::badugi::PlayView) -> Value {
    let hand = |x: &theta_play::badugi::HandView| json!({"cards": x.cards, "name": x.name, "size": x.size, "live": x.live});
    json!({
        "session": session,
        "hand_no": v.hand_no,
        "street": v.street.word(),
        "phase": v.phase.word(),
        "pot": v.pot,
        "stacks": v.stacks,
        "button": v.button,
        "human": v.human,
        "actor": v.actor,
        "hero": hand(&v.hero),
        "bot": v.shown.iter().flatten().next().filter(|_| v.seats.len() == 2).map(hand),
        "seats": v.seats.iter().map(|s| s.word()).collect::<Vec<_>>(),
        "folded": v.folded,
        "shown": v.shown.iter().map(|x| x.as_ref().map(hand)).collect::<Vec<_>>(),
        "legal": v.legal.iter().map(|a| a.word()).collect::<Vec<_>>(),
        "drawing": v.drawing,
        "draw_hint": v.draw_hint,
        "your_turn": v.your_turn,
        "draw_counts": v.draw_counts,
        "log": v.log,
        "last_iterations": v.last_iterations,
        "last_exploitability": v.last_exploitability,
        "last_pot": v.last_pot,
        "draws_done": v.draws_done,
        "drew": v.drew(),
        "last_off": v.last_exploitability.filter(|_| v.last_pot > 0.0).map(|x| x / v.last_pot),
        "bot_training": v.bot_training,
        "bunching": if v.seats.len() == 2 { NO_BUNCHING } else { FOLDED_APART },
        "cap": v.cap,
        "bot_kind": v.bot_kind.word(),
        "bot_status": v.bot_status,
    })
}

fn play_output(session: u64, v: theta_play::badugi::PlayView) -> Output {
    let text = format!(
        "hand {} · {} · {} · pot {} · you {} ({}) · {}",
        v.hand_no,
        v.street,
        v.phase,
        v.pot,
        v.hero.cards,
        v.hero.name,
        if v.your_turn { "your turn" } else { "waiting" }
    );
    Output {
        json: play_view_json(session, &v),
        text,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BadugiPlayNewArgs {
    seed: u64,
    #[serde(default)]
    bot: Option<Bot>,
    #[serde(default = "two")]
    players: usize,
    stack_bb: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Bot {
    Quick,
    Blueprint,
    Table,
}

pub(super) fn badugi_play_new_op(a: BadugiPlayNewArgs) -> Result<Output, Error> {
    use theta_play::badugi::{Game, HuPlay, TablePlay};
    let usual = if a.players == two() && a.stack_bb.is_none() {
        Bot::Quick
    } else {
        Bot::Table
    };
    let game = match a.bot.unwrap_or(usual) {
        Bot::Table => {
            let (table, ..) = table_asked(a.players, a.stack_bb)?;
            let strategy = library::strategy(table)?;
            let strategy = strategy.ok_or_else(|| {
                err!(
                    "this computer has no trained strategy for {} players with {} big blinds each ({}); badugi_study says which there are",
                    table.players,
                    table.big_blinds,
                    table.file()
                )
            })?;
            TablePlay::new(a.seed, strategy).map(Game::Table)
        }
        _ if a.players != two() || a.stack_bb.is_some() => {
            return Err(err!(
                "bot: quick and blueprint play heads-up with 20 big blinds; any other table has bot \"table\""
            ))
        }
        Bot::Quick => HuPlay::new(a.seed).map(Game::HeadsUp),
        Bot::Blueprint => HuPlay::with_blueprint(a.seed).map(Game::HeadsUp),
    }
    .map_err(Error::from_cause)?;
    let view = game.view();
    let id = theta_play::badugi::sessions::open(game);
    Ok(play_output(id, view))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BadugiPlayActArgs {
    session: u64,
    action: String,
}

fn parse_play_bet(s: &str) -> Result<theta_draw::rules::BetAction, Error> {
    theta_draw::rules::BetAction::parse(s).ok_or_else(|| err!("unknown action {s}"))
}

fn with_play<T>(
    session: u64,
    f: impl FnOnce(&mut theta_play::badugi::Game) -> Result<T, theta_play::badugi::PlayError>,
) -> Result<T, Error> {
    theta_play::badugi::sessions::with(session, f).map_err(Error::from_cause)
}

pub(super) fn badugi_play_act_op(a: BadugiPlayActArgs) -> Result<Output, Error> {
    let action = parse_play_bet(&a.action)?;
    let view = with_play(a.session, |g| {
        g.human_bet(action)?;
        Ok(g.view())
    })?;
    Ok(play_output(a.session, view))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BadugiPlayDrawArgs {
    session: u64,
    discard: String,
}

pub(super) fn badugi_play_draw_op(a: BadugiPlayDrawArgs) -> Result<Output, Error> {
    let view = with_play(a.session, |g| {
        g.human_discard(&a.discard)?;
        Ok(g.view())
    })?;
    Ok(play_output(a.session, view))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BadugiPlaySessionArgs {
    session: u64,
}

pub(super) fn badugi_play_next_op(a: BadugiPlaySessionArgs) -> Result<Output, Error> {
    let view = with_play(a.session, |g| {
        g.deal_next()?;
        Ok(g.view())
    })?;
    Ok(play_output(a.session, view))
}

pub(super) fn badugi_play_state_op(a: BadugiPlaySessionArgs) -> Result<Output, Error> {
    let view = with_play(a.session, |g| Ok(g.view()))?;
    Ok(play_output(a.session, view))
}

/// The chips lost in the decisions that could be judged, how many those are, and how many are left out of the sum.
fn added_up(r: &[theta_play::badugi::Reviewed]) -> (f64, usize, usize) {
    let losses: Vec<f64> = r.iter().filter_map(|x| x.loss).collect();
    (losses.iter().sum(), losses.len(), r.len() - losses.len())
}

pub(super) fn badugi_play_review_op(a: BadugiPlaySessionArgs) -> Result<Output, Error> {
    let r = with_play(a.session, |g| g.review())?;
    let (total, judged, unjudged) = added_up(&r);
    let list: Vec<Value> = r
        .iter()
        .map(|x| {
            json!({
                "street": x.street.word(), "draw": x.draw, "pot": x.pot, "cards": x.cards, "action": x.action, "source": x.source.word(),
                "loss": x.loss, "error": x.error, "off": x.off, "verdict": x.verdict, "words": x.verdict.words(), "outside_choices": x.outside_choices, "rough": x.rough,
                "options": x.options.iter().map(|(a, f, v)| json!({"action": a, "freq": f, "value": v})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut text: Vec<String> = r
        .iter()
        .map(|x| {
            let loss = x
                .loss
                .map_or(String::new(), |l| format!(", loses {l:.2} chips"));
            let opts = x
                .options
                .iter()
                .map(|(a, f, v)| format!("{a} {:.0}% of the time ({v:+.2})", f * 100.0))
                .collect::<Vec<_>>()
                .join(", ");
            let outside = if x.outside_choices {
                " (outside the solver's choices)"
            } else {
                ""
            };
            format!(
                "{} {} {}: {}{outside}{loss} [{}] {opts}",
                x.street,
                x.cards,
                x.action,
                x.verdict.name(),
                x.source
            )
        })
        .collect();
    text.push(format!(
        "total loss {total:.2} chips in {judged} judged decisions, {unjudged} not judged"
    ));
    let mut out = Output {
        json: json!({"decisions": list, "total_loss": total, "judged": judged, "not_judged": unjudged}),
        text: text.join("\n"),
    };
    badugi_quality::of_a_review(&r).put(&mut out.json, &mut out.text);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_review_says_how_many_decisions_its_sum_leaves_out() {
        use theta_play::badugi::{JudgedBy, Reviewed, Verdict};
        let one = |loss: Option<f64>| Reviewed {
            street: theta_draw::rules::Street::PreDraw,
            draw: false,
            pot: 15,
            cards: String::new(),
            action: String::new(),
            source: JudgedBy::Nothing,
            options: vec![],
            loss,
            error: 0.0,
            off: None,
            verdict: Verdict::NotJudged,
            outside_choices: false,
            rough: false,
        };
        let all = [one(Some(2.0)), one(None), one(Some(0.0)), one(Some(1.5))];
        assert_eq!(super::added_up(&all), (3.5, 3, 1));
        assert_eq!(super::added_up(&[one(None)]), (0.0, 0, 1));
    }
}
