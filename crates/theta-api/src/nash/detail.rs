//! What HRC's views show of a decision besides the strategy, as opt-in
//! fields of the `nash` and `load` results (`detail`), and the unit the
//! results are displayed in (`display`):
//!
//! * `evs` — the EV of each action per hand, as the range view's two EV
//!   modes have it (`EvRangeGrid`: against the first action, against the best other
//!   action), from `DecisionNode.m1554_d`;
//! * `reach` — the weight each hand arrives with (`TreeNode.m1709_f`, after
//!   the flop `ReachRanges`), the range and the number of combos of each
//!   action counting it (`DecisionNode.m1548_a`, `NodeRangeGridBase`);
//! * `locks` — which actions are locked (`DecisionNode.m1547_a`) and the
//!   targets, frequencies and edges of a frequency lock (`ActionTreeLabelProvider`).

use super::*;
use theta_preflop::betting::BettingState;
use theta_preflop::hands::{class_weight, combos, NUM_COMBOS};
use theta_preflop::mc::{Decision, McSolver};
use theta_preflop::pot::Pots;
use theta_library::export::RangeTree;
use theta_library::structure::stream_sum;
use theta_library::units::{Unit, UnitKind};

/// One entry of the `detail` argument.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DetailArg {
    Evs,
    Reach,
    Locks,
    Eq,
    Table,
}

pub(crate) fn detail_schema() -> Value {
    json!({
        "type": "array", "items": {"enum": ["evs", "reach", "locks", "eq", "table"]}, "default": [],
        "description": "More about every decision, as HRC's views show it. \
            evs: per action \"ev\" (EV of the action for each hand minus that of the first action, HRC's \"EVs, compared to folding\") \
            and \"ev_vs_best\" (minus the best other action); null where there is none. \
            reach: the decision's \"reach\" (the weight each hand arrives with after the player's own earlier actions; \
            hands at 0 are HRC's grey cells), and per action \"combos\" (hand combinations in the action's range), \
            \"range_reached\" and \"frequency_reached\" (the range and its share of all hands counting reach) and \
            \"range_text\" (the same as the Range column of HRC's tree words it: the hands played more than half the time). \
            locks: per action \"locked\", and \"frequency_lock\" {targets, actual, edge} on a decision that has one. \
            eq: GTO Wizard's EQ (equity) and EQR (the share of it that is realised) of the acting player's hand classes at a preflop decision, as \"eq\": \
            {opponents (seats still in the hand), pot (chips in the middle), eq (per class: all-in equity against the opponents' \
            ranges at the decision, exact two-way or three-way tables, card removal; null where not dealt), eqr (per class: EV as \
            a share of the pot / (EQ x pot); null where not defined, the whole array null under a tournament model or without a \
            fold), range {eq, ev (pot share, display unit), eqr} (weighted by reach x matchups), note (why something is missing)}; \
            EQ only against one or two opponents; not for hands opened in the viewer. \
            table: the state of the hand by the engine's own betting, at the decision (\"table\") and after each action (the action's \"table\", \
            before the next street is dealt; and \"all_in\": it puts in the whole stack, or all that anybody left can call): {stacks (behind), bets (put in \
            on this street, a folded player's too, antes not), folded, all_in (by seat), pot (everything in the middle), at the decision pot_swing (what the pot is worth to the player to act, \
            in the unit of the EVs: under a tournament model his equity with it won, less the average with it won by another player who is in; under fgs and \
            continuation by ICM), bet (the largest), \
            then (decision, street: the betting goes on on the next one, showdown, win: one player is left), to_call (0: he may check; \
            null where nobody acts), still_to_act (the seats after him if nobody raises), raise (null where he cannot; else {least, all_in}: the least total he can raise to, and \
            his all-in, the whole stack or as much as anybody left can call)}, in the hand's chips, seats in the order \
            of \"seats\"; null where a file has a line that cannot be played. Adds \"order_after_flop\", the seats in the order they act after the flop. \
            Arrays are per hand class in the order of the strategy arrays, 169 cells of a 13x13 grid with ranks \
            2 = 0 .. A = 12: pairs at 14*rank, suited hands at 13*high+low, offsuit at 13*low+high (22 is 0, 32o 1, \
            32s 13, AA 168); at decisions of a postflop calculation shown on a board they are per hand of the \
            decision's \"hands\" list, with \"played\" (the frequency of the action per hand) added."
    })
}

pub(crate) fn display_schema() -> Value {
    json!({
        "enum": ["table_equity", "regular_prizes", "base"],
        "description": "Show start_equity, ev, exploitability, the per-hand EVs of detail and the edges of frequency locks \
            in one of HRC's display units instead of the model's own: table_equity is HRC's default (chip EV: big blinds; \
            tournaments: percent of the players' equity before the hand), regular_prizes HRC's other preference (percent \
            of the prizes), base the unit without conversion (chips or $). Adds \"unit\" (kind, symbol, title, factor, \
            column names, and \"base\", the next unit of HRC's tooltips) and \"stack_info\" (per seat: chips, blinds, \
            adj_blinds, m_factor, as the tooltip of HRC's stack column)."
    })
}

