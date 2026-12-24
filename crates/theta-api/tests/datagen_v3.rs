//! int-v3 (src/datagen/draw_v3.rs) and record v2: the draw against its fixture, the shares of every dimension over a
//! large draw, the invariants, the v1 / v2 validator round trip, tournament ICM over the whole field, and the worker's refusal of
//! proposed mixes. Two spots are solved for real (the other solve-heavy tests are in tests/datagen.rs).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use theta_api::datagen::arrays;
use theta_api::datagen::blocks::Blocks;
use theta_api::datagen::draw::Spot;
use theta_api::datagen::draw_v3::{self, ladders, online_antes, SpotV3, CHIP, MH, MTT, STAGES};
use theta_api::datagen::hub::{DryRunStore, Store};
use theta_api::datagen::inputs::Inputs;
use theta_api::datagen::mixes::{self, Mix};
use theta_api::datagen::record::{self, validate_line, Code, Expect, Record, Refusal};
use theta_api::datagen::shard;
use theta_api::datagen::solve::{Outputs, PlayerOut, Solved};
use theta_api::datagen::worker::{self, Options};
use theta_runtime::tempdir::TempDir;

fn mix(id: u32) -> &'static Mix {
    mixes::find(mixes::builtin(), id).unwrap()
}
fn blocks() -> &'static Blocks {
    Blocks::builtin()
}
fn draw(m: u32, n: u64) -> Spot {
    mix(m).draw.as_ref().unwrap().draw(n)
}
fn ctx(m: u32, n: u64) -> SpotV3 {
    draw(m, n).v3.expect("an int-v3 spot")
}

/// theta-payout's standard fitted ladder as the data file's rows: one buy-in = 100 units, the first prize takes the
/// rounding so the ladder sums to the pool.
fn standard_rows() -> String {
    let mut rows = Vec::new();
    for entries in [1000u64, 2000] {
        for paid in [125u64, 150] {
            let pool = entries * 100;
            let p =
                theta_payout::ladder::standard(entries as usize, pool as f64, paid as f64 / 1000.0)
                    .unwrap();
            let mut prizes: Vec<u64> = p.iter().map(|x| x.round() as u64).collect();
            let rest: u64 = prizes[1..].iter().sum();
            prizes[0] = pool - rest;
            let list = prizes
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            rows.push(format!(
                "    {{\"id\": \"std-{entries}-p{paid}\", \"source\": \"theta-payout standard fitted ladder (theta_payout::ladder::standard): {entries} entries, {}% paid, min cash about 2 buy-ins; PLACEHOLDER until real ladders are added\", \"placeholder\": true, \"entries\": {entries}, \"paid_permille\": {paid}, \"min_cash_buyins_centi\": 200, \"buyin_units\": 100, \"prizes\": [{list}]}}",
                paid as f64 / 10.0
            ));
        }
    }
    format!("{{\n  \"about\": \"Payout ladders the int-v3 draw reads (one is drawn per spot among those with the spot's field size and share paid). Every row below is a PLACEHOLDER: theta-payout's standard fitted ladder. Real ladders (ACR structure sheets, public results pages) are new rows with their own source and placeholder false: no code change, but a new file means a new mix (the mix pins this file's sha256). Prizes in units of one buy-in/100, first place first, summing to entries x buyin_units.\",\n  \"ladders\": [\n{}\n  ]\n}}\n", rows.join(",\n"))
}

#[test]
fn the_placeholder_ladders_are_theta_payouts_standard_ladder() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../datagen/ladders/ladders.json");
    let want = standard_rows();
    if std::env::var("DATAGEN_WRITE_LADDERS").as_deref() == Ok("1") {
        std::fs::write(&path, &want).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), want, "datagen/ladders/ladders.json is not the standard ladder (DATAGEN_WRITE_LADDERS=1 rewrites it; then a new mix)");
}

// ---------------------------------------------------------------------------------------------------------------
// Mixes, the fixture and determinism

#[test]
fn the_v3_mixes_are_proposed_record_v2_and_pin_their_data() {
    for (id, name, kind, recipe) in [
        (6, "p2-icm-v3", mixes::Kind::HuIcm, "icm"),
        (7, "p2-chips-v3", mixes::Kind::HuChips, "chip"),
        (8, "p2-invented-v3", mixes::Kind::HuIcm, "invented"),
    ] {
        let m = mix(id);
        assert_eq!(
            (
                m.entry.name.as_str(),
                m.entry.status.as_str(),
                m.kind,
                m.record_schema,
                m.tags.label_schema
            ),
            (name, "proposed", kind, 2, 2)
        );
        assert_eq!(m.draw.as_ref().unwrap().version(), "int-v3");
        assert_eq!(m.entry.recipe["draw"]["recipe"], recipe);
    }
    // Mixes 1-4 still write record v1.
    assert!((1..=4).all(|i| mix(i).record_schema == 1));
    // An edited data file (here: the recipe's pin) is refused.
    let mut v: Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
    v["mixes"][6]["recipe"]["draw"]["data"]["ladders_sha256"] = json!("0".repeat(64));
    v["mixes"][6]["sha256"] = json!(mixes::recipe_sha(&v["mixes"][6]["recipe"]));
    assert!(mixes::parse(&v.to_string())
        .unwrap_err()
        .contains("ladders.json changed"));
    // A v3 recipe that says record_schema 1 is refused.
    let mut v: Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
    v["mixes"][8]["recipe"]["record_schema"] = json!(1);
    v["mixes"][8]["sha256"] = json!(mixes::recipe_sha(&v["mixes"][8]["recipe"]));
    assert!(mixes::parse(&v.to_string())
        .unwrap_err()
        .contains("record_schema must be 2"));
}

