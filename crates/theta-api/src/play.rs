//! Play vs theta's operations (`play_new`, `play_act`, `play_state`, `play_review`, `play_end`, `play_structures`): their
//! schemas here; rules, sessions, the bot and the views are theta-play's (docs/reference/play.md).

use crate::Output;
use serde_json::{json, Value};

fn out(r: Result<theta_play::Output, String>) -> Result<Output, String> {
    r.map(|o| Output { json: o.json, text: o.text })
}

pub fn play_new(args: &Value) -> Result<Output, String> {
    out(theta_play::play_new(args).map_err(String::from))
}

pub fn play_act(args: &Value) -> Result<Output, String> {
    out(theta_play::play_act(args).map_err(String::from))
}

pub fn play_state(args: &Value) -> Result<Output, String> {
    out(theta_play::play_state(args).map_err(String::from))
}

pub fn play_review(args: &Value) -> Result<Output, String> {
    out(theta_play::play_review(args).map_err(String::from))
}

pub fn play_end(args: &Value) -> Result<Output, String> {
    out(theta_play::play_end(args).map_err(String::from))
}

pub fn play_structures(args: &Value) -> Result<Output, String> {
    out(theta_play::play_structures(args).map_err(String::from))
}

pub fn structures_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": {}})
}

pub fn new_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "anyOf": [{"required": ["stack_bb", "ante"]}, {"required": ["tournament"]}], "properties": {
        "stack_bb": {"type": "number", "default": 100, "description": "Effective stack in big blinds, 10 to 200 (big blind = 200 chips)."},
        "ante": {"type": "string", "enum": ["none", "online", "live", "custom"], "description": "To be given, except with tournament (its levels say it). none: blinds 0.5/1bb only; online: 0.125bb from each player (0.25bb dead); live: a 1bb big-blind ante posted after the blind (1bb dead). Presets come out of the stack. custom: ante_bb, ante_type, ante_mode."},
        "ante_bb": {"type": "number", "description": "custom, to be given: ante per poster in big blinds (0 to 1)."},
        "ante_type": {"type": "string", "enum": ["none", "regular", "bb", "bb_blind_first", "bb_ante_first"], "description": "custom, to be given with an ante above 0: regular: both post; bb: the big blind posts one ante (BB ante) after the blind (also bb_blind_first); bb_ante_first: the BB ante before the blind. The order matters only when the big blind is short of blind + ante."},
        "ante_mode": {"type": "string", "enum": ["from_stack", "on_top"], "default": "from_stack", "description": "custom: from_stack: the ante comes out of stack_bb; on_top: it is added to it."},
        "time_ms": {"type": "integer", "default": 10000, "description": "theta's thinking budget per decision (100 to 10000 ms)."},
        "iterations": {"type": "integer", "description": "Fixed solver iterations per postflop solve instead of time: reproducible play."},
        "accuracy_of": theta_study::accuracy::schema(),
        "first_button": {"type": "string", "enum": ["human", "theta"], "default": "human"},
        "duplicate": {"type": "boolean", "default": false, "description": "Deal each deck twice with the cards swapped (lower variance)."},
        "seed": {"type": "integer", "description": "Random seed of the deals and theta's choices (default: from the clock)."},
        "resolve": {"type": "string", "enum": ["resolve", "refined", "unsafe"], "default": "resolve", "description": "How theta answers a bet size its solve does not have on the flop and river: safe re-solving with the resolve gadget (default), the same with the refinement, or re-solving the street with the size added (unsafe)."},
        "tournament": {"type": "object", "description": "Tournament mode: a heads-up freezeout. preset (turbo: 1,500 chips, 5-minute levels; hyper: 500 chips, 3-minute levels; live: 20,000 chips, 20-minute levels, BB ante), starting_stack (chips), levels [{sb, bb, ante, ante_type: none|regular|bb|bb_ante_first}] (each level says its ante, 0 for none, and above 0 its ante_type; bb: BB ante after the blind) or csv (sb,bb,ante,ante_type per line), level_minutes or level_hands, count_thinking (theta's thinking counts toward the clock; default true). Stacks then carry over between hands; the match ends when one player is out.",
            "properties": {"preset": {"type": "string", "enum": ["turbo", "hyper", "live"]}, "starting_stack": {"type": "integer"}, "levels": {"type": "array", "items": {"type": "object"}}, "csv": {"type": "string"}, "level_minutes": {"type": "number"}, "level_hands": {"type": "integer"}, "count_thinking": {"type": "boolean"}}},
        "stateless": {"type": "boolean", "default": false, "description": "Do not store the session on disk; return it as state (pass state to the next call)."}
    }})
}

pub fn session_schema(extra: Value) -> Value {
    let mut p = json!({
        "session": {"type": "string", "description": "Session id from play_new."},
        "state": {"type": "object", "description": "The whole session (stateless use): the state returned by the previous call."}
    });
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    json!({"type": "object", "additionalProperties": false, "properties": p})
}

pub fn act_schema() -> Value {
    session_schema(json!({
        "action": {"type": "string", "enum": ["fold", "check", "call", "bet", "raise", "allin", "deal", "pause", "resume"], "description": "deal starts the next hand; pause / resume stop and restart a tournament's clock (nothing can be played while paused)."},
        "to": {"type": "number", "description": "Bet or raise: the total for the street in chips."},
        "to_bb": {"type": "number", "description": "The same in big blinds."},
        "auto": {"type": "string", "enum": ["theta", "call", "raise_pot", "odd_size"], "description": "Testing: play the human's move by a policy (theta's own strategy, always call/check, always raise the pot, bet sizes theta's trees lack) instead of action."}
    }))
}

pub fn review_schema() -> Value {
    session_schema(json!({"hand": {"type": "integer", "description": "Hand number; without it, the session's summary."}}))
}

pub fn end_schema() -> Value {
    session_schema(json!({"delete": {"type": "boolean", "default": false, "description": "Also remove the stored session file."}}))
}
