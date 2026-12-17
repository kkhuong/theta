//! The `nash` operation: request parsing, solving and presentation.

use crate::Output;
use theta_preflop::betting::{format_path, AnteType, HandSetup, Rake, RakeType, Straddle};
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::nash::{AlgorithmKind, Bounty, EndKind, EquityModel, NodeKind, Solver};
use theta_preflop::range::format_range;
use theta_preflop::tree::{CheckNode, CheckRules, 
    BasicPostflop, GeneralPostflop, GeneralRules, PostflopCommon, PostflopRules, PostflopSizings, SimpleRules, Sizings,
    TreeRules,
};
use theta_preflop::abstraction::{AbstractionSet, StreetConfig};
use theta_preflop::cards::{Board, CardSet};
use serde::Deserialize;

mod branch;
mod caps;
pub(crate) mod fgsdepth;
pub(crate) mod files;
pub(crate) mod handconfig;
pub(crate) mod preview;
mod treeschema;
mod detail;
mod selection;
mod plots;
mod realize;
pub use realize::solve_flop as realize_solve_flop;
pub mod live;
mod session;
pub use detail::{load_schema, schema};
pub(crate) mod saved_line;
mod lazy;
pub use branch::{subtree_from, subtree_from_schema};
pub(crate) use branch::{bucket_source, decision_named};
use serde_json::{json, Value};

/// A calculation that starts on the flop, turn or river (HRC's "postflop
/// calculation"): the hand of the other arguments after the actions `start`.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct SubtreeArgs {
    /// The board so far: three, four or five cards.
    board: String,
    /// The actions before the board's last street, in order: `"R250, C"`.
    #[serde(default)]
    start: String,
    /// One range per seat; `null` or `""` for any two cards.
    ranges: Vec<Option<String>>,
    /// Later board cards, only for showing the strategies of later streets.
    #[serde(default)]
    runout: Option<String>,
}

/// The precomputed abstraction HRC calls "IR 16k".
const IR_BUCKETS: i32 = 16384;

/// The abstraction of each street of a postflop calculation that starts on
/// `street`, from the `abstraction` argument: one kind for all streets or
/// three, of `perfect`, `strict`, `balanced`, `relaxed`, `ir`. Left out,
/// they are the ones HRC's wizard preselects (`gK`).
fn subtree_streets(arg: &AbstractionArg, street: usize) -> Result<Vec<StreetConfig>, String> {
    let defaults = match street {
        1 => ["strict", "balanced", "ir"],
        2 => ["off", "strict", "balanced"],
        _ => ["off", "off", "strict"],
    };
    let names: Vec<String> = match arg {
        AbstractionArg::Unset => defaults.iter().map(|s| s.to_string()).collect(),
        AbstractionArg::Named(name) if name == "default" => defaults.iter().map(|s| s.to_string()).collect(),
        AbstractionArg::Named(name) => {
            let parts: Vec<String> = name.split(',').map(|p| p.trim().to_lowercase()).collect();
            match parts.len() {
                1 => vec![parts[0].clone(); 3],
                3 => parts,
                _ => return Err("abstraction takes one kind, or three for flop, turn and river".into()),
            }
        }
        _ => return Err("a postflop calculation takes its abstractions by kind: perfect, strict, balanced, relaxed or ir".into()),
    };
    let mut streets = vec![StreetConfig { buckets: Some(169), id: None, effective: None }];
    for (index, name) in names.iter().enumerate() {
        let at = index + 1;
        streets.push(if at < street || name == "off" {
            StreetConfig::off()
        } else if name == "ir" {
            if at == 1 || street != 1 {
                return Err("the ir abstraction is for the turn and river of a calculation that starts on the flop".into());
            }
            let found = theta_preflop::abstraction::Registry::global().larger_than(at, 16000).map_err(|e| {
                format!("{e}; without HRC's abstraction files use \"abstraction\": \"strict\", balanced or relaxed")
            })?;
            StreetConfig::new(IR_BUCKETS, &found.id)
        } else if ["perfect", "strict", "balanced", "relaxed"].contains(&name.as_str()) {
            StreetConfig::new(-1, name)
        } else {
            return Err(format!("unknown abstraction \"{name}\": perfect, strict, balanced, relaxed or ir"));
        });
    }
    Ok(streets)
}

/// A range for a postflop calculation as 1326 combo weights. Takes HRC's
/// combo notation (`"AsKs, AhKh:0.5"`, the two cards in either order) and,
/// mixed with it, the class notation of the other operations (`"TT+, AKs:0.5"`).
fn combo_weights(text: &str) -> Result<Vec<f64>, String> {
    use theta_preflop::hands::{combo_index, combos, NUM_COMBOS};
    let mut out = vec![0.0; NUM_COMBOS];
    let mut classes = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (hand, weight) = match part.rsplit_once(':') {
            Some((hand, weight)) => (hand.trim(), weight.trim().parse::<f64>().ok()),
            None => (part, Some(1.0)),
        };
        let cards = match (hand.len(), hand.is_ascii()) {
            (4, true) => theta_preflop::cards::parse_card(&hand[..2]).zip(theta_preflop::cards::parse_card(&hand[2..])),
            _ => None,
        };
        match (cards, weight) {
            (Some((a, b)), Some(weight)) if a != b => out[combo_index(a, b)] += weight,
            _ => classes.push(part),
        }
    }
    if !classes.is_empty() {
        let text = classes.join(", ");
        let range = theta_preflop::range::parse_range(&text).ok_or_else(|| format!("\"{text}\" is not a valid range"))?;
        let table = combos();
        for (combo, weight) in out.iter_mut().enumerate() {
            *weight += f64::from(range[table.class[combo] as usize]);
        }
    }
    if out.iter().any(|w| !w.is_finite() || *w < 0.0) {
        return Err(format!("\"{text}\" has a weight that is not a positive number"));
    }
    Ok(out)
}

/// The actions before a postflop calculation, from text like `"R250, C"` or
/// `"[R250, C150, X, X]"`: `F`, `X`, `C` and `R` with the total raised to, in
/// chips, each by whoever is to act. Streets change by themselves, and so
/// does the forced call of a player who is all-in.
fn start_actions(setup: &HandSetup, text: &str) -> Result<Vec<theta_preflop::betting::Action>, String> {
    use theta_preflop::betting::Position;
    let mut pos = Position::new(setup);
    for token in strip(text).split(|c: char| c == ',' || c == '|' || c.is_whitespace()).filter(|t| !t.is_empty()) {
        loop {
            match pos.actor {
                None if pos.state.street < 3 => pos = pos.next_street(),
                None => return Err(format!("\"{token}\" comes after the hand is over")),
                Some(actor) if pos.state.is_all_in(actor) => pos = pos.call(),
                Some(_) => break,
            }
        }
        let (kind, amount) = token.split_at(1);
        pos = match kind.to_ascii_uppercase().as_str() {
            "F" => pos.fold(),
            "X" if pos.can_check() => pos.check(),
            "C" => pos.call(),
            "R" if pos.can_raise() => {
                let chips: f64 = amount.parse().map_err(|_| format!("\"{token}\" needs the amount raised to"))?;
                pos.raise_to(units(chips))
            }
            _ => return Err(format!("\"{token}\" is not possible after [{}]", format_path(&pos.actions).trim_matches(['[', ']']))),
        };
    }
    Ok(pos.actions)
}

/// What is needed to show the hands behind the buckets of a postflop
/// calculation: its abstractions, the board to show them on (the
/// calculation's, or one with later cards) and the ranges it starts with.
struct SubtreeView {
    set: AbstractionSet,
    boards: Vec<CardSet>,
    ranges: Vec<Option<Vec<f64>>>,
}

impl SubtreeView {
    /// `runout` adds cards to the calculation's board, so that decisions on
    /// later streets can be shown too.
    fn new(set: AbstractionSet, subtree: &theta_preflop::mc::Subtree, runout: Option<&str>) -> Result<Self, String> {
        let mut boards = subtree.boards.clone();
        if let Some(runout) = runout.filter(|r| !r.trim().is_empty()) {
            let cards = runout.chars().filter(|c| !c.is_whitespace() && *c != ',').collect::<String>();
            let bad = || format!("cannot read the runout \"{runout}\": one or two cards, like \"2c\" or \"2c 5d\"");
            if !cards.is_ascii() || cards.len() % 2 != 0 {
                return Err(bad());
            }
            for i in (0..cards.len()).step_by(2) {
                let card = 1u64 << theta_preflop::cards::parse_card(&cards[i..i + 2]).ok_or_else(bad)?;
                let last = *boards.last().unwrap();
                if boards.len() >= 4 || last & card != 0 {
                    return Err(format!("the runout \"{runout}\" does not fit the board"));
                }
                boards.push(last | card);
            }
        }
        Ok(SubtreeView { set, boards, ranges: subtree.ranges.clone() })
    }
}

/// Monte Carlo: what to forget once the locks are in place (HRC's two "reset" commands).
#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ResetArg {
    #[default]
    None,
    /// The average strategies.
    Sums,
    /// The average strategies and the regrets.
    All,
}

/// Which hands share a strategy after the flop.
#[derive(Deserialize, Default, Clone, PartialEq)]
#[serde(untagged)]
enum AbstractionArg {
    /// `"default"` (HRC's choice: 1024 flop, 256 turn, 256 river buckets) or
    /// `"classes"` (the hand class, whatever the board; needs no data files).
    Named(String),
    /// HRC's precomputed abstraction with this many buckets on every street.
    Size(i32),
    /// ... or per street: flop, turn, river.
    Sizes([i32; 3]),
    #[default]
    Unset,
}

/// The abstraction to solve with and, for HRC's own, the
/// `engine.configuration` that names it in a save file.
fn abstraction_for(arg: &AbstractionArg) -> Result<(Box<dyn theta_preflop::mc::Buckets>, Option<Value>), String> {
    use theta_preflop::abstraction::Registry;
    let registry = Registry::global();
    let sizes = match arg {
        AbstractionArg::Named(name) if name == "classes" => return Ok((Box::new(theta_preflop::mc::ClassBuckets), None)),
        AbstractionArg::Named(name) if name == "default" => None,
        AbstractionArg::Named(name) => {
            // "1024" or "1024,256,256", as a text field or command line gives it.
            let sizes: Vec<i32> = name
                .split(',')
                .map(|part| part.trim().parse())
                .collect::<Result<_, _>>()
                .map_err(|_| format!("unknown abstraction \"{name}\""))?;
            match sizes[..] {
                [all] => Some([all; 3]),
                [flop, turn, river] => Some([flop, turn, river]),
                _ => return Err("abstraction takes one bucket count, or three for flop, turn and river".into()),
            }
        }
        AbstractionArg::Unset => None,
        AbstractionArg::Size(n) => Some([*n; 3]),
        AbstractionArg::Sizes(sizes) => Some(*sizes),
    };
    let mut chosen = Vec::new();
    for street in 1..=3 {
        let found = match sizes {
            None => registry.default_for(street),
            Some(sizes) => registry.for_street(street).into_iter().find(|d| d.buckets == sizes[street - 1]),
        };
        chosen.push(found.ok_or_else(|| match sizes {
            Some(sizes) if !registry.is_empty() => {
                let have: Vec<String> = registry.for_street(street).iter().map(|d| d.buckets.to_string()).collect();
                format!("no abstraction with {} buckets on street {street}; there are {}", sizes[street - 1], have.join(", "))
            }
            _ => "HRC's card abstractions are not installed (see the README, \"Card abstractions\"); \
                  use \"abstraction\": \"classes\" to solve without them"
                .to_string(),
        })?);
    }
    let set = registry.set(chosen[0], chosen[1], chosen[2])?;
    let mut list = vec![json!({"street": 0, "buckets": 169})];
    list.extend(chosen.iter().map(|d| json!({"street": d.street, "buckets": d.buckets, "id": d.id})));
    Ok((Box::new(set), Some(json!({"abstractions": list}))))
}

/// The abstraction a saved hand was solved with. For a postflop calculation
/// it is rebuilt from the board and ranges in the settings, and returned a
/// second time for showing the hands behind the buckets.
pub(crate) fn abstraction_of(settings: &Value) -> Result<(Box<dyn theta_preflop::mc::Buckets>, Option<AbstractionSet>), String> {
    use theta_preflop::abstraction::Registry;
    if settings.get("subtree").is_some_and(|s| !s.is_null()) {
        let config = theta_save::settings::abstraction_config(settings)?.ok_or("the file does not name its abstractions")?;
        let set = theta_preflop::abstraction::build(&config, Registry::global())?;
        return Ok((Box::new(set.clone()), Some(set)));
    }
    let set = whole_hand_abstraction_of(settings)?;
    Ok((set, None))
}

fn whole_hand_abstraction_of(settings: &Value) -> Result<Box<dyn theta_preflop::mc::Buckets>, String> {
    use theta_preflop::abstraction::Registry;
    let Some(list) = settings["engine"]["configuration"]["abstractions"].as_array() else {
        return Ok(Box::new(theta_preflop::mc::ClassBuckets));
    };
    let registry = Registry::global();
    let mut chosen = Vec::new();
    for street in 1..=3 {
        let id = list.get(street).and_then(|entry| entry["id"].as_str()).ok_or("the file does not name its abstractions")?;
        chosen.push(registry.require(id)?);
    }
    Ok(Box::new(registry.set(chosen[0], chosen[1], chosen[2])?))
}

/// What a player who may check or raise preflop is offered besides.
#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum CheckNodesArg {
    /// HRC's choice: `check_down`, or `fold_tree` in bounty games.
    #[default]
    Auto,
    Plain,
    CheckDown,
    FoldTree,
    Fold,
}

