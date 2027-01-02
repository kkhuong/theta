//! Badugi ranking, last-round solve, and heads-up Play. Kept out of lib.rs.

use crate::{Operation, Output};
use serde::Deserialize;
use serde_json::{json, Value};
use theta_draw::rules::Street;
use theta_draw::solve::blueprint::Shared;
use theta_draw::solve::spot::{Choice, Reached, Seat, Step};
use theta_draw::solve::{draw_three, library, SolveError};
use theta_library::fetched;
use theta_runtime::control;
use theta_runtime::err;
use theta_runtime::error::Error;

/// Cards of folded players are not taken out of the deck by any solve here, and every answer says so.
const NO_BUNCHING: &str = "none";
const FOLDED_APART: &str = "each folded range against each hand by itself";

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn parse<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T, Error> {
    T::deserialize(args).map_err(|e| err!("invalid arguments: {e}"))
}

pub(crate) fn operations() -> Vec<Operation> {
    vec![
        Operation {
            name: "badugi_hand",
            description: "Rank a 4-card Badugi hand (WSOP: aces low, straights and flushes do not count). Returns the \
                          Badugi size, name, live cards and a strength key (larger is better).",
            input_schema: object(
                json!({"cards": {"type": "string", "description": "Four cards, e.g. \"As2h3d4c\"."}}),
                &["cards"],
            ),
        },
        Operation {
            name: "badugi_deal",
            description: "Deal one or two non-overlapping 4-card Badugi hands from a deck shuffled with seed.",
            input_schema: object(
                json!({
                    "seed": {"type": "integer", "description": "Shuffle seed. The same seed always deals the same cards."},
                    "hands": {"type": "integer", "minimum": 1, "maximum": 2, "default": 1, "description": "1 or 2 hands."},
                }),
                &["seed"],
            ),
        },
        Operation {
            name: "badugi_draw",
            description: "Replace named cards of a 4-card Badugi hand. Drawn cards come from the remaining deck, \
                          shuffled with seed. An empty discard stands pat. With other, a second hand draws too, from the same \
                          deck: no card is in both hands, and nobody draws a card either held.",
            input_schema: object(
                json!({
                    "cards": {"type": "string", "description": "Four cards, e.g. \"As2h3dKc\"."},
                    "discard": {"type": "string", "description": "Cards to throw, e.g. \"Kc\". Empty stands pat."},
                    "seed": {"type": "integer", "description": "Shuffle seed for the remaining deck."},
                    "other": {"type": "string", "description": "A second hand, whose cards are not in the deck. The answer has it as other."},
                    "other_discard": {"type": "string", "default": "", "description": "Cards the second hand throws."},
                }),
                &["cards", "discard", "seed"],
            ),
        },
        Operation {
            name: "badugi_showdown",
            description: "Compare two 4-card Badugi hands. Returns 1 if hero wins, -1 if villain wins, 0 on a split. \
                          The hands must not share a card.",
            input_schema: object(
                json!({
                    "hero": {"type": "string", "description": "Hero's four cards."},
                    "villain": {"type": "string", "description": "Villain's four cards."},
                }),
                &["hero", "villain"],
            ),
        },
        Operation {
            name: "badugi_solve_last_round",
            description: "Solve heads-up Badugi betting after the third draw with exact vector CFR on all 270,725 hands. \
                          Pot 8, bet 2, stacks 20. Both ranges are the hands reached after three draws from a random \
                          deal with no betting. Returns the average strategy of one hand at the first action, \
                          exploitability in chips, and bunching: none.",
            input_schema: object(
                json!({
                    "cards": {"type": "string", "description": "Four cards, e.g. \"As2h3d4c\"."},
                    "iterations": {"type": "integer", "default": 40, "description": "CFR iterations, 1 to 500. More is slower and tighter."},
                    "cap": {"type": "boolean", "default": true, "description": "Raise cap of one bet and four raises. Heads-up Play turns the cap off."},
                }),
                &["cards"],
            ),
        },
        Operation {
            name: "badugi_study",
            description: "One decision of a solved Badugi hand (blinds 5/10, limits 10/20, no ante, four bets a round, three \
                          draws), heads-up with 20 big blinds unless stack_bb says another stack, or with players for a larger table: who acts, the range that gets there, and what each hand does. hands has one \
                          entry for all hands with the same live cards (ranks, highest first), weakest first, with its share of \
                          the range (weight) and a chance for each of choices. The first use trains the strategy in the \
                          background for a few minutes to half an hour, depending on the computer, and keeps it; until then \
                          ready is false and status says how far it is. All else is only read: tables lists the table sizes this computer has, stacks_bb the stacks \
                          of this size in big blinds, everyone the same, and stack_bb is the one shown. Above deep_above_bb nobody can be all in, so every \
                          stack above it, equal or not, is the same game and has one strategy. \
                          seats are the players still in, in the order they act after a draw. \
                          history has each decision of line: who acted, pot and stack before it (null where nobody can be all in), \
                          choices, how often the whole range takes each (mix) and the one line took. When line ends the hand, over is \
                          true and there are no hands. exact_possible: two players are left after draw 2 or draw 3, or after draw 1 on a line that comes up less than 1 in 100 times where this computer has the \
                          net that values what follows (draw2.net beside the tables), so exact can solve \
                          the rest; exact_from is then the round it was solved from, exact_after how much of line comes before that, and \
                          exact_off what a perfect opponent would still win of the pot on average, as a share of it. exact_by_net: draw 1 \
                          alone was solved, and exact_off is what the net says, which is itself wrong by some tenths of a percent. net_problem says why a net that lies there cannot be used. A solve that is \
                          stopped answers with the trained line and cancelled: true. unseen is the share of the range that \
                          training never brought here; its chances are all alike and mean nothing. bunching: none heads-up; \
                          at larger tables each folded range is held against each hand by itself.",
            input_schema: object(
                json!({
                    "line": {"type": "array", "items": {"type": "string"}, "default": [], "description": "Actions from the deal on: fold, check, call, bet, raise, and \"draw N\" with the number of cards (\"draw 0\" stands pat), e.g. [\"raise\", \"call\", \"draw 1\", \"draw 0\"]. Heads-up the button acts first before the first draw, the big blind first after it."},
                    "exact": {"type": "boolean", "default": false, "description": "Solve draw 1 with the net, the rest of the hand from draw 2 on, and the betting after draw 3 once more hand by hand, for the two ranges the line brings there, in some seconds to a minute, in place of the trained answer. Only where exact_possible; elsewhere the trained answer comes back and exact_off is null."},
                    "exact_target_pct": {"type": "number", "minimum": 0.02, "maximum": 5, "default": 0.2, "description": "With exact: solve until a perfect opponent would win at most this much of the pot on average, in percent. Smaller takes longer."},
                    "values": {"type": "boolean", "default": false, "description": "Say too what each choice wins from here on, in chips on average, if both play on by this strategy: values of each of hands, in the order of choices, folding 0. null for a draw those hands do not make. Only between two players after the first draw; elsewhere, and where draw 1 alone was solved (exact_by_net), values is empty. Draw 1 takes up to a minute, later rounds a second."},
                    "players": {"type": "integer", "minimum": 2, "maximum": 8, "default": 2, "description": "Players dealt in: 2 for 2-max (heads-up), 3 for 3-max. How many are left in the pot is seats."},
                    "stack_bb": {"type": "integer", "minimum": 1, "description": "Stack of each player in big blinds: one of stacks_bb, or any above deep_above_bb where stacks_bb has one. Left out: 20 heads-up, deep at larger tables."},
                }),
                &[],
            ),
        },
        Operation {
            name: "badugi_tables",
            description: "The trained Badugi strategies there are to fetch, and which of them this computer has: files, each with players, \
                          stack_bb (null: deep), passes, bytes on disk, download_bytes, and here: yes, no, or other when a file of that name is another \
                          version. draw2.net is the net that solves draw 1 on rare lines. folder is where they are kept (null: nowhere, the cache is switched off).",
            input_schema: object(
                json!({
                    "online": {"type": "boolean", "default": true, "description": "Ask the web for the list. false: only what this computer has."},
                }),
                &[],
            ),
        },
        Operation {
            name: "badugi_table_get",
            description: "Fetch one of the files of badugi_tables. It goes on where it was broken off, is checked against the published sha256, and \
                          badugi_study and badugi_play_new have it from then on. Some hundred megabytes: run it as a job to see how far it is and to stop it.",
            input_schema: object(
                json!({
                    "file": {"type": "string", "description": "Its name in badugi_tables, e.g. \"3max-10bb.bin\"."},
                }),
                &["file"],
            ),
        },
        Operation {
            name: "badugi_play_new",
            description: "Start Badugi Play against bots: heads-up, or with players at a table whose trained strategy this computer has. \
                          At a table you begin on the button and move one seat on every hand; stacks, folded, seats, shown and drew have one entry a seat. \
                          Heads-up with the quick or blueprint bot you keep seat 0 and have the button on the first hand. Stacks 200, blinds 5/10, limits 10/20, raise cap off. The bot solves each betting round from \
                          both ranges, which follow the bets and draw counts. The last round is exact CFR. Earlier \
                          rounds are approximate: they end in expected showdown value. Draws maximise that value, so \
                          the bot never snows. With bot \"blueprint\" earlier bets and draws come from a sampled \
                          full-hand solve instead. bunching: none.",
            input_schema: object(
                json!({
                    "seed": {"type": "integer", "description": "Deal seed."},
                    "bot": {"type": "string", "enum": ["quick", "blueprint", "table"], "description": "table: every bot plays the trained strategy of this table throughout, the same badugi_study shows; the one for more than two players or another stack, and left out there. Left out otherwise: quick, one solve per betting round. blueprint: a solve of the whole hand at 200 chips with two draw choices per hand, then an exact last round. The first use trains it in the background for a few minutes to half an hour, depending on the computer, and caches it; until then the quick bot plays. bot_status in the answer says which is playing."},
                    "players": {"type": "integer", "minimum": 2, "maximum": 8, "default": 2, "description": "Players at the table, you among them. More than two need a trained file, as badugi_study does."},
                    "stack_bb": {"type": "integer", "minimum": 1, "description": "Stack of each player in big blinds, as in badugi_study. Left out: 20 heads-up, the table's usual one elsewhere."},
                }),
                &["seed"],
            ),
        },
        Operation {
            name: "badugi_play_act",
            description: "Badugi Play: fold, check, call, bet or raise. The bot then acts until it is your turn.",
            input_schema: object(
                json!({
                    "session": session_schema(),
                    "action": {"type": "string", "description": "fold, check, call, bet or raise."},
                }),
                &["session", "action"],
            ),
        },
        Operation {
            name: "badugi_play_draw",
            description: "Badugi Play: draw. discard lists the cards to throw, in any order. Empty stands pat.",
            input_schema: object(
                json!({
                    "session": session_schema(),
                    "discard": {"type": "string", "description": "Cards to throw, e.g. \"KcQh\". Empty stands pat."},
                }),
                &["session", "discard"],
            ),
        },
        Operation {
            name: "badugi_play_next",
            description: "Badugi Play: deal the next hand once this one is over. The button moves.",
            input_schema: object(json!({"session": session_schema()}), &["session"]),
        },
        Operation {
            name: "badugi_play_review",
            description: "Badugi Play: review your decisions in the hand just finished. Each has the solver's \
                          strategy, the value of every option in chips, the loss against the best option (0 for a good decision) and a verdict. \
                          source says what judged it: exact (last round), blueprint and table (played out many times, with the error), \
                          check-down (approximate) or none. rough: the strategy never comes to that decision with this hand, so its values there are rough, mostly too low. total_loss adds up the judged decisions; not_judged says how many it leaves out.",
            input_schema: object(json!({"session": session_schema()}), &["session"]),
        },
        Operation {
            name: "badugi_play_state",
            description: "Badugi Play: the current table, without acting.",
            input_schema: object(json!({"session": session_schema()}), &["session"]),
        },
    ]
}

