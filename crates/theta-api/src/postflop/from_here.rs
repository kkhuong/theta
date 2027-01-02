//! The operations on one decision of a solved 2-way spot: how exact the solution is there, and solving on from there (`postflop_accuracy_at`,
//! `postflop_solve_on`), and other bet sizes there (`postflop_other_sizes`). The work is theta-study's `spots::from_here` and `spots::other_sizes`.

use crate::{Operation, Output};
use serde_json::Value;
use theta_runtime::error::Error;
use theta_study::spots::{from_here, other_sizes};

const ACCURACY_AT: &str = "postflop_accuracy_at";
const SOLVE_ON: &str = "postflop_solve_on";
const OTHER_SIZES: &str = "postflop_other_sizes";

type Run = fn(&Value) -> Result<theta_study::Output, Error>;
const RUN: [(&str, Run); 3] = [(ACCURACY_AT, from_here::accuracy_at), (SOLVE_ON, from_here::solve_on), (OTHER_SIZES, other_sizes::run)];

pub(crate) fn operations() -> Vec<Operation> {
    vec![
        Operation {
            name: ACCURACY_AT,
            description: "How exact a solved 2-way postflop spot is at one decision (the number a solve shows is of the whole hand): what each \
                          player could still win from there on by his best response, in % of the pot there; how often the betting comes there; \
                          and a mark where it hardly ever does (not_solved_yet: the solver hardly worked on it; rare_line: solved, for ranges \
                          that hardly ever come). With payouts, nodelocks, player models and the folded players' cards as solved.",
            input_schema: from_here::accuracy_schema(),
        },
        Operation {
            name: SOLVE_ON,
            description: "Solve a turn or river of a solved 2-way postflop spot on from one decision, far more exactly than the whole hand and in \
                          about a second, and put the play into it: the rest of the hand stays as it was. Each player's play is solved against one \
                          who may also come with other hands, so that nobody can win more against the whole hand than before; that is measured, \
                          and where it is not so nothing is changed. Answers how exact the decision and the whole hand were before and are now. \
                          A file saved afterwards has it. Run it as a job.",
            input_schema: from_here::solve_on_schema(),
        },
        Operation {
            name: OTHER_SIZES,
            description: "Try other bet or raise sizes at one decision of a solved 2-way postflop spot without solving the hand again: the part from there \
                          on is solved twice to the same accuracy, with the sizes of the tree and with the new ones beside them. Per menu both \
                          players' EV and each action's frequency and EV, and what the new sizes are worth to the player who acts. The ranges \
                          that come there are those of the hand without the new sizes, so it is a good guess of a hand that has them, not its \
                          answer. The spot is not changed. A river takes well under a second, a turn seconds, a flop as long as the hand. Run it as a job.",
            input_schema: other_sizes::schema(),
        },
    ]
}

pub(crate) fn call(name: &str, args: &Value) -> Option<Result<Output, Error>> {
    RUN.iter().find(|(known, _)| *known == name).map(|(_, run)| run(args).map(Output::from))
}
