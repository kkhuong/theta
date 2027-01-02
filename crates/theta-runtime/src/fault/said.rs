//! Every plain sentence of a [`Fault`], in one place: what is wrong, then what to do. Poker words (ranges, board, stacks,
//! nodelock), no names of code, arguments or operations, no numbers a person did not type or cannot use. Whoever raises
//! the error gives its own text beside it (`said::range_empty("OOP", "oop_range").error("the OOP range is empty")`).

use super::{Code, Fault};
use crate::error::Error;

fn say(code: Code, plain: impl Into<String>, fix: impl Into<String>) -> Fault {
    Fault::new(code, plain).fix(fix)
}

/// A text as it was typed, short enough for a sentence.
fn quoted(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() > 24 {
        format!("\"{}…\"", t.chars().take(23).collect::<String>())
    } else {
        format!("\"{t}\"")
    }
}

/// Megabytes as a person reads them.
fn size(mb: f64) -> String {
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{:.0} MB", mb.max(1.0))
    }
}

// ---------------------------------------------------------------- ranges, board, deals

pub fn range_empty(who: &str, field: &str) -> Fault {
    say(
        Code::RangeEmpty,
        format!("{who}'s range is empty."),
        "Add hands to it, or paste a range.",
    )
    .field(field)
}

/// `part`: the piece that cannot be read.
pub fn range_text(who: &str, field: &str, part: &str) -> Fault {
    say(Code::RangeText, format!("{who}'s range has {}, which is not a hand or a range.", quoted(part)), "Write hands like AA, AKs, A5s+ or 22-66 with commas between them, and a weight as AKo:0.5.").field(field)
}

/// As [`range_text`] where whose range it is, is not known.
pub fn range_part(part: &str) -> Fault {
    Fault {
        plain: format!("{} is not a hand or a range.", quoted(part)),
        ..range_text("", "range", part)
    }
}

pub fn range_off_board(who: &str, field: &str) -> Fault {
    say(
        Code::RangeOffBoard,
        format!("{who} has no hands left: every hand in the range uses a card of the board."),
        "Add other hands to the range, or change the board.",
    )
    .field(field)
}

/// `why`: the reason as a clause ("every hand of OOP shares a card with every hand of IP").
pub fn no_deal(players: usize, why: &str) -> Fault {
    let who = match players {
        2 => "The two players can never both have a hand here",
        3 => "The three players can never all have a hand here",
        _ => "The players can never all have a hand here",
    };
    say(
        Code::NoDeal,
        format!("{who}: {why}."),
        "Widen one of the ranges, or change the board.",
    )
    .field("ranges")
}

/// As [`no_deal`], where the folded players' cards are the reason.
pub fn no_deal_folded(players: usize, why: &str) -> Fault {
    no_deal(players, why)
        .field("bunching")
        .fix("Widen the range, change the folded players' ranges, or turn bunching off.")
}

pub fn board(problem: &str) -> Fault {
    say(
        Code::Board,
        problem,
        "Pick 3 cards for a flop, 4 for a turn or 5 for a river, each card once.",
    )
    .field("board")
}

pub const WRITE_BOARD: &str = "Write the board like Kh7d2c.";

/// A text that is no board, or has commas in it.
pub fn board_unread(text: &str) -> Fault {
    board(&format!("\"{}\" is not a board.", text.trim())).fix(WRITE_BOARD)
}

// ---------------------------------------------------------------- pot, stacks, blinds, sizes, rake

pub fn pot() -> Fault {
    say(
        Code::Stacks,
        "The pot has to be above 0.",
        "Enter the pot in big blinds.",
    )
    .field("pot")
}

pub fn stack() -> Fault {
    say(Code::Stacks, "The effective stack has to be above 0.", "Enter what the shorter stack has left, in big blinds. With nothing left there is nothing to solve.").field("stack")
}