fn run<T: serde::de::DeserializeOwned>(
    args: &Value,
    f: fn(T) -> Result<Output, Error>,
) -> Result<Output, Error> {
    parse(args).and_then(f)
}

type Handler = fn(&Value) -> Result<Output, Error>;

const HANDLERS: [(&str, Handler); 14] = [
    ("badugi_hand", |a| run(a, badugi_hand_op)),
    ("badugi_deal", |a| run(a, badugi_deal_op)),
    ("badugi_draw", |a| run(a, badugi_draw_op)),
    ("badugi_showdown", |a| run(a, badugi_showdown_op)),
    ("badugi_solve_last_round", |a| {
        run(a, badugi_solve_last_round_op)
    }),
    ("badugi_study", |a| run(a, badugi_study_op)),
    ("badugi_tables", |a| run(a, badugi_tables_op)),
    ("badugi_table_get", |a| run(a, badugi_table_get_op)),
    ("badugi_play_new", |a| run(a, badugi_play_new_op)),
    ("badugi_play_act", |a| run(a, badugi_play_act_op)),
    ("badugi_play_draw", |a| run(a, badugi_play_draw_op)),
    ("badugi_play_next", |a| run(a, badugi_play_next_op)),
    ("badugi_play_review", |a| run(a, badugi_play_review_op)),
    ("badugi_play_state", |a| run(a, badugi_play_state_op)),
];

