//! From one decision on: how exact the solution is there, and solving on from there alone.
//!
//! - `postflop_accuracy_at`: what each player could still win from this decision on by playing otherwise, in % of the pot there (the number a solve
//!   shows is of the whole hand), how often the hand comes there, and the mark of a decision the solver hardly worked on.
//! - `postflop_solve_on`: the turn or river from this decision on solved by itself and put into the hand. Each player's play is solved against a
//!   player who may also come with other hands than he does now (`Entrance::Guarded`), so that the whole hand gets no less exact; that is measured,
//!   and where it is not so the hand stays as it was.
//!
//! The engine's part is `theta_postflop::solver::cut_out`; why it is done so, and what it measured: docs/design/solve_on_from_here_2027-01-01.md.

use super::action::DecisionAt;
use super::aim::{Goal, LEAST, OF_A_NEW_SOLVE, OF_THE_CALL, REACHED};
use super::lock::compare_nodes;
use super::*;
use crate::postflop::PerPlayer;
use crate::rare_words::{self, TooLittle};
use crate::rarespots::lines::{reached_text, Mark};
use crate::worst_gain::Sides;
use theta_postflop::solver::cut_out::{CutOut, GainsAt};
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::quality::ROUGH_GAIN_PCT;

/// The hands that come to a decision are to be trusted when the whole hand is this exact, % of the pot, and two menus are told apart when each solve is. Stricter than
/// [`ROUGH_GAIN_PCT`], which says whether a decision is solved at all.
pub(super) const SOLVED_PCT: f64 = 1.0;
/// Iterations between two looks at how exact it is.
pub(super) const LOOK_EVERY: u32 = 25;
/// What the whole hand may be less exact than before, % of the pot: a rounding.
const ROUNDING_PCT: f64 = 1e-3;

/// How exact the solution is at a decision.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Exactness {
    /// What each player could still win from here on, in the EVs' unit.
    /// Null, as the numbers below, where no two hands of the ranges come here together.
    gain: Option<PerPlayer>,
    /// The mean of the two, % of the pot here; the larger and whose strategy leaves it open are beside it, as a solve has them of the whole hand.
    exploitability_pct: Option<f64>,
    #[serde(flatten)]
    sides: Sides,
    /// The pot here, chips and in the EVs' unit.
    pot: f64,
    pub pot_value: Option<f64>,
    /// The share of each player's hands that come here, and how often the betting does (both multiplied; the cards given).
    comes: PerPlayer,
    reached: f64,
    reached_text: String,
    pub mark: Option<Mark>,
    /// What the mark means.
    mark_text: Option<&'static str>,
}

impl Exactness {
    fn of(at: &GainsAt, spot: &Spot) -> Exactness {
        let worth = PotScale {
            pot: spot.worth().said(spot.worth_of(at.pot)),
            ..spot.worth()
        };
        let sides = at.gain.map_or(Sides::default(), |gain| {
            Sides::of(
                gain,
                worth,
                &bunching::two_seats(spot.kept.typed.as_deref()),
            )
        });
        let reached = at.reached();
        let here = Exactness {
            gain: at.gain.map(PerPlayer::from),
            exploitability_pct: at
                .gain
                .and_then(|[oop, ip]| worth.pct((oop + ip) / 2.0)),
            sides,
            pot: at.pot,
            pot_value: worth.pot,
            comes: at.comes.into(),
            reached,
            reached_text: reached_text(reached),
            mark: None,
            mark_text: None,
        };
        let mark = Mark::of(reached, here.is_solved());
        let means = |mark| rare_words::in_full(mark, at.gain.is_none(), TooLittle::Work);
        Exactness {
            mark,
            mark_text: mark.map(means),
            ..here
        }
    }

    /// Whether the decision itself is solved, however often the betting comes here. (Not where nobody comes.)
    pub fn is_solved(&self) -> bool {
        self.largest_pct() <= ROUGH_GAIN_PCT
    }

    /// (No number where nobody comes.)
    pub fn largest_pct(&self) -> f64 {
        self.sides
            .worst_gain
            .as_ref()
            .map_or(f64::NAN, |side| side.gain_pct)
    }