/// The `nash` operation's schema with the arguments of this module.
pub fn schema() -> Value {
    let mut schema = nash_schema();
    super::treeschema::fill_branch(&mut schema);
    add_schema(&mut schema);
    schema["properties"]["plots"] = plots::plots_schema();
    schema
}

/// The `load` operation's schema with the arguments of this module.
pub fn load_schema() -> Value {
    let mut schema = saved_schema();
    super::treeschema::fill_branch(&mut schema);
    add_schema(&mut schema);
    schema["properties"]["reset"] = json!({
        "enum": ["none", "sums", "all"], "default": "none",
        "description": "Before any sampling, on every decision: HRC's \"Reset Strategies\" (sums: the average strategies are \
                        forgotten, the EVs stay) or \"Reset Regret\" (all: a full reset)."
    });
    schema
}

fn add_schema(schema: &mut Value) {
    schema["properties"]["detail"] = detail_schema();
    schema["properties"]["display"] = display_schema();
    schema["properties"]["steps"] = session::steps_schema();
    schema["properties"]["nodes"] = super::selection::nodes_schema();
    schema["properties"]["solve_branch"]["properties"]["reset"] = json!({
        "enum": ["none", "sums", "all"], "default": "none",
        "description": "Before the sampling, from the decision down: HRC's Reset Strategies (sums) or Reset Regret (all)."
    });
}

/// The arguments of this module as an operation got them.
#[derive(Default)]
pub(crate) struct ViewOptions {
    /// What is done to the hand after its first run.
    pub steps: Vec<session::Step>,
    pub detail: Vec<DetailArg>,
    pub display: Option<String>,
    /// Only these decisions of the tree.
    pub nodes: Option<super::selection::NodesArg>,
    /// A saved hand: the players' equities before the hand as the file has
    /// them, which is what HRC's table-equity unit is made from after loading.
    pub pre_hand: Option<Vec<f64>>,
}

impl ViewOptions {
    /// `start` are the equities before the hand as the solver computes them.
    pub fn detail_of(&self, model: &EquityModel, setup: &HandSetup, start: &[f64]) -> Result<Detail, String> {
        let mut detail = Detail::new(&self.detail);
        let start = match &self.pre_hand {
            Some(saved) if saved.len() == start.len() => saved,
            _ => start,
        };
        detail.set_unit(self.display.as_deref(), model, setup, start)?;
        Ok(detail)
    }
}

/// What to add to the results.
#[derive(Clone, Default)]
pub(crate) struct Detail {
    pub evs: bool,
    pub reach: bool,
    pub locks: bool,
    pub eq: bool,
    pub table: bool,
    pub unit: Option<Unit>,
    /// Under a payout ladder: what chip-scaled tournament equity is made of.
    cste: Option<Cste>,
    /// With `table`: how the pots are valued.
    pots: Option<Pots>,
    /// Chip EV: how many of the hand's chips one of the caller's is ([`theta_preflop::grain`]); 1 under every other model.
    grain: theta_preflop::grain::Grain,
}

impl Detail {
    pub fn new(list: &[DetailArg]) -> Self {
        Detail {
            evs: list.contains(&DetailArg::Evs),
            reach: list.contains(&DetailArg::Reach),
            locks: list.contains(&DetailArg::Locks),
            eq: list.contains(&DetailArg::Eq),
            table: list.contains(&DetailArg::Table),
            unit: None,
            cste: None,
            pots: None,
            grain: Default::default(),
        }
    }

    pub fn any(&self) -> bool {
        self.evs || self.reach || self.locks || self.eq
    }

    /// What the shown unit's factor leaves to divide by: a value shown in chips (or in dollars that are chips).
    fn over(&self) -> f64 {
        match self.unit.as_ref().map(|u| u.kind) {
            None | Some(UnitKind::Chips | UnitKind::Dollars) => self.grain.times() as f64,
            _ => 1.0,
        }
    }

    /// An engine value as it is shown. A division, not a product with 1/100: the nearest double to it in the caller's chips.
    fn shown(&self, value: f64) -> f64 {
        value * self.unit.as_ref().map_or(1.0, |u| u.factor) / self.over()
    }

    /// Engine value times this is the value shown (to the last bit or two: [`Self::shown`] is exact).
    pub fn factor(&self) -> f64 {
        self.unit.as_ref().map_or(1.0, |u| u.factor) / self.over()
    }

    /// Engine values in the caller's chips under chip EV; unchanged under every other model.
    pub fn in_chips(&self, values: &[f64]) -> Vec<f64> {
        values.iter().map(|&v| self.grain.value(v)).collect()
    }

