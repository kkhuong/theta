//! A Play vs theta session: settings, the hands played and the hand in progress, theta's
//! decisions (blueprint preflop, re-solving after the flop) and the review records.
//!
//! Everything needed to continue is in the session (a JSON blob); the solves themselves are
//! kept in a small in-memory cache and rebuilt from their recipe (ranges at the street start,
//! the extra sizes, the locks and the iteration count) on a miss, so a server can be
//! stateless across requests.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use theta_runtime::quality::{GainOf, Known, Limit, Measured, NotGood, Problem, Quality};
use crate::exact::{self, ExactGame};
use crate::flop::{FlopGame, FLOP_DISCOUNT};
use crate::preflop::{self, Blueprint};
use crate::rules::{NotAllowed, other, AnteType, Kind, Move, Structure, Table};
use crate::solve;
use crate::tree::{self, Menu, Step};
use serde::{Deserialize, Serialize};
use theta_runtime::gains::{Reached, Rule, Target};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use theta_postflop::cards::{all_combos, card_str, combo_index, Card};
use theta_postflop::settle::{Settle, SettleConfig};
use theta_runtime::registry::{Limits, Registry};

pub const HUMAN: usize = 0;
pub const THETA: usize = 1;
/// Chips per big blind at the table.
/// 200: an online ante of 0.125bb is a whole 25 chips, and a 200bb stack (40,000) stays in theta-postflop's 16-bit path tokens.
pub const BB: i64 = 200;
/// The human's range keeps every combo at least this share of its largest weight, so any hand
/// the human holds has a value in the solves (theta does not see the human's cards).
pub const HUMAN_FLOOR: f32 = 1e-3;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Effective stack in big blinds (10 to 200).
    #[serde(default = "d_stack")]
    pub stack_bb: f64,
    /// Ante preset: "none" (blinds only), "online" (0.125bb from each player), "live" (a 1bb
    /// big-blind ante, posted after the blind) or "custom" (ante_bb, ante_type, ante_mode).
    /// Presets take their ante from the stack.
    #[serde(default = "d_ante")]
    pub ante: String,
    /// Custom ante in big blinds per poster (0: none).
    #[serde(default)]
    pub ante_bb: f64,
    #[serde(default)]
    pub ante_type: AnteType,
    /// "from_stack" (the ante comes out of the stack) or "on_top" (added to the stack).
    #[serde(default = "d_ante_mode")]
    pub ante_mode: String,
    /// Target thinking time per decision in ms (default 10000: theta tanks up to 10 s; at most 10000).
    #[serde(default = "d_time")]
    pub time_ms: u64,
    /// Fixed solver iterations per postflop solve instead of a time budget: reproducible play.
    #[serde(default)]
    pub iterations: Option<u32>,
    /// Who has the button in hand 1: "human" (default) or "theta".
    #[serde(default = "d_first")]
    pub first_button: String,
    /// Deal each deck twice with the seats' cards swapped (duplicate; lowers variance).
    #[serde(default)]
    pub duplicate: bool,
    /// How theta answers a bet or raise size its current solve does not have, on the flop and
    /// the river: "resolve" (default: safe re-solving with the resolve gadget, rooted after the
    /// human's action), "refined" (the same with the refinement), or "unsafe" (re-solve the
    /// street with the size added). The turn always re-solves the street (unsafe).
    #[serde(default = "d_resolve")]
    pub resolve: String,
    /// Tournament mode (a heads-up freezeout with rising blinds): `tournament.rs`.
    #[serde(default)]
    pub tournament: Option<crate::tournament::Tournament>,
    /// By which rule every solve of the session stops, the blueprint's too. A session kept from before the setting names none and goes
    /// on by the rule it was played with; a new one names it ([`crate::play_new`]).
    #[serde(default = "d_before")]
    pub accuracy_of: Rule,
}

fn yes() -> bool {
    true
}

fn d_stack() -> f64 {
    100.0
}
fn d_ante() -> String {
    "none".into()
}
fn d_ante_mode() -> String {
    "from_stack".into()
}
fn d_time() -> u64 {
    10_000
}
fn d_resolve() -> String {
    "resolve".into()
}
fn d_before() -> Rule {
    Rule::BEFORE
}
fn d_first() -> String {
    "human".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings { accuracy_of: Rule::default(), ..serde_json::from_value(serde_json::json!({})).unwrap() }
    }
}

impl Settings {
    pub fn check(&self) -> Result<(), Error> {
        if !(10.0..=200.0).contains(&self.stack_bb) {
            return Err("stack_bb must be 10 to 200".into());
        }
        if !(0.0..=1.0).contains(&self.ante_bb) {
            return Err("ante_bb must be 0 to 1".into());
        }
        if !matches!(self.ante.as_str(), "none" | "online" | "live" | "custom") {
            return Err("ante is none, online, live or custom".into());
        }
        if self.ante == "custom" && self.ante_bb > 0.0 && self.ante_type == AnteType::None {
            return Err("ante_bb without ante_type: say who posts it: regular (both), bb or bb_ante_first (the big blind, after or before the blind)".into());
        }
        if !matches!(self.ante_mode.as_str(), "from_stack" | "on_top") {
            return Err("ante_mode is from_stack or on_top".into());
        }
        if !matches!(self.resolve.as_str(), "resolve" | "refined" | "unsafe") {
            return Err("resolve is resolve, refined or unsafe".into());
        }
        if !matches!(self.first_button.as_str(), "human" | "theta") {
            return Err("first_button is human or theta".into());
        }
        if self.time_ms > 10_000 {
            return Err("time_ms is at most 10000".into());
        }
        Ok(())
    }

    /// The ante actually played: (chips per poster, who posts, on top of the stack).
    pub fn ante_rule(&self) -> (i64, AnteType, bool) {
        match self.ante.as_str() {
            "online" => (BB / 8, AnteType::Regular, false),
            "live" => (BB, AnteType::Bb, false),
            "custom" => {
                let a = (self.ante_bb * BB as f64).round() as i64;
                (
                    a,
                    if a == 0 {
                        AnteType::None
                    } else {
                        self.ante_type
                    },
                    self.ante_mode == "on_top",
                )
            }
            _ => (0, AnteType::None, false),
        }
    }

    /// The ante setting in words, for the table, the review and the hand log.
    pub fn ante_text(&self) -> String {
        let (a, t, top) = self.ante_rule();
        let x = a as f64 / BB as f64;
        let bb = format!(
            "{}bb",
            format!("{x:.3}")
                .trim_end_matches('0')
                .trim_end_matches('.')
        );
        let from = if top {
            "on top of the stack"
        } else {
            "from the stack"
        };
        match t {
            AnteType::None => "no ante (blinds 0.5/1bb)".into(),
            AnteType::Regular => format!(
                "{} ante: {bb} from each player, {from}",
                if self.ante == "online" {
                    "online"
                } else {
                    "custom"
                }
            ),
            AnteType::Bb => format!(
                "{} ante: {bb} big-blind ante (posted after the blind), {from}",
                if self.ante == "live" {
                    "live"
                } else {
                    "custom"
                }
            ),
            AnteType::BbAnteFirst => {
                format!("custom ante: {bb} big-blind ante (posted before the blind), {from}")
            }
        }
    }

    pub fn structure(&self) -> Structure {
        let (ante, ante_type, on_top) = self.ante_rule();
        let mut stack = (self.stack_bb * BB as f64).round() as i64;
        if on_top && ante_type != AnteType::None {
            stack += ante;
        }
        Structure {
            stack,
            small_blind: BB / 2,
            big_blind: BB,
            ante,
            ante_type,
        }
    }
}