    /// Refuses a decision nobody comes to, where there are no ranges to solve for.
    pub fn refuse_if_nobody_comes(&self) -> Result<(), Error> {
        match self.gain {
            Some(_) => Ok(()),
            None => Err("nobody gets to this decision by the play of the solved hand: there are no ranges to solve it for, and the numbers shown there are leftovers. A nodelock that takes this line gives it ranges".into()),
        }
    }

    pub fn text(&self) -> String {
        let Some(mean) = self.exploitability_pct else {
            return rare_words::NOBODY_GETS_HERE.into();
        };
        let mark = self
            .mark_text
            .map_or(String::new(), |means| format!(". {means}"));
        format!(
            "{mean:.3}% of the pot here{}; the betting comes here {} of the time{mark}",
            self.sides.beside(mean, 3),
            self.reached_text
        )
    }
}

/// How exact the whole hand is.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Whole {
    pub exploitability_pct: f64,
    #[serde(flatten)]
    sides: Sides,
    /// What each player can win at most against the other's strategy, in the EVs' unit.
    best_response: PerPlayer,
}

impl Whole {
    pub fn of(spot: &Spot) -> Whole {
        Whole {
            exploitability_pct: spot.exploitability_pct(),
            sides: spot.sides(),
            best_response: spot.results.mes.into(),
        }
    }

    /// Whether the hands that come to its decisions, and so the EVs there, are those of a hand that is not solved yet, however exact a decision is.
    pub fn is_loose(&self) -> bool {
        self.exploitability_pct > SOLVED_PCT
    }

    fn is_worse_than(&self, before: &Whole) -> bool {
        let numbers = |whole: &Whole| {
            [
                whole.exploitability_pct,
                whole
                    .sides
                    .worst_gain
                    .as_ref()
                    .map_or(f64::INFINITY, |side| side.gain_pct),
            ]
        };
        numbers(self)
            .iter()
            .zip(numbers(before))
            .any(|(now, was)| *now > was + ROUNDING_PCT)
    }

    /// What to know of a decision that is exact where the hand is not. (Measured: play there gets nearer to that of the solved hand, the EVs do not.)
    /// Not at the first decision, whose ranges are those the spot was given.
    fn ranges_text(&self, path: &str) -> Option<String> {
        (path != FIRST && self.is_loose()).then(|| format!("The hands that get here are from a hand that is still {}. Solve the whole hand further for EVs to trust.", crate::mode::off_text(self.exploitability_pct)))
    }
}

/// Refuses a spot whose strategies are not those of one solve.
pub(super) fn of_one_solve(spot: &Spot) -> Result<(), Error> {
    exploit::fast_only(spot)?;
    if spot.engine.trust()?.is_some() {
        return Err("the spot is solved with a trusted read (postflop_trust), where a player's gain at one decision is not measured".into());
    }
    if !spot.nodelocks.incentives.is_empty() {
        return Err("a decision of this spot has a bonus on an action (postflop_incentives), which the gains at one decision do not count: take the bonus off first".into());
    }
    match &spot.kept.stale {
        Some(why) => Err(err!(
            "the strategies are not those of the spot as it stands: {why}"
        )),
        None => Ok(()),
    }
}

/// The decision a call names, as a path and in words, of a spot whose play is one solve's.
pub(super) fn named(
    spot: &mut Spot,
    line: &str,
) -> Result<(String, Vec<String>, DecisionAt), Error> {
    of_one_solve(spot)?;
    let (path, line) = super::resolve(spot, line)?;
    let at = spot.decision_at(&path)?;
    Ok((path, line, at))
}

/// An accuracy a part can be solved to, % of the pot at the decision.
pub(super) fn accuracy_asked(accuracy: f64) -> Result<f64, Error> {
    if accuracy.is_finite() && accuracy > 0.0 {
        Ok(accuracy)
    } else {
        Err("accuracy: a % of the pot above 0".into())
    }
}

