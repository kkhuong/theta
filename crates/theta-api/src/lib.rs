//! Every operation of the calculator as a JSON-in, JSON-out function.
//!
//! The command line, the HTTP API, the MCP server and the GUI all go through
//! [`call`], so they cannot differ in what they compute. Amounts are in chips
//! here; the engine's integer hundredths stay inside.

#![recursion_limit = "256"]

use theta_preflop::{cards, equity, eval, hands, range};
use serde::Deserialize;
use serde_json::{json, Value};

mod archive;
mod bunching;
pub mod cache;
mod convert;
pub mod models;
mod study_host;
pub use theta_study::cash;
pub mod control;
mod gui;
use theta_study::gtow;
mod history;
mod library;
mod linestats;
mod mode;
mod nash;
pub mod play;
pub mod postflop;
use theta_study::spots::bunching as postflop_bunching;
mod review;
mod selfplay;
mod simslib;
pub mod reference;
mod tools;
mod tracker;
pub mod tune;
mod viewed;

pub use nash::live;
/// The flop solver theta-api gives theta-preflop's equity realization (`theta_preflop::realize`):
/// theta-postflop's `realize::solve_flop_evs`. For tools and tests that run realization themselves.
pub use nash::realize_solve_flop;

/// Result of an operation: the JSON value and a rendering for people.
#[derive(Debug, Clone)]
pub struct Output {
    pub json: Value,
    pub text: String,
}

impl From<theta_study::Output> for Output {
    fn from(o: theta_study::Output) -> Self {
        Output { json: o.json, text: o.text }
    }
}

impl From<Output> for theta_study::Output {
    fn from(o: Output) -> Self {
        theta_study::Output { json: o.json, text: o.text }
    }
}

/// Description of one operation, enough to list it as a tool.
pub struct Operation {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema of the arguments.
    pub input_schema: Value,
}