pub fn seat_stacks() -> Fault {
    say(
        Code::Stacks,
        "Every player needs a stack above 0.",
        "Enter a stack for each seat, or remove the seat.",
    )
    .field("stacks")
}

pub fn players() -> Fault {
    say(
        Code::Stacks,
        "A hand needs 2 to 10 players.",
        "Add or remove a seat.",
    )
    .field("stacks")
}

pub fn no_decision() -> Fault {
    say(
        Code::Stacks,
        "Nobody has a decision in this hand: the blinds and antes put everyone all-in.",
        "Lower the blinds or the ante, or raise the stacks.",
    )
    .field("stacks")
}

/// `field`: "big_blind", "small_blind" or "ante", as the operation names it.
pub fn ante(field: &str) -> Fault {
    say(
        Code::Blinds,
        "The ante is not said in full.",
        "Give its size (0 for none) and, above 0, who posts it.",
    )
    .field(field)
}

pub fn max_bet(cap: &str) -> Fault {
    say(Code::Blinds, "The largest bet is less than a big blind.", "No bet can be smaller than one big blind: enter a larger limit, or leave it blank.").field(format!("caps.{cap}"))
}

pub fn min_bet() -> Fault {
    say(Code::Blinds, "The smallest bet is less than a big blind.", "The smallest bet in no-limit hold'em is one big blind: leave it blank, or enter a larger one.").field("caps.min_bet")
}

/// A hand-history text with no hand in it that is read; `cash`: it has cash hands.
pub fn no_hands(cash: bool) -> Fault {
    let (plain, fix) = if cash {
        ("These are cash hands, and only tournament hands are read.", "Use the hand histories of tournaments.")
    } else {
        ("No hand could be read from this text.", "Use whole hand histories, as the poker room writes them. Import says which rooms are read.")
    };
    say(Code::BadRequest, plain, fix).field("text")
}

pub fn small_over_big() -> Fault {
    say(Code::Blinds, "The small blind is larger than the big blind.", "Enter the small blind first, then the big blind.").field("small_blind")
}

pub fn blinds(field: &str) -> Fault {
    say(
        Code::Blinds,
        "The blinds or the ante cannot be used.",
        "The big blind has to be above 0, the small blind and the ante 0 or more.",
    )
    .field(field)
}

pub fn icm_stacks_short() -> Fault {
    say(
        Code::Stacks,
        "One player's stack is smaller than the effective stack.",
        "The effective stack is the shorter of the two: lower it, or raise that player's stack.",
    )
    .field("table.stacks")
}

/// `field`: "table.other_stacks" (a postflop spot) or "equity.other_stacks" (a hand).
pub fn other_stacks(field: &str) -> Fault {
    say(
        Code::Stacks,
        "A stack of the other players cannot be used.",
        "Enter every other stack as a number of 0 or more, with commas between them.",
    )
    .field(field)
}

/// Tournament ICM by DE-ICM with a stack under a billionth of the `largest` ones together: the error's text too, the same in every operation.
#[track_caller]
pub fn stacks_too_far_apart(who: &str, has: f64, largest: usize, together: f64, field: &str) -> Error {
    let (few, chips) = (["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"][largest.min(10)], if has == 1.0 { "chip" } else { "chips" });
    let plain = format!("{who} has {} {chips} and the {few} largest stacks have {} together.", amount(has), amount(together));
    let fix = "Tournament ICM is exact only up to a billion to one. Check the stack for a typo, or choose \"As HRC\".";
    let text = format!("{plain} {fix}");
    say(Code::Stacks, plain, fix).field(field).error(text)
}

/// Chips with commas between the thousands, to a millionth.
fn amount(chips: f64) -> String {
    let text = format!("{chips:.6}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match part.trim_end_matches('0') {
        "" => out,
        part => format!("{out}.{part}"),
    }
}

