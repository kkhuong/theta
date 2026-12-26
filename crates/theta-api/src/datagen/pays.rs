//! A record's payoffs for the solvers, from its inputs alone: what the pot is worth to each player, and what every end of the
//! hand pays. ICM goes to the engine's own tournament ICM (the whole field); FGS and bounties are valued end by end by
//! theta-preflop's valuations through the same code as `postflop_solve`; three and more players go through
//! `postflop_solve_multiway`'s argument reader.

use super::inputs::Inputs;
use crate::postflop::multiway as many;
use serde_json::{json, Value};
use std::sync::Arc;
use theta_postflop::realize::{EndPays, FlopIcm};
use theta_study::spots::icm::{Payoffs, TableArgs};

/// The tournament of a 2-way ICM spot (None: another payoff).
pub fn flop_icm(i: &Inputs) -> Result<Option<FlopIcm>, String> {
    let p = &i.payoff;
    if p.kind != "icm" || i.players.len() != 2 {
        return Ok(None);
    }
    let (Some(s), Some(l)) = (&p.stacks_bb, &p.ladder) else { return Err("icm without stacks_bb and a ladder".into()) };
    let sum: f64 = l.iter().sum();
    Ok(Some(FlopIcm { behind: [s[0], s[1]], others: s[2..].to_vec(), payouts: l.iter().map(|x| x / sum).collect() }))
}

fn ante_type(i: &Inputs) -> &'static str {
    if i.table.ante.kind == "bb" { "bb_ante_first" } else { "regular" }
}

/// The valuation of a 2-way spot's FGS or bounties (None: chips or ICM).
fn valuation(i: &Inputs) -> Result<Option<Payoffs>, String> {
    let Some(model) = i.payoff.model.as_ref().filter(|_| i.players.len() == 2) else { return Ok(None) };
    let mut table = match (&i.table.stacks_bb, &i.table.places) {
        (Some(s), Some(at)) => json!({"table_stacks": s, "seats": at}),
        _ => json!({"stacks": i.behind(), "other_stacks": i.payoff.stacks_bb.as_ref().map(|s| &s[2..])}),
    };
    if let Some(b) = &i.table.blinds {
        table["big_blind"] = json!(b.bb);
        table["small_blind"] = json!(b.sb);
        table["ante"] = json!(i.table.ante.bb);
        table["ante_type"] = json!(ante_type(i));
        table["moving_button"] = json!(i.table.moving_button);
    }
    let table: TableArgs = serde_json::from_value(table).map_err(|e| format!("the table: {e}"))?;
    Payoffs::new(model, &table, i.pot_bb, i.eff_stack_bb(), Some(i.tree.chip_unit)).map(Some)
}

/// The payoffs of a 2-way spot valued end by end (FGS, bounties); None: chips or ICM.
pub fn ends(i: &Inputs) -> Result<Option<EndPays>, String> {
    let Some(pays) = valuation(i)? else { return Ok(None) };
    let b = pays.start();
    let won = pays.final_stacks([b[0] + i.pot_bb, b[1]], false, false)?;
    let lost = pays.final_stacks([b[0], b[1] + i.pot_bb], false, false)?;
    let worth = [(lost[0], won[0]), (won[1], lost[1])].map(|(lose, win)| theta_payout::mtt_de::PotWorth { base: 0.0, lose, swing: win - lose });
    Ok(Some(EndPays { behind: b, worth, value: Arc::new(move |t| pays.outcome_values(t)) }))
}