/// The most iterations of a part.
pub(super) fn iterations_asked(most: u32) -> Result<u32, Error> {
    match most {
        0 => Err("max_iterations: at least 1".into()),
        most => Ok(most),
    }
}

/// Whether the part from `path` on can be solved by itself: on a flop it is nearly the whole hand.
pub(super) fn past_the_flop(spot: &Spot, path: &str) -> bool {
    crate::mode::board_cards(&spot.board) > 3 || path.split(':').any(lock::is_card_name)
}

// ---------------------------------------------------------------- postflop_accuracy_at

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AccuracyArgs {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    line: String,
}

/// The path of a spot's first decision.
pub(super) const FIRST: &str = "r:0";

/// Refuses a file of three players or more, in the same words everywhere here.
fn refuse_multiway(file: &str) -> Result<(), Error> {
    match is_multiway_file(file) {
        true => Err(multiway_file().error(format!("{file} is a pot with three or more players: how exact one decision is, solving on from there and other sizes there are for two players only so far"))),
        false => Ok(()),
    }
}

/// The spot of an operation that only reads it: an open one, or that of a file.
pub(super) fn spot_to_read(
    handle: &Option<String>,
    file: &Option<String>,
) -> Result<(String, Arc<Mutex<Spot>>), Error> {
    if let (None, Some(file)) = (handle, file) {
        refuse_multiway(file)?;
    }
    Ok(spot_for(handle, file)?)
}

/// The properties every operation here has: the spot and the decision.
pub(super) fn place() -> Value {
    json!({
        "handle": {"type": "string", "description": "A spot solved by postflop_solve (or loaded)."},
        "line": {"type": "string", "description": "The decision, as postflop_node's line (\"\" = the first decision)."},
    })
}

/// Of an operation that only reads the spot.
pub(super) fn file_to_read() -> Value {
    json!({"type": "string", "description": "Instead of handle: a saved .theta file, as postflop_node's."})
}

pub fn accuracy_schema() -> Value {
    let mut properties = place();
    properties["file"] = file_to_read();
    json!({"type": "object", "additionalProperties": false, "required": ["line"], "properties": properties})
}

#[derive(Serialize)]
struct AccuracyAt {
    handle: String,
    path: String,
    line: Vec<String>,
    here: Exactness,
    whole: Whole,
    /// postflop_solve_on takes this decision: it is on a turn or a river, hands come there, and the spot can be solved on at all.
    can_solve_on: bool,
    /// To what, where the call names nothing.
    solve_on: SolveOnTo,
    /// [`Whole::ranges_text`], where the decision itself is solved.
    ranges_text: Option<String>,
}