fn fixture_numbers() -> Vec<u64> {
    (0..300)
        .chain((0..200u64).map(|i| (i * 134_217_689) % (4 << 24)))
        .collect()
}

fn fixture_text() -> String {
    let mut out = String::from("# theta datagen int-v3 draw fixture: mix number sha256(canonical spot). Regenerate only for a new draw version.\n");
    for id in [6u32, 7, 8] {
        for n in fixture_numbers() {
            let s = draw(id, n).canonical_json();
            if n < 2 {
                out += &format!(
                    "# {id} {n} {}\n",
                    &s[s.find("\"v3\"").unwrap()..][..600.min(s.len() - s.find("\"v3\"").unwrap())]
                );
            }
            out += &format!("{id} {n} {}\n", mixes::sha256_hex(s.as_bytes()));
        }
    }
    out
}

/// The cross-chip check of the int-v3 mixes (the draw uses integers only): byte-identical across runs and machines.
#[test]
fn the_v3_draw_is_byte_identical_to_the_fixture() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../datagen/fixtures/draw_v3_fixture.txt");
    let got = fixture_text();
    assert_eq!(got, fixture_text(), "two runs differ");
    if std::env::var("DATAGEN_WRITE_FIXTURE").as_deref() == Ok("1") {
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path).expect("datagen/fixtures/draw_v3_fixture.txt");
    if got != want {
        let bad = got.lines().zip(want.lines()).find(|(a, b)| a != b);
        panic!(
            "the int-v3 draw differs from the fixture on this machine: first difference {bad:?}"
        );
    }
}

#[test]
fn the_v3_draw_keeps_the_v2_board_ranges_and_spr_and_the_old_mixes_unchanged() {
    // The board, ranges and SPR of an int-v3 mix are int-v2's under the same seed and parameters.
    let m = mix(6);
    let d = m.draw.as_ref().unwrap();
    let mut v2: Value = mix(4).entry.recipe["draw"].clone();
    v2["seed"] = json!(6);
    let v2 = mixes::Draw::parse(&v2).unwrap();
    for n in [0u64, 1, 77, 5_000_000] {
        let (a, b) = (d.draw(n), v2.draw(n));
        assert_eq!(
            (&a.board, a.spr_centi, &a.ranges, &a.canonical, &a.suit_perm),
            (&b.board, b.spr_centi, &b.ranges, &b.canonical, &b.suit_perm)
        );
    }
    // An older mix's spot carries no v3 block, so its bytes are as before.
    assert!(draw(4, 3).v3.is_none() && !draw(4, 3).canonical_json().contains("\"v3\""));
}

// ---------------------------------------------------------------------------------------------------------------
// Shares over a large draw

const N: u64 = 30_000;

fn tally<K: Ord + Clone>(items: impl Iterator<Item = K>) -> BTreeMap<K, u64> {
    let mut m = BTreeMap::new();
    for k in items {
        *m.entry(k).or_insert(0u64) += 1;
    }
    m
}

/// `got` of `of` within `tol` (absolute, as a share) of `want` permille.
fn near(what: &str, got: u64, of: u64, want_permille: u64, tol_permille: u64) {
    let g = got as f64 * 1000.0 / of as f64;
    assert!(
        (g - want_permille as f64).abs() <= tol_permille as f64,
        "{what}: {g:.1} / 1,000, wanted {want_permille} +- {tol_permille} ({got} of {of})"
    );
}

fn contexts(m: u32, n: u64) -> Vec<SpotV3> {
    (0..n).map(|i| ctx(m, 1_000_000 + i)).collect()
}