pub fn operations() -> Vec<Operation> {
    let object = |properties: Value, required: &[&str]| {
        json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
    };
    let mut list = vec![
        Operation {
            name: "range",
            description: "Parse a preflop range in HRC notation (e.g. \"22+, A2s+, KTo+, 76s:0.5\") and return its \
                          size, canonical notation and the frequency of each hand class. With fill, first bring it \
                          to a share of all hands by a ranking, as the slider and the percent field of HRC's range \
                          editor do (\"top 15%\": range \"\", fill 0.15).",
            input_schema: {
                let mut properties = json!({"range": {"type": "string"}});
                properties.as_object_mut().unwrap().extend(tools::fill_schema().as_object().unwrap().clone());
                object(properties, &["range"])
            },
        },
        Operation {
            name: "equity",
            description: "Preflop all-in equity of one range against another, or of three ranges (third), with \
                          card removal, as HRC's equity view computes it: each player's equity and how often each \
                          showdown outcome occurs. Set by_hand to also get the equity of every hero hand class.",
            input_schema: object(
                json!({
                    "hero": {"type": "string", "description": "Range in HRC notation."},
                    "villain": {"type": "string", "description": "Range in HRC notation."},
                    "third": {"type": "string", "description": "A third range: three-way equity (needs 3wh.dat)."},
                    "by_hand": {"type": "boolean", "default": false},
                }),
                &["hero", "villain"],
            ),
        },
        Operation {
            name: "icm",
            description: "Malmuth-Harville ICM equity of each stack for the given prizes.",
            input_schema: object(
                json!({
                    "stacks": {"type": "array", "items": {"type": "number"}, "description": "Stacks in chips (at most 20)."},
                    "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                }),
                &["stacks", "payouts"],
            ),
        },
        Operation {
            name: "eval",
            description: "Strength of a seven-card hand, 1 (worst) to 7462 (royal flush).",
            input_schema: object(
                json!({"cards": {"type": "string", "description": "Seven cards, e.g. \"AsKsQsJsTs2c3d\"."}}),
                &["cards"],
            ),
        },
        Operation {
            name: "nash",
            description: "Solve a hand for a Nash equilibrium. By default push or fold with the exact enumerated \
                          engine (HRC's basic calculation; at most three players per pot); tree gives raise, call \
                          and limp trees, engine \"monte_carlo\" any number of players per pot and, with postflop, \
                          betting after the flop (save writes the solved hand to a .hrcz file for load and the other \
                          operations on saved hands). Values final stacks by chip EV, ICM, FGS, MTT ICM or with \
                          bounties (equity). Returns each player's EV and the range for every decision.",
            input_schema: nash::schema(),
        },
        Operation {
            name: "convert",
            description: "Convert a saved hand between HRC's .hrcz and theta's .theta (by the output's extension). \
                          .theta holds the same settings, tree and numbers, zstd-compressed in chunks with an index, \
                          so it is smaller and a large hand opens without reading all of it; precision strategy16 \
                          keeps only each bucket's average strategy in 16 bits (for viewing). load and every \
                          operation that reads a save open both formats.",
            input_schema: convert::schema(),
        },
        Operation {
            name: "load",
            description: "Open a .hrcz file, HRC's save of a hand solved with the Monte Carlo engine, or the same in \
                          theta's .theta format: show its \
                          strategies, optionally sample more deals and save it again. A viewer save (.hrcv) is shown \
                          as HRC's viewer shows it (detail, display and export work for the decisions it has \
                          strategies for) and cannot be sampled or changed.",
            input_schema: nash::load_schema(),
        },
        Operation {
            name: "subtree_from",
            description: "HRC's \"Create Postflop Calculation\": take a decision after the flop of a saved hand \
                          (.hrcz) and a board, and solve the hand from that street on in more detail. Each player \
                          starts with the range that reaches the decision on that board in the saved hand; the \
                          actions before the street are kept. Returns the new calculation like nash with subtree, \
                          plus the ranges and start actions it used.",
            input_schema: nash::subtree_from_schema(),
        },
        Operation {
            name: "filter_by_edge",
            description: "\"Filter by Edge\" of HRC's range editor: from the per-hand EVs of an action (nash or load with \
                          detail [\"evs\"]), the range of the hands whose EV is at least an edge, and the limits of the \
                          dialog's slider.",
            input_schema: theta_study::rangeev::filter_schema(),
        },
        Operation {
            name: "ev_graph",
            description: "HRC's Quick Graph of a range: the hands in order of EV, each with the share of all hands up to it \
                          (x), its EV (y) and the cumulative EV of the hands so far, from the per-hand EVs of an action \
                          (nash or load with detail [\"evs\"]). hrc_shows is false where HRC's own view stays empty \
                          (no value above zero).",
            input_schema: theta_study::rangeev::graph_schema(),
        },
        Operation {
            name: "import_hands",
            description: "Read tournament hand histories (PokerStars, Full Tilt, PartyPoker, iPoker, Ongame, Cake, \
                          Merge, 888, Winamax, Bovada, Winning, PKR, GG, CoinPoker) as HRC's import does. Returns \
                          every hand with its players in action order, blinds, the hero's cards, the actions, and \
                          under \"nash\" the arguments to solve it with the nash operation (add an equity model; \
                          \"bounties\" are the players' bounties in a progressive knockout).",
            input_schema: history::schema(),
        },
        Operation {
            name: "structures",
            description: "List tournament structures: the ones HRC ships (\"builtin\": sit and go, multi-table and \
                          bounty payouts) or those of a structure library file. Each comes with its prizes from first \
                          place down, ready for the payouts of the nash and icm operations.",
            input_schema: library::structures_schema(),
        },
        Operation {
            name: "structure",
            description: "Check and normalise one tournament structure as HRC's structure dialog does: from a list of \
                          prizes, a built-in structure, HRC's JSON form or a SharkScope tournament. Returns the prizes \
                          per place, HRC's description and complaint if any, the JSON HRC stores, and under \"equity\" \
                          the equity model for the nash operation. Can add it to a library file.",
            input_schema: library::structure_schema(),
        },
        Operation {
            name: "saved_ranges",
            description: "List the named ranges of a ranges library file in HRC's format, and optionally add one.",
            input_schema: library::saved_ranges_schema(),
        },
        Operation {
            name: "review_hands",
            description: "Review the hero's push-or-fold decisions in imported tournament hands against Nash \
                          ranges, as HRC's Quick Analyze does: per hand the decision (push, call or overcall), \
                          the Nash range for it, whether the hero's hand is in it, and eq_diff, what his play \
                          gained over the alternative (negative: a mistake). ICM with optional knockout bounty.",
            input_schema: review::schema(),
        },
        Operation {
            name: "hand_histories",
            description: "Play hands from a solved Monte Carlo hand (.hrcz) and write them as PokerStars hand \
                          histories, as HRC's \"Create hand histories\" does: every player follows the solved \
                          strategy for the cards dealt. Returns the text, or writes a zip of text files.",
            input_schema: selfplay::schema(),
        },
        Operation {
            name: "pio_export",
            description: "HRC's \"Pio export\" of a saved Monte Carlo hand (.hrcz or a viewer save, .hrcv): for a pot with exactly two \
                          players and chips behind when the flop is dealt, the JSON file a postflop solver starts \
                          from: pot, stacks, each player's range per hand class, and the value of final stacks \
                          under the hand's equity model. For a hand of the enumerated engine use pio_export of nash.",
            input_schema: tools::pio_schema(),
        },
        Operation {
            name: "line_stats",
            description: "HRC's \"Line EV Sampling\" of a decision of a solved Monte Carlo hand (.hrcz): hands that reach \
                          the decision are dealt and played out by the solved strategies. Returns how often each action \
                          is taken, every player's result after it (mean, extremes, deviation), and statistics of the \
                          lines played: PFR, VPIP, WTSD, aggression, c-bet, fold to c-bet, check-raise, donk and probe \
                          frequencies per street, as HRC defines them.",
            input_schema: theta_study::linestats::schema(),
        },
        Operation {
            name: "line_stats_control",
            description: "Pauses, resumes or stops a running line_stats that was started with a session name: paused, it \
                          keeps everything sampled and shows it; resumed, it goes on adding hands (HRC's \"Pause Sampling\" \
                          and \"Resume Sampling\").",
            input_schema: theta_study::linestats::control_schema(),
        },
        Operation {
            name: "bunching",
            description: "The \"Bunching\" tab of HRC's node dialog, for a saved Monte Carlo hand (.hrcz): hands are dealt to \
                          the players of the line that leads to a preflop action and kept while each acts as the solved \
                          strategy does with the hand. Returns per action how many samples matched, and the cards left \
                          unknown by rank (average count, and how often at least k of a rank remain) next to a deck \
                          without bunching.",
            input_schema: bunching::schema(),
        },
        Operation {
            name: "bubble_factors",
            description: "HRC's bubble factors: for every pair of players, (equity before the hand - equity after losing \
                          an all-in against the other) / (equity after winning it - equity before the hand), under the \
                          hand's equity model (ICM, with bounties, MTT ICM; an FGS hand is valued with plain ICM). Takes \
                          stacks and equity as nash does, or the path of a saved hand.",
            input_schema: archive::bubble_schema(),
        },
        Operation {
            name: "json_export",
            description: "HRC's \"Export to JSON\" of a saved Monte Carlo hand (.hrcz) or a viewer save (.hrcv; for a hand \
                          of the enumerated engine use json_export of nash): settings.json, equity.json (unit \
                          conversions, equity before the hand, bubble factors) and one nodes/N.json per exported decision \
                          with, per hand, the weight it arrives with, the frequency of each action and the EV of each \
                          action. Scope and the node filter threshold are HRC's dialog's. Returns the files or writes a zip.",
            input_schema: archive::export_schema(),
        },
        Operation {
            name: "tracker_import",
            description: "HRC's import from a Hold'em Manager 2 or PokerTracker 4 database, without the database: \
                          returns the SQL query HRC sends for a filter and, given the rows that query returned, \
                          the hands as import_hands lists them. Not verified against a real tracker database.",
            input_schema: tracker::schema(),
        },
        Operation {
            name: "postflop_solve",
            description: "Solve a heads-up postflop spot exactly (theta's Pio-style DCFR engine): board (flop, turn or \
                          river), pot, effective stack, both ranges (Pio or HRC notation, with weights) and Pio-like bet \
                          sizes per street and player (% of the pot, raises % of the pot after calling, \"a\" all-in, donk \
                          bets, cap, all-in threshold). Iterates until exploitability is at most accuracy % of the pot or \
                          max_iterations. Returns the game value of each player (chips of the pot), exploitability, the \
                          root's strategy (actions, frequencies, EVs, a 13x13 grid) and a handle: postflop_node, \
                          postflop_lock, postflop_save and upi take it. The spot stays in memory until postflop_close.",
            input_schema: postflop::solve_schema(),
        },
        Operation {
            name: "postflop_node",
            description: "Any node of a solved postflop spot, by action line (\"check, bet 33, call, Ah, bet 75\") or Pio \
                          path (\"r:0:c:b33:c:Ah\"): who acts, pot, the actions with their frequency and EV, the 13x13 grid \
                          of the player to act (combos, strategy, EV, equity, EV of each action per hand class), both \
                          players' ranges, EVs and equities there; with hands, every hand. A chance node lists the cards \
                          that can come.",
            input_schema: postflop::node_schema(),
        },
        Operation {
            name: "postflop_lock",
            description: "Nodelock a decision of a solved postflop spot (Pio's set_strategy + lock_node / combo_lock_node): \
                          to its current strategy; to given frequencies for every hand, hand classes, single hands or all \
                          1326 hands; to a range per action; or to an overall frequency of one action, filled by EV as GTO \
                          Wizard does. partial nodelocks only the hands named; all_runouts the same line on every turn and \
                          river card (Pio's lock_line); earlier keeps earlier play as solved (none: the whole hand \
                          re-solves; line, player, or streets: Pio's lock_up_to). Or unlock it, unlock_all, undo the last \
                          edit (or one decision's: Pio's undo_edit), undo_all. Then solves again (a job reports \
                          progress), so the rest of the tree adapts, and returns the game values and the node before and \
                          after (compare).",
            input_schema: postflop::lock_schema(),
        },
        Operation {
            name: "postflop_locks",
            description: "The nodelocked decisions of an open postflop spot (by postflop_lock), as Pio paths, with who acts, \
                          the nodelocked mix, whole or partial and (combos) which hands (Pio's show_locked_combos); those kept \
                          as solved for earlier play (held); every nodelocked decision in the tree (in_tree); incentives.",
            input_schema: postflop::locks_schema(),
        },
        Operation {
            name: "postflop_incentives",
            description: "Per-action incentives at a decision of a postflop spot (Pio's set_incentives_node / _line, \
                          show_incentives, clear_incentives): a bonus per action added while solving only, never to the \
                          EVs reported. Without a line: the list.",
            input_schema: postflop::incentives_schema(),
        },
        Operation {
            name: "postflop_save",
            description: "Save a solved postflop spot as Pio's .cfr file (strategies stored in 16 bits) with its settings \
                          in <file>.theta.json.",
            input_schema: postflop::save_schema(),
        },
        Operation {
            name: "postflop_load",
            description: "Open a saved heads-up postflop tree (.theta or .cfr) for postflop_node and the others; with resolve, solve it again \
                          from its settings for the exact tree.",
            input_schema: postflop::load_schema(),
        },
        Operation {
            name: "postflop_close",
            description: "Free an open postflop spot (or \"all\"); \"\" lists the open ones.",
            input_schema: postflop::close_schema(),
        },
        Operation {
            name: "postflop_solve_multiway",
            description: "Solve a 3-way (up to 4-way) postflop spot with exact cards (theta's 3-player postflop mode, DCFR): side pots, \
                          rake, live bet caps (or a cash preset), chip EV or nash's equity models (ICM, MTT ICM, FGS, \
                          bounties), node locks, estimate_only first. Returns each player's EV and best-response gain \
                          and the first street's strategies. Multiplayer CFR has no equilibrium guarantee: the gains say \
                          how far from one it is.",
            input_schema: postflop::multiway_schema(),
        },
        Operation {
            name: "postflop_load_multiway",
            description: "Open a multiway game saved by postflop_solve_multiway (save: a .theta file of kind multiway): \
                          the game is rebuilt from the arguments in the file and its regrets, strategy sums and locks are \
                          put back (exact), then optionally solved further; returns the same report as the solve.",
            input_schema: postflop::multiway_load_schema(),
        },
        Operation {
            name: "gtow_range",
            description: "A range from GTO Wizard as theta's per-combo weights: its range text, a 1326-number combo array \
                          (GTO Wizard's order is theta's), or a player's range at a line of a saved kk/1 tree. Returns the \
                          1326 weights, the per-class mean and range text; postflop_solve takes the same source as \
                          {\"gtow\": {..}} for a range.",
            input_schema: gtow::schema(),
        },
        Operation {
            name: "upi",
            description: "Run PioSOLVER UPI commands in theta's interpreter (the theta-upi program) and return each reply: \
                          every Pio command, for what the postflop_* operations do not cover. In a new session, or in \
                          an open spot's (handle); keep leaves a new session open.",
            input_schema: postflop::upi_schema(),
        },
    ];
    list.extend(gui::operations());
    list.extend(simslib::operations());
    list.extend(postflop_study_operations());
    list.extend(postflop::exploit_operations());
    list.extend(play_operations());
    list.extend(models::operations());
    cache::document(&mut list);
    mode::document(&mut list);
    list
}

/// Play vs theta (play/): a human plays heads-up no-limit hold'em against theta.
fn play_operations() -> Vec<Operation> {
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

/// The study tools on solved postflop spots (postflop_study.rs).
fn postflop_study_operations() -> Vec<Operation> {
    vec![
        Operation {
            name: "hand_categories",
            description: "Hand categories on a board (3 to 5 cards), Pio / GTO Wizard style: every combo's made hand (set, \
                          two pair, overpair, top pair by kicker, middle and weak pairs, ace high, ...) and draws (flush \
                          draw, nut flush draw, open-ended, gutshot, combo draw, backdoor flush, overcards); with a range, \
                          its breakdown by category (combos and share).",
            input_schema: theta_study::postflop::categories_schema(),
        },
        Operation {
            name: "postflop_study",
            description: "Study a node of a solved postflop spot (GTO Wizard's equity graph, buckets and hand categories): \
                          both players' equity distribution (every combo sorted by equity, with its EV and category), \
                          equity buckets (strong/good/weak/trash, thresholds configurable) and hand categories with each \
                          one's share, equity and EV and how often the player to act takes each action there, range and \
                          nut advantage, and a short summary in words.",
            input_schema: theta_study::postflop::study_schema(),
        },
        Operation {
            name: "postflop_quiz",
            description: "Trainer: deal a hand from the range of the player to act at a decision of a solved postflop \
                          spot (by its weight; seed to repeat), and with action grade the choice: the solver's frequency \
                          for it, its EV loss against the best action, the whole mix, and a verdict (best, good, ok, \
                          close, mistake).",
            input_schema: theta_study::postflop::quiz_schema(),
        },
        Operation {
            name: "postflop_report",
            description: "Aggregate flop report (Pio's aggregate reports, GTO Wizard's flop reports): solve a spot on a set \
                          of flops (44 weighted flops standing for all 22100, a quick 13, or a list) with a small tree and \
                          low accuracy, then OOP's first action and IP's reply to a check (c-bet frequency and size) per \
                          flop, overall and by texture (high card, paired, suits, connected). Run it as a job (progress \
                          per flop with the partial table); estimate_only first gives the time; reports are cached in \
                          memory.",
            input_schema: theta_study::postflop::report_schema(),
        },
        Operation {
            name: "my_hands",
            description: "Review the hero's decisions in hand histories against theta's solves (My Hands): preflop push / call \
                          decisions of short stacks against the push/fold Nash ranges (ICM with payouts), and heads-up \
                          postflop decisions against exact flop solves (solve cache; ranges assumed from the preflop line). \
                          Returns every graded decision, the mistakes worst first with their bb cost, leaks by street, spot, \
                          line, hand class and position, the hero's stats beside the solve's on the same decisions, the \
                          loss by day and each hand's replay data. Run it as a job.",
            input_schema: theta_study::myhands::schema(),
        },
        Operation {
            name: "practice_round",
            description: "Practice (after GTOpen 1.60): from a my_hands result, the leaks (decisions grouped by spot, hand class, \
                          position, street or line, EV lost worst first) and a round of hands to play again from one leak or \
                          all: the misses mixed with decisions played right, shuffled by seed; `only` deals given hands again \
                          (Repeat my misses). Each hand has the table as faced and the choices most aggressive first; its \
                          answer is for practice_grade. Nothing is solved.",
            input_schema: theta_study::practice::round_schema(),
        },
        Operation {
            name: "practice_grade",
            description: "Practice: grade a pick on a practice_round hand with My Hands' grading (Theta's best action or one it \
                          takes at least 10% of the time plays as Theta and costs 0): Theta's mix with each action's EV and \
                          cost in bb, the hand's EV with the mix, EQ, EQR and pot odds, and what was played at the table.",
            input_schema: theta_study::practice::grade_schema(),
        },
        Operation {
            name: "practice_score",
            description: "Practice: a round's score from its practice_grade answers (the first answer of each hand): hands \
                          played as Theta, EV lost beside what the same decisions cost at the table, by spot, and the misses \
                          to deal again.",
            input_schema: theta_study::practice::score_schema(),
        },
        Operation {
            name: "postflop_best_size",
            description: "Best size sweep over a set of flops: every flop solved once per candidate size of one flop bet (OOP's \
                          first bet, or IP's after a check; default 25, 33, 50, 75, 125% of the pot), each candidate a cached \
                          flop report. Per flop the best size and the tie band (sizes within the two solves' combined \
                          exploitability: the solves cannot separate them); the best-size mix and the EV lost by always \
                          using one size. refine adds the sizes halfway to the best size's neighbours. Run it as a job.",
            input_schema: theta_study::best_size::schema(),
        },
        Operation {
            name: "report_queue",
            description: "Flop reports one at a time (GTOpen's report queue): add queues a postflop_report (it starts by itself \
                          when the ones before it are done), remove takes a waiting one out, stop stops the running one only \
                          (the next then starts), list shows running / waiting / finished, result returns a finished report. \
                          estimate: \"Takes about\" (the pace of the newest report of the same spot times the flops asked for) \
                          or \"Takes roughly\" (any spot's pace); nothing before the first report. The waiting reports and the \
                          paces are kept in report_queue.json in the solve cache's directory.",
            input_schema: theta_study::report_queue::schema(),
        },
        Operation {
            name: "postflop_report_save",
            description: "Save a whole postflop report in one file (.theta, kind report): the flop report (postflop_report's \
                          answer), then the turn and river reports made from it, with the arguments it was run with, so an \
                          expensive report is opened later and never solved again.",
            input_schema: theta_study::report_file::save_schema(),
        },
        Operation {
            name: "postflop_report_load",
            description: "Open a report file written by postflop_report_save: the flop report as postflop_report returned it, \
                          the turn and river reports, the arguments it was run with, its title and when it was saved.",
            input_schema: theta_study::report_file::load_schema(),
        },
        Operation {
            name: "file_kind",
            description: "What a file is, for opening it: format (its extension) and kind: preflop (a hand: .theta, .hrcz, \
                          .hrcv), postflop (a heads-up tree: .theta, .cfr), multiway (.theta), report (.theta of \
                          postflop_report_save), setup (a hand config .json), or null for a file theta does not open. Reads \
                          only the file's first bytes.",
            input_schema: theta_study::report_file::kind_schema(),
        },
        Operation {
            name: "fast_pack",
            description: "Fast packs: spots solved ahead of time (overnight) in default mode into the solve cache, pinned, so that \
                          during a tournament break the same questions answer at once, also in fast mode (docs/USAGE.md, \
                          \"Fast packs\"). list: the built-in packs and how many spots are ready; show: a pack's spots and their \
                          arguments; status; run (a job: solves the spots not ready yet); clear. A pack is a built-in name \
                          (mtt-40bb), a .json file or an object {name, title, items: [{label, operation, args, boards | flops}]}. \
                          Answers are misses again after theta is rebuilt or updated: run the pack again.",
            input_schema: theta_study::packs::schema(),
        },
        Operation {
            name: "spot_fingerprint",
            description: "The spot a solving call's arguments describe, as a fingerprint (16 hex digits): the arguments \
                          normalised as the solve cache does (defaults filled in, range texts without spaces) without those \
                          that only set the solving or the output (accuracy, iterations, mode, seed, threads, files, ...). \
                          A client keeps the fingerprint of the arguments it solved with and asks again when its form \
                          changes: with result (that fingerprint) the answer says whether the form's spot is still the \
                          result's (stale: false) or not (stale: true), so an edited spot never sits beside an old answer \
                          unmarked.",
            input_schema: cache::fingerprint_schema(),
        },
        Operation {
            name: "preflop_memory",
            description: "Before a preflop build: the RAM and GPU memory the game (nash's arguments) needs and whether it will \
                          solve on the GPU or the CPU. Monte Carlo trees are counted, not built; enumerated trees are counted \
                          (tree_preview) and priced per node. theta's preflop engines solve on the CPU (the Metal path is the \
                          postflop kernel only), so solve_on is \"cpu\" with the reason; fits says whether the RAM is enough.",
            input_schema: nash::preview::memory_schema(),
        },
        Operation {
            name: "postflop_turn_cards",
            description: "A turn decision read by what the turn card did to the flop (GTOpen's Turn cards view): every turn \
                          card is an overcard, pairs the top card, pairs a lower card, a flush card (3rd or 4th of a suit), a \
                          straight card (a straight becomes possible) or a blank (a card can be in two groups); per group the \
                          actor's action frequencies (weighted by the actor's combos after each card), EV and equity, and every \
                          card's own numbers. line: the flop actions up to the turn card; after: turn actions after the card.",
            input_schema: theta_study::turn_cards::schema(),
        },
        Operation {
            name: "tune",
            description: "Measure theta's speed-only settings on this machine (threads of each part, Monte Carlo deal \
                          batch, FGS chunk, ICM and DE-ICM lanes, the postflop kernel's thread split, CPU or GPU per \
                          postflop tree class) and save the fastest values that give the same answers to the tuning \
                          file, which every later call uses when a setting is not given or is auto (an explicit \
                          argument or environment variable wins). Runs by itself (quick profile, ~15 s) before the \
                          first solve on a machine or a new theta version unless THETA_TUNE=off. show: the file and \
                          every knob's value and source; reset: delete the file. docs/USAGE.md §15.",
            input_schema: tune::schema(),
        },
    ]
}

/// The text of a hand-history file (UTF-8, UTF-16 with a byte order mark, else Windows-1252),
/// for front ends that read files; the operations themselves take text.
pub fn decode_hand_history(bytes: &[u8]) -> String {
    theta_history::decode(bytes)
}

/// Runs the operation `name` with JSON arguments.
///
/// What the range parser ignored or misread in any range the operation read
/// ([`theta_preflop::range_warn`]) comes back as `"range_warnings"`: `[{"range", "warning"}]` in
/// the result (when it is an object and there is something to say; `"warnings"` is taken by
/// other remarks of some operations) and a line each in the text.
///
/// An argument `"threads"` (a number; 0: the default) is the thread budget of the whole call:
/// every parallel part inside, down to FGS and DE-ICM, stays within it
/// ([`theta_preflop::resources::with_threads`]). Without it, `THETA_THREADS` or every core.
///
/// The solving operations go through the solve cache on disk ([`cache`]): a repeated question
/// is answered from it (`cached: true`); `cache: false` solves again.
///
/// `postflop_solve` and `nash` take a study mode (`mode`: fast or default, theta-study's `mode`).
pub fn call(name: &str, args: &Value) -> Result<Output, String> {
    study_host::install();
    // Player models named in the arguments become their profiles first: an edited model is a new question.
    let args = &models::inline(name, args)?;
    // Fast or Default (theta_study::mode): Default is the call without the mode; Fast may be answered by Default's.
    if let Some(m) = theta_study::mode::Mode::of_call(name, args)? {
        return mode::call(name, args, m);
    }
    cache::through(name, args, |args| call_uncached(name, args))
}

/// [`call`] without the solve cache.
pub fn call_uncached(name: &str, args: &Value) -> Result<Output, String> {
    study_host::install();
    // First use on this machine (or a new theta): measure the speed settings first.
    tune::ensure(name, args);
    let threads = args.get("threads").and_then(Value::as_u64).unwrap_or(0) as usize;
    let (result, warnings) =
        theta_preflop::resources::with_threads(threads, || theta_preflop::range_warn::collect(|| call_op(name, args)));
    let mut out = result?;
    if !warnings.is_empty() {
        let list: Vec<Value> = warnings.iter().map(|w| json!({"range": w.range, "warning": w.message})).collect();
        if let Some(obj) = out.json.as_object_mut() {
            obj.insert("range_warnings".into(), Value::Array(list));
        }
        for w in &warnings {
            out.text.push_str(&format!("\nwarning: range \"{}\": {}", w.range, w.message));
        }
    }
    Ok(out)
}

fn call_op(name: &str, args: &Value) -> Result<Output, String> {
    match name {
        "range" => range_op(parse(args)?),
        "equity" => tools::equity_op(parse(args)?),
        "icm" => icm_op(parse(args)?),
        "eval" => eval_op(parse(args)?),
        "nash" => nash::run(parse(args)?),
        "load" => nash::load(parse(args)?),
        "convert" => convert::run(parse(args)?),
        "subtree_from" => nash::subtree_from(parse(args)?),
        "filter_by_edge" => theta_study::rangeev::filter_by_edge(parse(args)?).map(Output::from),
        "ev_graph" => theta_study::rangeev::ev_graph(parse(args)?).map(Output::from),
        "import_hands" => history::run(parse(args)?),
        "structures" => library::structures(parse(args)?),
        "structure" => library::structure_op(parse(args)?),
        "saved_ranges" => library::saved_ranges(parse(args)?),
        "review_hands" => review::run(parse(args)?),
        "hand_histories" => selfplay::run(parse(args)?),
        "line_stats" => linestats::run(parse(args)?),
        "line_stats_control" => parse(args).and_then(theta_study::linestats::control).map(Output::from),
        "tracker_import" => tracker::run(parse(args)?),
        "pio_export" => tools::pio_export(parse(args)?),
        "bunching" => bunching::run(parse(args)?),
        "bubble_factors" => archive::bubble_factors(parse(args)?),
        "json_export" => archive::json_export(parse(args)?),
        "postflop_solve" => postflop::solve(args),
        "postflop_node" => postflop::node(args),
        "postflop_lock" => postflop::lock(args),
        "postflop_save" => postflop::save(args),
        "postflop_locks" => postflop::locks(args),
        "postflop_incentives" => postflop::incentives(args),
        "postflop_load" => postflop::load(args),
        "postflop_close" => postflop::close(args),
        "upi" => postflop::upi(args),
        "gtow_range" => gtow::run(args).map(Output::from),
        "postflop_solve_multiway" => postflop::multiway(args),
        "postflop_load_multiway" => postflop::multiway_load(args),
        "hand_categories" => theta_study::postflop::hand_categories(args).map(Output::from),
        "postflop_study" => theta_study::postflop::study(args).map(Output::from),
        "postflop_quiz" => theta_study::postflop::quiz(args).map(Output::from),
        "postflop_report" => theta_study::postflop::report(args).map(Output::from),
        "practice_round" => theta_study::practice::round(args).map(Output::from),
        "practice_grade" => theta_study::practice::grade(args).map(Output::from),
        "practice_score" => theta_study::practice::score(args).map(Output::from),
        "postflop_best_size" => theta_study::best_size::run(args).map(Output::from),
        "report_queue" => theta_study::report_queue::run(args).map(Output::from),
        "postflop_report_save" => theta_study::report_file::save(args).map(Output::from),
        "postflop_report_load" => theta_study::report_file::load(args).map(Output::from),
        "file_kind" => theta_study::report_file::kind(args).map(Output::from),
        "fast_pack" => theta_study::packs::run(args).map(Output::from),
        "spot_fingerprint" => cache::fingerprint_op(args),
        "postflop_turn_cards" => theta_study::turn_cards::run(args).map(Output::from),
        "preflop_memory" => nash::preview::memory_run(args),
        "my_hands" => theta_study::myhands::run(args).map(Output::from),
        "tune" => tune::run(args),
        "play_new" => play::play_new(args),
        "play_act" => play::play_act(args),
        "play_state" => play::play_state(args),
        "play_review" => play::play_review(args),
        "play_end" => play::play_end(args),
        "play_structures" => play::play_structures(args),
        _ => postflop::exploit_call(name, args).or_else(|| models::call(name, args)).or_else(|| gui::call(name, args)).or_else(|| simslib::call(name, args)).unwrap_or_else(|| Err(format!(
            "unknown operation \"{name}\"; available: {}",
            operations().iter().map(|o| o.name).collect::<Vec<_>>().join(", ")
        ))),
    }
}

fn parse<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T, String> {
    T::deserialize(args).map_err(|e| format!("invalid arguments: {e}"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeArgs {
    range: String,
    /// Bring the range to this share of all hands (see `tools::fill`).
    #[serde(default)]
    fill: Option<f64>,
    #[serde(default)]
    fill_mode: Option<String>,
    #[serde(default)]
    ranking: Option<Vec<Option<f64>>>,
}

fn range_op(a: RangeArgs) -> Result<Output, String> {
    // The percent field of HRC's editor starts from nothing: no range is needed for it.
    let from_nothing = a.fill.is_some() && a.fill_mode.as_deref() != Some("slider") && a.range.trim().is_empty();
    let mut r = if from_nothing { [0.0; hands::NUM_CLASSES] } else { range::parse_range(&a.range, theta_preflop::compat::mode()).ok_or("not a valid range")? };
    if a.fill.is_some() {
        r = tools::fill(&a, &r)?;
    }
    // In double precision, so that "AA" is 6 combos and not 6.0000005.
    let combos: f64 = (0..hands::NUM_CLASSES).map(|c| r[c] as f64 * hands::class_weight(c) as f64).sum();
    let fraction = combos / 1326.0;
    let notation = range::format_range(&r);
    let hands: serde_json::Map<String, Value> =
        (0..hands::NUM_CLASSES).filter(|&c| r[c] > 0.0).map(|c| (hands::class_name(c), json!(r[c]))).collect();
    let text = format!("{:.1}% ({:.0} combos)\n{}", fraction * 100.0, combos, notation);
    Ok(Output { json: json!({"fraction": fraction, "combos": combos, "notation": notation, "hands": hands}), text })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EquityArgs {
    hero: String,
    villain: String,
    #[serde(default)]
    third: Option<String>,
    #[serde(default)]
    by_hand: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IcmArgs {
    stacks: Vec<f64>,
    payouts: Vec<f64>,
}

fn icm_op(a: IcmArgs) -> Result<Output, String> {
    if a.stacks.is_empty() || a.stacks.len() > 20 {
        return Err("between 1 and 20 stacks are supported".into());
    }
    if a.stacks.iter().any(|&s| !(s > 0.0 && s < 1e15)) {
        return Err("stacks must be positive numbers below 1e15".into());
    }
    if a.payouts.is_empty() || a.payouts.iter().any(|p| !p.is_finite() || *p < 0.0) {
        return Err("payouts must be non-negative numbers".into());
    }
    let e = equity::icm(&a.stacks, &a.payouts);
    let text = e.iter().zip(&a.stacks).map(|(e, s)| format!("{s:>12} -> {e:.4}")).collect::<Vec<_>>().join("\n");
    Ok(Output { json: json!({"equities": e}), text })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvalArgs {
    cards: String,
}

fn eval_op(a: EvalArgs) -> Result<Output, String> {
    let set = cards::parse_cards(&a.cards).ok_or("could not parse cards")?;
    if set.count_ones() != 7 {
        return Err("expected seven distinct cards".into());
    }
    let v = eval::evaluate(set);
    Ok(Output { json: json!({"strength": v}), text: v.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_is_callable_and_described() {
        for op in operations() {
            assert_eq!(op.input_schema["type"], "object", "{}", op.name);
            // Operations whose arguments are all optional (player models: list, a VAULT model of everyone; break
            // packs: list; Play's tournament presets; the Sims Library's list of everything).
            if ["model_list", "model_from_vault", "fast_pack", "play_structures", "library_spots"].contains(&op.name) {
                continue;
            }
            // Calling without arguments must fail cleanly, naming what is missing.
            let err = call(op.name, &json!({})).unwrap_err();
            assert!(err.contains("missing field"), "{}: {err}", op.name);
        }
        assert!(call("nope", &json!({})).unwrap_err().contains("available"));
    }

    #[test]
    fn simple_operations() {
        let r = call("range", &json!({"range": "AA, AKs"})).unwrap();
        assert_eq!(r.json["combos"], 10.0);
        let e = call("equity", &json!({"hero": "AA", "villain": "KK", "by_hand": true})).unwrap();
        assert!((e.json["equity"].as_f64().unwrap() - 0.82).abs() < 0.01);
        assert!(e.json["by_hand"]["AA"].is_number());
        let i = call("icm", &json!({"stacks": [5000, 3000, 2000], "payouts": [50, 30, 20]})).unwrap();
        assert!((i.json["equities"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>() - 100.0).abs() < 1e-9);
        assert_eq!(call("eval", &json!({"cards": "AsKsQsJsTs2c3d"})).unwrap().json["strength"], 7462);
        assert!(call("range", &json!({"range": "AA", "extra": 1})).is_err());
    }

    #[test]
    fn nash_options() {
        let base = json!({"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "iterations": 20});
        let with = |extra: Value| {
            let mut args = base.clone();
            for (k, v) in extra.as_object().unwrap() {
                args[k] = v.clone();
            }
            call("nash", &args)
        };
        let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
        let total = |out: &Output| out.json["ev"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>();
        // Every equity model runs and pays out the whole prize pool (plus bounties).
        assert!((total(&with(json!({"equity": icm})).unwrap()) - 100.0).abs() < 1e-6);
        let ko = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}});
        assert!((total(&with(json!({"equity": ko})).unwrap()) - 130.0).abs() < 1e-6);
        let pko = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 5]}});
        assert!((total(&with(json!({"equity": pko})).unwrap()) - 135.0).abs() < 1e-6);
        let mtt = json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [900, 2500, 1800]});
        assert!(total(&with(json!({"equity": mtt})).unwrap()) < 110.0);
        if theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_ok() {
            let fgs = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1});
            assert!((total(&with(json!({"equity": fgs})).unwrap()) - 100.0).abs() < 1e-6);
        }
        // Straddle, raise/call tree and a locked range.
        assert!(with(json!({"straddle": "button"})).is_ok());
        let tree = json!({"type": "simple", "preflop_sizes": ["2.2bb", "all-in"], "allowed_flats_per_raise": [0, 1]});
        let out = with(json!({"tree": tree})).unwrap();
        let labels: Vec<&str> = out.json["nodes"][0]["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap()).collect();
        assert_eq!(labels, ["F", "R220"]);
        let locked = with(json!({"locks": [{"node": "", "action": "R1200", "range": "AA"}], "iterations": 50})).unwrap();
        assert_eq!(locked.json["nodes"][0]["actions"][1]["range"], "AA");
        // Mistakes are reported, not ignored.
        assert!(with(json!({"locks": [{"node": "R1", "action": 0, "range": "AA"}]})).unwrap_err().contains("no decision"));
        assert!(with(json!({"tree": {"type": "simple", "preflop_sizes": ["2 big"]}})).unwrap_err().contains("not a valid preflop sizing"));
        assert!(with(json!({"equity": {"model": "icm"}})).is_err());
        assert!(with(json!({"straddle": "triple"})).is_err());
        // A tree-building script instead of a configuration; its errors name the function.
        let source = "var OPEN = 2.2;
            function getSizingsPreflop(ctx) { return ctx.getBetCount() == 1 ? ctx.sizingBigBlinds(OPEN) : ctx.sizingAllIn(); }
            function canFlatCallPreflop(ctx) { return false; }
            function getSizingsPostflop(ctx) { return []; }
            function hasNextStreetBetting(ctx) { return false; }";
        let actions = |out: &Output| -> Vec<String> {
            out.json["nodes"][0]["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(actions(&with(json!({"tree": {"type": "script", "source": source}})).unwrap()), ["F", "R220"]);
        let set = json!({"type": "script", "source": source, "settings": {"OPEN": 3}});
        assert_eq!(actions(&with(json!({"tree": set.clone()})).unwrap()), ["F", "R300"]);
        let mc = with(json!({"tree": set, "engine": "monte_carlo", "iterations": 2000, "threads": 1})).unwrap();
        assert_eq!(actions(&mc), ["F", "R300"]);
        let broken = json!({"type": "script", "source": source.replace("return false; }\n", "return 0; }\n")});
        let error = with(json!({"tree": broken.clone()})).unwrap_err();
        assert_eq!(error, "tree script: canFlatCallPreflop: must return true or false, not 0");
        assert_eq!(with(json!({"tree": broken, "engine": "monte_carlo", "threads": 1})).unwrap_err(), error);
        let error = with(json!({"tree": {"type": "script", "source": "function ("}})).unwrap_err();
        assert!(error.starts_with("tree script: the script: SyntaxError"), "{error}");
        let both = with(json!({"tree": {"type": "script", "source": source}, "postflop": {"type": "basic"}, "engine": "monte_carlo"}));
        assert!(both.unwrap_err().contains("supplies the postflop rules"));
        assert!(with(json!({"tree": {"type": "script", "source": source, "settings": {"a;b": 1}}})).unwrap_err().contains("variable name"));
    }

    /// A postflop calculation: from the flop, with ranges, saved and loaded again.
    #[test]
    fn nash_subtree() {
        let td = theta_runtime::tempdir::TempDir::new("api-subtree");
        let file = td.join("subtree.hrcz");
        let arguments = json!({
            "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50,
            "engine": "monte_carlo", "threads": 1, "iterations": 3000, "rng_state": [9, 8, 7, 6],
            "postflop": {"type": "basic"}, "abstraction": "strict",
            "subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["KsAh, QQ, 8s7s:0.5, 65s", "AdQd, 99, 77, Ts8s"]},
            "save": file.to_str().unwrap(),
        });
        let out = call("nash", &arguments).unwrap();
        assert_eq!(out.json["board"], "As9c7h");
        let nodes = out.json["nodes"].as_array().unwrap();
        // The first decision is on the flop and comes with the hands of the player to act.
        let root = &nodes[0];
        assert_eq!((root["street"].as_u64(), root["path"].as_str()), (Some(1), Some("[R250, C150, X]")));
        let reach = root["range"].as_str().unwrap();
        assert!(reach.contains("AhKs") && reach.contains("QsQh") && reach.contains("8s7s:0.500"), "{reach}");
        // No queen pair holds the board's cards, no hand a blocked one.
        assert!(!reach.contains("As") && !reach.contains("7h"), "{reach}");
        let total: f64 = root["actions"].as_array().unwrap().iter().map(|a| a["frequency"].as_f64().unwrap()).sum();
        assert!((total - 1.0).abs() < 1e-9, "{total}");
        // Later streets are shown as overall frequencies, or per hand on a runout.
        let turn = nodes.iter().find(|n| n["street"] == 2).unwrap();
        assert!(turn.get("range").is_none() && turn["actions"][0].get("range").is_none());
        let mut shown = arguments.clone();
        shown["subtree"]["runout"] = json!("2c 5d");
        shown.as_object_mut().unwrap().remove("save");
        let out2 = call("nash", &shown).unwrap();
        assert_eq!(out2.json["board"], "As9c7h2c5d");
        assert!(out2.json["nodes"].as_array().unwrap().iter().all(|n| n.get("range").is_some()));

        // The file holds the calculation: loading it shows the same strategies and can go on.
        let loaded = call("load", &json!({"path": file.to_str().unwrap()})).unwrap();
        assert_eq!(loaded.json["nodes"].as_array().unwrap().len(), nodes.len());
        assert_eq!(loaded.json["settings"]["subtree"]["street"], 1);
        for (a, b) in nodes.iter().zip(loaded.json["nodes"].as_array().unwrap()) {
            assert_eq!(a["path"], b["path"]);
            for (x, y) in a["actions"].as_array().unwrap().iter().zip(b["actions"].as_array().unwrap()) {
                // The file has single precision.
                assert!((x["frequency"].as_f64().unwrap() - y["frequency"].as_f64().unwrap()).abs() < 1e-4, "{}", a["path"]);
            }
        }
        let more = call("load", &json!({"path": file.to_str().unwrap(), "iterations": 500, "threads": 1})).unwrap();
        assert_eq!(more.json["iterations"], 500);

        // What cannot be solved is refused with a reason.
        let refuse = |change: &dyn Fn(&mut Value), expect: &str| {
            let mut a = shown.clone();
            change(&mut a);
            let error = call("nash", &a).unwrap_err();
            assert!(error.contains(expect), "{error}");
        };
        refuse(&|a| a["subtree"]["start"] = json!("R250"), "first decision of the tree is on street 0");
        refuse(&|a| a["subtree"]["ranges"] = json!(["AsKs", "QQ"]), "no hand left on this board");
        refuse(&|a| a["subtree"]["ranges"] = json!(["QQ"]), "1 ranges for 2 players");
        refuse(&|a| a["subtree"]["board"] = json!("As9c"), "cannot read the board");
        refuse(&|a| a["abstraction"] = json!("fuzzy"), "unknown abstraction");
        refuse(&|a| a["postflop"] = json!({"type": "off"}), "needs betting after the flop");
        refuse(&|a| a["engine"] = json!("enumerated"), "monte_carlo");
    }

    #[test]
    fn import_hands_feeds_nash() {
        let text = "PokerStars Hand #1: Tournament #2, $10+$1 USD Hold'em No Limit - Level V (75/150) - 2021/03/14 19:05:12 ET\n\
                    Table '2 1' 9-max Seat #1 is the button\n\
                    Seat 1: alpha (1500 in chips)\nSeat 3: bravo (2890 in chips)\nSeat 4: Hero (1210 in chips)\n\
                    alpha: posts the ante 15\nbravo: posts small blind 75\nHero: posts big blind 150\n\
                    *** HOLE CARDS ***\nDealt to Hero [Ah Kd]\nalpha: raises 1335 to 1485 and is all-in\nbravo: folds\n\
                    Hero: calls 1045 and is all-in\n*** SUMMARY ***\n\n\nnot a hand, just some text\n";
        let out = call("import_hands", &json!({"text": text})).unwrap();
        assert_eq!(out.json["hands"].as_array().unwrap().len(), 1);
        assert_eq!(out.json["unrecognized"], 1);
        let hand = &out.json["hands"][0];
        assert_eq!(hand["site"], "pokerstars");
        assert_eq!(hand["name"], "H-1");
        assert_eq!(hand["date"], "2021-03-14 19:05:12");
        assert_eq!(hand["tournament"]["buy_in"], 10.0);
        assert_eq!(hand["players"][2]["cards"], "AhKd");
        assert_eq!((&hand["hero"], &hand["hero_hand"]), (&json!(2), &json!("AKo")));
        assert_eq!(hand["actions"][0], json!({"street": 0, "player": 0, "action": "raise", "amount": 1485.0, "all_in": true}));
        assert_eq!(hand["nash"], json!({"stacks": [1500.0, 2890.0, 1210.0], "big_blind": 150.0, "small_blind": 75.0, "ante": 15.0, "moving_button": true}));
        assert!(out.text.contains("1 hands imported, 0 rejected, 1 pieces of text not recognized"));
        // The setup goes straight into the solver.
        let mut args = hand["nash"].clone();
        args["iterations"] = json!(20);
        let solved = call("nash", &args).unwrap();
        assert_eq!(solved.json["ev"].as_array().unwrap().len(), 3);
        // Nothing recognizable is an empty result, not an error.
        let none = call("import_hands", &json!({"text": "\u{0}garbage <game> ]]> \n\n"})).unwrap();
        assert_eq!(none.json, json!({"hands": [], "rejected": [], "unrecognized": 0}));

        // The same from a file, for histories larger than a request may be; Latin-1 bytes are read.
        let td = theta_runtime::tempdir::TempDir::new("api-import");
        let file = td.join("import.txt");
        let mut bytes = text.replace("bravo", "br\u{e4}vo").chars().map(|c| c as u8).collect::<Vec<u8>>();
        bytes.extend_from_slice(b"\n");
        std::fs::write(&file, &bytes).unwrap();
        let path = file.to_str().unwrap();
        let read = call("import_hands", &json!({"path": path, "include_text": true})).unwrap();
        assert_eq!(read.json["hands"][0]["nash"], hand["nash"]);
        assert_eq!(read.json["hands"][0]["players"][1]["name"], "br\u{e4}vo");
        assert!(read.json["hands"][0]["text"].as_str().unwrap().starts_with("PokerStars Hand #1"));
        let reviewed = call("review_hands", &json!({"path": path, "payouts": [50, 30, 20]})).unwrap();
        assert_eq!(reviewed.json["hands"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_file(&file);
        assert!(call("import_hands", &json!({"path": path})).unwrap_err().contains("cannot read"));
        assert!(call("import_hands", &json!({"path": path, "text": text})).unwrap_err().contains("not both"));
        assert!(call("import_hands", &json!({})).unwrap_err().contains("missing field `text`"));
        assert!(call("review_hands", &json!({"payouts": [50, 30, 20]})).unwrap_err().contains("or a file of it as path"));
        let rows = json!([{"handhistory": text, "pokersite_id": 0}]);
        let tracked = call("tracker_import", &json!({"tracker": "hem2", "rows": rows, "include_text": true})).unwrap();
        for hand in tracked.json["hands"].as_array().unwrap() {
            assert!(hand["text"].is_string(), "{hand}");
        }
    }

    #[test]
    fn nash_heads_up() {
        let out = call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50})).unwrap();
        let ev = out.json["ev"].as_array().unwrap();
        assert!((ev[0].as_f64().unwrap() + ev[1].as_f64().unwrap() - 2000.0).abs() < 1e-9);
        let root = &out.json["nodes"][0];
        assert_eq!(root["seat"], "SB");
        assert_eq!(root["actions"][1]["action"], "R1000");
        assert!(root["actions"][1]["range"].as_str().unwrap().starts_with("22+"));
        assert!(root["actions"][1].get("strategy").is_none(), "per-class numbers only with full=true");
        assert!(out.text.contains("SB to act"));
        let full = call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "full": true, "iterations": 10})).unwrap();
        assert_eq!(full.json["nodes"][0]["actions"][1]["strategy"].as_array().unwrap().len(), 169);
    }
}