    /// Sets the display unit (`CalculationInput.m247_c`); `start` are the
    /// players' equities before the hand.
    pub fn set_unit(&mut self, display: Option<&str>, model: &EquityModel, setup: &HandSetup, start: &[f64]) -> Result<(), String> {
        if matches!(model, EquityModel::ChipEv { .. }) {
            self.grain = setup.grain;
        }
        if self.table {
            self.pots = Some(Pots::of(model, setup)?);
        }
        self.cste = Cste::of(model, setup)?;
        let Some(display) = display else { return Ok(()) };
        if !["table_equity", "regular_prizes", "base"].contains(&display) {
            return Err("display must be table_equity, regular_prizes or base".into());
        }
        let unit = match model {
            EquityModel::ChipEv { rake } => Unit::for_chip_ev(setup.big_blind, rake.is_some()),
            EquityModel::Icm { payouts, .. }
            | EquityModel::MttIcm { payouts, .. }
            | EquityModel::Fgs { payouts, .. }
            | EquityModel::Continuation { payouts, .. } => {
                if display == "regular_prizes" {
                    Unit::for_regular_prizes(payouts)
                } else {
                    Unit::for_table_equity(start)
                }
            }
            EquityModel::Milestone { seats, seat_value, extra, .. } => {
                if display == "regular_prizes" {
                    Unit::for_regular_prizes(&theta_preflop::satellite::payouts(*seats, *seat_value, extra))
                } else {
                    Unit::for_table_equity(start)
                }
            }
        };
        self.unit = Some(if display == "base" { unit.base.as_deref().cloned().unwrap_or(unit) } else { unit });
        Ok(())
    }

    /// What the pot before the first action is worth to each player, in the unit the EVs are shown in: what a solve's accuracy is a share of.
    pub fn pot_swings_at_the_start(&self, model: &EquityModel, setup: &HandSetup) -> Result<Vec<Option<f64>>, theta_runtime::error::Error> {
        let table = BettingState::new(setup);
        let players: Vec<(usize, &BettingState)> = (0..setup.players()).map(|player| (player, &table)).collect();
        Ok(Pots::of(model, setup)?.swings(setup, &players).into_iter().map(|swing| swing.map(|swing| self.shown(swing))).collect())
    }

    /// Converts engine values in place.
    pub fn convert(&self, values: &mut [f64]) {
        values.iter_mut().for_each(|v| *v = self.shown(*v));
    }

    /// `unit` and `stack_info` of the result, and the table at its decisions.
    pub fn describe(&self, setup: &HandSetup, value: &mut Value) {
        if let Some(pots) = &self.pots {
            add_tables(setup, value, |decisions| pots.swings(setup, decisions).into_iter().map(|swing| swing.map(|swing| self.shown(swing))).collect());
        }
        if let Some(cste) = &self.cste {
            value["icm_units"] = json!({
                "chips_in_play": cste.chips_in_play, "prizes_left": cste.basis.prizes_left,
                "cste_bb_per_ev": cste.basis.chips_per_dollar() / self.factor(),
            });
        }
        if let Some(unit) = &self.unit {
            value["unit"] = unit_json(unit, self.grain);
            value["stack_info"] = stack_info(setup);
        }
    }
}

/// Chip-scaled tournament equity (CSTE) before the flop: prize money written as chips, by the one definition of `theta_preflop::evunits`. The EVs
/// of a game with bounties hold the bounties; the prizes they are measured against don't, as after the flop.
#[derive(Clone)]
struct Cste {
    /// In big blinds.
    basis: theta_preflop::evunits::UnitsBasis,
    /// The same in the caller's chips.
    chips_in_play: f64,
}

impl Cste {
    /// None: a model without a ladder, or one that pays nobody who is left.
    fn of(model: &EquityModel, setup: &HandSetup) -> Result<Option<Cste>, String> {
        let at_table = setup.grain.chips(setup.stacks.iter().sum());
        let Some(parts) = theta_study::equity::chips_and_prizes(model, setup.grain, at_table, setup.players()) else { return Ok(None) };
        let (chips, prizes) = parts?;
        if prizes <= 0.0 {
            return Ok(None);
        }
        // (No decision is looked at: no pot, no share of the table's equity.)
        // (Whole units over whole units: the same number whatever the size of the chips.)
        let big_blinds = setup.grain.units(chips) as f64 / setup.big_blind as f64;
        let basis = theta_preflop::evunits::UnitsBasis::new(big_blinds, prizes, 0.0, 0.0)?;
        Ok(Some(Cste { basis, chips_in_play: chips }))
    }
}

/// The state of the hand at every decision of a result and after each of its actions ([`theta_preflop::table`]).
/// `swings`: what the pots of decisions are worth to who acts there (`pot_swing`).
fn add_tables(setup: &HandSetup, value: &mut Value, swings: impl Fn(&[(usize, &BettingState)]) -> Vec<Option<f64>>) {
    let mut lines = vec![];
    let mut order: Vec<usize> = (0..setup.players()).collect();
    order.sort_by_key(|&seat| setup.postflop_place(seat));
    value["order_after_flop"] = json!(order);
    for node in value["nodes"].as_array_mut().into_iter().flatten().filter(|n| n["type"] == "decision") {
        let path = node["path"].as_str().unwrap_or("").trim_matches(['[', ']']).to_string();
        // At the decision its own street has begun.
        let at = Line::new(setup).follow(&path).ok().map(|l| if l.at.actor.is_none() && l.then() == Then::Street { l.next_street() } else { l });
        let at = at.filter(|l| l.at.actor.map(|a| a as u64) == node["player"].as_u64());
        node["table"] = json!(at.as_ref().map(Line::table));
        for action in node["actions"].as_array_mut().into_iter().flatten() {
            let after = at.clone().and_then(|l| l.follow(action["action"].as_str()?).ok());
            // The action itself is the first of its label: a check that follows by force comes after it.
            let done = after.as_ref().and_then(|l| l.at.actions.get(at.as_ref()?.at.actions.len()));
            action["all_in"] = json!(done.map(|a| a.all_in));
            action["table"] = json!(after.as_ref().map(Line::table));
        }
        lines.extend(at.map(|at| (node, at)));
    }
    let decisions: Vec<(usize, &BettingState)> = lines.iter().filter_map(|(_, at)| Some((at.at.actor?, &at.at.state))).collect();
    let swings = swings(&decisions);
    for ((node, _), swing) in lines.iter_mut().zip(swings) {
        node["table"]["pot_swing"] = json!(swing);
    }
}