/// `place`: whose size on which street ("OOP's bet on the river").
pub fn bet_size(text: &str, place: &str, field: &str) -> Fault {
    say(
        Code::BetSize,
        format!("{} is not a size ({place}).", quoted(text)),
        "Write sizes as % of the pot, like 33 or 75, and a for all-in, with commas between them.",
    )
    .field(field)
}

pub fn preflop_size(text: &str) -> Fault {
    say(
        Code::BetSize,
        format!("{} is not a preflop size.", quoted(text)),
        "Write 2.5bb for an amount, 3x for a multiple, 75% for a share of the pot, or all-in.",
    )
    .field("tree")
}

/// A preflop tree past what an engine builds. `fewer`: "raise sizes".
pub fn tree_too_large(fewer: &str) -> Fault {
    say(Code::BetSize, "This hand has too many lines to solve.", format!("Give fewer {fewer}, or allow fewer players in a pot.")).field("tree")
}

pub fn rake() -> Fault {
    say(
        Code::Rake,
        "The rake has to be at least 0% and under 100%, and its cap 0 or more.",
        "Check the rake and the cap.",
    )
    .field("rake")
}

pub fn rake_and_prizes() -> Error {
    const WHY: &str = "Rake is for cash games; a tournament with prizes has none.";
    say(Code::Rake, WHY, "Take the rake out, or choose chip EV.").field("rake").error(WHY)
}

// ---------------------------------------------------------------- tournaments

/// `field`: "equity.payouts", or "payouts" where an operation takes them bare.
pub fn payouts(field: &str) -> Fault {
    say(
        Code::Payouts,
        "The payouts are missing or cannot be used.",
        "Enter the prizes, first place first, each 0 or more, with commas between them.",
    )
    .field(field)
}

/// FGS and the continuation model with three or more players at the table and no seating.
pub fn seating() -> Fault {
    say(
        Code::Seating,
        "This model plays the next hands too, so it has to know who sits where.",
        "Enter everyone's stack by seat, or choose ICM.",
    )
    .field("equity")
}

/// Players listed in another order than their positions act in after the flop.
pub fn seats_order() -> Fault {
    say(Code::Seating, "The player who acts first after the flop has to come first.", "Swap the two positions, with their ranges.").field("seats")
}

/// The same of the two blinds, where nobody said how many were dealt in.
pub fn seats_order_of_the_blinds() -> Fault {
    say(
        Code::Seating,
        "The small blind acts first after the flop at a table of three or more, the big blind heads-up.",
        "Heads-up: set \"Players at the table\" to 2. Else swap the two positions, with their ranges.",
    )
    .field("seats")
}

/// Positions that the table does not have, or that two players share.
pub fn seats_of_the_table() -> Fault {
    say(Code::Seating, "These positions do not fit the table.", "Choose other positions, or change \"Players at the table\".").field("seats")
}

pub fn fgs_depth() -> Fault {
    say(
        Code::FgsDepth,
        "FGS can look 0 to 20 hands ahead.",
        "Set the FGS depth to a whole number from 1 to 20, or to Auto.",
    )
    .field("equity.depth")
}

// ---------------------------------------------------------------- bunching

/// `error`: what reading it said.
pub fn folded_range(seat: &str, error: &str) -> Fault {
    let why = super::of(error)
        .filter(|f| f.code == Code::RangeText)
        .map_or(".".to_string(), |f| format!(": {}", f.plain));
    say(
        Code::Bunching,
        format!("The folded range of {seat} cannot be read{why}"),
        "Take the folded ranges from a preflop solve or the charts again, or turn bunching off.",
    )
    .field("bunching")
}

pub fn folded_board() -> Fault {
    say(
        Code::Bunching,
        "This board cannot come: the folded players always hold one of its cards.",
        "Change the board or the folded players' ranges, or turn bunching off.",
    )
    .field("bunching")
}

