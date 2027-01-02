//! `postflop_best_size`: the best single size for one flop bet over a set of flops (a "best size
//! sweep", after GTOpen's report of that name; reimplemented on `postflop_report`).
//!
//! Every flop is solved once per candidate size (the player's flop bet is that one size, the rest
//! of the tree as the spot says), each candidate as an ordinary flop report (so it is cached and can
//! be read alone). Per flop the size with the highest EV for the betting player is the best; the
//! sizes whose EV is within the two solves' combined exploitability of it form the tie band: the
//! solves cannot tell them apart. With `refine`, each flop is solved again at the sizes halfway to
//! the best size's neighbours.
//!
//! Warm starts between sizes (each size's solve starting from the nearer solved size, GTOpen 1.51's idea) were
//! measured and not kept: more iterations and time than cold solves (results/report_sizes_2026-12-19,
//! `best_size_warm_start.patch` restores them).

use theta_runtime::quality::Quality;
use theta_runtime::control::{self, Control};
use crate::Output;
use crate::flop_report::{ReportSpot, Row};
use crate::progress::At;
use crate::spots::bunching::argument::Used;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    spot: Value,
    #[serde(default)]
    flops: Option<Value>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    sizes: Option<Vec<f64>>,
    #[serde(default)]
    player: Option<String>,
    #[serde(default)]
    refine: bool,
    #[serde(default)]
    threads: Option<u64>,
    /// The report's bet menu under the candidate size (postflop_report's `sizes`).
    #[serde(default)]
    size_menu: Option<String>,
    /// As postflop_report's.
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    lead_raise: Option<String>,
    #[serde(default)]
    refresh: bool,
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["spot"],
        "properties": {
            "spot": {"type": "object", "description": "As postflop_report's spot (postflop_solve's arguments without board)."},
            "flops": {"description": "As postflop_report's flops (default \"quick\" here)."},
            "limit": {"type": "integer"},
            "sizes": {"type": "array", "items": {"type": "number"}, "description": "Candidate sizes, % of the pot (default 25, 33, 50, 75, 125)."},
            "player": {"type": "string", "enum": ["oop", "ip"], "default": "oop", "description": "Whose flop bet: OOP's first bet, or IP's bet after a check."},
            "refine": {"type": "boolean", "default": false, "description": "Per flop, also solve halfway between the best size and each neighbour."},
            "threads": {"type": "integer"},
            "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "both"], "default": "auto", "description": "Where the flops are solved, as postflop_report's device."},
            "lead_raise": {"type": "string", "description": "IP's raise against a lead where the tree has all-in only, as postflop_report's lead_raise."},
            "refresh": {"type": "boolean", "default": false, "description": "Solve every flop again, also where the same report was made before."},
            "size_menu": {"type": "string", "enum": ["spot", "standard", "gtow"], "default": "spot", "description": "The tree around the candidate size, as postflop_report's sizes: spot (the spot's bets), standard or gtow (GTO Wizard's library flop menu); the player's flop bet is then the candidate size alone."},
        }
    })
}

fn r3(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1000.0).round() / 1000.0)
    } else {
        Value::Null
    }
}