/// `factor`: the caller's chips (or $) times it is the value shown.
fn unit_json(unit: &Unit, grain: theta_preflop::grain::Grain) -> Value {
    let kind = match unit.kind {
        UnitKind::Chips => "chips",
        UnitKind::BigBlinds => "big_blinds",
        UnitKind::Dollars => "dollars",
        UnitKind::RegularPrizes => "regular_prizes",
        UnitKind::TableEquity => "table_equity",
    };
    let factor = if unit.kind == UnitKind::BigBlinds { unit.factor * grain.times() as f64 } else { unit.factor };
    json!({
        "kind": kind, "symbol": unit.symbol, "title": unit.title, "factor": factor, "diff": unit.diff,
        "columns": {"pre": unit.pre, "post": unit.post, "diff": unit.diff_column, "exploit": unit.exploit},
        "base": unit.base.as_deref().map(|base| unit_json(base, grain)),
    })
}

/// The numbers of the stack column's tooltip (`PlayersOutlinePage.m313_a`, column 2): the
/// stack in chips, in big blinds, in "adjusted blinds" (1.5 stacks per round
/// of blinds and antes) and as M-factor (stacks per round).
fn stack_info(setup: &HandSetup) -> Value {
    let n = setup.players() as i64;
    let round = match setup.ante_type {
        AnteType::Regular => setup.small_blind + setup.big_blind + setup.ante * n,
        _ => setup.small_blind + setup.big_blind + setup.ante,
    };
    let list: Vec<Value> = setup
        .stacks
        .iter()
        .map(|&stack| {
            json!({
                "chips": setup.grain.chips(stack),
                "blinds": stack as f64 / setup.big_blind as f64,
                "adj_blinds": 1.5 * stack as f64 / round as f64,
                "m_factor": stack as f64 / round as f64,
            })
        })
        .collect();
    Value::Array(list)
}

/// `Math.min`: not a number if either is.
fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// The two EV modes of the range view for one action (`EvRangeGrid.m932_a`,
/// `m937_b`); `evs[action][hand]`.
fn ev_modes(evs: &[Vec<f64>], action: usize, shown: impl Fn(f64) -> f64) -> (Vec<f64>, Vec<f64>) {
    let hands = evs[action].len();
    let against_first = (0..hands).map(|h| shown(evs[action][h] - evs[0][h])).collect();
    let against_best = (0..hands)
        .map(|h| {
            let mut least = f64::MAX;
            for (other, row) in evs.iter().enumerate() {
                if other != action {
                    least = java_min(evs[action][h] - row[h], least);
                }
            }
            shown(least)
        })
        .collect();
    (against_first, against_best)
}

/// The fields of `reach` for one action of a decision by hand class.
fn reached(action: &mut Value, reach: &[f64], strategy: &[f64]) {
    // `NodeRangeGridBase`: reach times combos of the class times strategy, summed as a stream.
    let terms: Vec<f64> = (0..NUM_CLASSES).map(|h| reach[h] * class_weight(h) as f64 * or_nothing(strategy[h])).collect();
    action["combos"] = json!(stream_sum(&terms));
    // `DecisionNode.m1548_a` as a `ClassRange`: single precision.
    let mut played = [0f32; NUM_CLASSES];
    for h in 0..NUM_CLASSES {
        played[h] = (reach[h] * or_nothing(strategy[h])) as f32;
    }
    action["range_reached"] = json!(format_range(&played));
    action["frequency_reached"] = json!(theta_preflop::range::fraction(&played));
    // The "Range" column of HRC's tree (`ClassRange.toString`).
    action["range_text"] = json!(theta_library::export::threshold_text(&played, true));
}

/// Adds the detail of a decision of the enumerated engine to its JSON.
pub(crate) fn nash_node(solver: &Solver, index: usize, detail: &Detail, node: &mut Value) -> Result<(), String> {
    if !detail.any() {
        return Ok(());
    }
    let d = solver.nodes[index].decision().ok_or("not a decision")?;
    let reach = solver.reach_classes(index, d.actor);
    let evs = if detail.evs { Some(solver.action_evs(index)?) } else { None };
    let actions = node["actions"].as_array_mut().ok_or("a decision without actions")?;
    for (a, action) in actions.iter_mut().enumerate() {
        if let Some(evs) = &evs {
            let (first, best) = ev_modes(evs, a, |v| detail.shown(v));
            action["ev"] = json!(first);
            action["ev_vs_best"] = json!(best);
        }
        if detail.reach {
            reached(action, &reach, &d.strategy[a]);
        }
        if detail.locks {
            action["locked"] = json!(solver.is_locked(index, a));
        }
    }
    if detail.reach {
        node["reach"] = json!(reach);
    }
    if detail.eq {
        let evs = solver.action_evs(index)?;
        let vs_first: Vec<Vec<f64>> = evs.iter().map(|row| row.iter().zip(&evs[0]).map(|(x, f)| x - f).collect()).collect();
        node["eq"] = eq_json(solver, index, &d.strategy, Some(&vs_first), detail)?;
    }
    Ok(())
}