/// Player `p`'s prize value when out of position ends the hand with a stack of `s` and in position with the rest of the two
/// players' chips (2-way spots under any prizes): what the tournament net's features are read from.
pub fn value_of_stack(i: &Inputs) -> Result<Box<dyn Fn(usize, f64) -> f64>, String> {
    let total = i.behind().iter().sum::<f64>() + i.pot_bb;
    if let Some(t) = flop_icm(i)? {
        return Ok(Box::new(move |p, s| {
            let mut all = vec![s.max(0.0), (total - s).max(0.0)];
            all.extend(&t.others);
            let v = if all.len() > 10 {
                theta_payout::mtt_de::equities_with_busted(&t.payouts, &[all[..2].to_vec()], &t.others).map_or(f64::NAN, |v| v[0][p])
            } else {
                theta_payout::equity::icm_with_busted(&all, &t.payouts)[p]
            };
            v
        }));
    }
    let pays = valuation(i)?.ok_or("chips have no prize value")?;
    Ok(Box::new(move |p, s| pays.final_stacks([s.max(0.0), (total - s).max(0.0)], false, true).map_or(f64::NAN, |v| v[p])))
}

/// A spot of any number of players as `postflop_solve_multiway` reads it. The ranges are put in afterwards, exactly.
pub fn many_players(i: &Inputs) -> Result<many::Parsed, String> {
    let n = i.players.len();
    let street = |v: &[f64]| json!({"bet": v, "raise": i.tree.raise, "allin": i.tree.allin});
    let mut players: Vec<Value> = i.players.iter().map(|p| json!({"name": p.seat, "stack": p.behind_bb, "range": "AA"})).collect();
    let mut a = json!({
        "board": i.board, "pot": i.pot_bb, "cap": i.tree.cap, "round_to": i.tree.chip_unit,
        "bets": {"flop": street(&i.tree.flop), "turn": street(&i.tree.turn), "river": street(&i.tree.river)},
    });
    if let Some(r) = &i.rake {
        a["rake"] = json!({"fraction": r.pct / 100.0, "cap": r.cap_bb});
    }
    if let Some(b) = &i.table.blinds {
        a["blinds"] = json!({"big_blind": b.bb, "small_blind": b.sb, "ante": i.table.ante.bb, "ante_type": ante_type(i)});
    }
    a["moving_button"] = json!(i.table.moving_button);
    let p = &i.payoff;
    if p.kind != "chip" {
        let others = &p.stacks_bb.as_ref().ok_or("no stacks")?[n..];
        a["equity"] = match &p.model {
            Some(m) => m.clone(),
            None => {
                let l = p.ladder.as_ref().ok_or("no ladder")?;
                let sum: f64 = l.iter().sum();
                let payouts: Vec<f64> = l.iter().map(|x| x / sum).collect();
                // More players than a table holds: the field, valued by the same tournament ICM as a 2-way spot's.
                if n + others.len() > 10 { json!({"model": "mtt_icm", "payouts": payouts, "other_stacks": others}) } else { json!({"model": "icm", "payouts": payouts}) }
            }
        };
        match (&i.table.stacks_bb, &i.table.places) {
            (Some(s), Some(at)) => {
                a["table_stacks"] = json!(s);
                players.iter_mut().zip(at).for_each(|(p, s)| p["seat"] = json!(s));
            }
            _ if n + others.len() <= 10 => a["others"] = json!(others),
            _ => {}
        }
    }
    a["players"] = json!(players);
    let mut parsed = many::parse(&a)?;
    parsed.ranges = i.solver_weights()?;
    Ok(parsed)
}

/// Per player: the prize value when it wins nothing of the pot, and what winning all of it adds (chips: 0 and the pot).
pub fn worth(i: &Inputs) -> Result<Vec<(f64, f64)>, String> {
    let n = i.players.len();
    if i.payoff.kind == "chip" {
        return Ok(vec![(0.0, i.pot_bb); n]);
    }
    if let Some(t) = flop_icm(i)? {
        return Ok(t.worth(i.pot_bb)?.iter().map(|w| (w.base + w.lose, w.swing)).collect());
    }
    if let Some(e) = ends(i)? {
        return Ok(e.worth.iter().map(|w| (w.base + w.lose, w.swing)).collect());
    }
    if n > 4 {
        return Err(format!("the prizes of {n} players in one pot: this build values 2 to 4"));
    }
    let p = many_players(i)?;
    let swing = theta_postflop::multiway::pot_worth(&p.payoff)?;
    Ok(p.payoff.baseline.iter().copied().zip(swing).collect())
}
