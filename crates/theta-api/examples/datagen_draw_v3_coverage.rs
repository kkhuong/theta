//! Coverage of the int-v3 draw (no solving): draws spots of an int-v3 mix and prints the realised shares per stage,
//! venue, table format, seats taken, ante, stack depth, who covers whom and places to the next pay jump, plus the ICM
//! pressure by stage (bubble factor of a typical stack, from the ladder and stacks alone).
//!
//!   cargo run --profile fast-test -p theta-api --example datagen_draw_v3_coverage -- [--count 100000] [--mix 6] [--out file.md]
//!
//! The same numbers go into results/datagen_draw_v3_2026-12-23/README.md.

use std::collections::BTreeMap;
use std::fmt::Write;
use theta_api::datagen::draw::IntRng;
use theta_api::datagen::draw_v3::{ladders, DrawV3, SpotV3, STAGES};
use theta_api::datagen::mixes::{self, Draw};

fn pct(a: usize, b: usize) -> String {
    if b == 0 {
        "-".into()
    } else {
        format!("{:.1}%", a as f64 * 100.0 / b as f64)
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        f64::NAN
    } else {
        v[v.len() / 2]
    }
}

/// Hero's ICM equity (prize units) with the table [hero, villain] and the rest of the field, the places paid as `prizes`.
fn equity(hero: f64, villain: Option<f64>, others: &[f64], prizes: &[f64]) -> f64 {
    let mut table = vec![hero];
    table.extend(villain);
    let n = table.len() + others.len();
    let pay = &prizes[..n.min(prizes.len())];
    if n <= 9 {
        let all: Vec<f64> = table.iter().chain(others).copied().collect();
        theta_payout::equity::icm(&all, pay)[0]
    } else {
        theta_payout::mtt_de::equities(pay, &table, others).expect("DE-ICM")[0]
    }
}