impl CheckNodesArg {
    fn rules(self, bounty: bool) -> CheckRules {
        match self {
            CheckNodesArg::Auto => CheckRules::app(bounty),
            CheckNodesArg::Plain => CheckRules::preflop(CheckNode::Plain),
            CheckNodesArg::CheckDown => CheckRules::preflop(CheckNode::CheckDown),
            CheckNodesArg::FoldTree => CheckRules::preflop(CheckNode::FoldTree),
            CheckNodesArg::Fold => CheckRules::preflop(CheckNode::Fold),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NashArgs {
    stacks: Vec<f64>,
    big_blind: f64,
    small_blind: f64,
    #[serde(default)]
    ante: f64,
    #[serde(default)]
    ante_type: AnteKind,
    #[serde(default)]
    straddle: StraddleKind,
    #[serde(default)]
    skip_sb: bool,
    #[serde(default)]
    moving_button: bool,
    #[serde(default)]
    equity: EquityArgs,
    #[serde(default)]
    engine: EngineArg,
    /// Default: 300 iterations enumerated, a million deals Monte Carlo.
    #[serde(default)]
    iterations: Option<usize>,
    /// Monte Carlo: worker threads; 1 gives a repeatable run, 0 uses every core.
    #[serde(default)]
    threads: usize,
    /// Monte Carlo: refuse a tree that needs more than this many MB (default: THETA_MEMORY_MB, else
    /// half the memory available).
    #[serde(default)]
    memory_mb: Option<u64>,
    #[serde(default)]
    sampling: SamplingArg,
    /// Monte Carlo: boards each showdown is valued over (`theta_preflop::mc::runouts`).
    #[serde(default)]
    runouts: Option<u32>,
    /// Monte Carlo: start the generator from this exact state (needs threads = 1).
    #[serde(default)]
    rng_state: Option<[u64; 4]>,
    #[serde(default)]
    algorithm: AlgorithmArg,
    #[serde(default = "default_seed")]
    seed: u64,
    #[serde(default)]
    max_active: Option<usize>,
    #[serde(default)]
    check_nodes: CheckNodesArg,
    /// Monte Carlo: write the solved hand to this `.hrcz` file.
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    abstraction: AbstractionArg,
    /// Monte Carlo: solve from a later street on, with given ranges.
    #[serde(default)]
    subtree: Option<SubtreeArgs>,
    #[serde(default)]
    lock_reset: ResetArg,
    #[serde(default)]
    tree: TreeArgs,
    #[serde(default)]
    postflop: PostflopArgs,
    #[serde(default)]
    locks: Vec<LockArgs>,
    /// Monte Carlo: nodes whose overall action frequencies are steered to targets.
    #[serde(default)]
    frequency_locks: Vec<FrequencyLockArgs>,
    /// Player models on seats (`crate::models::preflop`): {seats, hero, trust}.
    #[serde(default)]
    models: Option<Value>,
    /// Iterations to run before the locks are applied.
    #[serde(default)]
    lock_after: usize,
    /// Include per-class strategies, end nodes and their equities.
    #[serde(default)]
    full: bool,
    /// With `full`: record all strategies after each of the first N iterations.
    #[serde(default)]
    trace: usize,
    /// More about every decision: `evs`, `reach`, `locks`.
    #[serde(default)]
    detail: Vec<detail::DetailArg>,
    /// Show the results in one of HRC's display units.
    #[serde(default)]
    display: Option<String>,
    /// Only these decisions of the tree in the result (`selection`).
    #[serde(default)]
    nodes: Option<selection::NodesArg>,
    /// What is done to the hand after its first run.
    #[serde(default)]
    steps: Vec<session::Step>,
    /// Enumerated engine: HRC's node plots, as data.
    #[serde(default)]
    plots: Vec<plots::PlotArgs>,
    /// Export a decision's range as HRC's range view does.
    #[serde(default)]
    export: Option<crate::library::ExportArgs>,
    /// Enumerated engine: HRC's Pio export of a node.
    #[serde(default)]
    pio_export: Option<crate::tools::PioNashArgs>,
    /// Enumerated engine: HRC's "Export to JSON" of the solved hand.
    #[serde(default)]
    json_export: Option<crate::archive::ExportOptions>,
    /// Monte Carlo: after the sampling, give a decision a new action with a tree below it.
    #[serde(default)]
    add_branch: Option<branch::AddBranchArgs>,
    /// Monte Carlo: then sample below one decision only.
    #[serde(default)]
    solve_branch: Option<branch::SolveBranchArgs>,
    /// Monte Carlo: stop sampling once HRC's convergence indicator is below this.
    #[serde(default)]
    target_ci: Option<f64>,
    /// Monte Carlo: deals between two estimates of the indicator (0: every 15 seconds).
    #[serde(default)]
    ci_interval: u64,
    /// Monte Carlo: also write a viewer save (`.hrcv`) to this file.
    #[serde(default)]
    save_viewer: Option<String>,
    /// Monte Carlo: build nothing and return the size of the tree.
    #[serde(default)]
    estimate_only: bool,
    /// With `estimate_only`: nodes after which the walk gives up; 0 for never.
    #[serde(default = "default_estimate_limit")]
    estimate_limit: u64,
}

fn default_estimate_limit() -> u64 {
    100_000_000
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum EngineArg {
    #[default]
    Enumerated,
    MonteCarlo,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum SamplingArg {
    Plain,
    Explore,
    #[default]
    Pruned,
}
fn default_seed() -> u64 {
    1
}



#[derive(Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum TreeArgs {
    #[default]
    PushFold,
    /// A tree-building script (`theta-script`); it supplies the postflop rules too.
    Script {
        source: String,
        #[serde(default)]
        settings: serde_json::Map<String, Value>,
        /// Bet caps (port only, not in HRC): see [`theta_preflop::tree::caps`].
        #[serde(default)]
        max_bet: Option<f64>,
        #[serde(default)]
        max_bet_total: Option<f64>,
        #[serde(default)]
        max_raises_per_street: Option<u32>,
        #[serde(default)]
        bet_increment: Option<f64>,
        #[serde(default)]
        min_bet: Option<f64>,
        #[serde(default)]
        postflop_max_bet: Option<f64>,
        #[serde(default)]
        postflop_max_bet_total: Option<f64>,
        #[serde(default)]
        postflop_max_raises_per_street: Option<u32>,
        #[serde(default)]
        postflop_bet_increment: Option<f64>,
        #[serde(default)]
        postflop_min_bet: Option<f64>,
    },
    Simple {
        #[serde(default = "d_simple_sizes")]
        preflop_sizes: Vec<Option<String>>,
        #[serde(default = "d_threshold")]
        preflop_allin_threshold: f64,
        #[serde(default = "d_simple_flats")]
        allowed_flats_per_raise: Vec<u32>,
        #[serde(default)]
        allow_sb_complete: bool,
        /// Bet caps (port only, not in HRC): see [`theta_preflop::tree::caps`].
        #[serde(default)]
        max_bet: Option<f64>,
        #[serde(default)]
        max_bet_total: Option<f64>,
        #[serde(default)]
        max_raises_per_street: Option<u32>,
        #[serde(default)]
        bet_increment: Option<f64>,
        #[serde(default)]
        min_bet: Option<f64>,
    },
    General {
        #[serde(default = "d_sizes_open_others")]
        sizes_open_others: Option<String>,
        #[serde(default = "d_sizes_open_bu")]
        sizes_open_bu: Option<String>,
        #[serde(default = "d_sizes_open_sb")]
        sizes_open_sb: Option<String>,
        #[serde(default = "d_sizes_open_bb")]
        sizes_open_bb: Option<String>,
        #[serde(default = "d_sizes_open_bb_vs_sb")]
        sizes_open_bb_vs_sb: Option<String>,
        #[serde(default = "d_sizes_3bet_ip")]
        sizes_3bet_ip: Option<String>,
        #[serde(default = "d_sizes_3bet_oop")]
        sizes_3bet_oop: Option<String>,
        #[serde(default = "d_sizes_3bet_bb_vs_sb")]
        sizes_3bet_bb_vs_sb: Option<String>,
        #[serde(default = "d_sizes_3bet_bb_vs_other")]
        sizes_3bet_bb_vs_other: Option<String>,
        #[serde(default = "d_sizes_3bet_sb_vs_bb")]
        sizes_3bet_sb_vs_bb: Option<String>,
        #[serde(default = "d_sizes_3bet_sb_vs_other")]
        sizes_3bet_sb_vs_other: Option<String>,
        #[serde(default = "d_sizes_4bet_ip")]
        sizes_4bet_ip: Option<String>,
        #[serde(default = "d_sizes_4bet_oop")]
        sizes_4bet_oop: Option<String>,
        #[serde(default = "d_sizes_5bet_ip")]
        sizes_5bet_ip: Option<String>,
        #[serde(default = "d_sizes_5bet_oop")]
        sizes_5bet_oop: Option<String>,
        #[serde(default = "d_threshold")]
        preflop_allin_threshold: f64,
        #[serde(default = "d_spr")]
        preflop_add_allin_spr: f64,
        #[serde(default = "d_general_flats")]
        allowed_flats_per_raise: Vec<u32>,
        #[serde(default)]
        allow_cold_calls: bool,
        #[serde(default = "d_true")]
        allow_flats_closing_action: bool,
        #[serde(default = "d_true")]
        allow_sb_complete: bool,
        /// Bet caps (port only, not in HRC): see [`theta_preflop::tree::caps`].
        #[serde(default)]
        max_bet: Option<f64>,
        #[serde(default)]
        max_bet_total: Option<f64>,
        #[serde(default)]
        max_raises_per_street: Option<u32>,
        #[serde(default)]
        bet_increment: Option<f64>,
        #[serde(default)]
        min_bet: Option<f64>,
        /// Sizes that follow the action (not in HRC): [`theta_preflop::tree::GeneralRules::caller_extra`].
        #[serde(default)]
        caller_extra: f64,
        /// A seat's own sizes (not in HRC): [`theta_preflop::tree::SeatSizes`].
        #[serde(default)]
        seat_sizes: Vec<SeatSizesArg>,
    },
}

/// A seat's own preflop sizes in the `general` tree (`seat_sizes`).
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct SeatSizesArg {
    seat: usize,
    #[serde(default)]
    open: Option<String>,
    #[serde(default)]
    threebet: Option<String>,
    #[serde(default)]
    fourbet: Option<String>,
}

fn d_realize_flops() -> usize {
    8
}
fn d_realize_rounds() -> usize {
    2
}
fn d_realize_target() -> f64 {
    2.0
}
fn d_realize_max_iterations() -> u32 {
    60
}
fn d_realize_min_frequency() -> f64 {
    0.002
}
fn d_realize_max_spots() -> usize {
    16
}
fn d_realize_floor() -> f64 {
    0.002
}
fn d_simple_sizes() -> Vec<Option<String>> {
    vec![Some("all-in".into()); 4]
}
fn d_threshold() -> f64 {
    40.0
}
fn d_spr() -> f64 {
    7.0
}
fn d_simple_flats() -> Vec<u32> {
    vec![0; 5]
}
fn d_general_flats() -> Vec<u32> {
    vec![0, 1, 1, 1, 0]
}
fn d_true() -> bool {
    true
}
fn d_sizes_open_others() -> Option<String> {
    Some("2.3bb + 1.0bb".into())
}
fn d_sizes_open_bu() -> Option<String> {
    Some("2.3bb + 1.0bb".into())
}
fn d_sizes_open_sb() -> Option<String> {
    Some("3.5bb + 1.0bb".into())
}
fn d_sizes_open_bb() -> Option<String> {
    Some("3.5bb + 1.0bb".into())
}
fn d_sizes_open_bb_vs_sb() -> Option<String> {
    Some("3.0bb".into())
}
fn d_sizes_3bet_ip() -> Option<String> {
    Some("2.5x + 1.0x".into())
}
fn d_sizes_3bet_oop() -> Option<String> {
    None
}
fn d_sizes_3bet_bb_vs_sb() -> Option<String> {
    Some("2.5x".into())
}
fn d_sizes_3bet_bb_vs_other() -> Option<String> {
    Some("3.3x + 1.0x".into())
}
fn d_sizes_3bet_sb_vs_bb() -> Option<String> {
    Some("2.6x + 1.0x".into())
}
fn d_sizes_3bet_sb_vs_other() -> Option<String> {
    Some("3.3x + 1.0x".into())
}
fn d_sizes_4bet_ip() -> Option<String> {
    Some("90.0%, all-in".into())
}
fn d_sizes_4bet_oop() -> Option<String> {
    Some("120.0%, all-in".into())
}
fn d_sizes_5bet_ip() -> Option<String> {
    Some("90.0%, all-in".into())
}
fn d_sizes_5bet_oop() -> Option<String> {
    Some("120.0%, all-in".into())
}

fn optional(text: Option<String>) -> Result<Option<Sizings>, String> {
    text.map(|t| Sizings::parse(&t)).transpose()
}

/// A size HRC's script passes to `sizingsPreflop` as it is: null is kept and
/// fails the tree build if a decision needs it, as in HRC.
fn required(text: Option<String>) -> Result<Sizings, String> {
    Ok(optional(text)?.unwrap_or_else(Sizings::null))
}

/// For a setting that may be left out but not be null: HRC's scripts index
/// into it (`POSTFLOP_GEO[idx]`) and throw on null.
fn not_null<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// The error a tree build left behind: the script's (a script that failed
/// has built some other tree), or the native rules' (a null size setting
/// that a decision needed).
fn rules_error(script: Option<&theta_script::ScriptRules>) -> Result<(), String> {
    script.map_or(Ok(()), |s| s.check())?;
    theta_preflop::tree::take_error().map_or(Ok(()), Err)
}

impl TreeArgs {
    /// Loads the script of a `"type": "script"` tree, with its settings appended as HRC does.
    fn script_rules(&self) -> Result<Option<std::rc::Rc<theta_script::ScriptRules>>, String> {
        let TreeArgs::Script { source, settings, .. } = self else { return Ok(None) };
        for name in settings.keys() {
            let mut chars = name.chars();
            let first = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$');
            if !first || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
                return Err(format!("tree script: \"{name}\" is not a variable name"));
            }
        }
        let text = theta_script::with_settings(source, settings.iter().map(|(name, value)| (name.as_str(), value.to_string())));
        theta_script::ScriptRules::new(&text).map(Some).map_err(|e| format!("tree script: {e}"))
    }

    fn into_rules(self) -> Result<TreeRules, String> {
        Ok(match self {
            TreeArgs::PushFold => TreeRules::PushFold,
            TreeArgs::Script { .. } => unreachable!("scripts are loaded by script_rules"),
            TreeArgs::Simple { preflop_sizes, preflop_allin_threshold, allowed_flats_per_raise, allow_sb_complete, .. } => {
                TreeRules::Simple(SimpleRules {
                    sizes: preflop_sizes.into_iter().map(optional).collect::<Result<_, _>>()?,
                    allin_threshold: preflop_allin_threshold,
                    flats: allowed_flats_per_raise,
                    sb_complete: allow_sb_complete,
                })
            }
            TreeArgs::General {
                sizes_open_others, sizes_open_bu, sizes_open_sb, sizes_open_bb, sizes_open_bb_vs_sb, sizes_3bet_ip, sizes_3bet_oop, sizes_3bet_bb_vs_sb, sizes_3bet_bb_vs_other, sizes_3bet_sb_vs_bb, sizes_3bet_sb_vs_other, sizes_4bet_ip, sizes_4bet_oop, sizes_5bet_ip, sizes_5bet_oop,
                preflop_allin_threshold,
                preflop_add_allin_spr,
                allowed_flats_per_raise,
                allow_cold_calls,
                allow_flats_closing_action,
                allow_sb_complete,
                caller_extra,
                seat_sizes,
                ..
            } => TreeRules::General(GeneralRules {
                open_others: required(sizes_open_others)?,
                open_bu: required(sizes_open_bu)?,
                open_sb: required(sizes_open_sb)?,
                open_bb: required(sizes_open_bb)?,
                open_bb_vs_sb: required(sizes_open_bb_vs_sb)?,
                threebet_ip: required(sizes_3bet_ip)?,
                threebet_oop: optional(sizes_3bet_oop)?,
                threebet_bb_vs_sb: optional(sizes_3bet_bb_vs_sb)?,
                threebet_bb_vs_other: optional(sizes_3bet_bb_vs_other)?,
                threebet_sb_vs_bb: optional(sizes_3bet_sb_vs_bb)?,
                threebet_sb_vs_other: optional(sizes_3bet_sb_vs_other)?,
                fourbet_ip: required(sizes_4bet_ip)?,
                fourbet_oop: required(sizes_4bet_oop)?,
                fivebet_ip: required(sizes_5bet_ip)?,
                fivebet_oop: required(sizes_5bet_oop)?,
                allin_threshold: preflop_allin_threshold,
                add_allin_spr: preflop_add_allin_spr,
                flats: allowed_flats_per_raise,
                cold_calls: allow_cold_calls,
                flats_closing_action: allow_flats_closing_action,
                sb_complete: allow_sb_complete,
                caller_extra: if caller_extra.is_finite() && caller_extra >= 0.0 { caller_extra } else { return Err("tree: caller_extra is a share, 0 or more".into()) },
                seat_sizes: seat_sizes
                    .into_iter()
                    .map(|s| Ok(theta_preflop::tree::SeatSizes { seat: s.seat, open: optional(s.open)?, threebet: optional(s.threebet)?, fourbet: optional(s.fourbet)? }))
                    .collect::<Result<_, String>>()?,
            }),
        })
    }
}

/// Betting after the flop (Monte Carlo engine). Pairs are `[heads-up, multiway]`.
#[derive(Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum PostflopArgs {
    #[default]
    Off,
    /// No betting after the flop in the tree; a pot that sees a flop is valued by exact postflop
    /// solves (theta-preflop `realize`), recomputed from the preflop ranges for `rounds` rounds.
    Realization {
        #[serde(default = "d_realize_flops")]
        flops: usize,
        #[serde(default = "d_realize_rounds")]
        rounds: usize,
        #[serde(default)]
        bets: Option<theta_preflop::realize::Bets>,
        #[serde(default = "d_realize_target")]
        target_pct: f64,
        #[serde(default = "d_realize_max_iterations")]
        max_iterations: u32,
        #[serde(default = "d_realize_min_frequency")]
        min_frequency: f64,
        #[serde(default = "d_realize_floor")]
        floor: f64,
        #[serde(default)]
        damping: f64,
        #[serde(default = "d_realize_max_spots")]
        max_spots: usize,
        #[serde(default)]
        round_iterations: Option<u64>,
        #[serde(default)]
        cache_dir: Option<String>,
        #[serde(default)]
        smooth: f64,
        #[serde(default)]
        average: bool,
    },
    /// As `Realization`, with the heads-up flops valued by the learned flop values
    /// (theta-preflop `realize::leafnet`) instead of solves: instant; every heads-up end is valued.
    Leafnet {
        #[serde(default = "d_realize_rounds")]
        rounds: usize,
        #[serde(default)]
        round_iterations: Option<u64>,
        #[serde(default)]
        cache_dir: Option<String>,
        #[serde(default)]
        average: bool,
        /// Under ICM payouts: the ICM leaf net (theta-preflop `realize::leafnet::shipped_icm`).
        #[serde(default)]
        icm: bool,
    },
    Basic {
        #[serde(default, deserialize_with = "not_null")]
        postflop_geo: Option<[Vec<f64>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_add_flop_bet_pot: Option<[Vec<f64>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_add_flop_raise_pot: Option<[Vec<f64>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_add_flop_cbet_pot: Option<[Vec<f64>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_add_flop_donk_pot: Option<[Vec<f64>; 2]>,
        #[serde(flatten)]
        common: PostflopCommonArgs,
    },
    General {
        #[serde(default, deserialize_with = "not_null")]
        postflop_flop_bet: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_flop_raise: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_flop_donk: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_turn_bet: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_turn_raise: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_turn_donk: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_river_bet: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_river_raise: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_river_donk: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_low_spr_threshold: Option<[f64; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_low_spr_bet: Option<[Option<String>; 2]>,
        #[serde(default, deserialize_with = "not_null")]
        postflop_low_spr_raise: Option<[Option<String>; 2]>,
        #[serde(flatten)]
        common: PostflopCommonArgs,
    },
}

#[derive(Deserialize, Default)]
struct PostflopCommonArgs {
    #[serde(default, deserialize_with = "not_null")]
    postflop_add_allin_spr: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "not_null")]
    postflop_allow_donk: Option<[bool; 2]>,
    #[serde(default, deserialize_with = "not_null")]
    postflop_allow_donk_prev_aggression: Option<[bool; 2]>,
    #[serde(default, deserialize_with = "not_null")]
    postflop_force_checkdown_after: Option<Vec<u8>>,
    #[serde(default, deserialize_with = "not_null")]
    postflop_max_bets_per_street: Option<[i32; 2]>,
    /// Bet caps after the flop (port only, not in HRC): see [`theta_preflop::tree::caps`].
    #[serde(default)]
    postflop_max_bet: Option<f64>,
    #[serde(default)]
    postflop_max_bet_total: Option<f64>,
    #[serde(default)]
    postflop_max_raises_per_street: Option<u32>,
    #[serde(default)]
    postflop_bet_increment: Option<f64>,
    #[serde(default)]
    postflop_min_bet: Option<f64>,
}

impl PostflopCommonArgs {
    fn into_common(self) -> PostflopCommon {
        let d = PostflopCommon::default();
        PostflopCommon {
            add_allin_spr: self.postflop_add_allin_spr.unwrap_or(d.add_allin_spr),
            allow_donk: self.postflop_allow_donk.unwrap_or(d.allow_donk),
            allow_donk_prev_aggression: self.postflop_allow_donk_prev_aggression.unwrap_or(d.allow_donk_prev_aggression),
            force_checkdown_after: self.postflop_force_checkdown_after.unwrap_or(d.force_checkdown_after),
            max_bets_per_street: self.postflop_max_bets_per_street.unwrap_or(d.max_bets_per_street),
        }
    }
}

fn sizing_pair(given: Option<[Option<String>; 2]>, default: [Option<PostflopSizings>; 2]) -> Result<[Option<PostflopSizings>; 2], String> {
    let Some([a, b]) = given else { return Ok(default) };
    let parse = |t: Option<String>| t.map(|t| PostflopSizings::parse(&t)).transpose();
    Ok([parse(a)?, parse(b)?])
}

impl PostflopArgs {
    /// The settings of `postflop: realization`.
    fn realization(&self) -> Option<realize::RealizeOptions> {
        match self {
            PostflopArgs::Realization { flops, rounds, bets, target_pct, max_iterations, min_frequency, floor, damping, max_spots, round_iterations, cache_dir, smooth, average } => {
                Some(realize::RealizeOptions {
                    settings: theta_preflop::realize::Settings {
                        flops: *flops,
                        bets: bets.clone().unwrap_or_default(),
                        target_pct: *target_pct,
                        max_iterations: *max_iterations,
                        min_frequency: *min_frequency,
                        floor: *floor,
                        damping: *damping,
                        max_spots: *max_spots,
                        smooth: *smooth,
                        average: *average,
                        leafnet: false,
                        leafnet_icm: false,
                    },
                    rounds: *rounds,
                    round_iterations: *round_iterations,
                    cache_dir: cache_dir.clone(),
                })
            }
            PostflopArgs::Leafnet { rounds, round_iterations, cache_dir, average, icm } => Some(realize::RealizeOptions {
                settings: theta_preflop::realize::Settings { leafnet: true, leafnet_icm: *icm, average: *average, ..Default::default() },
                rounds: *rounds,
                round_iterations: *round_iterations,
                cache_dir: cache_dir.clone(),
            }),
            _ => None,
        }
    }

    fn into_rules(self) -> Result<PostflopRules, String> {
        Ok(match self {
            PostflopArgs::Off | PostflopArgs::Realization { .. } | PostflopArgs::Leafnet { .. } => PostflopRules::Off,
            PostflopArgs::Basic {
                postflop_geo,
                postflop_add_flop_bet_pot,
                postflop_add_flop_raise_pot,
                postflop_add_flop_cbet_pot,
                postflop_add_flop_donk_pot,
                common,
            } => {
                let d = BasicPostflop::default();
                PostflopRules::Basic(BasicPostflop {
                    geo: postflop_geo.unwrap_or(d.geo),
                    flop_bet_pot: postflop_add_flop_bet_pot.unwrap_or(d.flop_bet_pot),
                    flop_raise_pot: postflop_add_flop_raise_pot.unwrap_or(d.flop_raise_pot),
                    flop_cbet_pot: postflop_add_flop_cbet_pot.unwrap_or(d.flop_cbet_pot),
                    flop_donk_pot: postflop_add_flop_donk_pot.unwrap_or(d.flop_donk_pot),
                    common: common.into_common(),
                })
            }
            PostflopArgs::General {
                postflop_flop_bet,
                postflop_flop_raise,
                postflop_flop_donk,
                postflop_turn_bet,
                postflop_turn_raise,
                postflop_turn_donk,
                postflop_river_bet,
                postflop_river_raise,
                postflop_river_donk,
                postflop_low_spr_threshold,
                postflop_low_spr_bet,
                postflop_low_spr_raise,
                common,
            } => {
                let d = GeneralPostflop::default();
                PostflopRules::General(GeneralPostflop {
                    flop_bet: sizing_pair(postflop_flop_bet, d.flop_bet)?,
                    flop_raise: sizing_pair(postflop_flop_raise, d.flop_raise)?,
                    flop_donk: sizing_pair(postflop_flop_donk, d.flop_donk)?,
                    turn_bet: sizing_pair(postflop_turn_bet, d.turn_bet)?,
                    turn_raise: sizing_pair(postflop_turn_raise, d.turn_raise)?,
                    turn_donk: sizing_pair(postflop_turn_donk, d.turn_donk)?,
                    river_bet: sizing_pair(postflop_river_bet, d.river_bet)?,
                    river_raise: sizing_pair(postflop_river_raise, d.river_raise)?,
                    river_donk: sizing_pair(postflop_river_donk, d.river_donk)?,
                    low_spr_threshold: postflop_low_spr_threshold.unwrap_or(d.low_spr_threshold),
                    low_spr_bet: sizing_pair(postflop_low_spr_bet, d.low_spr_bet)?,
                    low_spr_raise: sizing_pair(postflop_low_spr_raise, d.low_spr_raise)?,
                    common: common.into_common(),
                })
            }
        })
    }
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct LockArgs {
    node: Selector,
    action: Selector,
    /// How often each hand takes the action; `"current"` (Monte Carlo) as it is played now.
    #[serde(default)]
    range: String,
    /// Monte Carlo, a decision after the flop (of a whole hand or of a postflop calculation): the
    /// board through which `range` (per combo or per hand class) is mapped onto the decision's
    /// buckets ([`mc_lock_frequencies`]).
    #[serde(default)]
    board: Option<String>,
    /// Monte Carlo: the action's frequency per bucket, as the decision keeps it, instead of `range`.
    #[serde(default)]
    buckets: Option<Vec<f64>>,
}

impl LockArgs {
    pub(crate) fn new(node: Selector, action: Selector, range: String, board: Option<String>, buckets: Option<Vec<f64>>) -> Self {
        LockArgs { node, action, range, board, buckets }
    }
}

/// A decision or action, by its label or by its position.
/// A "frequency lock" (HRC's command of that name) on one decision.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct FrequencyLockArgs {
    node: Selector,
    /// One number per action: the frequency wanted, or a negative number for no target.
    targets: Vec<f64>,
    /// One number per action, used for those without a target: a fixed bonus for the action's value.
    #[serde(default)]
    edge: Vec<f64>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub(crate) enum Selector {
    Index(usize),
    Label(String),
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum AnteKind {
    #[default]
    Regular,
    BbAnteFirst,
    BbBlindFirst,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum StraddleKind {
    #[default]
    Off,
    Single,
    Double,
    Button,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum AlgorithmArg {
    #[default]
    FictitiousPlay,
    CfrPlus,
}

#[derive(Deserialize)]
#[serde(tag = "model", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum EquityArgs {
    ChipEv {
        #[serde(default)]
        rake: Option<RakeArgs>,
    },
    Icm {
        payouts: Vec<f64>,
        #[serde(default)]
        bounty: Option<BountyArgs>,
    },
    MttIcm {
        payouts: Vec<f64>,
        other_stacks: Vec<f64>,
        #[serde(default)]
        bounty: Option<BountyArgs>,
        #[serde(default)]
        other_bounty: f64,
        #[serde(default)]
        method: MttMethodArg,
    },
    /// A satellite: flat seat prizes (theta_preflop::satellite::payouts), ICM of the table or the field.
    Satellite {
        seats: usize,
        seat_value: f64,
        #[serde(default)]
        extra: Vec<f64>,
        #[serde(default)]
        other_stacks: Option<Vec<f64>>,
        #[serde(default)]
        bounty: Option<BountyArgs>,
        #[serde(default)]
        other_bounty: f64,
        #[serde(default)]
        milestone: Option<MilestoneArgs>,
    },
    Fgs {
        payouts: Vec<f64>,
        #[serde(default = "default_depth")]
        depth: usize,
        #[serde(default = "default_depth")]
        depth_3way: usize,
        #[serde(default)]
        next_level: Option<NextLevelArgs>,
        #[serde(default)]
        bounty: Option<BountyArgs>,
        /// HRC's "Auto Depth": the depth comes from these rules and the number of players (`fgsdepth`).
        #[serde(default)]
        depth_rules: Option<String>,
    },
    /// Tournament continuation values (experiment E1, theta_preflop::continuation).
    Continuation {
        payouts: Vec<f64>,
        #[serde(default)]
        players: usize,
        #[serde(default)]
        steps: usize,
        #[serde(default)]
        max_active: usize,
    },
}

/// How tournament ICM is computed (`method` of `mtt_icm`).
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MttMethodArg {
    #[default]
    Auto,
    Hrc,
    De,
}

fn default_depth() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NextLevelArgs {
    at_depth: usize,
    big_blind: f64,
    small_blind: f64,
    #[serde(default)]
    ante: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MilestoneArgs {
    target: f64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum BountyArgs {
    Knockout { amount: f64 },
    Progressive { bounties: Vec<f64>, #[serde(default = "default_factor")] factor: f64 },
}

fn default_factor() -> f64 {
    0.5
}

impl EquityArgs {
    /// The engine's equity model for these arguments (amounts in chips become hundredths).
    pub(crate) fn into_model(self) -> Result<EquityModel, String> {
        Ok(match self {
            EquityArgs::Icm { payouts, bounty } => {
                check_payouts(&payouts)?;
                EquityModel::Icm { payouts, bounty: bounty.map(Into::into) }
            }
            EquityArgs::MttIcm { payouts, other_stacks, bounty, other_bounty, method } => {
                check_payouts(&payouts)?;
                if other_stacks.iter().any(|s| !s.is_finite() || *s <= 0.0) {
                    return Err("other_stacks must be positive numbers".into());
                }
                let method = match method {
                    MttMethodArg::Auto => theta_preflop::mtt_de::MttMethod::Auto,
                    MttMethodArg::Hrc => theta_preflop::mtt_de::MttMethod::Hrc,
                    MttMethodArg::De => theta_preflop::mtt_de::MttMethod::De,
                };
                EquityModel::MttIcm { payouts, other_stacks, bounty: bounty.map(Into::into), other_bounty, method }
            }
            EquityArgs::Satellite { seats, seat_value, extra, other_stacks, bounty, other_bounty, milestone } => {
                if seats == 0 || !(seat_value.is_finite() && seat_value > 0.0) {
                    return Err("a satellite needs at least one seat and a positive seat_value".into());
                }
                if let Some(MilestoneArgs { target }) = milestone {
                    if !(target.is_finite() && target > 0.0) {
                        return Err("milestone.target must be a positive number of chips".into());
                    }
                    if other_stacks.is_some() || bounty.is_some() {
                        return Err("a milestone satellite takes seats, seat_value, extra and milestone only (no other_stacks or bounty yet)".into());
                    }
                    return Ok(EquityModel::Milestone { seats, seat_value, extra, target });
                }
                let payouts = theta_preflop::satellite::payouts(seats, seat_value, &extra);
                check_payouts(&payouts)?;
                match other_stacks {
                    Some(other_stacks) => {
                        if other_stacks.iter().any(|s| !s.is_finite() || *s <= 0.0) {
                            return Err("other_stacks must be positive numbers".into());
                        }
                        EquityModel::MttIcm {
                            payouts,
                            other_stacks,
                            bounty: bounty.map(Into::into),
                            other_bounty,
                            method: theta_preflop::mtt_de::MttMethod::Auto,
                        }
                    }
                    None => EquityModel::Icm { payouts, bounty: bounty.map(Into::into) },
                }
            }
            EquityArgs::Fgs { payouts, depth, depth_3way, next_level, bounty, depth_rules: _ } => {
                check_payouts(&payouts)?;
                let next_level = next_level.map(|l| theta_preflop::fgs::NextLevel {
                    at_depth: l.at_depth,
                    big_blind: units(l.big_blind),
                    small_blind: units(l.small_blind),
                    ante: units(l.ante),
                });
                EquityModel::Fgs { payouts, bounty: bounty.map(Into::into), depth, depth_3way, next_level }
            }
            EquityArgs::Continuation { payouts, players, steps, max_active } => {
                check_payouts(&payouts)?;
                EquityModel::Continuation {
                    payouts,
                    options: theta_preflop::continuation::Options { players, steps, max_active },
                    table: Default::default(),
                }
            }
            EquityArgs::ChipEv { rake } => EquityModel::ChipEv {
                rake: rake
                    .map(|r| {
                        if !(0.0..=1.0).contains(&r.fraction) || !r.cap.is_finite() || r.cap < 0.0 {
                            return Err("rake needs a fraction between 0 and 1 and a cap of at least 0".to_string());
                        }
                        Ok(r)
                    })
                    .transpose()?
                    .map(|r| Rake {
                    fraction: r.fraction,
                    cap: units(r.cap),
                    kind: match r.kind {
                        RakeKind::NoFlopNoDrop => RakeType::NoFlopNoDrop,
                        RakeKind::GgNetwork => RakeType::GgNetwork,
                        RakeKind::Full => RakeType::Full,
                    },
                }),
            },
        })
    }
}

impl Default for EquityArgs {
    fn default() -> Self {
        EquityArgs::ChipEv { rake: None }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RakeArgs {
    fraction: f64,
    cap: f64,
    #[serde(default, rename = "type")]
    kind: RakeKind,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum RakeKind {
    /// No rake unless there is a showdown.
    NoFlopNoDrop,
    /// Without a showdown, only re-raised pots are raked.
    GgNetwork,
    #[default]
    Full,
}

fn tree_schema() -> Value {
    let mut schema = json!({
        "default": {"type": "push_fold"},
        "description": "Which actions the tree offers. Default: push or fold. simple / general are HRC's preflop \
                        tree configurations; script is a tree-building script as HRC loads them (JavaScript, see \
                        \"Tree scripts\" in the README), which decides the postflop betting as well. \
                        A hand that is not all-in at the end is valued as if checked down. \
                        Sizings, comma separated: \"2.5bb\", \"3x\" (of the previous raise), \"90%\" (of the pot), \
                        \"all-in\"; \"2.5bb + 1bb\" adds 1bb per caller. More sizes make much larger trees.",
        "oneOf": [
            {"type": "object", "additionalProperties": false, "required": ["type"], "properties": {"type": {"const": "push_fold"}}},
            {
                "type": "object", "additionalProperties": false, "required": ["type", "source"],
                "properties": {
                    "type": {"const": "script"},
                    "source": {
                        "type": "string",
                        "description": "The script text. It defines getSizingsPreflop(ctx), canFlatCallPreflop(ctx), \
                                        getSizingsPostflop(ctx), hasNextStreetBetting(ctx) and optionally \
                                        canFlatCallPostflop(ctx). The enumerated engine uses the preflop functions only. \
                                        The script runs sandboxed: no files, network or process."
                    },
                    "settings": {
                        "type": "object", "default": {},
                        "description": "Variables set after the script is read, as HRC applies settings: NAME = value."
                    }
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type"],
                "properties": {
                    "type": {"const": "simple"},
                    "preflop_sizes": {
                        "type": "array", "items": {"type": ["string", "null"]},
                        "default": ["all-in", "all-in", "all-in", "all-in"],
                        "description": "Sizings for opens, 3-bets, 4-bets and 5-bets; null or missing means all-in."
                    },
                    "preflop_allin_threshold": {"type": "number", "default": 40, "minimum": 0, "maximum": 100, "title": "All-in Threshold %", "description": "A raise of at least this percentage of the effective stack becomes all-in. 100 disables it."},
                    "allowed_flats_per_raise": {"type": "array", "minItems": 5, "maxItems": 5, "items": {"type": "integer", "minimum": 0, "maximum": 9}, "default": [0, 0, 0, 0, 0], "title": "Flats", "description": "Calls allowed against limps, opens, 3-bets, 4-bets, 5-bets (HRC offers 0 to 9 each)."},
                    "allow_sb_complete": {"type": "boolean", "default": false, "title": "Add SB complete", "description": "Always allow the SB to complete, even if the limp limit has been reached."}
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type"],
                "properties": {
                    "type": {"const": "general"},
                    "sizes_open_others": {"type": ["string", "null"], "default": "2.3bb + 1.0bb"},
                    "sizes_open_bu": {"type": ["string", "null"], "default": "2.3bb + 1.0bb"},
                    "sizes_open_sb": {"type": ["string", "null"], "default": "3.5bb + 1.0bb"},
                    "sizes_open_bb": {"type": ["string", "null"], "default": "3.5bb + 1.0bb"},
                    "sizes_open_bb_vs_sb": {"type": ["string", "null"], "default": "3.0bb"},
                    "sizes_3bet_ip": {"type": ["string", "null"], "default": "2.5x + 1.0x"},
                    "sizes_3bet_oop": {"type": ["string", "null"], "default": null},
                    "sizes_3bet_bb_vs_sb": {"type": ["string", "null"], "default": "2.5x"},
                    "sizes_3bet_bb_vs_other": {"type": ["string", "null"], "default": "3.3x + 1.0x"},
                    "sizes_3bet_sb_vs_bb": {"type": ["string", "null"], "default": "2.6x + 1.0x"},
                    "sizes_3bet_sb_vs_other": {"type": ["string", "null"], "default": "3.3x + 1.0x"},
                    "sizes_4bet_ip": {"type": ["string", "null"], "default": "90.0%, all-in"},
                    "sizes_4bet_oop": {"type": ["string", "null"], "default": "120.0%, all-in"},
                    "sizes_5bet_ip": {"type": ["string", "null"], "default": "90.0%, all-in"},
                    "sizes_5bet_oop": {"type": ["string", "null"], "default": "120.0%, all-in"},
                    "preflop_allin_threshold": {"type": "number", "default": 40, "minimum": 0, "maximum": 100, "title": "All-in Threshold %", "description": "A raise of at least this percentage of the effective stack becomes all-in. 100 disables it."},
                    "preflop_add_allin_spr": {"type": "number", "default": 7, "title": "Add all-in SPR", "description": "All-in is added as a size when the stack-to-pot ratio is below this. 0 disables it, a negative value always adds all-in."},
                    "allowed_flats_per_raise": {"type": "array", "minItems": 5, "maxItems": 5, "items": {"type": "integer", "minimum": 0, "maximum": 9}, "default": [0, 1, 1, 1, 0], "title": "Allowed Flats", "description": "Calls allowed against limps, opens, 3-bets, 4-bets, 5-bets (HRC offers 0 to 9 each)."},
                    "allow_cold_calls": {"type": "boolean", "default": false, "title": "Cold calls", "description": "A cold call is a call of a 3-bet or more by a player who has not entered the pot before."},
                    "allow_flats_closing_action": {"type": "boolean", "default": true, "title": "Closing flats", "description": "Flat calls are always allowed if they close the action."},
                    "allow_sb_complete": {"type": "boolean", "default": true, "title": "Add SB complete", "description": "Always allow the SB to complete, even if the limp limit has been reached."},
                    "caller_extra": {"type": "number", "default": 0, "minimum": 0, "title": "Re-raises add the callers' money", "description": "Not in HRC (GTOpen's caller_extra). A 3-bet or later raise adds this share of what the callers of the raise it faces have put in: 3x an open of 3 is 9, over two callers and 1 here 15. A call all-in for less counts for what it put in; limpers who did not call the raise are not callers. Unlike \"3x + 1x\" (a whole raise per caller) it counts what each caller really put in. 0: HRC's tree."},
                    "seat_sizes": {"type": "array", "default": [], "title": "Sizes by seat", "description": "Not in HRC. A seat's own sizes, which win over the settings above in and out of position (null or missing: the defaults). seat 0 acts first before the flop; the big blind is the last seat.",
                        "items": {"type": "object", "additionalProperties": false, "required": ["seat"], "properties": {
                            "seat": {"type": "integer", "minimum": 0},
                            "open": {"type": ["string", "null"], "description": "Opens (sizing notation)."},
                            "threebet": {"type": ["string", "null"], "description": "3-bets."},
                            "fourbet": {"type": ["string", "null"], "description": "4-bets and 5-bets."}}}}
                }
            }
        ]
    });
    // The bet caps of live cash games (port only).
    for variant in schema["oneOf"].as_array_mut().expect("variants") {
        let kind = variant["properties"]["type"]["const"].as_str().unwrap_or_default().to_string();
        let properties = variant["properties"].as_object_mut().expect("properties");
        if kind != "push_fold" {
            properties.extend(caps::schema("", "before the flop"));
        }
        if kind == "script" {
            properties.extend(caps::schema("postflop_", "after the flop"));
        }
    }
    schema
}

fn nash_schema() -> Value {
    let tree = tree_schema();
    let bounty = json!({
        "description": "Bounty tournament. Bounties are in the same unit as the payouts.",
        "oneOf": [
            {
                "type": "object", "additionalProperties": false, "required": ["type", "amount"],
                "properties": {
                    "type": {"const": "knockout"},
                    "amount": {"type": "number", "description": "Bounty on every player, paid in full to whoever busts them."}
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type", "bounties"],
                "properties": {
                    "type": {"const": "progressive"},
                    "bounties": {"type": "array", "items": {"type": "number"}, "description": "Current bounty on each player, in seat order."},
                    "factor": {"type": "number", "default": 0.5, "description": "Share of a busted player's bounty paid out; the rest goes onto the winner's bounty."}
                }
            }
        ]
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["stacks", "big_blind", "small_blind"],
        "properties": {
            "stacks": {
                "type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 10,
                "description": "Stacks in chips before posting, in action order, ending with the blinds: \
                                [.., BU, SB, BB]; heads-up [SB, BB]; with skip_sb [.., BU, BB]."
            },
            "big_blind": {"type": "number"},
            "small_blind": {"type": "number"},
            "ante": {"type": "number", "default": 0},
            "ante_type": {
                "enum": ["regular", "bb_ante_first", "bb_blind_first"], "default": "regular",
                "description": "Who posts the ante: every player, or the big blind for the whole table, before \
                                (bb_ante_first) or after (bb_blind_first) posting the blind."
            },
            "straddle": {
                "enum": ["off", "single", "double", "button"], "default": "off",
                "description": "single: the first seat posts 2 big blinds. double: the first seat posts 2 and the \
                                second 4. button: the button posts 2."
            },
            "skip_sb": {"type": "boolean", "default": false, "description": "Dead small blind."},
            "moving_button": {
                "type": "boolean", "default": false,
                "description": "ICM: how the blinds move after a bust-out. false = dead button rule."
            },
            "equity": {
                "description": "How final stacks are valued. Default is chip EV without rake.",
                "default": {"model": "chip_ev"},
                "oneOf": [
                    {
                        "type": "object", "additionalProperties": false, "required": ["model"],
                        "properties": {
                            "model": {"const": "chip_ev"},
                            "rake": {
                                "type": "object", "additionalProperties": false, "required": ["fraction", "cap"],
                                "properties": {
                                    "fraction": {"type": "number", "description": "Share of the pot, e.g. 0.05."},
                                    "cap": {"type": "number", "description": "Largest rake per hand, in chips."},
                                    "type": {
                                        "enum": ["no_flop_no_drop", "gg_network", "full"], "default": "full",
                                        "description": "Which pots without a showdown are raked."
                                    }
                                }
                            }
                        }
                    },
                    {
                        "type": "object", "additionalProperties": false, "required": ["model", "seats", "seat_value"],
                        "description": "A satellite: the top seats places each win a seat worth seat_value, then extra \
                                        (bubble cash, best first). ICM with those flat prizes: of this table, or with \
                                        other_stacks of the whole field (as mtt_icm).",
                        "properties": {
                            "model": {"const": "satellite"},
                            "seats": {"type": "integer", "minimum": 1},
                            "seat_value": {"type": "number"},
                            "extra": {"type": "array", "items": {"type": "number"}, "default": []},
                            "other_stacks": {"type": "array", "items": {"type": "number"}, "description": "Stacks at the other tables: the whole field (mtt_icm)."},
                            "bounty": bounty,
                            "other_bounty": {"type": "number", "default": 0},
                            "milestone": {"type": "object", "additionalProperties": false, "required": ["target"],
                                          "description": "A milestone (American) satellite: a stack reaching target chips (in chips, like stacks) wins a seat at once and leaves; the seats left go to the others under ICM.",
                                          "properties": {"target": {"type": "number"}}}
                        }
                    },
                    {
                        "type": "object", "additionalProperties": false, "required": ["model", "payouts", "other_stacks"],
                        "description": "ICM for one table of a larger tournament.",
                        "properties": {
                            "model": {"const": "mtt_icm"},
                            "payouts": {"type": "array", "items": {"type": "number"}, "description": "All prizes from first place down."},
                            "other_stacks": {"type": "array", "items": {"type": "number"}, "description": "Stacks of the players at the other tables, in chips."},
                            "bounty": bounty,
                            "other_bounty": {"type": "number", "default": 0, "description": "With a progressive bounty: average bounty on the players at the other tables."},
                            "method": {"enum": ["auto", "hrc", "de"], "default": "auto", "description": "\"auto\": DE-ICM where HRC would approximate (100 or more players at other tables), HRC's exact integral below that; HRC's computation throughout in HRC mode (THETA_COMPAT=hrc). \"hrc\": HRC's computation (exact integral up to 99 players at other tables, a skewed normal approximation from 100), which reproduces HRC. \"de\": DE-ICM (Inariba 2026, arXiv:2610.06028) at any size: accurate to about 1e-11 of the prize pool and about ten times faster per value in large fields, but not HRC's numbers. HRC save files cannot record the method: a saved hand reloads as \"auto\"."}
                        }
                    },
                    {
                        "type": "object", "additionalProperties": false, "required": ["model", "payouts"],
                        "description": "Tournament continuation values (experiment E1, results/experiments_2026-12-14.md): \
                                        the stacks after the hand are valued by solving the rest of the tournament \
                                        (push/fold at these blinds and ante, value iteration over a grid of stacks) for \
                                        the last 2 to 4 players instead of the ICM formula; with more players left, ICM. \
                                        The table is solved when the hand is (about a minute for 3 players on 11 cores) \
                                        and kept for this process. Better than ICM and FGS when evaluated in that model.",
                        "properties": {
                            "model": {"const": "continuation"},
                            "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                            "players": {"type": "integer", "minimum": 2, "maximum": 4, "description": "Most players solved (default: the players at the table, at most 3; 4 takes much longer)."},
                            "steps": {"type": "integer", "minimum": 6, "maximum": 400, "default": 60, "description": "Grid steps of the chips in play with 3 players (heads-up 8/3 as many, 4 players 24); stacks between grid points are interpolated."},
                            "max_active": {"type": "integer", "minimum": 2, "maximum": 3, "default": 2, "description": "Players in a pot in the solved future hands (2: about 10x faster, a third player folds after a jam and a call)."}
                        }
                    },
                    {
                        "type": "object", "additionalProperties": false, "required": ["model", "payouts"],
                        "description": "Future Game Simulation: ICM after playing out the next hands with approximate \
                                        strategies, so that upcoming blinds are accounted for. Slower with each level of depth.",
                        "properties": {
                            "model": {"const": "fgs"},
                            "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                            "depth": {"type": "integer", "default": 1, "minimum": 0, "maximum": 20, "description": "Number of future hands simulated, 0 to 20 as in HRC's depth rules (0: ICM on the end states). Each level multiplies the work: deep depths with many players can take very long; a job can be cancelled."},
                            "depth_3way": {"type": "integer", "default": 1, "description": "Three-way pots are followed up only while the depth is below this."},
                            "depth_rules": {
                                "type": "string",
                                "description": "HRC's \"Auto Depth\": take the depth from depth rules and the number of players \
                                                instead of depth. \"auto\" uses HRC's default rules (2 to 4 players: 3, 5 to 7: 2, \
                                                otherwise 1); or give rules as \"min players,max players,depth;..\", the first \
                                                that matches counts (see the fgs_depth operation)."
                            },
                            "next_level": {
                                "type": "object", "additionalProperties": false, "required": ["at_depth", "big_blind", "small_blind"],
                                "description": "Blinds go up for the simulated hands from this depth on.",
                                "properties": {
                                    "at_depth": {"type": "integer", "minimum": 1},
                                    "big_blind": {"type": "number"}, "small_blind": {"type": "number"}, "ante": {"type": "number", "default": 0}
                                }
                            },
                            "bounty": bounty
                        }
                    },
                    {
                        "type": "object", "additionalProperties": false, "required": ["model", "payouts"],
                        "properties": {
                            "model": {"const": "icm"},
                            "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                            "bounty": bounty
                        }
                    }
                ]
            },
            "tree": tree,
            "postflop": treeschema::postflop_schema(),
            "locks": {
                "type": "array",
                "description": "Ranges fixed before solving; the other players adapt to them.",
                "items": {
                    "type": "object", "additionalProperties": false, "required": ["node", "action"],
                    "properties": {
                        "node": {
                            "type": ["string", "integer"],
                            "description": "The decision: the actions leading to it as shown in the result's path, without \
                                            brackets (\"\" for the first decision, \"R1000, F\"), or its position among the decisions."
                        },
                        "action": {"type": ["string", "integer"], "description": "The action to fix, by label (\"R1000\") or position."},
                        "range": {"type": "string", "description": "How often each hand takes the action, in HRC range notation. \
                                                                   Monte Carlo: \"current\" locks it as it is played after lock_after deals. \
                                                                   A decision after the flop of a whole hand keeps a strategy per bucket of \
                                                                   the card abstraction: give board too (the range, per combo or per class, \
                                                                   is mapped onto the buckets through that board), or buckets. \
                                                                   A decision of a postflop calculation keeps one per hand: the range \
                                                                   (per combo or per class) applies on the calculation's board as it is, \
                                                                   a decision on a later street needs board."},
                        "board": {"type": "string", "description": "Monte Carlo, a decision after the flop of a whole hand: the board \
                                                                   (cards up to the decision's street) through which range is mapped onto \
                                                                   the buckets. Each bucket that combos of this board fall into is locked at \
                                                                   the mean of their weights; the other buckets at the action's current \
                                                                   frequency. A bucket holds combos of other boards too, and the lock holds \
                                                                   there as well. A decision of a postflop calculation: its own board (the \
                                                                   default), that board with the later cards up to the decision's street \
                                                                   (needed after its first street), or only those later cards."},
                        "buckets": {"type": "array", "items": {"type": "number"}, "description": "Monte Carlo: the action's frequency \
                                                                   per bucket of the decision, as it keeps them (169 hand classes before the \
                                                                   flop; after the flop as many as the abstraction has on that street), \
                                                                   instead of range."}
                    }
                }
            },
            "models": {
                "type": "object", "additionalProperties": false,
                "description": "Player models on seats (enumerated engine; model_list, model_get): each modelled seat plays its model, the frequencies \
                                filled by least EV loss from a first solve without models, and the equilibrium where the model has no number. \
                                Without trust the reads are locked and the others adapt (the maximal exploit); with trust the seats play their \
                                model with that probability and adapt otherwise (restricted Nash response; preflop_trust sweeps it). The \
                                result gets models: what each decision used, its evidence, and with trust and a hero the readout.",
                "properties": {
                    "seats": {"type": "object", "additionalProperties": {"type": ["string", "object", "null"]}, "description": "Seat (as in the result's seats, BTN = BU) -> model name or profile."},
                    "hero": {"type": "string", "description": "The seat that exploits the models (needed for the trust readout)."},
                    "trust": {"type": "number", "minimum": 0, "maximum": 1, "description": "Trust the read; leave out for the locked solve."},
                    "dir": {"type": "string", "description": "The models folder."},
                    "equilibrium_iterations": {"type": "integer", "description": "Iterations of the solve without models that ranks the hands (default: iterations)."}
                }
            },
            "lock_after": {
                "type": "integer", "default": 0, "minimum": 0,
                "description": "Solve this many iterations first, then apply the locks and run `iterations` more. With 0 the \
                                locks apply from the start."
            },
            "engine": {
                "enum": ["enumerated", "monte_carlo"], "default": "enumerated",
                "description": "enumerated: exact all-in equities between hand classes, at most three players per pot, \
                                deterministic, reports exploitability. monte_carlo: regret minimisation on dealt cards \
                                (MCCFR), any number of players per pot; results carry sampling noise that shrinks with \
                                more iterations. Locks and trace need the enumerated engine."
            },
            "iterations": {
                "type": "integer", "minimum": 0,
                "description": "Enumerated: solver iterations (default 300). Monte Carlo: dealt hands (default 1000000)."
            },
            "threads": {
                "type": "integer", "default": 0, "minimum": 0,
                "description": "Worker threads (Monte Carlo sampling, end valuation, FGS, DE-ICM). 0: THETA_THREADS, else every core; 1 makes a Monte Carlo run repeatable for a given seed."
            },
            "memory_mb": {
                "type": "integer", "minimum": 0,
                "description": "Monte Carlo: refuse a tree that needs more than this many MB, before building it (default: THETA_MEMORY_MB, else half the memory available)."
            },
            "sampling": {
                "enum": ["plain", "explore", "pruned"], "default": "pruned",
                "description": "Monte Carlo: follow the strategy only (plain), add occasional random actions (explore), or \
                                also skip some of the updating player's alternatives (pruned, HRC's default)."
            },
            "runouts": {
                "type": "integer", "minimum": 1,
                "description": "Monte Carlo: boards each showdown is valued over. A showdown after the last decision's street \
                                (an all-in before the flop, a pot checked down) is averaged over the dealt board and runouts - 1 \
                                more drawn from the cards nobody holds: the same expectation, less noise. 1 is HRC's sampler; \
                                HRC mode and postflop calculations always play 1. Default 8 (1.45-3x fewer deals for the same accuracy, results/mc_cache_2026-12-14.md)."
            },
            "rng_state": {
                "type": "array", "items": {"type": "integer"}, "minItems": 4, "maxItems": 4,
                "description": "Monte Carlo with threads = 1: the exact xoshiro256** state to start from, to reproduce a run."
            },
            "algorithm": {"enum": ["fictitious_play", "cfr_plus"], "default": "fictitious_play"},
            "seed": {"type": "integer", "default": 1, "description": "For the random partial updates of cfr_plus."},
            "max_active": {
                "type": "integer", "minimum": 2,
                "description": "Players allowed in one pot. Enumerated: 2 or 3 (default 3). Monte Carlo: default all."
            },
            "check_nodes": {
                "enum": ["auto", "plain", "check_down", "fold_tree", "fold"], "default": "auto",
                "description": "What a player who may check or raise before the flop (a limped pot, say) is offered \
                                besides: nothing (plain); a fold after which the hand is checked down (check_down); a \
                                fold with normal play after it, offered once per hand (fold_tree); or a fold wherever \
                                it arises (fold). auto is HRC's choice: check_down, or fold_tree with bounties."
            },
            "abstraction": {
                "type": "string", "default": "default",
                "description": "With betting after the flop: which hands share a strategy there. A number (\"512\") \
                                picks HRC's precomputed abstraction with that many buckets (64 to 16384, powers of \
                                two) on every street, three (\"1024,256,256\") pick flop, turn and river; default \
                                is HRC's 1024, 256, 256. A JSON number or list of three is accepted too. \
                                These need HRC's abstraction files. classes groups hands by their preflop class \
                                whatever the board: crude, but needs no files. With subtree: one kind for every \
                                street or three (\"strict,balanced,ir\") of perfect, strict, balanced, relaxed (built \
                                for the board and ranges, no files needed) and ir (HRC's precomputed 16384 buckets, \
                                for turn and river of a calculation from the flop); default is HRC's: \
                                strict,balanced,ir from the flop, strict,balanced from the turn, strict on the river."
            },
            "frequency_locks": {
                "type": "array", "default": [],
                "description": "Monte Carlo engine: HRC's \"frequency lock\". Makes a player take the actions of one \
                                decision with given overall frequencies (over all hands), choosing the hands itself. \
                                Applied after lock_after deals, like locks; the node starts learning anew.",
                "items": {
                    "type": "object", "additionalProperties": false, "required": ["node", "targets"],
                    "properties": {
                        "node": {"description": "The decision: its position among the decisions (0 = first) or its path, as for locks.", "type": ["integer", "string"]},
                        "targets": {"type": "array", "items": {"type": "number"}, "description": "One number per action in order: the frequency wanted (0 to 1), or -1 for an action without a target."},
                        "edge": {"type": "array", "items": {"type": "number"}, "description": "Optional, one number per action: for an action without a target, a fixed bonus added to its value (in the equity model's unit) when the best action is chosen."}
                    }
                }
            },
            "subtree": {
                "type": "object", "additionalProperties": false, "required": ["board", "ranges"],
                "description": "Monte Carlo engine with postflop betting: HRC's \"postflop calculation\". Solves the \
                                hand from the flop, turn or river on, on a given board, each player holding a given \
                                range. The hand is the one of the other arguments (stacks before the hand, blinds, \
                                equity model) after the actions in start, so pot and remaining stacks follow from \
                                them: for a 6 bb pot with 97 bb behind heads-up give stacks of 100 bb and start \
                                \"R3, C\". Decisions on the board's street are returned per hand; those of later \
                                streets as overall frequencies unless runout names the cards.",
                "properties": {
                    "board": {"type": "string", "description": "The board so far: \"As9c7h\" (flop), with a fourth card (turn) or a fifth (river). The calculation starts on that street."},
                    "start": {
                        "type": "string", "default": "",
                        "description": "The actions before that street, in order, each by the player to act: F, X, C, \
                                        or R with the total raised to in chips, e.g. \"R250, C\" or \"F, R250, C, X, X\". \
                                        They must end the betting of the street before the board's last."
                    },
                    "ranges": {
                        "type": "array", "items": {"type": ["string", "null"]},
                        "description": "One range per seat in action order, for players who folded too (their cards \
                                        are dealt as well; null or \"\" means any two). Combos with optional weights \
                                        (\"AsKs, AhKh:0.5\"), hand classes (\"TT+, AKs:0.5\"), or both."
                    },
                    "runout": {"type": "string", "description": "Later board cards (\"2c\" or \"2c 5d\"), only to show the decisions of later streets per hand on that runout."}
                }
            },
            "lock_reset": {
                "enum": ["none", "sums", "all"], "default": "none",
                "description": "Monte Carlo, after the locks are applied: keep everything learned so far (none, as \
                                HRC does on locking), forget the average strategies (sums) or those and the \
                                regrets (all); the last two are HRC's reset commands."
            },
            "save": {
                "type": "string",
                "description": "Monte Carlo: write the solved hand to this file: .hrcz (HRC's format, which HRC and load open) or .theta / no extension (theta's smaller, indexed format, which load opens; see convert)."
            },
            "full": {
                "type": "boolean", "default": false,
                "description": "Also return the frequency of every hand class for every action, and the end nodes \
                                with final stacks and equities."
            },
            "trace": {"type": "integer", "default": 0, "description": "With full: strategies after each of the first N iterations."},
            "export": crate::library::export_schema(),
            "pio_export": crate::tools::pio_nash_schema(),
            "json_export": crate::archive::options_schema(),
            "add_branch": {
                "type": "object", "additionalProperties": false, "required": ["node", "action"],
                "description": "Monte Carlo, after the sampling: HRC's \"Add or Replace Action\". Gives a decision \
                                one more action (or replaces an existing one) with a newly built tree below it. \
                                The decision itself starts learning anew, the new nodes are empty, the rest of \
                                the tree keeps what it has learned.",
                "properties": {
                    "node": {"type": ["integer", "string"], "description": "The decision: its position among the decisions (0 = first) or its path, as for locks."},
                    "action": {"type": "string", "description": "F, X, C, or R with the total raised to in chips (\"R450\"); a raise is moved into the legal range."},
                    "tree": {"type": "object", "description": "Preflop rules for the tree below the action, as the tree argument of nash. Default: the calculation's own (push or fold for a loaded file)."},
                    "postflop": {"type": "object", "description": "Postflop rules for it, as the postflop argument of nash. Default: the calculation's own (none for a loaded file)."},
                    "max_active": {"type": "integer", "description": "Players allowed in a pot below the action; default: as in the calculation."},
                    "check_nodes": {"enum": ["auto", "plain", "check_down", "fold_tree", "fold"], "description": "As nash's check_nodes; default: as in the calculation."},
                    "iterations": {"type": "integer", "default": 0, "description": "Deals to sample over the whole tree once the branch is in place."}
                }
            },
            "solve_branch": {
                "type": "object", "additionalProperties": false, "required": ["node", "iterations"],
                "description": "Monte Carlo, last: HRC's \"Selected Subtree\" sampling. Samples only deals that reach \
                                one decision, each player holding the range that gets there, and updates the tree \
                                from that decision down. For a decision of a whole-hand calculation whose parent \
                                is a preflop decision, as in HRC.",
                "properties": {
                    "node": {"type": ["integer", "string"], "description": "The decision to sample from: position or path."},
                    "iterations": {"type": "integer", "description": "Deals to sample below it."}
                }
            },
            "target_ci": {
                "type": "number",
                "description": "Monte Carlo: HRC's \"Until CI value is reached\". Stop sampling when its convergence \
                                indicator, which measures how much the strategies still moved lately, is below this \
                                (HRC suggests 1 to 10); iterations is then the most that is sampled. The indicator \
                                is returned as ci."
            },
            "ci_interval": {
                "type": "integer", "default": 0,
                "description": "With target_ci: deals between two estimates of the indicator. 0 does as HRC: an estimate every 15 seconds."
            },
            "save_viewer": {
                "type": "string",
                "description": "Monte Carlo: also write HRC's viewer save (.hrcv) to this file: the strategies of the first street and the tree one street further."
            },
            "estimate_only": {
                "type": "boolean", "default": false,
                "description": "Monte Carlo: solve nothing; return under memory what the run will need. memory.own {bytes, size, streets, ends} is what this program will hold for the tree (to the byte what a built tree measures; locks and frequency_locks given with the call are counted), memory.tables {bytes, size, parts} the lookup tables the run loads (abstractions, evaluator, with FGS the equity tables; measured, shared by all runs of a process) and memory.total their sum. The fields directly under memory (decisions, bytes, size, streets, ends) are HRC's own estimate of the tree, as its tree page shows it while a hand is set up: a formula modelled on a JVM, within a few percent of memory.own either way, without tables. No node is created, so this also answers for trees that are too large to solve. It fails where building the tree would (a setting that cannot be read, an abstraction that has no bucket for a player with a decision), and when the tree has more nodes than estimate_limit."
            },
            "estimate_limit": {
                "type": "integer", "default": 100000000, "minimum": 0,
                "description": "With estimate_only: the walk gives up when the tree has more nodes than this (a million nodes take about a second). 0: no limit, as HRC's tree page counts on; run as a job, the walk stops when the job is cancelled."
            }
        }
    })
}

fn strip(path: &str) -> &str {
    path.trim().trim_start_matches('[').trim_end_matches(']').trim()
}

fn apply_lock(solver: &mut Solver, lock: &LockArgs) -> Result<(), String> {
    if lock.board.is_some() || lock.buckets.is_some() {
        return Err("board and buckets of a lock are for the monte_carlo engine".into());
    }
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let node = match &lock.node {
        Selector::Index(i) => *decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len()))?,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            *decisions
                .iter()
                .find(|&&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| format!("no decision is reached by \"{label}\""))?
        }
    };
    let children = &solver.nodes[node].decision().unwrap().children;
    let action = match &lock.action {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| format!("the decision has no action \"{label}\""))?
        }
    };
    let range = theta_preflop::range::parse_range(&lock.range).ok_or("a locked range is not a valid range")?;
    let target: Vec<f64> = range.iter().map(|&x| x as f64).collect();
    solver.lock(node, action, &target)
}

fn check_payouts(payouts: &[f64]) -> Result<(), String> {
    if payouts.is_empty() || payouts.iter().any(|p| !p.is_finite() || *p < 0.0) {
        return Err("payouts must be non-negative numbers".into());
    }
    Ok(())
}

impl From<BountyArgs> for Bounty {
    fn from(b: BountyArgs) -> Self {
        match b {
            BountyArgs::Knockout { amount } => Bounty::Knockout(amount),
            BountyArgs::Progressive { bounties, factor } => Bounty::Progressive { bounties, factor },
        }
    }
}

/// Chips to the engine's integer hundredths.
fn units(chips: f64) -> i64 {
    (chips * 100.0).round() as i64
}

/// Position names in action order.
pub fn seat_names(players: usize, skip_sb: bool) -> Vec<String> {
    let blinds = if skip_sb || players == 2 { 1 } else { 2 };
    let mut names: Vec<String> = Vec::with_capacity(players);
    for i in 0..players {
        let from_end = players - 1 - i;
        let name = if from_end == 0 {
            "BB".to_string()
        } else if players == 2 || (from_end == 1 && !skip_sb) {
            "SB".to_string()
        } else {
            match from_end - blinds {
                0 => "BU".to_string(),
                1 => "CO".to_string(),
                2 => "HJ".to_string(),
                3 => "LJ".to_string(),
                _ if i == 0 => "UTG".to_string(),
                _ => format!("UTG+{i}"),
            }
        };
        names.push(name);
    }
    names
}

/// One action of a decision: label, how often it is taken, the range and
/// (with `full`) the frequency of every hand class. Appends a line to `text`.
fn describe_action(edge: &[theta_preflop::betting::Action], strategy: &[f64], full: bool, text: &mut String) -> Value {
    describe(edge, strategy, true, full, text)
}

/// As [`describe_action`]; without `classes` the strategy is per bucket of a
/// card abstraction, which has no range notation, and the frequency is the
/// plain mean over the buckets.
fn describe(edge: &[theta_preflop::betting::Action], strategy: &[f64], classes: bool, full: bool, text: &mut String) -> Value {
    let label = format_path(edge);
    let label = label.trim_start_matches('[').trim_end_matches(']').to_string();
    if !classes {
        let frequency = strategy.iter().sum::<f64>() / strategy.len().max(1) as f64;
        text.push_str(&format!("  {label:<8} {:>5.1}%  (mean of {} buckets)\n", frequency * 100.0, strategy.len()));
        let mut action = json!({"action": label, "frequency": frequency, "buckets": strategy.len()});
        if full {
            action["strategy"] = json!(strategy);
        }
        return action;
    }
    let mut r = [0f32; NUM_CLASSES];
    for (c, slot) in r.iter_mut().enumerate() {
        *slot = strategy[c] as f32;
    }
    let frequency: f64 = (0..NUM_CLASSES).map(|c| strategy[c] * class_weight(c) as f64).sum::<f64>() / 1326.0;
    let notation = format_range(&r);
    text.push_str(&format!("  {label:<8} {:>5.1}%  {notation}\n", frequency * 100.0));
    let mut action = json!({"action": label, "frequency": frequency, "range": notation});
    if full {
        action["strategy"] = json!(strategy);
    }
    action
}

struct McOptions {
    iterations: u64,
    threads: usize,
    /// Refuse a tree above this many MB ([`theta_preflop::resources::check_memory`]).
    memory_mb: Option<u64>,
    sampling: SamplingArg,
    /// Boards a showdown is valued over; `None`: [`default_runouts`].
    runouts: Option<u32>,
    rng_state: Option<[u64; 4]>,
    seed: u64,
    max_active: Option<usize>,
    check: CheckRules,
    full: bool,
    /// Write the solved hand to this `.hrcz` file.
    save: Option<String>,
    abstraction: AbstractionArg,
    locks: Vec<LockArgs>,
    frequency_locks: Vec<FrequencyLockArgs>,
    /// Deals to sample before the locks are applied.
    lock_after: u64,
    reset: ResetArg,
    subtree: Option<SubtreeArgs>,
    /// What comes after the sampling: a new branch, sampling below a node,
    /// a target for the convergence indicator, a viewer save.
    more: branch::MoreOptions,
    /// Export a preflop decision's range as HRC's range view does.
    export: Option<crate::library::ExportArgs>,
    /// Return the size of the tree instead of solving it, giving up after
    /// this many nodes (0: never).
    estimate_only: Option<u64>,
    /// What else to show of the decisions, and in which unit.
    view: detail::ViewOptions,
    /// `postflop: realization`: exact postflop values at the flop (theta-preflop `realize`).
    realize: Option<realize::RealizeOptions>,
}

/// Puts a frequency lock on a decision of the Monte Carlo solver.
fn apply_frequency_lock(solver: &mut theta_preflop::mc::McSolver, lock: &FrequencyLockArgs) -> Result<(), String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let node = match &lock.node {
        Selector::Index(i) => *decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len()))?,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            *decisions
                .iter()
                .find(|&&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| format!("no decision is reached by \"{label}\""))?
        }
    };
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    let actions = decision.children.len();
    if lock.targets.len() != actions || !(lock.edge.is_empty() || lock.edge.len() == actions) {
        return Err(format!("the decision has {actions} actions; a frequency lock needs a target for each (negative for none)"));
    }
    if lock.targets.iter().chain(&lock.edge).any(|x| !x.is_finite()) || lock.targets.iter().any(|&t| t > 1.0) {
        return Err("frequency targets are numbers up to 1, or negative for none".into());
    }
    let wanted: Vec<Option<f64>> = lock.targets.iter().map(|&t| (t >= 0.0).then_some(t)).collect();
    let edge = if lock.edge.is_empty() { vec![0.0; actions] } else { lock.edge.clone() };
    decision.set_targets(&wanted, &edge)
}

/// Locks an action of the Monte Carlo solver. Unlike the enumerated engine's
/// workflow, nothing is reset: the regrets learned so far stay, as in HRC.
fn apply_mc_lock(solver: &mut theta_preflop::mc::McSolver, lock: &LockArgs) -> Result<(), String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let node = match &lock.node {
        Selector::Index(i) => *decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len()))?,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            *decisions
                .iter()
                .find(|&&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| format!("no decision is reached by \"{label}\""))?
        }
    };
    let children = solver.nodes[node].decision().unwrap().children.clone();
    let action = match &lock.action {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| format!("the decision has no action \"{label}\""))?
        }
    };
    if action >= children.len() {
        return Err(format!("the decision has {} actions", children.len()));
    }
    let target = match &lock.buckets {
        Some(_) if !lock.range.trim().is_empty() || lock.board.is_some() => {
            return Err("a lock takes either range (with board after the flop) or buckets".into())
        }
        Some(buckets) => buckets.clone(),
        None if lock.range.trim() == "current" => {
            let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
            return decision.lock_current(action);
        }
        None => mc_lock_frequencies(solver, node, action, &lock.range, lock.board.as_deref())?,
    };
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    decision.lock(action, &target)
}

/// The frequencies per bucket that locking `action` of decision `node` to `range` gives.
/// Before the flop, and after it with the stand-in abstraction whose buckets are the hand
/// classes, a bucket is a class of the range. After the flop of a whole hand with a card
/// abstraction the range (per combo, per class or both) is mapped onto the buckets through
/// `board` (`theta_preflop::mc::boardlock`): a bucket that combos of the board fall into takes the
/// mean of their weights, the others keep the action's current frequency. A postflop
/// calculation's nodes are per hand: the same mapping through its own board (which `board` may
/// extend to the decision's street, and must for a decision on a later street) gives each hand
/// in the range its weight ([`subtree_lock_board`]).
pub(crate) fn mc_lock_frequencies(
    solver: &theta_preflop::mc::McSolver,
    node: usize,
    action: usize,
    range: &str,
    board: Option<&str>,
) -> Result<Vec<f64>, String> {
    let d = solver.nodes[node].decision().ok_or("not a decision")?;
    if range.trim().is_empty() {
        return Err("a lock needs a range (or buckets)".into());
    }
    let subtree_board = match solver.subtree() {
        Some(subtree) if d.street > 0 => Some(subtree_lock_board(subtree, d.street, board)?),
        _ => None,
    };
    let board = subtree_board.as_deref().or(board);
    let by_class = |range: &str| -> Result<Vec<f64>, String> {
        let range = theta_preflop::range::parse_range(range).ok_or("a locked range is not a valid range")?;
        Ok(range.iter().map(|&x| x as f64).collect())
    };
    let Some(board) = board.map(str::trim).filter(|b| !b.is_empty()) else {
        if d.street == 0 || solver.buckets_are_classes(d.street) {
            return by_class(range);
        }
        return Err(format!(
            "this decision after the flop keeps a strategy per bucket of the card abstraction ({} buckets): give a board to map \
             the range onto them through that board, the frequencies per bucket (buckets), or \"current\"",
            d.buckets()
        ));
    };
    if d.street == 0 {
        return Err("a board is for decisions after the flop".into());
    }
    let cards = theta_preflop::cards::Board::parse(board).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?;
    let buckets = solver.board_buckets(node, &cards.streets)?;
    let per_combo = combo_weights(range)?;
    let keep: Vec<f64> = (0..d.buckets()).map(|b| d.average(b)[action]).collect();
    let (target, reached) = theta_preflop::mc::boardlock::frequencies_on_board(&buckets, &per_combo, &keep);
    if reached == 0 {
        return Err("no combo of this board has a bucket at this decision".into());
    }
    Ok(target)
}

/// The board a range lock on a decision of a postflop calculation is mapped through: the
/// calculation's own board, or `board` when given: the whole board, starting with the
/// calculation's own street by street, or only the cards after it (`"7h"`, `"7h 2c"`). A
/// decision on a later street needs those cards.
fn subtree_lock_board(subtree: &theta_preflop::mc::Subtree, street: usize, board: Option<&str>) -> Result<String, String> {
    use theta_preflop::cards::{parse_cards, Board};
    let own = Board { streets: subtree.boards.clone() };
    let own_text = own.to_string_by_street();
    let text = match board.map(str::trim).filter(|b| !b.is_empty()) {
        None => own_text.clone(),
        Some(text) => {
            let later = parse_cards(text).filter(|&cards| cards & own.cards() == 0 && cards.count_ones() <= 2);
            if later.is_some() {
                format!("{own_text}{}", text.replace([' ', ','], ""))
            } else {
                text.to_string()
            }
        }
    };
    let parsed = Board::parse(&text).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?;
    let fits = parsed.streets.len() >= own.streets.len() && own.streets.iter().zip(&parsed.streets).all(|(a, b)| a == b);
    let named = text.chars().filter(|c| !matches!(c, ' ' | ',')).count() / 2;
    if parsed.cards().count_ones() as usize != named {
        return Err("board: a card is there twice".into());
    }
    if !fits {
        return Err(format!("board: the calculation is played on {own_text}; give its cards first (or only the cards after them)"));
    }
    if parsed.streets.len() <= street {
        return Err(format!(
            "this decision is on the {}: give the board up to it (the calculation's board {own_text} and the cards after it)",
            ["preflop", "flop", "turn", "river"][street]
        ));
    }
    Ok(text)
}

fn mc_sampling(sampling: SamplingArg) -> theta_preflop::mc::Sampling {
    use theta_preflop::mc::Sampling;
    match sampling {
        SamplingArg::Plain => Sampling::Plain,
        SamplingArg::Explore => Sampling::Explore,
        SamplingArg::Pruned => Sampling::Pruned,
    }
}

fn mc_rng(a: &McOptions) -> Result<theta_preflop::mc::Rng, String> {
    use theta_preflop::mc::Rng;
    match a.rng_state {
        Some(_) if a.threads != 1 => Err("rng_state needs threads = 1".into()),
        Some(state) => Ok(Rng::new(state)),
        None => Ok(Rng::for_worker(a.seed, 0)),
    }
}

/// Arguments of the `load` operation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadArgs {
    path: String,
    #[serde(default)]
    iterations: u64,
    #[serde(default)]
    threads: usize,
    #[serde(default)]
    sampling: SamplingArg,
    #[serde(default)]
    rng_state: Option<[u64; 4]>,
    #[serde(default = "default_seed")]
    seed: u64,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    save: Option<String>,
    /// Return the file as it is instead of a solver's view of it.
    #[serde(default)]
    raw: bool,
    /// Before any sampling: HRC's Reset Strategies (`sums`) or Reset Regret (`all`).
    #[serde(default)]
    reset: ResetArg,
    /// More about every decision: `evs`, `reach`, `locks`.
    #[serde(default)]
    detail: Vec<detail::DetailArg>,
    /// Show the results in one of HRC's display units.
    #[serde(default)]
    display: Option<String>,
    /// Only these decisions of the tree in the result (`selection`).
    #[serde(default)]
    nodes: Option<selection::NodesArg>,
    /// What is done to the hand after its first run.
    #[serde(default)]
    steps: Vec<session::Step>,
    /// A postflop calculation: later board cards to show its strategies on.
    #[serde(default)]
    runout: Option<String>,
    /// Return this node only, read through the file's index.
    #[serde(default)]
    node: Option<usize>,
    /// With `nodes`: read only the decisions shown, through the file's index.
    #[serde(default)]
    lazy: bool,
    /// After the sampling, give a decision a new action with a tree below it.
    #[serde(default)]
    add_branch: Option<branch::AddBranchArgs>,
    /// Then sample below one decision only.
    #[serde(default)]
    solve_branch: Option<branch::SolveBranchArgs>,
    /// Stop sampling once HRC's convergence indicator is below this.
    #[serde(default)]
    target_ci: Option<f64>,
    /// Deals between two estimates of the indicator (0: every 15 seconds).
    #[serde(default)]
    ci_interval: u64,
    /// Also write a viewer save (`.hrcv`) to this file.
    #[serde(default)]
    save_viewer: Option<String>,
    /// Export a preflop decision's range as HRC's range view does.
    #[serde(default)]
    export: Option<crate::library::ExportArgs>,
}

fn saved_schema() -> Value {
    json!({
        "type": "object",
        "required": ["path"],
        "additionalProperties": false,
        "properties": {
            "path": {"type": "string", "description": "A .hrcz file (HRC's \"complete save\" of a Monte Carlo hand), a .theta file (the same in theta's format) or a .hrcv file (its \"viewer save\", which can be shown but not sampled)."},
            "iterations": {"type": "integer", "default": 0, "description": "Deals to sample on top of what the file has."},
            "threads": {"type": "integer", "default": 0, "description": "1 gives a repeatable run, 0 uses every core."},
            "sampling": {"enum": ["plain", "explore", "pruned"], "default": "pruned"},
            "rng_state": {"type": "array", "items": {"type": "integer"}, "minItems": 4, "maxItems": 4},
            "seed": {"type": "integer", "default": 1},
            "full": {"type": "boolean", "default": false, "description": "As for nash."},
            "save": {"type": "string", "description": "Write the hand, with the added deals, to this file: .hrcz, or .theta / no extension for theta's format."},
            "raw": {
                "type": "boolean", "default": false,
                "description": "Return the file's settings, state and nodes with their stored numbers, unprocessed."
            },
            "runout": {
                "type": "string",
                "description": "For a postflop calculation: later board cards (\"2c\" or \"2c 5d\") to show the \
                                decisions of later streets on, as nash's subtree.runout."
            },
            "node": {
                "type": "integer",
                "description": "Return only the node with this id (0 = root), read through the file's index without loading the rest, as HRC's viewer does."
            },
            "lazy": {
                "type": "boolean", "default": false,
                "description": "With nodes (decisions named by path) and nothing sampled or changed: read only the decisions shown and the lines to them, \
                                through the file's index, instead of the whole hand; in a fraction of a second for any size of file. The result is \
                                the same, without memory and with selection.decisions null, and says \"lazy\": true, with \"deals\". Where it \
                                cannot (a postflop calculation, an old index, raw, sampling, steps, full, ..) an error starting with \"lazy:\" \
                                says why: load it without lazy."
            },
            "add_branch": {
                "type": "object", "additionalProperties": false, "required": ["node", "action"],
                "description": "After the sampling: HRC's \"Add or Replace Action\". Gives a decision \
                                one more action (or replaces an existing one) with a newly built tree below it. \
                                The decision itself starts learning anew, the new nodes are empty, the rest of \
                                the tree keeps what it has learned.",
                "properties": {
                    "node": {"type": ["integer", "string"], "description": "The decision: its position among the decisions (0 = first) or its path, as for locks."},
                    "action": {"type": "string", "description": "F, X, C, or R with the total raised to in chips (\"R450\"); a raise is moved into the legal range."},
                    "tree": {"type": "object", "description": "Preflop rules for the tree below the action, as the tree argument of nash. Default: the calculation's own (push or fold for a loaded file)."},
                    "postflop": {"type": "object", "description": "Postflop rules for it, as the postflop argument of nash. Default: the calculation's own (none for a loaded file)."},
                    "max_active": {"type": "integer", "description": "Players allowed in a pot below the action; default: as in the calculation."},
                    "check_nodes": {"enum": ["auto", "plain", "check_down", "fold_tree", "fold"], "description": "As nash's check_nodes; default: as in the calculation."},
                    "iterations": {"type": "integer", "default": 0, "description": "Deals to sample over the whole tree once the branch is in place."}
                }
            },
            "solve_branch": {
                "type": "object", "additionalProperties": false, "required": ["node", "iterations"],
                "description": "Last: HRC's \"Selected Subtree\" sampling. Samples only deals that reach \
                                one decision, each player holding the range that gets there, and updates the tree \
                                from that decision down. For a decision of a whole-hand calculation whose parent \
                                is a preflop decision, as in HRC.",
                "properties": {
                    "node": {"type": ["integer", "string"], "description": "The decision to sample from: position or path."},
                    "iterations": {"type": "integer", "description": "Deals to sample below it."}
                }
            },
            "target_ci": {
                "type": "number",
                "description": "HRC's \"Until CI value is reached\". Stop sampling when its convergence \
                                indicator, which measures how much the strategies still moved lately, is below this \
                                (HRC suggests 1 to 10); iterations is then the most that is sampled. The indicator \
                                is returned as ci."
            },
            "ci_interval": {
                "type": "integer", "default": 0,
                "description": "With target_ci: deals between two estimates of the indicator. 0 does as HRC: an estimate every 15 seconds."
            },
            "save_viewer": {
                "type": "string",
                "description": "also write HRC's viewer save (.hrcv) to this file: the strategies of the first street and the tree one street further."
            },
            "export": crate::library::export_schema()
        }
    })
}

impl LoadArgs {
    /// The options of the run `load` does; `pre_hand` is the file's equity before the hand.
    /// Takes what it needs: the sampling, the reset and the runout stay.
    fn options(&mut self, pre_hand: Vec<f64>) -> Result<McOptions, String> {
        Ok(McOptions {
            iterations: self.iterations,
            threads: self.threads,
            memory_mb: None,
            sampling: self.sampling,
            runouts: None,
            rng_state: self.rng_state,
            seed: self.seed,
            max_active: None,
            check: CheckRules::default(),
            full: self.full,
            save: self.save.take(),
            abstraction: AbstractionArg::Unset,
            locks: Vec::new(),
            frequency_locks: Vec::new(),
            lock_after: 0,
            reset: ResetArg::None,
            subtree: None,
            more: branch::MoreOptions::new(
                self.add_branch.take(),
                self.solve_branch.take(),
                self.target_ci,
                self.ci_interval,
                self.save_viewer.take(),
                None,
            )?,
            export: self.export.take(),
            estimate_only: None,
            view: detail::ViewOptions {
                detail: std::mem::take(&mut self.detail),
                display: self.display.take(),
                nodes: self.nodes.take(),
                pre_hand: Some(pre_hand),
                steps: std::mem::take(&mut self.steps),
            },
            realize: None,
        })
    }
}

/// The `load` operation: a saved hand, shown and optionally solved further.
pub fn load(a: LoadArgs) -> Result<Output, String> {
    use theta_save::{Body, Save};
    let _building = crate::control::building();
    if let Some(id) = a.node {
        return branch::one_node(&a.path, id);
    }
    if a.lazy {
        let file = lazy::open(&a)?;
        let mut a = a;
        let options = a.options(file.equities("eqpre"))?;
        return lazy::view(file, &options);
    }
    let save = Save::read_file(&a.path)?;
    if a.raw {
        let nodes: Vec<Value> = save
            .nodes
            .iter()
            .map(|node| {
                let actions = format_path(&node.actions);
                match &node.body {
                    Body::Decision { street, player, children, data } => json!({
                        "type": "decision", "parent": node.parent, "actions": actions, "street": street,
                        "player": player, "children": children,
                        "data": data.as_ref().map(|d| json!({
                            "kind": d.kind, "buckets": d.buckets, "values": d.values,
                            "locked": d.locked.iter().map(|(action, f)| json!({"action": action, "frequencies": f})).collect::<Vec<_>>(),
                        })),
                    }),
                    Body::End { data } => json!({
                        "type": "end", "parent": node.parent, "actions": actions,
                        "data": data.as_ref().map(|d| json!({"rows": d.rows, "values": d.values})),
                    }),
                }
            })
            .collect();
        let text = format!("{} nodes
{}", nodes.len(), serde_json::to_string_pretty(&save.settings).unwrap_or_default());
        return Ok(Output { json: json!({"settings": save.settings, "state": save.state, "nodes": nodes}), text });
    }
    let mut a = a;
    let options = a.options(save.equities("eqpre"))?;
    if !save.is_complete() {
        return branch::view(&save, &options);
    }
    let (abstraction, set) = abstraction_of(&save.settings)?;
    let mut solver = save.solver(abstraction, mc_sampling(a.sampling), mc_rng(&options)?)?;
    // `SampleDealsJob`: the resets come before any sampling.
    session::reset_all(&mut solver, a.reset);
    let view = match (set, solver.subtree()) {
        (Some(set), Some(subtree)) => Some(SubtreeView::new(set, subtree, a.runout.as_deref())?),
        _ => None,
    };
    // Until something is sampled now, what the file's last run found is the best there is.
    let mut out = finish_monte_carlo(&options, solver, save.settings.clone(), Some(save.equities("eqpost")), view.as_ref())?;
    out.json["settings"] = save.settings.clone();
    Ok(out)
}

/// The `nash` operation with `engine: monte_carlo`.
fn run_monte_carlo(
    a: &McOptions,
    setup: HandSetup,
    model: EquityModel,
    rules: &TreeRules,
    postflop: &PostflopRules,
    script: Option<&theta_script::ScriptRules>,
) -> Result<Output, String> {
    use theta_preflop::mc::{ClassBuckets, McSolver};
    let max_active = a.max_active.unwrap_or(setup.players());
    if let Some(subtree) = &a.subtree {
        return run_subtree(a, subtree, setup, model, max_active, rules, postflop, script);
    }
    // Without betting after the flop no abstraction is consulted.
    let (abstraction, configuration): (Box<dyn theta_preflop::mc::Buckets>, Option<Value>) =
        if *postflop == PostflopRules::Off { (Box::new(ClassBuckets), None) } else { abstraction_for(&a.abstraction)? };
    let (handdata, eqmodel) = theta_save::settings::hand_settings(&setup, &model);
    // The settings of HRC's betting setup pages where they can describe the tree; "scripted" otherwise.
    let mut settings = json!({
        "handdata": handdata,
        "eqmodel": eqmodel,
        "treeconfig": caps::with_caps(handconfig::treeconfig(rules, postflop), &setup.caps),
        "engine": {"type": "montecarlo", "maxactive": max_active},
    });
    if let Some(configuration) = configuration {
        settings["engine"]["configuration"] = configuration;
    }
    let rng = mc_rng(a)?;
    let stores = McSolver::whole_hand_stores();
    let sizes = tree_sizes(a, &setup, max_active, rules, postflop, a.check, &*abstraction, &[], stores);
    if a.estimate_only.is_some() {
        rules_error(script)?;
        let (size, own) = sizes?;
        return Ok(with_time_estimate(a, setup.players(), size_output(&size, &own, &theta_preflop::mc::memory::tables(&model, &*abstraction)?)));
    }
    check_mc_memory(a, sizes, &theta_preflop::mc::memory::tables(&model, &*abstraction)?)?;
    let solver =
        McSolver::with_postflop(setup, model, max_active, rules, postflop, a.check, abstraction, mc_sampling(a.sampling), rng);
    // A tree built with an error is some other tree: the error comes first.
    rules_error(script)?;
    let Some(r) = &a.realize else { return finish_monte_carlo(a, solver?, settings, None, None) };
    let mut solver = solver?;
    crate::control::building_done();
    // The realization rounds sample with the run's runouts too.
    solver.set_runouts(a.runouts.unwrap_or(DEFAULT_RUNOUTS));
    let report = realize::prepare(a, r, &mut solver)?;
    let mut out = finish_monte_carlo(a, solver, settings, None, None)?;
    out.text = format!("{}{}", report["text"].as_str().unwrap_or(""), out.text);
    out.json["realization"] = report;
    Ok(out)
}

/// The `nash` operation with `subtree`: HRC's "postflop calculation", as
/// its wizard and `kq` set it up.
#[allow(clippy::too_many_arguments)]
fn run_subtree(
    a: &McOptions,
    args: &SubtreeArgs,
    setup: HandSetup,
    model: EquityModel,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    script: Option<&theta_script::ScriptRules>,
) -> Result<Output, String> {
    use theta_preflop::betting::Position;
    let n = setup.players();
    if *postflop == PostflopRules::Off {
        return Err("a subtree needs betting after the flop: give \"postflop\" (or a tree script)".into());
    }
    let board = Board::parse(&args.board)
        .filter(|b| b.streets.len() > 1)
        .ok_or_else(|| format!("cannot read the board \"{}\": three to five cards, like \"As9c7h\"", args.board))?;
    if args.ranges.len() != n {
        return Err(format!("{} ranges for {n} players; give one per seat (\"\" for any two cards)", args.ranges.len()));
    }
    let start = start_actions(&setup, &args.start)?;
    // Who is still to act in the hand: neither folded nor all-in.
    let mut before = Position::new(&setup);
    for &action in &start {
        before = before.replay(action)?;
    }
    let players: Vec<(bool, String)> = (0..n)
        .map(|p| {
            let active = !before.state.is_folded(p) && !before.state.is_all_in(p);
            // HRC gives every player a range; an empty one here means any two cards.
            let text = args.ranges[p].as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("100.0%");
            let weights = theta_preflop::mc::mask_range(&combo_weights(text)?, board.cards());
            // The settings carry the ranges as text, and the solver reads them from there.
            let text = theta_preflop::range::format_combo_range(&weights, 5);
            if text.is_empty() {
                return Err(format!("the range of player {p} ({}) has no hand left on this board", seat_names(n, setup.skip_sb)[p]));
            }
            Ok((active, text))
        })
        .collect::<Result<_, String>>()?;
    run_subtree_given(a, board, start, players, args.runout.as_deref(), setup, model, max_active, rules, postflop, script)
}

/// [`run_subtree`] once the board, the actions before it and every
/// player's range (as the text the settings carry, with whether the player
/// is still to act) are known.
#[allow(clippy::too_many_arguments)]
fn run_subtree_given(
    a: &McOptions,
    board: Board,
    start: Vec<theta_preflop::betting::Action>,
    players: Vec<(bool, String)>,
    runout: Option<&str>,
    setup: HandSetup,
    model: EquityModel,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    script: Option<&theta_script::ScriptRules>,
) -> Result<Output, String> {
    use theta_preflop::mc::McSolver;
    use theta_save::settings;
    let n = setup.players();
    let street = board.streets.len() - 1;
    let (handdata, eqmodel) = settings::hand_settings(&setup, &model);
    let streets = subtree_streets(&a.abstraction, street)?;
    let abstractions: Vec<Value> = streets
        .iter()
        .enumerate()
        .map(|(at, s)| match &s.id {
            Some(id) => json!({"street": at, "buckets": s.buckets, "id": id}),
            None => json!({"street": at, "buckets": s.buckets}),
        })
        .collect();
    let mut settings = json!({
        "handdata": handdata,
        "eqmodel": eqmodel,
        "treeconfig": caps::with_caps(handconfig::treeconfig_subtree(rules, postflop), &setup.caps),
        "subtree": settings::subtree_settings(&board, &start, &players),
        "engine": {"type": "montecarlo", "maxactive": max_active, "configuration": {"abstractions": abstractions}},
    });
    // The fold at a check node is offered on the streets whose buckets are
    // numbered per player (`qa.a(JsonObject)` returning the policy).
    let policy = |at: usize| if streets[at].buckets.is_some_and(|b| b < 0) { a.check.0[0] } else { CheckNode::Plain };
    let check = CheckRules([a.check.0[0], policy(1), policy(2), policy(3)]);
    let config = settings::abstraction_config(&settings)?.ok_or("no abstractions")?;
    let set = theta_preflop::abstraction::build(&config, theta_preflop::abstraction::Registry::global())?;
    settings::write_bucket_counts(&mut settings, &set, n);
    let stores = McSolver::subtree_stores([169, set.num_buckets(1), set.num_buckets(2), set.num_buckets(3)]);
    let subtree = settings::subtree_of(&settings, n)?.ok_or("no subtree")?;
    let sizes = tree_sizes(a, &setup, max_active, rules, postflop, check, &set, &start, stores);
    if a.estimate_only.is_some() {
        rules_error(script)?;
        let (size, own) = sizes?;
        return Ok(with_time_estimate(a, setup.players(), size_output(&size, &own, &theta_preflop::mc::memory::tables(&model, &set)?)));
    }
    check_mc_memory(a, sizes, &theta_preflop::mc::memory::tables(&model, &set)?)?;
    let view = SubtreeView::new(set.clone(), &subtree, runout)?;
    let solver = McSolver::with_subtree(
        setup,
        model,
        max_active,
        rules,
        postflop,
        check,
        Box::new(set),
        mc_sampling(a.sampling),
        mc_rng(a)?,
        &start,
        subtree,
        stores,
    );
    rules_error(script)?;
    let mut out = finish_monte_carlo(a, solver?, settings.clone(), None, Some(&view))?;
    if a.full {
        out.json["settings"] = settings;
    }
    Ok(out)
}

/// The decisions of a postflop calculation with the hands behind their
/// buckets, on the board of `view`. The range with which each player reaches
/// a node is its range at the start times the strategy of its actions on
/// the way (`lq.a(DecisionNode, oj, long[], int)`).
#[allow(clippy::too_many_arguments)]
fn subtree_nodes(
    solver: &theta_preflop::mc::McSolver,
    view: &SubtreeView,
    seats: &[String],
    full: bool,
    detail: &detail::Detail,
    index: usize,
    reach: &[Vec<f64>],
    chosen: Option<&selection::Chosen>,
    nodes: &mut Vec<Value>,
    text: &mut String,
) -> Result<(), String> {
    use theta_preflop::mc::NodeKind as McNode;
    use theta_preflop::range::format_combo_range;
    theta_preflop::interrupt::check()?;
    // A part of the tree: what is not on the way to a node shown is not looked at; the
    // decisions on the way are worked out for the ranges they pass on, and not shown.
    if chosen.is_some_and(|c| !c.on_way.contains(&index)) {
        return Ok(());
    }
    let shown = chosen.is_none_or(|c| c.shows(index));
    let mut scratch = String::new();
    let text = if shown { text } else { &mut scratch };
    let node = &solver.nodes[index];
    let path = node.path_string();
    let d = match &node.kind {
        McNode::Decision(d) => d,
        McNode::End(e) => {
            if full && shown {
                let n = seats.len();
                let equity: Vec<Vec<f64>> = (0..n).map(|p| (0..e.outcome_count()).map(|o| e.equity(o)[p]).collect()).collect();
                nodes.push(json!({"path": path, "type": "end", "players": e.players, "equity": equity}));
            }
            return Ok(());
        }
    };
    text.push_str(&format!("\n{path} {} to act\n", seats[d.actor]));
    let per_bucket: Vec<Vec<f64>> = (0..d.buckets()).map(|b| d.average(b)).collect();
    let mut value = json!({
        "path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor],
        "street": d.street, "visits": d.visits(), "buckets": d.buckets(),
    });
    // The bucket of every combo, when the board shown reaches this street.
    let buckets = match view.boards.get(..=d.street) {
        Some(boards) if !reach.is_empty() => view.set.combo_buckets(d.street, boards, d.actor)?,
        _ => None,
    };
    let overall = d.node_average();
    let mut actions = Vec::new();
    let mut below = Vec::new();
    for (i, &child) in d.children.iter().enumerate() {
        let label = format_path(&solver.nodes[child].edge);
        let label = label.trim_start_matches('[').trim_end_matches(']').to_string();
        let mut action = json!({"action": label});
        match &buckets {
            Some(buckets) => {
                let mine = &reach[d.actor];
                // How often each hand of the range takes this action.
                let played: Vec<f64> =
                    (0..mine.len()).map(|c| if mine[c] > 0.0 && buckets[c] >= 0 { per_bucket[buckets[c] as usize][i] } else { 0.0 }).collect();
                let weight: f64 = mine.iter().sum();
                let frequency = if weight > 0.0 { mine.iter().zip(&played).map(|(r, s)| r * s).sum::<f64>() / weight } else { 0.0 };
                let range = format_combo_range(&played, 3);
                let short: String = if range.len() > 150 { format!("{}..", &range[..150]) } else { range.clone() };
                text.push_str(&format!("  {label:<8} {:>5.1}%  {short}\n", frequency * 100.0));
                action["frequency"] = json!(frequency);
                action["range"] = json!(range);
                let mut next = reach.to_vec();
                for (r, s) in next[d.actor].iter_mut().zip(&played) {
                    *r *= s;
                }
                below.push(next);
            }
            None => {
                // Over all boards: the node's own strategy sums.
                let frequency = overall.as_ref().map_or(f64::NAN, |o| o[i]);
                text.push_str(&format!("  {label:<8} {:>5.1}%  (all hands and boards)\n", frequency * 100.0));
                action["frequency"] = json!(frequency);
                below.push(Vec::new());
            }
        }
        if full {
            action["strategy"] = json!(per_bucket.iter().map(|row| row[i]).collect::<Vec<f64>>());
        }
        actions.push(action);
    }
    if buckets.is_some() {
        value["range"] = json!(format_combo_range(&reach[d.actor], 3));
    }
    value["actions"] = json!(actions);
    if shown {
        detail::mc_node(solver, index, detail, &mut value)?;
        if buckets.is_some() {
            detail::combo_node(solver, index, detail, &view.boards, &view.set, &mut value)?;
        }
        nodes.push(value);
    }
    for (&child, reach) in d.children.iter().zip(&below) {
        subtree_nodes(solver, view, seats, full, detail, child, reach, chosen, nodes, text)?;
    }
    Ok(())
}

/// What the locks of a run will do to the decision with this number, reached
/// by this path, as far as its size goes: [`apply_frequency_lock`] and
/// [`apply_mc_lock`] before they happen. Two locks naming one action in
/// different ways (by number and by label) count as two.
fn planned_locks(a: &McOptions, index: usize, path: &[theta_preflop::betting::Action]) -> theta_preflop::mc::PlannedLocks {
    let mut label = None;
    let mut here = |node: &Selector| match node {
        Selector::Index(i) => *i == index,
        Selector::Label(wanted) => {
            let label = label.get_or_insert_with(|| strip(&format_path(path)).replace(' ', ""));
            strip(wanted).replace(' ', "") == *label
        }
    };
    let mut actions: Vec<String> = Vec::new();
    for lock in &a.locks {
        if here(&lock.node) {
            actions.push(match &lock.action {
                Selector::Index(i) => format!("#{i}"),
                Selector::Label(label) => strip(label).replace(' ', ""),
            });
        }
    }
    actions.sort();
    actions.dedup();
    let mut frequency_lock = false;
    for lock in &a.frequency_locks {
        if here(&lock.node) {
            // With no target and no edge the lock is removed (`Decision::set_targets`).
            frequency_lock = lock.targets.iter().any(|&t| t >= 0.0) || lock.edge.iter().any(|&e| e != 0.0);
        }
    }
    theta_preflop::mc::PlannedLocks { locked_actions: actions.len(), frequency_lock }
}

/// Refuses a Monte Carlo tree whose predicted size (tree and lookup tables, exact to the
/// allocation) is above the memory limit ([`theta_preflop::resources::check_memory`]), before it is
/// built. A tree that could not be sized is left to the build, which reports the problem itself.
fn check_mc_memory(
    a: &McOptions,
    sizes: Result<(theta_preflop::mc::TreeSize, theta_preflop::mc::OwnSize), String>,
    tables: &[theta_preflop::mc::memory::Table],
) -> Result<(), String> {
    let Ok((_, own)) = sizes else { return Ok(()) };
    let bytes = own.total_bytes() + tables.iter().map(|t| t.bytes).sum::<u64>();
    theta_preflop::resources::check_memory("this Monte Carlo tree", bytes, a.memory_mb)
        .map_err(|e| format!("{e} (estimate_only: true shows the size by street)"))
}

/// [`theta_preflop::mc::McSolver::tree_sizes`] with the caller's cancel flag and
/// the locks of the run, for trees of at most `estimate_limit` nodes (a
/// hundred million unless the caller says otherwise; 0: of any size).
#[allow(clippy::too_many_arguments)]
fn tree_sizes(
    a: &McOptions,
    setup: &HandSetup,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    check: CheckRules,
    abstraction: &dyn theta_preflop::mc::Buckets,
    start: &[theta_preflop::betting::Action],
    stores: [theta_preflop::mc::StoreKind; 4],
) -> Result<(theta_preflop::mc::TreeSize, theta_preflop::mc::OwnSize), String> {
    use theta_preflop::mc::McSolver;
    let control = crate::control::current();
    let cancel = control.as_ref().map(|c| &*c.cancel);
    let limit = a.estimate_only.unwrap_or_else(default_estimate_limit);
    let plan = |index: usize, path: &[theta_preflop::betting::Action]| planned_locks(a, index, path);
    let locks: Option<theta_preflop::mc::LockPlan> = if a.locks.is_empty() && a.frequency_locks.is_empty() { None } else { Some(&plan) };
    McSolver::tree_sizes(setup, max_active, rules, postflop, check, abstraction, start, stores, limit, cancel, locks)
}

/// The memory of a tree as the operations return it. At the top level HRC's
/// estimate (`mp`), untouched. Under `own` what this program holds for the
/// tree: `measured` on a tree that was built, predicted otherwise (the two
/// agree to the byte for a tree as it is built). Under `tables` the lookup
/// tables of the run, measured, and under `total` the two together.
fn memory_json(size: &theta_preflop::mc::TreeSize, own: &theta_preflop::mc::OwnSize, measured: bool, tables: &[theta_preflop::mc::memory::Table]) -> Value {
    use theta_preflop::mc::memory::{own_size_text, size_text};
    let sized = |bytes: u64| json!({"bytes": bytes, "size": own_size_text(bytes)});
    let own_streets: serde_json::Map<String, Value> = ["preflop", "flop", "turn", "river"]
        .iter()
        .enumerate()
        .map(|(s, name)| (name.to_string(), sized(own.decision_bytes[s])))
        .collect();
    let table_bytes: u64 = tables.iter().map(|t| t.bytes).sum();
    let mut own_json = sized(own.total_bytes());
    own_json["streets"] = Value::Object(own_streets);
    own_json["ends"] = sized(own.end_bytes);
    own_json["path_bytes"] = json!(own.path_bytes);
    own_json["measured"] = json!(measured);
    let mut tables_json = sized(table_bytes);
    tables_json["parts"] = tables.iter().map(|t| json!({"name": t.name, "bytes": t.bytes, "size": own_size_text(t.bytes)})).collect();
    let streets: serde_json::Map<String, Value> = ["preflop", "flop", "turn", "river"]
        .iter()
        .enumerate()
        .map(|(s, name)| {
            let bytes = size.decision_bytes[s];
            (name.to_string(), json!({"decisions": size.decisions[s], "bytes": bytes, "size": size_text(bytes)}))
        })
        .collect();
    let mut value = json!({
        "decisions": size.total_decisions(),
        "bytes": size.total_bytes(),
        "size": size_text(size.total_bytes()),
        "streets": streets,
        "ends": {"nodes": size.ends, "bytes": size.end_bytes, "size": size_text(size.end_bytes)},
        "own": own_json,
        "tables": tables_json,
        "total": sized(own.total_bytes() + table_bytes),
    });
    if measured {
        value["allocated_bytes"] = json!(own.total_bytes());
    }
    value
}

/// `estimate_only` with the time and the memory check ("estimate first"): `estimate` {memory_bytes,
/// ram_bytes, memory_limit, fits_in_memory, threads, est_seconds, est_seconds_range, method}.
/// Time: dealt hands / a rate measured on one heads-up 20bb tree with postflop play (2M deals in
/// 2.7 s on 11 threads of an M3 Pro, about 175k deals per CPU-second), scaled by players / 2;
/// a rough figure (range a third to three times).
fn with_time_estimate(a: &McOptions, players: usize, mut out: Output) -> Output {
    let bytes = out.json["memory"]["total"]["bytes"].as_u64().unwrap_or(0);
    let ram = theta_pio::theta_postflop::estimate::physical_memory();
    // The limit a run enforces ([`check_mc_memory`]).
    let limit = theta_preflop::resources::memory_limit(a.memory_mb);
    let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::MonteCarlo, a.threads);
    let speedup = 1.0 + (threads.min(11).max(1) - 1) as f64 * 0.55;
    let cpu = a.iterations as f64 / 175_000.0 * (players.max(2) as f64 / 2.0);
    // This machine's measured speed against the model's (theta tune), within 4x either way.
    let scale = theta_preflop::tuning::speed("mc_estimate_scale").map_or(1.0, |x| x.clamp(0.25, 4.0));
    let secs = cpu / speedup * scale;
    out.json["estimate"] = json!({
        "memory_bytes": bytes, "ram_bytes": ram, "memory_limit": limit, "fits_in_memory": limit.is_none_or(|l| bytes <= l),
        "threads": threads, "iterations": a.iterations, "est_seconds": secs, "est_seconds_range": [secs / 3.0, secs * 3.0],
        "method": "dealt hands / about 175k deals per CPU-second (measured on a heads-up 20bb Monte Carlo tree with postflop play, M3 Pro), \
                   x players / 2, threads at 55% efficiency, x speed_scale (this machine's measured speed against that model, theta tune; 1 untuned); \
                   rough: a third to three times",
        "speed_scale": scale,
    });
    out.text.push_str(&format!("\nTime: about {:.0} s ({:.0} to {:.0} s) for {} hands on {} threads (rough)", secs, secs / 3.0, secs * 3.0, a.iterations, threads));
    out
}

/// The result of `estimate_only`: first what this program will use, the
/// tree and then the lookup tables, then for reference the text of HRC's
/// tree page and its tooltip.
fn size_output(size: &theta_preflop::mc::TreeSize, own: &theta_preflop::mc::OwnSize, tables: &[theta_preflop::mc::memory::Table]) -> Output {
    use theta_preflop::mc::memory::{own_size_text, size_text};
    let table_bytes: u64 = tables.iter().map(|t| t.bytes).sum();
    let mut text = format!(
        "Memory this program needs: {} ({} tree + {} lookup tables)\n",
        own_size_text(own.total_bytes() + table_bytes),
        own_size_text(own.total_bytes()),
        own_size_text(table_bytes)
    );
    text.push_str(&format!("Tree: {}, {} decisions, {} end nodes\n", own_size_text(own.total_bytes()), size.total_decisions(), size.ends));
    for (s, name) in ["Preflop", "Flop", "Turn", "River"].iter().enumerate() {
        text.push_str(&format!("\t{name}: {}, {} decisions\n", own_size_text(own.decision_bytes[s]), size.decisions[s]));
    }
    text.push_str(&format!("\tEnd nodes: {}\n", own_size_text(own.end_bytes)));
    text.push_str(&format!("Lookup tables (shared by all runs of a process): {}\n", own_size_text(table_bytes)));
    for table in tables {
        text.push_str(&format!("\t{}: {}\n", table.name, own_size_text(table.bytes)));
    }
    text.push_str("\nHRC's estimate of the same tree, for reference:\n");
    text.push_str(&format!("Total Nodes: {}\nTotal Tree Size: {}\n", size.total_decisions(), size_text(size.total_bytes())));
    for (s, name) in ["Preflop", "Flop", "Turn", "River"].iter().enumerate() {
        text.push_str(&format!("{name}:\n\t{}, {} nodes\n", size_text(size.decision_bytes[s]), size.decisions[s]));
    }
    text.push_str(&format!("\nEquity Caches:\n\t{}", size_text(size.end_bytes)));
    Output { json: json!({"engine": "monte_carlo", "estimate_only": true, "memory": memory_json(size, own, false, tables)}), text }
}

/// Samples, saves if asked to, and reports.
fn finish_monte_carlo(
    a: &McOptions,
    mut solver: theta_preflop::mc::McSolver,
    settings: Value,
    earlier_ev: Option<Vec<f64>>,
    view: Option<&SubtreeView>,
) -> Result<Output, String> {
    crate::control::building_done();
    let iterations_before = solver.iterations;
    let sampled = sample_monte_carlo(a, &mut solver, &settings)?;
    report_monte_carlo(a, &solver, &settings, earlier_ev, view, iterations_before, sampled)
}

/// What [`sample_monte_carlo`] found on the way: the convergence indicator, whether it was
/// stopped, HRC's warnings.
pub(crate) type Sampled = (Option<f64>, bool, Vec<Value>);

/// The part of [`finish_monte_carlo`] that changes the hand: locks, sampling, branches, steps,
/// and the files asked for.
impl McOptions {
    /// Whether the run has parts after its first sampling that can still fail (locks, a branch,
    /// steps): a live session then keeps a copy of the hand to go back to.
    pub(crate) fn has_later_parts(&self) -> bool {
        !self.locks.is_empty() || !self.frequency_locks.is_empty() || self.more.has_branch() || !self.view.steps.is_empty()
    }
}

/// Boards a Monte Carlo showdown is valued over when the call does not say
/// (`results/mc_cache_2026-12-14.md`); HRC mode always plays one.
pub(crate) const DEFAULT_RUNOUTS: u32 = 8;

fn sample_monte_carlo(a: &McOptions, solver: &mut theta_preflop::mc::McSolver, settings: &Value) -> Result<Sampled, String> {
    use theta_preflop::mc::NodeKind as McNode;
    solver.set_runouts(a.runouts.unwrap_or(DEFAULT_RUNOUTS));
    let sample = |solver: &mut theta_preflop::mc::McSolver, deals: u64| match a.threads {
        _ if deals == 0 => {}
        1 => solver.run(deals),
        t => solver.run_parallel(deals, theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::MonteCarlo, t), a.seed),
    };
    if !a.locks.is_empty() || !a.frequency_locks.is_empty() {
        sample(&mut *solver, a.lock_after);
        for lock in &a.frequency_locks {
            apply_frequency_lock(&mut *solver, lock)?;
        }
        for lock in &a.locks {
            apply_mc_lock(&mut *solver, lock)?;
        }
        if a.reset != ResetArg::None {
            for node in &mut solver.nodes {
                if let McNode::Decision(decision) = &mut node.kind {
                    decision.reset(a.reset == ResetArg::All);
                }
            }
        }
    }
    let (ci, cancelled, warnings) = branch::sample_more(a, &mut *solver, &sample)?;
    let sampled = solver.iterations > 0;
    session::run_mc(&a.view.steps, &mut *solver, &sample, sampled)?;
    if let Some(path) = &a.more.save_viewer {
        theta_save::Save::of_solver(&*solver, settings.clone())?.viewer().write_file(path)?;
    }
    if let Some(path) = &a.save {
        theta_save::Save::of_solver(&*solver, settings.clone())?.write_file(path)?;
    }
    Ok((ci, cancelled, warnings))
}

