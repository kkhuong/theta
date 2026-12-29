//! `postflop_auto_sizing`: automatic bet and raise sizes (GTO Wizard's dynamic sizing, done Theta's way).
//!
//! For each decision slot (street x player x kind: bet, donk, first raise) the spot is solved with a rich menu,
//! every size is ranked by how often it is used and by the EV its player loses when it is removed, and the best
//! `max_bets` / `max_raises` sizes are kept. The loss of a removal is measured, not guessed from frequency: the
//! player's strategy at every decision of the slot is nodelocked to the reduced strategy (each hand's share of the
//! removed size moves to the nearest kept size, by ratio of the % of the pot) and the opponent best-responds; the
//! loss is the opponent's best-response gain over the same measure on the rich solve (so the player's own solve
//! noise cancels out). Sizes are dropped one at a time, cheapest first (greedy backward elimination).
//!
//! Rounds: the tree is solved again with the kept sizes and their neighbours in the menu, and the sizes chosen
//! again, until two rounds agree (or `rounds`). Bets are chosen first (the raise menu meanwhile `r55` and all-in),
//! then raises (with the chosen bets). The last solve uses the chosen sizes only: its EV against the rich solves is
//! the EV lost, per player, in bb and in % of the pot, beside both solves' exploitability (their error bars).
//!
//! Sizes: `bNN` = NN % of the pot before the bet (dead money included); `rNN` = the call plus NN % of the pot after
//! calling (PioSOLVER's and GTO Wizard's convention, `tests/sizing_rules.rs` in theta-postflop). Re-raises (the
//! second raise of a street and later) are all-in only in every tree here. Streets after the focus ones keep the
//! spot's own menus. Chip EV, f32 storage.
//!
//! Every solve also says how its first decisions play ([`decisions_json`]: both players' EV, EQ and EQR and how often
//! each action is taken, read by `postflop_node`'s own reader), and every slot its whole split ([`shares`]).

use theta_runtime::amount::{Amount, Step as BetStep};
use super::*;
use std::collections::BTreeMap;
use std::time::Instant;
use theta_postflop::tree::{Action, ActionNode, Node};
use theta_postflop::Game;
use theta_runtime::control;

const STREET_NAMES: [&str; 3] = ["flop", "turn", "river"];
/// GTO Wizard's library and the owner's list (2026-12-22): small b20 / b25 for 3-bet pots, b70 / b80 beside b75.
const DEFAULT_BETS: &str = "20,25,33,50,70,75,80,100,125,150,200,a";
/// The call plus 33 / 55 / 83 / 120 % of the pot after calling, and all-in: GTO Wizard's deep-stack raise menu on
/// the flop and turn (check-raises, raises of leads and re-raises alike). Against a b33: about 2.2x, 2.9x, 3.9x, 5.2x.
const DEFAULT_RAISES: &str = "33,55,83,120,a";

/// One street of a preset: the rich menus auto sizing chooses from, and whether the street plays one size per slot.
#[derive(Clone, Debug, PartialEq)]
struct StreetPreset {
    bet: &'static str,
    lead: &'static str,
    raise: &'static str,
    single: bool,
}

const fn sp(
    bet: &'static str,
    lead: &'static str,
    raise: &'static str,
    single: bool,
) -> StreetPreset {
    StreetPreset {
        bet,
        lead,
        raise,
        single,
    }
}

/// Preset names, for the schema and errors.
pub const PRESETS: [&str; 6] = [
    "theta",
    "gtow_mtt8_100",
    "gtow_mtt8_40",
    "gtow_mtt8_20",
    "gtow_hu_60",
    "gtow_simple",
];

/// A preset's menus per street (flop, turn, river) for a pot type ("srp", "3bp", "4bp"). The gtow_* presets are the
/// size menus of GTO Wizard's pre-solved libraries (read 2026-12-22, sizes only; all-in is in every menu): flop and turn
/// fixed menus, the river one dynamic size per slot. "theta" is the rich default (b70 and b80 beside GTO Wizard's sizes,
/// on the owner's list), the river single-size like GTO Wizard's. "gtow_simple" is the 6-max Simple library's one
/// size per node on every street, chosen from the theta menu.
fn preset_menus(name: &str, pot_type: &str) -> Result<[StreetPreset; 3], String> {
    let deep_r = "33,55,83,120";
    let t = DEFAULT_BETS;
    let p = match (name, pot_type) {
        ("theta", _) => [
            sp(t, t, DEFAULT_RAISES, false),
            sp(t, t, DEFAULT_RAISES, false),
            sp(t, t, DEFAULT_RAISES, true),
        ],
        ("gtow_simple", _) => [
            sp(t, t, DEFAULT_RAISES, true),
            sp(t, t, DEFAULT_RAISES, true),
            sp(t, t, DEFAULT_RAISES, true),
        ],
        ("gtow_mtt8_100", "srp") => [
            sp("33,66,100,150", "33", deep_r, false),
            sp("20,33,55,83,125,200,300", "20,50", deep_r, false),
            sp("50,75,100", "50,75,100", "33,75,150", true),
        ],
        ("gtow_mtt8_100", "3bp") => [
            sp("10,25,50,75,100,150", "10,25,50,75,100,150", deep_r, false),
            sp("10,25,50,75,100,150", "15,40", deep_r, false),
            sp("50,75,100", "50,75,100", "a", true),
        ],
        ("gtow_mtt8_100", "4bp") => [
            sp("10,25,50,75,100", "10,25,50,75,100", "33,55", false),
            sp("10,25", "15", "a", false),
            sp("50,75", "50,75", "a", true),
        ],
        ("gtow_mtt8_40", "srp") => [
            sp("20,33,55,83,125", "33", "33,55", false),
            sp("20,33,55,83,125,200", "20,50", "33,55", false),
            sp("20,50,75,100", "20,50,75,100", "33,75", true),
        ],
        ("gtow_mtt8_40", "3bp") => [
            sp("10,25,50,75,100", "10,25,50,75,100", "33,55", false),
            sp("10,25,50,75,100", "15", "33,55", false),
            sp("20,50", "20,50", "a", true),
        ],
        ("gtow_mtt8_20", "srp") => [
            sp("33,55,83,125", "33", "33,55", false),
            sp("33,55,83,125,200", "33", "33,55", false),
            sp("20,75", "20,75", "a", true),
        ],
        ("gtow_mtt8_20", "3bp") => [
            sp("10,25,50,75", "10,25,50,75", "25,40", false),
            sp("10,25,50,75", "15,40", "25,40", false),
            sp("50", "50", "a", true),
        ],
        ("gtow_hu_60", "srp") => [
            sp("25,38,49,75,100,151", "38,75", "35,55,83,120", false),
            sp("25,50,75,100,150,300", "33", "35,55,83,120", false),
            sp("50,75", "50,75", "75,150", true),
        ],
        ("gtow_hu_60", "3bp") => [
            sp("10,25,50,75,100", "10,25,50,75,100", deep_r, false),
            sp("10,25,50,75", "15,40", "33,55", false),
            sp("20,75", "20,75", "50", true),
        ],
        (n, pt) if PRESETS.contains(&n) => {
            return Err(format!(
                "preset {n}: no {pt} menus (srp, 3bp; gtow_mtt8_100 also 4bp)"
            ))
        }
        (n, _) => return Err(format!("preset {n:?}: one of {}", PRESETS.join(", "))),
    };
    Ok(p)
}