/// (bubble factor, equity needed to call an even-money all-in) of hero against villain, the rest of the field `others`:
/// the smaller stack is at risk; a player left with no chips is busted into place `left` (its prize, or nothing).
fn bubble_factor(hero: f64, villain: f64, others: &[f64], prizes: &[f64]) -> (f64, f64) {
    let left = others.len() + 2;
    let m = hero.min(villain);
    let now = equity(hero, Some(villain), others, prizes);
    let lose = if hero - m < 1e-9 {
        prizes.get(left - 1).copied().unwrap_or(0.0)
    } else {
        equity(hero - m, Some(villain + m), others, prizes)
    };
    let win = if villain - m < 1e-9 {
        equity(hero + m, None, others, prizes)
    } else {
        equity(hero + m, Some(villain - m), others, prizes)
    };
    let bf = (now - lose) / (win - now);
    (bf, bf / (1.0 + bf))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |k: &str, d: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or(d.into())
    };
    let count: usize = arg("--count", "100000").parse().unwrap();
    let id: u32 = arg("--mix", "6").parse().unwrap();
    let mix = mixes::find(mixes::builtin(), id).expect("mix");
    let Some(Draw::V3(draw)) = &mix.draw else {
        panic!("mix {id} is not int-v3")
    };
    let t0 = std::time::Instant::now();
    let spots: Vec<(u64, theta_api::datagen::draw::Spot)> = (0..count as u64)
        .map(|i| {
            (
                1_000_000 + i,
                mix.draw.as_ref().unwrap().draw(1_000_000 + i),
            )
        })
        .collect();
    let all: Vec<&SpotV3> = spots.iter().map(|s| s.1.v3.as_ref().unwrap()).collect();
    let mut o = String::new();
    writeln!(
        o,
        "Mix {id} ({}), {count} spots (numbers 1,000,000-{}), drawn in {:.0} s, nothing solved.\n",
        mix.entry.name,
        1_000_000 + count as u64 - 1,
        t0.elapsed().as_secs_f64()
    )
    .unwrap();

    // Stages.
    let share: BTreeMap<String, u64> = draw.stages_permille.iter().cloned().collect();
    writeln!(o, "### Stages\n\n| Stage | Target | Realised | Players left min / median / max | Share of field left, median | Stack source: data / fallback |\n|---|---|---|---|---|---|").unwrap();
    for s in STAGES.iter().copied().chain(["invented"]) {
        let v: Vec<&&SpotV3> = all.iter().filter(|c| c.stage == s).collect();
        if v.is_empty() {
            continue;
        }
        let mut left: Vec<f64> = v.iter().map(|c| c.players_left as f64).collect();
        let mut sh: Vec<f64> = v.iter().map(|c| c.share_left_bp as f64 / 100.0).collect();
        let data = v
            .iter()
            .filter(|c| c.stack_source.starts_with("field_stacks"))
            .count();
        writeln!(
            o,
            "| {s} | {:.1}% | {} | {} / {} / {} | {:.1}% | {} / {} |",
            *share.get(s).unwrap_or(&0) as f64 / 10.0,
            pct(v.len(), count),
            left.iter().cloned().fold(f64::INFINITY, f64::min),
            median(&mut left),
            left.iter().cloned().fold(0.0, f64::max),
            median(&mut sh),
            pct(data, v.len()),
            pct(v.len() - data, v.len())
        )
        .unwrap();
    }
    let fallback: BTreeMap<String, usize> = all
        .iter()
        .filter(|c| c.stack_source.starts_with("lognormal"))
        .fold(BTreeMap::new(), |mut m, c| {
            *m.entry(c.stack_source.clone()).or_default() += 1;
            m
        });
    writeln!(
        o,
        "\nStacks from the log-normal fallback, by reason: {}\n",
        if fallback.is_empty() {
            "none".into()
        } else {
            fallback
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("; ")
        }
    )
    .unwrap();

    // Venue, field, paid, ladder.
    writeln!(
        o,
        "### Venue, field, share paid, ladder\n\n| Dimension | Value | Realised |\n|---|---|---|"
    )
    .unwrap();
    for (name, f) in [
        (
            "venue",
            Box::new(|c: &SpotV3| c.venue.clone()) as Box<dyn Fn(&SpotV3) -> String>,
        ),
        ("entries", Box::new(|c| c.field_size.to_string())),
        (
            "share paid /1,000",
            Box::new(|c| c.paid_permille.to_string()),
        ),
        (
            "ladder",
            Box::new(|c| c.ladder_id.clone().unwrap_or("-".into())),
        ),
        ("ICM model", Box::new(|c| c.icm_model.clone())),
        ("bounty kind", Box::new(|c| c.bounty_kind.clone())),
    ] {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        all.iter().for_each(|c| *m.entry(f(c)).or_default() += 1);
        for (k, v) in m {
            writeln!(o, "| {name} | {k} | {} |", pct(v, count)).unwrap();
        }
    }

    // Formats, seats, antes per venue.
    for venue in ["live", "online"] {
        let v: Vec<&&SpotV3> = all.iter().filter(|c| c.venue == venue).collect();
        writeln!(
            o,
            "\n### {venue} ({} spots): table format, seats taken, ante\n",
            v.len()
        )
        .unwrap();
        writeln!(o, "| Max seats | Share | Seats taken (all stages): 2 / 3 / 4 / 5 / 6 / 7 / 8 / 9 | Full table (not final table / heads-up) | One empty | Two or more empty |\n|---|---|---|---|---|---|").unwrap();
        for max in [6u64, 8, 9] {
            let f: Vec<&&&SpotV3> = v.iter().filter(|c| c.max_seats == max).collect();
            let free: Vec<&&&&SpotV3> = f
                .iter()
                .filter(|c| c.stage != "final_table" && c.stage != "heads_up")
                .collect();
            let seats: Vec<String> = (2..=9)
                .map(|s| pct(f.iter().filter(|c| c.seats_taken == s).count(), f.len()))
                .collect();
            let e = |k: u64| {
                free.iter()
                    .filter(|c| (c.max_seats - c.seats_taken).min(2) == k)
                    .count()
            };
            writeln!(
                o,
                "| {max}-max | {} | {} | {} | {} | {} |",
                pct(f.len(), v.len()),
                seats.join(" / "),
                pct(e(0), free.len()),
                pct(e(1), free.len()),
                pct(e(2), free.len())
            )
            .unwrap();
        }
        let mut antes: BTreeMap<(String, u64), usize> = BTreeMap::new();
        v.iter().for_each(|c| {
            *antes
                .entry((c.ante_type.clone(), c.ante_milli_bb))
                .or_default() += 1
        });
        writeln!(
            o,
            "\nAnte (type, size in 1/1,000 of the big blind): {}\n",
            antes
                .iter()
                .map(|((t, s), n)| format!("{t} {s}: {}", pct(*n, v.len())))
                .collect::<Vec<_>>()
                .join("; ")
        )
        .unwrap();
    }

    // Stack depth bands of the others at the table, by stage.
    writeln!(o, "\n### Stack depth of the others at the table (bb at the start of the hand), by stage\n\n| Stage | Others sampled | < 10 bb | 10-20 | 20-40 | 40+ | Median |\n|---|---|---|---|---|---|---|").unwrap();
    for s in STAGES.iter().copied().chain(["invented"]) {
        let mut st: Vec<f64> = vec![];
        for c in all.iter().filter(|c| c.stage == s) {
            st.extend(c.table_centi[2..].iter().map(|&x| x as f64 / 100.0));
        }
        if st.is_empty() {
            continue;
        }
        let b = |lo: f64, hi: f64| pct(st.iter().filter(|&&x| x >= lo && x < hi).count(), st.len());
        writeln!(
            o,
            "| {s} | {} | {} | {} | {} | {} | {:.1} |",
            st.len(),
            b(0.0, 10.0),
            b(10.0, 20.0),
            b(20.0, 40.0),
            b(40.0, 1e9),
            median(&mut st)
        )
        .unwrap();
    }

    // Who covers whom.
    writeln!(o, "\n### Who covers whom\n\nThe two in the pot: SPR x 10 bb behind, one covers the other. `shorter covered by k`: how many of the others at the table have more chips than the shorter player in the pot.\n\n| Stage | OOP covers | IP covers | Shorter covered by 0 | by 1 | by 2 | by 3+ | Larger covers every other |\n|---|---|---|---|---|---|---|---|").unwrap();
    for s in STAGES.iter().copied().chain(["invented"]) {
        let v: Vec<&(u64, theta_api::datagen::draw::Spot)> = spots
            .iter()
            .filter(|x| x.1.v3.as_ref().unwrap().stage == s)
            .collect();
        if v.is_empty() {
            continue;
        }
        let mut k = [0usize; 4];
        let (mut oop, mut larger_all) = (0, 0);
        for (_, sp) in &v {
            let t = sp.tour.as_ref();
            let c = sp.v3.as_ref().unwrap();
            let (a, b) = (c.table_centi[0], c.table_centi[1]);
            oop += usize::from(a > b);
            let (lo, hi) = (a.min(b), a.max(b));
            let others = &c.table_centi[2..];
            k[others.iter().filter(|&&x| x > lo).count().min(3)] += 1;
            larger_all += usize::from(others.iter().all(|&x| x < hi));
            let _ = t;
        }
        writeln!(
            o,
            "| {s} | {} | {} | {} | {} | {} | {} | {} |",
            pct(oop, v.len()),
            pct(v.len() - oop, v.len()),
            pct(k[0], v.len()),
            pct(k[1], v.len()),
            pct(k[2], v.len()),
            pct(k[3], v.len()),
            pct(larger_all, v.len())
        )
        .unwrap();
    }

    // Places to the next pay jump.
    writeln!(o, "\n### Places to the next pay jump (busts that pay the same as the next one)\n\n| Stage | Median | Mean | 1 | 2-3 | 4-10 | 11+ |\n|---|---|---|---|---|---|---|").unwrap();
    for s in STAGES.iter().copied().chain(["invented"]) {
        let j: Vec<f64> = all
            .iter()
            .filter(|c| c.stage == s)
            .filter_map(|c| c.places_to_jump)
            .map(|x| x as f64)
            .collect();
        if j.is_empty() {
            continue;
        }
        let n = j.len();
        let b = |lo: f64, hi: f64| pct(j.iter().filter(|&&x| x >= lo && x <= hi).count(), n);
        let mean = j.iter().sum::<f64>() / n as f64;
        let med = median(&mut j.clone());
        writeln!(
            o,
            "| {s} | {med} | {mean:.1} | {} | {} | {} | {} |",
            b(1.0, 1.0),
            b(2.0, 3.0),
            b(4.0, 10.0),
            b(11.0, 1e9)
        )
        .unwrap();
    }

    // ICM pressure by stage (regular ICM recipe only).
    if draw.recipe == "icm" {
        pressure(&mut o, draw, &spots);
    }
    match arg("--out", "").as_str() {
        "" => print!("{o}"),
        p => std::fs::write(p, &o).unwrap(),
    }
}

