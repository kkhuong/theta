//! The schema of the `postflop` argument: every setting of HRC's "Betting
//! Setup" page, tab "Postflop" (`PostflopSimpleConfig`, `PostflopGeneralConfig`),
//! with its type, the default of HRC's script and the page's validation rule.
//! `title` is the label HRC shows.

use serde_json::{json, Map, Value};

const POSTFLOP_SYNTAX: &str = "Postflop sizings, comma separated: \"75%\" of the pot; \"75g\" the geometric size closest \
     to 75% pot; \"2e\" the geometric size that gets all-in with 2 bets; \"3.0x\" times the most recent bet or raise; \
     \"5bb\" bet or raise to 5 big blinds; \"all-in\" or \"ai\"; \"-\" or \"none\" for no sizing.";

/// A `[2-way, multiway]` pair.
fn pair(items: Value, default: Value, title: &str, description: &str) -> Value {
    json!({
        "type": "array", "minItems": 2, "maxItems": 2, "items": items, "default": default,
        "title": title, "description": format!("{description} A pair [2-way, multiway]."),
    })
}

/// The settings both configurations have, after their own.
fn common(properties: &mut Map<String, Value>) {
    let donk = "HRC's \"Donk Bets\" choice is these two flags together: Always = allow_donk true; Limited = allow_donk \
                false and allow_donk_prev_aggression true (only players who bet or raised on an earlier street may \
                donk); Never = both false. A donk bet is a bet made before the last aggressor of the previous street \
                has acted on the current street.";
    properties.insert("postflop_allow_donk".into(), pair(json!({"type": "boolean"}), json!([false, false]), "Donk Bets: always", donk));
    properties.insert(
        "postflop_allow_donk_prev_aggression".into(),
        pair(json!({"type": "boolean"}), json!([true, true]), "Donk Bets: after own aggression", donk),
    );
    properties.insert(
        "postflop_add_allin_spr".into(),
        pair(
            json!({"type": "number"}),
            json!([5, 5]),
            "Add all-in SPR",
            "Adds all-in as a sizing if the stack-to-pot ratio is below the value. 0 disables it, a negative value always adds all-in.",
        ),
    );
    properties.insert(
        "postflop_max_bets_per_street".into(),
        pair(
            json!({"type": "integer", "minimum": -1}),
            json!([-1, -1]),
            "Bets per Street",
            "Maximum number of bets or raises on one street; once reached, players can only go all-in on that street. \
             -1 is no limit (HRC's empty field).",
        ),
    );
    properties.extend(super::caps::schema("postflop_", "after the flop"));
    properties.insert(
        "postflop_force_checkdown_after".into(),
        json!({
            "type": "array", "minItems": 9, "maxItems": 9,
            "items": {"type": "integer", "minimum": 0, "maximum": 3},
            "default": [3, 3, 2, 1, 0, 0, 0, 0, 0],
            "title": "Final Betting Round",
            "description": "One entry per pot size: 2-way, 3-way, .. 10-way pots (players already all-in do not count). \
                            The last street on which betting actions are generated: 0 Preflop, 1 Flop, 2 Turn, 3 River; \
                            all later streets are checked down. HRC offers the entries up to the smaller of max_active \
                            and the number of players."
        }),
    );
}