/// "flop", "turn,river" or ["turn", "river"] as street indices (0 flop .. 2 river), sorted.
fn street_list(v: &Value, what: &str) -> Result<Vec<usize>, String> {
    let list: Vec<String> = match v {
        Value::String(s) => s
            .split([',', ' '])
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect(),
        Value::Array(x) => x
            .iter()
            .filter_map(|y| y.as_str().map(String::from))
            .collect(),
        _ => return Err(format!("{what}: \"flop\" or a list")),
    };
    let mut out = vec![];
    for s in list {
        out.push(
            STREET_NAMES
                .iter()
                .position(|x| *x == s)
                .ok_or(format!("{what}: unknown street {s}"))?,
        );
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}
/// The raise menu while bets are chosen.
const BET_STAGE_RAISES: &str = "55,a";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    spot: Value,
    #[serde(default)]
    streets: Option<Value>,
    #[serde(default)]
    bets: Option<Value>,
    #[serde(default)]
    raises: Option<Value>,
    #[serde(default)]
    max_bets: Option<usize>,
    #[serde(default)]
    max_raises: Option<usize>,
    #[serde(default)]
    rounds: Option<usize>,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    accuracy_of: Option<Rule>,
    #[serde(default)]
    max_iterations: Option<u64>,
    #[serde(default)]
    min_use: Option<f64>,
    #[serde(default)]
    choose_raises: Option<bool>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    pot_type: Option<String>,
    #[serde(default)]
    single: Option<Value>,
    #[serde(default)]
    allin: Option<String>,
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["spot"],
        "properties": {
            "spot": {"type": "object", "description": "postflop_solve's arguments (board, pot, stack, ranges; bets for the streets not chosen here, cap, chip_unit, rake...). Chip EV only."},
            "streets": {"description": "The streets to choose sizes for, in order: \"flop\", \"turn\", \"river\" or a list (default: the board's street). Each later street is chosen with the earlier ones' sizes; every street rich at once would build a far bigger tree."},
            "preset": {"type": "string", "enum": PRESETS, "default": "theta", "description": format!("The rich menus per street. theta: bets \"{DEFAULT_BETS}\", raises \"{DEFAULT_RAISES}\" on every street, one size per slot on the river. gtow_*: GTO Wizard's library menus (MTT 8-max 100/40/20bb, heads-up 60bb; per pot_type), the river one size per slot. gtow_simple: one size per slot on every street.")},
            "pot_type": {"type": "string", "enum": ["srp", "3bp", "4bp"], "default": "srp", "description": "Which of a gtow_* preset's menus."},
            "bets": {"type": ["string", "array"], "description": "The bet (and donk) menu on every focus street, % of the pot, \"a\" for all-in; replaces the preset's."},
            "raises": {"type": ["string", "array"], "description": "The first-raise menu on every focus street, the call plus % of the pot after calling, \"a\" for all-in; replaces the preset's. Re-raises are all-in only."},
            "single": {"description": "Streets that keep one size per slot (a dynamic size, chosen per spot), beside the all-in: \"river\" (default from the preset), a list, or [] for none."},
            "allin": {"type": "string", "enum": ["always", "choose"], "default": "always", "description": "always: the all-in stays in every menu and does not count toward max_bets / max_raises (GTO Wizard's trees); choose: it is a size like the others."},
            "max_bets": {"type": "integer", "minimum": 1, "maximum": 3, "default": 2, "description": "Bet sizes kept per slot (all-in counts as one)."},
            "max_raises": {"type": "integer", "minimum": 1, "maximum": 3, "default": 1, "description": "First-raise sizes kept per slot (all-in counts as one)."},
            "rounds": {"type": "integer", "minimum": 1, "maximum": 5, "default": 2, "description": "Choose, re-solve with the kept sizes and their menu neighbours, choose again; stops when two rounds agree."},
            "accuracy_of": crate::accuracy::schema(),
            "accuracy": {"type": "number", "description": "Every solve's target, % of the pot (default: the spot's, else 0.5)."},
            "max_iterations": {"type": "integer"},
            "min_use": {"type": "number", "default": 0.002, "description": "Sizes used less than this share of the slot's decisions are dropped before any measure."},
            "handle": {"type": "string", "description": "The simplified solve's handle (default: a new one)."},
            "choose_raises": {"type": "boolean", "default": true, "description": "Also choose the first-raise sizes (false: the focus streets raise r55 or all-in, the bet stage's menu)."},
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Size {
    Pct(f64),
    AllIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Kind {
    Bet,
    Donk,
    Raise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Slot {
    street: usize,
    player: usize,
    kind: Kind,
}

impl Slot {
    fn name(&self) -> String {
        format!(
            "{} {} {}",
            STREET_NAMES[self.street],
            if self.player == 0 { "OOP" } else { "IP" },
            match self.kind {
                Kind::Bet => "bet",
                Kind::Donk => "donk",
                Kind::Raise => "raise",
            }
        )
    }
}

fn label(kind: Kind, s: Size) -> String {
    match s {
        Size::AllIn => "allin".into(),
        Size::Pct(p) => format!(
            "{}{}",
            if kind == Kind::Raise { 'r' } else { 'b' },
            fmt_pct(p)
        ),
    }
}

/// A menu as `bets` text, the all-in as a size far over any stack, which the tree builder turns into the all-in. Not
/// "a": "a" in any of a player's menus on a street turns on the all-in for that player's bets, donks and raises alike
/// (`StreetSizes::allin`), so a slot that dropped the all-in would get it back from another slot's menu.
fn menu_text(m: &[Size]) -> String {
    m.iter()
        .map(|s| match s {
            Size::AllIn => ALLIN.to_string(),
            Size::Pct(p) => format!("{p}"),
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// A size (% of the pot) no stack reaches: the builder makes it the all-in.
const ALLIN: &str = "100000";

/// "20,33,a" or [20, 33, "a"] as sizes, sorted, all-in last.
fn parse_menu(v: &Value, what: &str) -> Result<Vec<Size>, String> {
    let toks = size_tokens(v, what)?;
    let mut out: Vec<Size> = toks
        .iter()
        .map(|t| {
            if t == "a" {
                Ok(Size::AllIn)
            } else {
                t.parse::<f64>()
                    .map(Size::Pct)
                    .map_err(|e| format!("{what}: {t}: {e}"))
            }
        })
        .collect::<Result<_, _>>()?;
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out.dedup();
    if out.is_empty() {
        return Err(format!("{what}: no sizes"));
    }
    Ok(out)
}

/// A size's place on one scale for "nearest": the log of the % of the pot (all-in: its % at the decision).
fn scale(s: Size, allin_pct: f64) -> f64 {
    match s {
        Size::Pct(p) => p.max(1e-6).ln(),
        Size::AllIn => allin_pct.max(1e-6).ln(),
    }
}

/// One decision of a slot, as the walks find it.
struct Seen {
    slot: Slot,
    /// The decision's actions.
    actions: Vec<Action>,
    /// Per action: the menu size it plays (None: check, call, fold).
    sizes: Vec<Option<Size>>,
    /// The all-in's % of the pot at this decision.
    allin_pct: f64,
    /// The check or call: where a removed size's share goes when no size is kept (never the fold).
    passive: usize,
    /// Chance of reaching it (cards) x both players' reach mass.
    weight: f64,
    /// The acting player's average strategy (action-major) and reach per hand.
    avg: Vec<f32>,
    reach: Vec<f32>,
}

#[derive(Clone)]
struct St {
    s0: f64,
    new_street: bool,
    bets: u32,
    last: Option<usize>,
    prev: Option<usize>,
}

/// The chips of a decision, for [`menu_size`]: what each has put in on the street (`mine`, `theirs`), the pot with it, and
/// the total of an all-in.
struct Chips {
    mine: f64,
    theirs: f64,
    pot: f64,
    all_in: f64,
}

impl Chips {
    /// A bet or raise to `t` as % of the pot: a raise over the bet, of the pot after calling it.
    fn pct(&self, t: f64) -> f64 {
        let (base, pot) = self.base();
        (t - base) / pot * 100.0
    }

    fn base(&self) -> (f64, f64) {
        let owed = self.theirs - self.mine;
        if owed > 1e-9 {
            (self.theirs, self.pot + owed)
        } else {
            (self.mine, self.pot)
        }
    }

    /// The total a menu size plays under a live game's caps, as the tree's own `clamp_total` and `apply_caps` work it
    /// out: whole chips and near all-ins (where the largest bet allows the all-in) first, then cut down to the largest bet, raised to the smallest (`min_bet`, a full
    /// raise), in whole steps.
    fn under_caps(&self, cfg: &theta_postflop::tree::TreeConfig, size: Size) -> f64 {
        let caps = &cfg.caps;
        let unit = if cfg.chip_unit > 0.0 { cfg.chip_unit } else { 1.0 };
        let step = BetStep::new(caps.bet_increment.filter(|&x| x > 0.0).unwrap_or(unit));
        // (Counted in steps before anything is added, as the tree does: its nodes' chips are to the nearest millionth.)
        let of = |chips: f64| step.count(chips);
        let [mine, theirs, all_in, pot_now, one] = [self.mine, self.theirs, self.all_in, self.pot, unit].map(of);
        let largest = mine.max(theirs);
        let top = [caps.max_bet.map(|by| largest + of(by)), caps.max_bet_total.map(of)].into_iter().flatten().fold(all_in, Amount::min);
        let low = largest + of(caps.min_bet.unwrap_or(0.0)).max((theirs - mine).max(one));
        let (base, pot) = self.base();
        let x = match size {
            Size::Pct(m) => {
                let unit = BetStep::new(unit);
                let x = unit.nearest_share(base + m / 100.0 * pot).max(mine + unit.one());
                let behind = all_in - x;
                let nearly = theta_postflop::tree::near_all_in(cfg, behind, pot_now + x - mine);
                if behind <= Amount::ZERO || nearly && top >= all_in { all_in } else { x }
            }
            Size::AllIn => all_in,
        };
        if x >= top && top == all_in {
            return self.all_in;
        }
        step.chips(step.nearest(x.min(top)).max(step.up(low)).min(step.down(top)))
    }
}

/// The menu size a bet to `t` came from: the nearest one (chips are rounded to the spot's unit). Under a live game's caps
/// a bet can be far from its size, and nearer to another bet's: it is the nearest of the sizes that play it, the all-in
/// (then the largest bet allowed) when no other does.
fn menu_size(
    menu: &[Size],
    cfg: &theta_postflop::tree::TreeConfig,
    at: &Chips,
    t: f64,
) -> Option<Size> {
    let pct = at.pct(t);
    let nearest = |plays_it: &dyn Fn(&Size) -> bool| {
        menu.iter()
            .filter(|s| plays_it(s))
            .filter_map(|s| if let Size::Pct(m) = s { Some(*m) } else { None })
            .min_by(|x, y| (x - pct).abs().partial_cmp(&(y - pct).abs()).unwrap())
            .map(Size::Pct)
    };
    if cfg.caps.is_off() {
        return nearest(&|_| true);
    }
    let plays_it = |s: &Size| (at.under_caps(cfg, *s) - t).abs() < 2e-6;
    nearest(&plays_it)
        .or_else(|| menu.iter().copied().find(plays_it))
        .or_else(|| nearest(&|_| true))
}

/// The decision's slot and each action's menu size, when it is in `menus`.
fn classify(
    a: &ActionNode,
    st: &St,
    cfg: &theta_postflop::tree::TreeConfig,
    menus: &BTreeMap<Slot, Vec<Size>>,
) -> Option<(Slot, Vec<Option<Size>>, f64)> {
    let street = a.board.len().checked_sub(3)?;
    let p = a.player;
    let o = 1 - p;
    let facing = a.actions.iter().any(|x| matches!(x, Action::Fold));
    let kind = if facing {
        if st.bets != 1 {
            return None;
        }
        Kind::Raise
    } else if p == 0 && st.prev == Some(1) && st.bets == 0 {
        Kind::Donk
    } else {
        Kind::Bet
    };
    let slot = Slot {
        street,
        player: p,
        kind,
    };
    let menu = menus.get(&slot)?;
    let sb = [a.invested[0] - st.s0, a.invested[1] - st.s0];
    let all_in = cfg.eff_stack - st.s0;
    let at = Chips {
        mine: sb[p],
        theirs: sb[o],
        pot: cfg.pot + a.invested[0] + a.invested[1],
        all_in,
    };
    let allin_pct = at.pct(all_in);
    let sizes = a
        .actions
        .iter()
        .map(|x| match *x {
            Action::Bet(t) if t >= all_in - 1e-6 => Some(Size::AllIn),
            Action::Bet(t) => menu_size(menu, cfg, &at, t),
            _ => None,
        })
        .collect::<Vec<_>>();
    sizes
        .iter()
        .any(Option::is_some)
        .then_some((slot, sizes, allin_pct))
}

fn average(a: &ActionNode, n: usize) -> Vec<f32> {
    let k = a.actions.len();
    let mut out = vec![0f32; k * n];
    for h in 0..n {
        let sum: f32 = (0..k).map(|i| a.strat_sum[i * n + h].max(0.0)).sum();
        for i in 0..k {
            out[i * n + h] = if sum > 0.0 {
                a.strat_sum[i * n + h].max(0.0) / sum
            } else {
                1.0 / k as f32
            };
        }
    }
    out
}

/// Every decision of the slots in `menus` (depth first, built cards only: a mirrored card is read through its twin),
/// with the reach mass of both players and the chance of the cards. Nothing below the last focus street is walked.
fn collect(g: &Game, menus: &BTreeMap<Slot, Vec<Size>>) -> Vec<Seen> {
    let deepest = menus.keys().map(|s| s.street).max().unwrap_or(0) + 3;
    let mut out = vec![];
    let st = St {
        s0: 0.0,
        new_street: true,
        bets: 0,
        last: None,
        prev: None,
    };
    let reach = [g.t.weights[0].clone(), g.t.weights[1].clone()];
    walk_seen(g, &g.root, st, reach, 1.0, deepest, menus, &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn walk_seen(
    g: &Game,
    n: &Node,
    mut st: St,
    reach: [Vec<f32>; 2],
    chance: f64,
    deepest: usize,
    menus: &BTreeMap<Slot, Vec<Size>>,
    out: &mut Vec<Seen>,
) {
    match n {
        Node::Action(a) => {
            if a.board.len() > deepest {
                return;
            }
            if st.new_street {
                st.s0 = a.invested[0];
                st.new_street = false;
            }
            let p = a.player;
            let nh = g.t.hands[p].len();
            let avg = average(a, nh);
            if let Some((slot, sizes, allin_pct)) = classify(a, &st, &g.cfg, menus) {
                let w = chance
                    * reach[0].iter().map(|&x| x as f64).sum::<f64>()
                    * reach[1].iter().map(|&x| x as f64).sum::<f64>();
                out.push(Seen {
                    slot,
                    actions: a.actions.iter().copied().collect(),
                    sizes,
                    allin_pct,
                    passive: passive_action(&a.actions),
                    weight: w,
                    avg: avg.clone(),
                    reach: reach[p].clone(),
                });
            }
            for (i, (act, ch)) in a.actions.iter().zip(a.children.iter()).enumerate() {
                let mut r = reach.clone();
                for (h, x) in r[p].iter_mut().enumerate() {
                    *x *= avg[i * nh + h];
                }
                let mut s = st.clone();
                if matches!(act, Action::Bet(_)) {
                    s.bets += 1;
                    s.last = Some(p);
                }
                walk_seen(g, ch, s, r, chance, deepest, menus, out);
            }
        }
        Node::Chance(c) => {
            if c.board.len() >= deepest {
                return;
            }
            let st = St {
                s0: st.s0,
                new_street: true,
                bets: 0,
                last: None,
                prev: st.last,
            };
            for (i, ch) in c.built_children().iter().enumerate() {
                let twins = 1 + c.mirrors.iter().filter(|m| m.rep == i).count();
                walk_seen(
                    g,
                    ch,
                    st.clone(),
                    reach.clone(),
                    chance * c.weight * twins as f64,
                    deepest,
                    menus,
                    out,
                );
            }
        }
        _ => {}
    }
}

/// Writes `rows[i]` (an average strategy, action-major) into the strategy sums of the i-th decision `collect` found
/// (same walk, same order).
fn write_rows(g: &mut Game, menus: &BTreeMap<Slot, Vec<Size>>, rows: &[Option<Vec<f32>>]) {
    let deepest = menus.keys().map(|s| s.street).max().unwrap_or(0) + 3;
    let cfg = g.cfg.clone();
    let mut i = 0usize;
    let st = St {
        s0: 0.0,
        new_street: true,
        bets: 0,
        last: None,
        prev: None,
    };
    walk_write(&mut g.root, st, deepest, menus, &cfg, rows, &mut i);
}

fn walk_write(
    n: &mut Node,
    mut st: St,
    deepest: usize,
    menus: &BTreeMap<Slot, Vec<Size>>,
    cfg: &theta_postflop::tree::TreeConfig,
    rows: &[Option<Vec<f32>>],
    i: &mut usize,
) {
    match n {
        Node::Action(a) => {
            if a.board.len() > deepest {
                return;
            }
            if st.new_street {
                st.s0 = a.invested[0];
                st.new_street = false;
            }
            if classify(a, &st, cfg, menus).is_some() {
                if let Some(Some(row)) = rows.get(*i) {
                    a.strat_sum.copy_from_slice(row);
                }
                *i += 1;
            }
            let p = a.player;
            let acts: Vec<Action> = a.actions.iter().copied().collect();
            for (act, ch) in acts.iter().zip(a.children.iter_mut()) {
                let mut s = st.clone();
                if matches!(act, Action::Bet(_)) {
                    s.bets += 1;
                    s.last = Some(p);
                }
                walk_write(ch, s, deepest, menus, cfg, rows, i);
            }
        }
        Node::Chance(c) => {
            if c.board.len() >= deepest {
                return;
            }
            let st = St {
                s0: st.s0,
                new_street: true,
                bets: 0,
                last: None,
                prev: st.last,
            };
            for ch in c.built_children_mut().iter_mut() {
                walk_write(ch, st.clone(), deepest, menus, cfg, rows, i);
            }
        }
        _ => {}
    }
}

/// `seen`'s strategy with the sizes in `removed` taken out: each hand's share of a removed size goes to the nearest
/// kept size on the % scale (check or call where the decision keeps none).
/// The check (first to act) or the call (facing a bet) of a decision.
fn passive_action(actions: &[Action]) -> usize {
    actions
        .iter()
        .position(|a| matches!(a, Action::Check | Action::Call))
        .unwrap_or(0)
}

fn reduced_row(seen: &Seen, nh: usize, removed: &[Size]) -> Vec<f32> {
    let k = seen.sizes.len();
    let mut row = seen.avg.clone();
    let kept: Vec<usize> = (0..k)
        .filter(|&i| seen.sizes[i].is_some_and(|s| !removed.contains(&s)))
        .collect();
    let passive = seen.passive;
    for j in 0..k {
        let Some(s) = seen.sizes[j] else { continue };
        if !removed.contains(&s) {
            continue;
        }
        let x = scale(s, seen.allin_pct);
        let to = kept
            .iter()
            .copied()
            .min_by(|&a, &b| {
                let d = |i: usize| (scale(seen.sizes[i].unwrap(), seen.allin_pct) - x).abs();
                d(a).partial_cmp(&d(b)).unwrap()
            })
            .unwrap_or(passive);
        for h in 0..nh {
            row[to * nh + h] += row[j * nh + h];
            row[j * nh + h] = 0.0;
        }
    }
    row
}

/// How a slot's decisions split, as shares of them (each decision weighted by its chance and both players' reach, each
/// hand by its reach): the bet or raise sizes, and the rest (check, call, fold). Together they add up to 1.
#[derive(Clone, Debug, Default)]
struct Shares {
    /// Ascending, the all-in last.
    sizes: Vec<(Size, f64)>,
    rest: BTreeMap<&'static str, f64>,
}

impl Shares {
    /// Most aggressive first: the all-in, the sizes big to small, call or check, fold.
    fn split_json(&self, kind: Kind) -> Value {
        let sizes = self
            .sizes
            .iter()
            .rev()
            .map(|(s, u)| (label(kind, *s), r3(*u)));
        let rest = ["call", "check", "fold"]
            .iter()
            .filter_map(|k| Some((k.to_string(), r3(*self.rest.get(k)?))));
        Value::Object(sizes.chain(rest).collect())
    }
}

/// The [`Shares`] of every slot in `seen`. A slot whose player never gets there with a hand has none.
fn shares(seen: &[Seen]) -> BTreeMap<Slot, Shares> {
    /// The sums behind [`Shares`], before the division by `total`; sizes by name.
    #[derive(Default)]
    struct Sums {
        total: f64,
        sizes: BTreeMap<String, (Size, f64)>,
        rest: BTreeMap<&'static str, f64>,
    }
    let mut by: BTreeMap<Slot, Sums> = BTreeMap::new();
    for s in seen {
        let nh = s.reach.len();
        let mass: f64 = s.reach.iter().map(|&x| x as f64).sum();
        if mass <= 0.0 {
            continue;
        }
        let sums = by.entry(s.slot).or_default();
        sums.total += s.weight;
        for (a, size) in s.sizes.iter().enumerate() {
            let f: f64 = (0..nh)
                .map(|h| s.reach[h] as f64 * s.avg[a * nh + h] as f64)
                .sum::<f64>()
                / mass;
            let sum = match (size, s.actions[a]) {
                (Some(size), _) => {
                    &mut sums
                        .sizes
                        .entry(label(s.slot.kind, *size))
                        .or_insert((*size, 0.0))
                        .1
                }
                (None, Action::Check) => sums.rest.entry("check").or_default(),
                (None, Action::Call) => sums.rest.entry("call").or_default(),
                (None, _) => sums.rest.entry("fold").or_default(),
            };
            *sum += f * s.weight;
        }
    }
    by.into_iter()
        .filter(|(_, sums)| sums.total > 0.0)
        .map(|(slot, Sums { total, sizes, rest })| {
            let mut sizes: Vec<(Size, f64)> =
                sizes.into_values().map(|(s, u)| (s, u / total)).collect();
            sizes.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            (
                slot,
                Shares {
                    sizes,
                    rest: rest.into_iter().map(|(k, u)| (k, u / total)).collect(),
                },
            )
        })
        .collect()
}

/// The opponent's best-response value (chips per hand pair) against the current strategies.
fn br_value(g: &Game, o: usize) -> Result<f64, String> {
    let (ev, w) = g.node_hand_values("r:0", o, true)?;
    let s: f64 = ev
        .iter()
        .zip(&w)
        .filter(|(e, w)| **w > 0.0 && e.is_finite())
        .map(|(e, w)| e * w)
        .sum();
    Ok(s / g.pair_weight())
}

/// One slot's choice on a solved game.
struct Choice {
    kept: Vec<Size>,
    /// How the slot's decisions split; its sizes are the use of every menu size present.
    split: Shares,
    /// Sizes dropped in order with the slot's loss (chips) when dropped.
    dropped: Vec<(Size, f64, &'static str)>,
    /// The player's loss with every dropped size removed at once (chips).
    loss: f64,
}

fn choose(
    g: &mut Game,
    menus: &BTreeMap<Slot, Vec<Size>>,
    focus: &[Slot],
    max_of: impl Fn(Slot) -> usize,
    min_use: f64,
    allin_always: bool,
) -> Result<BTreeMap<Slot, Choice>, String> {
    let seen = collect(g, menus);
    let base_br = [br_value(g, 0)?, br_value(g, 1)?];
    let split = shares(&seen);
    let mut out = BTreeMap::new();
    for &slot in focus {
        let idx: Vec<usize> = (0..seen.len()).filter(|&i| seen[i].slot == slot).collect();
        if idx.is_empty() {
            continue;
        }
        let nh = g.t.hands[slot.player].len();
        let split = split.get(&slot).cloned().unwrap_or_default();
        let usage = split.sizes.clone();
        let max = max_of(slot);
        let mut kept: Vec<Size> = usage.iter().map(|u| u.0).collect();
        // With `allin_always` the all-in stays in every menu (GTO Wizard's trees): never dropped, not counted.
        let free = |s: &Size| allin_always && *s == Size::AllIn;
        let counted = |kept: &[Size]| kept.iter().filter(|s| !free(s)).count();
        let mut removed: Vec<Size> = vec![];
        let mut dropped = vec![];
        let o = 1 - slot.player;
        let measure = |g: &mut Game, removed: &[Size]| -> Result<f64, String> {
            check_cancel()?;
            let mut rows: Vec<Option<Vec<f32>>> = vec![None; seen.len()];
            for &i in &idx {
                rows[i] = Some(reduced_row(&seen[i], nh, removed));
            }
            write_rows(g, menus, &rows);
            let v = br_value(g, o);
            // Back to the solved strategy (its average, normalised: the same strategy for every reader).
            for &i in &idx {
                rows[i] = Some(seen[i].avg.clone());
            }
            write_rows(g, menus, &rows);
            Ok(v? - base_br[o])
        };
        // Barely used sizes first, least used first, while more than `max` remain.
        let mut by_use = usage.clone();
        by_use.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        for (s, u) in by_use {
            if counted(&kept) <= max || u >= min_use {
                break;
            }
            if free(&s) {
                continue;
            }
            kept.retain(|x| *x != s);
            removed.push(s);
            dropped.push((s, f64::NAN, "barely used"));
        }
        while counted(&kept) > max {
            let mut best: Option<(Size, f64)> = None;
            for &s in kept.iter().filter(|s| !free(s)) {
                let mut r = removed.clone();
                r.push(s);
                let loss = measure(g, &r)?;
                if best.is_none_or(|b| loss < b.1) {
                    best = Some((s, loss));
                }
            }
            let (s, loss) = best.unwrap();
            kept.retain(|x| *x != s);
            removed.push(s);
            dropped.push((s, loss, "least EV lost"));
        }
        let loss = if removed.is_empty() {
            0.0
        } else {
            measure(g, &removed)?
        };
        out.insert(
            slot,
            Choice {
                kept,
                split,
                dropped,
                loss,
            },
        );
    }
    Ok(out)
}

/// The spot's bets object with the focus streets' menus.
fn spot_with(base: &Value, menus: &BTreeMap<Slot, Vec<Size>>) -> Value {
    let mut spot = base.clone();
    let bets = spot
        .as_object_mut()
        .unwrap()
        .entry("bets")
        .or_insert(json!({}));
    if !bets.is_object() {
        *bets = json!({});
    }
    for (slot, m) in menus {
        let who = if slot.player == 0 { "oop" } else { "ip" };
        let street = STREET_NAMES[slot.street];
        if !bets[who].is_object() {
            bets[who] = json!({});
        }
        if !bets[who][street].is_object() {
            bets[who][street] = json!({});
        }
        let text = menu_text(m);
        match slot.kind {
            Kind::Bet => bets[who][street]["bet"] = json!(text),
            Kind::Donk => bets[who][street]["donk"] = json!(text),
            // The first raise from the menu, every later raise all-in.
            Kind::Raise => bets[who][street]["raise"] = json!(format!("{text} | {ALLIN}")),
        }
    }
    spot
}

/// A solve's figures (the tree itself is dropped as soon as its sizes are chosen: one big tree in memory at a time).
#[derive(Clone)]
struct Figures {
    ev: [f64; 2],
    exploitability_pct: f64,
    /// Its answer's `worst_gain` and `weaker_side`, with `exploitability_pct`.
    sides: Value,
    iterations: u64,
    /// `run.cfr_variant`: the averaging weight, where the solve names it.
    cfr_variant: Value,
    seconds: f64,
    nodes: f64,
    /// [`decisions_json`] of the solve.
    decisions: Value,
}

/// A solve, its figures and what bunching it used (`run.bunching`).
struct Solved {
    spot: Spot,
    fig: Figures,
    bunching: Value,
}

/// Ends the operation once it is cancelled: a solve cut short has no sizes to compare, so there is no result to return.
fn check_cancel() -> Result<(), String> {
    match control::current() {
        Some(c) if c.cancel.load(std::sync::atomic::Ordering::Relaxed) => {
            Err(theta_runtime::interrupt::STOPPED.into())
        }
        _ => Ok(()),
    }
}

/// Which solve of the run this is, for its progress reports.
#[derive(Clone, Copy)]
struct Step {
    /// The street and stage ("bets", "raises") whose sizes are being chosen; none for the last solve, with the chosen sizes.
    choosing: Option<(usize, &'static str)>,
    round: usize,
    rounds: usize,
    /// 1-based, of at most `steps` (rounds that agree early skip the rest of their stage's).
    step: usize,
    steps: usize,
}

/// How much of a solve is done, 0 to 1, never going back: the way its exploitability has come to the target on a log
/// scale (it falls about as a power of the iterations), or the share of the iteration cap where that is more. The cap
/// alone says little: most solves reach the target long before it.
struct SolveDone {
    accuracy: f64,
    /// The first exploitability reported, % of the pot.
    first: Option<f64>,
    done: f64,
}

impl SolveDone {
    fn after(&mut self, v: &Value) -> f64 {
        let capped = v["fraction"].as_f64().unwrap_or(0.0);
        let way = match v["exploitability_pct"].as_f64().filter(|x| *x > 0.0) {
            Some(x) if self.accuracy > 0.0 => {
                let first = *self.first.get_or_insert(x);
                if first > self.accuracy {
                    (first / x).ln() / (first / self.accuracy).ln()
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        self.done = self.done.max(capped).max(way).clamp(0.0, 1.0);
        self.done
    }
}

impl Step {
    fn name(&self) -> String {
        match self.choosing {
            Some((street, stage)) => {
                let s = STREET_NAMES[street];
                format!(
                    "{}{} {stage}, round {} of {}",
                    s[..1].to_uppercase(),
                    &s[1..],
                    self.round,
                    self.rounds
                )
            }
            None => "Chosen sizes".into(),
        }
    }

    /// `v` (a solver's progress report) with where the run is: `auto_sizing`, its `fraction` over the whole run.
    /// `inner`: how much of this step's solve is done.
    fn mark(&self, v: &Value, part: &str, inner: f64) -> Value {
        let mut v = v.clone();
        v["auto_sizing"] = json!({
            "street": self.choosing.map(|(s, _)| STREET_NAMES[s]), "stage": self.choosing.map_or("chosen", |(_, k)| k),
            "round": self.round, "rounds": self.rounds, "part": part, "step": self.step, "steps": self.steps,
            "fraction": r3((self.step as f64 - 1.0 + inner) / self.steps as f64),
        });
        v["status"] = json!(match v["status"].as_str().filter(|_| part == "solve") {
            Some(s) => format!("{}: {s}", self.name()),
            None => format!("{}: measuring the sizes", self.name()),
        });
        v
    }

    /// Runs `f`, a solve to `accuracy` % of the pot, with its progress reports marked with this step.
    fn under<R>(self, accuracy: f64, f: impl FnOnce() -> R) -> R {
        let Some(c) = control::current() else {
            return f();
        };
        let progress = c.progress.clone().map(|p| -> control::ProgressFn {
            let done = std::sync::Mutex::new(SolveDone {
                accuracy,
                first: None,
                done: 0.0,
            });
            std::sync::Arc::new(move |v: &Value| {
                let inner = done.lock().unwrap().after(v);
                p(&self.mark(v, "solve", inner))
            })
        });
        control::under(
            control::Control {
                cancel: c.cancel.clone(),
                progress,
            },
            f,
        )
    }

    /// Reports that the solve is done and its sizes are being measured.
    fn measuring(&self) {
        if let Some(p) = control::current().and_then(|c| c.progress) {
            p(&self.mark(
                &json!({"phase": "postflop", "building": false}),
                "measure",
                1.0,
            ));
        }
    }
}

/// How the solve plays its first decisions (`settle::DECISIONS`: the root, and IP's after a check): each player's EV
/// (bb and % of the pot), EQ and EQR there, and how often the player to act takes each action. All of it is
/// `postflop_node`'s reading of the same node ([`node_report`]); a player with no hands there has nulls.
fn decisions_json(
    spot: &mut Spot,
    menus: &BTreeMap<Slot, Vec<Size>>,
    bb: f64,
) -> Result<Value, String> {
    let street = crate::mode::board_cards(&spot.board) - 3;
    let root_pot = spot.pot;
    let cfg = spot.engine.with_game(|g| g.cfg.clone())?;
    let unit = cfg.pot / root_pot; // the engine's chips per chip of the spot
    let at = Chips {
        mine: 0.0,
        theirs: 0.0,
        pot: cfg.pot,
        all_in: cfg.eff_stack,
    };
    let mut out = vec![];
    for path in settled::tracked_decisions(spot, false) {
        let n = node_report(spot, &path, vec![], false)?;
        let player = usize::from(n["player"] == "IP");
        let menu = menus.get(&Slot {
            street,
            player,
            kind: Kind::Bet,
        });
        let actions: Vec<Value> = n["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                // A size by its menu name, as in `chosen` (b33 of 5.5 is 1.82 chips, 33.1 % of the pot).
                let size = match (a["allin"] == true, a["amount"].as_f64()) {
                    (true, _) => json!("allin"),
                    (_, Some(t)) if a["action"] == "bet" => menu.and_then(|m| menu_size(m, &cfg, &at, t * unit)).map_or_else(|| a["size"].clone(), |s| json!(label(Kind::Bet, s))),
                    _ => a["action"].clone(),
                };
                json!({"action": a["action"], "size": size, "amount_bb": a["amount"].as_f64().map(|x| r3(x / bb)), "frequency": a["frequency"].as_f64().map(r4)})
            })
            .collect();
        let values = |who: &str| {
            let v = &n["players"][who]["values"];
            let ev = v["ev"].as_f64();
            json!({"ev_bb": ev.map(|x| r3(x / bb)), "ev_pct_pot": ev.map(|x| r3(x / root_pot * 100.0)), "eq": v["eq"].as_f64().map(r4), "eqr": v["eqr"].as_f64().map(r4)})
        };
        out.push(json!({"path": path, "player": n["player"], "oop": values("oop"), "ip": values("ip"), "actions": actions}));
    }
    Ok(json!(out))
}

fn solve(
    base: &Value,
    menus: &BTreeMap<Slot, Vec<Size>>,
    bb: f64,
    step: Step,
) -> Result<Solved, String> {
    check_cancel()?;
    let t = Instant::now();
    let v = spot_with(base, menus);
    let a: SolveArgs = crate::parse(&v)?;
    let (mut spot, info) = step.under(a.accuracy.unwrap_or(0.0), || build_and_solve(&a, None))?;
    check_cancel()?;
    let seconds = t.elapsed().as_secs_f64();
    let decisions = decisions_json(&mut spot, menus, bb)?;
    check_cancel()?; // the reading takes seconds on a big flop
    let r = &spot.results;
    let fig = Figures {
        ev: r.ev,
        exploitability_pct: r.exploitability / spot.scale * 100.0,
        sides: results_json(&spot),
        iterations: spot.kept.iterations,
        cfr_variant: info["run"]["cfr_variant"].clone(),
        seconds,
        nodes: info["tree"]["nodes"].as_f64().unwrap_or(0.0),
        decisions,
    };
    Ok(Solved { spot, fig, bunching: info["run"]["bunching"].clone() })
}

/// The kept sizes and their neighbours in `menu`. A kept size that is not in it (the all-in a size over the stack plays)
/// stays too: without it the next round could have no bet at all.
fn with_neighbours(kept: &[Size], menu: &[Size]) -> Vec<Size> {
    let mut out: Vec<Size> = vec![];
    for (i, s) in menu.iter().enumerate() {
        let near = kept.contains(s)
            || menu.get(i + 1).is_some_and(|x| kept.contains(x))
            || (i > 0 && kept.contains(&menu[i - 1]));
        if near {
            out.push(*s);
        }
    }
    out.extend(kept.iter().filter(|k| !menu.contains(k)));
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

pub fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let started = Instant::now();
    let mut spot = a.spot.clone();
    crate::inputs::resolve_spot(&mut spot)?;
    let mut base = with_presets(&spot)?;
    let unpruned = base.is_object().then(|| weight::prune_as_run(&mut base)).flatten();
    let m = base.as_object_mut().ok_or("spot: an object")?;
    for k in ["equity", "table"] {
        if m.get(k).is_some_and(|v| !v.is_null()) {
            return Err(format!(
                "postflop_auto_sizing measures chip EV: spot.{k} is not supported yet"
            ));
        }
    }
    for k in [
        "handle",
        "save",
        "estimate_only",
        "mode",
        "low_memory",
        "algorithm",
        "runout_bets",
        "tree_preset",
    ] {
        m.remove(k);
    }
    // The measures read the f32 strategy sums.
    m.insert("storage".into(), json!("f32"));
    m.entry("chip_unit").or_insert(json!(0.01));
    if let Some(x) = a.accuracy {
        m.insert("accuracy".into(), json!(x));
    }
    if let Some(x) = a.accuracy_of {
        m.insert(Rule::KEY.into(), json!(x));
    }
    m.entry("accuracy").or_insert(json!(0.5));
    if let Some(x) = a.max_iterations {
        m.insert("max_iterations".into(), json!(x));
    }
    let board: String = m
        .get("board")
        .and_then(Value::as_str)
        .ok_or("spot: board")?
        .split_whitespace()
        .collect();
    let root_street = (board.len() / 2).clamp(3, 5) - 3;
    let pot = m.get("pot").and_then(Value::as_f64).ok_or("spot: pot")?;
    // (For the figures in bb.)
    let bb = super::blinds::Blinds::filled(m.get("small_blind").and_then(Value::as_f64), m.get("big_blind").and_then(Value::as_f64))?.big;
    let streets: Vec<usize> = match &a.streets {
        None => vec![root_street],
        Some(v) => street_list(v, "streets")?,
    };
    if let Some(&s) = streets.iter().find(|&&s| s < root_street) {
        return Err(format!(
            "streets: the {} is before the board's street",
            STREET_NAMES[s]
        ));
    }
    if streets.is_empty() {
        return Err("streets: none".into());
    }
    // The rich menus per street: the preset's (default "theta"), `bets` / `raises` over every street.
    let preset_name = a.preset.clone().unwrap_or_else(|| "theta".into());
    let pot_type = a.pot_type.clone().unwrap_or_else(|| "srp".into());
    let preset = preset_menus(&preset_name, &pot_type)?;
    let mut bet_m: Vec<Vec<Size>> = vec![];
    let mut lead_m: Vec<Vec<Size>> = vec![];
    let mut raise_m: Vec<Vec<Size>> = vec![];
    for (i, st) in preset.iter().enumerate() {
        let what = |k: &str| format!("preset {preset_name} {pot_type} {} {k}", STREET_NAMES[i]);
        bet_m.push(match &a.bets {
            Some(v) => parse_menu(v, "bets")?,
            None => parse_menu(&json!(st.bet), &what("bet"))?,
        });
        lead_m.push(match &a.bets {
            Some(v) => parse_menu(v, "bets")?,
            None => parse_menu(&json!(st.lead), &what("lead"))?,
        });
        raise_m.push(match &a.raises {
            Some(v) => parse_menu(v, "raises")?,
            None => parse_menu(&json!(st.raise), &what("raise"))?,
        });
    }
    let allin_always = match a.allin.as_deref() {
        None | Some("always") => true,
        Some("choose") => false,
        Some(x) => return Err(format!("allin: \"always\" or \"choose\", not {x:?}")),
    };
    for m in bet_m
        .iter_mut()
        .chain(lead_m.iter_mut())
        .chain(raise_m.iter_mut())
    {
        if allin_always && !m.contains(&Size::AllIn) {
            m.push(Size::AllIn);
        }
    }
    // Streets with one dynamic size per slot (GTO Wizard's rivers): default the river, or the preset's.
    let single: Vec<usize> = match &a.single {
        None => (0..3).filter(|&i| preset[i].single).collect(),
        Some(v) => street_list(v, "single")?,
    };
    let stage_raises = parse_menu(&json!(BET_STAGE_RAISES), "raises")?;
    let max_bets = a.max_bets.unwrap_or(2).clamp(1, 3);
    let max_raises = a.max_raises.unwrap_or(1).clamp(1, 3);
    let max_of = |s: Slot| {
        if single.contains(&s.street) {
            1
        } else if s.kind == Kind::Raise {
            max_raises
        } else {
            max_bets
        }
    };
    let rounds = a.rounds.unwrap_or(2).clamp(1, 5);
    let min_use = a.min_use.unwrap_or(0.002).max(0.0);
    let choose_raises = a.choose_raises.unwrap_or(true);

    // Menus of every focus slot: rich bets (and donks after the root street), stage raises.
    let mut picks: BTreeMap<Slot, Vec<Size>> = BTreeMap::new();
    let mut stages = vec![];
    let stage_names: &[&'static str] = if choose_raises {
        &["bets", "raises"]
    } else {
        &["bets"]
    };
    let steps = streets.len() * stage_names.len() * rounds + 1;
    for (si, &street) in streets.iter().enumerate() {
        for (ki, &stage) in stage_names.iter().enumerate() {
            let mut menus: BTreeMap<Slot, Vec<Size>> = picks.clone();
            let mut focus = vec![];
            for p in 0..2 {
                let bet = Slot {
                    street,
                    player: p,
                    kind: Kind::Bet,
                };
                let raise = Slot {
                    street,
                    player: p,
                    kind: Kind::Raise,
                };
                let donk = Slot {
                    street,
                    player: p,
                    kind: Kind::Donk,
                };
                let has_donk = p == 0 && street > root_street;
                if stage == "bets" {
                    menus.insert(bet, bet_m[street].clone());
                    focus.push(bet);
                    if has_donk {
                        menus.insert(donk, lead_m[street].clone());
                        focus.push(donk);
                    }
                    menus.insert(raise, stage_raises.clone());
                } else {
                    menus.insert(raise, raise_m[street].clone());
                    focus.push(raise);
                }
            }
            let rich_menus = menus.clone();
            let mut round_log = vec![];
            let mut rich: Option<Figures> = None;
            let mut prev: Option<BTreeMap<Slot, Vec<Size>>> = None;
            for round in 1..=rounds {
                let step = Step {
                    choosing: Some((street, stage)),
                    round,
                    rounds,
                    step: (si * stage_names.len() + ki) * rounds + round,
                    steps,
                };
                let solved = solve(&base, &menus, bb, step)?;
                step.measuring();
                let choice = solved.spot.engine.with_game(|g| {
                    g.sync_isomorphic();
                    choose(g, &menus, &focus, max_of, min_use, allin_always)
                })??;
                let chosen: BTreeMap<Slot, Vec<Size>> =
                    choice.iter().map(|(s, c)| (*s, c.kept.clone())).collect();
                round_log.push(round_json(
                    round,
                    &solved.fig,
                    &choice,
                    pot,
                    bb,
                    &menus,
                    &focus,
                ));
                let stable = prev.as_ref() == Some(&chosen);
                // The next round's tree: the kept sizes and their neighbours in the rich menu.
                let mut next = menus.clone();
                for (s, k) in &chosen {
                    next.insert(*s, with_neighbours(k, &rich_menus[s]));
                }
                if rich.is_none() {
                    rich = Some(solved.fig.clone());
                }
                drop(solved);
                prev = Some(chosen);
                // Two rounds agree, or the next round would solve the same tree again.
                if stable || next == menus {
                    break;
                }
                menus = next;
            }
            let chosen = prev.unwrap_or_default();
            for s in &focus {
                if let Some(k) = chosen.get(s) {
                    picks.insert(*s, k.clone());
                }
            }
            // Raises not chosen yet stay the stage menu in the next stage's tree.
            if stage == "bets" {
                for p in 0..2 {
                    picks.insert(
                        Slot {
                            street,
                            player: p,
                            kind: Kind::Raise,
                        },
                        stage_raises.clone(),
                    );
                }
            }
            stages.push((street, stage, rich.unwrap(), round_log));
        }
    }
    // The simplified tree.
    let simple = solve(
        &base,
        &picks,
        bb,
        Step {
            choosing: None,
            round: 1,
            rounds: 1,
            step: steps,
            steps,
        },
    )?;
    let mut stage_json = vec![];
    let mut text_rows = vec![];
    for (street, stage, rich, rounds) in &stages {
        let lost = [rich.ev[0] - simple.fig.ev[0], rich.ev[1] - simple.fig.ev[1]];
        stage_json.push(json!({
            "street": STREET_NAMES[*street], "stage": stage,
            "rich": solved_json(rich, pot, bb),
            "ev_lost": ev_lost_json(lost, pot, bb),
            "rounds": rounds,
        }));
        text_rows.push(format!(
            "{} {}: EV lost vs the rich tree OOP {:+.3}bb ({:+.2}% pot), IP {:+.3}bb ({:+.2}% pot); rich exploitability {:.2}% pot on average{}",
            STREET_NAMES[*street], stage, lost[0] / bb, lost[0] / pot * 100.0, lost[1] / bb, lost[1] / pot * 100.0, rich.exploitability_pct,
            crate::worst_gain::beside(&rich.sides, 2)
        ));
    }
    let chosen_json: Vec<Value> = picks
        .iter()
        .filter(|(s, _)| streets.contains(&s.street) && (choose_raises || s.kind != Kind::Raise))
        .map(|(s, k)| json!({"street": STREET_NAMES[s.street], "player": if s.player == 0 { "OOP" } else { "IP" }, "kind": format!("{:?}", s.kind).to_lowercase(),
                            "sizes": k.iter().map(|x| label(s.kind, *x)).collect::<Vec<_>>()}))
        .collect();
    // Use of the chosen sizes, and the whole split of their decisions, in the simplified solve.
    let split = simple.spot.engine.with_game(|g| {
        g.sync_isomorphic();
        shares(&collect(g, &picks))
    })?;
    let chosen_json: Vec<Value> = chosen_json
        .into_iter()
        .map(|mut c| {
            let slot = picks.keys().find(|s| {
                STREET_NAMES[s.street] == c["street"]
                    && (if s.player == 0 { "OOP" } else { "IP" }) == c["player"]
                    && format!("{:?}", s.kind).to_lowercase() == c["kind"]
            });
            if let Some((s, u)) = slot.and_then(|s| Some((s, split.get(s)?))) {
                let by_name: BTreeMap<String, f64> = u
                    .sizes
                    .iter()
                    .map(|(x, v)| (label(s.kind, *x), *v))
                    .collect();
                c["use"] = Value::Object(by_name.into_iter().map(|(k, v)| (k, r3(v))).collect());
                c["split"] = u.split_json(s.kind);
            }
            c
        })
        .collect();
    let first_rich = &stages[0].2;
    let lost = [
        first_rich.ev[0] - simple.fig.ev[0],
        first_rich.ev[1] - simple.fig.ev[1],
    ];
    let handle = register(a.handle.clone(), simple.spot);
    let simple_json = solved_json(&simple.fig, pot, bb);
    let total_s = started.elapsed().as_secs_f64();
    let mut json = json!({
        "chosen": chosen_json,
        "ev_lost": ev_lost_json(lost, pot, bb),
        "simplified": simple_json,
        "rich": solved_json(first_rich, pot, bb),
        "stages": stage_json,
        "handle": handle,
        "bunching": simple.bunching,
        "seconds": r3(total_s),
        "settings": {"preset": preset_name, "pot_type": pot_type,
                     "menus": streets.iter().map(|&s| json!({"street": STREET_NAMES[s],
                         "bets": bet_m[s].iter().map(|x| label(Kind::Bet, *x)).collect::<Vec<_>>(),
                         "leads": lead_m[s].iter().map(|x| label(Kind::Donk, *x)).collect::<Vec<_>>(),
                         "raises": raise_m[s].iter().map(|x| label(Kind::Raise, *x)).collect::<Vec<_>>(),
                         "single_size": single.contains(&s)})).collect::<Vec<_>>(),
                     "allin": if allin_always { "always" } else { "choose" }, "max_bets": max_bets, "max_raises": max_raises, "rounds": rounds,
                     "min_use": min_use, "bb": bb, "streets": streets.iter().map(|&s| STREET_NAMES[s]).collect::<Vec<_>>(), "bet_stage_raises": BET_STAGE_RAISES,
                     "reraises": "all-in only", "units": "chip EV"},
        "method": "Per slot (street, player, bet / donk / first raise): solve with the rich menu, drop sizes one at a time by the EV their player loses \
                   when the slot's decisions are nodelocked to the strategy without the size (its share moved to the nearest kept size) and the opponent \
                   best-responds; re-solve with the kept sizes and their neighbours until two rounds agree; bets first (raises r55 and all-in), then \
                   raises. ev_lost: EV in the first rich tree minus EV in the simplified tree, per player (positive = that player is worse off).",
    });
    let mut text = String::from("Auto sizing (chip EV)\n");
    if let Some(w) = unpruned {
        text.push_str(&format!("warning: {w}\n"));
        json["prune_warning"] = json!(w);
    }
    text.push_str("street  player  kind   sizes            use\n");
    for c in json["chosen"].as_array().unwrap() {
        let sizes: Vec<&str> = c["sizes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let use_txt: Vec<String> = c["use"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| format!("{k} {:.0}%", v.as_f64().unwrap_or(0.0) * 100.0))
                    .collect()
            })
            .unwrap_or_default();
        text.push_str(&format!(
            "{:<7} {:<7} {:<6} {:<16} {}\n",
            c["street"].as_str().unwrap_or(""),
            c["player"].as_str().unwrap_or(""),
            c["kind"].as_str().unwrap_or(""),
            sizes.join(" "),
            use_txt.join(", ")
        ));
    }
    text.push_str(&format!(
        "EV lost vs the rich tree: OOP {:+.3}bb ({:+.2}% pot), IP {:+.3}bb ({:+.2}% pot)\nexploitability on average: rich {:.2}% pot{}, simplified {:.2}% pot{}; {:.0} s; handle {}\n",
        lost[0] / bb, lost[0] / pot * 100.0, lost[1] / bb, lost[1] / pot * 100.0, first_rich.exploitability_pct, crate::worst_gain::beside(&first_rich.sides, 2),
        simple.fig.exploitability_pct, crate::worst_gain::beside(&simple.fig.sides, 2), total_s, json["handle"].as_str().unwrap_or("")
    ));
    for r in text_rows {
        text.push_str(&r);
        text.push('\n');
    }
    Ok(Output { json, text })
}

fn r3(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1000.0).round() / 1000.0)
    } else {
        Value::Null
    }
}

/// Shares and equities (0 to 1) to four decimals: hundredths of a percent.
fn r4(x: f64) -> Value {
    finite((x * 1e4).round() / 1e4)
}

fn ev_json(ev: [f64; 2], pot: f64, bb: f64) -> Value {
    json!({"oop_bb": r3(ev[0] / bb), "ip_bb": r3(ev[1] / bb), "oop_pct_pot": r3(ev[0] / pot * 100.0), "ip_pct_pot": r3(ev[1] / pot * 100.0)})
}

fn ev_lost_json(lost: [f64; 2], pot: f64, bb: f64) -> Value {
    json!({"oop_bb": r3(lost[0] / bb), "ip_bb": r3(lost[1] / bb), "oop_pct_pot": r3(lost[0] / pot * 100.0), "ip_pct_pot": r3(lost[1] / pot * 100.0)})
}

fn solved_json(s: &Figures, pot: f64, bb: f64) -> Value {
    let mut out = json!({"ev": ev_json(s.ev, pot, bb), "exploitability_pct": r3(s.exploitability_pct), "worst_gain": s.sides["worst_gain"], "weaker_side": s.sides["weaker_side"], "iterations": s.iterations, "seconds": r3(s.seconds), "nodes": s.nodes, "decisions": s.decisions});
    if !s.cfr_variant.is_null() {
        out["cfr_variant"] = s.cfr_variant.clone();
    }
    out
}

fn round_json(
    round: usize,
    s: &Figures,
    choice: &BTreeMap<Slot, Choice>,
    pot: f64,
    bb: f64,
    menus: &BTreeMap<Slot, Vec<Size>>,
    focus: &[Slot],
) -> Value {
    let slots: Vec<Value> = focus
        .iter()
        .filter_map(|slot| {
            let c = choice.get(slot)?;
            Some(json!({
                "slot": slot.name(),
                "menu": menus[slot].iter().map(|x| label(slot.kind, *x)).collect::<Vec<_>>(),
                "kept": c.kept.iter().map(|x| label(slot.kind, *x)).collect::<Vec<_>>(),
                "use": c.split.sizes.iter().map(|(x, u)| (label(slot.kind, *x), r3(*u))).collect::<Map<String, Value>>(),
                "split": c.split.split_json(slot.kind),
                "dropped": c.dropped.iter().map(|(x, l, why)| json!({"size": label(slot.kind, *x), "ev_lost_bb": r3(*l / bb), "ev_lost_pct_pot": r3(*l / pot * 100.0), "why": why})).collect::<Vec<_>>(),
                "nodelocked_loss_bb": r3(c.loss / bb),
                "nodelocked_loss_pct_pot": r3(c.loss / pot * 100.0),
            }))
        })
        .collect();
    json!({"round": round, "solve": solved_json(s, pot, bb), "slots": slots})
}

#[cfg(test)]
#[path = "auto_sizing_tests.rs"]
mod tests;