#[test]
fn the_icm_draw_realises_every_share_of_the_recipe() {
    let all = contexts(6, N);
    let recipe = &mix(6).entry.recipe["draw"];
    // Stages.
    let stages = tally(all.iter().map(|c| c.stage.clone()));
    for s in recipe["stages_permille"].as_array().unwrap() {
        near(
            s[0].as_str().unwrap(),
            stages[s[0].as_str().unwrap()],
            N,
            s[1].as_u64().unwrap(),
            12,
        );
    }
    assert_eq!(stages.len(), STAGES.len());
    // Live / online, field size, share paid, ladders.
    let venue = tally(all.iter().map(|c| c.venue.clone()));
    near("live", venue["live"], N, 500, 15);
    let field = tally(all.iter().map(|c| c.field_size));
    near("1,000 entries", field[&1000], N, 500, 15);
    near("2,000 entries", field[&2000], N, 500, 15);
    let paid = tally(all.iter().map(|c| c.paid_permille));
    near("12.5 % paid", paid[&125], N, 500, 15);
    let ladder = tally(all.iter().map(|c| c.ladder_id.clone().unwrap()));
    assert_eq!(ladder.len(), 4);
    for (id, c) in &ladder {
        near(id, *c, N, 250, 15);
    }
    // Formats and empty seats per venue (stages with a free table: not final tables or heads-up).
    for (name, formats, full, one) in [
        ("live", [(9u64, 500u64), (8, 300), (6, 200)], 600u64, 200u64),
        ("online", [(9, 50), (8, 550), (6, 400)], 500, 250),
    ] {
        let v: Vec<&SpotV3> = all.iter().filter(|c| c.venue == name).collect();
        let (nv, free): (u64, Vec<&&SpotV3>) = (
            v.len() as u64,
            v.iter()
                .filter(|c| c.stage != "final_table" && c.stage != "heads_up")
                .collect(),
        );
        let fmt = tally(v.iter().map(|c| c.max_seats));
        for (m, share) in formats {
            near(&format!("{name} {m}-max"), fmt[&m], nv, share, 25);
        }
        let nf = free.len() as u64;
        let empty = tally(free.iter().map(|c| (c.max_seats - c.seats_taken).min(2)));
        near(&format!("{name} full"), empty[&0], nf, full, 25);
        near(&format!("{name} one empty"), empty[&1], nf, one, 25);
        near(
            &format!("{name} two or more empty"),
            empty[&2],
            nf,
            1000 - full - one,
            25,
        );
        // Down to 5 seated (6-max: 4), reached.
        assert!(
            free.iter().any(|c| c.max_seats == 9 && c.seats_taken == 5)
                && free.iter().any(|c| c.max_seats == 6 && c.seats_taken == 4),
            "{name}"
        );
    }
    // Antes: live 1 bb on the big blind; online every player, the stage's share of the big blind.
    for c in &all {
        if c.venue == "live" {
            assert_eq!((c.ante_type.as_str(), c.ante_milli_bb), ("bb", 1000));
        } else {
            assert_eq!(
                (c.ante_type.as_str(), c.ante_milli_bb),
                ("all", online_antes().unwrap()[&c.stage])
            );
        }
    }
    // The model: Malmuth-Harville exactly when the table is the field left.
    for c in &all {
        assert_eq!(
            c.icm_model,
            if c.players_left == c.seats_taken {
                MH
            } else {
                MTT
            },
            "{c:?}"
        );
    }
}

#[test]
fn players_left_are_log_uniform_inside_a_stage_and_final_tables_keep_their_format() {
    let all = contexts(6, N);
    // Early (1,000 entries): 500-1,000 left, log-uniform: the median is 500 x 2^0.5 = 707.
    let early: Vec<u64> = all
        .iter()
        .filter(|c| c.stage == "early" && c.field_size == 1000)
        .map(|c| c.players_left)
        .collect();
    assert!(early.iter().all(|&l| (500..=1000).contains(&l)));
    let below = early.iter().filter(|&&l| l < 707).count() as u64;
    near(
        "early below the log-midpoint",
        below,
        early.len() as u64,
        500,
        40,
    );
    // Bubble: just above the places paid.
    assert!(all
        .iter()
        .filter(|c| c.stage == "bubble")
        .all(|c| c.players_left > c.places_paid && c.players_left * 100 <= c.places_paid * 112));
    // Final tables seat everyone left, 3 up to the format's seats; then heads-up.
    for c in all.iter().filter(|c| c.stage == "final_table") {
        assert!((3..=c.max_seats).contains(&c.players_left) && c.seats_taken == c.players_left);
    }
    assert!(all
        .iter()
        .filter(|c| c.stage == "heads_up")
        .all(|c| c.players_left == 2 && c.seats_taken == 2));
    // The pay-jump distance: above the money it is the busts left to the money.
    for c in all.iter().filter(|c| c.stage == "bubble") {
        assert_eq!(c.places_to_jump, Some(c.players_left - c.places_paid));
    }
    assert!(all.iter().filter(|c| c.stage == "final_table").all(|c| c
        .places_to_jump
        .is_some_and(|j| j >= 1 && j <= c.players_left)));
}