/// The `postflop` property of the `nash` schema (and of `add_branch`, `subtree_from`).
pub(crate) fn postflop_schema() -> Value {
    let percents = |default: Value, title: &str, description: &str| {
        pair(json!({"type": "array", "items": {"type": "number"}}), default, title, description)
    };
    let mut basic = Map::new();
    basic.insert("type".into(), json!({"const": "basic"}));
    basic.insert(
        "postflop_geo".into(),
        percents(
            json!([[66], [66]]),
            "Geo Size %",
            "Main geometric sizing(s) as % of pot, used for every postflop decision unless another setting gives sizes. \
             The solver picks a size close to it that gets the effective stacks all-in smoothly.",
        ),
    );
    for (key, title, what) in [
        ("postflop_add_flop_bet_pot", "Flop Sizing (Pot%): Bets", "Overrides the flop bet sizing; empty uses the geometric sizing."),
        ("postflop_add_flop_raise_pot", "Flop Sizing (Pot%): Raises", "Overrides the flop raise sizing; empty uses the geometric sizing."),
        ("postflop_add_flop_cbet_pot", "Flop Sizing (Pot%): C-Bets", "Overrides the sizing of flop continuation bets; empty uses the flop sizing."),
        ("postflop_add_flop_donk_pot", "Flop Sizing (Pot%): Donks", "Overrides the sizing of flop donk bets; empty uses the flop sizing."),
    ] {
        basic.insert(key.into(), percents(json!([[], []]), title, &format!("{what} Sizes as % of pot.")));
    }
    common(&mut basic);

    let mut general = Map::new();
    general.insert("type".into(), json!({"const": "general"}));
    let sizes = |default: Value, title: &str, description: String| pair(json!({"type": ["string", "null"]}), default, title, &description);
    let streets = ["Flop", "Turn", "River"];
    let kinds = ["Bet", "Raise", "Donk"];
    for (s, street) in streets.iter().enumerate() {
        for (k, kind) in kinds.iter().enumerate() {
            let key = format!("postflop_{}_{}", street.to_lowercase(), kind.to_lowercase());
            let (default, rule) = if s == 0 && k == 0 {
                (json!(["66%", "66%"]), "Required: a valid sizing (\"-\" for none).".to_string())
            } else if s > 0 {
                (json!([null, null]), format!("null or empty defaults to the {} {kind} setting.", streets[s - 1]))
            } else {
                (json!([null, null]), "null or empty defaults to the Flop Bet setting.".to_string())
            };
            general.insert(key, sizes(default, &format!("{street} {kind}"), format!("{rule} {POSTFLOP_SYNTAX}")));
        }
    }
    general.insert(
        "postflop_low_spr_threshold".into(),
        pair(
            json!({"type": "number", "minimum": 0}),
            json!([2.5, 2.5]),
            "Low SPR: SPR",
            "Spots with a stack-to-pot ratio up to this value use the low SPR sizes instead of the general ones; 0 \
             disables them. HRC recommends only geometric sizes and all-in there.",
        ),
    );
    general.insert(
        "postflop_low_spr_bet".into(),
        sizes(json!(["66g", "66g"]), "Low SPR: Bet", format!("Required: a valid sizing. {POSTFLOP_SYNTAX}")),
    );
    general.insert(
        "postflop_low_spr_raise".into(),
        sizes(json!([null, null]), "Low SPR: Raise", format!("null or empty defaults to the bets setting. {POSTFLOP_SYNTAX}")),
    );
    common(&mut general);

    json!({
        "description": "Monte Carlo engine only: betting after the flop. off (default): a hand that is not all-in \
                        is checked down (HRC's \"Off - Postflop is checked down\"). basic is HRC's \"Simple - Basic \
                        settings to control Postflop betting\", general its \"Advanced - Detailed settings to control \
                        Postflop betting\"; their settings carry the names of HRC's script variables in lower case, \
                        most of them a pair [2-way, multiway]. Which hands share a strategy after the flop is set \
                        by abstraction.",
        "default": {"type": "off"},
        "oneOf": [
            {"type": "object", "additionalProperties": false, "required": ["type"], "title": "Off", "properties": {"type": {"const": "off"}}},
            {"type": "object", "additionalProperties": false, "required": ["type"], "title": "Simple", "properties": basic},
            {"type": "object", "additionalProperties": false, "required": ["type"], "title": "Advanced", "properties": general},
            realization_schema(),
            leafnet_schema(),
        ]
    })
}

/// Gives `add_branch.tree` and `add_branch.postflop` of a schema the settings of
/// the `tree` and `postflop` arguments, under their own descriptions and
/// without a default (left out, the calculation's own rules are used).
pub(crate) fn fill_branch(schema: &mut Value) {
    for (name, full) in [("tree", super::tree_schema()), ("postflop", postflop_schema())] {
        let property = &mut schema["properties"]["add_branch"]["properties"][name];
        if property.is_object() {
            let description = property["description"].clone();
            *property = serde_json::json!({"description": description, "oneOf": full["oneOf"]});
        }
    }
}

/// The properties of the variant `kind` of a `oneOf` schema keyed by `type`.
pub(crate) fn variant<'a>(schema: &'a Value, kind: &str) -> Option<&'a Map<String, Value>> {
    schema["oneOf"].as_array()?.iter().find(|v| v["properties"]["type"]["const"] == kind)?["properties"].as_object()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The defaults the schema lists are the ones the arguments get: a
    /// request with every default spelled out builds the default rules.
    #[test]
    fn defaults_are_the_rules_defaults() {
        let schema = postflop_schema();
        for kind in ["basic", "general"] {
            let mut args = Map::new();
            for (key, property) in variant(&schema, kind).unwrap() {
                args.insert(key.clone(), if key == "type" { json!(kind) } else { property["default"].clone() });
            }
            let spelled: super::super::PostflopArgs = serde_json::from_value(Value::Object(args)).unwrap();
            let plain: super::super::PostflopArgs = serde_json::from_value(json!({"type": kind})).unwrap();
            assert_eq!(spelled.into_rules().unwrap(), plain.into_rules().unwrap(), "{kind}");
        }
    }
}