/// A solve of the current street: its recipe.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolveRec {
    pub street: usize,
    /// Moves added on the line (`(line before it, move)`).
    pub extras: Vec<(Vec<Step>, Move)>,
    /// theta's earlier decisions on the street: (line before it, solve it used).
    pub locks: Vec<(Vec<Step>, usize)>,
    pub iterations: u32,
    pub coarse: bool,
    /// The mean of the two players' gains, whichever rule stopped the solve.
    pub exploitability_pct: f64,
    /// The larger of the two (`theta_runtime::gains::Reached`).
    #[serde(default)]
    pub largest_gain_pct: Option<f64>,
    pub ms: u64,
    /// A safe re-solve rooted after the human's off-tree action instead of a street re-solve.
    #[serde(default)]
    pub gadget: Option<GadgetRec>,
    /// The settled-root check (theta_postflop::settle) when the solve stopped: whether the first decisions had
    /// settled, and how much they still moved over the window (percentage points). None: a session from before it
    /// (taken as settled).
    #[serde(default)]
    pub settled: Option<bool>,
    #[serde(default)]
    pub movement_pp: Option<f64>,
}

/// The recipe of a safe re-solve: the solve it protects the human's values of, the line before
/// the human's action and the action.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GadgetRec {
    pub from: usize,
    pub line: Vec<Step>,
    pub mv: Move,
    pub refined: bool,
}

/// A node of a solve as the review reads it.
struct NodeReview {
    moves: Vec<Move>,
    freqs: Vec<f64>,
    evs: Vec<f64>,
    grid: Vec<ClassCell>,
    source: String,
    /// The table at the solve's root (its EVs are relative to it).
    frame: Table,
}

/// The refinement's tremble: every human hand enters the re-solved subgame at least this often.
pub const REFINE_TREMBLE: f32 = 0.01;

/// One of theta's decisions.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BotMove {
    pub street: usize,
    pub line: Vec<Step>,
    pub solve: Option<usize>,
    pub actions: Vec<String>,
    /// theta's strategy for its hand.
    pub strategy: Vec<f32>,
    pub chosen: String,
    /// Preflop: the blueprint's action it played (an index into the node's moves), for [`preflop::map_line`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<usize>,
    pub ms: u64,
}