/// The part of [`finish_monte_carlo`] that shows the hand. `iterations_before` is the count of
/// deals before the sampling.
fn report_monte_carlo(
    a: &McOptions,
    solver: &theta_preflop::mc::McSolver,
    settings: &Value,
    earlier_ev: Option<Vec<f64>>,
    view: Option<&SubtreeView>,
    iterations_before: u64,
    (ci, cancelled, warnings): Sampled,
) -> Result<Output, String> {
    use theta_preflop::mc::NodeKind as McNode;
    let n = solver.setup.players();

    // A call that sampled nothing (a hand built or loaded) can be given up while its result is
    // made; after a sampling the result is all there is of it, and it is made to the end.
    let _results = (solver.iterations == iterations_before && a.view.steps.is_empty()).then(crate::control::results);
    let seats = seat_names(n, solver.setup.skip_sb);
    let mut start = solver.start_equity()?;
    let mut ev = match earlier_ev {
        Some(earlier) if solver.iterations == 0 && earlier.len() == n => earlier,
        _ => solver.ev(),
    };
    let detail = a.view.detail_of(&solver.valuation.model, solver.setup.big_blind, &start)?;
    detail.convert(&mut start);
    detail.convert(&mut ev);
    let mut text = String::new();
    for p in 0..n {
        text.push_str(&format!("{:<5} start {:>10.4}  ev {:>10.4}  ({:+.4})\n", seats[p], start[p], ev[p], ev[p] - start[p]));
    }
    let mut nodes = Vec::new();
    let chosen = a.view.nodes.as_ref().map(|arg| selection::choose(solver, arg));
    if let Some(view) = view {
        let reach: Vec<Vec<f64>> = view.ranges.iter().map(|r| r.clone().unwrap_or_else(|| vec![1.0; 1326])).collect();
        let dead = *view.boards.last().unwrap();
        let reach: Vec<Vec<f64>> = reach.iter().map(|r| theta_preflop::mc::mask_range(r, dead)).collect();
        subtree_nodes(&solver, view, &seats, a.full, &detail, 0, &reach, chosen.as_ref(), &mut nodes, &mut text)?;
    }
    let every: Box<dyn Iterator<Item = usize>> = match &chosen {
        Some(chosen) => Box::new(chosen.shown.iter().copied()),
        None => Box::new(0..solver.nodes.len()),
    };
    // Each node's entry is made on its own, on every core, and the entries are put together
    // in tree order: the same result as making them one after another.
    let indices: Vec<usize> = every.filter(|_| view.is_none()).collect();
    let stop = theta_preflop::interrupt::flag();
    let full = a.full;
    let entry = |index: usize| -> Result<(Option<Value>, String), String> {
        if stop.as_ref().is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(theta_preflop::interrupt::STOPPED.to_string());
        }
        let mut text = String::new();
        let node = &solver.nodes[index];
        let path = node.path_string();
        let value = match &node.kind {
            McNode::Decision(d) => {
                text.push_str(&format!("\n{path} {} to act\n", seats[d.actor]));
                let per_class: Vec<Vec<f64>> = (0..d.buckets()).map(|c| d.average(c)).collect();
                let actions: Vec<Value> = d
                    .children
                    .iter()
                    .enumerate()
                    .map(|(i, &child)| {
                        let strategy: Vec<f64> = per_class.iter().map(|row| row[i]).collect();
                        let classes = solver.buckets_are_classes(d.street);
                        describe(&solver.nodes[child].edge, &strategy, classes, full, &mut text)
                    })
                    .collect();
                let mut value = json!({
                    "path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor],
                    "street": d.street, "visits": d.visits(), "actions": actions,
                });
                detail::mc_node(&solver, index, &detail, &mut value)?;
                Some(value)
            }
            McNode::End(e) if full => {
                let equity: Vec<Vec<f64>> =
                    (0..n).map(|p| (0..e.outcome_count()).map(|o| e.equity(o)[p]).collect()).collect();
                Some(json!({"path": path, "type": "end", "players": e.players, "equity": equity}))
            }
            McNode::End(_) => None,
        };
        Ok((value, text))
    };
    for made in in_order_on_every_core(&indices, entry) {
        theta_preflop::interrupt::check()?;
        let (value, part) = made?;
        text.push_str(&part);
        nodes.extend(value);
    }
    if view.is_none() {
        detail::mark_rare_mc(solver, &mut nodes, &seats);
    }
    let mut value = json!({
        "seats": seats, "start_equity": start, "ev": ev, "engine": "monte_carlo",
        "iterations": solver.iterations, "nodes": nodes,
        "memory": memory_json(&solver.size(), &solver.own_size(), true, &solver.tables()?),
    });
    if let Some(chosen) = &chosen {
        value["selection"] = chosen.json(solver);
    }
    if cancelled {
        value["cancelled"] = json!(true);
    }
    if let Some(view) = view {
        value["board"] = json!(Board { streets: view.boards.clone() }.to_string_by_street());
    }
    detail.describe(&solver.setup, &mut value);
    if !warnings.is_empty() {
        value["warnings"] = Value::Array(warnings);
    }
    if a.full {
        value["ev_sum"] = json!(solver.ev_sum());
    }
    if let Some(export) = &a.export {
        value["export"] = crate::library::export_mc(&solver, export, &settings)?;
    }
    if let Some(ci) = ci {
        // HRC's "CI: %.2f"; "CI: ~" while there is no estimate.
        value["ci"] = if ci.is_nan() { Value::Null } else { json!(ci) };
        text = format!("{}\n{text}", if ci.is_nan() { "CI: ~".to_string() } else { format!("CI: {ci:.2}") });
    }
    Ok(Output { json: value, text: text.trim_end().to_string() })
}