/// The same for a decision of the Monte Carlo engine whose buckets are the
/// hand classes (a preflop decision of a whole hand).
pub(crate) fn mc_node(solver: &McSolver, index: usize, detail: &Detail, node: &mut Value) -> Result<(), String> {
    stored_node(solver, index, detail, solver.subtree().is_none(), Shown::Editor, node)?;
    if detail.eq && solver.subtree().is_none() {
        if let Some(d) = solver.stored(index).filter(|d| d.street == 0 && d.buckets() == NUM_CLASSES) {
            let n = d.children.len();
            let strategy: Vec<Vec<f64>> = (0..n).map(|a| (0..NUM_CLASSES).map(|h| d.average(h)[a]).collect()).collect();
            let values: Option<Vec<Vec<f64>>> = (0..NUM_CLASSES).map(|h| d.action_values(h)).collect();
            let vs_first: Option<Vec<Vec<f64>>> = values.map(|v| (0..n).map(|a| (0..NUM_CLASSES).map(|h| v[h][a]).collect()).collect());
            node["eq"] = eq_json(solver, index, &strategy, vs_first.as_deref(), detail)?;
        }
    }
    Ok(())
}

/// `eq` of a preflop decision (theta_study::eqr): EQ and EQR of the acting player's classes.
fn eq_json(tree: &dyn theta_preflop::spot::SpotTree, index: usize, strategy: &[Vec<f64>], vs_first: Option<&[Vec<f64>]>, detail: &Detail) -> Result<Value, String> {
    use theta_study::eqr::{node_eq, Decision};
    let Some((actor, street, children)) = tree.decision(index) else { return Ok(Value::Null) };
    if street != 0 {
        return Ok(Value::Null);
    }
    // The first action out of the decision (an edge may hold more than one action, e.g. "F, X").
    let depth = tree.path(index).len();
    let first_is_fold = children.first().and_then(|&c| tree.path(c).get(depth)).is_some_and(|a| a.kind == theta_preflop::betting::ActionKind::Fold);
    let chip_ev = matches!(tree.valuation().model, EquityModel::ChipEv { .. });
    let reach = |seat: usize| -> Result<Vec<f64>, String> { theta_preflop::spot::class_reach(tree, index, seat) };
    let (setup, path) = (tree.setup(), tree.path(index));
    let e = node_eq(&Decision { setup, path, actor, reach: &reach, strategy, ev_vs_first: vs_first, first_is_fold, chip_ev })?;
    let opt = |x: Option<f64>| x.filter(|v| v.is_finite()).map_or(Value::Null, |v| json!(v));
    let row = |r: &[Option<f64>]| Value::Array(r.iter().map(|&x| opt(x)).collect());
    Ok(json!({
        "opponents": e.opponents, "pot": tree.setup().grain.value(e.pot),
        "eq": row(&e.eq),
        "eqr": e.eqr.as_deref().map_or(Value::Null, row),
        "range": {"eq": opt(e.range_eq), "ev": opt(e.range_ev_share.map(|v| detail.shown(v))), "eqr": opt(e.range_eqr)},
        "note": e.note,
    }))
}

/// Which of HRC's two editors shows a decision of the Monte Carlo engine.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shown {
    /// A calculation (`McDecisionNode`).
    Editor,
    /// A hand opened in the viewer (`SavedDecisionNode`); `below_root` for every decision but the first.
    Viewer { below_root: bool },
}