/// One action of a human decision under review.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionEv {
    pub action: String,
    /// theta's frequency for the human's combo.
    pub frequency: f64,
    /// EV in big blinds, from theta's solve at the node (relative to the solve's start).
    pub ev_bb: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClassCell {
    pub class: String,
    /// The human's reach for the class there: the mean over its combos, 0 to 1 (the
    /// postflop ranges are scaled to their largest weight).
    pub weight: f64,
    /// theta's strategy for the class (reach-weighted over its combos), one per action.
    pub strategy: Vec<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decision {
    pub hand: u64,
    pub street: usize,
    pub line: String,
    pub pot_bb: f64,
    pub to_call_bb: f64,
    /// The human's chips in on this street before the decision, in big blinds.
    #[serde(default)]
    pub street_bet_bb: f64,
    pub combo: String,
    pub class: String,
    pub actions: Vec<ActionEv>,
    pub chosen: usize,
    pub chosen_label: String,
    /// The table moves of `actions` (theta's sizes as the table takes them).
    pub moves: Vec<Move>,
    /// The human's size was mapped to the nearest blueprint size (preflop).
    pub mapped: bool,
    pub best: usize,
    pub ev_loss_bb: f64,
    pub counted_loss_bb: f64,
    pub verdict: String,
    /// The solve the review reads had settled (theta_postflop::settle). false: shown as "unsettled", not graded
    /// (no EV loss counted).
    #[serde(default = "yes")]
    pub settled: bool,
    /// How much the solve's first decisions still moved over the settled-root check's window (percentage points).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movement_pp: Option<f64>,
    /// How good the solve is, the gaps in big blinds.
    pub quality: Quality,
    /// The loss is smaller than what the solve can tell apart.
    pub too_close: bool,
    /// "blueprint", "flop (depth-limited)", "turn (exact)", "river (exact)".
    pub source: String,
    /// theta's strategy by hand class at the node, for the range grid.
    pub grid: Vec<ClassCell>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hand {
    pub number: u64,
    pub table: Table,
    /// Ranges (1326, quantized) at the start of each postflop street: [street - 1][seat].
    pub ranges: Vec<[Vec<f32>; 2]>,
    /// The table at the start of the current street.
    pub street_root: Option<Table>,
    pub solves: Vec<SolveRec>,
    pub bot: Vec<BotMove>,
    pub human: Vec<Decision>,
    pub finished: bool,
    pub result: Option<HandResult>,
    /// Every postflop solve of the hand: (street, ms, iterations, exploitability % of the pot), and the time of each request
    /// (deal or move) until it was the human's turn again: (street at the start, ms).
    #[serde(default)]
    pub solve_ms: Vec<(usize, u64, u32, f64)>,
    #[serde(default)]
    pub wait_ms: Vec<(usize, u64)>,
    /// Tournament: the level (0-based) and the effective stack in big blinds at the start.
    #[serde(default)]
    pub level: usize,
    #[serde(default)]
    pub eff_bb: f64,
}

impl Hand {
    /// The blueprint action of each of theta's preflop moves, in order.
    pub fn blueprint_moves(&self) -> Vec<Option<usize>> {
        self.bot
            .iter()
            .filter(|b| b.street == 0)
            .map(|b| b.blueprint)
            .collect()
    }

    /// The big blind the hand was played at, in chips: amounts in big blinds times this are the hand's chips.
    pub fn big_blind(&self) -> i64 {
        self.table.structure.big_blind
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandResult {
    pub net_bb: f64,
    /// Net with all-in luck removed: at an all-in with cards to come, the human's equity of
    /// the pot instead of the cards that came.
    pub allin_ev_bb: f64,
    pub allin_equity: Option<f64>,
    pub showdown: bool,
    pub history: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub version: u32,
    pub settings: Settings,
    pub seed: u64,
    pub created: u64,
    /// Finished hands, compact: result, decisions and history (the table is dropped).
    pub hands: Vec<Hand>,
    pub current: Option<Hand>,
    pub ended: bool,
    /// Tournament mode: the match's structure, stacks, level and clock.
    #[serde(default)]
    pub tournament: Option<crate::tournament::MatchState>,
    /// A clock for tests (ms since the epoch); the system clock when None.
    #[serde(skip)]
    pub clock: Option<u64>,
}

// ---------------------------------------------------------------- random numbers

/// SplitMix64: the session's random numbers (deals and theta's choices), from the seed.
pub fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A uniform number in [0, 1) for (seed, stream, index).
pub fn uniform(seed: u64, stream: u64, index: u64) -> f64 {
    (mix(mix(seed ^ stream.wrapping_mul(0xA24B_AED4_963E_E407)) ^ index) >> 11) as f64
        / (1u64 << 53) as f64
}

/// The deck of hand `number`: hole cards of seat 0, of seat 1, then the board.
pub fn deal(seed: u64, number: u64, duplicate: bool) -> ([[Card; 2]; 2], [Card; 5]) {
    let deck_no = if duplicate {
        number.div_ceil(2)
    } else {
        number
    };
    let mut deck: Vec<Card> = (0..52).collect();
    for i in (1..52).rev() {
        let j = (uniform(seed, 1, deck_no * 64 + i as u64) * (i + 1) as f64) as usize;
        deck.swap(i, j);
    }
    let mut hole = [[deck[0], deck[1]], [deck[2], deck[3]]];
    if duplicate && number.is_multiple_of(2) {
        hole.swap(0, 1);
    }
    (hole, [deck[4], deck[5], deck[6], deck[7], deck[8]])
}

// ---------------------------------------------------------------- ranges

/// Quantize a range to 16 bits of its maximum (what the session stores, and what solves use).
pub fn quantize(r: &[f32]) -> Vec<f32> {
    let max = r.iter().cloned().fold(0.0f32, f32::max);
    if max <= 0.0 {
        return r.to_vec();
    }
    r.iter()
        .map(|&x| (x / max * 65535.0).round() / 65535.0)
        .collect()
}

fn block(r: &mut [f32], cards: &[Card]) {
    let m = theta_postflop::cards::mask_of(cards);
    for (i, (a, b)) in all_combos().into_iter().enumerate() {
        if m & (1u64 << a | 1u64 << b) != 0 {
            r[i] = 0.0;
        }
    }
}

fn floor(r: &mut [f32], board: &[Card]) {
    let max = r.iter().cloned().fold(0.0f32, f32::max).max(1e-9);
    let m = theta_postflop::cards::mask_of(board);
    for (i, (a, b)) in all_combos().into_iter().enumerate() {
        if m & (1u64 << a | 1u64 << b) == 0 {
            r[i] = r[i].max(max * HUMAN_FLOOR);
        }
    }
}

pub fn combo_of(c: [Card; 2]) -> usize {
    combo_index(c[0], c[1])
}

pub fn combo_name(c: [Card; 2]) -> String {
    let (a, b) = if c[0] > c[1] {
        (c[0], c[1])
    } else {
        (c[1], c[0])
    };
    format!("{}{}", card_str(a), card_str(b))
}

pub fn class_name(c: [Card; 2]) -> String {
    theta_preflop::hands::class_name(theta_preflop::hands::class_of_cards(c[0], c[1]))
}

// ---------------------------------------------------------------- labels

pub fn label(t: &Table, m: Move) -> String {
    let big = t.structure.big_blind as f64;
    let bb = |x: i64| fmt_bb(x as f64 / big);
    match m {
        Move::Fold => "Fold".into(),
        Move::Check => "Check".into(),
        Move::Call => format!("Call {}", bb(t.legal().and_then(|l| l.call).unwrap_or(0))),
        Move::RaiseTo(to) => {
            let l = t.legal();
            let allin = l.and_then(|l| l.raise).is_some_and(|(_, hi)| hi == to);
            let word = if t.street > 0 && t.max_bet() == 0 {
                "Bet"
            } else {
                "Raise to"
            };
            if allin {
                format!("All-in {}", bb(to))
            } else {
                format!("{word} {}", bb(to))
            }
        }
    }
}

pub fn fmt_bb(x: f64) -> String {
    format!("{}bb", theta_runtime::amount::big_blinds_text(x))
}

fn line_text(t: &Table) -> String {
    let big = t.structure.big_blind as f64;
    let names = ["You", "theta"];
    let streets = ["", "Flop", "Turn", "River"];
    let mut parts = vec![];
    let mut street = 0;
    for a in &t.log {
        if matches!(a.kind, Kind::Ante | Kind::SmallBlind | Kind::BigBlind) {
            continue;
        }
        if a.street != street {
            street = a.street;
            parts.push(format!("| {}", streets[street]));
        }
        // "You call", "theta calls"
        let [fold, check, call, bet, raise] = if a.seat == 0 {
            ["fold", "check", "call", "bet", "raise to"]
        } else {
            ["folds", "checks", "calls", "bets", "raises to"]
        };
        let what = match a.kind {
            Kind::Fold => fold.to_string(),
            Kind::Check => check.to_string(),
            Kind::Call => format!("{call} {}", fmt_bb(a.amount as f64 / big)),
            Kind::Bet => format!("{bet} {}", fmt_bb(a.to as f64 / big)),
            _ => format!("{raise} {}", fmt_bb(a.to as f64 / big)),
        };
        parts.push(format!("{} {}", names[a.seat], what));
    }
    if parts.is_empty() {
        "start".into()
    } else {
        parts.join(", ").replace(", |", " |")
    }
}

// ---------------------------------------------------------------- solves in memory

// Few values live at once, each owning a tree far larger than the enum; a box would change the public type.
#[allow(clippy::large_enum_variant)]
pub enum Solved {
    Flop(FlopGame),
    Exact(ExactGame),
}

type SolveKey = (String, u64, usize, usize);

/// Solves kept in memory (all sessions): a turn tree is about 30-200 MB.
pub const SOLVE_CACHE: usize = 6;

type Solves = Registry<SolveKey, Arc<Solved>>;

/// The resource manager's registry `play.solves`: the last [`SOLVE_CACHE`] solves stored (a lookup does
/// not refresh one: the oldest stored goes first).
fn solves() -> &'static Solves {
    static SOLVES: OnceLock<&'static Solves> = OnceLock::new();
    SOLVES.get_or_init(|| {
        Registry::new(
            "play.solves",
            Limits {
                max_entries: SOLVE_CACHE,
                ..Default::default()
            },
        )
        .global()
    })
}

fn cached(key: &SolveKey) -> Option<Arc<Solved>> {
    solves().peek(key)
}

fn remember(key: SolveKey, s: Arc<Solved>) {
    solves().remove(&key);
    solves().insert(key, s, 0);
}

/// Drop a session's solves (play_end).
pub fn forget(id: &str) {
    solves().retain(|k, _| k.0 != id);
}

// ---------------------------------------------------------------- the session

const FLOP_MENU_BETS: [f64; 2] = [0.33, 0.75];
const FLOP_MENU_RAISES: [f64; 1] = [0.6];
/// Target of postflop solves, % of the pot, held by `Settings::accuracy_of`.
const TARGET_PCT: f64 = 0.5;
const MAX_ITER: u32 = 1000;

/// The settled-root check of Play's postflop solves (theta_postflop::settle; DCFR's average, no smoothing).
fn settle_config() -> SettleConfig {
    SettleConfig::default_for(false)
}

/// What a solve reported: the solve, iterations, exploitability (% of the pot), and the settled-root check
/// (settled, the window's movement in percentage points).
type SolveOut = (Solved, u32, Reached, (bool, Option<f64>));

fn settle_out(s: &Settle) -> (bool, Option<f64>) {
    (s.settled(), s.last().and_then(|v| v.movement_pp))
}
/// Above this many bytes a turn or river tree uses the coarse menu.
const TREE_LIMIT: usize = 1500 << 20;

fn flop_menu() -> Menu {
    Menu {
        bets: FLOP_MENU_BETS.to_vec(),
        raises: FLOP_MENU_RAISES.to_vec(),
        cap: 3,
    }
}

impl Session {
    pub fn new(settings: Settings, seed: u64) -> Result<Session, Error> {
        settings.check()?;
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let id = format!(
            "p{:012x}",
            mix(seed ^ created ^ (std::process::id() as u64) << 20 ^ counter()) & 0xffff_ffff_ffff
        );
        let mut s = Session {
            id,
            version: 1,
            settings,
            seed,
            created,
            hands: vec![],
            current: None,
            ended: false,
            tournament: None,
            clock: None,
        };
        if let Some(t) = &s.settings.tournament {
            let st = t.resolve()?;
            s.tournament = Some(crate::tournament::MatchState::new(st, s.now_ms()));
        }
        Ok(s)
    }

    pub fn structure(&self) -> Structure {
        self.settings.structure()
    }

    pub fn blueprint(&self) -> Result<Arc<Blueprint>, Error> {
        preflop::blueprint(&self.structure(), self.settings.accuracy_of)
    }

    /// The preflop blueprint for a hand: the session's structure, or in a tournament the
    /// structure at the hand's effective depth (bucketed: `tournament::depth_bucket`) and ante,
    /// in the blueprint's own chips (a 200-chip big blind).
    pub fn blueprint_for(&self, t: &Table) -> Result<Arc<Blueprint>, Error> {
        if self.tournament.is_none() {
            return self.blueprint();
        }
        preflop::blueprint(&blueprint_structure(t), self.settings.accuracy_of)
    }

    pub fn now_ms(&self) -> u64 {
        self.clock.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64)
        })
    }

    /// Tournament: stop or restart the level clock; no hand can be dealt or played while paused.
    pub fn pause(&mut self, on: bool) -> Result<(), Error> {
        let now = self.now_ms();
        let m = self.tournament.as_mut().ok_or("pause is for tournaments")?;
        m.tick(now);
        m.paused = on;
        Ok(())
    }

    /// Tournament bookkeeping around a request: count the clock at its start; at its end, leave
    /// the request's time (theta's thinking) out when the structure says so.
    fn clock_start(&mut self) -> Result<(), Error> {
        let now = self.now_ms();
        if let Some(m) = self.tournament.as_mut() {
            if m.paused {
                return Err("the match is paused: resume it first".into());
            }
            m.tick(now);
        }
        Ok(())
    }

    fn clock_end(&mut self) {
        let now = self.now_ms();
        if let Some(m) = self.tournament.as_mut() {
            if m.structure.count_thinking {
                m.tick(now);
            } else {
                m.last_ms = now;
            }
        }
    }

    fn budget(&self) -> (Option<Instant>, u32) {
        match self.settings.iterations {
            Some(n) => (None, n.max(1)),
            None => {
                let ms = self.settings.time_ms.clamp(100, 10_000);
                (
                    Some(Instant::now() + std::time::Duration::from_millis(ms * 85 / 100)),
                    MAX_ITER,
                )
            }
        }
    }

    /// Deal the next hand and let theta act until it is the human's turn.
    pub fn deal(&mut self) -> Result<(), Error> {
        if self.ended {
            return Err("the session has ended".into());
        }
        if let Some(h) = self.current.take() {
            if !h.finished {
                self.current = Some(h);
                return Err("the hand is not over".into());
            }
            self.hands.push(h);
        }
        let number = self.hands.len() as u64 + 1;
        let first = if self.settings.first_button == "human" {
            HUMAN
        } else {
            THETA
        };
        let button = if number % 2 == 1 { first } else { other(first) };
        let (hole, runout) = deal(self.seed, number, self.settings.duplicate);
        self.clock_start()?;
        let mut level = 0;
        let table = match self.tournament.as_mut() {
            None => Table::new(self.structure(), button, hole, runout),
            Some(m) => {
                if let Some(w) = m.winner {
                    return Err(err!(
                        "the match is over: {} won",
                        if w == HUMAN { "you" } else { "theta" }
                    ));
                }
                m.advance();
                m.level_hands_played += 1;
                level = m.level;
                let l = m.structure.level(m.level).clone();
                let st = Structure {
                    stack: m.structure.starting_stack,
                    small_blind: l.sb,
                    big_blind: l.bb,
                    ante: l.ante,
                    ante_type: if l.ante > 0 {
                        l.ante_type
                    } else {
                        AnteType::None
                    },
                };
                Table::with_stacks(st, button, hole, runout, m.stacks)
            }
        };
        let eff_bb = table.start[0].min(table.start[1]) as f64 / table.structure.big_blind as f64;
        self.current = Some(Hand {
            number,
            table,
            ranges: vec![],
            street_root: None,
            solves: vec![],
            bot: vec![],
            human: vec![],
            finished: false,
            result: None,
            solve_ms: vec![],
            wait_ms: vec![],
            level,
            eff_bb,
        });
        self.after_move()?;
        let r = self.run_theta();
        self.clock_end();
        r
    }

    pub fn hand(&mut self) -> Result<&mut Hand, Error> {
        self.current
            .as_mut()
            .ok_or_else(|| Error::new("no hand in progress: deal one"))
    }

    /// The human's move; then theta plays until the human's turn or the end of the hand.
    pub fn act(&mut self, mv: Move) -> Result<(), Error> {
        let h = self.hand()?;
        if h.finished {
            return Err("the hand is over: deal the next one".into());
        }
        if h.table.to_act != Some(HUMAN) {
            return Err(NotAllowed::NotYourTurn.into());
        }
        // Check legality before any solving.
        h.table.clone().apply(mv)?;
        self.clock_start()?;
        let h = self.hand()?;
        let (t0, street0) = (Instant::now(), h.table.street);
        let review = self.review_human(mv)?;
        let h = self.hand()?;
        h.human.push(review);
        h.table.apply(mv)?;
        self.after_move()?;
        let r = self.run_theta();
        if let Some(h) = self.current.as_mut() {
            h.wait_ms.push((street0, t0.elapsed().as_millis() as u64));
        }
        self.clock_end();
        r
    }

    /// Let theta act while it is its turn.
    fn run_theta(&mut self) -> Result<(), Error> {
        loop {
            let h = self.hand()?;
            if h.finished || h.table.to_act != Some(THETA) {
                return Ok(());
            }
            let t0 = Instant::now();
            let (mv, rec) = self.theta_decides()?;
            let h = self.hand()?;
            let mut rec = rec;
            rec.ms = t0.elapsed().as_millis() as u64;
            h.bot.push(rec);
            h.table
                .apply(mv)
                .context(format_args!("theta's move {mv:?}"))?;
            self.after_move()?;
        }
    }

    /// After any move: a new street gets its ranges; a finished hand its result.
    fn after_move(&mut self) -> Result<(), Error> {
        let h = self.current.as_ref().unwrap();
        if h.table.finished {
            return self.finish_hand();
        }
        let street = h.table.street;
        if street >= 1 && h.ranges.len() < street {
            // Fill every street from the first missing one (only the current one in practice).
            let r = self.ranges_for_new_street()?;
            let h = self.hand()?;
            h.ranges.push(r);
            h.street_root = Some(h.table.clone());
            h.solves.clear();
        } else if street == 0 && h.street_root.is_none() {
            let h = self.hand()?;
            h.street_root = Some(h.table.clone());
        }
        Ok(())
    }

    /// Ranges at the start of the street the table is on, from the street before.
    fn ranges_for_new_street(&mut self) -> Result<[Vec<f32>; 2], Error> {
        let h = self.current.as_ref().unwrap();
        let t = &h.table;
        let street = t.street;
        let board = t.board().to_vec();
        let mut r: [Vec<f32>; 2] = if street == 1 {
            let b = self.blueprint_for(t)?;
            let map = preflop::map_line(&b, t, &h.blueprint_moves());
            let path: Vec<usize> = map.iter().map(|x| x.0).collect();
            [0, 1].map(|seat| b.range(&path, Blueprint::seat(t, seat)))
        } else {
            let prev = h
                .solves
                .len()
                .checked_sub(1)
                .ok_or("no solve on the street before")?;
            let s = self.solve(prev)?;
            let h = self.current.as_ref().unwrap();
            let root = h.street_root.as_ref().unwrap();
            let line: Vec<Step> = tree::line_of_street(&h.table, street - 1);
            match &*s {
                Solved::Flop(f) => {
                    let path = f.path(&line).ok_or("the line left the solve's tree")?;
                    [f.range_at(&path, 0), f.range_at(&path, 1)]
                }
                Solved::Exact(e) => {
                    let p = e.path(&line).ok_or("the line left the solve's tree")?;
                    let p = format!("{p}:{}", ExactGame::card_token(board[board.len() - 1]));
                    let _ = root;
                    [e.range_at(&p, 0)?, e.range_at(&p, 1)?]
                }
            }
        };
        for x in r.iter_mut() {
            block(x, &board);
        }
        floor(&mut r[HUMAN], &board);
        let mut q = [quantize(&r[0]), quantize(&r[1])];
        // theta's own hand stays in its range however rare.
        let h = self.current.as_ref().unwrap();
        let mine = combo_of(h.table.hole[THETA]);
        if q[THETA][mine] <= 0.0 {
            q[THETA][mine] = 1.0 / 65535.0;
        }
        Ok(q)
    }

    /// The solve `i` of the current street: from memory or rebuilt from its recipe.
    pub fn solve(&self, i: usize) -> Result<Arc<Solved>, Error> {
        let h = self.current.as_ref().ok_or("no hand")?;
        let mut rec = h.solves.get(i).ok_or("no such solve")?.clone();
        let key = (self.id.clone(), h.number, rec.street, i);
        if let Some(s) = cached(&key) {
            return Ok(s);
        }
        let iterations = rec.iterations;
        let (s, _, _, _) = self.run_solve(&mut rec, None, iterations)?;
        let s = Arc::new(s);
        remember(key, s.clone());
        Ok(s)
    }

    /// Build and solve a recipe: (solve, iterations done, exploitability %, settled-root check). The solve stops at
    /// the target once its first decisions have settled, else at `max_iter` or the deadline (a rebuild from the
    /// recipe stops at the same iteration: `max_iter` is the recipe's count). A tree over [`TREE_LIMIT`] is built with
    /// fewer sizes, and the recipe says so (`coarse`).
    fn run_solve(
        &self,
        rec: &mut SolveRec,
        deadline: Option<Instant>,
        max_iter: u32,
    ) -> Result<SolveOut, Error> {
        let h = self.current.as_ref().unwrap();
        let root = h.street_root.as_ref().ok_or("no street root")?;
        let ranges = &h.ranges[rec.street - 1];
        let pot = root.pot() as f64;
        if let Some(g) = &rec.gadget {
            return self.run_gadget(rec, g, deadline, max_iter);
        }
        if rec.street == 1 {
            let menu = flop_menu();
            let tr = tree::build(
                root,
                &|t: &Table| tree::postflop_menu(t, &menu),
                &rec.extras,
                &|t: &Table| tree::leaf_discount(t, FLOP_DISCOUNT),
            );
            let mut f = FlopGame::new(
                root.board(),
                [&ranges[0], &ranges[1]],
                tr,
                other(root.button),
            )?;
            for (line, j) in &rec.locks {
                let old = self.solve(*j)?;
                let Solved::Flop(o) = &*old else {
                    return Err("lock from another kind of solve".into());
                };
                let po = o.path(line).ok_or("locked line not in the old tree")?;
                let pn = f.path(line).ok_or("locked line not in the new tree")?;
                let s = o.game.average(o.game.node_at(&po));
                let node = f.game.node_at(&pn);
                f.game.nodes[node].locked = Some(s);
            }
            let mut settle = Settle::new(settle_config());
            let ex = solve::run(
                &mut f,
                pot * TARGET_PCT / 100.0,
                self.settings.accuracy_of,
                max_iter,
                deadline,
                10,
                &mut settle,
            )?;
            let it = f.game.iteration;
            Ok((Solved::Flop(f), it, ex.pct_of(pot), settle_out(&settle)))
        } else {
            let mut extras = vec![];
            for (line, mv) in &rec.extras {
                let Move::RaiseTo(to) = *mv else { continue };
                let mut t = root.clone();
                for s in line {
                    t.apply(s.mv)?;
                }
                let seat = t.to_act.ok_or("no one to act at an extra size")?;
                let (raise, pct) = exact::size_pct(&t, to);
                extras.push((seat, raise, pct));
            }
            let build = |coarse| ExactGame::build(root, [&ranges[0], &ranges[1]], &extras, coarse);
            let mut e = build(rec.coarse)?;
            if !rec.coarse && e.game.memory_bytes() > TREE_LIMIT {
                rec.coarse = true;
                drop(e);
                e = build(true)?;
            }
            for (line, j) in &rec.locks {
                let old = self.solve(*j)?;
                let Solved::Exact(o) = &*old else {
                    return Err("lock from another kind of solve".into());
                };
                let path = o.path(line).ok_or("locked line not in the old tree")?;
                let s = o.strategy(&path)?;
                e.path(line).ok_or("locked line not in the new tree")?;
                e.game.lock_strategy(&path, &s, None)?;
            }
            let mut settle = Settle::new(settle_config());
            let ex = e.solve_settled(Target { pct: TARGET_PCT, rule: self.settings.accuracy_of }, max_iter, deadline, &mut settle)?;
            let it = e.game.iteration;
            Ok((Solved::Exact(e), it, ex, settle_out(&settle)))
        }
    }

    /// The table at the end of a line of the current street.
    fn table_after(&self, line: &[Step]) -> Result<Table, Error> {
        let h = self.current.as_ref().unwrap();
        let mut t = h.street_root.clone().ok_or("no street root")?;
        for s in line {
            t.apply(s.mv)?;
        }
        Ok(t)
    }

    /// A safe re-solve: the subgame after the human's action `g.mv` at `g.line`, both reaches
    /// from solve `g.from` there, and the human's alternative value per hand: the best EV of
    /// its actions in solve `g.from` (Burch et al. 2014's re-solve gadget; with `g.refined` every
    /// hand enters at least `REFINE_TREMBLE` of the time).
    fn run_gadget(
        &self,
        rec: &SolveRec,
        g: &GadgetRec,
        deadline: Option<Instant>,
        max_iter: u32,
    ) -> Result<SolveOut, Error> {
        let old = self.solve(g.from)?;
        let (evs, mut reach, old_prefix): (Vec<Vec<f64>>, [Vec<f32>; 2], Vec<Step>) = match &*old {
            Solved::Flop(f) => {
                let p = f
                    .path(&g.line)
                    .ok_or("the line is not in the solve it protects")?;
                (
                    f.action_evs_combos(&p),
                    [f.range_at(&p, 0), f.range_at(&p, 1)],
                    f.prefix.clone(),
                )
            }
            Solved::Exact(e) => {
                let p = e
                    .path(&g.line)
                    .ok_or("the line is not in the solve it protects")?;
                (
                    e.action_evs_combos(&p, HUMAN)?,
                    [e.range_at(&p, 0)?, e.range_at(&p, 1)?],
                    vec![],
                )
            }
        };
        let r_old = self.table_after(&old_prefix)?;
        let mut new_line = g.line.clone();
        let before = self.table_after(&g.line)?;
        new_line.push(Step {
            seat: before.to_act.ok_or("nobody to act")?,
            mv: g.mv,
        });
        let r_new = self.table_after(&new_line)?;
        let shift = (r_new.committed[HUMAN] - r_old.committed[HUMAN]) as f64;
        let alt: Vec<f32> = (0..1326)
            .map(|c| {
                evs.iter()
                    .map(|e| e[c])
                    .filter(|v| v.is_finite())
                    .fold(f64::NEG_INFINITY, f64::max)
            })
            .map(|v| {
                if v.is_finite() {
                    (v + shift) as f32
                } else {
                    0.0
                }
            })
            .collect();
        let board = r_new.board().to_vec();
        floor(&mut reach[HUMAN], &board);
        let pot = r_new.pot() as f64;
        let tr = if rec.street == 1 {
            let menu = flop_menu();
            tree::build(
                &r_new,
                &|t: &Table| tree::postflop_menu(t, &menu),
                &[],
                &|t: &Table| tree::leaf_discount(t, FLOP_DISCOUNT),
            )
        } else {
            let (b, r) = exact::menu(rec.street, false);
            let menu = Menu {
                bets: b.iter().map(|x| x / 100.0).collect(),
                raises: r.iter().map(|x| x / 100.0).collect(),
                cap: 3,
            };
            tree::build(
                &r_new,
                &|t: &Table| tree::postflop_menu(t, &menu),
                &[],
                &|_t: &Table| 0.0,
            )
        };
        let tremble = if g.refined { REFINE_TREMBLE } else { 0.0 };
        let mut f = FlopGame::with_gadget(
            &board,
            [&reach[0], &reach[1]],
            tr,
            other(r_new.button),
            crate::matrix::GadgetKind::Resolve,
            HUMAN,
            &alt,
            tremble,
            new_line,
        )?;
        let mut settle = Settle::new(settle_config());
        let ex = solve::run(
            &mut f,
            pot * TARGET_PCT / 100.0,
                self.settings.accuracy_of,
            max_iter,
            deadline,
            10,
            &mut settle,
        )?;
        let it = f.game.iteration;
        Ok((Solved::Flop(f), it, ex.pct_of(pot), settle_out(&settle)))
    }

    /// The current street's solve that has the line so far and, if given, the human's move;
    /// solving a new one when none has (a new street or a size not in the tree).
    fn ensure_solve(&mut self, pending: Option<Move>) -> Result<usize, Error> {
        let h = self.current.as_ref().unwrap();
        let mut line = tree::line_of(&h.table);
        let seat = h.table.to_act.unwrap();
        if let Some(mv) = pending {
            line.push(Step { seat, mv });
        }
        if let Some(last) = h.solves.len().checked_sub(1) {
            let s = self.solve(last)?;
            let has = match &*s {
                Solved::Flop(f) => f.path(&line).is_some(),
                Solved::Exact(e) => e.path(&line).is_some(),
            };
            if has {
                return Ok(last);
            }
        }
        let h = self.current.as_ref().unwrap();
        let mut extras = h
            .solves
            .last()
            .map(|s| s.extras.clone())
            .unwrap_or_default();
        if let Some(mv @ Move::RaiseTo(_)) = pending {
            extras.push((tree::line_of(&h.table), mv));
        }
        let street = h.table.street;
        let locks: Vec<(Vec<Step>, usize)> = h
            .bot
            .iter()
            .filter(|b| b.street == street)
            .filter_map(|b| b.solve.map(|j| (b.line.clone(), j)))
            .collect();
        // Safe re-solving: a bet or raise of the human that the latest solve does not have, on the
        // flop or river, gets a subgame rooted after it with the resolve gadget.
        let gadget = match (pending, h.solves.len().checked_sub(1)) {
            (Some(mv @ Move::RaiseTo(_)), Some(from))
                if street != 2 && self.settings.resolve != "unsafe" =>
            {
                Some(GadgetRec {
                    from,
                    line: tree::line_of(&h.table),
                    mv,
                    refined: self.settings.resolve == "refined",
                })
            }
            _ => None,
        };
        let mut rec = SolveRec {
            street,
            extras,
            locks,
            iterations: 0,
            coarse: false,
            exploitability_pct: 0.0,
            largest_gain_pct: None,
            ms: 0,
            gadget,
            settled: None,
            movement_pp: None,
        };
        let (deadline, max_iter) = self.budget();
        let t0 = Instant::now();
        let (s, it, ex, (settled, movement)) = self.run_solve(&mut rec, deadline, max_iter)?;
        rec.iterations = it;
        rec.exploitability_pct = ex.average;
        rec.largest_gain_pct = ex.largest;
        rec.settled = Some(settled);
        rec.movement_pp = movement.map(|m| (m * 100.0).round() / 100.0);
        rec.ms = t0.elapsed().as_millis() as u64;
        let h = self.hand()?;
        h.solve_ms.push((
            street,
            rec.ms,
            rec.iterations,
            (rec.exploitability_pct * 100.0).round() / 100.0,
        ));
        h.solves.push(rec);
        let i = h.solves.len() - 1;
        let key = (
            self.id.clone(),
            self.current.as_ref().unwrap().number,
            street,
            i,
        );
        remember(key, Arc::new(s));
        Ok(i)
    }

    /// theta's move: preflop from the blueprint, after the flop from the street's solve.
    fn theta_decides(&mut self) -> Result<(Move, BotMove), Error> {
        let h = self.current.as_ref().unwrap();
        let t = h.table.clone();
        let number = h.number;
        let k = h.bot.len() as u64;
        let mine = combo_of(t.hole[THETA]);
        let (moves, strat, solve): (Vec<Move>, Vec<f32>, Option<usize>) = if t.street == 0 {
            let b = self.blueprint_for(&t)?;
            let map = preflop::map_line(&b, &t, &h.blueprint_moves());
            let path: Vec<usize> = map.iter().map(|x| x.0).collect();
            let node = b.game.node_at(&path);
            if b.tree.nodes[node].player != Some(Blueprint::seat(&t, THETA)) {
                // The mapped line ended where the table goes on: take the passive move.
                let mv = if t.legal().is_some_and(|l| l.check) {
                    Move::Check
                } else {
                    Move::Call
                };
                let rec = BotMove {
                    street: 0,
                    line: tree::line_of(&t),
                    solve: None,
                    actions: vec![label(&t, mv)],
                    strategy: vec![1.0],
                    chosen: label(&t, mv),
                    blueprint: None,
                    ms: 0,
                };
                return Ok((mv, rec));
            }
            let s = b.strategy(&path);
            let class = theta_preflop::hands::class_of_cards(t.hole[THETA][0], t.hole[THETA][1]);
            let n = theta_preflop::hands::NUM_CLASSES;
            let moves: Vec<Move> = b.tree.moves[node]
                .iter()
                .map(|&m| preflop::translate(&b, node, m, &t))
                .collect();
            let row: Vec<f32> = (0..moves.len()).map(|a| s[a * n + class]).collect();
            (moves, row, None)
        } else {
            let i = self.ensure_solve(None)?;
            let s = self.solve(i)?;
            let line = tree::line_of(&t);
            match &*s {
                Solved::Flop(f) => {
                    let path = f.path(&line).ok_or("line not in the solve's tree")?;
                    let node = f.game.node_at(&path);
                    let st = f.game.average(node);
                    let n = f.hands[THETA].len();
                    let hi = f
                        .hand_index(THETA, mine)
                        .ok_or("theta's hand is not in its range")?;
                    let moves = f.tree.moves[f.tree_node(&path)].clone();
                    (
                        moves.clone(),
                        (0..moves.len()).map(|a| st[a * n + hi]).collect(),
                        Some(i),
                    )
                }
                Solved::Exact(e) => {
                    let path = e.path(&line).ok_or("line not in the tree")?;
                    let st = e.strategy(&path)?;
                    let n = e.game.t.hands[e.player(THETA)].len();
                    let hi = e
                        .hand_index(THETA, mine)
                        .ok_or("theta's hand is not in its range")?;
                    let moves: Vec<Move> = e
                        .actions(&path)
                        .iter()
                        .map(|a| match a {
                            theta_postflop::tree::Action::Fold => Move::Fold,
                            theta_postflop::tree::Action::Check => Move::Check,
                            theta_postflop::tree::Action::Call => Move::Call,
                            theta_postflop::tree::Action::Bet(x) => Move::RaiseTo(x.round() as i64),
                        })
                        .collect();
                    (
                        moves.clone(),
                        (0..moves.len()).map(|a| st[a * n + hi]).collect(),
                        Some(i),
                    )
                }
            }
        };
        // Moves the rules do not allow here (a re-raise after an incomplete all-in) are dropped.
        let legal: Vec<bool> = moves.iter().map(|&m| t.clone().apply(m).is_ok()).collect();
        let total: f32 = strat
            .iter()
            .zip(&legal)
            .filter(|(_, &l)| l)
            .map(|(x, _)| *x)
            .sum();
        let u = uniform(self.seed, 2, number * 1024 + k) as f32 * total;
        let mut acc = 0.0;
        let mut pick = None;
        for (a, (&p, &l)) in strat.iter().zip(&legal).enumerate() {
            if !l {
                continue;
            }
            acc += p;
            if u < acc {
                pick = Some(a);
                break;
            }
        }
        let pick = pick
            .or_else(|| legal.iter().rposition(|&l| l))
            .ok_or("theta has no legal move")?;
        let mv = moves[pick];
        let rec = BotMove {
            street: t.street,
            line: tree::line_of(&t),
            solve,
            actions: moves.iter().map(|&m| label(&t, m)).collect(),
            strategy: strat,
            chosen: label(&t, mv),
            blueprint: (t.street == 0).then_some(pick),
            ms: 0,
        };
        Ok((mv, rec))
    }

    /// The review of a human move before it is applied: theta's strategy and EVs at the node.
    pub fn review_human(&mut self, mv: Move) -> Result<Decision, Error> {
        let h = self.current.as_ref().unwrap();
        let t = h.table.clone();
        let number = h.number;
        let hole = t.hole[HUMAN];
        let combo = combo_of(hole);
        let bbf = t.structure.big_blind as f64;
        // Destructured on the spot; an alias would name the shape without explaining it.
        #[allow(clippy::type_complexity)]
        let (labels, freqs, evs, chosen, mapped, source, grid): (
            Vec<String>,
            Vec<f64>,
            Vec<f64>,
            usize,
            bool,
            String,
            Vec<ClassCell>,
        );
        let moves_out: Vec<Move>;
        // The settled-root check of the solves the review reads (the preflop blueprint is solved once, settled).
        let mut settled = true;
        let mut movement: Option<f64> = None;
        // The larger gain of the solves the review reads, % of the pot it began with (None: not measured), and that pot.
        let (gain_pct, pot);
        if t.street == 0 {
            let b = self.blueprint_for(&t)?;
            pot = b.root.pot() as f64;
            gain_pct = b.largest_gain.map(|gain| 100.0 * gain / pot);
            let mut probe = t.clone();
            probe.apply(mv)?;
            let map_after = preflop::map_line(&b, &probe, &h.blueprint_moves());
            let path: Vec<usize> = map_after[..map_after.len() - 1]
                .iter()
                .map(|x| x.0)
                .collect();
            let (a, m) = map_after[map_after.len() - 1];
            let node = b.game.node_at(&path);
            let s = b.strategy(&path);
            let n = theta_preflop::hands::NUM_CLASSES;
            let class = theta_preflop::hands::class_of_cards(hole[0], hole[1]);
            // In the blueprint's chips, whose big blind is not the table's in a tournament.
            let ev = b.game.action_evs(&path);
            let blueprint_bb = b.root.structure.big_blind as f64;
            let k = b.tree.moves[node].len();
            moves_out = b.tree.moves[node]
                .iter()
                .map(|&x| preflop::translate(&b, node, x, &t))
                .collect();
            labels = moves_out.iter().map(|&x| label(&t, x)).collect();
            freqs = (0..k).map(|x| s[x * n + class] as f64).collect();
            evs = (0..k).map(|x| ev[x][class] / blueprint_bb).collect();
            chosen = a;
            mapped = m;
            source = "blueprint".into();
            let reach = b.game.reach(&path);
            let me = Blueprint::seat(&t, HUMAN);
            grid = (0..n)
                .map(|c| ClassCell {
                    class: theta_preflop::hands::class_name(c),
                    weight: r3(reach[me][c] as f64),
                    strategy: (0..k).map(|x| r3(s[x * n + c] as f64)).collect(),
                })
                .collect();
        } else {
            let i = self.ensure_solve(Some(mv))?;
            let line = tree::line_of(&t);
            let rec = self.current.as_ref().unwrap().solves[i].clone();
            // A safe re-solve starts after this very action: the node is in the solve it protects.
            let at = match &rec.gadget {
                Some(g) if g.line == line => g.from,
                _ => i,
            };
            let mut read = |j: usize| {
                let r = &self.current.as_ref().unwrap().solves[j];
                settled &= r.settled.unwrap_or(true);
                movement = match (movement, r.movement_pp) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
            };
            read(at);
            let of = |hand: &Hand, index: usize| hand.solves[index].largest_gain_pct;
            let hand = self.current.as_ref().unwrap();
            gain_pct = of(hand, at).zip(of(hand, i)).map(|(one, other)| one.max(other));
            pot = hand.street_root.as_ref().unwrap_or(&t).pot() as f64;
            let s = self.solve(at)?;
            let r = self.review_node(&s, &line, combo, &t)?;
            let mut moves = r.moves;
            let mut fr = r.freqs;
            let mut ev = r.evs;
            let c = match moves.iter().position(|&m| m == mv) {
                Some(c) => c,
                None => {
                    // The human's own size, answered by the safe re-solve: its EV is the hand's
                    // value entering that subgame (theta never chose it: frequency 0).
                    read(i);
                    let sub = self.solve(i)?;
                    let Solved::Flop(f) = &*sub else {
                        return Err("your move is not in the solve".into());
                    };
                    let hi = f
                        .hand_index(HUMAN, combo)
                        .ok_or("your hand is not in the solve")?;
                    let bot_reach = f.game.init[THETA].clone();
                    let v = f.game.hand_values_at(f.game.sub_root, HUMAN, &bot_reach)[hi];
                    let r_new = self.table_after(&f.prefix)?;
                    let shift = (r_new.committed[HUMAN] - r.frame.committed[HUMAN]) as f64;
                    moves.push(mv);
                    fr.push(0.0);
                    ev.push(v - shift);
                    moves.len() - 1
                }
            };
            labels = moves.iter().map(|&m| label(&t, m)).collect();
            moves_out = moves;
            freqs = fr;
            evs = ev.iter().map(|x| x / bbf).collect();
            chosen = c;
            grid = r.grid;
            source = r.source;
            mapped = false;
        }
        let g = theta_grade::grade(&evs, &freqs, chosen, 0.5);
        // A solve whose first decisions had not settled is not graded: no mistake, no EV loss counted.
        let (verdict, ev_loss_bb, counted_loss_bb) = if settled {
            (g.verdict.to_string(), g.ev_loss, g.counted_loss)
        } else {
            ("unsettled".to_string(), 0.0, 0.0)
        };
        let quality = {
            let limit = match t.street {
                0 => Limit::Counted,
                1 => Limit::Flop,
                _ => Limit::TurnOrRiver,
            };
            let gain = Known::of(GainOf::Hand, limit, gain_pct);
            let moving = || NotGood::new(Problem::Decision, "the first decisions of this solve were still moving");
            let not_good = (!settled).then(moving).into_iter().collect();
            Quality::of(Measured { pot_value: Some(pot / bbf), not_good, ..gain.into() })
        };
        let l = t.legal().unwrap();
        Ok(Decision {
            hand: number,
            street: t.street,
            line: line_text(&t),
            pot_bb: t.pot() as f64 / bbf,
            to_call_bb: l.call.unwrap_or(0) as f64 / bbf,
            street_bet_bb: t.street_bet[HUMAN] as f64 / bbf,
            combo: combo_name(hole),
            class: class_name(hole),
            actions: labels
                .iter()
                .zip(&freqs)
                .zip(&evs)
                .map(|((a, f), e)| ActionEv {
                    action: a.clone(),
                    frequency: *f,
                    ev_bb: if e.is_finite() { *e } else { 0.0 },
                })
                .collect(),
            chosen,
            chosen_label: label(&t, mv),
            moves: moves_out,
            mapped,
            best: g.best,
            ev_loss_bb,
            counted_loss_bb,
            verdict,
            settled,
            movement_pp: movement,
            too_close: quality.too_close(counted_loss_bb),
            quality,
            source,
            grid,
        })
    }

    /// theta's view of a human decision in a solve: the actions, theta's frequency and the EV
    /// (chips, the solve's frame) of each for the human's combo, the class grid.
    fn review_node(
        &self,
        s: &Solved,
        line: &[Step],
        combo: usize,
        t: &Table,
    ) -> Result<NodeReview, Error> {
        let classes =
            |hands: &[(Card, Card)], reach: &[f32], st: &[f32], k: usize| -> Vec<ClassCell> {
                let n = hands.len();
                let mut w = vec![0.0f64; 169];
                let mut cnt = vec![0.0f64; 169];
                let mut acc = vec![vec![0.0f64; k]; 169];
                for (j, &(a, b)) in hands.iter().enumerate() {
                    let c = theta_preflop::hands::class_of_cards(a, b);
                    w[c] += reach[j] as f64;
                    cnt[c] += 1.0;
                    for x in 0..k {
                        acc[c][x] += reach[j] as f64 * st[x * n + j] as f64;
                    }
                }
                (0..169)
                    .map(|c| ClassCell {
                        class: theta_preflop::hands::class_name(c),
                        weight: r3(if cnt[c] > 0.0 { w[c] / cnt[c] } else { 0.0 }),
                        strategy: acc[c]
                            .iter()
                            .map(|x| r3(if w[c] > 0.0 { x / w[c] } else { 0.0 }))
                            .collect(),
                    })
                    .collect()
            };
        match s {
            Solved::Flop(f) => {
                let path = f.path(line).ok_or("line not in the solve's tree")?;
                let node = f.game.node_at(&path);
                let st = f.game.average(node);
                let n = f.hands[HUMAN].len();
                let hi = f
                    .hand_index(HUMAN, combo)
                    .ok_or("your hand is not in the solve")?;
                let ev = f.game.action_evs(&path);
                let moves = f.tree.moves[f.tree_node(&path)].clone();
                let k = moves.len();
                let reach = f.game.reach(&path);
                let source = if !f.prefix.is_empty() {
                    "safe re-solve (resolve gadget)"
                } else if t.street == 1 {
                    "flop (depth-limited)"
                } else {
                    "river"
                };
                Ok(NodeReview {
                    freqs: (0..k).map(|a| st[a * n + hi] as f64).collect(),
                    evs: (0..k).map(|a| ev[a][hi]).collect(),
                    grid: classes(&f.hands[HUMAN], &reach[HUMAN], &st, k),
                    moves,
                    source: source.into(),
                    frame: self.table_after(&f.prefix)?,
                })
            }
            Solved::Exact(e) => {
                let path = e.path(line).ok_or("line not in the tree")?;
                let st = e.strategy(&path)?;
                let p = e.player(HUMAN);
                let n = e.game.t.hands[p].len();
                let hi = e
                    .hand_index(HUMAN, combo)
                    .ok_or("your hand is not in the solve")?;
                let ev = e.action_evs(&path, HUMAN)?;
                let k = ev.len();
                let moves: Vec<Move> = e
                    .actions(&path)
                    .iter()
                    .map(|a| match a {
                        theta_postflop::tree::Action::Fold => Move::Fold,
                        theta_postflop::tree::Action::Check => Move::Check,
                        theta_postflop::tree::Action::Call => Move::Call,
                        theta_postflop::tree::Action::Bet(x) => Move::RaiseTo(x.round() as i64),
                    })
                    .collect();
                let reach = e.game.walk_path(&path)?.reach;
                Ok(NodeReview {
                    freqs: (0..k).map(|a| st[a * n + hi] as f64).collect(),
                    evs: (0..k).map(|a| ev[a][hi]).collect(),
                    grid: classes(&e.game.t.hands[p], &reach[p], &st, k),
                    moves,
                    source: if t.street == 2 {
                        "turn (exact)".into()
                    } else {
                        "river (exact)".into()
                    },
                    frame: self.table_after(&[])?,
                })
            }
        }
    }

    fn finish_hand(&mut self) -> Result<(), Error> {
        let id_num = u64::from_str_radix(self.id.trim_start_matches('p'), 16).unwrap_or(1);
        let created = self.created;
        let ante_text = self.settings.ante_text();
        let is_tournament = self.tournament.is_some();
        let h = self.hand()?;
        if h.finished {
            return Ok(());
        }
        h.finished = true;
        let t = &h.table;
        let bbf = t.structure.big_blind as f64;
        let ante_me: i64 = t.ante_paid(HUMAN);
        let net = t.net[HUMAN] as f64 / bbf;
        let (aiev, eq) = match t.allin_street() {
            Some(s) => {
                let shown = [0, 3, 4, 5][s.min(3)];
                let e = allin_equity(t.hole, &t.runout[..shown]);
                let v = e * t.pot() as f64 - t.committed[HUMAN] as f64 - ante_me as f64;
                (v / bbf, Some(e))
            }
            None => (net, None),
        };
        let date = date_text(created);
        let level = h.level + 1;
        let ante_text = if is_tournament {
            format!("level {level}: {}", level_text(&t.structure))
        } else {
            ante_text
        };
        let history = crate::hh::write(
            t,
            h.number + id_num % 1_000_000 * 1000,
            id_num % 1_000_000_000,
            &date,
            &ante_text,
            level,
        );
        h.result = Some(HandResult {
            net_bb: net,
            allin_ev_bb: aiev,
            allin_equity: eq,
            showdown: t.showdown,
            history,
        });
        // Keep finished hands small: the ranges and solve recipes are not needed any more.
        h.solves.clear();
        h.ranges.clear();
        h.street_root = None;
        let stacks = h.table.stacks;
        if let Some(m) = self.tournament.as_mut() {
            m.stacks = stacks;
            if let Some(p) = (0..2).find(|&p| stacks[p] == 0) {
                m.winner = Some(other(p));
            }
        }
        Ok(())
    }
}