/// `make` of every item, worked out on every core, in the order of `items`. Each result
/// depends only on its item, so the list is the same as making them one after another.
fn in_order_on_every_core<T, R>(items: &[T], make: impl Fn(T) -> R + Sync) -> Vec<R>
where
    T: Copy + Sync,
    R: Send,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    let threads = theta_preflop::resources::threads().min(items.len() / 64).max(1);
    if threads <= 1 {
        return items.iter().map(|&item| make(item)).collect();
    }
    const BATCH: usize = 32;
    let next = AtomicUsize::new(0);
    let parts: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let first = next.fetch_add(BATCH, Ordering::Relaxed);
                        if first >= items.len() {
                            break done;
                        }
                        for i in first..(first + BATCH).min(items.len()) {
                            done.push((i, make(items[i])));
                        }
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("a worker panicked")).collect()
    });
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for (i, r) in parts.into_iter().flatten() {
        out[i] = Some(r);
    }
    out.into_iter().map(|r| r.expect("every item was made")).collect()
}

/// What a watched run of the enumerated engine reports besides its iterations: the factor of
/// the display unit for "Max. Exploit", and which step of a session it is (`None`: the first run).
pub(crate) struct Watch {
    pub factor: f64,
    pub step: Option<usize>,
}

/// HRC's "Max. Exploit": the largest exploitability of a player, in the display unit.
pub(crate) fn max_exploit(solver: &Solver, factor: f64) -> Result<f64, String> {
    let mut worst = 0f64;
    for p in 0..solver.setup.players() {
        worst = worst.max(solver.exploitability(p)?);
    }
    Ok(worst * factor)
}

