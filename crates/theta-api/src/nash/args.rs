//! The `nash` operation's arguments: the request types, their defaults and their conversion
//! into the preflop engine's settings (tree rules, postflop rules, locks, equity model, rake).

use theta_runtime::error::Error;
use super::*;
use theta_runtime::choice::Choice;
use theta_study::spots::min_bet::MinBet;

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
/// `street`, from the `abstraction` argument. Left out,
/// they are the ones HRC's wizard preselects (`gK`).
pub(super) fn subtree_streets(arg: &AbstractionArg, street: usize) -> Result<Vec<StreetConfig>, String> {
    use SubtreeGroups::{Balanced, Ir, Off, Perfect, Relaxed, Strict};
    let groups = match (arg, street) {
        (AbstractionArg::Kinds(kinds), _) => *kinds,
        (AbstractionArg::Unset | AbstractionArg::Default, 1) => [Strict, Balanced, Ir],
        (AbstractionArg::Unset | AbstractionArg::Default, 2) => [Off, Strict, Balanced],
        (AbstractionArg::Unset | AbstractionArg::Default, _) => [Off, Off, Strict],
        (AbstractionArg::Classes | AbstractionArg::Sizes(_), _) => {
            return Err(format!("a postflop calculation takes its abstractions by kind: {}", SubtreeGroups::names().join(", ")));
        }
    };
    let mut streets = vec![StreetConfig { buckets: Some(169), id: None, effective: None }];
    for (at, kind) in (1..).zip(groups) {
        streets.push(match kind {
            _ if at < street => StreetConfig::off(),
            Off => StreetConfig::off(),
            Ir if at == 1 || street != 1 => {
                return Err("the ir abstraction is for the turn and river of a calculation that starts on the flop".into());
            }
            Ir => {
                let found = theta_preflop::abstraction::Registry::global().larger_than(at, 16000).map_err(|e| {
                    format!("{e}; without HRC's abstraction files use \"abstraction\": \"strict\", balanced or relaxed")
                })?;
                StreetConfig::new(IR_BUCKETS, &found.id)
            }
            Perfect | Strict | Balanced | Relaxed => StreetConfig::new(-1, kind.name()),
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
        let range = theta_preflop::range::parse_whole(&text)?;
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
/// does the forced call of a player who is all-in. The line was played: a raise only HRC's rule for short all-ins allows stands.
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
        // By character: a token may start with anything.
        let (kind, amount) = token.split_at(token.chars().next().map_or(0, char::len_utf8));
        pos = match kind.to_ascii_uppercase().as_str() {
            "F" => pos.fold(),
            "X" if pos.can_check() => pos.check(),
            "C" => pos.call(),
            "R" if pos.may_have_raised() => {
                let chips: f64 = amount.parse().ok().filter(|x: &f64| x.is_finite() && *x > 0.0).ok_or_else(|| format!("\"{token}\" needs the amount raised to"))?;
                pos.raise_as_given(setup.grain.units(chips))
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
            let cards = theta_preflop::cards::parse_board(runout).map_err(|_| format!("cannot read the runout \"{runout}\": one or two cards, like \"2c\" or \"2c 5d\""))?;
            for card in cards {
                let card = 1u64 << card;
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
#[serde(try_from = "TypedAbstraction")]
pub(super) enum AbstractionArg {
    /// HRC's choice: 1024 flop, 256 turn, 256 river buckets.
    Default,
    /// The hand class, whatever the board; needs no data files.
    Classes,
    /// HRC's precomputed abstraction with this many buckets, per street: flop, turn, river.
    Sizes([i32; 3]),
    /// A postflop calculation's, per street: flop, turn, river.
    Kinds([SubtreeGroups; 3]),
    #[default]
    Unset,
}

/// How the hands of a street share a strategy in a postflop calculation, by HRC's names.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum SubtreeGroups {
    Perfect,
    Strict,
    Balanced,
    Relaxed,
    /// HRC's largest precomputed groups.
    Ir,
    Off,
}

impl Choice for SubtreeGroups {
    const ALL: &'static [Self] = &[Self::Perfect, Self::Strict, Self::Balanced, Self::Relaxed, Self::Ir, Self::Off];

    fn name(self) -> &'static str {
        match self {
            Self::Perfect => "perfect",
            Self::Strict => "strict",
            Self::Balanced => "balanced",
            Self::Relaxed => "relaxed",
            Self::Ir => "ir",
            Self::Off => "off",
        }
    }

    fn unknown(word: &str) -> theta_runtime::error::Error {
        theta_runtime::err!("unknown abstraction \"{word}\": default, classes, a number of buckets, or with a subtree {}", Self::names().join(", "))
    }
}

/// `abstraction` as it is typed: a word, or the counts as text ("1024", "1024,256,256") or as numbers.
#[derive(Deserialize)]
#[serde(untagged)]
enum TypedAbstraction {
    Text(String),
    Size(i32),
    Sizes([i32; 3]),
}

impl TryFrom<TypedAbstraction> for AbstractionArg {
    type Error = theta_runtime::error::Error;

    fn try_from(typed: TypedAbstraction) -> Result<AbstractionArg, Self::Error> {
        let text = match typed {
            TypedAbstraction::Size(n) => return Ok(AbstractionArg::Sizes([n; 3])),
            TypedAbstraction::Sizes(sizes) => return Ok(AbstractionArg::Sizes(sizes)),
            TypedAbstraction::Text(text) => text,
        };
        match text.as_str() {
            "default" => return Ok(AbstractionArg::Default),
            "classes" => return Ok(AbstractionArg::Classes),
            _ => {}
        }
        let parts: Vec<String> = text.split(',').map(|p| p.trim().to_lowercase()).collect();
        let parts: [String; 3] = match &parts[..] {
            [all] => std::array::from_fn(|_| all.clone()),
            [_, _, _] => parts.try_into().expect("three"),
            _ => return Err("abstraction takes one for every street, or three for flop, turn and river".into()),
        };
        if let [Ok(flop), Ok(turn), Ok(river)] = parts.each_ref().map(|part| part.parse()) {
            return Ok(AbstractionArg::Sizes([flop, turn, river]));
        }
        let [flop, turn, river] = parts.each_ref().map(|part| SubtreeGroups::read(part));
        match (flop, turn, river) {
            (Ok(flop), Ok(turn), Ok(river)) => Ok(AbstractionArg::Kinds([flop, turn, river])),
            _ => Err(SubtreeGroups::unknown(&text)),
        }
    }
}

/// The card groups to solve a whole hand with (None: the 169 hands) and, for HRC's own, the
/// `engine.configuration` that names them in HRC's words.
pub(super) fn abstraction_for(arg: &AbstractionArg) -> Result<Option<(AbstractionSet, Groups)>, String> {
    use theta_preflop::abstraction::Registry;
    let registry = Registry::global();
    let sizes = match arg {
        AbstractionArg::Classes => return Ok(None),
        AbstractionArg::Kinds(kinds) => return Err(format!("abstraction: {} is for a postflop calculation (subtree)", kinds[0].name())),
        AbstractionArg::Default | AbstractionArg::Unset => None,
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
    Ok(Some((set, Groups([0, 1, 2].map(|s| (chosen[s].buckets, chosen[s].id.clone()))))))
}

/// The hand groups of the flop, the turn and the river: how many, and the table's id.
pub(super) struct Groups(pub [(i32, String); 3]);

impl Groups {
    /// HRC's words of them (`engine.configuration`).
    pub fn configuration(&self) -> Value {
        let mut list = vec![json!({"street": 0, "buckets": NUM_CLASSES})];
        list.extend((1..).zip(&self.0).map(|(street, (buckets, id))| json!({"street": street, "buckets": buckets, "id": id})));
        json!({"abstractions": list})
    }
}

/// The abstraction a saved hand was solved with. For a postflop calculation
/// it is rebuilt from the board and ranges in the settings, and returned a
/// second time for showing the hands behind the buckets.
pub(crate) fn abstraction_of(settings: &Value) -> Result<(Box<dyn theta_preflop::mc::Buckets>, Option<AbstractionSet>), String> {
    let set = theta_hrc::settings::card_groups(settings)?;
    let subtree = theta_hrc::settings::starts_later(settings)?;
    Ok((theta_save::setup::buckets(set.as_ref()), set.filter(|_| subtree)))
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
    /// To be given, and with an ante above 0 who posts it ([`amounts::grain`] refuses the call otherwise).
    #[serde(default)]
    pub(super) ante: Option<f64>,
    #[serde(default)]
    pub(super) ante_type: Option<AnteKind>,
    /// How finely the hand is counted, where the call says it.
    #[serde(default, deserialize_with = "theta_study::equity::parts_given")]
    pub(super) parts_of_a_chip: Option<theta_preflop::grain::Grain>,
    #[serde(default)]
    pub(super) straddle: StraddleKind,
    /// Splash pot in chips: dead money nobody pays, in the main pot from the start.
    #[serde(default)]
    pub(super) splash: f64,
    #[serde(default)]
    pub(super) skip_sb: bool,
    #[serde(default)]
    pub(super) moving_button: bool,
    #[serde(default, deserialize_with = "theta_runtime::objects::one")]
    pub(super) equity: EquityArgs,
    #[serde(default)]
    pub(super) engine: EngineArg,
    /// Default: 300 iterations enumerated; Monte Carlo deals until the hand has settled.
    #[serde(default)]
    pub(super) iterations: Option<usize>,
    /// Monte Carlo: worker threads; 1 gives a repeatable run, 0 uses every core.
    #[serde(default)]
    pub(super) threads: usize,
    /// Monte Carlo: refuse a tree that needs more than this many MB (default: THETA_MEMORY_MB, else
    /// the memory available).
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
    /// Enumerated engine: where the three-way updates run (auto, cpu, gpu, gpu_only; else THETA_DEVICE, else auto):
    /// class `preflop.nash`, theta-preflop `nash_gpu`. Monte Carlo engine: where the deals run, class `preflop.mc`,
    /// `mc_gpu`.
    #[serde(default)]
    pub(super) device: Option<theta_runtime::device::Wanted>,
    #[serde(default)]
    pub(super) max_active: Option<usize>,
    /// Enumerated engine: the bunching effect (the folded players' hands leave the deck); default
    /// `folded` (`theta_preflop::bunching`).
    #[serde(default)]
    pub(super) bunching: Option<BunchingArg>,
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
    #[serde(default, deserialize_with = "theta_runtime::objects::one")]
    pub(super) tree: TreeArgs,
    #[serde(default, deserialize_with = "theta_runtime::objects::one")]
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
    #[serde(default, deserialize_with = "theta_runtime::objects::list")]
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
    /// Monte Carlo: then deals aimed at rare spots.
    #[serde(default)]
    pub(super) rare_spots: Option<rarespots::RareSpotsArg>,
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

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub(super) enum BunchingArg {
    None,
    Folded,
}

impl BunchingArg {
    pub(super) fn engine(self) -> theta_preflop::bunching::Bunching {
        match self {
            BunchingArg::None => theta_preflop::bunching::Bunching::None,
            BunchingArg::Folded => theta_preflop::bunching::Bunching::Folded,
        }
    }
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum EngineArg {
    #[default]
    Enumerated,
    MonteCarlo,
}

#[derive(Deserialize, Default, Clone, Copy, Debug)]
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
        #[serde(default, deserialize_with = "theta_runtime::objects::list")]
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
pub(super) fn d_nodelocks_in_rounds() -> bool {
    realize::NODELOCKS_IN_ROUNDS_DEFAULT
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

pub(super) fn optional(text: Option<String>) -> Result<Option<Sizings>, Error> {
    text.map(|t| Sizings::parse(&t)).transpose()
}

/// A size HRC's script passes to `sizingsPreflop` as it is: null is kept and
/// fails the tree build if a decision needs it, as in HRC.
pub(super) fn required(text: Option<String>) -> Result<Sizings, Error> {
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
pub(super) fn rules_error(script: Option<&theta_script::ScriptRules>) -> Result<(), Error> {
    script.map_or(Ok(()), |s| s.check())?;
    theta_preflop::tree::take_error().map_or(Ok(()), Err)
}

impl TreeArgs {
    /// The size texts of the tree's own rules.
    pub(super) fn size_texts(&self) -> Vec<&str> {
        match self {
            TreeArgs::PushFold | TreeArgs::Script { .. } => Vec::new(),
            TreeArgs::Simple { preflop_sizes, .. } => preflop_sizes.iter().flatten().map(String::as_str).collect(),
            TreeArgs::General {
                sizes_open_others, sizes_open_bu, sizes_open_sb, sizes_open_bb, sizes_open_bb_vs_sb, sizes_3bet_ip, sizes_3bet_oop,
                sizes_3bet_bb_vs_sb, sizes_3bet_bb_vs_other, sizes_3bet_sb_vs_bb, sizes_3bet_sb_vs_other, sizes_4bet_ip, sizes_4bet_oop,
                sizes_5bet_ip, sizes_5bet_oop, seat_sizes, ..
            } => [
                sizes_open_others, sizes_open_bu, sizes_open_sb, sizes_open_bb, sizes_open_bb_vs_sb, sizes_3bet_ip, sizes_3bet_oop,
                sizes_3bet_bb_vs_sb, sizes_3bet_bb_vs_other, sizes_3bet_sb_vs_bb, sizes_3bet_sb_vs_other, sizes_4bet_ip, sizes_4bet_oop,
                sizes_5bet_ip, sizes_5bet_oop,
            ]
            .into_iter()
            .chain(seat_sizes.iter().flat_map(|s| [&s.open, &s.threebet, &s.fourbet]))
            .flatten()
            .map(String::as_str)
            .collect(),
        }
    }

    /// The texts among a script's settings, which may be sizes ("2.125bb"); sizes in the script's own text are not read.
    pub(super) fn script_texts(&self) -> Vec<&str> {
        fn texts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
            match v {
                Value::String(s) if s.contains("bb") => out.push(s),
                Value::Array(list) => list.iter().for_each(|v| texts(v, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        if let TreeArgs::Script { settings, .. } = self {
            settings.values().for_each(|v| texts(v, &mut out));
        }
        out
    }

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

/// Betting after the flop (Monte Carlo engine). Pairs are `[2-way, multiway]`.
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
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        bets: Option<theta_preflop::realize::Bets>,
        #[serde(default, deserialize_with = "theta_runtime::objects::one")]
        caps: FlopCaps,
        #[serde(default = "d_realize_target")]
        target_pct: f64,
        #[serde(default)]
        accuracy_of: theta_runtime::gains::Rule,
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
        /// Under a tournament model: pay the flop solves' terminals the model's value of the
        /// stacks after the hand (theta-preflop `realize::end_curve`) instead of chips.
        #[serde(default)]
        tournament: bool,
        /// Value the three-way ends with the three-player leaf net (theta-preflop `realize::leafnet3`).
        #[serde(default)]
        three_way: bool,
        /// The preflop nodelocks in force in the rounds that compute the flop values (off: the rounds play
        /// the game without them; the nodelocks go on for the final sampling only).
        #[serde(default = "d_nodelocks_in_rounds")]
        nodelocks_in_rounds: bool,
    },
    /// As `Realization`, with the 2-way flops valued by the learned flop values
    /// (theta-preflop `realize::leafnet`) instead of solves: instant; every 2-way end is valued.
    Leafnet {
        #[serde(default = "d_realize_rounds")]
        rounds: usize,
        #[serde(default)]
        round_iterations: Option<u64>,
        #[serde(default)]
        cache_dir: Option<String>,
        #[serde(default)]
        average: bool,
        /// The net for payouts (theta-preflop `realize::leafnet::shipped_tour`) or, false, the chip net; left out: the one the equity model
        /// calls for (`leafnet::for_payouts`, which settles it).
        #[serde(default, deserialize_with = "not_null")]
        icm: Option<bool>,
        /// Value the three-way ends with the three-player leaf net (theta-preflop `realize::leafnet3`).
        #[serde(default)]
        three_way: bool,
        /// The preflop nodelocks in force in the rounds that compute the flop values (off: the rounds play
        /// the game without them; the nodelocks go on for the final sampling only).
        #[serde(default = "d_nodelocks_in_rounds")]
        nodelocks_in_rounds: bool,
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

/// The caps of the flop solves of `Realization`: of a spot's (`theta_study::spots::CapsArgs`), the smallest bet.
#[derive(Deserialize, Default, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct FlopCaps {
    #[serde(default, deserialize_with = "not_null")]
    pub(super) min_bet: Option<MinBet>,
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
    /// The size texts of the rules after the flop.
    pub(super) fn size_texts(&self) -> Vec<&str> {
        let PostflopArgs::General {
            postflop_flop_bet, postflop_flop_raise, postflop_flop_donk, postflop_turn_bet, postflop_turn_raise, postflop_turn_donk,
            postflop_river_bet, postflop_river_raise, postflop_river_donk, postflop_low_spr_bet, postflop_low_spr_raise, ..
        } = self
        else {
            return Vec::new();
        };
        [
            postflop_flop_bet, postflop_flop_raise, postflop_flop_donk, postflop_turn_bet, postflop_turn_raise, postflop_turn_donk,
            postflop_river_bet, postflop_river_raise, postflop_river_donk, postflop_low_spr_bet, postflop_low_spr_raise,
        ]
        .into_iter()
        .flatten()
        .flatten()
        .flatten()
        .map(String::as_str)
        .collect()
    }

    /// The settings of `postflop: realization`.
    /// `caps.min_bet` of the flop solves, as given.
    pub(super) fn flop_min_bet(&self) -> Option<MinBet> {
        match self {
            PostflopArgs::Realization { caps, .. } => caps.min_bet,
            _ => None,
        }
    }

    /// (The smallest bet and the leaf net go by the hand: `called`.)
    pub(super) fn realization(&self) -> Option<realize::RealizeOptions> {
        match self {
            PostflopArgs::Realization {
                flops,
                rounds,
                bets,
                caps: _,
                target_pct,
                accuracy_of,
                max_iterations,
                min_frequency,
                floor,
                damping,
                max_spots,
                round_iterations,
                cache_dir,
                smooth,
                average,
                tournament,
                three_way,
                nodelocks_in_rounds,
            } => {
                Some(realize::RealizeOptions {
                    settings: theta_preflop::realize::Settings {
                        flops: *flops,
                        bets: bets.clone().unwrap_or_default(),
                        min_bet: None,
                        target_pct: *target_pct,
                        accuracy_of: *accuracy_of,
                        max_iterations: *max_iterations,
                        min_frequency: *min_frequency,
                        floor: *floor,
                        damping: *damping,
                        max_spots: *max_spots,
                        smooth: *smooth,
                        average: *average,
                        leafnet: false,
                        leafnet_icm: false,
                        tournament: *tournament,
                        leafnet3: *three_way,
                    },
                    rounds: *rounds,
                    round_iterations: *round_iterations,
                    cache_dir: cache_dir.clone(),
                    nodelocks_in_rounds: *nodelocks_in_rounds,
                })
            }
            PostflopArgs::Leafnet { rounds, round_iterations, cache_dir, average, icm, three_way, nodelocks_in_rounds } => Some(realize::RealizeOptions {
                settings: theta_preflop::realize::Settings { leafnet: true, leafnet_icm: *icm == Some(true), average: *average, leafnet3: *three_way, ..Default::default() },
                rounds: *rounds,
                round_iterations: *round_iterations,
                cache_dir: cache_dir.clone(),
                nodelocks_in_rounds: *nodelocks_in_rounds,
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

impl FrequencyLockArgs {
    /// Per action the share wanted; None: no target.
    pub(super) fn wanted(&self) -> Vec<Option<f64>> {
        self.targets.iter().map(|&target| (target >= 0.0 || target.is_nan()).then_some(target)).collect()
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub(crate) enum Selector {
    Index(usize),
    Label(String),
}

impl Selector {
    /// A selector given as text: a number is the position among the decisions, anything else a path; the first decision if empty.
    pub(crate) fn typed(text: &str) -> Selector {
        match text.trim() {
            "" => Selector::Index(0),
            text => text.parse().map_or_else(|_| Selector::Label(text.to_string()), Selector::Index),
        }
    }
}

pub(super) use theta_study::equity::AnteKind;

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

// The `equity` argument (refactor phase 6: theta-study's, shared with the postflop sessions).
pub use theta_study::equity::EquityArgs;
