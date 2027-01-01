//! Every word of a two-player file, one after the other: taken away, misspelled, of another kind, impossible, and with a name nobody knows beside it. Each is
//! refused with its name and the file's, or it is on the list here with its reason. (Three and more players, and before the flop: theta-api
//! `tests/words_of_a_file.rs`.)

use super::*;
use theta_runtime::{stored::mangled, words::all_refused};

/// What passes.
const PASSED: &[(&str, &str)] = &[
    // Names a newer Theta may add: told by the answer (`file_info.not_known_here`), refused where the writer says that they are needed (`needs`).
    ("zzz: unknown", "beside all"), ("method.zzz: unknown", "beside the method"), ("layout.zzz: unknown", "beside the layout"), ("settings.zzz: unknown", "beside the settings"),
    ("settings.target.zzz: unknown", "beside the target"), ("settings.results.zzz: unknown", "beside the results"), ("settings.pot_worth.zzz: unknown", "beside what the pot is worth"),
    // For people alone: nothing opens or solves by them.
    ("game.", "the game in words; the spot is built from settings.inputs"), ("tournament.", "the tournament in words; a contradiction to the settings is told"),
    ("solved_with", "the machines it ran on"), ("writer: impossible", "free text; a newer version in it is told"), ("written_as: impossible", "free text"),
    ("layout.", "how the records lie, for other programs; the order of the hands, read here, is refused"),
    ("settings.stale: impossible", "free text: why"), ("settings.played_as_model.name: impossible", "a name somebody typed"),
    ("settings.ladders[0].name: impossible", "a name somebody typed"), ("settings.ladders[0].line: impossible", "a line in words"),
    ("settings.ladders[0].from", "actions in short"), ("settings.ladders[0].to: impossible", "an action in short"), ("settings.ladders[0].accuracy_from: impossible", "words: whose number it was"),
    ("settings.ladders[0]*.label: impossible", "an action in words"), ("settings.ladders[0]*.short: impossible", "an action in short"), ("settings.ladders[0]*.token: impossible", "an action's name"),
    ("settings.ladders[0]*.action: impossible", "an action in short"), ("settings.ladders[0]*.line: impossible", "a line in words"), ("settings.ladders[0]*.at: impossible", "words: before or after the leak"),
    ("settings.ladders[0]*.seat: impossible", "a seat's name"), ("settings.ladders[0]*.seat: missing", "said where it is known"),
    // A record of what was measured then: EVs are of any sign, and which hands a player had there is nowhere else to compare with.
    ("settings.ladders[0]*.game_value[*]: impossible", "EVs"), ("settings.ladders[0]*.node_ev[*]: impossible", "EVs"), ("settings.ladders[0]*.node_ev_change[*]: impossible", "differences"),
    ("settings.ladders[0]*.change[*]: impossible", "differences"), ("settings.ladders[0]*.change: impossible", "a difference"), ("settings.ladders[0]*.grid.*: missing", "a hand of the grid"),
    // As typed, to fill the form: what a call may leave out. The game and its prizes are settings.inputs'.
    ("settings.spot.bets.", "sizes in any of a call's forms; the tree is settings.inputs.tree"), ("settings.spot.caps.min_bet", "the big blind, filled in; the tree is settings.inputs.tree"),
    ("settings.spot.equity.payouts[", "the amounts are settings.inputs.payoffs'"),
    ("settings.spot.table.other_stacks[", "the amounts are settings.inputs.payoffs'"), ("settings.spot.bunching.folded[0].seat", "a name; the cards are settings.inputs.bunching's"),
    ("settings.spot.bunching.counting: missing", "a call may leave it out; how it was counted is settings.inputs.bunching.counted"),
    ("settings.spot.bunching.folded[0]: missing", "the folds are settings.inputs.bunching's"),
    // Records: which nodelocks only keep earlier play (the app groups them), and what a ladder measured then.
    ("settings.held[0]: missing", "a grouping of the nodelocks"), ("settings.ladders[0]: missing", "a record"), ("settings.ladders[0]*[0]: missing", "a record"),
    ("settings.inputs.tree.bets[", "refused: another tree than the numbers'"),
    // Refused, in the words for whoever has a file of another game; the file's name is there, and what it is of.
    ("settings.inputs.poker_game: impossible", "\"does not solve ...\""), ("settings.inputs.betting: impossible", "\"does not solve ...\""),
    ("settings.inputs.payoffs.model.payouts[", "refused by the fingerprint: any prizes are possible ones"),
    // Told, not refused: a file whose numbers this Theta counts otherwise opens, and says so.
    ("settings.results.", "compared with what is measured on opening"), ("settings.pot_worth.", "compared with what this Theta pays"),
];