/// The progress of a run of the enumerated engine, as a job and a live session report it.
pub(crate) fn enumerated_progress(
    step: Option<usize>,
    iteration: usize,
    total: usize,
    started: std::time::Instant,
    exploit: Option<f64>,
    done: bool,
) -> Value {
    json!({
        "phase": "enumerated",
        "step": step,
        "iteration": iteration,
        "total": total,
        "fraction": iteration as f64 / total.max(1) as f64,
        "elapsed_ms": started.elapsed().as_millis() as u64,
        "status": format!("Iteration {iteration}/{total}"),
        "max_exploit": exploit,
        "done": done,
        "cancelled": false,
    })
}

/// The iterations of the enumerated engine. Under a [`crate::control::Control`] (a job) each
/// one is reported as HRC's job does ("Iteration n/N", and a few times a second `max_exploit`,
/// HRC's "Max. Exploit": the largest exploitability of a player, in the display unit) and the
/// cancel flag ends the run with what it has; the result is then that of the iterations done.
/// Returns whether it was stopped.
pub(crate) fn iterate_watched(solver: &mut Solver, count: usize, total: usize, watch: &Watch) -> Result<bool, String> {
    let Some(control) = crate::control::current() else {
        solver.iterate(count)?;
        return Ok(false);
    };
    let started = std::time::Instant::now();
    let before = total - count;
    let mut exploit: Option<f64> = None;
    let mut measured = started;
    for done in 1..=count {
        if control.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(true);
        }
        solver.iterate(1)?;
        if let Some(progress) = &control.progress {
            let iteration = before + done;
            if done == count || exploit.is_none() || measured.elapsed().as_millis() >= 300 {
                exploit = Some(max_exploit(solver, watch.factor)?);
                measured = std::time::Instant::now();
            }
            progress(&enumerated_progress(watch.step, iteration, total, started, exploit, done == count));
        }
    }
    Ok(false)
}

