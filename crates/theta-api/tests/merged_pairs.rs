//! Features of the third merge of 2026-12-24, turned on together (results/merge_2026-12-24c): amounts finer than a hundredth
//! of a chip with the TDA's re-open rule before the flop and in 3-way pots after it, with the seats, FGS, the continuation model's dead small
//! blind and tournament ICM of a 2-way spot; and the default t^4 of a turn with nodelocks, dead-card rivers and head starts
//! through the API. The reference of a fine hand is the same hand in chips 100 times larger. Antes as said in each test.

use serde_json::{json, Value};
use theta_api::postflop::multiway;
use theta_postflop::multiway::tree::{build, find_mut, Act};
use theta_preflop::compat::{self, Compat};
use theta_study::spots::blinds::Blinds;
use theta_study::spots::icm::{finer_than_hundredths, Payoffs, TableArgs};

fn call(op: &str, args: &Value) -> Value {
    compat::set(Compat::Fixed);
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op} {args}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// `2.995` for 299.5 / 100, without the double's own error.
fn chips(x: f64, scale: f64) -> f64 {
    (x * scale * 1e6).round() / 1e6
}

/// HJ raises to 2bb, a full raise of 1bb. All-ins to 2.995bb leave him facing 0.995bb: call or fold. Counted in hundredths
/// the all-in was 3bb and gave him a raise. Both engines; blinds 0.5 / 1, no ante, chip EV.
#[test]
fn an_all_in_half_a_hundredth_short_does_not_reopen() {
    let source = "function getSizingsPreflop(ctx) { return ctx.getBetCount() < 2 ? ctx.sizingsPreflop('2bb, all-in') : ctx.sizingsPreflop('all-in'); }
        function canFlatCallPreflop(ctx) { return true; } function hasNextStreetBetting(ctx) { return false; } function getSizingsPostflop(ctx) { return []; }";
    let hand = |stacks: [f64; 5], scale: f64| {
        json!({"stacks": stacks.map(|s| chips(s, scale)), "big_blind": scale, "small_blind": 0.5 * scale, "ante": 0, "max_active": 4,
            "engine": "monte_carlo", "iterations": 2000, "seed": 1, "threads": 1, "tree": {"type": "script", "source": source}})
    };
    let raises = |stacks: [f64; 5], scale: f64, line: &str| {
        let out = call("tree_preview", &json!({"nash": hand(stacks, scale), "lines": true}));
        assert!(out.get("warnings").is_none(), "{}", out["warnings"]);
        // A decision is "[line]|seat|[action];[action]..".
        let here = out["lines"].as_array().unwrap().iter().find_map(|l| l.as_str().unwrap().strip_prefix(&format!("[{line}]|0|")).map(String::from));
        here.unwrap_or_else(|| panic!("no decision of the HJ after [{line}]")).contains("[R")
    };
    // One short all-in, which the BTN calls; and two that add up (the CO's 2.5bb, called by the BTN, then the SB's).
    let one = |s: f64| [50.0, s, 50.0, 50.0, 50.0];
    let two = |s: f64| [50.0, 2.5, 50.0, s, 50.0];
    for (short, may) in [(2.995, false), (3.0, true), (3.005, true)] {
        assert_eq!(raises(one(short), 1.0, &format!("R2, R{short}, C{short}, F, F")), may, "one all-in to {short}bb");
        assert_eq!(raises(one(short), 100.0, &format!("R200, R{0}, C{0}, F, F", chips(short, 100.0))), may, "{short}bb in larger chips");
        let line = format!("R2, R2.5, C2.5, R{short}, F");
        assert_eq!(raises(two(short), 1.0, &line), may, "two all-ins, the second to {short}bb");
        let line = format!("R200, R250, C250, R{}, F", chips(short, 100.0));
        assert_eq!(raises(two(short), 100.0, &line), may, "{short}bb in larger chips");
        // The solves too, to the bit. (With 3bb every amount is whole hundredths: that hand is counted as it always was, 100 times
        // coarser than its hundredfold, so a sampled solve of it shares pots out by other odd units.)
        if short == 3.0 {
            continue;
        }
        let [a, b] = [1.0, 100.0].map(|scale| call("nash", &hand(two(short), scale)));
        for (x, y) in a["ev"].as_array().unwrap().iter().zip(b["ev"].as_array().unwrap()) {
            assert_eq!(f(x), f(y) / 100.0, "{} and {}", a["ev"], b["ev"]);
        }
    }
    // The enumerated engine: the same tree in both, whatever the count.
    let jam_tree = |scale: f64| {
        json!({"stacks": two(2.995).map(|s| chips(s, scale)), "big_blind": scale, "small_blind": 0.5 * scale, "ante": 0, "iterations": 20, "max_active": 3,
            "tree": {"type": "general", "sizes_open_others": "2bb"}, "bunching": "none"})
    };
    let [a, b] = [1.0, 100.0].map(|scale| call("nash", &jam_tree(scale)));
    assert_eq!(a["ev"].as_array().unwrap().iter().map(f).collect::<Vec<_>>(), b["ev"].as_array().unwrap().iter().map(|y| f(y) / 100.0).collect::<Vec<_>>());
}

