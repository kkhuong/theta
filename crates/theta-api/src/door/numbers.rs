//! What every number of an operation may be, by its field's name: the one table. [`write`] puts the range into the schema where the field stands, and
//! the unit as its description where it has none. A field that means something of its own in one operation has its range written there, in that
//! operation's schema, and that one counts.

use super::schema::{kinds, Kind};
use serde_json::{json, Map, Value};

/// The numbers a field takes.
#[derive(Clone, Copy)]
enum Bounds {
    /// Any number: a gain, a seat that is counted from the end.
    Any,
    From(f64),
    Above(f64),
    Between(f64, f64),
    /// Above the first, up to the second.
    AboveUpTo(f64, f64),
}
use Bounds::{Above, AboveUpTo, Any, Between, From};

const SHARE: Bounds = Between(0.0, 1.0);
/// Nothing, or more.
const COUNT: Bounds = From(0.0);

/// The prizes, from first place down.
const PAYOUTS: &str = "payouts";
/// A satellite's prizes below its seats, from the first of them down.
const EXTRA: &str = "extra";

/// The fields' names, their range, their unit.
type Row = (&'static [&'static str], Bounds, &'static str);

const NUMBERS: &[Row] = &[
    // Chips and money.
    (&["pot"], Above(0.0), "Chips in the pot."),
    (&["big_blind"], COUNT, "The big blind, in chips."),
    (&["small_blind"], COUNT, "The small blind, in chips."),
    (&["ante"], COUNT, "The ante, in chips."),
    (&["stacks", "starting_stack", "average", "total_chips", "structure_chips"], Above(0.0), "Chips."),
    // (0: a player who is all-in already.)
    (&["stack", "table_stacks", "other_stacks", "others", "chips"], COUNT, "Chips."),
    (&["invested", "folded_invested"], COUNT, "Chips put in before the spot starts."),
    (&["to"], COUNT, "Chips."),
    (&["max_bet", "max_bet_total", "min_bet", "bet_increment", "round_to"], Above(0.0), "Chips."),
    (&["parts_of_a_chip"], From(1.0), "Parts of a chip."),
    (&["payouts", "extra", "prize_pool", "bounties", "bounty", "amount"], COUNT, "In the unit of the prizes."),
    (&["seat_value"], Above(0.0), "In the unit of the prizes."),
    (&["other_bounty"], COUNT, "The bounty of each player at the other tables, in the unit of the prizes."),
    (&["ante_bb"], SHARE, "Big blinds."),
    (&["to_bb", "depth_bb", "effective_bb", "max_effective_bb", "max_push_bb", "min_bb", "max_bb", "min_buyin", "max_buyin"], COUNT, "Big blinds."),
    (&["stack_bb"], Between(10.0, 200.0), "Big blinds."),
    // Rake and bounties.
    (&["fraction"], SHARE, "A share: 0.05 is 5 %."),
    (&["cap"], COUNT, "0 or more."),
    (&["abstraction"], From(1.0), "Groups of hands."),
    (&["factor", "progressive_factor"], COUNT, "A share: 0.5 is half."),
    (&["paid_share", "fill", "nut_equity", "min_use"], SHARE, "A share: 0.1 is 10 %."),
    // Bet sizes and the tree.
    (
        &[
            "bet", "raise", "donk", "flop", "turn", "river", "sizes", "postflop_geo", "postflop_add_flop_bet_pot", "postflop_add_flop_cbet_pot", "postflop_add_flop_donk_pot",
            "postflop_add_flop_raise_pot",
        ],
        COUNT,
        "% of the pot.",
    ),
    (&["preflop_add_allin_spr", "postflop_add_allin_spr"], Any, "A stack-to-pot ratio; negative: always."),
    (&["allin_threshold"], COUNT, "A bet that leaves less than this share of the pot behind is all-in."),
    (&["allin_commit"], COUNT, "A share of the chips a player has."),
    (&["max_raises_per_street"], COUNT, "Raises after the opening bet."),
    (&["max_active", "depth", "depth_3way", "detail_depth", "buckets"], COUNT, "0 or more."),
    // How long and how exact.
    (&["accuracy", "target_exploitability", "target"], COUNT, "% of the pot."),
    (&["target_ci"], Above(0.0), "HRC's convergence indicator, in chips."),
    (&["floor_pct"], AboveUpTo(0.0, 100.0), "% of the pot."),
    (&["iterations", "max_iterations", "min_iterations", "equilibrium_iterations", "until_iteration"], COUNT, "Iterations."),
    (&["check_every", "ci_interval"], COUNT, "Iterations between two looks at the accuracy."),
    (&["checks"], Between(2.0, 50.0), "Checks."),
    (&["smooth"], From(1.0), "Checks."),
    (&["span"], Between(0.0, 0.9), "A share of the iterations so far."),
    (&["band_pp"], COUNT, "Percentage points."),
    (&["sweep", "steps"], COUNT, "0 or more."),
    (&["trace"], COUNT, "Iterations."),
    (&["spike_grace"], COUNT, "A share of the iterations."),
    (&["mccfr_samples"], From(1.0), "Deals for each player in an iteration."),
    (&["time_ms"], COUNT, "Milliseconds."),
    (&["level_hands"], COUNT, "Hands."),
    (&["level_minutes"], COUNT, "Minutes."),
    (&["threads"], COUNT, "Threads; 0: THETA_THREADS, else every core."),
    (&["memory_mb", "memory_limit_mb"], COUNT, "MB."),
    (&["seed"], COUNT, "The same seed gives the same numbers."),
    // Places, people and lists.
    (
        &[
            "action", "node", "open", "selected", "equity_action", "equity_node", "response_action", "response_node", "player", "players", "seat", "players_min", "players_max", "min_players",
            "max_players", "hand", "id", "index", "limit", "lines", "max_postflop", "scope", "min_n", "first_hand",
        ],
        COUNT,
        "0 or more.",
    ),
    // Weights of hands.
    (&["combos", "strategy", "filled", "reach", "frequency"], COUNT, "How often: 1 is always."),
    (&["targets"], Between(-1.0, 1.0), "How often: 1 is always, -1 as it comes."),
    (
        &["edge", "ev", "evs", "incentives", "ranking", "mistake_percent", "warning_percent", "rng_state", "hero", "now", "time_offset", "tournament"],
        Any,
        "Any number.",
    ),
];

