//! Badugi ranking, last-round solve, and heads-up Play. Kept out of lib.rs.

use crate::{badugi_quality, Operation, Output};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_cards::cards::Card;
use theta_draw::rules::Street;
use theta_draw::solve::blueprint::Shared;
use theta_draw::solve::spot::{Choice, Reached, Seat, Step};
use theta_draw::solve::table::TableStrategy;
use theta_draw::solve::tree::Act;
use theta_draw::solve::{draw_three, library, SolveError};
use theta_runtime::control;
use theta_runtime::err;
use theta_runtime::error::Error;

mod play;
mod tables;

use play::*;
use tables::*;

/// What an answer says of the cards of players who folded.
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
                          exact_off what a player could still win of the pot by playing otherwise, as a share of it. exact_by_net: draw 1 \
                          alone was solved, and exact_off is what the net says, which is itself wrong by some tenths of a percent. net_problem says why a net that lies there cannot be used. A solve that is \
                          stopped answers with the trained line and cancelled: true. yours, with hand: choices, each with the chance the strategy gives it, what it wins on average in chips (wins), how sure that is (wins_error, one standard error) and \
                          how sure its gap to the best choice is (error); known is false where the strategy hardly ever comes here with this hand, and then wins is rough; problem says why there are no choices, else null. unseen is the share of the range that \
                          training never brought here; its chances are all alike and mean nothing. bunching: none heads-up; \
                          at larger tables each folded range is held against each hand by itself.",
            input_schema: object(
                json!({
                    "line": {"type": "array", "items": {"type": "string"}, "default": [], "description": "Actions from the deal on: fold, check, call, bet, raise, and \"draw N\" with the number of cards (\"draw 0\" stands pat), e.g. [\"raise\", \"call\", \"draw 1\", \"draw 0\"]. Heads-up the button acts first before the first draw, the big blind first after it."},
                    "exact": {"type": "boolean", "default": false, "description": "Solve draw 1 with the net, the rest of the hand from draw 2 on, and the betting after draw 3 once more hand by hand, for the two ranges the line brings there, in some seconds to a minute, in place of the trained answer. Only where exact_possible; elsewhere the trained answer comes back and exact_off is null."},
                    "exact_target_pct": {"type": "number", "minimum": 0.02, "maximum": 5, "default": 0.2, "description": "With exact: solve until neither player could win more than this much of the pot by playing otherwise, in percent. Smaller takes longer."},
                    "values": {"type": "boolean", "default": false, "description": "Say too what each choice wins from here on, in chips on average, if both play on by this strategy: values of each of hands, in the order of choices, folding 0. null for a draw those hands do not make. Only between two players after the first draw; elsewhere, and where draw 1 alone was solved (exact_by_net), values is empty. Draw 1 takes up to a minute, later rounds a second."},
                    "hand": {"type": "string", "description": "Four cards of the player to act, e.g. \"As2h3dKd\": yours then says what each of its choices wins in chips from here on, folding 0, with any number of players and in any round. It is played out 20000 times by the trained strategy, whatever exact says."},
                    "thrown": {"type": "string", "default": "", "description": "With hand: the cards this player threw in earlier draws, e.g. \"KdQs\", no more than it drew. Nobody else can hold or draw them. Left out: as if they were still about."},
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
                    "table": {"type": "string", "description": "The file's name in badugi_tables, e.g. \"3max-10bb.bin\"."},
                }),
                &["table"],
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
        r.largest_gain,
        NO_BUNCHING,
        r.actions
            .iter()
            .map(|(a, p)| format!("{a} {:.1}%", p * 100.0))
            .collect::<Vec<_>>()
            .join(" · ")
    );
    let mut out = Output {
        json: json!({
            "cards": r.cards,
            "name": r.name,
            "iterations": r.iterations,
            "exploitability": r.largest_gain,
            "off": r.largest_gain / r.pot,
            "pot": r.pot,
            "hands": r.hands,
            "bunching": NO_BUNCHING,
            "strategy": mix,
        }),
        text,
    };
    badugi_quality::of_a_solve(r.largest_gain / r.pot).put(&mut out.json, &mut out.text);
    Ok(out)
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
    hand: Option<String>,
    #[serde(default)]
    thrown: String,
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
        players,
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