/// One report with the player's flop bet set to `size`: per flop (EV of the player, exploitability in chips).
/// `bunching`: filled with what the solves did about the folded players (the report's line), `narrow` with the flops they warn of.
fn run_size(asked: &Args, flops: &Value, size: f64, label: &str, bunching: &mut Option<Used>, narrow: &mut Vec<String>, qualities: &mut Vec<(String, Quality)>) -> Result<Vec<(String, f64, f64, f64)>, String> {
    let player = asked.player.as_deref().unwrap_or("oop");
    let mut spot = asked.spot.clone();
    let own = ReportSpot::of(&spot).map_err(theta_runtime::error::invalid_arguments)?;
    let pot = own.pot.ok_or("spot: pot")?;
    crate::postflop::apply_size_menu(&mut spot, asked.size_menu.as_deref().unwrap_or("spot"))?;
    let players = crate::spots::bets::two_players_of(&spot)?;
    let named = &players[usize::from(player == "ip")];
    let bets = spot.as_object_mut().ok_or("spot: an object")?.entry("bets").or_insert(json!({}));
    crate::spots::bets::by_street(bets, &players, &crate::spots::bets::STREETS);
    // The player's flop bet is the candidate alone; its flop raises, turn and river stay as the tree has them (no flop
    // raise given anywhere: none, rather than the engine's default).
    let raise = crate::postflop::flop_raise(bets, named).unwrap_or(json!(""));
    let flop = crate::postflop::flop_menu(bets, named, json!({}));
    flop["bet"] = json!(format!("{size}"));
    flop["raise"] = raise;
    let mut args = json!({"spot": spot, "flops": flops});
    if let Some(n) = asked.limit {
        args["limit"] = json!(n);
    }
    if let Some(t) = asked.threads {
        args["threads"] = json!(t);
    }
    for (k, v) in [("device", &asked.device), ("lead_raise", &asked.lead_raise)] {
        if let Some(v) = v {
            args[k] = json!(v);
        }
    }
    if asked.refresh {
        args["refresh"] = json!(true);
    }
    let outer = control::current();
    let inner = outer.clone().map(|c| Control {
        cancel: c.cancel.clone(),
        progress: c.progress.clone().map(|p| {
            let label = label.to_string();
            let f: control::ProgressFn = Arc::new(move |v: &Value| {
                let mut v = v.clone();
                v["status"] = json!(format!("{label}: {}", At::of(&v).status.unwrap_or_default()));
                v.as_object_mut().map(|m| m.remove("partial"));
                p(&v)
            });
            f
        }),
    });
    let r = match inner {
        Some(c) => control::under(c, || crate::postflop::make_report(&args))?,
        None => crate::postflop::make_report(&args)?,
    };
    for flop in r.narrow_fold_flops.into_iter().flatten() {
        if !narrow.contains(&flop) {
            narrow.push(flop);
        }
    }
    *bunching = Some(r.bunching);
    qualities.push((format!("size {size}%"), r.quality.clone()));
    let who = usize::from(player != "oop");
    let worth = |row: &Row| pot_in_ev_units(row).filter(|_| own.in_prizes()).unwrap_or(pot);
    Ok(r.flops.iter().map(|row| (row.flop.clone(), row.weight, row.side(who).ev.unwrap_or(f64::NAN), row.exploitability_pct.unwrap_or(0.0) / 100.0 * worth(row))).collect())
}

/// What the pot is worth in the unit of the row's EVs: chips, or under a payout model prize money (the row names the weaker side's gain in
/// both ways). With the pot in chips a solve looked exact beside EVs in prizes, and noise between two sizes was called a difference.
fn pot_in_ev_units(row: &Row) -> Option<f64> {
    let g = row.worst_gain.as_ref()?;
    (g.gain > 0.0 && g.gain_pct > 0.0).then_some(g.gain / g.gain_pct * 100.0)
}

