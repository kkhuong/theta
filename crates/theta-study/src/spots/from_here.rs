//! From one decision on: how exact the solution is there, and solving on from there alone.
//!
//! - `postflop_accuracy_at`: what each player could still win from this decision on by playing otherwise, in % of the pot there (the number a solve
//!   shows is of the whole hand), how often the hand comes there, and the mark of a decision the solver hardly worked on.
//! - `postflop_solve_on`: the turn or river from this decision on solved by itself and put into the hand. Each player's play is solved against a
//!   player who may also come with other hands than he does now (`Entrance::Guarded`), so that nobody can win more against the whole hand than
//!   before; that is measured, and where it is not so the hand stays as it was.
//!
//! The engine's part is `theta_postflop::solver::cut_out`; why it is done so, and what it measured: docs/design/solve_on_from_here_2027-01-01.md.

use super::lock::compare_nodes;
use super::*;
use crate::worst_gain::Sides;
use theta_postflop::solver::cut_out::{CutOut, Entrance, GainsAt};
use theta_preflop::rare::{reached_text, Mark};

/// A decision is solved when nobody can win more than this from there on, % of the pot there: what tells a rare line that is solved from one that is not.
const SOLVED_PCT: f64 = 1.0;
/// What a decision is solved on to, % of the pot there, where the call names nothing.
pub(super) const DEFAULT_ACCURACY_PCT: f64 = 0.1;
pub(super) const DEFAULT_ITERATIONS: u32 = 2000;
/// Iterations between two looks at how exact it is.
pub(super) const LOOK_EVERY: u32 = 25;
/// What a player may win more against the whole hand than before, % of the pot: a rounding.
const ROUNDING_PCT: f64 = 1e-3;

/// A number of each player.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub(super) struct Each {
    oop: f64,
    ip: f64,
}

impl Each {
    pub fn of(self, player: usize) -> f64 {
        [self.oop, self.ip][player]
    }
}

impl From<[f64; 2]> for Each {
    fn from([oop, ip]: [f64; 2]) -> Each {
        Each { oop, ip }
    }
}

/// How exact the solution is at a decision.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Exactness {
    /// What each player could still win from here on, in the EVs' unit.
    gain: Each,
    /// The mean of the two, % of the pot here; the larger and whose strategy leaves it open are beside it, as a solve has them of the whole hand.
    exploitability_pct: f64,
    #[serde(flatten)]
    sides: Sides,
    /// The pot here, chips and in the EVs' unit.
    pot: f64,
    pub pot_value: f64,
    /// The share of each player's hands that come here, and how often the betting does (both multiplied; the cards given).
    comes: Each,
    reached: f64,
    reached_text: String,
    pub mark: Option<Mark>,
}

impl Exactness {
    fn of(at: &GainsAt, spot: &Spot) -> Exactness {
        let pot_value = at.pot * spot.scale / spot.pot;
        let sides = Sides::of(at.gain, pot_value, &bunching::two_seats(spot.kept.typed.as_deref()));
        let solved = sides.worst_gain.as_ref().is_some_and(|w| w.gain_pct <= SOLVED_PCT);
        let reached = at.reached();
        Exactness {
            gain: at.gain.into(),
            exploitability_pct: (at.gain[0] + at.gain[1]) / 2.0 / pot_value * 100.0,
            sides,
            pot: at.pot,
            pot_value,
            comes: at.comes.into(),
            reached,
            reached_text: reached_text(reached),
            mark: Mark::of(reached, solved),
        }
    }

    pub fn largest_pct(&self) -> f64 {
        self.sides.worst_gain.as_ref().map_or(f64::NAN, |w| w.gain_pct)
    }

    fn text(&self) -> String {
        let (mean, mark) = (self.exploitability_pct, match self.mark {
            None => "",
            Some(Mark::NotSolvedYet) => "; not solved yet: hardly any hand comes here, so the solver hardly worked on it",
            Some(Mark::RareLine) => "; rare line: solved, for ranges that hardly ever come here",
        });
        format!("{mean:.3}% of the pot here{}; the betting comes here {} of the time{mark}", self.sides.beside(mean, 3), self.reached_text)
    }
}

/// How exact the whole hand is.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Whole {
    exploitability_pct: f64,
    #[serde(flatten)]
    sides: Sides,
    /// What each player can win at most against the other's strategy, in the EVs' unit.
    best_response: Each,
}

impl Whole {
    fn of(spot: &Spot) -> Whole {
        Whole { exploitability_pct: spot.exploitability_pct(), sides: spot.sides(), best_response: spot.results.mes.into() }
    }
}

/// Refuses a spot whose strategies are not those of one solve.
pub(super) fn of_one_solve(spot: &Spot) -> Result<(), String> {
    exploit::fast_only(spot)?;
    if spot.engine.trust()?.is_some() {
        return Err("the spot is solved with a trusted read (postflop_trust), where a player's gain at one decision is not measured".into());
    }
    match &spot.kept.stale {
        Some(why) => Err(format!("the strategies are not those of the spot as it stands: {why}")),
        None => Ok(()),
    }
}