pub fn exact_bunching(gb: f64, limit_gb: f64) -> Fault {
    say(Code::Memory, format!("Exact bunching needs {gb:.1} GB for this spot, more than the {limit_gb:.1} GB it may use."), "Set bunching to On or Separable, or start on the turn or river.").field("bunching")
}

// ---------------------------------------------------------------- the machine

/// A postflop tree over the memory it may use, in megabytes.
pub fn memory(need_mb: f64, limit_mb: f64) -> Fault {
    say(
        Code::Memory,
        format!(
            "This spot needs about {} of memory and {} can be used.",
            size(need_mb),
            size(limit_mb)
        ),
        "Use fewer bet and raise sizes, narrower ranges, or start on the turn or river.",
    )
    .field("bets")
}

pub fn memory_preflop(need_mb: f64, limit_mb: f64) -> Fault {
    say(
        Code::Memory,
        format!("This tree needs about {} of memory and {} can be used.", size(need_mb), size(limit_mb)),
        "Use fewer sizes, fewer players to the flop, or a smaller abstraction, or solve it without play after the flop.",
    )
    .field("tree")
}

/// A saved file that does not fit.
pub fn memory_file(need_mb: f64, limit_mb: f64) -> Fault {
    say(
        Code::Memory,
        format!("This file needs about {} of memory to open and {} can be used.", size(need_mb), size(limit_mb)),
        "Close other spots and programs, allow Theta more memory, or open it on a computer that has more.",
    )
}

pub fn gpu() -> Fault {
    say(
        Code::Gpu,
        "This solve may only run on a GPU, and Theta cannot use one here.",
        // Set for every solve, it is what "let Theta choose" would run into again.
        if crate::environment::DEVICE.get() == Some(crate::device::Wanted::GpuOnly) {
            "Use the CPU, or start Theta without the setting THETA_DEVICE: the answer is the same, only slower."
        } else {
            "Let Theta choose the device, or use the CPU: the answer is the same, only slower."
        },
    )
    .field("device")
}

// ---------------------------------------------------------------- nodelocks and player models

pub fn strategy_only() -> Fault {
    say(
        Code::StrategyOnly,
        "This file was saved small: it holds the strategies to study, not what a solve goes on from.",
        "Solve the spot again from the start, then go on.",
    )
}

pub fn storage_lock() -> Fault {
    say(
        Code::StorageLock,
        "This spot was solved in a smaller storage to save memory, and that storage cannot hold a nodelock or a player model.",
        "Solve it again with fewer bet sizes or narrower ranges, so that it fits in full, then lock.",
    )
}

pub fn lock_without_hands() -> Fault {
    say(
        Code::Nodelock,
        "No hand gets to this decision, so there is no range whose frequency could be set.",
        "Nodelock an earlier decision so that hands get here, or give the hands here a strategy of their own.",
    )
    .field("frequency")
}

pub fn lock_frequency() -> Fault {
    say(
        Code::Nodelock,
        "Each frequency has to be between 0% and 100%, and all of them together no more than 100%.",
        "Enter how often the action is taken.",
    )
    .field("frequency")
}

pub fn lock_action(name: &str, actions: &str) -> Fault {
    say(
        Code::Nodelock,
        format!("There is no {} at this decision.", quoted(name)),
        format!("The actions here are {actions}."),
    )
    .field("action")
}

pub fn no_model(name: &str) -> Fault {
    say(
        Code::Model,
        format!("There is no player model called {}.", quoted(name)),
        "Choose one from the list, or make it on the Models page.",
    )
    .field("model")
}

pub fn preset_model(name: &str) -> Fault {
    say(
        Code::Model,
        format!(
            "{} is one of Theta's own models and cannot be changed.",
            quoted(name)
        ),
        "Copy it and edit the copy.",
    )
    .field("name")
}

// ---------------------------------------------------------------- what is no longer there, files

pub fn spot_gone() -> Fault {
    say(
        Code::Gone,
        "The solved spot is no longer open.",
        "Solve it again, or open its saved file.",
    )
}

