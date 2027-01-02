//! `postflop_other_sizes`: other bet sizes at one decision of a solved spot, without solving the hand again.
//!
//! The part of the hand from the decision on (`theta_postflop::solver::cut_out`) is solved twice to the same accuracy, with the sizes of the tree and with the
//! asked ones beside them, and the two are compared. Nothing is put into the hand.
//!
//! **What it does not know:** the ranges that come here are those of the hand without the new sizes. In a hand that has them, both players would come with
//! other ranges; how far off that is was measured (docs/design/solve_on_from_here_2027-01-01.md), and every answer says it.
//!
//! **How well it is solved** stands in every answer, in words too (`solved`): each menu's gain and whether its iterations ran out, and how exact the hand itself is,
//! here and on the whole. Where that is not enough to tell sizes apart there is no verdict.

use super::action::DecisionAt;
use super::from_here::{
    accuracy_asked, exactness, file_to_read, iterations_asked, named, past_the_flop, place,
    refuse_if_too_big, spot_to_read, stopped, Exactness, Whole, FIRST, LOOK_EVERY, SOLVED_PCT,
};
use super::*;
use crate::postflop::{PerPlayer, PLAYERS};
use crate::rarespots::lines::Mark;
use theta_postflop::settle::range_frequencies;
use theta_postflop::solver::cut_out::{CutOut, Entrance};
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::quality::{Gain, GainOf, Known, Limit, Measured, Quality};

/// A trial is a question of its own and not the spot's solve gone on with: both menus are solved to this, % of the pot at the decision, far below what shows in a
/// frequency, however exact the spot is.
const TRIAL_ACCURACY_PCT: f64 = 0.1;
/// Or for this many iterations each.
const TRIAL_ITERATIONS: u32 = 2000;

/// More sizes at once make a tree nobody reads.
const MOST_SIZES: usize = 8;

/// How far off `worth` was against whole hands solved with the size at every bet of the street, % of the pot, with ordinary ranges: what such a hand also has
/// is other ranges here, and the size in the other player's hands. By how many times larger or smaller the new size is than the nearest one of the tree (all-in
/// is one), and by whether the tree has the all-in here. Sizes less apart than that are not told apart but at the first decision. Measured with
/// `solve_on_bench far` (docs/design/solve_on_from_here_2027-01-01.md).
const RANGES_OFF: [RangesOff; 3] = [
    RangesOff {
        times: 1.9,
        with_all_in: 3.0,
        without: 7.0,
    },
    RangesOff {
        times: 2.9,
        with_all_in: 6.0,
        without: 14.0,
    },
    RangesOff {
        times: f64::INFINITY,
        with_all_in: 8.0,
        without: 26.0,
    },
];

struct RangesOff {
    /// Up to this many times larger or smaller.
    times: f64,
    with_all_in: f64,
    without: f64,
}

/// [`RANGES_OFF`] for the new size of `tried` that is the farthest from the tree's.
fn ranges_off_pct(tried: &Menu) -> f64 {
    let bets = |new: bool| {
        tried
            .actions
            .iter()
            .filter(move |played| played.new == new)
            .map(|played| &played.action.action)
    };
    let sizes = |new: bool| bets(new).filter_map(|bet| bet.pct_pot);
    let times_apart = |size: f64| {
        sizes(false)
            .map(|known| (size / known).max(known / size))
            .fold(f64::INFINITY, f64::min)
    };
    let farthest = sizes(true).map(times_apart).fold(1.0, f64::max);
    let off = RANGES_OFF
        .iter()
        .find(|off| farthest <= off.times)
        .expect("the last row has every distance");
    if bets(false).any(action::Action::is_allin) {
        off.with_all_in
    } else {
        off.without
    }
}

fn ranges_note(off: f64) -> String {
    format!("Before this decision both players still play as if the new sizes did not exist, and the other player has none of them, so a size can look better or worse here than in a hand solved with it. Against whole hands solved with the size, a player's EV was off by up to about {off}% of the pot where the size was as far from those of the tree as here, and how often the size is used by 23 points and more; with ranges of only a few hands by far more. A smaller difference than that says little: solve the hand with the size to be sure.")
}
const HELD: &str = "Decisions from here on are nodelocked or played by a player model. After a new size nobody is held to that: both play their best there.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    line: String,
    sizes: Vec<f64>,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    max_iterations: Option<u32>,
}