pub fn run(a: NashArgs) -> Result<Output, String> {
    match prepare(a)? {
        Prepared::Done(output) => Ok(output),
        Prepared::Enumerated(mut hand) => {
            let watch = Watch { factor: hand.factor, step: None };
            let mut cancelled = iterate_watched(&mut hand.solver, hand.first, hand.first + hand.traced, &watch)?;
            if !cancelled {
                cancelled = session::run_nash(&hand.steps, &mut hand.solver, hand.seed, hand.factor)?;
            }
            report(&mut hand.solver, &hand.view, &hand.trace, &hand.json_settings, cancelled)
        }
    }
}

/// What `nash` shows of a hand of the enumerated engine, besides the hand itself.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReportArgs {
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub detail: Vec<detail::DetailArg>,
    #[serde(default)]
    pub display: Option<String>,
    #[serde(default)]
    pub nodes: Option<selection::NodesArg>,
    #[serde(default)]
    pub plots: Vec<plots::PlotArgs>,
    #[serde(default)]
    pub export: Option<crate::library::ExportArgs>,
    #[serde(default)]
    pub pio_export: Option<crate::tools::PioNashArgs>,
    #[serde(default)]
    pub json_export: Option<crate::archive::ExportOptions>,
}

/// A hand of the enumerated engine before its first run: the tree with the locks of the call.
pub(crate) struct EnumeratedHand {
    pub solver: Solver,
    /// Iterations of the first run that are still to do, and those done while tracing.
    pub first: usize,
    pub traced: usize,
    pub steps: Vec<session::Step>,
    pub seed: u64,
    /// The factor of the display unit, for "Max. Exploit".
    pub factor: f64,
    pub trace: Vec<Value>,
    /// What HRC keeps as the settings of such a hand, for `json_export`.
    pub json_settings: Value,
    pub view: ReportArgs,
}