/// [`mc_node`] for a decision of either a calculation or a hand in the viewer. `whole_hand`:
/// the hand starts before the flop (no postflop calculation).
pub(crate) fn stored_node(
    tree: &dyn RangeTree,
    index: usize,
    detail: &Detail,
    whole_hand: bool,
    shown: Shown,
    node: &mut Value,
) -> Result<(), String> {
    if !detail.any() {
        return Ok(());
    }
    let d = tree.stored(index).ok_or("not a decision")?;
    let n = d.children.len();
    // The viewer's tree prints no frequency lock (`ActionTreeLabelProvider` asks for a `McDecisionNode`).
    if detail.locks && shown == Shown::Editor {
        frequency_lock(d, detail, node);
    }
    let by_class = d.street == 0 && d.buckets() == NUM_CLASSES && whole_hand;
    let actions = node["actions"].as_array_mut().ok_or("a decision without actions")?;
    if detail.locks {
        // `SavedDecisionNode.m1547_a`: after the flop only the viewer's first decision shows its locks.
        let hidden = matches!(shown, Shown::Viewer { below_root: true }) && d.street > 0;
        for (a, action) in actions.iter_mut().enumerate() {
            action["locked"] = json!(!hidden && d.locked(a).is_some());
        }
    }
    if !by_class {
        return Ok(());
    }
    let reach = tree.class_reach(index, d.actor)?;
    // `NodeStrategyStore.m1982_b` per class; none for a store without weights.
    let values: Option<Vec<Vec<f64>>> = if detail.evs { (0..NUM_CLASSES).map(|h| d.action_values(h)).collect() } else { None };
    let evs: Option<Vec<Vec<f64>>> = values.map(|v| (0..n).map(|a| (0..NUM_CLASSES).map(|h| v[h][a]).collect()).collect());
    for (a, action) in actions.iter_mut().enumerate() {
        if let Some(evs) = &evs {
            let (first, best) = ev_modes(evs, a, |v| detail.shown(v));
            action["ev"] = json!(first);
            action["ev_vs_best"] = json!(best);
        }
        if detail.reach {
            let strategy: Vec<f64> = (0..NUM_CLASSES).map(|h| d.shown(h)[a]).collect();
            reached(action, &reach, &strategy);
        }
    }
    if detail.reach {
        node["reach"] = json!(reach);
    }
    Ok(())
}

/// `frequency_lock` of a decision that has one (`ActionTreeLabelProvider.getColumnText`,
/// column 3): the frequency wanted of each action (null: none), the
/// frequency played over all hands, and the edge as HRC prints it (the
/// stored edge negated, in the display unit).
fn frequency_lock(d: &theta_preflop::mc::Decision, detail: &Detail, node: &mut Value) {
    // The frequencies first: reading them brings the stored edges up to date, as in HRC.
    let actual = d.node_average();
    let Some(targets) = d.targets() else { return };
    let wanted: Vec<Option<f64>> = targets.iter().map(|t| t.0).collect();
    let edge: Vec<f64> = targets.iter().map(|t| if t.1 == 0.0 { 0.0 } else { detail.shown(-t.1) }).collect();
    node["frequency_lock"] = json!({"targets": wanted, "actual": actual, "edge": edge});
}

/// The same for a decision of a postflop calculation on the board shown
/// (`ReachRanges.m1742_a` as `NodeRangeGridBase` reads it): per hand that the board
/// leaves, in the order of `hands`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn combo_node(
    solver: &dyn RangeTree,
    index: usize,
    detail: &Detail,
    boards: &[CardSet],
    set: &AbstractionSet,
    node: &mut Value,
) -> Result<(), String> {
    if !(detail.evs || detail.reach) {
        return Ok(());
    }
    let d = solver.stored(index).ok_or("not a decision")?;
    let street = d.street;
    let n = d.children.len();
    let mut buckets = |at: usize, player: usize| theta_preflop::abstraction::buckets_on(Some(set), boards, at, player);
    let weight = solver.combo_reach(index, d.actor, boards, &mut buckets)?;
    let bucket = buckets(street, d.actor)?;
    let dead = boards[street];
    let table = combos();
    let live: Vec<usize> = (0..NUM_COMBOS).filter(|&c| table.cards[c] & dead == 0 && bucket[c] >= 0).collect();
    node["hands"] = json!(live.iter().map(|&c| theta_preflop::cards::cards_to_string(table.cards[c])).collect::<Vec<_>>());
    let per_bucket: Vec<Vec<f64>> = (0..d.buckets()).map(|b| d.shown(b)).collect();
    let values: Option<Vec<Vec<f64>>> = if detail.evs { (0..d.buckets()).map(|b| d.action_values(b)).collect() } else { None };
    let evs: Option<Vec<Vec<f64>>> =
        values.map(|v| (0..n).map(|a| live.iter().map(|&c| v[bucket[c] as usize][a]).collect()).collect());
    let actions = node["actions"].as_array_mut().ok_or("a decision without actions")?;
    let mut total = 0.0;
    for (a, action) in actions.iter_mut().enumerate() {
        let played: Vec<f64> = live.iter().map(|&c| per_bucket[bucket[c] as usize][a]).collect();
        if let Some(evs) = &evs {
            let (first, best) = ev_modes(evs, a, |v| detail.shown(v));
            action["ev"] = json!(first);
            action["ev_vs_best"] = json!(best);
        }
        if detail.reach {
            // `NodeRangeView.b_doubleArr`: the combos that take the action, over every hand with a bucket.
            let terms: Vec<f64> =
                (0..NUM_COMBOS).map(|c| if bucket[c] >= 0 { weight[c] * or_nothing(per_bucket[bucket[c] as usize][a]) } else { 0.0 }).collect();
            let combos = stream_sum(&terms);
            total += combos;
            action["combos"] = json!(combos);
        }
        action["played"] = json!(played);
    }
    if detail.reach {
        node["reach"] = json!(live.iter().map(|&c| weight[c]).collect::<Vec<f64>>());
        // HRC: "Line not reached".
        node["reached"] = json!(total > 0.0);
    }
    Ok(())
}

// ---------------------------------------------------------------- rare lines