pub fn schema() -> Value {
    let mut properties = place();
    properties["file"] = file_to_read();
    properties["sizes"] = json!({"type": "array", "items": {"type": "number", "exclusiveMinimum": 0}, "minItems": 1, "maxItems": MOST_SIZES,
        "description": "The sizes to try beside those of the tree, % of the pot; facing a bet they are raises, % of the pot after the call, as in bets."});
    properties["accuracy"] = json!({"type": "number", "default": TRIAL_ACCURACY_PCT, "description": "Solve both until neither player's mistake from here on is above this % of the pot here."});
    properties["max_iterations"] = json!({"type": "integer", "minimum": 1, "default": TRIAL_ITERATIONS, "description": "Most iterations of each."});
    json!({"type": "object", "additionalProperties": false, "required": ["line", "sizes"], "properties": properties})
}

/// An action with one of the two menus.
#[derive(Serialize)]
struct Played {
    #[serde(flatten)]
    action: action::Taken,
    /// The tree of the hand does not offer it.
    new: bool,
}

/// The decision solved with one menu.
#[derive(Serialize)]
struct Menu {
    /// What each player has from here on, in the EVs' unit.
    ev: PerPlayer,
    actions: Vec<Played>,
    /// The larger of what the two could still win, % of the pot here.
    largest_gain_pct: f64,
    iterations: u32,
    /// The iterations ended before it was as exact as asked.
    ran_out: bool,
}

#[derive(Serialize)]
struct OtherSizes {
    handle: String,
    path: String,
    line: Vec<String>,
    player: &'static str,
    pot: f64,
    pot_value: f64,
    /// Under payouts, what the pot is worth to the player who acts, as postflop_node has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pot_swing: Option<f64>,
    in_tree: Menu,
    with_sizes: Menu,
    /// What the new sizes are worth to the player who acts: his EV with them less his EV without; % of what the pot here is worth to him.
    worth: f64,
    worth_pct: f64,
    verdict: Verdict,
    /// How far off `worth` can be because the ranges that come here do not know the new sizes, % of the pot: below it nothing is called better or worse. Null at
    /// the first decision.
    ranges_off_pct: Option<f64>,
    /// What would make a verdict possible, where there is none for want of a better solve.
    to_do: Option<String>,
    /// The sizes that were not tried as asked, and what was tried for them, in sentences.
    read_as: Vec<String>,
    /// How exact the hand is at this decision and on the whole, as postflop_accuracy_at has them.
    here: Exactness,
    whole: Whole,
    /// How well all of it is solved, in sentences.
    solved: Vec<String>,
    notes: Vec<String>,
}

/// What can be said of the new sizes.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Better,
    Worse,
    /// At the first decision, where the ranges are the real ones: less apart than what the two solves are exact to.
    AboutTheSame,
    /// After it: less apart than [`ranges_off_pct`], what ranges that do not know the sizes can be off.
    TooCloseToTell,
    /// A solve, the hand or the play that leads here is not exact enough to tell sizes apart: `worth` means nothing.
    NotSolvedEnough,
}

impl Verdict {
    /// And what to do where the solves are not exact enough. `worth`, and what the pot is worth to the player who acts and to the two on average, in the EVs'
    /// unit; `ranges_off`: [`ranges_off_pct`], none at the first decision of the spot.
    fn of(
        worth: f64,
        [to_him, to_both]: [f64; 2],
        menus: [&Menu; 2],
        here: &Exactness,
        whole: &Whole,
        ranges_off: Option<f64>,
    ) -> (Verdict, Option<String>) {
        let open = menus.map(|menu| menu.largest_gain_pct);
        let to_do = if whole.is_loose() {
            Some(format!("Solve the whole hand to {SOLVED_PCT}% of the pot or better, then try the sizes again."))
        } else if here.mark == Some(Mark::NotSolvedYet) {
            Some("Almost nobody gets here. Solve on from here, or the whole hand further, then try the sizes again.".into())
        } else if open.iter().any(|&gain| gain > SOLVED_PCT) {
            Some("The two solves need more iterations than they had.".into())
        } else {
            None
        };
        // (How exact a solve is counts in % of what the pot is worth to both.)
        let (apart, solved_to) = (worth.abs(), (open[0] + open[1]) / 100.0 * to_both);
        let ranges_off = ranges_off.map(|pct| pct / 100.0 * to_him);
        let verdict = if to_do.is_some() {
            Verdict::NotSolvedEnough
        } else if ranges_off.is_none() && apart <= solved_to {
            Verdict::AboutTheSame
        } else if ranges_off.is_some_and(|off| apart <= off.max(solved_to)) {
            Verdict::TooCloseToTell
        } else if worth > 0.0 {
            Verdict::Better
        } else {
            Verdict::Worse
        };
        (verdict, to_do)
    }
}