/// `postflop: {"type": "leafnet"}`: learned flop values (theta-preflop `realize::leafnet`).
fn leafnet_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["type"], "title": "Leaf net (learned flop values, experimental)",
        "description": "As realization, but each 2-way pot that sees a flop with chips behind is valued by theta's leaf net \
                        (a small neural net trained on theta's own exact single-flop solves of random spots; \
                        docs/reference/leafnet.md) instead of solves: instant, every 2-way end is valued; pots of three or \
                        more take the mean of the 2-way ends of their kind. Opt-in: the bucket model (basic) stays the default.",
        "properties": {
            "type": {"const": "leafnet"},
            "rounds": {"type": "integer", "minimum": 0, "default": 2, "description": "Times the tables are computed from the current preflop ranges."},
            "round_iterations": {"type": "integer", "minimum": 0, "description": "Deals sampled before each table computation (default: iterations)."},
            "cache_dir": {"type": "string", "description": "Where round tables are cached (\"\" for none)."},
            "nodelocks_in_rounds": {"type": "boolean", "default": super::realize::NODELOCKS_IN_ROUNDS_DEFAULT,
                                    "description": "With preflop nodelocks (locks, frequency_locks): put them on before the first round (after lock_after deals, then reset), so each flop is valued with the ranges of the nodelocked game. Off: the rounds play the game without the nodelocks, which go on for the final sampling only, so the flop values ignore them."},
            "average": {"type": "boolean", "default": false, "description": "Each round's table is the average of the rounds so far (round r weighted r)."},
            "three_way": {"type": "boolean", "default": false, "description": "Value the pots three players see the flop of with chips behind with the three-player leaf net (learned from exact three-way flop solves; chip EV only) instead of the mean of the 2-way ends of their kind. Experimental (docs/reference/leafnet.md, \"The three-player net\"; THETA_LEAFNET3 names the net file)."},
            "icm": {"type": "boolean", "description": "Left out: the net for the equity model, so under payouts (icm, satellite, mtt_icm, fgs, bounties) the tournament leaf net, and under chip EV or where prize money is linear in chips (two players without other tables, or one prize; no bounties or fgs) the chip net; the answer names it (leaf_net) and warns how far it is off. true: the tournament net (refused under chip EV). false: the chip net also under payouts, which it does not know (31 % of the pot's prize money off in satellites). The tournament net values the 2-way ends, trained on exact flop solves under tournament payoffs and fed each end's payoff pressure read off the model's value of the stacks after the hand (what winning or losing the stacks behind adds or costs against a pot share), instead of the chip net's values taken as shares of the pot's prize-money swing. Without a tournament net (THETA_LEAFNET_TOUR or a shipped one): the ICM net, plain ICM only. Experimental (docs/reference/leafnet.md, \"The tournament net\")."},
        }
    })
}