pub(crate) enum Prepared {
    /// The Monte Carlo engine: the whole call.
    Done(Output),
    Enumerated(Box<EnumeratedHand>),
}

/// `nash` up to the first iteration of the enumerated engine.
pub(crate) fn prepare(a: NashArgs) -> Result<Prepared, String> {
    let _building = crate::control::building();
    if a.stacks.iter().chain([&a.big_blind, &a.small_blind, &a.ante]).any(|x| !x.is_finite()) {
        return Err("amounts must be finite numbers".into());
    }
    let mut setup =
        HandSetup::new(a.stacks.iter().map(|&s| units(s)).collect(), units(a.big_blind), units(a.small_blind), units(a.ante));
    setup.skip_sb = a.skip_sb;
    setup.moving_button = a.moving_button;
    setup.ante_type = match a.ante_type {
        AnteKind::Regular => AnteType::Regular,
        AnteKind::BbAnteFirst => AnteType::BigBlindAnteFirst,
        AnteKind::BbBlindFirst => AnteType::BigBlindBlindFirst,
    };
    setup.straddle = match a.straddle {
        StraddleKind::Off => Straddle::Off,
        StraddleKind::Single => Straddle::Single,
        StraddleKind::Double => Straddle::Double,
        StraddleKind::Button => Straddle::Button,
    };
    setup.caps = caps::of_arguments(&a.tree, &a.postflop)?;
    let auto_depth = fgsdepth::of_arguments(&a.equity, a.stacks.len())?;
    let mut model = a.equity.into_model()?;
    fgsdepth::apply(&mut model, auto_depth);
    let algorithm = match a.algorithm {
        AlgorithmArg::FictitiousPlay => AlgorithmKind::FictitiousPlay,
        AlgorithmArg::CfrPlus => AlgorithmKind::CfrPlus { seed: a.seed },
    };
    let realization = a.postflop.realization();
    if realization.is_some() && a.engine != EngineArg::MonteCarlo {
        return Err("the realization postflop model needs the monte_carlo engine".into());
    }
    if realization.as_ref().is_some_and(|r| r.settings.leafnet_icm) && !matches!(model, EquityModel::Icm { bounty: None, .. }) {
        return Err("the ICM leaf net (postflop leafnet icm: true) needs ICM payouts without bounties (equity model icm)".into());
    }
    let script = a.tree.script_rules()?;
    let (rules, postflop) = match &script {
        Some(script) => {
            if !matches!(a.postflop, PostflopArgs::Off | PostflopArgs::Realization { .. } | PostflopArgs::Leafnet { .. }) {
                return Err("a tree script supplies the postflop rules too: leave \"postflop\" out (or give the realization model)".into());
            }
            // The enumerated engine stops at the flop and uses the preflop functions only; so does the
            // realization model, which values the flop with exact solves instead.
            let postflop = if a.engine == EngineArg::MonteCarlo && realization.is_none() { script.postflop_rules() } else { PostflopRules::Off };
            (script.tree_rules(), postflop)
        }
        None => (a.tree.into_rules()?, a.postflop.into_rules()?),
    };
    let check = a.check_nodes.rules(model.has_bounty());
    if a.engine != EngineArg::MonteCarlo && postflop != PostflopRules::Off {
        return Err("betting after the flop needs the monte_carlo engine".into());
    }
    if a.engine == EngineArg::MonteCarlo {
        if a.trace > 0 {
            return Err("trace needs the enumerated engine".into());
        }
        if a.pio_export.is_some() {
            return Err("with the monte_carlo engine, save the hand and use the pio_export operation".into());
        }
        if a.json_export.is_some() {
            return Err("with the monte_carlo engine, save the hand and use the json_export operation".into());
        }
        if !a.plots.is_empty() {
            return Err("plots need the enumerated engine; HRC has them for enumerated hands only".into());
        }
        let options = McOptions {
            iterations: a.iterations.unwrap_or(1_000_000) as u64,
            threads: a.threads,
            memory_mb: a.memory_mb,
            sampling: a.sampling,
            runouts: a.runouts,
            rng_state: a.rng_state,
            seed: a.seed,
            max_active: a.max_active,
            check,
            full: a.full,
            save: a.save.clone(),
            abstraction: a.abstraction.clone(),
            locks: a.locks.clone(),
            frequency_locks: a.frequency_locks.clone(),
            lock_after: a.lock_after as u64,
            reset: a.lock_reset,
            subtree: a.subtree.clone(),
            more: branch::MoreOptions::new(
                a.add_branch,
                a.solve_branch,
                a.target_ci,
                a.ci_interval,
                a.save_viewer,
                Some((&rules, &postflop, a.max_active, check)),
            )?,
            export: a.export.clone(),
            estimate_only: a.estimate_only.then_some(a.estimate_limit),
            view: detail::ViewOptions { detail: a.detail.clone(), display: a.display.clone(), nodes: a.nodes.clone(), pre_hand: None, steps: a.steps.clone() },
            realize: realization,
        };
        return run_monte_carlo(&options, setup, model, &rules, &postflop, script.as_deref()).map(Prepared::Done);
    }
    if a.models.as_ref().is_some_and(|m| !m.is_null()) && a.engine == EngineArg::MonteCarlo {
        return Err("player models (models) need the enumerated engine".into());
    }
    if a.save.is_some() {
        return Err("save needs the monte_carlo engine; HRC keeps no results of enumerated hands either".into());
    }
    if a.subtree.is_some() {
        return Err("subtree needs the monte_carlo engine".into());
    }
    if !a.frequency_locks.is_empty() {
        return Err("frequency_locks need the monte_carlo engine".into());
    }
    if a.add_branch.is_some() || a.solve_branch.is_some() || a.target_ci.is_some() || a.save_viewer.is_some() {
        return Err("add_branch, solve_branch, target_ci and save_viewer need the monte_carlo engine".into());
    }
    if a.estimate_only {
        return Err("estimate_only needs the monte_carlo engine".into());
    }
    let iterations = a.iterations.unwrap_or(300);
    // What HRC keeps as the settings of such a hand (`HandSetupWizard.m1222_a`).
    let json_settings = {
        let (handdata, eqmodel) = theta_save::settings::hand_settings(&setup, &model);
        let mode = if rules == TreeRules::PushFold { "basic" } else { "scripted" };
        json!({
            "handdata": handdata,
            "eqmodel": eqmodel,
            "treeconfig": {"mode": mode},
            "engine": {"type": "enumerated", "maxactive": a.max_active.unwrap_or(3)},
        })
    };
    let solver = Solver::with_rules(setup, model, a.max_active.unwrap_or(3), algorithm, &rules, check);
    rules_error(script.as_deref())?;
    let mut solver = solver?;
    crate::control::building_done();

    // HRC's workflow: solve, lock ranges, then re-run from a fresh step size.
    if !a.locks.is_empty() {
        solver.iterate(a.lock_after)?;
        for lock in &a.locks {
            apply_lock(&mut solver, lock)?;
        }
        solver.restart();
        solver.iterations = 0;
    }
    // Player models on seats: locked reads, or trust the read (crate::models::preflop).
    if let Some(m) = a.models.as_ref().filter(|m| !m.is_null()) {
        crate::models::preflop::apply(&mut solver, m, iterations)?;
    }

    let mut trace = Vec::new();
    let traced = if a.full { a.trace.min(iterations) } else { 0 };
    for _ in 0..traced {
        solver.iterate(1)?;
        let step: Vec<Value> = solver.nodes.iter().filter_map(|n| n.decision()).map(|d| json!(d.strategy)).collect();
        trace.push(Value::Array(step));
    }
    let view = ReportArgs {
        full: a.full,
        detail: a.detail,
        display: a.display,
        nodes: a.nodes,
        plots: a.plots,
        export: a.export,
        pio_export: a.pio_export,
        json_export: a.json_export,
    };
    // The unit "Max. Exploit" is reported in while the iterations run.
    let factor = view.options().detail_of(&solver.valuation.model, solver.setup.big_blind, &solver.start_equity()?)?.factor();
    Ok(Prepared::Enumerated(Box::new(EnumeratedHand {
        solver,
        first: iterations - traced,
        traced,
        steps: a.steps,
        seed: a.seed,
        factor,
        trace,
        json_settings,
        view,
    })))
}