/// A decision of the hand: who acts, the pot at the hand's beginning and the chips of each since then.
pub(super) struct At {
    pub player: usize,
    pub pot: f64,
    pub invested: [f64; 2],
}

impl At {
    /// Chips in the pot, bets of this street too.
    pub fn pot_now(&self) -> f64 {
        self.pot + self.invested[0] + self.invested[1]
    }
}

pub(super) fn a_decision(spot: &mut Spot, path: &str) -> Result<At, String> {
    match spot.node(path)? {
        NodeKind::Decision { player, pot, invested, .. } => Ok(At { player, pot, invested }),
        _ => Err(format!("{path} is not a decision")),
    }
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

pub(super) fn line_schema() -> Value {
    json!({"type": "string", "description": "The decision, as postflop_node's line (\"\" = the first decision)."})
}

/// The properties every operation here has: the spot and the decision.
fn place() -> Value {
    json!({
        "handle": {"type": "string", "description": "A spot solved by postflop_solve (or loaded)."},
        "line": line_schema(),
    })
}

pub fn accuracy_schema() -> Value {
    let mut properties = place();
    properties["file"] = json!({"type": "string", "description": "Instead of handle: a saved .theta file, as postflop_node's."});
    json!({"type": "object", "additionalProperties": false, "required": ["line"], "properties": properties})
}

#[derive(Serialize)]
struct AccuracyAt {
    handle: String,
    path: String,
    line: Vec<String>,
    here: Exactness,
    whole: Whole,
}

pub fn accuracy_at(args: &Value) -> Result<Output, String> {
    let a: AccuracyArgs = crate::parse(args)?;
    let (handle, spot) = spot_for(&a.handle, &a.file)?;
    let mut spot = spot.lock().unwrap();
    of_one_solve(&spot)?;
    let (path, line) = super::resolve(&mut spot, &a.line)?;
    a_decision(&mut spot, &path)?;
    let here = exactness(&spot, &path)?;
    spot.engine.release_pool();
    let text = format!("{path}: {}", here.text());
    Ok(Output { json: json!(AccuracyAt { handle, path, line, here, whole: Whole::of(&spot) }), text })
}

pub(super) fn exactness(spot: &Spot, path: &str) -> Result<Exactness, String> {
    let at = spot.engine.with_game_on(spot.threads, |g| g.unshare_along(path).and_then(|()| g.gains_at(path)))??;
    Ok(Exactness::of(&at, spot))
}

// ---------------------------------------------------------------- postflop_solve_on

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SolveOnArgs {
    handle: String,
    line: String,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    max_iterations: Option<u32>,
}

pub fn solve_on_schema() -> Value {
    let mut properties = place();
    properties["accuracy"] = json!({"type": "number", "default": DEFAULT_ACCURACY_PCT, "description": "Solve until neither player's mistake from here on is above this % of the pot here."});
    properties["max_iterations"] = json!({"type": "integer", "default": DEFAULT_ITERATIONS, "description": "Most iterations."});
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
    fn text(self) -> &'static str {
        match self {
            Ending::PutIn => "solved on from here; the rest of the hand is as it was",
            Ending::ExactAlready => "as exact as asked already: nothing to solve",
            Ending::LeftAsItWas => "the play solved from here on would not have made the hand better: it is left as it was",
            Ending::Cancelled => "stopped: the hand is as it was",
        }
    }
}

#[derive(Serialize)]
struct SolvedOn {
    handle: String,
    path: String,
    line: Vec<String>,
    ending: Ending,
    /// The accuracy asked for, % of the pot here, and whether the play that was put in has it. (Guarded play can leave more: what it would have to give
    /// up to close the rest, another hand would take.)
    accuracy: f64,
    reached: bool,
    /// The iterations ended before the new play was as exact as asked.
    ran_out: bool,
    iterations: u32,
    elapsed_ms: u64,
    before: Exactness,
    after: Exactness,
    whole_before: Whole,
    whole_after: Whole,
    /// As postflop_lock's and postflop_node's; the spot's, as postflop_solve's.
    compare: Value,
    node: Value,
    results: Value,
}

pub(super) fn stopped() -> std::sync::Arc<dyn Fn() -> bool + Send + Sync> {
    theta_runtime::control::current().unwrap_or_default().stopped()
}

/// Refuses a part of a hand that does not fit the memory, `copies` of it at once.
pub(super) fn fits(spot: &Spot, path: &str, more_sizes: &[f64], copies: u64) -> Result<(), String> {
    let bytes = copies * spot.engine.with_game(|g| g.cut_out_bytes(path, more_sizes))??;
    let limit = storage::default_limit_mb(theta_runtime::sysinfo::available_memory().map(|b| b as f64 / 1e6));
    let need = bytes as f64 / 1e6;
    if need > limit {
        return Err(format!("solving from here on needs {need:.0} MB, and {limit:.0} MB are free"));
    }
    Ok(())
}