// Lines the solution never plays: every preflop decision of a `nash` result gets how often the
// hand reaches it (`reached`), and a decision reached less than 0.1 % of the time (shown as `<0.1%`)
// gets a `mark`, with the action that led off the solution (`led_off`) and how to study the line
// (`study`). The maths and the choice of the mark are theta-preflop's `rare` module.
//
// To study such a line, give the seat that left the solution a player model that takes the action,
// then solve again: the result is how to play against that player, not the equilibrium of the
// original game. `study.hook` names that seat, action and decision for the player-model flow
// (`player_model` in the GUI, stream W27), which picks it up from there.

use theta_preflop::table::{Line, Then};
use theta_study::rarespots::lines::{line_reach, reached_text, Mark, Step};

/// What a mark says of a decision of the Monte Carlo engine.
pub(crate) struct Sampled<'a> {
    /// As [`theta_study::rarespots::lines::LineReach::mark`] takes it.
    solved: bool,
    /// Every hand has a strategy there.
    whole: bool,
    /// What the player could still gain there ([`theta_preflop::mc::Decision::gain`]), in the unit of the answer's EVs.
    gain: &'a dyn Fn() -> Option<f64>,
}

impl<'a> Sampled<'a> {
    pub(crate) fn new(d: &Decision, gain: &'a dyn Fn() -> Option<f64>) -> Self {
        Sampled { solved: d.visited_enough(), whole: (0..d.buckets()).all(|bucket| d.solved(bucket)), gain }
    }
}

/// A gain that is a smaller part of all the players' equity is none: about 0.0005 big blinds where they have 100 together.
const NEXT_TO_NOTHING: f64 = 5e-6;

/// What the player with `range` could still gain at a decision, in the unit of the answer's EVs; None where it is next to nothing. `table`: all the players' equity.
pub(crate) fn gain_shown(d: &Decision, range: &[f64], detail: &Detail, table: f64) -> Option<f64> {
    d.gain(range).map(|gain| detail.shown(gain)).filter(|&gain| gain >= NEXT_TO_NOTHING * table)
}

/// How a rare line is studied against somebody who plays it: `study.how`. (The pages show these words too; they name the seat and the action themselves.)
const HOW_TO_STUDY: &str = "To study this line against a player who takes that action, give the seat a player model that takes it there, then solve again: the answer is how to play \
    against that player, not the equilibrium of this game.";

/// What `gain` means: `gain_text`. Who shows it puts the amount in, in its own unit. (About: it is what the decision learnt itself. Against the exact engine it is too high
/// at a third of the rare spots, and too low at most of the others.)
const GAIN_TEXT: &str = "By what the deals here taught, other play would win about {gain} more a hand.";

/// Fills `reached`, `reached_text` and (rare decisions) `mark`, `mark_text`, `gain`, `gain_text`, `led_off` and `study`. `sampled`: None in the enumerated engine, which counts every deal at every decision.
fn mark_rare(node: &mut Value, steps: &[Step], sampled: Option<Sampled>, seats: &[String], players: usize, path_of: &dyn Fn(usize) -> String) {
    let line = line_reach(steps, players);
    let p = line.reached;
    node["reached"] = json!(p);
    node["reached_text"] = json!(reached_text(p));
    let mark = line.mark(sampled.as_ref().is_none_or(|s| s.solved));
    // (Deals can be aimed where somebody gets to, and are of use where something is not solved: `rare_spots`.)
    if p > 0.0 && sampled.as_ref().is_some_and(|s| mark == Some(Mark::NotSolvedYet) || !s.whole) {
        node["solvable"] = json!(true);
    }
    if let Some(mark) = mark {
        node["mark"] = json!(mark);
        if let Some(gain) = sampled.as_ref().and_then(|s| (s.gain)()) {
            node["gain"] = json!(gain);
            node["gain_text"] = json!(GAIN_TEXT);
        }
        // (What a mark means is written here only; the pages show it.)
        let means = match mark {
            Mark::NotSolvedYet if p == 0.0 => "Nobody gets here, so there is nothing to solve it against: the numbers here are not a strategy.",
            Mark::NotSolvedYet => "Too few deals came by to solve it: the numbers here are not a strategy.",
            Mark::RareLine if sampled.is_some() => "This spot itself is solved, but the ranges that get here rest on few deals: another solve can have others, and give other frequencies here.",
            Mark::RareLine => "This spot is solved, but for ranges that hardly ever get here: another solve can have other ranges on the way, and then another answer.",
        };
        node["mark_text"] = json!(means);
        if let Some(l) = &line.led_off {
            let (seat, action, at) = (&seats[l.actor], &l.label, path_of(l.at));
            let note = format!(
                "Reached {} of the time: the solution leaves this line when {} takes {} ({} of the hands that get there). \
                 {means} {HOW_TO_STUDY}",
                reached_text(p),
                seat,
                action,
                reached_text(l.frequency)
            );
            node["study"] = json!({
                "note": note,
                "how": HOW_TO_STUDY,
                "hook": {"flow": "player_model", "seat": l.actor, "seat_name": seat, "action": action, "path": at},
            });
            node["led_off"] = json!({"seat": seat, "player": l.actor, "action": action, "at": at, "frequency": l.frequency});
        }
    }
}

