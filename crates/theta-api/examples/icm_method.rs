//! Tournament ICM by HRC's integral (the default with 1 to 99 players at other tables) against DE-ICM: what each costs, and how
//! far they are apart on spots like those a player meets.
//!   cargo run --release -p theta-api --example icm_method cost
//!   cargo run --release -p theta-api --example icm_method spots LINES.jsonl...     satellite spots as results/leafnet_satellites_2026-12-26 writes them

use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use theta_postflop::kernel::CfrVariant;
use theta_postflop::realize::{solve_flop_full, EndPays, FlopBets, FlopDevice, FlopFull, FlopPayoff, FullAsk};
use theta_runtime::sysinfo::process_cpu_seconds;
use theta_study::spots::icm::{Payoffs, TableArgs};

fn field(others: usize) -> Vec<f64> {
    (0..others).map(|k| 6.0 + (k * 37 % 61) as f64 * 0.75).collect()
}

fn cost() {
    println!("one table valued, microseconds (CPU), and an 8-handed hand before the flop / a flop solved with each (CPU seconds)");
    for left in [20usize, 50, 99] {
        let payouts: Vec<f64> = (0..left / 5).map(|k| 100.0 / (k + 2) as f64).collect();
        for table in [2usize, 8] {
            let (t, o) = (field(table), field(left - table));
            let runs = 400;
            let time = |f: &dyn Fn(&[f64])| {
                let start = process_cpu_seconds();
                for k in 0..runs {
                    let mut t = t.clone();
                    (t[0], t[1]) = (t[0] + k as f64 * 0.01, t[1] - k as f64 * 0.01);
                    f(&t);
                }
                (process_cpu_seconds() - start) / runs as f64 * 1e6
            };
            let hrc = time(&|t| drop(theta_payout::mtt::equities(&payouts, t, &o).unwrap()));
            let de = time(&|t| drop(theta_payout::mtt_de::equities(&payouts, t, &o).unwrap()));
            println!("  {left} left, {table} at the table: HRC's integral {hrc:.0}, DE-ICM {de:.0}");
        }
        let run = |op: &str, a: &Value, method: &str| {
            let mut a = a.clone();
            a["equity"]["method"] = json!(method);
            let start = process_cpu_seconds();
            let r = theta_api::call(op, &a).unwrap_or_else(|e| panic!("{op}: {e}")).json;
            if let Some(h) = r.get("handle").filter(|h| h.is_string()) {
                theta_api::call("postflop_close", &json!({"handle": h})).unwrap();
            }
            process_cpu_seconds() - start
        };
        let mut hand = json!({"stacks": field(8), "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first", "engine": "monte_carlo", "iterations": 100_000, "seed": 7, "threads": 2,
            "tree": {"type": "general"}, "equity": {"model": "mtt_icm", "payouts": payouts, "other_stacks": field(left - 8)}, "cache": false});
        let long = (run("nash", &hand, "hrc"), run("nash", &hand, "de"));
        hand["iterations"] = json!(1000);
        let short = (run("nash", &hand, "hrc"), run("nash", &hand, "de"));
        println!("  {left} left, before the flop: 100,000 hands {:.2} / {:.2}; 1,000 hands (tree and ends alone) {:.2} / {:.2}   (HRC's / DE-ICM)", long.0, long.1, short.0, short.1);
        let flop = json!({"board": "Ks7d2c", "pot": 6.0, "stack": 24.0, "chip_unit": 0.01, "oop_range": "22+,A2s+,K9s+,QTs+,JTs,T9s,A9o+,KTo+", "ip_range": "55+,A8s+,KTs+,QJs,ATo+,KQo",
            "bets": {"flop": {"bet": "33", "raise": "60,a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}}, "accuracy": 1e-9, "max_iterations": 20, "check_every": 20, "storage": "16bit",
            "threads": 2, "device": "cpu", "cache": false, "equity": {"model": "mtt_icm", "payouts": payouts, "other_stacks": field(left - 2)}, "table": {"stacks": [24.0, 40.0]}});
        println!("  {left} left, a flop, 20 iterations: {:.2} / {:.2}", run("postflop_solve", &flop, "hrc"), run("postflop_solve", &flop, "de"));
    }
}

/// The table as `postflop_solve` values it, and how many different ends the solve asked for.
fn ends(l: &Value, method: &str, asked: &Arc<AtomicU64>) -> Result<EndPays, String> {
    let f = |k: &str| -> Vec<f64> { l[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
    let (b, pot) = (f("behind"), l["pot"].as_f64().unwrap());
    let table: TableArgs = serde_json::from_value(json!({"stacks": b})).unwrap();
    let p = Payoffs::new(&json!({"model": "mtt_icm", "payouts": l["payouts"], "other_stacks": l["others"], "method": method}), &table, pot, b[0].min(b[1]), Some(0.01))?;
    let (won, lost) = (p.final_stacks([b[0] + pot, b[1]], false, false)?, p.final_stacks([b[0], b[1] + pot], false, false)?);
    let worth = [(lost[0], won[0]), (won[1], lost[1])].map(|(lose, win)| theta_payout::mtt_de::PotWorth { base: 0.0, lose, swing: win - lose });
    let asked = asked.clone();
    Ok(EndPays {
        behind: [b[0], b[1]],
        worth,
        value: Arc::new(move |t| {
            asked.fetch_add(3, Ordering::Relaxed);
            p.outcome_values(t)
        }),
    })
}

fn solve(l: &Value, e: &EndPays, iterations: u32) -> Result<FlopFull, String> {
    let t = theta_preflop::hands::combos();
    let range = |k: &str| -> Vec<f32> { (0..1326).map(|c| l[k][t.class[c] as usize].as_f64().unwrap() as f32).collect() };
    let (a, b) = (range("oop"), range("ip"));
    let bets = FlopBets { flop: vec![33.0], turn: vec![75.0], river: vec![75.0], raise: vec![], donk: vec![], allin: true, cap: 2 };
    solve_flop_full(&FullAsk {
        device: FlopDevice::Cpu, board: l["flops"][0][0].as_str().unwrap(), pot: l["pot"].as_f64().unwrap(), eff_stack: e.behind[0].min(e.behind[1]), bets: &bets, ranges: [&a, &b], target_pct: 0.1,
        max_iterations: iterations, check_every: 20, payoff: FlopPayoff::Ends(e), rake: None, bunching: None, variant: CfrVariant::of_averaging(2).unwrap(), merge_rivers: true,
    })
}

fn spots(files: &[String]) {
    let lines: Vec<Value> = files.iter().flat_map(|f| std::fs::read_to_string(f).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect::<Vec<Value>>()).collect();
    let n = lines.len();
    let asked = Arc::new(AtomicU64::new(0));
    // (share of a seat the pot is worth to the player it is worth least to, error of the default, line)
    let mut all: Vec<(f64, f64, Value)> = lines
        .into_iter()
        .filter(|l| (9..100).contains(&l["others"].as_array().unwrap().len()))
        .map(|l| {
            let (de, hrc) = (ends(&l, "de", &asked).unwrap().worth, ends(&l, "auto", &asked).unwrap().worth);
            (de[0].swing.min(de[1].swing), (0..2).map(|p| (hrc[p].swing / de[p].swing - 1.0).abs()).fold(0.0, f64::max), l)
        })
        .collect();
    let over = |x: f64| all.iter().filter(|a| a.1 > x).count();
    println!("{n} spots, {} with 11 to 101 left; the default's error of the pot's worth is over 0.01 %: {}, 0.1 %: {}, 1 %: {}", all.len(), over(1e-4), over(1e-3), over(1e-2));
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("the 20 where the pot is worth least to a player:");
    for (w, e, l) in all.iter().take(20) {
        println!("  n {}: {} left for {} seats, pot {}, behind {}: worth {w:.1e} of a seat, default off by {:.4} %", l["n"], l["others"].as_array().unwrap().len() + 2, l["seats"], l["pot"], l["behind"], e * 100.0);
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    println!("solved three ways, the same iterations: DE-ICM, the default, and DE-ICM with prizes in another unit (what rounding alone does):");
    for (_, e, l) in all.iter().take(3) {
        let mut cents = l.clone();
        cents["payouts"] = l["payouts"].as_array().unwrap().iter().map(|x| json!(x.as_f64().unwrap() * 0.7)).collect();
        asked.store(0, Ordering::Relaxed);
        let [de, hrc, other] = [(l, "de"), (l, "auto"), (&cents, "de")].map(|(l, m)| solve(l, &ends(l, m, &asked).unwrap(), 300).unwrap());
        let pot = l["pot"].as_f64().unwrap();
        let apart = |x: &FlopFull| {
            let ev = de.ev.iter().flatten().zip(x.ev.iter().flatten()).filter(|v| v.0.is_finite() && v.1.is_finite()).map(|(a, b)| (a - b).abs() / pot * 100.0).fold(0.0, f64::max);
            let (a, b) = (&de.nodes[0].strategy, &x.nodes[0].strategy);
            let play = a.iter().zip(b).map(|(a, b)| (a - b).abs() as f64).sum::<f64>() / a.len() as f64 * 100.0;
            format!("a hand's EV by at most {ev:.3} % of the pot, a frequency of the first decision by {play:.2} points on average")
        };
        println!("  n {} (default off by {:.3} %): {} ends asked for a solve; exploitability {:.2} / {:.2} %; the default differs in {}; rounding alone in {}", l["n"], e * 100.0, asked.load(Ordering::Relaxed) / 3, de.exploitability / pot * 100.0, hrc.exploitability / pot * 100.0, apart(&hrc), apart(&other));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
    match args.first().map(String::as_str) {
        Some("cost") => cost(),
        Some("spots") => spots(&args[1..]),
        _ => eprintln!("cost, or spots LINES.jsonl..."),
    }
}