pub fn hand_gone() -> Fault {
    say(
        Code::Gone,
        "This hand is no longer open: it was closed, or Theta was restarted.",
        "Solve it again, or open its saved file.",
    )
}

pub fn job_gone() -> Fault {
    say(
        Code::Gone,
        "This solve is lost: Theta was restarted, or its answer was not asked for in time.",
        "Solve it again.",
    )
}

pub fn match_gone() -> Fault {
    say(
        Code::Gone,
        "This match is no longer there.",
        "Start a new one.",
    )
}

fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(path)
}

/// The error of a file a person named that could not be opened.
#[track_caller]
pub fn unopened(path: impl std::fmt::Display, why: std::io::Error) -> Error {
    let path = path.to_string();
    file(&path, &why).error(format!("{path}: {why}")).caused_by(why)
}

/// A file that could not be opened.
pub fn file(path: &str, e: &std::io::Error) -> Fault {
    match e.kind() {
        std::io::ErrorKind::NotFound => say(
            Code::FileMissing,
            format!("{} is not there.", name_of(path)),
            "It may have been moved, renamed or deleted: choose it again.",
        ),
        std::io::ErrorKind::PermissionDenied => say(
            Code::FileOutside,
            format!("Theta may not read {}.", name_of(path)),
            "Give yourself read access to the file, or move it to the Theta folder.",
        ),
        _ => file_unreadable(path),
    }
    .field("path")
}

pub fn file_unreadable(path: &str) -> Fault {
    say(
        Code::FileUnreadable,
        format!(
            "{} cannot be read: it is damaged, or not a file Theta opens.",
            name_of(path)
        ),
        "Open a .theta, .hrcz, .hrcv, .json or .cfr file.",
    )
    .field("path")
}

/// The words for a file that lacks what files say now: `kept` since, and the `way` out.
#[track_caller]
pub fn earlier_theta(kept: &str, way: &str) -> Error {
    file_version(Some(false)).error(format!("saved by an earlier Theta, before files kept {kept}: {way}"))
}

pub fn file_version(newer: Option<bool>) -> Fault {
    let by = match newer {
        Some(true) => "a newer version of Theta",
        Some(false) => "an older version of Theta",
        None => "another version of Theta",
    };
    let fix = if newer == Some(true) {
        "Update Theta, then open it again."
    } else {
        "Solve the spot again and save it with this version."
    };
    say(
        Code::FileVersion,
        format!("This file was saved by {by}, and this one cannot read it."),
        fix,
    )
    .field("path")
}

/// `.cfr` files are parked (owner, 2026-12-26; docs/reference/cfr-parked.md): the code stays, and every way in asks here for its words.
pub fn cfr_parked() -> Fault {
    say(
        Code::FileParked,
        "Theta does not open or save .cfr files for now.",
        "Save as .theta: one file with everything in it.",
    )
    .field("path")
}

/// [`cfr_parked`] as the error of an operation on `what` (a path, a command).
#[track_caller]
pub fn cfr_refused(what: &str) -> Error {
    cfr_parked().error(format!("{what}: Theta does not open or save .cfr files for now. Save as .theta: one file with everything in it"))
}

/// Reports are not saved to files (owner, 2026-12-26; docs/reference/reports-parked.md): the code stays, and every way in asks here for its words.
pub fn reports_parked() -> Fault {
    say(Code::FileParked, "Theta does not save reports to a file for now.", "Export the numbers as CSV.").field("path")
}

/// [`reports_parked`] as the error of an operation on `what` (a path).
#[track_caller]
pub fn report_refused(what: &str) -> Error {
    reports_parked().error(format!("{what}: Theta does not save reports to a file for now. Export the numbers as CSV"))
}

