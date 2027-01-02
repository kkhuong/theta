//! The catalog entries of the study tools on solved postflop spots (kept out of lib.rs, the operation glue).

use crate::*;

/// The study tools on solved postflop spots (postflop_study.rs).
pub(crate) fn operations() -> Vec<Operation> {
    vec![
        Operation::new(
            "hand_categories",
            "Hand categories on a board (3 to 5 cards), Pio / GTO Wizard style: every combo's made hand (set, \
                          two pair, overpair, top pair by kicker, middle and weak pairs, ace high, ...) and draws (flush \
                          draw, nut flush draw, open-ended, gutshot, combo draw, backdoor flush, overcards); with a range, \
                          its breakdown by category (combos and share).",
            theta_study::postflop::categories_schema(),
            |args| answered(theta_study::postflop::hand_categories(args)),
        ),
        Operation::new(
            "postflop_study",
            "Study a node of a solved postflop spot (GTO Wizard's equity graph, buckets and hand categories): \
                          both players' equity distribution (every combo sorted by equity, with its EV and category), \
                          equity buckets (strong/good/weak/trash, thresholds configurable) and hand categories with each \
                          one's share, equity and EV and how often the player to act takes each action there, range and \
                          nut advantage, and a short summary in words.",
            theta_study::postflop::study_schema(),
            |args| answered(theta_study::postflop::study(args)),
        ),
        Operation::new(
            "postflop_quiz",
            "Trainer: deal a hand from the range of the player to act at a decision of a solved postflop \
                          spot (by its weight; seed to repeat), and with action grade the choice: the solver's frequency \
                          for it, its EV loss against the best action, the whole mix, and a verdict (best, good, ok, \
                          close, costly, mistake, not_judged).",
            theta_study::postflop::quiz_schema(),
            |args| answered(theta_study::postflop::quiz(args)),
        ),
        Operation::new(
            "quiz_grade",
            "The quiz's verdict on a choice at any decision, before or after the flop, from the numbers a solve gives there. The EV decides: \
                          best (the top EV, or within 1% of the pot of it and played 50%+), good (within it, 25%+), close (within it, \
                          under 5%), ok (within it, 5-25%), costly (it costs more, though played 5%+), mistake; not_judged without the EV of the choice, or of another action played 5%+ (fixed: of any action; without_ev names it); with the EV loss, also in % of the pot, and the verdict in words for a player. postflop_quiz judges by the same rule.",
            theta_study::quiz::grade_schema(),
            |args| answered(theta_study::quiz::grade(args)),
        ),
        Operation::new(
            "postflop_report",
            "Aggregate flop report (Pio's aggregate reports, GTO Wizard's flop reports): solve a spot on a set \
                          of flops (44 weighted flops standing for all 22100, a quick 13, or a list) with a small tree and \
                          low accuracy, then OOP's first action and IP's reply to a check (c-bet frequency and size) per \
                          flop, overall and by texture (high card, paired, suits, connected). Run it as a job (progress \
                          per flop with the partial table); estimate_only first gives the time; reports are cached in \
                          memory.",
            theta_study::postflop::report_schema(),
            |args| answered(theta_study::postflop::report(args)),
        ),
        Operation::new(
            "my_hands",
            "Review the hero's decisions in hand histories against theta's solves (My Hands): preflop push / call \
                          decisions of short stacks against the push/fold Nash ranges (ICM with payouts), and 2-way \
                          postflop decisions against exact flop solves (solve cache; ranges assumed from the preflop line). \
                          Returns every graded decision, the mistakes worst first with their bb cost, leaks by street, spot, \
                          line, hand class and position, the hero's stats beside the solve's on the same decisions, the \
                          loss by day and each hand's replay data. Run it as a job.",
            theta_study::myhands::schema(),
            |args| answered(theta_study::myhands::run(args)),
        ),
        Operation::new(
            "practice_round",
            "Practice (after GTOpen 1.60): from a my_hands result, the leaks (decisions grouped by spot, hand class, \
                          position, street or line, EV lost worst first) and a round of hands to play again from one leak or \
                          all: the misses mixed with decisions played right, shuffled by seed; `only` deals given hands again \
                          (Repeat my misses). Each hand has the table as faced and the choices most aggressive first; its \
                          answer is for practice_grade. Nothing is solved.",
            theta_study::practice::round_schema(),
            |args| answered(theta_study::practice::round(args)),
        ),
        Operation::new(
            "practice_grade",
            "Practice: grade a pick on a practice_round hand with My Hands' grading (Theta's best action or one it \
                          takes at least 10% of the time plays as Theta and costs 0): Theta's mix with each action's EV and \
                          cost in bb, the hand's EV with the mix, EQ, EQR and pot odds, and what was played at the table.",
            theta_study::practice::grade_schema(),
            |args| answered(theta_study::practice::grade(args)),
        ),
        Operation::new(
            "practice_score",
            "Practice: a round's score from its practice_grade answers (the first answer of each hand): hands \
                          played as Theta, EV lost beside what the same decisions cost at the table, by spot, and the misses \
                          to deal again.",
            theta_study::practice::score_schema(),
            |args| answered(theta_study::practice::score(args)),
        ),
        Operation::new(
            "postflop_best_size",
            "Best size sweep over a set of flops: every flop solved once per candidate size of one flop bet (OOP's \
                          first bet, or IP's after a check; default 25, 33, 50, 75, 125% of the pot), each candidate a cached \
                          flop report. Per flop the best size and the tie band (sizes within the two solves' combined \
                          exploitability: the solves cannot separate them); the best-size mix and the EV lost by always \
                          using one size. refine adds the sizes halfway to the best size's neighbours. Run it as a job.",
            theta_study::best_size::schema(),
            |args| answered(theta_study::best_size::run(args)),
        ),
        Operation::new(
            "postflop_auto_sizing",
            "Automatic bet and raise sizes (GTO Wizard's dynamic sizing): solve the spot with a rich menu (default bets b20 \
                          b25 b33 b50 b70 b75 b80 b100 b125 b150 b200 and all-in; first raises r33 r55 r83 r120 and all-in, rNN = the call \
                          plus NN% of the pot after calling; or a GTO Wizard library preset), keep the best max_bets / max_raises sizes \
                          per street, player and kind (bet, donk, raise; one size on the river by default, all-in always kept), ranked by use and by the EV lost when the size is removed (the slot nodelocked to the \
                          reduced strategy, the opponent best-responding), re-solve and repeat until stable. Returns the chosen sizes \
                          with how often each is used, the EV lost per player in bb and % of the pot against the rich tree, both \
                          solves' exploitability and the time; for every menu solved, decisions: both players' EV, EQ and EQR and how often \
                          each action (check, each size) is taken at the root and after a check; per slot, split: the shares of the sizes, \
                          check, call and fold. The simplified solve stays open (handle). Chip EV. Run it as a job.",
            theta_study::spots::auto_sizing::schema(),
            |args| answered(theta_study::spots::auto_sizing::run(args)),
        ),
        Operation::new(
            "postflop_patterns",
            "Study patterns of one spot family for agents: how c-bet (and lead) frequency and size, EV, EQ and EQR \
                          change by flop texture, then by turn card and river card. level flop (default): a postflop_report \
                          over a flop set (flops44, quick, subsetN, flops1755 or a list; cached) grouped into texture \
                          classes (A-high .. low, paired, rainbow / two-tone / monotone, connected, and pairs of them such as \
                          \"A-high rainbow\" or \"low connected\"): per class OOP's first action and IP's after OOP checks \
                          (share of each bNN size, check, all-in, and bet total) and both players' EV, EQ, EQR; pattern rows \
                          (\"IP (after OOP checks) bets b33 62% of the time on A-high rainbow flops (41% on all flops)\"). \
                          level turn with flop_class (and line, default check / IP's most used bet / call): the class's \
                          flops solved (solve cache) and every turn card grouped (overcard, pairs_top, pairs_lower, flush, \
                          straight, blank); level river with turn_class (and turn_line): every river card after those turn \
                          cards. Compact JSON (classes, patterns, overall, next) plus a text table. Small trees and low \
                          accuracy keep it quick; run it as a job.",
            theta_study::patterns::schema(),
            |args| answered(theta_study::patterns::run(args)),
        ),
        Operation::new(
            "report_queue",
            "Flop reports one at a time (GTOpen's report queue): add queues a postflop_report (it starts by itself \
                          when the ones before it are done), remove takes a waiting one out, stop stops the running one only \
                          (the next then starts), list shows running / waiting / finished, result returns a finished report. \
                          estimate: \"Takes about\" (the pace of the newest report of the same spot times the flops asked for) \
                          or \"Takes roughly\" (any spot's pace); nothing before the first report. The waiting reports and the \
                          paces are kept in report_queue.json in the solve cache's directory.",
            theta_study::report_queue::schema(),
            |args| answered(theta_study::report_queue::run(args)),
        ),
        Operation::new(
            "postflop_report_save",
            "Parked: refused with code file_parked. Theta does not save reports to a file for now. Export the numbers as CSV.",
            theta_study::report_file::save_schema(),
            |args| answered(theta_study::report_file::save(args)),
        ),
        Operation::new(
            "postflop_report_load",
            "Parked, as postflop_report_save: refused with code file_parked.",
            theta_study::report_file::load_schema(),
            |args| answered(theta_study::report_file::load(args)),
        ),
        Operation::new(
            "file_kind",
            "What a file is, for opening it: format (its extension) and kind: preflop (a hand: .theta, .hrcz, \
                          .hrcv), postflop (.theta; with players, how many are in the pot), setup (a hand config .json), or null for a file theta does not open. Reads \
                          only the file's beginning.",
            theta_study::report_file::kind_schema(),
            |args| answered(theta_study::report_file::kind(args)),
        ),
        Operation::new(
            "fast_pack",
            "Fast packs: spots solved ahead of time (overnight) in default mode into the solve cache, pinned, so that \
                          during a tournament break the same questions answer at once, also in fast mode (docs/USAGE.md, \
                          \"Fast packs\"). list: the built-in packs and how many spots are ready; show: a pack's spots and their \
                          arguments; status; run (a job: solves the spots not ready yet); clear. A pack is a built-in name \
                          (mtt-40bb), a .json file or an object {name, title, items: [{label, operation, args, boards | flops}]}. \
                          Answers are misses again after theta is rebuilt or updated: run the pack again.",
            theta_study::packs::schema(),
            |args| answered(theta_study::packs::run(args)),
        ),
        Operation::new(
            "spot_fingerprint",
            "The spot a solving call's arguments describe, as a fingerprint (16 hex digits): the arguments \
                          normalised as the solve cache does (defaults filled in, range texts without spaces) without those \
                          that only set the solving or the output (accuracy, iterations, mode, seed, threads, files, ...). \
                          A client keeps the fingerprint of the arguments it solved with and asks again when its form \
                          changes: with result (that fingerprint) the answer says whether the form's spot is still the \
                          result's (stale: false) or not (stale: true), so an edited spot never sits beside an old answer \
                          unmarked.",
            fingerprint_schema(),
            cache::fingerprint_op,
        ),
        Operation::new(
            "preflop_memory",
            "Before a preflop build: the RAM and GPU memory the game (nash's arguments) needs and whether it will \
                          solve on the GPU or the CPU. Monte Carlo trees are counted, not built; enumerated trees are counted \
                          (tree_preview) and priced per node. theta's preflop engines solve on the CPU (the Metal path is the \
                          postflop kernel only), so solve_on is \"cpu\" with the reason; fits says whether the RAM is enough.",
            nash::preview::memory_schema(),
            nash::preview::memory_run,
        ),
        Operation::new(
            "postflop_turn_cards",
            "A turn decision read by what the turn card did to the flop (GTOpen's Turn cards view): every turn \
                          card is an overcard, pairs the top card, pairs a lower card, a flush card (3rd or 4th of a suit), a \
                          straight card (a straight becomes possible) or a blank (a card can be in two groups); per group the \
                          actor's action frequencies (weighted by the actor's combos after each card), EV and equity, and every \
                          card's own numbers. line: the flop actions up to the turn card; after: turn actions after the card.",
            theta_study::street_cards::schema(theta_study::street_cards::Street::Turn),
            |args| answered(theta_study::street_cards::run(Street::Turn, args)),
        ),
        Operation::new(
            "postflop_river_cards",
            "The same for the river: every river card after a line of a solved flop or turn spot, in the groups of \
                          postflop_turn_cards (against all four cards before it), with the decision that follows. Each card's \
                          ev_weight is how often it comes with these two ranges: no card is held twice.",
            theta_study::street_cards::schema(theta_study::street_cards::Street::River),
            |args| answered(theta_study::street_cards::run(Street::River, args)),
        ),
        Operation::new(
            "tune",
            "Measure theta's speed-only settings on this machine (threads of each part, Monte Carlo deal \
                          batch, FGS chunk, ICM and DE-ICM lanes, the postflop kernel's thread split, CPU or GPU per \
                          postflop tree class) and save the fastest values that give the same answers to the tuning \
                          file, which every later call uses when a setting is not given or is auto (an explicit \
                          argument or environment variable wins). Runs by itself (quick profile, ~15 s) before the \
                          first solve on a machine or a new theta version unless THETA_TUNE=off. show: the file and \
                          every knob's value and source; reset: delete the file. docs/USAGE.md §15.",
            tune::schema(),
            tune::run,
        ),
    ]
}

/// `spot_fingerprint`'s arguments.
fn fingerprint_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["operation", "args"],
        "properties": {
            "operation": {"type": "string", "description": "The solving operation of the spot: nash, postflop_solve, postflop_solve_multiway, postflop_report, postflop_patterns (any operation)."},
            "args": {"type": "object", "description": "Its arguments, as a solve call or the spot form sends them."},
            "result": {"type": "string", "description": "The fingerprint of the spot the result on screen was solved for (this operation on the solve's own arguments): the answer then says whether the spot still matches it (stale)."},
        }
    })
}