/// The same after the flop, 3-way: a bet of 2 into 8, an all-in to 3.995 (1.995 more), a call. The bettor faces less than a
/// full raise. No ante; the pot is dead money.
#[test]
fn a_3way_all_in_half_a_hundredth_short_does_not_reopen() {
    compat::set(Compat::Fixed);
    let may = |short: f64, scale: f64| {
        let x = |c: f64| chips(c, scale);
        let player = |stack: f64| json!({"stack": x(stack), "invested": x(2.0), "range": "AA,KK,QQ"});
        let args = json!({"board": "Kc Qd 7h 4s 2c", "pot": x(8.0), "ante": 0, "round_to": x(0.005), "players": [player(40.0), player(short), player(40.0)],
            "big_blind": x(1.0), "bets": {"bet": [25], "raise": [60], "allin": true}});
        let parsed = multiway::parse(&args).unwrap();
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        let mut tree = build(&parsed.cfg, 1_000_000).unwrap();
        let line = format!("b{}-b{}-c", x(2.0), x(short));
        let node = find_mut(&mut tree.root, &line, parsed.cfg.chip).unwrap();
        (node.player, node.actions.iter().any(|a| matches!(a, Act::Bet(_))))
    };
    // With the switch off any raise opens it again, as before.
    for (short, open) in [(3.995, !theta_runtime::rules::TDA_RAISES), (4.0, true)] {
        for scale in [1.0, 100.0] {
            assert_eq!(may(short, scale), (0, open), "all-in to {short}, chips x {scale}");
        }
    }
}

const TABLE: [f64; 4] = [9.0625, 14.125, 11.0, 5.03125];

/// The BB (OOP, the last seat) against the BTN; blinds 0.5 / 1, the ante given.
fn blinds(scale: f64, ante: f64) -> Blinds {
    Blinds { small: 0.5 * scale, big: scale, named: true, ante: Some(ante * scale), ante_type: Some(theta_study::equity::AnteKind::Regular) }
}

fn seated(scale: f64) -> TableArgs {
    TableArgs {
        table_stacks: Some(TABLE.map(|s| chips(s, scale)).to_vec()),
        seats: Some([3, 1]),
        ..Default::default()
    }
}

/// A seated table with eighths of a chip, valued as the same table in larger chips, to the last bit: the ends of a pot of
/// 3.375 with the BB (5.03125 behind) folding, winning, and busting. With the BB out the continuation model's next hand has a dead
/// small blind. Ante 0.125 from every player in the next hands.
#[test]
fn a_seated_table_in_fine_amounts() {
    compat::set(Compat::Fixed);
    for equity in [
        json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}),
        json!({"model": "continuation", "payouts": [50, 30, 20], "steps": 12}),
        json!({"model": "icm", "payouts": [50, 30, 20]}),
    ] {
        let model = &equity["model"];
        let ends = |scale: f64| {
            let (pot, stack) = (chips(3.375, scale), chips(5.03125, scale));
            let table = seated(scale);
            let pay = Payoffs::new(&equity, &table, blinds(scale, 0.125), pot, stack, None).unwrap();
            assert!(pay.warnings.is_empty(), "{:?}", pay.warnings);
            assert_eq!(pay.start(), [stack, chips(14.125, scale)]);
            [[5.03125, 17.5], [8.40625, 14.125], [13.4375, 9.09375], [0.0, 22.53125]].map(|fin| pay.final_stacks(fin.map(|c| chips(c, scale)), false, true).unwrap())
        };
        let (fine, large) = (ends(1.0), ends(100.0));
        assert_eq!(fine, large, "{model}");
        assert!(fine[3][0] == 0.0 && fine[3][1] > fine[0][1], "{model}: the BB busts in fourth place: {fine:?}");
    }
    // The solve cache tells such a table from a rounded one by its seats too.
    let args = |stack: f64| json!({"pot": 3, "stack": 5, "equity": {"model": "icm", "payouts": [50, 30]}, "table": {"table_stacks": [stack, 14, 5], "seats": [2, 1]}});
    assert!(finer_than_hundredths(&args(9.0625)) && !finer_than_hundredths(&args(9.06)));
}

