//! The catalog entries of Play vs theta's operations (kept out of lib.rs, the operation glue).

use crate::{play, Operation};

/// Play vs theta (play/): a human plays heads-up no-limit hold'em against theta.
pub(crate) fn operations() -> Vec<Operation> {
    vec![
        Operation {
            name: "play_new",
            description: "Play vs theta: start a heads-up no-limit hold'em session against theta (study and sparring; no \
                          site connectors, no live assistance). Settings: effective stack 10-200bb, ante (regular or BB, \
                          from the stack or on top), chip EV, theta's thinking time per decision (default 3 s) or fixed \
                          iterations, seed (reproducible deals); or tournament (a heads-up freezeout: presets turbo, \
                          hyper, live or your levels; stacks carry over, blinds rise by minutes or hands); resolve (safe \
                          re-solving of off-tree sizes, default). Deals hand 1 (theta acts first if it is its turn) and \
                          returns the table: cards, pot, stacks, legal actions with size presets, session stats, and the \
                          session id (or the whole state with stateless). docs/reference/play.md.",
            input_schema: play::new_schema(),
        },
        Operation {
            name: "play_act",
            description: "Play vs theta: your move (fold, check, call, bet/raise with to or to_bb = the street total, \
                          allin), deal (the next hand), or pause / resume (a tournament's clock). theta then answers until it is your turn: preflop from its \
                          solved blueprint (off-tree sizes mapped to the nearest), after the flop by re-solving the street \
                          with both ranges updated along the line (flop depth-limited, turn and river exact) and sampling \
                          its mixed strategy. Returns the table as play_new.",
            input_schema: play::act_schema(),
        },
        Operation {
            name: "play_state",
            description: "Play vs theta: the table and session stats of a session, without acting.",
            input_schema: play::session_schema(serde_json::json!({})),
        },
        Operation {
            name: "play_review",
            description: "Play vs theta: review a hand (each of your decisions: theta's strategy for your combo, the EV \
                          of every action from theta's solve at that node, your EV loss and a verdict; the range grid by \
                          class; theta's decisions; the hand history in PokerStars format) or, without hand, the session: \
                          bb/100 with a 95% interval, all-in-adjusted EV, total EV loss, biggest mistakes, theta's \
                          thinking times.",
            input_schema: play::review_schema(),
        },
        Operation {
            name: "play_end",
            description: "Play vs theta: end a session (final stats); delete removes its file.",
            input_schema: play::end_schema(),
        },
        Operation {
            name: "play_structures",
            description: "Play vs theta: the tournament presets (turbo, hyper, live) for a setup form: name, starting \
                          stack, level length and every level's blinds (sb, bb, ante, ante_type, the compact text \
                          100/200(200) and the stack in big blinds).",
            input_schema: play::structures_schema(),
        },
    ]
}
