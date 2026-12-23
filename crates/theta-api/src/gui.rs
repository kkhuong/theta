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
        Operation {
            name: "hand_config",
            description: "HRC's \"Start Hand from Save File\" and its \"Hand Config\" save, without the wizard. With path \
                          (.hrcz, .hrcv or a hand config .json) or settings: the arguments of the nash operation that \
                          set up the same hand (stacks, blinds, equity model, engine, tree and postflop settings, \
                          abstraction; for a postflop calculation also subtree), with notes where the file does not \
                          say how its tree was made. With nash: the settings HRC's wizard stores for those arguments. \
                          save writes the settings as a hand config .json.",
            input_schema: nash::handconfig::schema(),
        },
        Operation {
            name: "rename_hand",
            description: "HRC's \"Rename Hand\" for a hand in a file: checks the name as HRC's dialog does (1 to 100 \
                          characters, none of \\ / ' \" < >) and renames the file, keeping folder and extension.",
            input_schema: nash::files::rename_schema(),
        },
        Operation {
            name: "duplicate_hand",
            description: "HRC's \"Duplicate Hand\" for a hand in a file: a copy named \"Copy of ..\" with the same \
                          settings, tree, node data, locks and equities.",
            input_schema: nash::files::duplicate_schema(),
        },
        Operation {
            name: "add_postflop_data",
            description: "HRC's \"Add Postflop Strategy Data\" for a saved Monte Carlo hand (.hrcz): the postflop nodes of \
                          a whole hand keep averaged strategies for the node only; this gives them averages per bucket, \
                          starting from the current strategies, for a better display of mixed strategies. With check it \
                          only reports how many nodes lack them and the warning HRC's range view shows there.",
            input_schema: nash::files::convert_schema(),
        },
        Operation {
            name: "change_abstraction",
            description: "HRC's \"Change Postflop Abstraction\" for a saved Monte Carlo hand (.hrcz): other bucket counts \
                          for flop, turn or river. The nodes of every street whose abstraction changes are reset; the \
                          rest of the hand keeps what it learned. Without abstraction it lists the hand's abstractions \
                          and the available bucket counts.",
            input_schema: nash::files::abstraction_schema(),
        },
        Operation {
            name: "fgs_depth",
            description: "HRC's \"Auto Depth\" for Future Game Simulation: the calculation depth its depth rules give for \
                          a number of players (preference page \"Future Game Sim.\"), with the rules as HRC lists them. \
                          The nash operation applies the same with equity.depth_rules.",
            input_schema: nash::fgsdepth::schema(),
        },
        Operation {
            name: "bubble_export",
            description: "The texts of HRC's \"Bubble Factors\" dialog for a hand given as for bubble_factors: \"Copy BF as \
                          CSV\", \"Copy RP as CSV\" (risk premiums), \"Copy as JSON\" (stacks in big blinds and the \
                          factors), and \"Export Grid\" into a .csv or .json file.",
            input_schema: bubble::schema(),
        },
        Operation {
            name: "library_edit",
            description: "Organise a saved-ranges library or a structure library file as the bookmarks panel of HRC's \
                          range editor and its Structure Manager do: list the tree, new category, add, rename, delete, \
                          move (drag and drop), copy, cut and paste, import a ranges or structures file, export \
                          selected ranges or structures to a file.",
            input_schema: library::schema(),
        },
        Operation {
            name: "mtt_stacks",
            description: "The wizard page \"MTT Stacks\" for MTT ICM: HRC's \"Generate MTT Stacks\" (the stacks of the \
                          players at the other tables from the total chips or chip average, the number of remaining \
                          players and the shape of a log-normal distribution), the page's summary of other tables, \
                          active table and total, and its warning when the average stack or bounty of the tournament \
                          is far from the active table's. The stacks go into equity.other_stacks of nash.",
            input_schema: mttstacks::schema(),
        },
        Operation {
            name: "payout_ladder",
            description: "The payouts of the quick tournament form: a lobby's payout table pasted as text (one place or \
                          range of places per line, any currency and separators) read into the exact ladder, or a \
                          standard ladder for entries and a prize pool (12.5 % of the field paid, WSOP events 15 %; \
                          a Day 1 flight is its own tournament: that flight's entries and prize pool). Returns the \
                          prizes from 1st place down, ready for equity.payouts of nash, and their bands.",
            input_schema: payout::schema(),
        },
        Operation {
            name: "sizing_notation",
            description: "Check bet sizing texts as HRC's betting setup pages do and return the notation the pages keep \
                          for them (\"2.5 + 1, ai\" becomes \"2.5bb + 1.0bb, all-in\"); null and valid false for a text \
                          that is not a sizing.",
            input_schema: nash::handconfig::sizing_schema(),
        },
        Operation {
            name: "tree_preview",
            description: "The \"Preview\" tab and tree statistics of HRC's betting setup: the tree that nash arguments \
                          build, without solving anything. Every decision with its actions, each with HRC's Action label \
                          (F, X, C, B, R, 3B, ..), its amount in chips and in big blinds, the player and the street; the \
                          rows HRC lists under each node; and the number of decisions per street and of ends.",
            input_schema: nash::preview::schema(),
        },
    ]
}

/// Runs one of [`operations`]; `None` for a name that is not one of them.
pub(crate) fn call(name: &str, args: &Value) -> Option<Result<Output, String>> {
    Some(match name {
        "hand_config" => parse(args).and_then(nash::handconfig::run),
        "rename_hand" => parse(args).and_then(nash::files::rename),
        "duplicate_hand" => parse(args).and_then(nash::files::duplicate),
        "add_postflop_data" => parse(args).and_then(nash::files::convert),
        "change_abstraction" => parse(args).and_then(nash::files::change_abstraction),
        "fgs_depth" => parse(args).and_then(nash::fgsdepth::run),
        "bubble_export" => bubble::run(args),
        "library_edit" => parse(args).and_then(library::run),
        "mtt_stacks" => parse(args).and_then(mttstacks::run),
        "payout_ladder" => parse(args).and_then(payout::run),
        "sizing_notation" => parse(args).and_then(nash::handconfig::sizing),
        "tree_preview" => {
            // The GUI runs this as a job to check a hand's equity model before the tree is set up,
            // and may give it up: a deep FGS model then stops instead of being simulated to the end.
            let stop = crate::control::current().map(|control| control.cancel);
            let before = theta_preflop::fgs::set_stop(stop);
            let result = parse(args).and_then(nash::preview::run);
            theta_preflop::fgs::set_stop(before);
            result
        }
        _ => return None,
    })
}