#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_wrong_word_is_refused_by_its_name() {
    let dir = theta_runtime::tempdir::TempDir::new("words");
    let (file, bad) = (dir.path().join("good.theta").display().to_string(), dir.path().join("bad.theta").display().to_string());
    let on = |more: Value| {
        let mut a = json!({"handle": "words"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    solve(&on(json!({"board": "Ks7s2c4c9h", "pot": 100, "stack": 250, "ante": 3, "ante_type": "bb_ante_first", "big_blind": 20, "small_blind": 10, "oop_range": "TT+,AQs+,87s", "ip_range": "99+,AJs+,KQs",
        "seats": {"oop": "BB", "ip": "BTN"}, "bunching": {"folded": [{"seat": "SB", "range": "72o"}], "method": "marginal"}, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"other_stacks": [300]},
        "device": "cpu", "threads": 1, "bets": {"river": {"bet": "50", "raise": "60"}}, "accuracy": 0.3, "max_iterations": 300, "time_limit": 600, "check_every": 20}))).unwrap();
    ladder::call("postflop_ladder", &on(json!({"line": "check, bet 50", "leak": "overfold", "steps": [10], "keep_trees": false}))).unwrap().unwrap();
    as_model::run(&on(json!({"model": {"name": "my villain", "postflop": {"river": {"fold_to_bet": 0.6}}}, "player": "ip", "fit": "scale", "max_iterations": 0}))).unwrap();
    lock(&on(json!({"line": "check, bet 50", "strategy": {"all": [0.4, 0.3, 0.3]}, "earlier": "line", "max_iterations": 0}))).unwrap();
    exploit::call("postflop_incentives", &on(json!({"line": "check", "incentives": [1, 0], "max_iterations": 0})));
    save(&json!({"handle": "words", "save": file})).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let mut words = Value::Null;
    mangled::meta(&bytes, |m| words = m.clone());
    let refused = all_refused(&words, "bad.theta", PASSED, &mut |w| {
        std::fs::write(&bad, mangled::meta(&bytes, |m| *m = w.clone())).unwrap();
        Ok(load_spot(&bad, false, false, None).map(drop)?)
    });
    assert!(refused.is_empty(), "{} of them:\n{}", refused.len(), refused.join("\n"));
}

/// What was typed is in the files of before 2026-12-29 as it was typed: another word for a value is read as its name.
#[test]
#[cfg_attr(miri, ignore = "solves a river: too slow under Miri")]
fn a_file_with_the_words_that_were_typed_opens() {
    let dir = theta_runtime::tempdir::TempDir::new("typed-words");
    let (file, old) = (dir.path().join("new.theta").display().to_string(), dir.path().join("old.theta").display().to_string());
    solve(&json!({"board": "Ks7s2c4c9h", "pot": 100, "stack": 250, "ante": 0, "oop_range": "TT+", "ip_range": "99+", "device": "cpu", "threads": 1, "max_iterations": 20, "accuracy": 0,
        "handle": "typed", "save": file, "cfr_variant": "DCFR_G4", "mode": "Exact"})).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let put = |variant: &str, mode: &str| {
        std::fs::write(&old, mangled::meta(&bytes, |m| {
            assert_eq!((&m["settings"]["spot"]["cfr_variant"], &m["settings"]["spot"]["mode"]), (&json!("dcfr-g4"), &json!("default")));
            (m["settings"]["spot"]["cfr_variant"], m["settings"]["spot"]["mode"]) = (json!(variant), json!(mode));
        })).unwrap();
        load_spot(&old, false, false, None).map(|s| json!(s.kept.typed.unwrap()))
    };
    for (variant, mode) in [("dcfr-g4", "default"), ("dcfr_g4", "exact"), (" DCFR-G4", "Default ")] {
        let typed = put(variant, mode).unwrap();
        assert_eq!((&typed["cfr_variant"], &typed["mode"]), (&json!("dcfr-g4"), &json!("default")), "{variant}, {mode}");
    }
    assert!(put("dcfr-g5", "default").err().unwrap().contains("settings.spot.cfr_variant: unknown cfr variant 'dcfr-g5'"));
}