pub(crate) fn call(name: &str, args: &Value) -> Option<Result<Output, String>> {
    let handler = HANDLERS.iter().find(|h| h.0 == name)?;
    Some(handler.1(args).map_err(String::from))
}

fn badugi_text(cards: [theta_cards::cards::Card; 4]) -> String {
    format!(
        "{}  {}",
        theta_cards::badugi::hand_text(cards),
        theta_cards::badugi::evaluate(cards).name()
    )
}

fn badugi_view(cards: [theta_cards::cards::Card; 4]) -> Value {
    let h = theta_cards::badugi::evaluate(cards);
    json!({
        "cards": theta_cards::badugi::hand_text(cards),
        "name": h.name(),
        "size": h.size,
        "pat": h.is_pat(),
        "key": h.key(),
        "live": theta_cards::badugi::masked_text(cards, h.live),
        "dead": theta_cards::badugi::masked_text(cards, (!h.live) & 0x0f),
        "ranks": &h.ranks[..h.size as usize],
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiHandArgs {
    cards: String,
}

fn badugi_hand_op(a: BadugiHandArgs) -> Result<Output, Error> {
    let cards = theta_cards::badugi::parse_hand(&a.cards)?;
    Ok(Output {
        json: badugi_view(cards),
        text: badugi_text(cards),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiDealArgs {
    seed: u64,
    #[serde(default = "one_hand")]
    hands: usize,
}

fn one_hand() -> usize {
    1
}

fn badugi_deal_op(a: BadugiDealArgs) -> Result<Output, Error> {
    let dealt = theta_cards::badugi::deal(a.seed, a.hands)?;
    let views: Vec<Value> = dealt.iter().copied().map(badugi_view).collect();
    let text = dealt
        .iter()
        .copied()
        .map(badugi_text)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Output {
        json: json!({"hands": views}),
        text,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiDrawArgs {
    cards: String,
    discard: String,
    seed: u64,
    other: Option<String>,
    #[serde(default)]
    other_discard: String,
}

fn badugi_draw_op(a: BadugiDrawArgs) -> Result<Output, Error> {
    let cards = theta_cards::badugi::parse_hand(&a.cards)?;
    let Some(other) = &a.other else {
        let next = theta_cards::badugi::draw(cards, &a.discard, a.seed)?;
        return Ok(Output {
            json: badugi_view(next),
            text: badugi_text(next),
        });
    };
    let other = theta_cards::badugi::parse_hand(other)?;
    let both = [(cards, &a.discard[..]), (other, &a.other_discard[..])];
    let [next, other] = theta_cards::badugi::draw_all(both, a.seed)?;
    Ok(Output {
        json: joined([badugi_view(next), json!({"other": badugi_view(other)})]),
        text: format!("{}\n{}", badugi_text(next), badugi_text(other)),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiShowdownArgs {
    hero: String,
    villain: String,
}

fn badugi_showdown_op(a: BadugiShowdownArgs) -> Result<Output, Error> {
    let hero = theta_cards::badugi::parse_hand(&a.hero)?;
    let villain = theta_cards::badugi::parse_hand(&a.villain)?;
    let winner = theta_cards::badugi::showdown(hero, villain)?;
    let text = match winner {
        1 => "hero wins".into(),
        -1 => "villain wins".into(),
        _ => "split".into(),
    };
    Ok(Output {
        json: json!({"winner": winner, "hero": badugi_view(hero), "villain": badugi_view(villain)}),
        text,
    })
}

/// The game an operation of Play is about.
fn session_schema() -> Value {
    json!({"type": "integer", "minimum": 1, "description": "Session id from badugi_play_new."})
}

fn play_view_json(session: u64, v: &theta_play::badugi::PlayView) -> Value {
    let hand = |x: &theta_play::badugi::HandView| json!({"cards": x.cards, "name": x.name, "size": x.size, "live": x.live});
    json!({
        "session": session,
        "hand_no": v.hand_no,
        "street": v.street.word(),
        "phase": v.phase.word(),
        "pot": v.pot,
        "stacks": v.stacks,
        "button": v.button,
        "human": v.human,
        "actor": v.actor,
        "hero": hand(&v.hero),
        "bot": v.shown.iter().flatten().next().filter(|_| v.seats.len() == 2).map(hand),
        "seats": v.seats.iter().map(|s| s.word()).collect::<Vec<_>>(),
        "folded": v.folded,
        "shown": v.shown.iter().map(|x| x.as_ref().map(hand)).collect::<Vec<_>>(),
        "legal": v.legal.iter().map(|a| a.word()).collect::<Vec<_>>(),
        "drawing": v.drawing,
        "draw_hint": v.draw_hint,
        "your_turn": v.your_turn,
        "draw_counts": v.draw_counts,
        "log": v.log,
        "last_iterations": v.last_iterations,
        "last_exploitability": v.last_exploitability,
        "last_pot": v.last_pot,
        "draws_done": v.draws_done,
        "drew": v.drew(),
        "last_off": v.last_exploitability.filter(|_| v.last_pot > 0.0).map(|x| x / v.last_pot),
        "bot_training": v.bot_training,
        "bunching": if v.seats.len() == 2 { NO_BUNCHING } else { FOLDED_APART },
        "cap": v.cap,
        "bot_kind": v.bot_kind.word(),
        "bot_status": v.bot_status,
    })
}

fn play_output(session: u64, v: theta_play::badugi::PlayView) -> Output {
    let text = format!(
        "hand {} · {} · {} · pot {} · you {} ({}) · {}",
        v.hand_no,
        v.street,
        v.phase,
        v.pot,
        v.hero.cards,
        v.hero.name,
        if v.your_turn { "your turn" } else { "waiting" }
    );
    Output {
        json: play_view_json(session, &v),
        text,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiSolveLastArgs {
    cards: String,
    #[serde(default = "forty")]
    iterations: usize,
    #[serde(default = "yes")]
    cap: bool,
}
fn forty() -> usize {
    40
}
fn yes() -> bool {
    true
}

fn badugi_solve_last_round_op(a: BadugiSolveLastArgs) -> Result<Output, Error> {
    let cards = theta_cards::badugi::parse_hand(&a.cards)?;
    let r = theta_draw::solve::last_round::solve_last_round_hand(cards, a.iterations, a.cap)
        .map_err(Error::from_cause)?;
    let mix: Vec<Value> = r
        .actions
        .iter()
        .map(|(act, p)| json!({"action": act.word(), "freq": p}))
        .collect();
    let text = format!(
        "{} {} · {} iterations · exploitability {:.4} · bunching: {}\n{}",
        r.cards,
        r.name,
        r.iterations,
        r.exploitability,
        NO_BUNCHING,
        r.actions
            .iter()
            .map(|(a, p)| format!("{a} {:.1}%", p * 100.0))
            .collect::<Vec<_>>()
            .join(" · ")
    );
    Ok(Output {
        json: json!({
            "cards": r.cards,
            "name": r.name,
            "iterations": r.iterations,
            "exploitability": r.exploitability,
            "off": r.exploitability / r.pot,
            "pot": r.pot,
            "hands": r.hands,
            "bunching": NO_BUNCHING,
            "strategy": mix,
        }),
        text,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiStudyArgs {
    #[serde(default)]
    line: Vec<String>,
    #[serde(default = "two")]
    players: usize,
    stack_bb: Option<u32>,
    #[serde(default)]
    exact: bool,
    exact_target_pct: Option<f64>,
    #[serde(default)]
    values: bool,
}

fn two() -> usize {
    2
}

const DRAW: &str = "draw ";

fn parse_choice(s: &str) -> Result<Choice, Error> {
    let cards = s
        .strip_prefix(DRAW)
        .map(|n| n.parse::<u8>().ok().filter(|n| *n <= 4));
    match (cards, theta_draw::rules::BetAction::parse(s)) {
        (Some(Some(n)), _) => Ok(Choice::Draw(n)),
        (None, Some(b)) => Ok(Choice::Bet(b)),
        _ => Err(err!("line: \"{s}\" is no action; fold, check, call, bet, raise, or \"draw N\" with 0 to 4 cards")),
    }
}

fn choice_word(c: &Choice) -> String {
    match c {
        Choice::Bet(b) => b.word().to_string(),
        Choice::Draw(n) => format!("{DRAW}{n}"),
    }
}

fn choice_words(choices: &[Choice]) -> Vec<String> {
    choices.iter().map(choice_word).collect()
}

/// The stakes of every strategy: blinds 5/10, limits 10/20.
const BIG_BLIND: u32 = 10;

/// How exact draws 2 and 3 may be asked for, as a share of the pot.
const TARGETS: std::ops::RangeInclusive<f64> = 0.0002..=0.05;

/// Places kept of a share or a chance: a millionth of a range is less than one hand.
fn short(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn shorts(x: &[f64]) -> Vec<f64> {
    x.iter().copied().map(short).collect()
}

/// The table meant by `players` and `stack_bb`, and what this computer has: for how many players, and which stacks for so many.
fn table_asked(
    players: usize,
    stack_bb: Option<u32>,
) -> Result<(library::Table, Vec<usize>, Vec<u32>), Error> {
    let usual = library::Table::usual(players);
    let mut known = library::tables();
    // Of two players there is always one: this computer trains a quick one if it has to.
    let quick = library::Table::usual(two());
    if !known.contains(&quick) {
        known.push(quick);
        known.sort_unstable_by_key(|t| (t.players, t.big_blinds));
    }
    let mut tables: Vec<usize> = known.iter().map(|t| t.players).collect();
    tables.dedup();
    let stacks: Vec<u32> = known
        .iter()
        .filter(|t| t.players == players)
        .map(|t| t.big_blinds)
        .collect();
    // Without a word about it the usual stack, or whatever there is.
    let asked = match (stack_bb, &stacks[..]) {
        (Some(x), _) => x,
        (None, all) if all.contains(&usual.big_blinds) => usual.big_blinds,
        (None, all) => all.first().copied().unwrap_or(usual.big_blinds),
    };
    let asked = library::Table {
        players: players,
        big_blinds: asked,
    };
    let Some(table) = library::played_like(asked, &known) else {
        return Err(if stacks.is_empty() {
            err!(
                "players: this computer has no strategy for {}; it has {tables:?}",
                players
            )
        } else {
            err!(
                "stack_bb: this computer has no strategy for {} big blinds at {}-max; it has {stacks:?}",
                asked.big_blinds,
                players
            )
        });
    };
    Ok((table, tables, stacks))
}

fn badugi_study_op(a: BadugiStudyArgs) -> Result<Output, Error> {
    let line: Vec<Choice> = a
        .line
        .iter()
        .map(|s| parse_choice(s))
        .collect::<Result<_, _>>()?;
    let (table, tables, stacks) = table_asked(a.players, a.stack_bb)?;
    let quick = library::Table::usual(two());
    let target = a.exact_target_pct.map_or(draw_three::TARGET, |x| x / 100.0);
    if !TARGETS.contains(&target) {
        return Err(err!(
            "exact_target_pct: {} to {}",
            100.0 * TARGETS.start(),
            100.0 * TARGETS.end()
        ));
    }
    // Between two players: whether the rest can be solved, and from where and how well it was.
    let (mut exact_possible, mut exact) = (false, None);
    let (mut stopped, mut problem) = (false, None);
    let (walked, passes, deep) = if let Some(b) =
        library::strategy(table).map_err(|e| err!("{e}"))?
    {
        let net = library::net(&b).unwrap_or_else(|e| {
            problem = Some(e);
            None
        });
        exact_possible = library::can_solve(&b, net.as_deref(), &line);
        let solved = a
            .exact
            .then(|| library::exact(table, &b, net.as_deref(), &line, target, a.values));
        let walked = match solved.flatten() {
            // Nobody waits for it any more: what was trained is known without it.
            Some(Err(SolveError::Stopped)) => {
                stopped = true;
                b.line(&line)
            }
            Some(solved) => solved.map(|x| {
                exact = Some((
                    x.from,
                    b.until(&line, x.from).map(<[_]>::len),
                    x.off,
                    x.by_net,
                ));
                x.line
            }),
            None if a.values => match b.line_with_values(&line) {
                Err(SolveError::Stopped) => {
                    stopped = true;
                    b.line(&line)
                }
                line => line,
            },
            None => b.line(&line),
        };
        (walked, b.passes(), b.spec().never_all_in())
    } else if table == quick {
        let waiting = |status: String| {
            Ok(Output {
                json: json!({"ready": false, "status": status, "tables": tables}),
                text: status,
            })
        };
        let b = match theta_draw::solve::blueprint::shared(theta_draw::solve::blueprint::PLAY_STACK)
        {
            Shared::Ready(b) => b,
            Shared::Training { done, of } => {
                return waiting(format!(
                    "The strategy is being trained: {:.0}% done.",
                    100.0 * done as f64 / of as f64
                ))
            }
            Shared::Missing => return waiting("The strategy is being prepared.".into()),
            Shared::Failed(e) => return Err(err!("the strategy could not be trained: {e}")),
        };
        (b.line(&line), b.passes(), false)
    } else {
        return Err(err!(
            "the strategy of {} on this computer cannot be read",
            table.file()
        ));
    };
    let walked = walked.map_err(|e| err!("line: {e}"))?;
    // Above this many big blinds every stack is played alike.
    let deep_above = table.spec().most_bet() / BIG_BLIND;
    let each = if deep {
        format!("more than {deep_above} big blinds each")
    } else {
        format!("{} big blinds each", table.big_blinds)
    };
    let status = format!(
        "{}-max, {each}, limit 10/20, no ante. {passes} training passes.",
        a.players
    );
    let mut json = json!({
        "ready": true, "status": status, "line": a.line, "players": a.players, "tables": tables, "stack_bb": table.big_blinds, "stacks_bb": stacks, "deep_above_bb": deep_above, "passes": passes, "big_blind": BIG_BLIND,
        "exact_possible": exact_possible, "exact_off": exact.map(|x| short(x.2)), "exact_from": exact.map(|x| x.0.word()), "exact_after": exact.map(|x| x.1), "exact_by_net": exact.is_some_and(|x| x.3), "net_problem": problem,
        "history": walked.steps.iter().map(|s| step_json(s, deep)).collect::<Vec<_>>(),
        "bunching": if a.players == two() { NO_BUNCHING } else { FOLDED_APART },
    });
    control::mark_stopped(&mut json, stopped);
    let words = |seats: &[Seat]| seats.iter().map(|s| s.word()).collect::<Vec<_>>();
    let (rest, text) = match &walked.reached {
        Reached::Over { pot, left } => (
            json!({"over": true, "pot": pot, "seats": words(left)}),
            match &left[..] {
                [one] => format!("the hand is over: {} takes the pot of {pot}", one.word()),
                _ => format!(
                    "the hand is over: {} show their hands for {pot}",
                    words(left).join(", ")
                ),
            },
        ),
        Reached::Decision(s) => {
            let mix: Vec<f64> = (0..s.choices.len())
                .map(|i| s.rows.iter().map(|r| r.weight * r.chances[i]).sum())
                .collect();
            let hands: Vec<Value> = s
                .rows
                .iter()
                .map(|r| {
                    let live: String = r
                        .live
                        .iter()
                        .map(|&x| theta_cards::badugi::rank_char(x))
                        .collect();
                    json!({"live": live, "weight": short(r.weight), "chances": shorts(&r.chances), "values": r.values.iter().map(|v| v.map(short)).collect::<Vec<_>>()})
                })
                .collect();
            let said: Vec<String> = s
                .choices
                .iter()
                .zip(&mix)
                .map(|(c, m)| format!("{} {:.1}% of the time", choice_word(c), 100.0 * m))
                .collect();
            (
                joined([
                    json!({"over": false}),
                    at_table(
                        (s.actor, s.street),
                        &s.choices,
                        s.pot,
                        stack_shown(s.stack, deep),
                    ),
                    json!({
                        "to_call": s.to_call, "choices": choice_words(&s.choices), "mix": shorts(&mix), "hands": hands, "unseen": short(s.unseen),
                        "seats": words(&s.players),
                    }),
                ]),
                format!(
                    "{} acts, {}, pot {}, {} to call: {}",
                    s.actor.word(),
                    s.street,
                    s.pot,
                    s.to_call,
                    said.join(", ")
                ),
            )
        }
    };
    Ok(Output {
        json: joined([json, rest]),
        text,
    })
}

fn drawing(choices: &[Choice]) -> bool {
    matches!(choices.first(), Some(Choice::Draw(_)))
}

/// Behind a stack that is never all in, its size means nothing.
fn stack_shown(stack: u32, deep: bool) -> Option<u32> {
    (!deep).then_some(stack)
}

/// Who decides in which round, whether it is a draw, and the chips in the pot and behind.
fn at_table(
    (actor, street): (Seat, Street),
    choices: &[Choice],
    pot: u32,
    stack: Option<u32>,
) -> Value {
    json!({"actor": actor.word(), "street": street.word(), "drawing": drawing(choices), "pot": pot, "stack": stack})
}

/// The fields of some objects in one, in order.
fn joined<const N: usize>(parts: [Value; N]) -> Value {
    let fields = parts.into_iter().filter_map(|x| match x {
        Value::Object(fields) => Some(fields),
        _ => None,
    });
    Value::Object(fields.flatten().collect())
}

/// A decision on the way to the one asked for.
fn step_json(s: &Step, deep: bool) -> Value {
    joined([
        at_table(
            (s.actor, s.street),
            &s.choices,
            s.pot,
            stack_shown(s.stack, deep),
        ),
        json!({"choices": choice_words(&s.choices), "mix": shorts(&s.mix), "took": choice_word(&s.choices[s.took])}),
    ])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiPlayNewArgs {
    seed: u64,
    #[serde(default)]
    bot: Option<Bot>,
    #[serde(default = "two")]
    players: usize,
    stack_bb: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Bot {
    Quick,
    Blueprint,
    Table,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiTablesArgs {
    #[serde(default = "yes")]
    online: bool,
}

fn tables_folder() -> Result<std::path::PathBuf, Error> {
    library::kept_in()
        .ok_or_else(|| err!("nothing is kept on this computer: the cache is switched off"))
}

fn badugi_tables_op(a: BadugiTablesArgs) -> Result<Output, Error> {
    let folder = library::kept_in();
    let size = |name: &str| {
        std::fs::metadata(folder.as_ref()?.join(name))
            .ok()
            .map(|m| m.len())
    };
    let mut files: Vec<Value> = Vec::new();
    if a.online {
        for f in fetched::list(fetched::BADUGI)?
            .iter()
            .filter(|f| library::reads(&f.file))
        {
            let here = match size(&f.file) {
                None => "no",
                Some(n) if n == f.bytes => "yes",
                Some(_) => "other",
            };
            files.push(json!({"file": f.file, "players": f.players, "stack_bb": f.stack_bb, "passes": f.passes, "bytes": f.bytes, "download_bytes": f.download_bytes, "here": here}));
        }
    }
    let listed = |name: &str| files.iter().any(|f| f["file"] == name);
    let own: Vec<Value> = library::tables()
        .iter()
        .filter(|t| !listed(&t.file()))
        .map(|t| json!({"file": t.file(), "players": t.players, "stack_bb": t.big_blinds, "passes": null, "bytes": size(&t.file()), "download_bytes": null, "here": "yes"}))
        .collect();
    files.extend(own);
    let text = files
        .iter()
        .map(|f| {
            format!(
                "{}: {}",
                f["file"].as_str().unwrap_or_default(),
                f["here"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Output {
        json: json!({"files": files, "folder": folder.as_ref().map(|f| f.display().to_string())}),
        text,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiTableGetArgs {
    file: String,
}

fn badugi_table_get_op(a: BadugiTableGetArgs) -> Result<Output, Error> {
    if !library::reads(&a.file) {
        return Err(err!("file: {} is no name of badugi_tables", a.file));
    }
    let folder = tables_folder()?;
    let all = fetched::list(fetched::BADUGI)?;
    let file = all.iter().find(|f| f.file == a.file);
    let file = file.ok_or_else(|| err!("file: {} is not published", a.file))?;
    let progress = control::current().and_then(|c| c.progress);
    let say = |there: u64| {
        if let Some(progress) = &progress {
            let mb = |x: u64| x / 1_000_000;
            let status = format!("{} of {} MB", mb(there), mb(file.download_bytes));
            progress(
                &json!({"status": status, "fraction": there as f64 / file.download_bytes.max(1) as f64}),
            );
        }
    };
    let got = fetched::fetch(fetched::BADUGI, file, &folder, &say, &control::cancelled)?;
    let mut json = json!({"file": a.file, "here": got.is_some()});
    control::mark_stopped(&mut json, got.is_none());
    let text = if got.is_some() {
        "is here"
    } else {
        "was stopped; what came stays for the next time"
    };
    Ok(Output {
        text: format!("{} {text}", a.file),
        json,
    })
}

fn badugi_play_new_op(a: BadugiPlayNewArgs) -> Result<Output, Error> {
    use theta_play::badugi::{Game, HuPlay, TablePlay};
    let usual = if a.players == two() && a.stack_bb.is_none() {
        Bot::Quick
    } else {
        Bot::Table
    };
    let game = match a.bot.unwrap_or(usual) {
        Bot::Table => {
            let (table, ..) = table_asked(a.players, a.stack_bb)?;
            let strategy = library::strategy(table).map_err(|e| err!("{e}"))?;
            let strategy = strategy.ok_or_else(|| {
                err!(
                    "this computer has no trained strategy for {} players with {} big blinds each ({}); badugi_study says which there are",
                    table.players,
                    table.big_blinds,
                    table.file()
                )
            })?;
            TablePlay::new(a.seed, strategy).map(Game::Table)
        }
        _ if a.players != two() || a.stack_bb.is_some() => {
            return Err(err!(
                "bot: quick and blueprint play heads-up with 20 big blinds; any other table has bot \"table\""
            ))
        }
        Bot::Quick => HuPlay::new(a.seed).map(Game::HeadsUp),
        Bot::Blueprint => HuPlay::with_blueprint(a.seed).map(Game::HeadsUp),
    }
    .map_err(Error::from_cause)?;
    let view = game.view();
    let id = theta_play::badugi::sessions::open(game);
    Ok(play_output(id, view))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiPlayActArgs {
    session: u64,
    action: String,
}

fn parse_play_bet(s: &str) -> Result<theta_draw::rules::BetAction, Error> {
    theta_draw::rules::BetAction::parse(s).ok_or_else(|| err!("unknown action {s}"))
}

fn with_play<T>(
    session: u64,
    f: impl FnOnce(&mut theta_play::badugi::Game) -> Result<T, theta_play::badugi::PlayError>,
) -> Result<T, Error> {
    theta_play::badugi::sessions::with(session, f).map_err(Error::from_cause)
}

fn badugi_play_act_op(a: BadugiPlayActArgs) -> Result<Output, Error> {
    let action = parse_play_bet(&a.action)?;
    let view = with_play(a.session, |g| {
        g.human_bet(action)?;
        Ok(g.view())
    })?;
    Ok(play_output(a.session, view))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiPlayDrawArgs {
    session: u64,
    discard: String,
}

fn badugi_play_draw_op(a: BadugiPlayDrawArgs) -> Result<Output, Error> {
    let view = with_play(a.session, |g| {
        g.human_discard(&a.discard)?;
        Ok(g.view())
    })?;
    Ok(play_output(a.session, view))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BadugiPlaySessionArgs {
    session: u64,
}

fn badugi_play_next_op(a: BadugiPlaySessionArgs) -> Result<Output, Error> {
    let view = with_play(a.session, |g| {
        g.deal_next()?;
        Ok(g.view())
    })?;
    Ok(play_output(a.session, view))
}

fn badugi_play_state_op(a: BadugiPlaySessionArgs) -> Result<Output, Error> {
    let view = with_play(a.session, |g| Ok(g.view()))?;
    Ok(play_output(a.session, view))
}

/// The chips lost in the decisions that could be judged, how many those are, and how many are left out of the sum.
fn added_up(r: &[theta_play::badugi::Reviewed]) -> (f64, usize, usize) {
    let losses: Vec<f64> = r.iter().filter_map(|x| x.loss).collect();
    (losses.iter().sum(), losses.len(), r.len() - losses.len())
}

fn badugi_play_review_op(a: BadugiPlaySessionArgs) -> Result<Output, Error> {
    let r = with_play(a.session, |g| g.review())?;
    let (total, judged, unjudged) = added_up(&r);
    let list: Vec<Value> = r
        .iter()
        .map(|x| {
            json!({
                "street": x.street.word(), "draw": x.draw, "cards": x.cards, "action": x.action, "source": x.source.word(),
                "loss": x.loss, "error": x.error, "verdict": x.verdict.word(), "rough": x.rough,
                "options": x.options.iter().map(|(a, f, v)| json!({"action": a, "freq": f, "value": v})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut text: Vec<String> = r
        .iter()
        .map(|x| {
            let loss = x
                .loss
                .map_or(String::new(), |l| format!(", loses {l:.2} chips"));
            let opts = x
                .options
                .iter()
                .map(|(a, f, v)| format!("{a} {:.0}% of the time ({v:+.2})", f * 100.0))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{} {} {}: {}{loss} [{}] {opts}",
                x.street, x.cards, x.action, x.verdict, x.source
            )
        })
        .collect();
    text.push(format!(
        "total loss {total:.2} chips in {judged} judged decisions, {unjudged} not judged"
    ));
    Ok(Output {
        json: json!({"decisions": list, "total_loss": total, "judged": judged, "not_judged": unjudged}),
        text: text.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_operation_has_a_handler() {
        let names: Vec<_> = super::operations().iter().map(|o| o.name).collect();
        let handled: Vec<_> = super::HANDLERS.iter().map(|h| h.0).collect();
        assert_eq!(names, handled);
    }

    #[test]
    fn a_review_says_how_many_decisions_its_sum_leaves_out() {
        use theta_play::badugi::{JudgedBy, Reviewed, Verdict};
        let one = |loss: Option<f64>| Reviewed {
            street: theta_draw::rules::Street::PreDraw,
            draw: false,
            cards: String::new(),
            action: String::new(),
            source: JudgedBy::Nothing,
            options: vec![],
            loss,
            error: 0.0,
            verdict: Verdict::NotJudged,
            rough: false,
        };
        let all = [one(Some(2.0)), one(None), one(Some(0.0)), one(Some(1.5))];
        assert_eq!(super::added_up(&all), (3.5, 3, 1));
        assert_eq!(super::added_up(&[one(None)]), (0.0, 0, 1));
    }
}
