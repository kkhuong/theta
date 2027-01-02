//! Operations behind functions of HRC's interface that are neither a solve
//! nor an export: hand files and their settings, the tree preview, the
//! helpers of the hand setup wizard and the two libraries. Listed and
//! dispatched here so that `lib.rs` only chains them in.

use crate::{nash, parse, Operation, Output};

mod bubble;
mod library;
mod mttstacks;
mod payout;
use serde_json::Value;

pub(crate) fn operations() -> Vec<Operation> {
    vec![
        Operation::new(
            "hand_config",
            "HRC's \"Start Hand from Save File\" and its \"Hand Config\" save, without the wizard. With path \
                          (.hrcz, .hrcv or a hand config .json) or settings: the arguments of the nash operation that \
                          set up the same hand (stacks, blinds, equity model, engine, tree and postflop settings, \
                          abstraction; for a postflop calculation also subtree), with notes where the file does not \
                          say how its tree was made. With nash: the settings HRC's wizard stores for those arguments. \
                          save writes the settings as a hand config .json.",
            nash::handconfig::schema(),
            |args| parse(args).and_then(nash::handconfig::run),
        ),
        Operation::new(
            "rename_hand",
            "HRC's \"Rename Hand\" for a hand in a file: checks the name as HRC's dialog does (1 to 100 \
                          characters, none of \\ / ' \" < >) and renames the file, keeping folder and extension.",
            nash::files::rename_schema(),
            |args| parse(args).and_then(nash::files::rename),
        ),
        Operation::new(
            "duplicate_hand",
            "HRC's \"Duplicate Hand\" for a hand in a file: a copy named \"Copy of ..\" with the same \
                          settings, tree, node data, locks and equities.",
            nash::files::duplicate_schema(),
            |args| parse(args).and_then(nash::files::duplicate),
        ),
        Operation::new(
            "add_postflop_data",
            "HRC's \"Add Postflop Strategy Data\" for a saved Monte Carlo hand (.hrcz): the postflop nodes of \
                          a whole hand keep averaged strategies for the node only; this gives them averages per bucket, \
                          starting from the current strategies, for a better display of mixed strategies. With check it \
                          only reports how many nodes lack them and the warning HRC's range view shows there.",
            nash::files::convert_schema(),
            |args| parse(args).and_then(nash::files::convert),
        ),
        Operation::new(
            "change_abstraction",
            "HRC's \"Change Postflop Abstraction\" for a saved Monte Carlo hand (.hrcz): other bucket counts \
                          for flop, turn or river. The nodes of every street whose abstraction changes are reset; the \
                          rest of the hand keeps what it learned. Without abstraction it lists the hand's abstractions \
                          and the available bucket counts.",
            nash::files::abstraction_schema(),
            |args| parse(args).and_then(nash::files::change_abstraction),
        ),
        Operation::new(
            "fgs_depth",
            "HRC's \"Auto Depth\" for Future Game Simulation: the calculation depth its depth rules give for \
                          a number of players (preference page \"Future Game Sim.\"), with the rules as HRC lists them. \
                          The nash operation applies the same with equity.depth_rules.",
            nash::fgsdepth::schema(),
            |args| parse(args).and_then(nash::fgsdepth::run),
        ),
        Operation::new(
            "bubble_export",
            "The texts of HRC's \"Bubble Factors\" dialog for a hand given as for bubble_factors: \"Copy BF as \
                          CSV\", \"Copy RP as CSV\" (risk premiums), \"Copy as JSON\" (stacks in big blinds and the \
                          factors), and \"Export Grid\" into a .csv or .json file.",
            bubble::schema(),
            bubble::run,
        ),
        Operation::new(
            "library_edit",
            "Organise a saved-ranges library or a structure library file as the bookmarks panel of HRC's \
                          range editor and its Structure Manager do: list the tree, new category, add, rename, delete, \
                          move (drag and drop), copy, cut and paste, import a ranges or structures file, export \
                          selected ranges or structures to a file.",
            library::schema(),
            |args| parse(args).and_then(library::run),
        ),
        Operation::new(
            "mtt_stacks",
            "The wizard page \"MTT Stacks\" for MTT ICM: HRC's \"Generate MTT Stacks\" (the stacks of the \
                          players at the other tables from the total chips or chip average, the number of remaining \
                          players and the shape of a log-normal distribution), the page's summary of other tables, \
                          active table and total, and its warning when the average stack or bounty of the tournament \
                          is far from the active table's. The stacks go into equity.other_stacks of nash.",
            mttstacks::schema(),
            |args| parse(args).and_then(mttstacks::run),
        ),
        Operation::new(
            "payout_ladder",
            "The payouts of the quick tournament form: a lobby's prizes by place, as numbers, as the \
                          exact ladder, or a \
                          standard ladder for entries and a prize pool (12.5 % of the field paid, WSOP events 15 %; \
                          a Day 1 flight is its own tournament: that flight's entries and prize pool). Returns the \
                          prizes from 1st place down, ready for equity.payouts of nash, and their bands.",
            payout::schema(),
            |args| parse(args).and_then(payout::run),
        ),
        Operation::new(
            "sizing_notation",
            "Check bet sizing texts as HRC's betting setup pages do and return the notation the pages keep \
                          for them (\"2.5 + 1, ai\" becomes \"2.5bb + 1.0bb, all-in\"); null and valid false for a text \
                          that is not a sizing.",
            nash::handconfig::sizing_schema(),
            |args| parse(args).and_then(nash::handconfig::sizing),
        ),
        Operation::new(
            "tree_preview",
            "The \"Preview\" tab and tree statistics of HRC's betting setup: the tree that nash arguments \
                          build, without solving anything. Every decision with its actions, each with HRC's Action label \
                          (F, X, C, B, R, 3B, ..), its amount in chips and in big blinds, the player and the street; the \
                          rows HRC lists under each node; and the number of decisions per street and of ends.",
            nash::preview::schema(),
            tree_preview,
        ),
    ]
}

/// The GUI runs this as a job to check a hand's equity model before the tree is set up,
/// and may give it up: a deep FGS model then stops instead of being simulated to the end.
fn tree_preview(args: &Value) -> Result<Output, String> {
    let stop = crate::control::current().map(|control| control.cancel);
    let _for_now = theta_preflop::fgs::stop_for_now(stop);
    parse(args).and_then(nash::preview::run)
}