/// What the rules made of the asked `sizes`, where it is another bet: lifted to the smallest, cut to the largest, or all-in. `tried`: the decision with them;
/// `apart`: how far rounding to chips can move a size, % of the pot.
fn read_as(sizes: &[f64], tried: &Menu, apart: f64) -> Vec<String> {
    let bets: Vec<(f64, &action::Action)> = tried
        .actions
        .iter()
        .filter_map(|played| Some((played.action.action.pct_pot?, &played.action.action)))
        .collect();
    let (Some(smallest), Some(largest)) = (
        bets.iter().min_by(|one, other| one.0.total_cmp(&other.0)),
        bets.iter().max_by(|one, other| one.0.total_cmp(&other.0)),
    ) else {
        return vec![];
    };
    let other: Vec<f64> = sizes
        .iter()
        .copied()
        .filter(|size| bets.iter().all(|(pct, _)| (pct - size).abs() > apart))
        .collect();
    let (below, above): (Vec<f64>, Vec<f64>) = other.iter().partition(|&&size| size < smallest.0);
    let said = |sizes: &[f64], (pct, bet): &(f64, &action::Action), limit: &str| {
        let list = sizes
            .iter()
            .map(|&size| format!("{}%", fmt_num(size)))
            .collect::<Vec<_>>()
            .join(" and ");
        let (are, name) = (
            if sizes.len() > 1 { "are" } else { "is" },
            if bet.action == action::Kind::Raise {
                "raise"
            } else {
                "bet"
            },
        );
        match bet.is_allin() {
            true => format!("{list} of the pot {are} all-in here."),
            false => format!(
                "{list} of the pot {are} {limit} {name} allowed here: {}% of the pot was tried.",
                fmt_pct(*pct)
            ),
        }
    };
    let below = (!below.is_empty()).then(|| said(&below, smallest, "less than the smallest"));
    let above = (!above.is_empty()).then(|| said(&above, largest, "more than the largest"));
    below.into_iter().chain(above).collect()
}

/// How well the two menus and the hand are solved.
fn how_solved(
    in_tree: &Menu,
    with_sizes: &Menu,
    accuracy: f64,
    here: &Exactness,
    whole: &Whole,
) -> Vec<String> {
    let menu = |name: &str, solved: &Menu| {
        let end = if solved.ran_out {
            format!(
                ": its {} iterations ran out before the {accuracy}% asked for",
                solved.iterations
            )
        } else {
            String::new()
        };
        format!("With {name} a player could still win {:.2}% of the pot here by playing otherwise{end}.", solved.largest_gain_pct)
    };
    vec![
        format!("Both were solved to {}% of the pot here, whatever the hand was solved to.", crate::mode::three_digits(accuracy)),
        menu("the sizes of the tree", in_tree),
        menu("the new sizes", with_sizes),
        format!("The solved hand, whose ranges come here: {:.2}% of the pot on average; at this decision {}.", whole.exploitability_pct, here.text()),
    ]
}

/// How good the whole of it is: the least good of the hand at this decision and the two solves.
fn of_the_try(here: Quality, menus: [(&str, &Menu); 2], limit: Limit, pot_value: f64) -> Quality {
    let of = |menu: &Menu| {
        Quality::of(Measured {
            pot_value: Some(pot_value),
            ..Known::Gain(Gain::new(GainOf::Decision, limit, menu.largest_gain_pct)).into()
        })
    };
    Quality::worst_of(
        menus
            .map(|(name, menu)| (name.to_string(), of(menu)))
            .into_iter()
            .chain([("the solved hand".to_string(), here)]),
    )
}