pub fn accuracy_at(args: &Value) -> Result<Output, Error> {
    let asked: AccuracyArgs = crate::parse(args)?;
    let (handle, spot) = spot_to_read(&asked.handle, &asked.file)?;
    let mut spot = spot.lock().unwrap();
    let (path, line, _) = named(&mut spot, &asked.line)?;
    let here = exactness(&spot, &path)?;
    spot.engine.release_pool();
    let can_solve_on = past_the_flop(&spot, &path)
        && here.gain.is_some()
        && spot.engine.may_edit_locks().is_ok()
        && may_solve_on(&spot, 1).is_ok();
    let whole = Whole::of(&spot);
    let ranges_text = whole
        .ranges_text(&path)
        .filter(|_| here.is_solved());
    let text = [
        Some(format!("{path}: {}", here.text())),
        ranges_text.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n");
    Ok(Output {
        json: json!(AccuracyAt {
            can_solve_on,
            solve_on: SolveOnTo::of(spot.goal(None, None)),
            handle,
            path,
            line,
            here,
            whole,
            ranges_text
        }),
        text,
    })
}

pub(super) fn exactness(spot: &Spot, path: &str) -> Result<Exactness, Error> {
    let at = spot.engine.with_game_on(spot.threads, |game| {
        game.unshare_along(path).and_then(|()| game.gains_at(path))
    })??;
    Ok(Exactness::of(&at, spot))
}

// ---------------------------------------------------------------- postflop_solve_on

/// What a decision is solved on to: the numbers of the solve the spot was made by, as every operation that solves it again ([`Goal`]).
#[derive(Serialize)]
struct SolveOnTo {
    /// % of the pot at the decision.
    accuracy: f64,
    accuracy_from: &'static str,
    max_iterations: u64,
    /// "to 0.025% of the pot here, as this hand was solved".
    to_text: String,
}

impl SolveOnTo {
    fn of(goal: Goal) -> SolveOnTo {
        let why = match goal.from {
            OF_THE_CALL => "as asked",
            REACHED => "what this hand had reached",
            LEAST => "the least there is",
            OF_A_NEW_SOLVE => "as a new solve",
            _ => "as this hand was solved",
        };
        SolveOnTo {
            accuracy: goal.accuracy,
            accuracy_from: goal.from,
            max_iterations: goal.max,
            to_text: format!(
                "to {}% of the pot here, {why}",
                crate::mode::three_digits(goal.accuracy)
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SolveOnArgs {
    #[serde(default)]
    handle: Option<String>,
    /// Not in the schema: refused, in words that say what to do with a file.
    #[serde(default)]
    file: Option<String>,
    line: String,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    max_iterations: Option<u32>,
}

pub fn solve_on_schema() -> Value {
    let mut properties = place();
    properties["accuracy"] = json!({"type": "number", "description": "Solve until neither player's mistake from here on is above this % of the pot here. Default: what the spot was solved to (0.05 stays 0.05); a spot that ran its iterations out: what it had reached."});
    properties["max_iterations"] = json!({"type": "integer", "minimum": 1, "description": "Most iterations. Default: the spot's own limit, at least 2000 on a flop and 1200 on a turn or a river."});
    json!({"type": "object", "additionalProperties": false, "required": ["handle", "line"], "properties": properties})
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Ending {
    /// The new play is in the hand.
    PutIn,
    /// It was as exact as asked before.
    ExactAlready,
    /// The hand would have been worse, or no better here: it is as it was.
    LeftAsItWas,
    Cancelled,
}

impl Ending {
    /// In a sentence, for the answer and the app.
    fn said(self, path: &str) -> &'static str {
        match self {
            Ending::PutIn if path == FIRST => "Solved on from here.",
            Ending::PutIn => "Solved on from here. The rest of the hand is as it was.",
            Ending::ExactAlready => "This decision is as exact as that already: nothing to solve.",
            Ending::LeftAsItWas => "Solved on from here, the whole hand would have been less exact, or this decision no more exact: it is left as it was.",
            Ending::Cancelled => "Stopped: the hand is as it was.",
        }
    }
}

#[derive(Serialize)]
struct SolvedOn {
    handle: String,
    path: String,
    line: Vec<String>,
    ending: Ending,
    /// [`Ending::said`].
    said: &'static str,
    /// The accuracy it was to have, and whether the play that was put in has it. (Guarded play can leave more: what it would have to give
    /// up to close the rest, another hand would take.)
    #[serde(flatten)]
    to: SolveOnTo,
    reached: bool,
    /// The iterations ended before the new play was as exact as asked.
    ran_out: bool,
    /// It was solved against a player who may also come with other hands: what is left open is what closing would give to those.
    guarded: bool,
    iterations: u32,
    elapsed_ms: u64,
    before: Exactness,
    after: Exactness,
    whole_before: Whole,
    whole_after: Whole,
    /// [`Whole::ranges_text`], where the decision is as exact as it gets.
    ranges_text: Option<String>,
    /// As postflop_lock's and postflop_node's; the spot's, as postflop_solve's.
    compare: Value,
    node: Value,
    results: Value,
}

pub(super) fn stopped() -> std::sync::Arc<dyn Fn() -> bool + Send + Sync> {
    theta_runtime::control::current()
        .unwrap_or_default()
        .stopped()
}

/// What solving on from `path` holds at once: its parts, and the hand's own numbers there to go back to.
fn bytes_to_solve_on(game: &theta_postflop::Game, path: &str) -> Result<u64, Error> {
    let copies = game.safe_parts(path)?.len() as u64 + 1;
    Ok(copies * game.cut_out_bytes(path, &[])?)
}

/// Refuses to solve from `path` on where the `need` bytes that takes do not fit the memory.
pub(super) fn refuse_if_too_big(path: &str, need: u64) -> Result<(), Error> {
    match theta_runtime::resources::memory_limit(None) {
        Some(limit) if need > limit => {
            let [need, limit] = [need, limit].map(|bytes| bytes as f64 / 1e6);
            Err(said::memory(need, limit).error(format!(
                "solving from {path} on needs {need:.0} MB, above the memory limit of {limit:.0} MB (THETA_MEMORY_MB, or the memory available): raise the limit, or begin further on in the hand"
            )))
        }
        _ => Ok(()),
    }
}

/// How exact the decision and the whole hand are, and the play at the decision: read before and after.
struct Reading {
    here: Exactness,
    whole: Whole,
    /// Each player's EV of the whole hand.
    ev: [f64; 2],
    node: action::Node,
}

impl Reading {
    fn of(spot: &mut Spot, path: &str, line: &[String]) -> Result<Reading, Error> {
        Ok(Reading {
            here: exactness(spot, path)?,
            whole: Whole::of(spot),
            ev: spot.results.ev,
            node: read_node(spot, path, line.to_vec(), false)?,
        })
    }
}

pub fn solve_on(args: &Value) -> Result<Output, Error> {
    let asked: SolveOnArgs = crate::parse(args)?;
    if let Some(file) = &asked.file {
        refuse_multiway(file)?;
        return Err("solving on changes the spot, so it takes an open one: open the file with postflop_load and give its handle".into());
    }
    let (handle, spot) = spot_to_read(&asked.handle, &None)?;
    let mut spot = spot.lock().unwrap();
    let (path, line, _) = named(&mut spot, &asked.line)?;
    spot.engine.may_edit_locks()?;
    may_solve_on(&spot, 1)?;
    let goal = spot.goal(asked.accuracy, asked.max_iterations.map(u64::from));
    let (accuracy, cap) = (
        accuracy_asked(goal.accuracy)?,
        iterations_asked(u32::try_from(goal.max).unwrap_or(u32::MAX))?,
    );
    if !past_the_flop(&spot, &path) {
        return Err("solving on from here is for a turn or a river: from a decision on the flop it is nearly the whole hand, which postflop_resolve solves on".into());
    }
    let started = Instant::now();
    let before = Reading::of(&mut spot, &path, &line)?;
    before.here.refuse_if_nobody_comes()?;
    let Attempt {
        ending,
        iterations,
        ran_out,
        guarded,
    } = if before.here.largest_pct() <= accuracy {
        Attempt::nothing_done(Ending::ExactAlready)
    } else {
        let need = spot
            .engine
            .with_game(|game| bytes_to_solve_on(game, &path))??;
        refuse_if_too_big(&path, need)?;
        try_to_solve_on(&mut spot, &path, accuracy, cap, &before.here)?
    };
    spot.engine.release_pool();
    spots().set_bytes(&handle, spot.resident_bytes());
    let after = Reading::of(&mut spot, &path, &line)?;
    if ending == Ending::PutIn {
        note_the_change(&spot, &path, &before.here, &after.here)?;
    }
    let ranges_text = after
        .whole
        .ranges_text(&path)
        .filter(|_| matches!(ending, Ending::PutIn | Ending::ExactAlready));
    let to = SolveOnTo::of(goal);
    let text = format!(
        "{path}: {} ({})\nbefore: {}\nnow:    {}\nthe whole hand: {:.3}% -> {:.3}% of the pot exploitable on average{}",
        ending.said(&path), to.to_text, before.here.text(), after.here.text(), before.whole.exploitability_pct, after.whole.exploitability_pct,
        ranges_text.as_ref().map_or(String::new(), |text| format!("\n{text}"))
    );
    let done = SolvedOn {
        said: ending.said(&path),
        handle,
        path,
        line,
        ending,
        to,
        reached: after.here.largest_pct() <= accuracy,
        ran_out,
        guarded,
        iterations,
        elapsed_ms: started.elapsed().as_millis() as u64,
        compare: compare_nodes(&before.node, &after.node, before.ev, after.ev),
        before: before.here,
        after: after.here,
        whole_before: before.whole,
        whole_after: after.whole,
        ranges_text,
        node: after.node.json,
        results: results_json(&spot),
    };
    let mut json = json!(done);
    theta_runtime::control::mark_stopped(&mut json, ending == Ending::Cancelled);
    Ok(Output { json, text })
}

/// The spot's files say that one decision was solved on.
fn note_the_change(
    spot: &Spot,
    path: &str,
    before: &Exactness,
    after: &Exactness,
) -> Result<(), Error> {
    let (at, what) = (
        spot.engine.iteration()?,
        format!(
            "{path}: {:.3}% to {:.3}% of the pot there",
            before.largest_pct(),
            after.largest_pct()
        ),
    );
    Ok(spot.engine.with_game(|game| {
        game.notes.changed(
            at,
            "strategies",
            "solved with the whole hand",
            "solved on from one decision",
            &what,
        )
    })?)
}

/// What [`try_to_solve_on`] did.
struct Attempt {
    ending: Ending,
    iterations: u32,
    ran_out: bool,
    guarded: bool,
}

impl Attempt {
    fn nothing_done(ending: Ending) -> Attempt {
        Attempt {
            ending,
            iterations: 0,
            ran_out: false,
            guarded: false,
        }
    }
}

/// The play of both players from `own` on, each solved on its own against one who may come with other hands where he has acted before. And whether the
/// iterations ended first.
fn solved_parts(
    game: &theta_postflop::Game,
    own: &str,
    target: f64,
    cap: u32,
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<CutOut>, bool), Error> {
    let (mut parts, mut ran_out) = (vec![], false);
    for entrance in game.safe_parts(own)? {
        let mut part = game.cut_out(own, &[], entrance)?;
        ran_out |= part.solve(target, cap, LOOK_EVERY, stop)? > target;
        parts.push(part);
    }
    Ok((parts, ran_out))
}

/// Solves from `path` on and puts the play into the hand; it stays there if the whole hand is no less exact, by its average and by its weaker side, and the
/// decision is more exact.
fn try_to_solve_on(
    spot: &mut Spot,
    path: &str,
    accuracy: f64,
    cap: u32,
    before: &Exactness,
) -> Result<Attempt, Error> {
    let pot_value = before.pot_value.ok_or("the pot is worth nothing to either player here (every place pays the same): every play is as good, and there is nothing to solve")?;
    let (stop, target) = (stopped(), accuracy / 100.0 * pot_value);
    let done = spot
        .engine
        .with_game_on(spot.threads, |game| -> Result<_, Error> {
            let own = game.open_from(path)?;
            let (parts, ran_out) = solved_parts(game, &own, target, cap, &*stop)?;
            if stop() {
                return Ok(None);
            }
            let was = game.numbers_from(&own)?;
            parts
                .iter()
                .try_for_each(|part| game.put_back(&own, part))?;
            let iterations = parts.iter().map(CutOut::iterations).max().unwrap_or(0);
            Ok(Some((
                own,
                was,
                Attempt {
                    ending: Ending::PutIn,
                    iterations,
                    ran_out,
                    guarded: parts.iter().any(CutOut::is_guarded),
                },
            )))
        })??;
    let Some((own, was, attempt)) = done else {
        return Ok(Attempt::nothing_done(Ending::Cancelled));
    };
    let whole = Whole::of(spot);
    spot.results = spot_results(spot)?;
    if Whole::of(spot).is_worse_than(&whole)
        || exactness(spot, path)?.largest_pct() >= before.largest_pct()
    {
        spot.engine.with_game(|game| game.go_back(&own, was))??;
        // (The gains beside the results are of the numbers again.)
        spot.results = spot_results(spot)?;
        return Ok(Attempt {
            ending: Ending::LeftAsItWas,
            ..attempt
        });
    }
    Ok(attempt)
}

#[cfg(test)]
#[path = "from_here_tests.rs"]
mod tests;