/// A level's blinds and ante in words.
pub fn level_text(s: &Structure) -> String {
    let ante = match s.ante_type {
        AnteType::None => String::new(),
        _ if s.ante == 0 => String::new(),
        AnteType::Regular => format!(", ante {} each", s.ante),
        AnteType::Bb => format!(", BB ante {}", s.ante),
        AnteType::BbAnteFirst => format!(", BB ante {} (ante first)", s.ante),
    };
    format!("blinds {}/{}{ante}", s.small_blind, s.big_blind)
}

/// Blinds in the one compact form the UI writes everywhere (the owner 2026-12-18): a BB ante `100/200(200)`, an
/// ante from every player `100(25)/200(25)`, none `100/200`; a BB ante of another size than the big blind `100/200 BB ante 100`
/// (the app's typed.js `blindsOf`, which reads `100/200(25)` as everybody's). Chips with thousands separators.
pub fn blinds_text(sb: i64, bb: i64, ante: i64, ante_type: AnteType) -> String {
    fn chips(x: i64) -> String {
        let d = x.abs().to_string();
        let mut out = String::new();
        for (i, c) in d.chars().enumerate() {
            if i > 0 && (d.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        if x < 0 {
            format!("-{out}")
        } else {
            out
        }
    }
    let (s, b) = (chips(sb), chips(bb));
    match ante_type {
        _ if ante == 0 => format!("{s}/{b}"),
        AnteType::None => format!("{s}/{b}"),
        AnteType::Regular => format!("{s}({a})/{b}({a})", a = chips(ante)),
        AnteType::Bb | AnteType::BbAnteFirst if ante == bb => format!("{s}/{b}({b})"),
        AnteType::Bb | AnteType::BbAnteFirst => format!("{s}/{b} BB ante {}", chips(ante)),
    }
}

/// The blueprint's structure for a tournament hand: the effective depth bucketed, blinds and
/// ante in the blueprint's chips (a 200-chip big blind), the ante kind kept.
pub fn blueprint_structure(t: &Table) -> Structure {
    let bb = t.structure.big_blind as f64;
    let eff = t.start[0].min(t.start[1]) as f64 / bb;
    let d = crate::tournament::depth_bucket(eff);
    let scale = BB as f64 / bb;
    let ante = (t.structure.ante as f64 * scale).round() as i64;
    Structure {
        stack: (d * BB as f64).round() as i64,
        small_blind: ((t.structure.small_blind as f64 * scale).round() as i64).max(1),
        big_blind: BB,
        ante,
        ante_type: if ante > 0 {
            t.structure.ante_type
        } else {
            AnteType::None
        },
    }
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn counter() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static C: AtomicU64 = AtomicU64::new(0);
    C.fetch_add(1, Ordering::Relaxed)
}

fn date_text(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Civil date from days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}/{m:02}/{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// The human's (seat 0) equity with the board so far, over every way the rest can come.
pub fn allin_equity(hole: [[Card; 2]; 2], board: &[Card]) -> f64 {
    use rayon::prelude::*;
    let used = theta_postflop::cards::mask_of(board)
        | theta_postflop::cards::mask_of(&hole[0])
        | theta_postflop::cards::mask_of(&hole[1]);
    let rest: Vec<Card> = (0..52u8).filter(|c| used & (1u64 << c) == 0).collect();
    let need = 5 - board.len();
    let score = |b: &[Card]| -> f64 {
        let mut c0 = b.to_vec();
        c0.extend_from_slice(&hole[0]);
        let mut c1 = b.to_vec();
        c1.extend_from_slice(&hole[1]);
        let (a, z) = (
            theta_postflop::eval::eval(&c0),
            theta_postflop::eval::eval(&c1),
        );
        if a > z {
            1.0
        } else if a == z {
            0.5
        } else {
            0.0
        }
    };
    if need == 0 {
        return score(board);
    }
    let n = rest.len();
    let (sum, count) = (0..n)
        .into_par_iter()
        .map(|i| {
            let mut s = 0.0;
            let mut k = 0u64;
            let mut b = board.to_vec();
            b.push(rest[i]);
            let rec = |b: &mut Vec<Card>,
                       start: usize,
                       left: usize,
                       s: &mut f64,
                       k: &mut u64,
                       f: &dyn Fn(&[Card]) -> f64| {
                fn go(
                    b: &mut Vec<Card>,
                    rest: &[Card],
                    start: usize,
                    left: usize,
                    s: &mut f64,
                    k: &mut u64,
                    f: &dyn Fn(&[Card]) -> f64,
                ) {
                    if left == 0 {
                        *s += f(b);
                        *k += 1;
                        return;
                    }
                    for j in start..rest.len() {
                        b.push(rest[j]);
                        go(b, rest, j + 1, left - 1, s, k, f);
                        b.pop();
                    }
                }
                go(b, &rest, start, left, s, k, f);
            };
            rec(&mut b, i + 1, need - 1, &mut s, &mut k, &score);
            (s, k)
        })
        .reduce(|| (0.0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    sum / count as f64
}