/// `postflop: {"type": "realization"}`: exact postflop values at the flop (theta-preflop `realize`).
fn realization_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["type"], "title": "Realization (exact postflop)",
        "description": "Monte Carlo engine, also with a tree script (its postflop functions are then not used): no \
                        betting after the flop in the tree; a pot that two players see the flop of with chips behind \
                        is valued by exact 2-way postflop solves (theta-postflop) on a weighted set of flops, with \
                        the ranges the preflop solution brings there. Each hand class gets its postflop EV minus its \
                        check-down EV (share of the pot); the solve runs again with these values, rounds times, then \
                        the final sampling. Pots of three or more players, and 2-way ends reached less often than min_frequency, take \
                        the mean table of the solved 2-way ends of the same kind (out of position or last to act, \
                        stack-to-pot class). Chip EV is exact; \
                        other equity models use the share of the pot in the model's units (linearised).",
        "properties": {
            "type": {"const": "realization"},
            "flops": {"type": "integer", "minimum": 1, "maximum": 44, "default": 8,
                      "description": "Flops per spot, drawn in proportion to their weight from the 44 flop classes of \
                                      theta's referee set (44: all of them, weighted)."},
            "rounds": {"type": "integer", "minimum": 0, "default": 2,
                       "description": "Times the tables are computed from the current preflop ranges (0: check-down)."},
            "round_iterations": {"type": "integer", "minimum": 0,
                                 "description": "Deals sampled before each table computation (default: iterations). \
                                                 The final sampling has iterations deals."},
            "bets": {"type": "object", "additionalProperties": false,
                     "description": "Bet tree of the postflop solves, both players: sizes in % of the pot.",
                     "properties": {
                         "flop": {"type": "array", "items": {"type": "number"}, "default": [33]},
                         "turn": {"type": "array", "items": {"type": "number"}, "default": [75]},
                         "river": {"type": "array", "items": {"type": "number"}, "default": [], "description": "Empty with allin: the river is check or all-in."},
                         "raise": {"type": "array", "items": {"type": "number"}, "default": [],
                                   "description": "% of the pot after calling; empty: all-in is the only raise."},
                         "donk": {"type": "array", "items": {"type": "number"}, "default": [],
                                  "description": "Leads of the player out of position into the previous street's aggressor \
                                                  (turn, river); empty: the street's bet sizes."},
                         "allin": {"type": "boolean", "default": true},
                         "cap": {"type": "integer", "minimum": 1, "default": 2, "description": "Bets and raises per street."}
                     }},
            "caps": {"type": "object", "additionalProperties": false, "properties": {
                "min_bet": {"type": ["number", "string"],
                            "description": "The smallest bet of the postflop solves, and the least a raise goes up by, in chips; a raise also goes up \
                                            by at least the last bet or raise (all-in for less stays allowed). Left out: one big blind, or none under \
                                            HRC's rules. Less than the big blind is refused. \"none\": neither, as every hand solved before 2026-12-30."}}},
            "target_pct": {"type": "number", "exclusiveMinimum": 0, "default": 2.0,
                           "description": "Each postflop solve stops at this exploitability (% of the pot) ..."},
            "accuracy_of": theta_study::accuracy::schema_of_flops(),
            "max_iterations": {"type": "integer", "minimum": 20, "default": 60, "description": "... or after this many iterations."},
            "min_frequency": {"type": "number", "minimum": 0, "default": 0.002,
                              "description": "Ends reached in fewer deals than this share are not solved: they take the \
                                              mean table of the solved ends with the same role (in or out of position) \
                                              and stack-to-pot class."},
            "floor": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.002,
                      "description": "Every combo enters the solved ranges with at least this weight, so that hands \
                                      that do not reach the end yet still get a postflop value."},
            "max_spots": {"type": "integer", "minimum": 0, "default": 16,
                          "description": "At most this many 2-way ends are solved per round, the most frequent; \
                                          the others take the mean table of their kind."},
            "damping": {"type": "number", "minimum": 0, "maximum": 0.95, "default": 0,
                        "description": "From the second round on, each end's table is (1 - damping) x the new one + damping x \
                                        the previous round's: damps swings between rounds."},
            "smooth": {"type": "number", "minimum": 0, "maximum": 1, "default": 0,
                       "description": "Shrinks each solved table toward a least-squares fit on hand features (equity \
                                       against the opponent's range, pair, suited, ranks, gap): 0 keeps the raw \
                                       per-class values, 1 only the fit. Removes the flop sample's per-class noise."},
            "average": {"type": "boolean", "default": false,
                        "description": "Each round's table is the average of all rounds' so far, round r weighted r \
                                        (fictitious play over the tables; overrides damping). Each round solves another \
                                        draw of flops, so the average covers more of the 44. The output reports each \
                                        round's change (convergence)."},
            "three_way": {"type": "boolean", "default": false,
                          "description": "Value the pots three players see the flop of with chips behind with the \
                                          three-player leaf net (learned from exact three-way flop solves; chip EV only) \
                                          instead of the mean of the 2-way ends of their kind. Experimental \
                                          (docs/reference/leafnet.md, \"The three-player net\"; THETA_LEAFNET3 names the net file)."},
            "tournament": {"type": "boolean", "default": false,
                           "description": "Under a tournament model (icm, mtt_icm, fgs, bounties): each flop solve pays its \
                                           terminals what the model says the stacks after the hand are worth (for FGS: \
                                           the value of the next hands from there), so the risk of busting or losing \
                                           stacks postflop costs prize money. Off: chip solves, their pot shares applied \
                                           as shares of the pot's prize-money swing. No effect under chip EV."},
            "nodelocks_in_rounds": {"type": "boolean", "default": super::realize::NODELOCKS_IN_ROUNDS_DEFAULT,
                                    "description": "With preflop nodelocks (locks, frequency_locks): put them on before the first round (after lock_after deals, then reset), so each flop is valued with the ranges of the nodelocked game. Off: the rounds play the game without the nodelocks, which go on for the final sampling only, so the flop values ignore them."},
            "cache_dir": {"type": "string",
                          "description": "Where the tables of each round are kept, keyed by the hand, tree, model and \
                                          these settings; a run with the same ones reads them instead of solving \
                                          (default realize in theta's cache directory, THETA_CACHE_DIR or the system's cache folder; \"\" for none)."}
        }
    })
}