pub fn solve_on(args: &Value) -> Result<Output, String> {
    let a: SolveOnArgs = crate::parse(args)?;
    let accuracy = a.accuracy.unwrap_or(DEFAULT_ACCURACY_PCT);
    if !(accuracy.is_finite() && accuracy > 0.0) {
        return Err("accuracy: a % of the pot above 0".into());
    }
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    of_one_solve(&spot)?;
    spot.engine.may_edit_locks()?;
    may_solve_on(&spot, 1)?;
    let (path, line) = super::resolve(&mut spot, &a.line)?;
    a_decision(&mut spot, &path)?;
    if crate::mode::board_cards(&spot.board) == 3 && !path.split(':').any(lock::is_card) {
        return Err("solving on from here is for a turn or a river: from a decision on the flop it is nearly the whole hand, which postflop_resolve solves on".into());
    }
    let started = Instant::now();
    let (before, whole_before) = (exactness(&spot, &path)?, Whole::of(&spot));
    let value_before = spot.results.ev;
    let node_before = read_node(&mut spot, &path, line.clone(), false)?;
    let Put { ending, iterations, ran_out } = if before.largest_pct() <= accuracy {
        Put { ending: Ending::ExactAlready, iterations: 0, ran_out: false }
    } else {
        fits(&spot, &path, &[], 2)?;
        put_in(&mut spot, &path, accuracy, a.max_iterations.unwrap_or(DEFAULT_ITERATIONS), &before)?
    };
    spot.engine.release_pool();
    spots().set_bytes(&a.handle, spot.resident_bytes());
    let after = exactness(&spot, &path)?;
    if ending == Ending::PutIn {
        let (at, what) = (spot.engine.iteration()?, format!("{path}: {:.3}% to {:.3}% of the pot there", before.largest_pct(), after.largest_pct()));
        spot.engine.with_game(|g| g.notes.changed(at, "strategies", "solved with the whole hand", "solved on from one decision", &what))?;
    }
    let node = read_node(&mut spot, &path, line.clone(), false)?;
    let compare = compare_nodes(&node_before, &node, value_before, spot.results.ev);
    let whole_after = Whole::of(&spot);
    let text = format!("{path}: {}\nbefore: {}\nnow:    {}\nthe whole hand: {:.3}% -> {:.3}% of the pot exploitable on average", ending.text(), before.text(), after.text(), whole_before.exploitability_pct, whole_after.exploitability_pct);
    let done = SolvedOn {
        handle: a.handle, path, line, ending, accuracy, reached: after.largest_pct() <= accuracy, ran_out, iterations, elapsed_ms: started.elapsed().as_millis() as u64,
        before, after, whole_before, whole_after, compare, node: node.json, results: results_json(&spot),
    };
    Ok(Output { json: json!(done), text })
}

/// What [`put_in`] did.
struct Put {
    ending: Ending,
    iterations: u32,
    ran_out: bool,
}

/// Solves from `path` on and puts the play into the hand, if nobody can win more against the whole hand than before and the decision is more exact.
fn put_in(spot: &mut Spot, path: &str, accuracy: f64, cap: u32, before: &Exactness) -> Result<Put, String> {
    let (stop, target) = (stopped(), accuracy / 100.0 * before.pot_value);
    let solve = |g: &theta_postflop::Game, own: &str, player: usize| -> Result<(CutOut, bool), String> {
        let mut half = g.cut_out(own, &[], Entrance::Guarded { player })?;
        let left = half.solve(target, cap, LOOK_EVERY, &*stop);
        Ok((half, left > target))
    };
    // The play of each player is solved on its own, the other being free to come with other hands.
    let done = spot.engine.with_game_on(spot.threads, |g| -> Result<_, String> {
        let own = g.own_path(path)?;
        let halves = [solve(g, &own, 0)?, solve(g, &own, 1)?];
        if stop() {
            return Ok(None);
        }
        g.open_from(&own)?;
        let was = g.numbers_from(&own)?;
        for (player, (half, _)) in halves.iter().enumerate() {
            g.put_back(&own, half, [player == 0, player == 1])?;
        }
        let [(one, one_ran_out), (two, two_ran_out)] = &halves;
        Ok(Some((own, was, one.iterations().max(two.iterations()), *one_ran_out || *two_ran_out)))
    })??;
    let Some((own, was, iterations, ran_out)) = done else { return Ok(Put { ending: Ending::Cancelled, iterations: 0, ran_out: false }) };
    let best = spot.results.mes;
    let now = spot_results(spot)?;
    let worse = (0..2).any(|p| now.mes[p] > best[p] + ROUNDING_PCT / 100.0 * spot.scale);
    if worse || exactness(spot, path)?.largest_pct() >= before.largest_pct() {
        spot.engine.with_game(|g| g.go_back(&own, was))??;
        // (The gains beside the results are of the numbers again.)
        spot.results = spot_results(spot)?;
        return Ok(Put { ending: Ending::LeftAsItWas, iterations, ran_out });
    }
    spot.results = now;
    Ok(Put { ending: Ending::PutIn, iterations, ran_out })
}

#[cfg(test)]
#[path = "from_here_tests.rs"]
mod tests;