fn badugi_study_op(args: BadugiStudyArgs) -> Result<Output, Error> {
    let line: Vec<Choice> = args
        .line
        .iter()
        .map(|text| parse_choice(text))
        .collect::<Result<_, _>>()?;
    let (table, tables, stacks) = table_asked(args.players, args.stack_bb)?;
    let quick = library::Table::usual(two());
    let target = args
        .exact_target_pct
        .map_or(draw_three::TARGET, |percent| percent / 100.0);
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
    let hand = args
        .hand
        .as_deref()
        .map(theta_cards::badugi::parse_hand)
        .transpose()?;
    let thrown = theta_cards::cards::parse_cards(&args.thrown)
        .ok_or_else(|| err!("thrown: could not read {}", args.thrown))?;
    if thrown != 0 && hand.is_none() {
        return Err(err!("thrown: goes with hand"));
    }
    if hand.is_some_and(|cards| thrown & theta_cards::cards::mask_of(&cards) != 0) {
        return Err(err!("thrown: a card cannot be in the hand too"));
    }
    let built_in = "the strategy built in has none; fetch the table";
    let mut yours = hand.map(|_| Yours::none(built_in));
    let mut trained = None;
    let (walked, passes, deep) = if let Some(strategy) = library::strategy(table)? {
        let net = library::net(&strategy).unwrap_or_else(|error| {
            problem = Some(error.to_string());
            None
        });
        exact_possible = library::can_solve(&strategy, net.as_deref(), &line);
        let solved = args
            .exact
            .then(|| library::exact(table, &strategy, net.as_ref(), &line, target, args.values));
        let walked = match solved.flatten() {
            // Nobody waits for it any more: what was trained is known without it.
            Some(Err(SolveError::Stopped)) => {
                stopped = true;
                strategy.line(&line)
            }
            Some(solved) => solved.map(|solved| {
                exact = Some((
                    solved.from,
                    strategy.until(&line, solved.from).map(<[_]>::len),
                    solved.off,
                    solved.by_net,
                ));
                solved.line
            }),
            None if args.values => match strategy.line_with_values(&line) {
                Err(SolveError::Stopped) => {
                    stopped = true;
                    strategy.line(&line)
                }
                line => line,
            },
            None => strategy.line(&line),
        };
        let told = (walked, strategy.passes(), strategy.spec().never_all_in());
        trained = Some(strategy);
        told
    } else if table == quick {
        let waiting = |status: String| {
            Ok(Output {
                json: json!({"ready": false, "status": status, "tables": tables}),
                text: status,
            })
        };
        let strategy =
            match theta_draw::solve::blueprint::shared(theta_draw::solve::blueprint::PLAY_STACK) {
                Shared::Ready(strategy) => strategy,
                Shared::Training { done, of } => {
                    return waiting(format!(
                        "The strategy is being trained: {:.0}% done.",
                        100.0 * done as f64 / of as f64
                    ))
                }
                Shared::Missing => return waiting("The strategy is being prepared.".into()),
                Shared::Failed(error) => {
                    return Err(err!("the strategy could not be trained: {error}"))
                }
            };
        (strategy.line(&line), strategy.passes(), false)
    } else {
        return Err(err!(
            "the strategy of {} on this computer cannot be read",
            table.file()
        ));
    };
    let walked = walked.map_err(|error| err!("line: {error}"))?;
    if let Reached::Decision(spot) = &walked.reached {
        let drew = walked.steps.iter().filter(|step| step.actor == spot.actor);
        let drew = drew.map(|step| match step.choices[step.took] {
            Choice::Draw(drawn) => u32::from(drawn),
            Choice::Bet(_) => 0,
        });
        let drew: u32 = drew.sum();
        if thrown.count_ones() > drew {
            return Err(err!("thrown: this player drew {drew} so far"));
        }
        // Last of all, when nothing is left to refuse: it takes a second or two.
        if let (Some(strategy), Some(hole)) = (&trained, hand) {
            match Yours::of(strategy, &line, hole, thrown) {
                Err(SolveError::Stopped) => {
                    stopped = true;
                    yours = Some(Yours::none("stopped"));
                }
                said => yours = Some(said.map_err(|error| err!("hand: {error}"))?),
            }
        }
    }
    // Above this many big blinds every stack is played alike.
    let deep_above = table.spec().most_bet() / BIG_BLIND;
    let each = if deep {
        format!("more than {deep_above} big blinds each")
    } else {
        format!("{} big blinds each", table.big_blinds)
    };
    let status = format!(
        "{}-max, {each}, limit 10/20, no ante. {passes} training passes.",
        args.players
    );
    let mut json = json!({
        "ready": true, "status": status, "line": args.line, "players": args.players, "tables": tables, "stack_bb": table.big_blinds, "stacks_bb": stacks, "deep_above_bb": deep_above, "passes": passes, "big_blind": BIG_BLIND,
        "exact_possible": exact_possible, "exact_off": exact.map(|solved| short(solved.2)), "exact_from": exact.map(|solved| solved.0.word()), "exact_after": exact.map(|solved| solved.1), "exact_by_net": exact.is_some_and(|solved| solved.3), "net_problem": problem, "yours": yours,
        "history": walked.steps.iter().map(|step| step_json(step, deep)).collect::<Vec<_>>(),
        "bunching": if args.players == two() { NO_BUNCHING } else { FOLDED_APART },
    });
    control::mark_stopped(&mut json, stopped);
    let words = |seats: &[Seat]| seats.iter().map(|seat| seat.word()).collect::<Vec<_>>();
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
        Reached::Decision(spot) => {
            let mix: Vec<f64> = (0..spot.choices.len())
                .map(|i| spot.rows.iter().map(|r| r.weight * r.chances[i]).sum())
                .collect();
            let hands: Vec<Value> = spot
                .rows
                .iter()
                .map(|r| {
                    let live: String = r
                        .live
                        .iter()
                        .map(|&rank| theta_cards::badugi::rank_char(rank))
                        .collect();
                    json!({"live": live, "weight": short(r.weight), "chances": shorts(&r.chances), "values": r.values.iter().map(|v| v.map(short)).collect::<Vec<_>>()})
                })
                .collect();
            let said: Vec<String> = spot
                .choices
                .iter()
                .zip(&mix)
                .map(|(c, m)| format!("{} {:.1}% of the time", choice_word(c), 100.0 * m))
                .collect();
            (
                joined([
                    json!({"over": false}),
                    at_table(
                        (spot.actor, spot.street),
                        &spot.choices,
                        spot.pot,
                        stack_shown(spot.stack, deep),
                    ),
                    json!({
                        "to_call": spot.to_call, "choices": choice_words(&spot.choices), "mix": shorts(&mix), "hands": hands, "unseen": short(spot.unseen),
                        "seats": words(&spot.players),
                    }),
                ]),
                format!(
                    "{} acts, {}, pot {}, {} to call: {}",
                    spot.actor.word(),
                    spot.street,
                    spot.pot,
                    spot.to_call,
                    said.join(", ")
                ),
            )
        }
    };
    let text = match &yours {
        Some(yours) => format!("{text}\n{}", yours.text()),
        None => text,
    };
    let mut out = Output {
        json: joined([json, rest]),
        text,
    };
    let unseen = match &walked.reached {
        Reached::Decision(spot) => spot.unseen,
        Reached::Over { .. } => 0.0,
    };
    let quality = match exact {
        Some((.., off, true)) => badugi_quality::by_the_net(off),
        Some((.., off, false)) => badugi_quality::of_a_solve(off),
        None => badugi_quality::of_training(unseen, exact_possible),
    };
    quality.put(&mut out.json, &mut out.text);
    Ok(out)
}