/// A `.cfr` alone: PioSOLVER's own, or one parted from its settings. `beside`: a settings file is there and does not say how the spot was set up.
pub fn file_settings(path: &str, beside: bool) -> Fault {
    let name = name_of(path);
    let what = if beside {
        format!("The settings beside {name} ({name}.theta.json) do not say how the spot was set up.")
    } else {
        format!("Theta needs the settings file it writes beside a .cfr, and {name}.theta.json is not there.")
    };
    say(
        Code::FileSettings,
        what,
        "Put that file next to the .cfr, or enter the spot and press Solve.",
    )
    .field("path")
}

/// The tree of the file is not the one its settings give today.
pub fn file_tree() -> Fault {
    say(
        Code::FileTree,
        "This file was solved with other bet sizes than its settings give in this version of Theta, so its answers cannot be shown.",
        "Enter the spot again and press Solve, then save it anew.",
    )
    .field("path")
}

/// `page`: where the app opens it, None where it cannot.
pub fn file_kind(what: &str, page: Option<&str>) -> Fault {
    let fix = match page {
        Some(p) => format!("Open it on the {p} page."),
        None => "The app has no page for these yet.".into(),
    };
    say(Code::FileKind, format!("This file holds {what}."), fix).field("path")
}

pub fn file_outside(folder: &str) -> Fault {
    say(
        Code::FileOutside,
        "Theta may only use files in its own folder.",
        format!("Move the file into {folder}, or choose a place in it."),
    )
    .field("path")
}

// ---------------------------------------------------------------- not the user's doing

pub fn stopped() -> Fault {
    say(
        Code::Stopped,
        "Stopped before there was a strategy to show.",
        "Solve again when you are ready.",
    )
}

pub fn fit_stopped() -> Fault {
    say(
        Code::Stopped,
        "Stopped before the fit had its number: nothing is nodelocked.",
        "Nodelock again when you are ready, or choose the fit by EV, which needs no solve.",
    )
}

pub fn no_flops() -> Fault {
    say(
        Code::Board,
        "The report has no flops to solve.",
        "Choose a set of flops, or give at least one.",
    )
    .field("flops")
}

/// A storage of that name there is none (`known`: those there are).
pub fn storage(name: &str, known: &str) -> Fault {
    say(
        Code::BadRequest,
        format!("There is no storage called {}.", quoted(name)),
        format!("Leave the storage to Theta, or choose one of {known}."),
    )
    .field("storage")
}

pub fn estimate() -> Fault {
    say(
        Code::BadRequest,
        "Only a hand with play after the flop, or a sampled one, has an estimate.",
        "Solve it: a push or fold hand takes seconds.",
    )
    .field("estimate_only")
}

pub fn bad_request() -> Fault {
    say(Code::BadRequest, "Theta could not use one of the values it was sent.", "Check the fields for a blank or a word where a number belongs. If they are all right, this is a bug: the details say where.")
}

/// Files that one call would write over without a word.
pub fn files_there(paths: &[&str]) -> Fault {
    let names: Vec<&str> = paths.iter().map(|path| name_of(path)).collect();
    let (exist, they_are) = if names.len() == 1 { ("exists", "it is") } else { ("exist", "they are") };
    say(Code::FileThere, format!("{} {exist} already.", names.join(" and ")), format!("Choose another name, or say that {they_are} to be replaced."))
}

/// A value outside what its field takes. `name`: the field's, `what`: "must be at least 0, not -1" (for a person without what was given, which can be code). `advice`: ": write 1.5, without quotes", or nothing.
pub fn value(name: &str, what: &str, advice: &str) -> Fault {
    let plain = |text: &str| text.replace('_', " ");
    let (name, what) = (plain(name), plain(what.split(", not ").next().unwrap_or(what)));
    let name = name.chars().take(1).flat_map(char::to_uppercase).chain(name.chars().skip(1)).collect::<String>();
    say(Code::Value, format!("{name} {what}{advice}."), "Change it and try again.")
}