#[test]
fn the_chip_draw_shares_the_stage_draw_and_the_invented_draw_is_off_shape() {
    let (icm, chip) = (contexts(6, 8_000), contexts(7, 8_000));
    for s in STAGES {
        let a = icm.iter().filter(|c| c.stage == s).count() as u64;
        let b = chip.iter().filter(|c| c.stage == s).count() as u64;
        near(&format!("chip {s}"), b, 8_000, a * 1000 / 8_000, 30);
    }
    assert!(chip
        .iter()
        .all(|c| c.icm_model == CHIP && c.ladder_id.is_none() && c.recipe == "chip"));
    assert!(draw(7, 3).tour.is_none() && draw(6, 3).tour.is_some());
    // Invented: 3-9 handed, its own tournament, every ladder and stack shape, odd antes.
    let inv = contexts(8, 8_000);
    assert!(inv.iter().all(|c| c.stage == "invented"
        && (3..=9).contains(&c.players_left)
        && c.icm_model == MH
        && c.seats_taken == c.players_left
        && c.seats_taken <= c.max_seats));
    let ladders = tally(inv.iter().map(|c| c.ladder_id.clone().unwrap()));
    assert_eq!(ladders.len(), 5, "{ladders:?}");
    for (id, c) in &ladders {
        assert!(*c > 8_000 * 120 / 1000, "{id}: {c}");
    }
    let shapes = tally(inv.iter().map(|c| c.stack_source.clone()));
    assert_eq!(shapes.len(), 5);
    assert!(inv.iter().any(|c| c.players_left == 3) && inv.iter().any(|c| c.players_left == 4));
    assert!(
        inv.iter().any(|c| c.ante_type == "none")
            && inv
                .iter()
                .any(|c| c.venue == "live" && c.ante_milli_bb == 2000)
            && inv
                .iter()
                .any(|c| c.venue == "online" && c.ante_milli_bb == 1000)
    );
    // Off-shape on purpose: some table has a stack of more than 100 bb next to a micro stack.
    let weird = (0..3_000).map(|i| draw(8, i)).filter(|s| {
        let t = s.tour.as_ref().unwrap();
        t.others_centi.iter().any(|&x| x > 10_000) && t.others_centi.iter().any(|&x| x <= 300)
    });
    assert!(weird.count() > 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Invariants

#[test]
fn every_drawn_spot_keeps_its_invariants() {
    let pool = |id: &str| {
        ladders()
            .unwrap()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .clone()
    };
    for (m, n) in [(6u32, 6_000u64), (7, 3_000), (8, 6_000)] {
        for i in 0..n {
            let s = draw(m, 2_000_000 + i);
            let c = s.v3.clone().unwrap();
            c.check(c.table_centi.len())
                .unwrap_or_else(|e| panic!("mix {m} spot {i}: {e}"));
            assert!(
                c.seats_taken <= c.max_seats && c.table_centi.iter().all(|&x| x >= 100),
                "{c:?}"
            );
            assert_eq!(c.table_centi.len() as u64, c.seats_taken);
            assert!(c.bounty_kind == "none" && c.bounties_centi.is_empty());
            // The ante matches the venue.
            assert_eq!(
                c.ante_type == "bb",
                c.venue == "live" && c.ante_milli_bb > 0,
                "{c:?}"
            );
            if let (Some(t), Some(id)) = (&s.tour, &c.ladder_id) {
                // The ladder sums to the prize pool; the solve's payouts are its top places.
                if m != 8 {
                    let l = pool(id);
                    assert_eq!(l.prizes.iter().sum::<u64>(), l.entries * l.buyin_units);
                    assert_eq!(l.prizes.len() as u64, c.places_paid);
                    assert_eq!(
                        t.payout_weights[..],
                        l.prizes[..(c.players_left as usize).min(l.prizes.len())]
                    );
                    assert!(
                        c.players_left <= c.field_size
                            && c.share_left_bp == c.players_left * 10_000 / c.field_size
                    );
                } else {
                    assert!(
                        !t.payout_weights.is_empty()
                            && t.payout_weights.len() as u64 <= c.players_left
                    );
                }
                // Everyone left has a stack, the table's first.
                assert_eq!(t.others_centi.len() as u64, c.players_left - 2);
                assert_eq!(c.table_centi[..2], t.behind_centi);
                assert_eq!(c.table_centi[2..], t.others_centi[..c.seats_taken as usize - 2]);
                assert!(t.others_centi.iter().all(|&x| x >= 100));
                assert!(t.behind_centi.iter().all(|&x| x > 0));
                assert_eq!(c.covering == "oop", t.behind_centi[0] > t.behind_centi[1]);
            }
            // The inputs of every spot build and carry the context.
            let inputs = Inputs::new(mix(m), &s).unwrap();
            assert_eq!(inputs.context.as_ref(), Some(&c));
            assert_eq!(
                inputs.payoff.players_left,
                s.tour.as_ref().map(|_| c.players_left as u32)
            );
        }
    }
}

#[test]
fn the_data_files_are_consistent() {
    for l in ladders().unwrap() {
        assert!(l.placeholder && l.source.contains("PLACEHOLDER") && !l.id.is_empty());
        assert_eq!(l.prizes.iter().sum::<u64>(), l.entries * l.buyin_units);
        // The min cash is about 2 buy-ins.
        assert!(
            (190..=215).contains(l.prizes.last().unwrap()),
            "{}: min cash {}",
            l.id,
            l.prizes.last().unwrap()
        );
        assert!(l.prizes.windows(2).all(|w| w[1] <= w[0]));
    }
    assert_eq!(online_antes().unwrap().len(), STAGES.len());
    let _ = draw_v3::stage_range("early", 1000, 125, 9);
    // Stage ranges tile the field without a gap: each stage starts one above the next stage's top.
    for (field, paid) in [(1000u64, 125u64), (1000, 150), (2000, 250), (2000, 300)] {
        let top = |s: &str| draw_v3::stage_range(s, field, paid, 9).unwrap();
        assert_eq!(top("early").1, field);
        for w in [
            "early",
            "middle",
            "approach",
            "bubble",
            "in_money",
            "deep",
            "tables_3_2",
        ]
        .windows(2)
        {
            assert_eq!(
                top(w[0]).0,
                top(w[1]).1 + 1,
                "{} / {} at {field}-{paid}",
                w[0],
                w[1]
            );
        }
        assert_eq!(top("tables_3_2").0, 10);
    }
}

#[test]
fn the_context_check_refuses_broken_spots() {
    let base = ctx(8, 12);
    let n = base.seats_taken as usize;
    type Edit = Box<dyn Fn(&mut SpotV3)>;
    let mut cases: Vec<(&str, Edit)> = vec![
        (
            "too many seats",
            Box::new(|c| c.max_seats = c.seats_taken - 1),
        ),
        ("a zero stack", Box::new(|c| c.table_centi[0] = 0)),
        (
            "a live event with an all-player ante",
            Box::new(|c| (c.venue, c.ante_type) = ("live".into(), "all".into())),
        ),
        (
            "players left above the field",
            Box::new(|c| c.players_left = c.field_size + 1),
        ),
        ("a wrong share", Box::new(|c| c.share_left_bp = 1)),
        (
            "bounties without a kind",
            Box::new(|c| c.bounties_centi = vec![1; c.table_centi.len()]),
        ),
        (
            "Malmuth-Harville for more players than seats",
            Box::new(|c| c.players_left += 1),
        ),
    ];
    cases.push(("an unknown venue", Box::new(|c| c.venue = "casino".into())));
    for (what, f) in cases {
        let mut c = base.clone();
        f(&mut c);
        assert!(c.check(n).is_err(), "{what}: accepted");
    }
    assert!(base.check(n).is_ok());
    // A regular spot outside its stage's players-left range.
    let mut c = ctx(6, 5);
    c.players_left = c.field_size / 2 + 5 * (c.field_size / 100);
    c.stage = "bubble".into();
    assert!(c.check(c.seats_taken as usize).is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// Record v2 and the validator

fn fake_outputs(i: &Inputs) -> Outputs {
    let n = arrays::unblocked_combos(&arrays::board_cards(&i.board).unwrap()).len();
    let icm = i.payoff.kind != "chip";
    let base = if icm { 0.0 } else { i.pot_bb / 2.0 };
    let ev = arrays::f32s_of(&vec![base; n]);
    let p = PlayerOut {
        ev: ev.clone(),
        checkdown: ev.clone(),
        br: Some(ev.clone()),
        snap: Some(ev.clone()),
        chip_ev: icm.then(|| ev.clone()),
        ev_total: i.pot_bb / 2.0,
        checkdown_total: i.pot_bb / 2.0,
        exploitability: 0.0,
    };
    Outputs {
        level: "combo".into(),
        combo_order: "theta-cards-v1".into(),
        n,
        players: vec![p.clone(), p],
        root: None,
        exploitability_pct: i.solver.target_pct / 2.0,
        curve: vec![(20, 1.0)],
        iterations: 40,
        converged: true,
        stalled: false,
        retried: false,
        snap_iteration: 20,
        seconds: 1.0,
        peak_rss_bytes: None,
        tree_bytes: None,
        extras: Default::default(),
    }
}

fn good_record(m: u32, n: u64) -> Record {
    let mx = mix(m);
    let inputs = Inputs::new(mx, &draw(m, n)).unwrap();
    let outputs = fake_outputs(&inputs);
    Record {
        schema: mx.record_schema,
        mix: m,
        mix_sha256: mx.entry.sha256.clone(),
        n,
        block: blocks().block_of(n),
        slot: 0,
        of: 1,
        tags: mx.tags.clone(),
        inputs,
        outputs: Some(outputs),
        error: None,
        code: Code {
            version: "0.1.0".into(),
            git: "abc1234".into(),
        },
        device: "cpu".into(),
        precision: "cpu: 16-bit strategy storage, f32 arithmetic".into(),
        storage: "16-bit".into(),
        gpu_refused: None,
        gpu_sums: None,
        gpu_kernel: None,
        machine: "test".into(),
        started: 1.0,
        finished: 2.0,
        source: None,
        extras: Default::default(),
    }
}

fn check(r: &Record) -> Result<record::Valid, Refusal> {
    validate_line(
        &serde_json::to_string(r).unwrap(),
        mixes::builtin(),
        blocks(),
        &Expect::default(),
    )
}

#[test]
fn the_validator_reads_record_v1_and_v2_and_round_trips_both() {
    let n = 16_777_216 + 9;
    // v1 (mixes 1-4) as before, v2 (the int-v3 mixes that are solvable here).
    for m in [1, 2, 3, 4, 7, 8] {
        let r = good_record(m, n);
        assert_eq!(r.schema, if m >= 6 { 2 } else { 1 });
        assert_eq!(r.inputs.context.is_some(), m >= 6, "mix {m}");
        assert!(check(&r).is_ok(), "mix {m}: {:?}", check(&r).err());
        // JSON round trip: the record read back is the record written, and passes again.
        let text = serde_json::to_string(&r).unwrap();
        let back: Record = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), text, "mix {m}");
        assert!(validate_line(&text, mixes::builtin(), blocks(), &Expect::default()).is_ok());
    }
    // A v1 record has no `context` key in its text; a v2 one does.
    assert!(!serde_json::to_string(&good_record(4, n))
        .unwrap()
        .contains("\"context\""));
    let v2 = serde_json::to_string(&good_record(8, n)).unwrap();
    for key in [
        "stage",
        "share_left_bp",
        "players_left",
        "field_size",
        "places_paid",
        "venue",
        "ante_type",
        "ante_milli_bb",
        "max_seats",
        "seats_taken",
        "ladder_id",
        "ladder_source",
        "ladder_placeholder",
        "icm_model",
        "recipe_version",
        "bounty_kind",
        "bounties_centi",
    ] {
        assert!(v2.contains(&format!("\"{key}\"")), "{key}");
    }
    // Wrong schema for the mix, a v2 record without its context, a tampered context.
    let mut r = good_record(8, n);
    r.schema = 1;
    assert_eq!(check(&r).unwrap_err().code(), "schema");
    let mut r = good_record(4, n);
    r.schema = 2;
    assert_eq!(check(&r).unwrap_err().code(), "schema");
    let mut r = good_record(8, n);
    r.inputs.context = None;
    assert_eq!(check(&r).unwrap_err().code(), "schema");
    let mut r = good_record(8, n);
    r.inputs.context.as_mut().unwrap().ante_milli_bb += 1;
    assert_eq!(check(&r).unwrap_err().code(), "redraw_mismatch");
    let mut r = good_record(8, n);
    r.inputs.context.as_mut().unwrap().seats_taken = 99;
    assert_eq!(check(&r).unwrap_err().code(), "schema");
    let mut r = good_record(7, n);
    r.inputs.context.as_mut().unwrap().stage = "bubble".into();
    assert!(check(&r).is_err());
    // An unknown schema number.
    let mut v: Value = serde_json::from_str(&v2).unwrap();
    v["schema"] = json!(3);
    assert_eq!(
        validate_line(
            &v.to_string(),
            mixes::builtin(),
            blocks(),
            &Expect::default()
        )
        .unwrap_err()
        .code(),
        "schema"
    );
}

#[test]
fn the_icm_v3_inputs_say_which_model_values_them() {
    // A spot whose table is the field (a final table) and one of a larger field are both solvable from their inputs.
    let mut mh = None;
    let mut mtt = None;
    for i in 0..400 {
        let s = draw(6, i);
        let inputs = Inputs::new(mix(6), &s).unwrap();
        let c = inputs.context.clone().unwrap();
        match c.icm_model.as_str() {
            MH if mh.is_none() => mh = Some(inputs),
            MTT if mtt.is_none() => mtt = Some(inputs),
            _ => {}
        }
    }
    let (mh, mtt) = (
        mh.expect("a final-table spot"),
        mtt.expect("a big-field spot"),
    );
    assert!(mh.solvable().is_ok() && mh.flop_icm().unwrap().is_some());
    let c = mtt.context.clone().unwrap();
    assert!(c.players_left > c.seats_taken);
    mtt.solvable().unwrap();
    let icm = mtt.flop_icm().unwrap().unwrap();
    assert_eq!(icm.others.len() as u64, c.players_left - 2);
    // The table alone in place of the field (records of the first draft) is refused, and so is a stack of the table
    // that differs from the context.
    let mut short = mtt.clone();
    short.payoff.stacks_bb.as_mut().unwrap().truncate(c.seats_taken as usize);
    assert!(short.solvable().unwrap_err().contains("players left"));
    let mut moved = mtt.clone();
    moved.payoff.stacks_bb.as_mut().unwrap()[2] += 1.0;
    assert!(moved.solvable().unwrap_err().contains("table_centi"));
}

/// A big-field spot solves from its record inputs with the tournament's own values.
#[test]
#[cfg_attr(miri, ignore = "a flop solve")]
fn a_big_field_spot_solves_from_its_inputs() {
    let inputs = (0..400)
        .map(|i| Inputs::new(mix(6), &draw(6, i)).unwrap())
        .find(|i| i.context.as_ref().is_some_and(|c| c.icm_model == MTT && c.players_left > 100) && i.eff_stack_bb() < 20.0)
        .expect("a shallow big-field spot");
    let solved = theta_api::datagen::solve::solve_inputs_at(&inputs, theta_postflop::realize::FlopDevice::Cpu, 5.0).unwrap();
    let o = &solved.outputs;
    assert!(solved.device == "cpu" && o.converged && o.exploitability_pct <= 5.0 && o.tree_bytes > Some(0));
    // The validator's rules, with the target this solve had.
    let mut at_5 = inputs.clone();
    at_5.solver.target_pct = 5.0;
    record::check_outputs(&at_5, o, false).unwrap();
}

/// Every record of the ICM mix says what it was: stage, players left, payouts, every stack, the ICM model and the recipe's
/// version, for every stage and with either player covering, and it reads back the same.
#[test]
fn an_icm_record_stores_the_whole_tournament() {
    let mut seen = BTreeMap::<(String, String), u64>::new();
    for n in 0..400 {
        let i = Inputs::new(mix(6), &draw(6, 3_000_000 + n)).unwrap();
        let v: Value = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        let (c, p) = (&v["context"], &v["payoff"]);
        let left = c["players_left"].as_u64().unwrap();
        let stacks = p["stacks_bb"].as_array().unwrap();
        let ladder = p["ladder"].as_array().unwrap();
        assert_eq!((stacks.len() as u64, p["players_left"].as_u64()), (left, Some(left)));
        assert!(!ladder.is_empty() && ladder.len() as u64 <= left && ladder.len() as u64 == left.min(c["places_paid"].as_u64().unwrap()));
        assert!(STAGES.contains(&c["stage"].as_str().unwrap()));
        assert_eq!(c["recipe_version"], "icm-v3.1-draft");
        assert_eq!(c["icm_model"], if left == c["seats_taken"].as_u64().unwrap() { MH } else { MTT });
        let (a, b) = (stacks[0].as_f64().unwrap(), stacks[1].as_f64().unwrap());
        assert_eq!(c["covering"], if a > b { "oop" } else if b > a { "ip" } else { "equal" });
        assert!((0..2).all(|k| i.payoff.swing[k] > 0.0 && i.payoff.lose[k] >= 0.0 && i.payoff.lose[k] + i.payoff.swing[k] <= 1.0));
        i.solvable().unwrap();
        *seen.entry((c["stage"].as_str().unwrap().into(), c["covering"].as_str().unwrap().into())).or_default() += 1;
        let back: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(back, i);
    }
    for s in STAGES {
        for side in ["oop", "ip"] {
            assert!(seen.contains_key(&(s.to_string(), side.to_string())), "no {s} spot with {side} covering: {seen:?}");
        }
    }
}

/// What a record says its pot is worth is what the study solver says of the same table: `postflop_solve` values it through the
/// preflop engine's equity models, not through the record's code. One spot per stage, on a river (the board does not matter).
#[test]
fn the_recorded_pot_worth_is_postflop_solves() {
    let mut left: Vec<&str> = STAGES.to_vec();
    for n in 0..2000 {
        let i = Inputs::new(mix(6), &draw(6, 3_100_000 + n)).unwrap();
        let c = i.context.as_ref().unwrap();
        let Some(k) = left.iter().position(|s| *s == c.stage) else { continue };
        let icm = i.flop_icm().unwrap().unwrap();
        let out = theta_api::call("postflop_solve", &json!({
            "board": "Kh7d2c5s9d", "pot": i.pot_bb, "stack": i.eff_stack_bb(), "chip_unit": 0.01, "oop_range": "AA,QJ", "ip_range": "KK,A5s",
            "equity": {"model": "mtt_icm", "method": "de", "payouts": icm.payouts, "other_stacks": icm.others},
            "table": {"stacks": icm.behind}, "max_iterations": 10, "threads": 1, "device": "cpu", "cache": false,
        })).unwrap_or_else(|e| panic!("{}: {e}", c.stage)).json;
        let (got, want) = ((i.payoff.swing[0] + i.payoff.swing[1]) / 2.0, out["pot_value"].as_f64().unwrap());
        assert!((got / want - 1.0).abs() < 1e-6, "{}, {} left: {got:e} vs {want:e}", c.stage, c.players_left);
        left.swap_remove(k);
        if left.is_empty() {
            return;
        }
    }
    panic!("no spot of {left:?}");
}

/// A record is checked against the spot drawn again. What the pot is worth goes through exponentials in a large field, whose
/// last digit differs between machines: that is let through, a real difference is not.
#[test]
fn a_record_made_on_another_machine_passes_and_a_changed_one_does_not() {
    let n = (0..400).find(|&n| ctx(6, n).icm_model == MTT).expect("a big-field spot");
    let good = good_record(6, n);
    check(&good).unwrap();
    let mut other = good.clone();
    for x in other.inputs.payoff.swing.iter_mut().chain(&mut other.inputs.payoff.lose) {
        *x *= 1.0 + 1e-13;
    }
    assert_ne!(other.inputs, good.inputs);
    check(&other).unwrap();
    for change in [
        (|r: &mut Record| r.inputs.payoff.swing[0] *= 1.001) as fn(&mut Record),
        |r| r.inputs.payoff.lose[1] += 1e-5,
        |r| *r.inputs.payoff.stacks_bb.as_mut().unwrap().last_mut().unwrap() += 1.0,
        |r| r.inputs.payoff.ladder.as_mut().unwrap()[0] += 1.0,
    ] {
        let mut bad = good.clone();
        change(&mut bad);
        assert!(matches!(check(&bad), Err(Refusal::RedrawMismatch(_))), "{:?}", check(&bad));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The worker

fn opts(work: &Path, mix: u32) -> Options {
    let mut o = Options::new(mix, 1, 0, 1, work.to_path_buf());
    o.git = "abc1234".into();
    o.machine = "test-box".into();
    o.status_upload_seconds = 1e9;
    o.control_seconds = 0.0;
    o
}

fn fake_solve(i: &Inputs) -> Result<Solved, String> {
    Ok(Solved {
        outputs: fake_outputs(i),
        device: "cpu",
        gpu_refused: None,
        gpu_sums: None,
    })
}

#[test]
fn a_worker_refuses_the_proposed_v3_mixes_and_runs_one_only_when_allowed() {
    let (work, hub) = (TempDir::new("datagen-v3w"), TempDir::new("datagen-v3h"));
    let store = DryRunStore {
        root: hub.path().to_path_buf(),
    };
    for m in [6u32, 7, 8] {
        let mut o = opts(work.path(), m);
        o.allow_proposed = false;
        let e =
            worker::run(&o, mixes::builtin(), blocks(), &store, &fake_solve, "cpu").unwrap_err();
        assert!(e.contains("only proposed"), "mix {m}: {e}");
    }
    // A trial of each mix (the ICM one with large fields too) writes record v2 lines that pass the validator.
    for m in [6u32, 7, 8] {
        let (w, h) = (TempDir::new("datagen-v3t"), TempDir::new("datagen-v3u"));
        let mut o = opts(w.path(), m);
        o.allow_proposed = true;
        o.max_spots = Some(6);
        worker::run(
            &o,
            mixes::builtin(),
            blocks(),
            &DryRunStore {
                root: h.path().to_path_buf(),
            },
            &fake_solve,
            "cpu",
        )
        .unwrap();
        let root = h.path().to_path_buf();
        let mut count = 0;
        for f in (DryRunStore { root: root.clone() }).list("data").unwrap() {
            for l in shard::read_lines(&root.join(&f.path)).unwrap() {
                let v: Value = serde_json::from_str(&l).unwrap();
                assert_eq!(v["schema"], 2);
                assert!(v["inputs"]["context"]["stage"].is_string(), "{v}");
                assert!(validate_line(&l, mixes::builtin(), blocks(), &Expect::default()).is_ok());
                count += 1;
            }
        }
        assert_eq!(count, 6, "mix {m}");
    }
}

#[test]
fn the_resolve_check_works_on_v2_records() {
    use theta_api::datagen::check::{self, CheckOptions};
    let (work, hub, scratch) = (
        TempDir::new("datagen-v3cw"),
        TempDir::new("datagen-v3ch"),
        TempDir::new("datagen-v3cs"),
    );
    let store = DryRunStore {
        root: hub.path().to_path_buf(),
    };
    for m in [7u32, 8] {
        let mut o = opts(work.path(), m);
        o.allow_proposed = true;
        o.max_spots = Some(4);
        worker::run(&o, mixes::builtin(), blocks(), &store, &fake_solve, "cpu").unwrap();
    }
    let solve = |i: &Inputs, _made_on: &str| -> Result<Solved, String> {
        assert!(
            i.context.is_some(),
            "the re-solve reads a v2 record's inputs"
        );
        Ok(Solved {
            outputs: fake_outputs(i),
            device: "cpu",
            gpu_refused: None,
            gpu_sums: None,
        })
    };
    let co = CheckOptions {
        per_10000: 10_000,
        max_shards: 8,
        tolerance: 0.02,
        git: "abc".into(),
    };
    let report = check::run(
        &store,
        mixes::builtin(),
        blocks(),
        None,
        &co,
        &solve,
        &scratch.path().join("s"),
    )
    .unwrap();
    for m in ["7", "8"] {
        assert_eq!(
            (
                report["mixes"][m]["validated"].as_u64(),
                report["mixes"][m]["resolved"].as_u64(),
                report["mixes"][m]["disagreements"].as_u64()
            ),
            (Some(4), Some(4), Some(0)),
            "mix {m}: {report}"
        );
    }
}

/// A v2 record solved for real: read back from JSON, it solves again from its inputs alone to every output. The
/// iteration cap is cut so the test stays short; it is part of the inputs, so the rule still holds.
#[test]
fn a_v2_record_is_solved_again_from_its_own_fields_and_matches() {
    use theta_postflop::realize::FlopDevice;
    let mut i = Inputs::new(mix(8), &draw(8, 16_777_216 + 3)).unwrap();
    assert_eq!(
        (i.payoff.kind.as_str(), i.format.as_str()),
        ("icm", "theta-flop-spot-v2")
    );
    (i.solver.max_iterations, i.solver.retry_max_iterations) = (40, 0);
    let first = theta_api::datagen::solve::solve_inputs(&i, FlopDevice::Cpu)
        .unwrap()
        .outputs;
    let back: Inputs = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
    assert_eq!(back, i);
    let mut again = theta_api::datagen::solve::solve_inputs(&back, FlopDevice::Cpu)
        .unwrap()
        .outputs;
    (again.seconds, again.peak_rss_bytes) = (first.seconds, first.peak_rss_bytes);
    assert!(first.players.iter().all(|p| p.chip_ev.is_some()));
    assert_eq!(again, first);
    // The chip-EV mix too.
    let mut c = Inputs::new(mix(7), &draw(7, 16_777_216 + 3)).unwrap();
    (c.solver.max_iterations, c.solver.retry_max_iterations) = (40, 0);
    let a = theta_api::datagen::solve::solve_inputs(&c, FlopDevice::Cpu)
        .unwrap()
        .outputs;
    let mut b = theta_api::datagen::solve::solve_inputs(&c, FlopDevice::Cpu)
        .unwrap()
        .outputs;
    (b.seconds, b.peak_rss_bytes) = (a.seconds, a.peak_rss_bytes);
    assert_eq!(a, b);
}