/// Times a hand is played out for its EVs.
const PLAYED_OUT: usize = 20_000;

/// What the choices of one hand win, by playing them out.
#[derive(Default, Serialize)]
struct Yours {
    known: bool,
    choices: Vec<ChoiceWins>,
    /// Why there are none.
    problem: Option<&'static str>,
}

#[derive(Serialize)]
struct ChoiceWins {
    choice: String,
    chance: f64,
    wins: f64,
    wins_error: f64,
    error: f64,
}

impl Yours {
    fn none(problem: &'static str) -> Yours {
        Yours {
            problem: Some(problem),
            ..Yours::default()
        }
    }

    /// For `hole` after `line`, with the cards it threw before.
    fn of(
        strategy: &TableStrategy,
        line: &[Choice],
        hole: [Card; 4],
        thrown: u64,
    ) -> Result<Yours, SolveError> {
        let tried = match strategy.tried(line, hole, thrown, None, PLAYED_OUT, 1) {
            Ok(tried) => tried,
            Err(SolveError::NotADecision) => return Ok(Yours::none("the hand is over")),
            Err(SolveError::NeverPlayed | SolveError::RangeEmpty | SolveError::NoSuchLine) => {
                return Ok(Yours::none(
                    "the strategy never gets here with these ranges",
                ))
            }
            Err(error) => return Err(error),
        };
        let choices = tried.choices.iter().map(|one| {
            let choice = match one.act {
                Act::Bet(bet) => Choice::Bet(bet),
                Act::Draw(thrown) => Choice::Draw(thrown.count_ones() as u8),
            };
            ChoiceWins {
                choice: choice_word(&choice),
                chance: short(one.chance),
                wins: short(one.wins),
                wins_error: short(one.wins_error),
                error: short(one.error),
            }
        });
        Ok(Yours {
            known: tried.known,
            choices: choices.collect(),
            problem: None,
        })
    }

    fn text(&self) -> String {
        if let Some(problem) = self.problem {
            return format!("no EV for this hand: {problem}");
        }
        let said = self.choices.iter().map(|one| {
            format!(
                "{} wins {:.2} (± {:.2})",
                one.choice, one.wins, one.wins_error
            )
        });
        let said = said.collect::<Vec<_>>().join(", ");
        format!("this hand, in chips: {said}")
    }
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

#[cfg(test)]
mod tests {
    #[test]
    fn every_operation_has_a_handler() {
        let names: Vec<_> = super::operations().iter().map(|o| o.name).collect();
        let handled: Vec<_> = super::HANDLERS.iter().map(|h| h.0).collect();
        assert_eq!(names, handled);
    }
}