impl ReportArgs {
    fn options(&self) -> detail::ViewOptions {
        detail::ViewOptions { detail: self.detail.clone(), display: self.display.clone(), nodes: self.nodes.clone(), pre_hand: None, steps: Vec::new() }
    }
}

/// The result of `nash` for a hand of the enumerated engine as it is. With plots the tree is
/// left a little changed (a plot works on it).
pub(crate) fn report(solver: &mut Solver, a: &ReportArgs, trace: &[Value], json_settings: &Value, cancelled: bool) -> Result<Output, String> {
    let view = a.options();
    let n = solver.setup.players();
    let seats = seat_names(n, solver.setup.skip_sb);
    let mut ev = (0..n).map(|p| solver.ev(p)).collect::<Result<Vec<f64>, String>>()?;
    let mut exploit = (0..n).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, String>>()?;
    let mut start = solver.start_equity()?;
    let detail = view.detail_of(&solver.valuation.model, solver.setup.big_blind, &start)?;
    for values in [&mut ev, &mut exploit, &mut start] {
        detail.convert(values);
    }

    let mut text = String::new();
    for p in 0..n {
        text.push_str(&format!(
            "{:<5} start {:>10.4}  ev {:>10.4}  ({:+.4})  exploitable by {:.6}\n",
            seats[p],
            start[p],
            ev[p],
            ev[p] - start[p],
            exploit[p]
        ));
    }
    let mut nodes = Vec::new();
    let chosen = view.nodes.as_ref().map(|arg| selection::choose(&*solver, arg));
    for (index, node) in solver.nodes.iter().enumerate() {
        if chosen.as_ref().is_some_and(|c| !c.shows(index)) {
            continue;
        }
        let path = node.path_string();
        match &node.kind {
            NodeKind::Decision(d) => {
                text.push_str(&format!("\n{path} {} to act\n", seats[d.actor]));
                let mut actions = Vec::new();
                for (i, &child) in d.children.iter().enumerate() {
                    actions.push(describe_action(&solver.nodes[child].edge, &d.strategy[i], a.full, &mut text));
                }
                let mut value = json!({"path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor], "actions": actions});
                detail::nash_node(solver, index, &detail, &mut value)?;
                nodes.push(value);
            }
            NodeKind::End(e) if a.full => {
                let kind = match e.kind {
                    EndKind::Uncontested => "uncontested",
                    EndKind::UncontestedPair => "uncontested_pair",
                    EndKind::UncontestedTriple => "uncontested_triple",
                    EndKind::Showdown2 => "showdown2",
                    EndKind::Showdown3 => "showdown3",
                };
                let stacks: Vec<Vec<f64>> =
                    e.states.iter().map(|s| s.stacks.iter().map(|&x| x as f64 / 100.0).collect()).collect();
                nodes.push(json!({"path": path, "type": kind, "players": node.players, "stacks": stacks, "equity": e.equity}));
            }
            NodeKind::End(_) => {}
        }
    }
    detail::mark_rare_exact(solver, &mut nodes, &seats);
    let mut value = json!({
        "seats": seats, "start_equity": start, "ev": ev, "exploitability": exploit,
        "iterations": solver.iterations, "nodes": nodes,
    });
    if let Some(chosen) = &chosen {
        value["selection"] = chosen.json(&*solver);
    }
    if cancelled {
        value["cancelled"] = json!(true);
    }
    detail.describe(&solver.setup, &mut value);
    crate::models::preflop::describe(solver, &|v: &mut [f64]| detail.convert(v), &mut value);
    if a.full {
        value["end_states"] = json!(solver.end_state_count());
    }
    if !trace.is_empty() {
        value["trace"] = Value::Array(trace.to_vec());
    }
    if let Some(export) = &a.export {
        value["export"] = crate::library::export(solver, export)?;
    }
    if let Some(pio) = &a.pio_export {
        value["pio_export"] = crate::tools::pio_of_nash(solver, pio)?;
    }
    if let Some(export) = &a.json_export {
        value["json_export"] = crate::archive::json_export_of_nash(solver, json_settings, export)?;
    }
    if !a.plots.is_empty() {
        // Last: a plot works on the tree itself.
        value["plots"] = Value::Array(plots::run(&a.plots, solver, &seats, detail.factor())?);
    }
    Ok(Output { json: value, text: text.trim_end().to_string() })
}

#[cfg(test)]
mod tests {
    use super::seat_names;

    #[test]
    fn seats() {
        assert_eq!(seat_names(2, false), ["SB", "BB"]);
        assert_eq!(seat_names(3, false), ["BU", "SB", "BB"]);
        assert_eq!(seat_names(3, true), ["CO", "BU", "BB"]);
        assert_eq!(seat_names(6, false), ["LJ", "HJ", "CO", "BU", "SB", "BB"]);
        assert_eq!(seat_names(9, false), ["UTG", "UTG+1", "UTG+2", "LJ", "HJ", "CO", "BU", "SB", "BB"]);
    }
}