pub fn broke_down() -> Fault {
    say(Code::BrokeDown, "The solve went wrong and its strategy cannot be trusted, so none is shown.", "Solve it again; if it happens again, change a bet size or a range a little, and report it with the details.")
}

pub fn internal() -> Fault {
    say(
        Code::Internal,
        "Something went wrong inside Theta. This is a bug, not your settings.",
        "Try again. If it happens again, report it with the details.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_too_small_for_tournament_icm() {
        let said = stacks_too_far_apart("Seat 4", 1.0, 10, 1.5e9, "stacks.3");
        assert_eq!(said.to_string(), "Seat 4 has 1 chip and the ten largest stacks have 1,500,000,000 together. Tournament ICM is exact only up to a billion to one. Check the stack for a typo, or choose \"As HRC\".");
        let fault = said.fault().unwrap();
        assert_eq!((fault.field.as_deref(), fault.code), (Some("stacks.3"), Code::Stacks));
        assert_eq!([amount(0.01), amount(1234.5), amount(999.0), amount(1000.0)], ["0.01", "1,234.5", "999", "1,000"]);
    }

    /// Whole sentences without a trace of code: every constructor, with ordinary values.
    #[test]
    fn plain_words() {
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        let all = [
            range_empty("OOP", "oop_range"),
            range_text("IP", "ip_range", "8zz"),
            range_part("top"),
            range_off_board("OOP", "oop_range"),
            no_deal(3, "every hand of BB shares a card with every hand of BTN"),
            no_deal_folded(2, "the folded players always hold an ace"),
            board("A card is on the board twice."),
            pot(),
            stack(),
            seat_stacks(),
            players(),
            no_decision(),
            blinds("ante"),
            icm_stacks_short(),
            other_stacks("table.other_stacks"),
            bet_size("abc", "OOP's bet on the river", "bets.river.bet"),
            preflop_size("abc"),
            rake(),
            payouts("equity.payouts"),
            seating(),
            fgs_depth(),
            folded_range("CO", "no error of a range"),
            folded_board(),
            exact_bunching(9.0, 4.0),
            memory(1400.0, 300.0),
            memory_preflop(1400.0, 300.0),
            memory_file(1400.0, 300.0),
            gpu(),
            storage_lock(),
            strategy_only(),
            lock_frequency(),
            lock_action("b99", "Check, All-in"),
            no_model("nit2"),
            preset_model("nit"),
            spot_gone(),
            hand_gone(),
            match_gone(),
            file("/a/b.theta", &missing),
            file_unreadable("b.theta"),
            file_version(None),
            file_version(Some(true)),
            file_tree(),
            cfr_parked(),
            reports_parked(),
            file_settings("/a/b.cfr", false),
            file_settings("/a/b.cfr", true),
            file_kind("a 3-way pot", Some("3-way")),
            file_kind("a postflop spot", Some("Postflop")),
            file_outside("/theta"),
            stopped(),
            bad_request(),
            broke_down(),
            files_there(&["b.theta"]),
            files_there(&["b.theta", "b.hrcv"]),
            value("max_iterations", "must be at least 0, not -1", ""),
            internal(),
        ];
        for f in all {
            let fix = f.fix.clone().unwrap();
            for s in [&f.plain, &fix] {
                assert!(
                    s.ends_with('.')
                        && s.starts_with(|c: char| c.is_uppercase() || c == '"' || c == 'b'),
                    "{s}"
                );
                for code in [
                    "_",
                    "{",
                    "NaN",
                    "undefined",
                    "null",
                    "::",
                    "\\",
                    "f32",
                    "16bit",
                    "argument",
                    "nash",
                ] {
                    assert!(!s.contains(code), "{code} in: {s}");
                }
            }
        }
        assert_eq!(
            memory(1400.0, 300.0).plain,
            "This spot needs about 1.4 GB of memory and 300 MB can be used."
        );
        assert_eq!(file("/a/b.theta", &missing).code, Code::FileMissing);
    }
}