pub fn run(args: &Value) -> Result<Output, Error> {
    let asked: Args = crate::parse(args)?;
    let (accuracy, cap) = (
        accuracy_asked(asked.accuracy.unwrap_or(TRIAL_ACCURACY_PCT))?,
        iterations_asked(asked.max_iterations.unwrap_or(TRIAL_ITERATIONS))?,
    );
    if asked.sizes.is_empty()
        || asked.sizes.len() > MOST_SIZES
        || asked
            .sizes
            .iter()
            .any(|size| !(size.is_finite() && *size > 0.0))
    {
        return Err(err!(
            "sizes: 1 to {MOST_SIZES} sizes above 0, in % of the pot"
        ));
    }
    let (handle, spot) = spot_to_read(&asked.handle, &asked.file)?;
    let mut spot = spot.lock().unwrap();
    spot.engine.may_edit_locks()?;
    let (path, line, at) = named(&mut spot, &asked.line)?;
    let (here, whole) = (exactness(&spot, &path)?, Whole::of(&spot));
    here.refuse_if_nobody_comes()?;
    let need = spot
        .engine
        .with_game(|game| game.cut_out_bytes(&path, &asked.sizes))??;
    refuse_if_too_big(&path, need)?;
    let (pot, pot_value) = (at.pot_now(), spot.worth_of(at.pot_now()));
    let solve = Solve {
        path: &path,
        at: &at,
        target: accuracy / 100.0 * pot_value,
        cap,
        pot_value,
    };
    let (in_tree, held) = solve.with(&spot, &[], &[])?;
    let known: Vec<&str> = in_tree
        .actions
        .iter()
        .map(|played| played.action.action.token.as_str())
        .collect();
    let (with_sizes, _) = solve.with(&spot, &asked.sizes, &known)?;
    spot.engine.release_pool();
    let half_a_chip = spot.engine.with_game(|game| game.cfg.chip_unit)? / 2.0;
    let after_call = pot + at.to_call();
    let read_as = read_as(
        &asked.sizes,
        &with_sizes,
        half_a_chip / after_call * 100.0 + 1e-6,
    );
    if with_sizes.actions.iter().all(|played| !played.new) {
        let why = read_as
            .iter()
            .map(|text| format!("{text} "))
            .collect::<String>();
        return Err(err!("{why}None of these sizes is a new bet here: the tree has them already, or the rules allow no other. Try one that is not among the actions of this decision."));
    }
    let of = |menu: &Menu| menu.ev.of(at.player);
    let worth = of(&with_sizes) - of(&in_tree);
    let pot_swing = spot.pot_swing(at.player, at.invested, pot)?;
    let to_him = pot_swing.filter(|swing| *swing > 0.0).unwrap_or(pot_value);
    let worth_pct = worth / to_him * 100.0;
    // (At the first decision the ranges are the real ones.)
    let ranges_off = (path != FIRST).then(|| ranges_off_pct(&with_sizes));
    let (verdict, to_do) = Verdict::of(
        worth,
        [to_him, pot_value],
        [&in_tree, &with_sizes],
        &here,
        &whole,
        ranges_off,
    );
    let limit = if past_the_flop(&spot, &path) {
        Limit::TurnOrRiver
    } else {
        Limit::Flop
    };
    let quality = of_the_try(
        super::quality::at(&mut spot, &path),
        [
            ("with the sizes of the tree", &in_tree),
            ("with the new sizes", &with_sizes),
        ],
        limit,
        pot_value,
    );
    let done = OtherSizes {
        verdict,
        ranges_off_pct: ranges_off,
        to_do,
        read_as,
        solved: how_solved(&in_tree, &with_sizes, accuracy, &here, &whole),
        here,
        whole,
        notes: ranges_off
            .map(ranges_note)
            .into_iter()
            .chain(held.then(|| HELD.into()))
            .collect(),
        handle,
        path,
        line,
        player: PLAYERS[at.player],
        pot,
        pot_value,
        pot_swing,
        in_tree,
        with_sizes,
        worth,
        worth_pct,
    };
    let (mut json, mut text) = (json!(done), done.text());
    quality.put(&mut json, &mut text);
    Ok(Output { json, text })
}

/// A decision of the spot, to be solved with one menu or the other.
struct Solve<'a> {
    path: &'a str,
    at: &'a DecisionAt,
    /// In the EVs' unit.
    target: f64,
    cap: u32,
    pot_value: f64,
}