pub fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let mut sizes = a.sizes.clone().unwrap_or_else(|| vec![25.0, 33.0, 50.0, 75.0, 125.0]);
    sizes.retain(|s| *s > 0.0);
    sizes.sort_by(|x, y| x.total_cmp(y));
    sizes.dedup();
    if sizes.len() < 2 {
        return Err("give at least two sizes".into());
    }
    if !matches!(a.player.as_deref(), None | Some("oop") | Some("ip")) {
        return Err("player: oop or ip".into());
    }
    let flops = a.flops.clone().unwrap_or(json!("quick"));
    // flop -> (weight, [(size, ev, exploitability)])
    let (mut bunching, mut narrow) = (None, vec![]);
    let mut qualities = vec![];
    let mut table: Vec<(String, f64, Vec<(f64, f64, f64)>)> = Vec::new();
    for (i, &s) in sizes.iter().enumerate().take_while(|_| !control::cancelled()) {
        for (flop, weight, ev, ex) in run_size(&a, &flops, s, &format!("size {s}% ({} of {})", i + 1, sizes.len()), &mut bunching, &mut narrow, &mut qualities)? {
            match table.iter_mut().find(|r| r.0 == flop) {
                Some(r) => r.2.push((s, ev, ex)),
                None => table.push((flop, weight, vec![(s, ev, ex)])),
            }
        }
    }
    // A flop without one of the sizes (a stop came first) has no best one.
    table.retain(|row| row.2.len() == sizes.len());
    if table.is_empty() && control::cancelled() {
        return Err(theta_runtime::interrupt::stop_error().into());
    }
    if a.refine {
        for k in (0..table.len()).take_while(|_| !control::cancelled()) {
            let row = &table[k].2;
            let Some(bi) = (0..row.len()).max_by(|&x, &y| row[x].1.total_cmp(&row[y].1)) else { continue };
            let b = row[bi].0;
            let pos = sizes.iter().position(|&x| x == b).unwrap_or(0);
            let mut extra = Vec::new();
            if pos > 0 {
                extra.push(((b + sizes[pos - 1]) / 2.0).round());
            }
            if pos + 1 < sizes.len() {
                extra.push(((b + sizes[pos + 1]) / 2.0).round());
            }
            let flop = table[k].0.clone();
            for s in extra {
                if table[k].2.iter().any(|x| x.0 == s) {
                    continue;
                }
                if let Some((_, _, ev, ex)) = run_size(&a, &json!([[flop.clone(), table[k].1]]), s, &format!("{flop} at {s}%"), &mut bunching, &mut narrow, &mut qualities)?.into_iter().next() {
                    table[k].2.push((s, ev, ex));
                }
            }
            table[k].2.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
    }
    let total_w: f64 = table.iter().map(|r| r.1).sum::<f64>().max(1e-12);
    let mut best_share: Vec<(f64, f64)> = Vec::new();
    let mut loss: Vec<(f64, f64)> = sizes.iter().map(|&s| (s, 0.0)).collect();
    let (mut rows, mut unsep) = (Vec::new(), 0);
    for (flop, w, evs) in &table {
        let Some(bi) = (0..evs.len()).filter(|&i| evs[i].1.is_finite()).max_by(|&x, &y| evs[x].1.total_cmp(&evs[y].1)) else { continue };
        let (bs, bev, bex) = evs[bi];
        let tie: Vec<f64> = evs.iter().filter(|e| e.1.is_finite() && bev - e.1 <= bex + e.2).map(|e| e.0).collect();
        match best_share.iter_mut().find(|x| x.0 == bs) {
            Some(x) => x.1 += w,
            None => best_share.push((bs, *w)),
        }
        for l in loss.iter_mut() {
            if let Some(e) = evs.iter().find(|e| e.0 == l.0) {
                l.1 += w * (bev - e.1);
            }
        }
        unsep += usize::from(tie.len() != 1);
        rows.push(json!({"flop": flop, "weight": w, "best": bs, "best_ev": r3(bev), "tie": tie, "separable": tie.len() == 1,
                         "sizes": evs.iter().map(|e| json!({"size": e.0, "ev": r3(e.1), "exploitability": r3(e.2)})).collect::<Vec<_>>()}));
    }
    best_share.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut text = format!("best {} flop size over {} flops:\n", a.player.as_deref().unwrap_or("oop").to_uppercase(), rows.len());
    for (s, w) in &best_share {
        text.push_str(&format!("  {s:>5}%: best on {:.1}% of flops\n", w / total_w * 100.0));
    }
    let mut one = vec![];
    for (size, l) in &loss {
        let ev_loss = r3(l / total_w);
        let lost = ev_loss.as_f64().map_or("not measured".into(), |x| format!("loses {x:.3} a hand"));
        text.push_str(&format!("  always {}%: {lost}\n", json!(size)));
        one.push(json!({"size": size, "ev_loss": ev_loss}));
    }
    text.push_str(&format!("  {unsep} of {} flops: two or more sizes within the solves' accuracy (the tie band)\n", rows.len()));
    if let Some(b) = &bunching {
        text.push_str(&format!("  {}\n", b.text()));
    }
    let narrow = Some(narrow).filter(|n| !n.is_empty());
    if let Some(n) = &narrow {
        text.push_str(&format!("  {}\n", crate::spots::bunching::narrow_flops_text(n)));
    }
    let quality = Quality::worst_of(qualities);
    quality.say(&mut text);
    let mut json = json!({"quality": quality, "player": a.player.as_deref().unwrap_or("oop"), "sizes": sizes, "flops": rows,
                     "best_mix": best_share.iter().map(|(s, w)| json!({"size": s, "share": r3(w / total_w)})).collect::<Vec<_>>(),
                     "one_size": one, "unseparable": unsep, "bunching": bunching, "narrow_fold_flops": narrow});
    control::mark_stopped(&mut json, control::cancelled());
    Ok(Output { json, text })
}