/// Rare-line marks on the decisions of the enumerated engine's result (`nodes`, by `path`).
pub(crate) fn mark_rare_exact(solver: &theta_preflop::nash::Solver, nodes: &mut [Value], seats: &[String]) {
    let by_path = theta_study::rarespots::lines::exact_decisions(solver);
    let players = solver.setup.players();
    let path_of = |i: usize| solver.nodes[i].path_string();
    for node in nodes.iter_mut().filter(|n| n["type"] == "decision") {
        let Some(&at) = node["path"].as_str().and_then(|p| by_path.get(p)) else { continue };
        let steps = theta_study::rarespots::lines::exact_line(solver, at);
        mark_rare(node, &steps, None, seats, players, &path_of);
    }
}

/// Rare-line marks on the preflop decisions of the Monte Carlo engine's result, when they are by
/// hand class (a whole hand; a postflop calculation has no preflop decision).
pub(crate) fn mark_rare_mc(solver: &McSolver, lines: &theta_study::rarespots::lines::McLines, detail: &Detail, table: f64, nodes: &mut [Value], seats: &[String]) {
    let players = solver.setup.players();
    let path_of = |i: usize| solver.nodes[i].path_string();
    for node in nodes.iter_mut().filter(|n| n["type"] == "decision") {
        let Some(&at) = node["path"].as_str().and_then(|p| lines.decisions.get(p)) else { continue };
        let Some(steps) = lines.line(at) else { return };
        let Some(d) = solver.nodes[at].decision() else { continue };
        let gain = || gain_shown(d, &lines.range_at(at), detail, table);
        mark_rare(node, &steps, Some(Sampled::new(d, &gain)), seats, players, &path_of);
    }
}

/// Rare-line marks on one preflop decision of a saved hand read lazily (`load` with `lazy`): the
/// same marks from the file's strategies along the line.
pub(crate) fn mark_rare_saved(save: &theta_save::Save, at: usize, sampled: Sampled, node: &mut Value, seats: &[String], path_of: &dyn Fn(usize) -> String) {
    let Ok(line) = super::saved_line::line_to(save, at) else { return };
    let mut steps = Vec::new();
    for (parent, k) in line {
        let theta_save::Body::Decision { player, children, .. } = &save.nodes[parent].body else { return };
        let Ok(strategy) = super::saved_line::action_strategy(save, parent, k) else { return };
        if strategy.len() != NUM_CLASSES {
            return;
        }
        let Some(child) = children[k] else { return };
        steps.push(Step { parent, actor: usize::from(*player), label: theta_study::rarespots::lines::step_label(&save.nodes[child].actions), strategy });
    }
    mark_rare(node, &steps, Some(sampled), seats, seats.len(), path_of);
}

#[cfg(test)]
mod rare_tests {
    use super::*;

    #[test]
    fn rare_line_marks() {
        // As theta-preflop's rare test: AA raises (0.45 %), the other player calls half: reached; a
        // further raise AA takes 10 % of the time: marked, led off by SB's R2500 at [2].
        let only_aa = |w: f64| {
            let mut s = vec![0.0; NUM_CLASSES];
            s[theta_preflop::hands::class_index("AA").unwrap()] = w;
            s
        };
        let seats = vec!["SB".to_string(), "BB".to_string()];
        let few = || Some(Sampled { solved: false, whole: true, gain: &|| Some(0.5) });
        let steps = vec![
            Step { parent: 0, actor: 0, label: "R300".into(), strategy: only_aa(1.0) },
            Step { parent: 1, actor: 1, label: "R900".into(), strategy: vec![0.5; NUM_CLASSES] },
        ];
        let mut node = json!({"type": "decision"});
        mark_rare(&mut node, &steps, few(), &seats, 2, &|i| format!("[{i}]"));
        assert_eq!(node["reached_text"], "0.2%");
        assert!(node.get("mark").is_none());
        let mut deeper = steps;
        deeper.push(Step { parent: 2, actor: 0, label: "R2500".into(), strategy: only_aa(0.1) });
        let mut node = json!({"type": "decision"});
        mark_rare(&mut node, &deeper, None, &seats, 2, &|i| format!("[{i}]"));
        assert_eq!(node["mark"], "rare_line");
        assert!(node["study"]["note"].as_str().unwrap().contains("solved, but for ranges that hardly ever get here"));
        let mut node = json!({"type": "decision"});
        mark_rare(&mut node, &deeper, few(), &seats, 2, &|i| format!("[{i}]"));
        assert_eq!((&node["mark"], &node["gain"]), (&json!("not_solved_yet"), &json!(0.5)));
        assert!(node["study"]["note"].as_str().unwrap().contains("Too few deals came by"));
        assert_eq!(node["reached_text"], "<0.1%");
        assert_eq!(node["led_off"]["seat"], "SB");
        assert_eq!(node["led_off"]["action"], "R2500");
        assert_eq!(node["led_off"]["at"], "[2]");
        assert!((node["led_off"]["frequency"].as_f64().unwrap() - 0.1).abs() < 1e-12);
        assert_eq!(node["study"]["hook"]["flow"], "player_model");
        assert_eq!(node["study"]["hook"]["seat"], 0);
        assert!(node["study"]["note"].as_str().unwrap().contains("player model"));
    }
}