impl Solve<'_> {
    /// Solved with `sizes` beside the tree's; `known`: the tokens the tree offers (none given: all of these are the tree's). And whether anything is attached
    /// from here on.
    fn with(&self, spot: &Spot, sizes: &[f64], known: &[&str]) -> Result<(Menu, bool), Error> {
        let stop = stopped();
        let (part, held) = spot.engine.with_game_on(spot.threads, |game| -> Result<_, Error> {
            let own = game.open_from(self.path)?;
            let mut part = game.cut_out(&own, sizes, Entrance::AsTheyCome)?;
            if let (false, Some(payoffs)) = (sizes.is_empty(), &spot.payoffs) {
                payoffs.put_on(&mut part.game)?;
            } else if !sizes.is_empty() && spot.general {
                return Err("the spot's payouts are not known here, so the ends after a new size cannot be paid: solve it here first".into());
            }
            part.solve(self.target, self.cap, LOOK_EVERY, &*stop)?;
            let held = theta_postflop::locks::has_locks(&part.game);
            Ok((part, held))
        })??;
        if stop() {
            return Err(theta_runtime::interrupt::stop_error());
        }
        Ok((self.read(spot, &part, known)?, held))
    }

    fn read(&self, spot: &Spot, part: &CutOut, known: &[&str]) -> Result<Menu, Error> {
        let (game, player) = (&part.game, self.at.player);
        let tokens = game.children_at("r:0")?;
        let (_, strategy) = game.strategy_at("r:0")?;
        let range = &game.t.weights[player];
        let (_, dealt) = game.node_hand_evs("r:0", player)?;
        let taken = range_frequencies(&strategy, range);
        let actions = tokens
            .iter()
            .zip(strategy.chunks_exact(range.len()))
            .zip(taken)
            .map(|((token, row), frequency)| {
                let (evs, _) = game.node_hand_evs(&format!("r:0:{token}"), player)?;
                let weights: Vec<f64> = dealt
                    .iter()
                    .zip(row)
                    .map(|(deals, &plays)| deals * plays as f64)
                    .collect();
                let all: Vec<usize> = (0..evs.len()).collect();
                Ok(Played {
                    action: action::Taken {
                        action: spot.action(
                            self.path,
                            token,
                            player,
                            self.at.pot,
                            self.at.invested,
                        ),
                        frequency: Some(frequency),
                        ev: Some(mean(&evs, &weights, &all)),
                    },
                    new: !known.is_empty() && !known.contains(&token.as_str()),
                })
            });
        let gain = theta_runtime::gains::worst_gain(&part.gains())?;
        Ok(Menu {
            ev: game.ev_fast().into(),
            actions: actions.collect::<Result<_, Error>>()?,
            largest_gain_pct: gain / self.pot_value * 100.0,
            iterations: part.iterations(),
            ran_out: gain > self.target,
        })
    }
}

impl OtherSizes {
    fn text(&self) -> String {
        let menu = |solved: &Menu| {
            let rows = solved.actions.iter().map(|played| {
                let ev = played
                    .action
                    .ev
                    .flatten()
                    .map_or("-".into(), |amount| format!("{amount:.3}"));
                format!(
                    "  {:<20} {:>6.1}%   EV {ev}{}\n",
                    played.action.action.label,
                    played.action.frequency.unwrap_or(0.0) * 100.0,
                    if played.new { "   new" } else { "" }
                )
            });
            format!(
                "EV OOP {:.3}, IP {:.3}\n{}",
                solved.ev.of(0),
                solved.ev.of(1),
                rows.collect::<String>()
            )
        };
        let worth = format!(
            "{:+.3} to {} ({:+.2}% of the pot here)",
            self.worth, self.player, self.worth_pct
        );
        let verdict = match self.verdict {
            Verdict::Better | Verdict::Worse => format!("the new sizes are worth {worth}"),
            Verdict::AboutTheSame => format!("the new sizes are worth {worth}: no more than the two solves are exact to, so about the same"),
            Verdict::TooCloseToTell => format!("the new sizes are worth {worth}: too little to tell: in a hand solved with them it can be up to {}% of the pot more or less", self.ranges_off_pct.unwrap_or_default()),
            Verdict::NotSolvedEnough => format!("no verdict between the sizes: for that the two solves and the hand have to be exact to {SOLVED_PCT}% of the pot, and hands have to come here. {}", self.to_do.as_deref().unwrap_or_default()),
        };
        format!(
            "{} at {}, pot {}\nwith the sizes of the tree: {}with the new sizes: {}{verdict}\n{}",
            self.player,
            self.path,
            fmt_num(self.pot),
            menu(&self.in_tree),
            menu(&self.with_sizes),
            [&self.read_as[..], &self.solved, &self.notes]
                .concat()
                .join("\n")
        )
    }
}

#[cfg(test)]
#[path = "other_sizes_tests.rs"]
mod tests;
