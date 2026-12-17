//! The `nash` operation's arguments: the request types, their defaults and their conversion
//! into the preflop engine's settings (tree rules, postflop rules, locks, equity model, rake).

use super::*;

/// A calculation that starts on the flop, turn or river (HRC's "postflop
/// calculation"): the hand of the other arguments after the actions `start`.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct SubtreeArgs {
    /// The board so far: three, four or five cards.
    pub(super) board: String,
    /// The actions before the board's last street, in order: `"R250, C"`.
    #[serde(default)]
    pub(super) start: String,
    /// One range per seat; `null` or `""` for any two cards.
    pub(super) ranges: Vec<Option<String>>,
    /// Later board cards, only for showing the strategies of later streets.
    #[serde(default)]
    pub(super) runout: Option<String>,
}

/// The precomputed abstraction HRC calls "IR 16k".
pub(super) const IR_BUCKETS: i32 = 16384;

/// The abstraction of each street of a postflop calculation that starts on
/// `street`, from the `abstraction` argument: one kind for all streets or
/// three, of `perfect`, `strict`, `balanced`, `relaxed`, `ir`. Left out,
/// they are the ones HRC's wizard preselects (`gK`).
pub(super) fn subtree_streets(arg: &AbstractionArg, street: usize) -> Result<Vec<StreetConfig>, String> {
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
pub(super) fn combo_weights(text: &str) -> Result<Vec<f64>, String> {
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
pub(super) fn start_actions(setup: &HandSetup, text: &str) -> Result<Vec<theta_preflop::betting::Action>, String> {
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
pub(super) struct SubtreeView {
    pub(super) set: AbstractionSet,
    pub(super) boards: Vec<CardSet>,
    pub(super) ranges: Vec<Option<Vec<f64>>>,
}

impl SubtreeView {
    /// `runout` adds cards to the calculation's board, so that decisions on
    /// later streets can be shown too.
    pub(super) fn new(set: AbstractionSet, subtree: &theta_preflop::mc::Subtree, runout: Option<&str>) -> Result<Self, String> {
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
pub(super) enum AbstractionArg {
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
pub(super) fn abstraction_for(arg: &AbstractionArg) -> Result<(Box<dyn theta_preflop::mc::Buckets>, Option<Value>), String> {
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
        let config = theta_hrc::settings::abstraction_config(settings)?.ok_or("the file does not name its abstractions")?;
        let set = theta_preflop::abstraction::build(&config, Registry::global())?;
        return Ok((Box::new(set.clone()), Some(set)));
    }
    let set = whole_hand_abstraction_of(settings)?;
    Ok((set, None))
}

pub(super) fn whole_hand_abstraction_of(settings: &Value) -> Result<Box<dyn theta_preflop::mc::Buckets>, String> {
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
pub(super) enum CheckNodesArg {
    /// HRC's choice: `check_down`, or `fold_tree` in bounty games.
    #[default]
    Auto,
    Plain,
    CheckDown,
    FoldTree,
    Fold,
}

impl CheckNodesArg {
    pub(super) fn rules(self, bounty: bool) -> CheckRules {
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
    pub(super) stacks: Vec<f64>,
    pub(super) big_blind: f64,
    pub(super) small_blind: f64,
    #[serde(default)]
    pub(super) ante: f64,
    #[serde(default)]
    pub(super) ante_type: AnteKind,
    #[serde(default)]
    pub(super) straddle: StraddleKind,
    #[serde(default)]
    pub(super) skip_sb: bool,
    #[serde(default)]
    pub(super) moving_button: bool,
    #[serde(default)]
    pub(super) equity: EquityArgs,
    #[serde(default)]
    pub(super) engine: EngineArg,
    /// Default: 300 iterations enumerated, a million deals Monte Carlo.
    #[serde(default)]
    pub(super) iterations: Option<usize>,
    /// Monte Carlo: worker threads; 1 gives a repeatable run, 0 uses every core.
    #[serde(default)]
    pub(super) threads: usize,
    /// Monte Carlo: refuse a tree that needs more than this many MB (default: THETA_MEMORY_MB, else
    /// half the memory available).
    #[serde(default)]
    pub(super) memory_mb: Option<u64>,
    #[serde(default)]
    pub(super) sampling: SamplingArg,
    /// Monte Carlo: boards each showdown is valued over (`theta_preflop::mc::runouts`).
    #[serde(default)]
    pub(super) runouts: Option<u32>,
    /// Monte Carlo: start the generator from this exact state (needs threads = 1).
    #[serde(default)]
    pub(super) rng_state: Option<[u64; 4]>,
    #[serde(default)]
    pub(super) algorithm: AlgorithmArg,
    #[serde(default = "default_seed")]
    pub(super) seed: u64,
    #[serde(default)]
    pub(super) max_active: Option<usize>,
    #[serde(default)]
    pub(super) check_nodes: CheckNodesArg,
    /// Monte Carlo: write the solved hand to this `.hrcz` file.
    #[serde(default)]
    pub(super) save: Option<String>,
    #[serde(default)]
    pub(super) abstraction: AbstractionArg,
    /// Monte Carlo: solve from a later street on, with given ranges.
    #[serde(default)]
    pub(super) subtree: Option<SubtreeArgs>,
    #[serde(default)]
    pub(super) lock_reset: ResetArg,
    #[serde(default)]
    pub(super) tree: TreeArgs,
    #[serde(default)]
    pub(super) postflop: PostflopArgs,
    #[serde(default)]
    pub(super) locks: Vec<LockArgs>,
    /// Monte Carlo: nodes whose overall action frequencies are steered to targets.
    #[serde(default)]
    pub(super) frequency_locks: Vec<FrequencyLockArgs>,
    /// Player models on seats (`crate::models::preflop`): {seats, hero, trust}.
    #[serde(default)]
    pub(super) models: Option<Value>,
    /// Iterations to run before the locks are applied.
    #[serde(default)]
    pub(super) lock_after: usize,
    /// Include per-class strategies, end nodes and their equities.
    #[serde(default)]
    pub(super) full: bool,
    /// With `full`: record all strategies after each of the first N iterations.
    #[serde(default)]
    pub(super) trace: usize,
    /// More about every decision: `evs`, `reach`, `locks`.
    #[serde(default)]
    pub(super) detail: Vec<detail::DetailArg>,
    /// Show the results in one of HRC's display units.
    #[serde(default)]
    pub(super) display: Option<String>,
    /// Only these decisions of the tree in the result (`selection`).
    #[serde(default)]
    pub(super) nodes: Option<selection::NodesArg>,
    /// What is done to the hand after its first run.
    #[serde(default)]
    pub(super) steps: Vec<session::Step>,
    /// Enumerated engine: HRC's node plots, as data.
    #[serde(default)]
    pub(super) plots: Vec<plots::PlotArgs>,
    /// Export a decision's range as HRC's range view does.
    #[serde(default)]
    pub(super) export: Option<crate::library::ExportArgs>,
    /// Enumerated engine: HRC's Pio export of a node.
    #[serde(default)]
    pub(super) pio_export: Option<crate::tools::PioNashArgs>,
    /// Enumerated engine: HRC's "Export to JSON" of the solved hand.
    #[serde(default)]
    pub(super) json_export: Option<crate::archive::ExportOptions>,
    /// Monte Carlo: after the sampling, give a decision a new action with a tree below it.
    #[serde(default)]
    pub(super) add_branch: Option<branch::AddBranchArgs>,
    /// Monte Carlo: then sample below one decision only.
    #[serde(default)]
    pub(super) solve_branch: Option<branch::SolveBranchArgs>,
    /// Monte Carlo: stop sampling once HRC's convergence indicator is below this.
    #[serde(default)]
    pub(super) target_ci: Option<f64>,
    /// Monte Carlo: deals between two estimates of the indicator (0: every 15 seconds).
    #[serde(default)]
    pub(super) ci_interval: u64,
    /// Monte Carlo: also write a viewer save (`.hrcv`) to this file.
    #[serde(default)]
    pub(super) save_viewer: Option<String>,
    /// Monte Carlo: build nothing and return the size of the tree.
    #[serde(default)]
    pub(super) estimate_only: bool,
    /// With `estimate_only`: nodes after which the walk gives up; 0 for never.
    #[serde(default = "default_estimate_limit")]
    pub(super) estimate_limit: u64,
}

pub(super) fn default_estimate_limit() -> u64 {
    100_000_000
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum EngineArg {
    #[default]
    Enumerated,
    MonteCarlo,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum SamplingArg {
    Plain,
    Explore,
    #[default]
    Pruned,
}
pub(super) fn default_seed() -> u64 {
    1
}



#[derive(Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum TreeArgs {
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
pub(super) struct SeatSizesArg {
    pub(super) seat: usize,
    #[serde(default)]
    pub(super) open: Option<String>,
    #[serde(default)]
    pub(super) threebet: Option<String>,
    #[serde(default)]
    pub(super) fourbet: Option<String>,
}

pub(super) fn d_realize_flops() -> usize {
    8
}
pub(super) fn d_realize_rounds() -> usize {
    2
}
pub(super) fn d_realize_target() -> f64 {
    2.0
}
pub(super) fn d_realize_max_iterations() -> u32 {
    60
}
pub(super) fn d_realize_min_frequency() -> f64 {
    0.002
}
pub(super) fn d_realize_max_spots() -> usize {
    16
}
pub(super) fn d_realize_floor() -> f64 {
    0.002
}
pub(super) fn d_simple_sizes() -> Vec<Option<String>> {
    vec![Some("all-in".into()); 4]
}
pub(super) fn d_threshold() -> f64 {
    40.0
}
pub(super) fn d_spr() -> f64 {
    7.0
}
pub(super) fn d_simple_flats() -> Vec<u32> {
    vec![0; 5]
}
pub(super) fn d_general_flats() -> Vec<u32> {
    vec![0, 1, 1, 1, 0]
}
pub(super) fn d_true() -> bool {
    true
}
pub(super) fn d_sizes_open_others() -> Option<String> {
    Some("2.3bb + 1.0bb".into())
}
pub(super) fn d_sizes_open_bu() -> Option<String> {
    Some("2.3bb + 1.0bb".into())
}
pub(super) fn d_sizes_open_sb() -> Option<String> {
    Some("3.5bb + 1.0bb".into())
}
pub(super) fn d_sizes_open_bb() -> Option<String> {
    Some("3.5bb + 1.0bb".into())
}
pub(super) fn d_sizes_open_bb_vs_sb() -> Option<String> {
    Some("3.0bb".into())
}
pub(super) fn d_sizes_3bet_ip() -> Option<String> {
    Some("2.5x + 1.0x".into())
}
pub(super) fn d_sizes_3bet_oop() -> Option<String> {
    None
}
pub(super) fn d_sizes_3bet_bb_vs_sb() -> Option<String> {
    Some("2.5x".into())
}
pub(super) fn d_sizes_3bet_bb_vs_other() -> Option<String> {
    Some("3.3x + 1.0x".into())
}
pub(super) fn d_sizes_3bet_sb_vs_bb() -> Option<String> {
    Some("2.6x + 1.0x".into())
}
pub(super) fn d_sizes_3bet_sb_vs_other() -> Option<String> {
    Some("3.3x + 1.0x".into())
}
pub(super) fn d_sizes_4bet_ip() -> Option<String> {
    Some("90.0%, all-in".into())
}
pub(super) fn d_sizes_4bet_oop() -> Option<String> {
    Some("120.0%, all-in".into())
}
pub(super) fn d_sizes_5bet_ip() -> Option<String> {
    Some("90.0%, all-in".into())
}
pub(super) fn d_sizes_5bet_oop() -> Option<String> {
    Some("120.0%, all-in".into())
}

pub(super) fn optional(text: Option<String>) -> Result<Option<Sizings>, String> {
    text.map(|t| Sizings::parse(&t)).transpose()
}

/// A size HRC's script passes to `sizingsPreflop` as it is: null is kept and
/// fails the tree build if a decision needs it, as in HRC.
pub(super) fn required(text: Option<String>) -> Result<Sizings, String> {
    Ok(optional(text)?.unwrap_or_else(Sizings::null))
}

/// For a setting that may be left out but not be null: HRC's scripts index
/// into it (`POSTFLOP_GEO[idx]`) and throw on null.
pub(super) fn not_null<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// The error a tree build left behind: the script's (a script that failed
/// has built some other tree), or the native rules' (a null size setting
/// that a decision needed).
pub(super) fn rules_error(script: Option<&theta_script::ScriptRules>) -> Result<(), String> {
    script.map_or(Ok(()), |s| s.check())?;
    theta_preflop::tree::take_error().map_or(Ok(()), Err)
}

impl TreeArgs {
    /// Loads the script of a `"type": "script"` tree, with its settings appended as HRC does.
    pub(super) fn script_rules(&self) -> Result<Option<std::rc::Rc<theta_script::ScriptRules>>, String> {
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

    pub(super) fn into_rules(self) -> Result<TreeRules, String> {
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
pub(super) enum PostflopArgs {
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
pub(super) struct PostflopCommonArgs {
    #[serde(default, deserialize_with = "not_null")]
    pub(super) postflop_add_allin_spr: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "not_null")]
    pub(super) postflop_allow_donk: Option<[bool; 2]>,
    #[serde(default, deserialize_with = "not_null")]
    pub(super) postflop_allow_donk_prev_aggression: Option<[bool; 2]>,
    #[serde(default, deserialize_with = "not_null")]
    pub(super) postflop_force_checkdown_after: Option<Vec<u8>>,
    #[serde(default, deserialize_with = "not_null")]
    pub(super) postflop_max_bets_per_street: Option<[i32; 2]>,
    /// Bet caps after the flop (port only, not in HRC): see [`theta_preflop::tree::caps`].
    #[serde(default)]
    pub(super) postflop_max_bet: Option<f64>,
    #[serde(default)]
    pub(super) postflop_max_bet_total: Option<f64>,
    #[serde(default)]
    pub(super) postflop_max_raises_per_street: Option<u32>,
    #[serde(default)]
    pub(super) postflop_bet_increment: Option<f64>,
    #[serde(default)]
    pub(super) postflop_min_bet: Option<f64>,
}

impl PostflopCommonArgs {
    pub(super) fn into_common(self) -> PostflopCommon {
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

pub(super) fn sizing_pair(given: Option<[Option<String>; 2]>, default: [Option<PostflopSizings>; 2]) -> Result<[Option<PostflopSizings>; 2], String> {
    let Some([a, b]) = given else { return Ok(default) };
    let parse = |t: Option<String>| t.map(|t| PostflopSizings::parse(&t)).transpose();
    Ok([parse(a)?, parse(b)?])
}

impl PostflopArgs {
    /// The settings of `postflop: realization`.
    pub(super) fn realization(&self) -> Option<realize::RealizeOptions> {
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

    pub(super) fn into_rules(self) -> Result<PostflopRules, String> {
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
    pub(super) node: Selector,
    pub(super) action: Selector,
    /// How often each hand takes the action; `"current"` (Monte Carlo) as it is played now.
    #[serde(default)]
    pub(super) range: String,
    /// Monte Carlo, a decision after the flop (of a whole hand or of a postflop calculation): the
    /// board through which `range` (per combo or per hand class) is mapped onto the decision's
    /// buckets ([`mc_lock_frequencies`]).
    #[serde(default)]
    pub(super) board: Option<String>,
    /// Monte Carlo: the action's frequency per bucket, as the decision keeps it, instead of `range`.
    #[serde(default)]
    pub(super) buckets: Option<Vec<f64>>,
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
    pub(super) node: Selector,
    /// One number per action: the frequency wanted, or a negative number for no target.
    pub(super) targets: Vec<f64>,
    /// One number per action, used for those without a target: a fixed bonus for the action's value.
    #[serde(default)]
    pub(super) edge: Vec<f64>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub(crate) enum Selector {
    Index(usize),
    Label(String),
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum AnteKind {
    #[default]
    Regular,
    BbAnteFirst,
    BbBlindFirst,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum StraddleKind {
    #[default]
    Off,
    Single,
    Double,
    Button,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum AlgorithmArg {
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

pub(super) fn default_depth() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NextLevelArgs {
    pub(super) at_depth: usize,
    pub(super) big_blind: f64,
    pub(super) small_blind: f64,
    #[serde(default)]
    pub(super) ante: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MilestoneArgs {
    pub(super) target: f64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum BountyArgs {
    Knockout { amount: f64 },
    Progressive { bounties: Vec<f64>, #[serde(default = "default_factor")] factor: f64 },
}

pub(super) fn default_factor() -> f64 {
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
    pub(super) fraction: f64,
    pub(super) cap: f64,
    #[serde(default, rename = "type")]
    pub(super) kind: RakeKind,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum RakeKind {
    /// No rake unless there is a showdown.
    NoFlopNoDrop,
    /// Without a showdown, only re-raised pots are raked.
    GgNetwork,
    #[default]
    Full,
}