fn row(name: &str) -> Option<&'static Row> {
    NUMBERS.iter().find(|r| r.0.contains(&name))
}

impl Bounds {
    fn write(self, into: &mut Map<String, Value>) {
        let mut put = |name: &str, x: f64| {
            // (A whole number is written as one.)
            into.insert(name.into(), if x.fract() == 0.0 { json!(x as i64) } else { json!(x) });
        };
        match self {
            Any => {}
            From(low) => put("minimum", low),
            Above(low) => put("exclusiveMinimum", low),
            Between(low, high) => {
                put("minimum", low);
                put("maximum", high);
            }
            AboveUpTo(low, high) => {
                put("exclusiveMinimum", low);
                put("maximum", high);
            }
        }
    }
}

fn is_number(schema: &Value) -> bool {
    kinds(schema).iter().any(|k| matches!(k, Kind::Number | Kind::Integer))
}

/// Writes the table into an operation's schema.
pub(super) fn write(schema: &mut Value) {
    under("", schema);
}

/// `schema` belongs to the field `name`: to itself, to the entries of its list, or to one of its forms.
fn under(name: &str, schema: &mut Value) {
    let (number, list) = (is_number(schema), kinds(schema) == [Kind::Array]);
    let Some(s) = schema.as_object_mut() else { return };
    if number {
        let bounded = ["minimum", "exclusiveMinimum", "maximum", "exclusiveMaximum"].iter().any(|b| s.contains_key(*b));
        if let Some((_, range, _)) = row(name).filter(|_| !bounded) {
            range.write(s);
        }
    }
    if [PAYOUTS, EXTRA].contains(&name) && list {
        s.insert(super::PRIZES.into(), json!(true));
    }
    if name == PAYOUTS && list {
        s.entry("minItems").or_insert(json!(1));
    }
    for part in ["items", "additionalProperties"] {
        if let Some(of) = s.get_mut(part) {
            under(name, of);
        }
    }
    for forms in ["oneOf", "anyOf"] {
        for form in s.get_mut(forms).and_then(Value::as_array_mut).into_iter().flatten() {
            under(name, form);
        }
    }
    for (k, field) in s.get_mut("properties").and_then(Value::as_object_mut).into_iter().flatten() {
        under(k, field);
        let number = is_number(field);
        if let Some(f) = field.as_object_mut().filter(|f| number && !f.contains_key("description")) {
            if let Some((_, _, unit)) = row(k) {
                f.insert("description".into(), json!(unit));
            }
        }
    }
}

/// Whether the table has the field.
#[cfg(test)]
pub(super) fn knows(name: &str) -> bool {
    row(name).is_some()
}