/// Bubble factor by stage from the ladder and the stacks alone: for each of 12 spots per stage (1,000 entries, 12.5 % paid)
/// the field is the spot's players left, every other stack drawn from the stage's shape; hero and villain both hold the
/// field's median stack (row A), or hero half of it and villain the median (row B).
fn pressure(o: &mut String, draw: &DrawV3, spots: &[(u64, theta_api::datagen::draw::Spot)]) {
    let ladder = ladders()
        .unwrap()
        .iter()
        .find(|l| l.entries == 1000 && l.paid_permille == 125)
        .unwrap();
    let prizes: Vec<f64> = ladder.prizes.iter().map(|&p| p as f64).collect();
    writeln!(
        o,
        "\n### ICM pressure by stage (bubble factor, from the ladder `{}` and the stacks alone)\n",
        ladder.id
    )
    .unwrap();
    writeln!(o, "Bubble factor = (equity now - equity if busted) / (equity if the villain is busted - equity now). Required equity = BF / (1 + BF) for an all-in against the villain. 12 spots per stage with 1,000 entries and 12.5 % paid; the field's other stacks are drawn from the stage's stack shape (field_stacks.json, or the log-normal fallback where it is thin); DE-ICM above 9 players, Malmuth-Harville at or below. Row A: hero and villain both on the field's median stack. Row B: hero on half the median, villain on the median (hero covered).\n").unwrap();
    writeln!(o, "| Stage | Players left (median) | BF, A (median) | BF, A (mean) | Required equity, A | BF, B (median) | Required equity, B |\n|---|---|---|---|---|---|---|").unwrap();
    let mut curve = vec![];
    for s in STAGES {
        let picks: Vec<&(u64, theta_api::datagen::draw::Spot)> = spots
            .iter()
            .filter(|x| {
                let c = x.1.v3.as_ref().unwrap();
                c.stage == s && c.field_size == 1000 && c.paid_permille == 125
            })
            .take(12)
            .collect();
        let (mut a, mut b, mut left) = (vec![], vec![], vec![]);
        for (n, sp) in picks {
            let c = sp.v3.as_ref().unwrap();
            let mut rng = IntRng::for_spot(draw.seed ^ 0xB0B, *n);
            let (field, _) =
                draw.others(&mut rng, &c.stage, c.share_left_bp, c.players_left as usize);
            let mut f: Vec<f64> = field.iter().map(|&x| x as f64 / 100.0).collect();
            let mut sorted = f.clone();
            sorted.sort_by(|x, y| x.total_cmp(y));
            let med = sorted[sorted.len() / 2];
            // Hero and villain are two of the field's players; the rest are the others.
            f.truncate(c.players_left as usize - 2);
            a.push(bubble_factor(med, med, &f, &prizes).0);
            b.push(bubble_factor(med / 2.0, med, &f, &prizes).0);
            left.push(c.players_left as f64);
        }
        let mean = a.iter().sum::<f64>() / a.len() as f64;
        let (ma, mb) = (median(&mut a), median(&mut b));
        curve.push((s, ma, mb));
        writeln!(
            o,
            "| {s} | {} | {ma:.3} | {mean:.3} | {:.1}% | {mb:.3} | {:.1}% |",
            median(&mut left),
            ma / (1.0 + ma) * 100.0,
            mb / (1.0 + mb) * 100.0
        )
        .unwrap();
    }
    let v = |k: &str| curve.iter().find(|c| c.0 == k).unwrap().1;
    writeln!(o, "\nCheck (row A median BF): bubble {:.3} -> in_money {:.3} -> deep {:.3} -> tables_3_2 {:.3} -> final_table {:.3}; drops after the bubble: {}; rises from deep to the final table: {}.", v("bubble"), v("in_money"), v("deep"), v("tables_3_2"), v("final_table"), v("in_money") < v("bubble"), v("final_table") > v("deep")).unwrap();
}
