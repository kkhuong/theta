//! The JSON schemas of `nash` (with its tree arguments) and `load`.

use super::*;

pub(super) fn tree_schema() -> Value {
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

pub(super) fn nash_schema() -> Value {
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

pub(super) fn saved_schema() -> Value {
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