/// The effective stack is counted too where the table's stacks are not it: all-in for 4.03125 of 9 and 14 leaves 4.96875.
#[test]
fn an_effective_stack_finer_than_the_table() {
    compat::set(Compat::Fixed);
    let equity = json!({"model": "icm", "payouts": [50, 30, 20]});
    let value = |scale: f64| {
        let table = TableArgs { stacks: Some([9.0 * scale, 14.0 * scale]), other_stacks: vec![11.0 * scale], ..Default::default() };
        let pay = Payoffs::new(&equity, &table, blinds(scale, 0.0), 2.0 * scale, chips(4.03125, scale), None).unwrap();
        pay.final_stacks([chips(4.96875, scale), chips(20.03125, scale)], false, true).unwrap()
    };
    assert_eq!(value(1.0), value(100.0));
}

/// A default turn (t^4, dead-card rivers merged) solved, nodelocked and edited through the API under tournament ICM with fine
/// stacks, against the same calls with t^2. Pot 4.375, 3.03125 behind; no ante.
#[test]
fn a_default_turn_locked_and_edited() {
    let spot = |variant: &str, bet: &str, handle: &str, icm: bool| {
        let mut s = json!({"board": "Ks7d2c4h", "pot": 4.375, "ante": 0, "stack": 3.03125, "oop_range": "QQ+,AKs,AKo,A5s", "ip_range": "QQ+,AKs,AKo", "chip_unit": 0.0625,
            "bets": {"turn": {"bet": bet, "raise": "a"}, "river": {"bet": "66,a", "raise": "a"}}, "cap": 2, "accuracy": 0.1, "threads": 2, "device": "cpu",
            "cache": false, "handle": handle, "cfr_variant": variant});
        if icm {
            s["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
            s["table"] = json!({"stacks": [3.03125, 4.40625], "other_stacks": [2.5, 6.0]});
        }
        s
    };
    for icm in [true, false] {
        let solve = |variant: &str| {
            let handle = format!("mp-{variant}-{icm}");
            let first = call("postflop_solve", &spot(variant, "66", &handle, icm));
            let locked = call("postflop_lock", &json!({"handle": handle, "line": "", "frequency": {"action": "Check", "frequency": 0.4}, "accuracy": 0.1, "max_iterations": 3000}));
            (first, locked)
        };
        let (auto, squared) = (solve("auto"), solve("dcfr"));
        assert_eq!((&auto.0["run"]["cfr_variant"], &auto.1["run"]["cfr_variant"]), (&json!("dcfr-g4"), &json!("dcfr-g4")), "icm {icm}");
        // Accuracy 0.1 % of the pot (under ICM of what it is worth): two such answers are at most twice that apart.
        let worth = |r: &Value| f(&r["exploitability"]) / f(&r["exploitability_pct"]).max(1e-12) * 100.0;
        for (a, b, what) in [(&auto.0, &squared.0, "solved"), (&auto.1["after"], &squared.1["after"], "locked")] {
            for p in ["oop", "ip"] {
                let gap = (f(&a["game_value"][p]) - f(&b["game_value"][p])).abs();
                assert!(gap <= 0.002 * worth(&auto.0) + 1e-9, "icm {icm}, {what}, {p}: {} and {}", a["game_value"], b["game_value"]);
            }
        }
    }
    // An edit of a chip-EV turn starts from the solved one under the same handle.
    let handle = "mp-edit";
    call("postflop_solve", &spot("auto", "66", handle, false));
    let warm = call("postflop_solve", &spot("auto", "50", handle, false));
    let head = &warm["run"]["head_start"];
    assert!(head["from"] == handle && head.get("refused").is_none(), "{head}");
    let cold = call("postflop_solve", &spot("dcfr", "50", "mp-cold", false));
    assert!((f(&warm["game_value"]["oop"]) - f(&cold["game_value"]["oop"])).abs() <= 0.002 * 4.375, "{} and {}", warm["game_value"], cold["game_value"]);
}

/// The bunching effect on folds and calls (since 2026-12-24) with what it meets: every payoff, amounts finer than a hundredth of a
/// chip, the TDA's re-open rule (the 2.995bb all-in over a raise to 2bb), limps, and three players in a pot. The same table in
/// chips 100 times larger is the same solve; the money or the prizes add up; the players who fold count in every one of them.
/// Four players, 1bb = 1 chip, 0.5 / 1, ante 0.125 from every player.
#[test]
fn folders_with_every_payoff_in_fine_amounts() {
    let source = "function getSizingsPreflop(ctx) { return ctx.getBetCount() < 2 ? ctx.sizingsPreflop('2bb, all-in') : ctx.sizingsPreflop('all-in'); }
        function canFlatCallPreflop(ctx) { return true; }";
    let stacks = [12.0, 3.12, 3.03125, 15.5];
    let field = [8.0, 14.25, 11.0];
    let prizes = [50.0, 30.0, 20.0, 10.0];
    let sum: f64 = stacks.iter().sum();
    // The money of a table: its chips, or the prizes it can still win, bounties included.
    let models: [(&str, Option<f64>); 5] = [("chip_ev", Some(sum)), ("icm", Some(110.0 + 4.0 * 4.0)), ("fgs", Some(110.0)), ("mtt_icm", None), ("satellite", None)];
    for (model, money) in models {
        let solve = |scale: f64, bunching: &str| {
            let c = |x: f64| chips(x, scale);
            let equity = match model {
                "icm" => json!({"model": "icm", "payouts": prizes, "bounty": {"type": "progressive", "bounties": [4, 4, 4, 4], "factor": 0.5}}),
                "fgs" => json!({"model": "fgs", "payouts": prizes, "depth": 1, "depth_3way": 1}),
                "mtt_icm" => json!({"model": "mtt_icm", "payouts": prizes, "other_stacks": field.map(c)}),
                "satellite" => json!({"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40], "milestone": {"target": c(30.0)}}),
                _ => json!({"model": model}),
            };
            call("nash", &json!({
                "stacks": stacks.map(c), "big_blind": c(1.0), "small_blind": c(0.5), "ante": c(0.125), "ante_type": "regular", "equity": equity, "bunching": bunching,
                "tree": {"type": "script", "source": source}, "iterations": 12, "cache": false, "device": "cpu",
            }))
        };
        let (fine, large, plain) = (solve(1.0, "folded"), solve(100.0, "folded"), solve(1.0, "none"));
        let ev = |v: &Value| -> Vec<f64> { v["ev"].as_array().unwrap().iter().map(f).collect() };
        let scale = if model == "chip_ev" { 100.0 } else { 1.0 };
        let most = ev(&fine).iter().sum::<f64>();
        for (a, b) in ev(&fine).iter().zip(ev(&large)) {
            assert!((a - b / scale).abs() < 1e-6 * most, "{model}: {:?} and {:?}", ev(&fine), ev(&large));
        }
        if let Some(money) = money {
            assert!((most - money).abs() < 1e-6 * money, "{model}: {most} of {money}");
        }
        assert!(ev(&fine).iter().zip(ev(&plain)).any(|(a, b)| (a - b).abs() > 1e-4 * most), "{model}: the folders change nothing");
        assert!(fine["bunching"] == "folded" && fine["exploitability"].as_array().unwrap().iter().all(|x| f(x) > -1e-9 * most), "{model}: {}", fine["exploitability"]);
    }
}
