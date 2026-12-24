//! The leaf-net data fleet (src/datagen): mixes frozen, the cross-chip draw against its fixture, record v1 and
//! every refusal of the validator, the worker's stride / skip / resume / shards / STOP, the uploader against a
//! local mock of the Hugging Face API (nothing is sent anywhere), the re-solve check, the pre-flight gate.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use theta_api::datagen::arrays;
use theta_api::datagen::blocks::Blocks;
use theta_api::datagen::draw::{strength_order, Spot};
use theta_api::datagen::hub::{DryRunStore, HfToken, HubStore, Store};
use theta_api::datagen::inputs::{Inputs, CLASS169, COMBO1326};
use theta_api::datagen::mixes::{self, Mix};
use theta_api::datagen::record::{self, validate_line, Code, Expect, Record, Refusal};
use theta_api::datagen::shard::{self, ShardName};
use theta_api::datagen::solve::{Outputs, PlayerOut, Solved};
use theta_api::datagen::worker::{self, Options};
use theta_runtime::tempdir::TempDir;

fn mixes() -> &'static [Mix] {
    mixes::builtin()
}
fn blocks() -> &'static Blocks {
    Blocks::builtin()
}
fn mix(id: u32) -> &'static Mix {
    mixes::find(mixes(), id).unwrap()
}
fn draw(m: u32, n: u64) -> Spot {
    mix(m).draw.as_ref().unwrap().draw(n)
}

// ---------------------------------------------------------------------------------------------------------------
// Mixes and the draw

#[test]
fn the_built_in_mixes_load_and_their_class_order_is_todays_strength_order() {
    // Mixes 6-8 are the int-v3 mixes (tests/datagen_v3.rs).
    assert_eq!(mixes().len(), 9);
    assert_eq!(mix(0).kind, mixes::Kind::Legacy);
    assert_eq!(mix(5).kind, mixes::Kind::Import);
    let order = strength_order();
    for id in [1, 2, 3, 4, 6, 7, 8] {
        assert_eq!(mix(id).draw.as_ref().unwrap().class_order(), order.as_slice(), "mix {id}");
    }
    assert!(mix(1).ranges_per_class() && !mix(3).ranges_per_class() && mix(5).ranges_per_class());
    // No mix is open before the pre-flight gate passes.
    if theta_api::datagen::preflight::run().is_err() {
        assert!(mixes().iter().all(|m| m.entry.status != "open"), "a mix is open but the pre-flight gate fails");
    }
}

#[test]
fn an_edited_recipe_is_refused() {
    let edited = mixes::MIXES_JSON.replacen("\"noise_permille\": 300", "\"noise_permille\": 301", 1);
    assert_ne!(edited, mixes::MIXES_JSON);
    let e = mixes::parse(&edited).unwrap_err();
    assert!(e.contains("recipe edited"), "{e}");
    let mut v: Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
    v["mixes"][1]["recipe"]["solve"]["not_a_setting"] = json!(1);
    v["mixes"][1]["sha256"] = json!(mixes::recipe_sha(&v["mixes"][1]["recipe"]));
    let e = mixes::parse(&v.to_string()).unwrap_err();
    assert!(e.contains("exactly the fields"), "{e}");
    // An import without its licence attribution.
    let mut v: Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
    v["mixes"][5]["recipe"]["source"].as_object_mut().unwrap().remove("attribution");
    v["mixes"][5]["sha256"] = json!(mixes::recipe_sha(&v["mixes"][5]["recipe"]));
    assert!(mixes::parse(&v.to_string()).unwrap_err().contains("attribution"));
}

/// The numbers the fixture covers: 500 in a row from 0, and 500 spread over blocks 0-3.
fn fixture_numbers() -> Vec<u64> {
    (0..500).chain((0..500u64).map(|i| (i * 134_217_689) % (4 << 24))).collect()
}

fn fixture_text() -> String {
    let mut out = String::from("# theta datagen draw fixture: mix number sha256(canonical spot). Regenerate only for a new draw version.\n");
    for id in [1u32, 2, 3, 4] {
        for n in fixture_numbers() {
            let s = draw(id, n).canonical_json();
            if n < 2 {
                out += &format!("# {id} {n} {}\n", &s[..s.len().min(300)]);
            }
            out += &format!("{id} {n} {}\n", mixes::sha256_hex(s.as_bytes()));
        }
    }
    out
}

/// The cross-chip check: 1,000 numbers per mix drawn here (macOS arm64, Linux and Windows x86-64 in CI) must
/// give byte-identical spots to the checked-in fixture.
#[test]
fn the_draw_is_byte_identical_to_the_fixture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../datagen/fixtures/draw_fixture.txt");
    let got = fixture_text();
    if std::env::var("DATAGEN_WRITE_FIXTURE").as_deref() == Ok("1") {
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path).expect("datagen/fixtures/draw_fixture.txt");
    if got != want {
        let bad = got.lines().zip(want.lines()).find(|(a, b)| a != b);
        panic!("the draw differs from the fixture on this machine: first difference {bad:?}");
    }
}

#[test]
fn drawn_spots_have_the_intended_shapes() {
    let (mut kinds, mut width) = (std::collections::BTreeMap::new(), 0.0);
    let combos = theta_preflop::hands::combos();
    for n in 0..400 {
        let s = draw(2, n);
        assert!((60..=1500).contains(&s.spr_centi));
        assert_eq!((s.range_format.as_str(), s.ranges.len(), s.ranges[0].len()), (CLASS169, 2, 169));
        assert!(s.ranges.iter().flatten().all(|&w| w <= 10_000));
        assert!(s.ranges.iter().all(|r| r.iter().any(|&w| w > 0)), "{n}: an empty range");
        width += s.ranges[0].iter().enumerate().map(|(c, &w)| w as f64 / 10_000.0 * combos.class_combos[c].len() as f64).sum::<f64>() / 1326.0;
        let t = s.tour.as_ref().unwrap();
        *kinds.entry(t.kind.clone()).or_insert(0) += 1;
        assert_eq!(s.provenance.tournament_kind.as_deref(), Some(t.kind.as_str()));
        assert!(!t.others_centi.is_empty() && t.others_centi.iter().all(|&c| c >= 100));
        assert!(t.behind_centi.contains(&(s.spr_centi * 10)));
        let icm = s.flop_icm().unwrap();
        assert!((icm.payouts.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert_eq!(serde_json::from_str::<Spot>(&s.canonical_json()).unwrap(), s);
    }
    let mean = width / 400.0;
    assert!((0.2..0.4).contains(&mean), "mean width {mean}");
    assert_eq!(kinds.len(), 4, "{kinds:?}");
    assert!(draw(1, 7).tour.is_none());
}

#[test]
fn int_v2_draws_every_canonical_flop_dealt_under_a_suit_permutation_with_per_combo_ranges() {
    use theta_api::datagen::draw::{canonical_flops, suit_perms};
    let combos = theta_preflop::hands::combos();
    let (mut noisy, mut flops, mut perms) = (0, std::collections::HashSet::new(), std::collections::HashSet::new());
    let mut suit_dependent = 0;
    for n in 0..2000 {
        let s = draw(3, n);
        assert_eq!((s.range_format.as_str(), s.ranges.len(), s.ranges[0].len()), (COMBO1326, 2, 1326));
        assert_eq!(s.flop_total, 22_100);
        let canon = canonical_flops()[s.flop_index];
        assert_eq!(s.flop_weight, canon.1);
        // The dealt board is the canonical one with its suits relabelled by suit_perm.
        let dealt = arrays::board_cards(&s.board).unwrap();
        let can = arrays::board_cards(&s.canonical).unwrap();
        let perm: Vec<u8> = s.suit_perm.chars().map(|c| "cdhs".find(c).unwrap() as u8).collect();
        assert!(suit_perms().iter().any(|p| p.as_slice() == perm.as_slice()));
        for (d, c) in dealt.iter().zip(&can) {
            assert_eq!(*d, (c / 4) * 4 + perm[(c % 4) as usize]);
        }
        assert_eq!(can, canon.0);
        flops.insert(s.flop_index);
        perms.insert(s.suit_perm.clone());
        if s.provenance.combo_noise {
            noisy += 1;
            assert_eq!(s.provenance.suit_offsets_permille.len(), 2);
            // Combos of one class now differ by suit somewhere.
            let differs = (0..169).any(|c| {
                let w: Vec<u16> = combos.class_combos[c].iter().map(|&k| s.ranges[0][k as usize]).collect();
                w.iter().any(|&x| x != w[0])
            });
            suit_dependent += usize::from(differs);
        } else {
            for c in 0..169 {
                let w: Vec<u16> = combos.class_combos[c].iter().map(|&k| s.ranges[0][k as usize]).collect();
                assert!(w.iter().all(|&x| x == w[0]), "{n}: a class split without the combo noise");
            }
        }
    }
    assert!((800..1200).contains(&noisy), "{noisy} of 2,000 with combo noise (mix: 50 %)");
    assert!(suit_dependent * 10 > noisy * 9, "{suit_dependent} of {noisy}");
    assert!(flops.len() > 600, "{} distinct canonical flops in 2,000 draws", flops.len());
    assert_eq!(perms.len(), 24);
}

// ---------------------------------------------------------------------------------------------------------------
// Records and the validator

/// Outputs that keep every invariant: ev = check-down = br = snap = half the pot (chips) or `value` (ICM, chips
/// of a swing), plus `value` on the EVs.
fn fake_outputs(i: &Inputs, value: f64, converged: bool) -> Outputs {
    let n = arrays::unblocked_combos(&arrays::board_cards(&i.board).unwrap()).len();
    let icm = i.payoff.kind != "chip";
    let base = if icm { 0.0 } else { i.pot_bb / 2.0 };
    let ev = arrays::f32s_of(&vec![base + value; n]);
    let cd = arrays::f32s_of(&vec![base; n]);
    let p = PlayerOut {
        ev: ev.clone(),
        checkdown: cd,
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
        exploitability_pct: if converged { i.solver.target_pct / 2.0 } else { i.solver.target_pct * 3.0 },
        curve: vec![(20, 1.0)],
        iterations: 40,
        converged,
        stalled: false,
        retried: false,
        snap_iteration: 20,
        seconds: 1.0,
        peak_rss_bytes: None,
        tree_bytes: None,
        extras: Default::default(),
    }
}

/// A valid record of mix `m` for number `n` (block from the number, slot 0 of 1).
fn good_record(m: u32, n: u64) -> Record {
    let mx = mix(m);
    let inputs = Inputs::new(mx, &draw(m, n)).unwrap();
    let outputs = fake_outputs(&inputs, 0.0, true);
    Record {
        schema: record::SCHEMA,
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
        code: Code { version: "0.1.0".into(), git: "abc1234".into() },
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

fn check(r: &Record, expect: &Expect) -> Result<record::Valid, Refusal> {
    validate_line(&serde_json::to_string(r).unwrap(), mixes(), blocks(), expect)
}

fn refusal(r: &Record, expect: &Expect) -> &'static str {
    check(r, expect).map(|_| ()).unwrap_err().code()
}

/// Rewrites one per-player f32 array of a record.
fn edit_array(r: &mut Record, p: usize, f: impl FnOnce(&mut Vec<f32>)) {
    let o = r.outputs.as_mut().unwrap();
    let mut v = arrays::to_f32s(&o.players[p].ev).unwrap();
    f(&mut v);
    o.players[p].ev = arrays::f32s(&v);
}

#[test]
fn a_good_record_passes() {
    for m in [1, 2, 3, 4] {
        let r = good_record(m, 16_777_216 + 5);
        let v = check(&r, &Expect { mix: Some(m), block: Some(1), slot: Some((0, 1)), net: None }).unwrap();
        assert!(!v.failed && !v.unconverged && !v.legacy && v.n == 16_777_221, "mix {m}");
    }
}

#[test]
fn refuses_a_reserved_number() {
    let r = good_record(1, 9_000_005);
    assert_eq!(refusal(&r, &Expect::default()), "reserved");
    let mut s = good_record(1, 9_099_999);
    (s.outputs, s.error) = (None, Some("x".into()));
    assert_eq!(refusal(&s, &Expect::default()), "reserved");
    assert!(check(&good_record(1, 9_100_000), &Expect::default()).is_ok());
}

#[test]
fn refuses_the_wrong_block_or_slot() {
    let mut r = good_record(1, 16_777_216 + 10);
    r.block = 0;
    assert_eq!(refusal(&r, &Expect::default()), "wrong_block");
    let r = good_record(1, 16_777_216 + 10);
    assert_eq!(refusal(&r, &Expect { block: Some(2), ..Default::default() }), "wrong_block");
    let mut r = good_record(1, 16_777_216 + 10);
    (r.slot, r.of) = (1, 4);
    assert_eq!(refusal(&r, &Expect::default()), "wrong_block");
    (r.slot, r.of) = (2, 4);
    assert!(check(&r, &Expect::default()).is_ok());
    assert_eq!(refusal(&r, &Expect { slot: Some((2, 8)), ..Default::default() }), "wrong_block");
    let r = good_record(1, 9 * 16_777_216 + 3);
    assert_eq!(refusal(&r, &Expect::default()), "wrong_block");
}

#[test]
fn refuses_inputs_that_do_not_redraw() {
    for m in [2, 3] {
        let mut r = good_record(m, 33);
        r.inputs.pot_bb += 1.0;
        assert_eq!(refusal(&r, &Expect::default()), "redraw_mismatch");
        let mut r = good_record(m, 33);
        r.inputs = Inputs::new(mix(m), &draw(m, 34)).unwrap();
        r.outputs = Some(fake_outputs(&r.inputs, 0.0, true));
        assert_eq!(refusal(&r, &Expect::default()), "redraw_mismatch");
        let mut r = good_record(m, 33);
        let mut w = arrays::to_u16s(&r.inputs.ranges[0]).unwrap();
        let k = w.iter().position(|&x| x > 0).unwrap();
        w[k] -= 1;
        r.inputs.ranges[0] = arrays::u16s(&w);
        assert_eq!(refusal(&r, &Expect::default()), "redraw_mismatch");
        let mut r = good_record(m, 33);
        r.inputs.draw.as_mut().unwrap().provenance.width_bp[0] += 1;
        assert_eq!(refusal(&r, &Expect::default()), "redraw_mismatch");
    }
}

#[test]
fn refuses_non_finite_values_and_broken_invariants() {
    let mut r = good_record(1, 3);
    edit_array(&mut r, 1, |v| v[40] = f32::NAN);
    assert_eq!(refusal(&r, &Expect::default()), "nan_label");
    // Best response below the EV.
    let mut r = good_record(1, 3);
    edit_array(&mut r, 0, |v| v[7] += 1.0);
    assert_eq!(refusal(&r, &Expect::default()), "invariant");
    // EV outside [-behind, pot + behind].
    let mut r = good_record(1, 3);
    let o = r.outputs.as_mut().unwrap();
    let big = arrays::f32s_of(&vec![1e6; o.n]);
    (o.players[0].ev, o.players[0].br) = (big.clone(), Some(big.clone()));
    assert_eq!(refusal(&r, &Expect::default()), "invariant");
    // Range EVs that do not add up to the pot.
    let mut r = good_record(1, 3);
    r.outputs.as_mut().unwrap().players[0].ev_total += 5.0;
    assert_eq!(refusal(&r, &Expect::default()), "invariant");
    // ICM: a value worth more than the prize pool.
    let mut r = good_record(2, 3);
    let o = r.outputs.as_mut().unwrap();
    let big = arrays::f32s_of(&vec![1e5; o.n]);
    (o.players[0].ev, o.players[0].br, o.players[0].snap, o.players[0].chip_ev) = (big.clone(), Some(big.clone()), Some(big.clone()), Some(big));
    assert_eq!(refusal(&r, &Expect::default()), "invariant");
    // A chip record without br, an ICM record without chip_ev, the wrong count of combos.
    let mut r = good_record(1, 3);
    r.outputs.as_mut().unwrap().players[0].br = None;
    assert_eq!(refusal(&r, &Expect::default()), "schema");
    let mut r = good_record(2, 3);
    r.outputs.as_mut().unwrap().players[1].chip_ev = None;
    assert_eq!(refusal(&r, &Expect::default()), "schema");
    let mut r = good_record(1, 3);
    edit_array(&mut r, 0, |v| v.push(0.0));
    assert_eq!(refusal(&r, &Expect::default()), "schema");
}

/// An ICM check-down worth more than winning the pot (yet inside the prize pool), and a non-finite root action EV
/// (every combo reaches out of position's first actions), are refused.
#[test]
fn refuses_an_icm_checkdown_above_the_pot_and_a_nan_root_action_ev() {
    let mut r = good_record(2, 3);
    let (pot, lose, swing) = (r.inputs.pot_bb, r.inputs.payoff.lose[0], r.inputs.payoff.swing[0]);
    let room = 1.0 - lose - swing;
    assert!(room > 1e-3, "this spot's winner of the pot is short of first prize ({lose} + {swing})");
    // Half-way between winning the pot and the whole prize pool: in the pool, above the pot.
    let v = pot * (1.0 + 0.5 * room / swing);
    assert!(v > 1.01 * pot);
    let o = r.outputs.as_mut().unwrap();
    o.players[0].checkdown = arrays::f32s_of(&vec![v; o.n]);
    assert_eq!(refusal(&r, &Expect::default()), "invariant");

    let mut r = good_record(1, 3);
    let o = r.outputs.as_mut().unwrap();
    let n = o.n;
    let root = |ev0: f32| theta_api::datagen::solve::RootOut {
        actions: vec!["c".into(), "b2".into()],
        strategy: arrays::u16s(&[vec![65_535u16; n], vec![0u16; n]].concat()),
        action_ev: arrays::f32s(&[vec![ev0; n], vec![1.0f32; n]].concat()),
        replies: vec![],
    };
    o.root = Some(root(1.0));
    assert!(check(&r, &Expect::default()).is_ok());
    r.outputs.as_mut().unwrap().root = Some(root(f32::NAN));
    assert_eq!(refusal(&r, &Expect::default()), "nan_label");
}

#[test]
fn unconverged_and_failed_solves_are_kept_but_a_converged_claim_above_target_is_refused() {
    let mut r = good_record(1, 3);
    let i = r.inputs.clone();
    r.outputs = Some(fake_outputs(&i, 0.0, false));
    let v = check(&r, &Expect::default()).unwrap();
    assert!(v.unconverged && !v.failed);
    r.outputs.as_mut().unwrap().converged = true;
    assert_eq!(refusal(&r, &Expect::default()), "above_target");
    let mut r = good_record(1, 3);
    (r.outputs, r.error) = (None, Some("solve failed: tree too large".into()));
    let v = check(&r, &Expect::default()).unwrap();
    assert!(v.failed);
}

#[test]
fn refuses_the_wrong_mix() {
    let r = good_record(1, 3);
    assert_eq!(refusal(&r, &Expect { mix: Some(2), ..Default::default() }), "wrong_mix");
    let mut r = good_record(1, 3);
    r.mix = 99;
    assert_eq!(refusal(&r, &Expect::default()), "wrong_mix");
    let mut r = good_record(1, 3);
    r.mix_sha256 = mix(2).entry.sha256.clone();
    assert_eq!(refusal(&r, &Expect::default()), "wrong_mix");
    let mut r = good_record(1, 3);
    (r.mix, r.tags) = (3, mix(3).tags.clone());
    r.mix_sha256 = mix(3).entry.sha256.clone();
    assert_eq!(refusal(&r, &Expect::default()), "range_format");
    let mut f = good_record(1, 3);
    f.mix = 0;
    assert_eq!(refusal(&f, &Expect::default()), "wrong_mix");
}

#[test]
fn refuses_malformed_records() {
    let r = good_record(1, 3);
    let mut v = serde_json::to_value(&r).unwrap();
    v["surprise"] = json!(1);
    assert_eq!(validate_line(&v.to_string(), mixes(), blocks(), &Expect::default()).unwrap_err().code(), "schema");
    let mut v = serde_json::to_value(&r).unwrap();
    v.as_object_mut().unwrap().remove("inputs");
    assert_eq!(validate_line(&v.to_string(), mixes(), blocks(), &Expect::default()).unwrap_err().code(), "schema");
    let mut v = serde_json::to_value(&r).unwrap();
    v["schema"] = json!(2);
    assert_eq!(validate_line(&v.to_string(), mixes(), blocks(), &Expect::default()).unwrap_err().code(), "schema");
    let mut s = good_record(1, 3);
    s.error = Some("x".into());
    assert_eq!(refusal(&s, &Expect::default()), "schema");
    let mut s = good_record(1, 3);
    s.outputs = None;
    assert_eq!(refusal(&s, &Expect::default()), "schema");
    let mut s = good_record(1, 3);
    s.storage = "8-bit".into();
    assert_eq!(refusal(&s, &Expect::default()), "schema");
    let mut s = good_record(1, 3);
    s.inputs.order.push("btn".into());
    assert_eq!(refusal(&s, &Expect::default()), "schema");
}

fn legacy_line(n: u64, delta0: Value) -> String {
    let row = vec![0.01; 169];
    json!({"n": n, "flop": "AcTc6d", "spr": 3.2, "pot": 10.0, "oop": vec![0.5; 169], "ip": vec![0.5; 169],
        "delta": [vec![delta0; 169], row], "weight": [row, row], "checkdown": [row, row], "exploitability_pct": 1.9, "seconds": 3.0})
    .to_string()
}

#[test]
fn legacy_lines_read_as_mix_0_and_keep_the_nan_and_reserved_refusals() {
    let ok = validate_line(&legacy_line(12, json!(0.02)), mixes(), blocks(), &Expect::default()).unwrap();
    assert!(ok.legacy && ok.mix == 0 && ok.n == 12);
    assert_eq!(validate_line(&legacy_line(12, Value::Null), mixes(), blocks(), &Expect::default()).unwrap_err().code(), "nan_label");
    assert_eq!(validate_line(&legacy_line(9_000_001, json!(0.02)), mixes(), blocks(), &Expect::default()).unwrap_err().code(), "reserved");
    assert_eq!(validate_line(&legacy_line(12, json!(0.02)), mixes(), blocks(), &Expect { mix: Some(1), ..Default::default() }).unwrap_err().code(), "wrong_mix");
}

#[test]
fn the_validate_command_counts_refusals_and_duplicates() {
    let dir = TempDir::new("datagen-validate");
    let p = dir.path().join("x.jsonl");
    let lines = [serde_json::to_string(&good_record(1, 3)).unwrap(), serde_json::to_string(&good_record(1, 3)).unwrap(), serde_json::to_string(&good_record(1, 9_000_000)).unwrap(), legacy_line(5, json!(0.0))];
    std::fs::write(&p, lines.join("\n") + "\n").unwrap();
    let e = theta_api::datagen::cli::validate_cmd(std::slice::from_ref(&p), &Expect::default()).unwrap_err();
    assert!(e.contains("2 accepted") && e.contains("duplicate: 1") && e.contains("reserved: 1"), "{e}");
    std::fs::write(&p, lines[0].clone() + "\n").unwrap();
    let z = dir.path().join("x.jsonl.zst");
    let name = ShardName { kind: mix(1).tags.path(), mix: 1, block: 0, slot: 0, of: 1, first: 3, last: 3, count: 1 };
    shard::compress(&p, &z, &record::shard_header(mix(1), &name)).unwrap();
    assert!(theta_api::datagen::cli::validate_cmd(std::slice::from_ref(&z), &Expect::default()).unwrap().text.starts_with("1 accepted"));
    shard::compress(&p, &z, &json!(null)).unwrap();
    assert!(theta_api::datagen::cli::validate_cmd(std::slice::from_ref(&z), &Expect::default()).is_err());
    let mut h = record::shard_header(mix(1), &name);
    h["tags"]["payoff"] = json!("icm");
    shard::compress(&p, &z, &h).unwrap();
    let e = theta_api::datagen::cli::validate_cmd(std::slice::from_ref(&z), &Expect::default()).unwrap_err();
    assert!(e.contains("wrong_tags"), "{e}");
    // Every header explains its arrays; an import's header carries the source's licence attribution.
    let h = record::shard_header(mix(1), &name);
    assert!(h["label_schema"]["combo_order"].as_str().unwrap().contains("theta-cards-v1"));
    let mut h2 = h.clone();
    h2.as_object_mut().unwrap().remove("label_schema");
    assert_eq!(record::check_shard(Some(&h2), Some(&name), mixes(), &Expect::default()).unwrap_err().code(), "schema");
    let iname = ShardName { kind: mix(5).tags.path(), mix: 5, block: 4, slot: 0, of: 1, first: 4 << 24, last: 4 << 24, count: 1 };
    let ih = record::shard_header(mix(5), &iname);
    assert!(ih["source"]["attribution"].as_str().unwrap().contains("CC BY 4.0"));
    record::check_shard(Some(&ih), Some(&iname), mixes(), &Expect::default()).unwrap();
    let mut ih2 = ih.clone();
    ih2.as_object_mut().unwrap().remove("source");
    assert_eq!(record::check_shard(Some(&ih2), Some(&iname), mixes(), &Expect::default()).unwrap_err().code(), "wrong_mix");
}

// ---------------------------------------------------------------------------------------------------------------
// The worker (a fake solver: the real one is theta-postflop's flop solve)

fn fake_solved(i: &Inputs, value: f64, converged: bool) -> Solved {
    Solved { outputs: fake_outputs(i, value, converged), device: "cpu", gpu_refused: None, gpu_sums: None }
}

fn spr_centi(i: &Inputs) -> u64 {
    (i.eff_stack_bb() / i.pot_bb * 100.0).round() as u64
}

fn fake_solve(i: &Inputs) -> Result<Solved, String> {
    Ok(fake_solved(i, spr_centi(i) as f64 / 1e4, true))
}

fn opts(work: &Path, mix: u32, block: u64, slot: u64, of: u64) -> Options {
    let mut o = Options::new(mix, block, slot, of, work.to_path_buf());
    o.git = "abc1234".into();
    o.machine = "test-box".into();
    o.allow_proposed = true;
    o.status_upload_seconds = 1e9;
    o.control_seconds = 0.0;
    o
}

/// Every record in the store under data/, by number.
fn stored(root: &Path) -> Vec<(u64, Value)> {
    let store = DryRunStore { root: root.to_path_buf() };
    let mut out = Vec::new();
    for f in store.list("data").unwrap() {
        assert!(ShardName::parse(&f.path).is_some(), "{}", f.path);
        for l in shard::read_lines(&root.join(&f.path)).unwrap() {
            let v: Value = serde_json::from_str(&l).unwrap();
            out.push((v["n"].as_u64().unwrap(), v));
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

#[test]
fn the_worker_strides_shards_uploads_and_resumes_without_repeats() {
    let (work, hub) = (TempDir::new("datagen-work"), TempDir::new("datagen-hub"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let mut o = opts(work.path(), 1, 1, 2, 4);
    o.max_spots = Some(5);
    o.shard_bytes = 1;
    let s = worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!((s.state.as_str(), s.made, s.uploaded.len(), s.pending), ("limit", 5, 5, 0));
    let base = 16_777_216;
    assert_eq!(stored(hub.path()).iter().map(|x| x.0).collect::<Vec<_>>(), (0..5).map(|i| base + 2 + 4 * i).collect::<Vec<_>>());
    let work2 = TempDir::new("datagen-work2");
    let mut o2 = opts(work2.path(), 1, 1, 2, 4);
    o2.max_spots = Some(3);
    let s = worker::run(&o2, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!(s.resumed_from, Some(base + 2 + 16));
    assert_eq!(s.uploaded.len(), 1, "one shard at the end");
    let ns: Vec<u64> = stored(hub.path()).iter().map(|x| x.0).collect();
    assert_eq!(ns, (0..8).map(|i| base + 2 + 4 * i).collect::<Vec<_>>());
    for (_, v) in stored(hub.path()) {
        record::validate_value(&v, mixes(), blocks(), &Expect { mix: Some(1), block: Some(1), slot: Some((2, 4)), net: None }).unwrap();
        assert_eq!(v["machine"], "test-box");
    }
    let plan = std::fs::read_to_string(hub.path().join(".plan/commits.jsonl")).unwrap();
    assert!(plan.lines().all(|l| l.contains("status/1-1-2.json")), "{plan}");
    let status: worker::Status = serde_json::from_slice(&std::fs::read(hub.path().join("status/1-1-2.json")).unwrap()).unwrap();
    assert_eq!((status.state.as_str(), status.done_before, status.done_run, status.next_number), ("limit", 5, 3, Some(base + 2 + 32)));
    assert_eq!(status.device_by_region.values().map(|d| d["cpu"]).sum::<u64>(), 3, "{:?}", status.device_by_region);
    let work3 = TempDir::new("datagen-work3");
    let e = worker::run(&opts(work3.path(), 1, 1, 0, 8), mixes(), blocks(), &store, &fake_solve, "cpu").unwrap_err();
    assert!(e.contains("--of 4"), "{e}");
}

#[test]
fn the_worker_resumes_a_partial_shard_and_drops_a_half_written_line() {
    let (work, hub) = (TempDir::new("datagen-pw"), TempDir::new("datagen-ph"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let (scratch_hub, scratch_work) = (TempDir::new("datagen-ps"), TempDir::new("datagen-pt"));
    let mut o = opts(scratch_work.path(), 2, 2, 0, 1);
    o.max_spots = Some(3);
    worker::run(&o, mixes(), blocks(), &DryRunStore { root: scratch_hub.path().to_path_buf() }, &fake_solve, "cpu").unwrap();
    let lines: Vec<String> = stored(scratch_hub.path()).iter().map(|x| x.1.to_string()).collect();
    let dir = work.path().join("mix-2/block-2/slot-0-of-1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("partial.jsonl"), format!("{}\n{}\n{}", lines[0], lines[1], &lines[2][..50])).unwrap();
    let mut o = opts(work.path(), 2, 2, 0, 1);
    o.max_spots = Some(2);
    let s = worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    let base = 2 * 16_777_216;
    assert_eq!(s.resumed_from, Some(base + 1));
    assert_eq!(stored(hub.path()).iter().map(|x| x.0).collect::<Vec<_>>(), (0..4).map(|i| base + i).collect::<Vec<_>>());
    assert!(!dir.join("partial.jsonl").exists());
}

#[test]
fn the_worker_skips_reserved_numbers_and_keeps_failed_and_unconverged_solves() {
    let (work, hub) = (TempDir::new("datagen-rw"), TempDir::new("datagen-rh"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let mut b = Blocks::parse(theta_api::datagen::blocks::BLOCKS_JSON).unwrap();
    let base = 16_777_216u64;
    b.reserved.push(theta_api::datagen::blocks::Reserved { from: base + 1, to: base + 2, mixes: vec![1], why: "test".into() });
    let calls = std::sync::atomic::AtomicU64::new(0);
    let solve = |i: &Inputs| -> Result<Solved, String> {
        match calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
            0 => Ok(fake_solved(i, f64::NAN, true)),
            1 => Ok(fake_solved(i, 0.0, false)),
            2 => Err("tree too large".into()),
            _ => fake_solve(i),
        }
    };
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.max_spots = Some(4);
    let s = worker::run(&o, mixes(), &b, &store, &solve, "cpu").unwrap();
    assert_eq!((s.made, s.skipped), (4, 3));
    let recs = stored(hub.path());
    assert_eq!(recs.iter().map(|x| x.0).collect::<Vec<_>>(), vec![base, base + 3, base + 4, base + 5]);
    assert!(recs[0].1["error"].as_str().unwrap().starts_with("invariant: nan_label"), "{}", recs[0].1["error"]);
    assert_eq!(recs[1].1["outputs"]["converged"], false);
    assert!(recs[2].1["error"].as_str().unwrap().contains("tree too large"));
    assert!(recs[3].1["outputs"].is_object() && recs[0].1.get("outputs").is_none());
    let st: worker::Status = serde_json::from_slice(&std::fs::read(hub.path().join("status/1-1-0.json")).unwrap()).unwrap();
    assert_eq!(st.skipped_by_reason.get("unconverged"), Some(&1));
    assert_eq!(st.skipped_by_reason.get("solve failed"), Some(&1));
    assert_eq!(st.skipped_by_reason.get("invariant"), Some(&1));
}

#[test]
fn the_worker_refuses_legacy_imports_proposed_unlisted_blocks_and_the_gpu() {
    let (work, hub) = (TempDir::new("datagen-xw"), TempDir::new("datagen-xh"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let e = worker::run(&opts(work.path(), 0, 1, 0, 1), mixes(), blocks(), &store, &fake_solve, "cpu").unwrap_err();
    assert!(e.contains("legacy"), "{e}");
    let e = worker::run(&opts(work.path(), 5, 1, 0, 1), mixes(), blocks(), &store, &fake_solve, "cpu").unwrap_err();
    assert!(e.contains("imported"), "{e}");
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.allow_proposed = false;
    assert!(worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap_err().contains("proposed"));
    let o = opts(work.path(), 1, 9, 0, 1);
    assert!(worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap_err().contains("not listed"));
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.git = String::new();
    assert!(worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap_err().contains("git"));
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.machine = "Someones-MacBook.local".into();
    assert!(worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").is_err());
    // Data solves are CPU only until the GPU items of the pre-flight gate pass.
    let e = worker::run(&opts(work.path(), 1, 1, 0, 1), mixes(), blocks(), &store, &fake_solve, "gpu").unwrap_err();
    assert!(e.contains("CPU only"), "{e}");
    // A GPU solve that did not use split sums (as a CubeCL f32 fallback reports) is never labels.
    let (w4, h4) = (TempDir::new("datagen-gs"), TempDir::new("datagen-gh"));
    let gpu_f32 = |i: &Inputs| -> Result<Solved, String> { Ok(Solved { outputs: fake_outputs(i, 0.0, true), device: "gpu", gpu_refused: None, gpu_sums: Some("f32") }) };
    let mut o = opts(w4.path(), 1, 1, 0, 1);
    o.max_spots = Some(1);
    worker::run(&o, mixes(), blocks(), &DryRunStore { root: h4.path().to_path_buf() }, &gpu_f32, "cpu").unwrap();
    let rec = &stored(h4.path())[0].1;
    assert!(rec["error"].as_str().unwrap().starts_with("gpu sums"), "{rec}");
    assert_eq!(rec["gpu_sums"], "f32");
    // An open mix needs the pre-flight gate.
    let mut v: Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
    v["mixes"][1]["status"] = json!("open");
    let opened = mixes::parse(&v.to_string()).unwrap();
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.allow_proposed = false;
    if theta_api::datagen::preflight::run().is_err() {
        let e = worker::run(&o, &opened, blocks(), &store, &fake_solve, "cpu").unwrap_err();
        assert!(e.contains("pre-flight"), "{e}");
    }
}

#[test]
fn stop_files_stop_the_worker_after_a_final_upload() {
    let (work, hub) = (TempDir::new("datagen-sw"), TempDir::new("datagen-sh"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    std::fs::create_dir_all(work.path().join("control")).unwrap();
    std::fs::write(work.path().join("control/STOP"), "").unwrap();
    let s = worker::run(&opts(work.path(), 1, 1, 0, 1), mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!((s.state.as_str(), s.made), ("stopped", 0));
    std::fs::remove_file(work.path().join("control/STOP")).unwrap();
    std::fs::create_dir_all(hub.path().join("control")).unwrap();
    std::fs::write(hub.path().join("control/STOP-1-1"), "").unwrap();
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.max_spots = Some(2);
    assert_eq!(worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap().state, "limit");
    std::fs::write(hub.path().join("control/STOP-1-0"), "").unwrap();
    let s = worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!((s.state.as_str(), s.made), ("stopped", 0));
    let st: worker::Status = serde_json::from_slice(&std::fs::read(hub.path().join("status/1-1-0.json")).unwrap()).unwrap();
    assert_eq!(st.state, "stopped");
    assert_eq!(stored(hub.path()).len(), 2);
}

// ---------------------------------------------------------------------------------------------------------------
// The uploader against a local mock of the Hugging Face API and of the storage behind LFS

const TOKEN: &str = "hf_mockTOKEN0123456789";

#[derive(Clone, Debug)]
struct Seen {
    port: u16,
    method: String,
    target: String,
    headers: String,
    body: Vec<u8>,
}

/// Two listeners: the "hub" and the "storage" the LFS batch points to (another origin: the token must never go
/// there). The hub keeps the committed paths and lists them back (two per page, to test paging).
struct Mock {
    hub: u16,
    seen: std::sync::Arc<std::sync::Mutex<Vec<Seen>>>,
}

fn read_request(s: &mut std::net::TcpStream) -> Option<(String, String, String, Vec<u8>)> {
    use std::io::Read;
    let mut buf = Vec::new();
    let mut b = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).ok()? == 0 {
            return None;
        }
        buf.push(b[0]);
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let mut first = head.lines().next()?.split(' ');
    let (method, target) = (first.next()?.to_string(), first.next()?.to_string());
    let len: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).ok()?;
    Some((method, target, head, body))
}

fn respond(s: &mut std::net::TcpStream, status: u16, extra: &str, body: &str) {
    use std::io::Write;
    let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}", body.len());
}

impl Mock {
    fn start(multipart: bool) -> Mock {
        let hub = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let storage = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (hp, sp) = (hub.local_addr().unwrap().port(), storage.local_addr().unwrap().port());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Seen>::new()));
        let files = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, u64)>::new()));
        let seen2 = seen.clone();
        std::thread::spawn(move || {
            for s in storage.incoming() {
                let mut s = s.unwrap();
                let Some((method, target, headers, body)) = read_request(&mut s) else { continue };
                seen2.lock().unwrap().push(Seen { port: sp, method, target, headers, body });
                respond(&mut s, 200, "ETag: \"etag-part\"\r\n", "");
            }
        });
        let seen3 = seen.clone();
        std::thread::spawn(move || {
            for s in hub.incoming() {
                let mut s = s.unwrap();
                let Some((method, target, headers, body)) = read_request(&mut s) else { continue };
                seen3.lock().unwrap().push(Seen { port: hp, method, target: target.clone(), headers, body: body.clone() });
                let path = target.split('?').next().unwrap().to_string();
                if path.ends_with("/tree/main") {
                    respond(&mut s, 200, "", "[]");
                } else if path.contains("/tree/main/") {
                    let prefix = path.split("/tree/main/").nth(1).unwrap().to_string();
                    let all: Vec<(String, u64)> = files.lock().unwrap().iter().filter(|f| f.0.starts_with(&format!("{prefix}/"))).cloned().collect();
                    if all.is_empty() {
                        respond(&mut s, 404, "", "{\"error\":\"not found\"}");
                        continue;
                    }
                    let page: usize = target.split("cursor=").nth(1).map(|c| c.parse().unwrap()).unwrap_or(0);
                    let chunk: Vec<Value> = all.iter().skip(page * 2).take(2).map(|f| json!({"type": "file", "path": f.0, "size": f.1})).collect();
                    let link = if all.len() > (page + 1) * 2 { format!("Link: <http://127.0.0.1:{hp}{path}?recursive=true&cursor={}>; rel=\"next\"\r\n", page + 1) } else { String::new() };
                    respond(&mut s, 200, &link, &Value::Array(chunk).to_string());
                } else if path.ends_with("/preupload/main") {
                    let v: Value = serde_json::from_slice(&body).unwrap();
                    let out: Vec<Value> = v["files"].as_array().unwrap().iter().map(|f| json!({"path": f["path"], "uploadMode": if f["path"].as_str().unwrap().ends_with(".zst") { "lfs" } else { "regular" }})).collect();
                    respond(&mut s, 200, "", &json!({"files": out}).to_string());
                } else if path.ends_with("/info/lfs/objects/batch") {
                    let v: Value = serde_json::from_slice(&body).unwrap();
                    let objs: Vec<Value> = v["objects"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|o| {
                            let oid = o["oid"].as_str().unwrap();
                            let size = o["size"].as_u64().unwrap();
                            let upload = if multipart {
                                let chunk = 7u64;
                                let mut h = json!({"chunk_size": chunk.to_string()});
                                for i in 1..=size.div_ceil(chunk) {
                                    h[format!("{i:05}")] = json!(format!("http://127.0.0.1:{sp}/s3/{oid}/{i}?X-Amz-Signature=sig"));
                                }
                                json!({"href": format!("http://127.0.0.1:{sp}/complete/{oid}"), "header": h})
                            } else {
                                json!({"href": format!("http://127.0.0.1:{sp}/s3/{oid}?X-Amz-Signature=sig"), "header": {"x-amz-meta": "1"}})
                            };
                            json!({"oid": oid, "size": size, "actions": {"upload": upload, "verify": {"href": format!("http://127.0.0.1:{hp}/verify")}}})
                        })
                        .collect();
                    respond(&mut s, 200, "", &json!({"transfer": if multipart { "multipart" } else { "basic" }, "objects": objs}).to_string());
                } else if path.ends_with("/commit/main") {
                    for l in String::from_utf8_lossy(&body).lines() {
                        let v: Value = serde_json::from_str(l).unwrap();
                        if v["key"] == "lfsFile" || v["key"] == "file" {
                            let p = v["value"]["path"].as_str().unwrap().to_string();
                            let mut f = files.lock().unwrap();
                            f.retain(|x| x.0 != p);
                            f.push((p, 1));
                        }
                    }
                    respond(&mut s, 200, "", "{\"commitOid\":\"c0ffee\"}");
                } else if path == "/verify" {
                    respond(&mut s, 200, "", "{}");
                } else if path == "/api/whoami-v2" {
                    respond(&mut s, 200, "", &json!({"name": "owner", "auth": {"accessToken": {"role": "fineGrained", "fineGrained": {"scoped": [{"entity": {"type": "dataset", "name": "owner/fleet-test"}, "permissions": ["repo.content.read", "repo.write"]}]}}}}).to_string());
                } else {
                    respond(&mut s, 404, "", "{}");
                }
            }
        });
        Mock { hub: hp, seen }
    }

    fn store(&self, scratch: &Path) -> HubStore {
        let mut s = HubStore::new(format!("http://127.0.0.1:{}", self.hub), "owner/fleet-test".into(), HfToken::new(TOKEN.into()).unwrap(), scratch.to_path_buf()).unwrap();
        s.backoff = vec![];
        s
    }
}

fn assert_token_hygiene(seen: &[Seen], hub: u16) {
    assert!(!seen.is_empty());
    for r in seen {
        let auth = r.headers.lines().any(|l| l.to_ascii_lowercase().starts_with("authorization:"));
        assert_eq!(auth, r.port == hub, "{} {} on port {}: authorization {auth}", r.method, r.target, r.port);
        if auth {
            assert!(r.headers.contains(&format!("Bearer {TOKEN}")));
        }
        assert!(!r.target.contains(TOKEN), "token in a URL: {}", r.target);
        assert!(!String::from_utf8_lossy(&r.body).contains(TOKEN), "token in a body: {}", r.target);
    }
}

#[test]
fn the_uploader_speaks_the_hub_api_and_sends_the_token_only_to_the_hub() {
    for multipart in [false, true] {
        let mock = Mock::start(multipart);
        let scratch = TempDir::new("datagen-mock");
        let store = mock.store(&scratch.path().join("s"));
        assert_eq!(store.list("data/mix-1/block-1").unwrap(), vec![]);
        let shard = scratch.path().join("s.jsonl.zst");
        std::fs::write(&shard, b"0123456789abcdefghij-a-shard").unwrap();
        let status = scratch.path().join("st.json");
        std::fs::write(&status, b"{\"state\":\"running\"}").unwrap();
        let files = vec![("data/mix-1/block-1/slot-0/of1-0016777216-0016777216-1.jsonl.zst".to_string(), shard.clone()), ("status/1-1-0.json".to_string(), status.clone())];
        store.commit(&files, "test commit").unwrap();
        let seen = mock.seen.lock().unwrap().clone();
        assert_token_hygiene(&seen, mock.hub);
        let (oid, size) = theta_api::datagen::hub::file_sha256(&shard).unwrap();
        // The bytes reached the storage (in one PUT, or in 7-byte parts and a completion with their ETags).
        let puts: Vec<&Seen> = seen.iter().filter(|r| r.method == "PUT").collect();
        let sent: Vec<u8> = puts.iter().flat_map(|r| r.body.clone()).collect();
        assert_eq!(sent, std::fs::read(&shard).unwrap());
        assert_eq!(puts.len() as u64, if multipart { size.div_ceil(7) } else { 1 });
        if multipart {
            let done = seen.iter().find(|r| r.target.starts_with("/complete/")).unwrap();
            let v: Value = serde_json::from_slice(&done.body).unwrap();
            assert_eq!(v["parts"].as_array().unwrap().len() as u64, size.div_ceil(7));
            assert_eq!(v["parts"][0]["etag"], "\"etag-part\"");
        } else {
            assert!(puts[0].headers.contains("x-amz-meta: 1"));
        }
        let commit = seen.iter().find(|r| r.target.ends_with("/commit/main")).unwrap();
        let body = String::from_utf8_lossy(&commit.body);
        assert!(body.contains("\"key\":\"lfsFile\"") && body.contains(&oid) && body.contains("\"key\":\"file\""), "{body}");
        assert!(body.lines().next().unwrap().contains("test commit"));
        // Paged listing (two per page) gives every file back.
        for k in 1..4 {
            let p = format!("data/mix-1/block-1/slot-0/of1-00167772{:02}-00167772{:02}-1.jsonl.zst", 16 + k, 16 + k);
            store.commit(&[(p, shard.clone())], "more").unwrap();
        }
        assert_eq!(store.list("data/mix-1/block-1").unwrap().len(), 4);
        // No request file is left behind in the scratch folder.
        assert_eq!(std::fs::read_dir(scratch.path().join("s")).unwrap().count(), 0);
    }
}

#[test]
fn the_worker_runs_against_the_mock_hub_and_resumes_from_its_listing() {
    let mock = Mock::start(false);
    let (work, scratch) = (TempDir::new("datagen-mw"), TempDir::new("datagen-ms"));
    let store = mock.store(scratch.path());
    let mut o = opts(work.path(), 1, 1, 0, 2);
    o.max_spots = Some(3);
    o.shard_bytes = 1;
    let s = worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!((s.made, s.uploaded.len()), (3, 3));
    let work2 = TempDir::new("datagen-mw2");
    let mut o2 = opts(work2.path(), 1, 1, 0, 2);
    o2.max_spots = Some(1);
    let s = worker::run(&o2, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!(s.resumed_from, Some(16_777_216 + 4));
    assert_token_hygiene(&mock.seen.lock().unwrap(), mock.hub);
}

#[test]
fn check_secret_reports_the_account_and_scope_without_the_token() {
    let mock = Mock::start(false);
    let scratch = TempDir::new("datagen-cs");
    let store = mock.store(scratch.path());
    let lines = theta_api::datagen::cli::check_secret_lines(&store, true);
    let text = lines.join("\n");
    assert!(!text.contains(TOKEN), "{text}");
    assert!(lines.iter().all(|l| l.starts_with("PASS") || l.starts_with("FAIL")), "{text}");
    assert!(text.contains("PASS whoami: account owner") && text.contains("owner/fleet-test"), "{text}");
    assert!(text.contains("PASS read"), "{text}");
    assert!(text.contains("PASS write probe"), "{text}");
    assert!(!mock.seen.lock().unwrap().iter().any(|r| r.target.ends_with("/commit/main")), "the probe must never commit");
}

#[test]
fn a_failed_upload_keeps_the_shard_for_the_next_run_and_redacts_errors() {
    let (work, scratch) = (TempDir::new("datagen-fw"), TempDir::new("datagen-fs"));
    // Nothing listens on this port: every request fails.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut bad = HubStore::new(format!("http://127.0.0.1:{port}"), "owner/x".into(), HfToken::new(TOKEN.into()).unwrap(), scratch.path().to_path_buf()).unwrap();
    bad.backoff = vec![];
    let e = bad.list("data").unwrap_err();
    assert!(!e.contains(TOKEN), "{e}");
    // A dry run that fails mid-commit (a file where its folder should be) leaves the shards waiting.
    let hub = TempDir::new("datagen-fh");
    std::fs::write(hub.path().join("data"), "not a folder").unwrap();
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.max_spots = Some(2);
    o.shard_bytes = 1;
    assert!(worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").is_err());
    let ready: Vec<PathBuf> = std::fs::read_dir(work.path().join("mix-1/block-1/slot-0-of-1/ready")).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(ready.len(), 2);
    let st: worker::Status = serde_json::from_slice(&std::fs::read(work.path().join("status/1-1-0.json")).unwrap()).unwrap();
    assert_eq!((st.state.as_str(), st.pending_shards), ("error", 2));
    // Fixed: the next run uploads them first, then goes on after them.
    std::fs::remove_file(hub.path().join("data")).unwrap();
    o.max_spots = Some(1);
    let s = worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    assert_eq!((s.uploaded.len(), s.resumed_from), (3, Some(16_777_216 + 1)));
    assert_eq!(stored(hub.path()).len(), 3);
}

// ---------------------------------------------------------------------------------------------------------------
// The re-solve check

#[test]
fn the_resolve_check_validates_resolves_flags_and_skips_checked_shards() {
    use theta_api::datagen::check::{self, CheckOptions};
    let (work, hub, scratch) = (TempDir::new("datagen-cw"), TempDir::new("datagen-ch"), TempDir::new("datagen-cs"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let mut o = opts(work.path(), 1, 1, 0, 1);
    o.max_spots = Some(6);
    o.shard_bytes = 1;
    worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    // A shard someone tampered with: one record's inputs do not redraw.
    let tampered = ShardName { kind: mix(1).tags.path(), mix: 1, block: 1, slot: 0, of: 1, first: 16_777_216 + 100, last: 16_777_216 + 100, count: 1 };
    let mut r = good_record(1, 16_777_216 + 100);
    r.inputs.pot_bb += 1.0;
    let p = scratch.path().join("t.jsonl");
    std::fs::write(&p, serde_json::to_string(&r).unwrap() + "\n").unwrap();
    std::fs::create_dir_all(hub.path().join(ShardName::dir(&mix(1).tags.path(), 1, 1, 0))).unwrap();
    shard::compress(&p, &hub.path().join(tampered.path()), &record::shard_header(mix(1), &tampered)).unwrap();
    // The re-solve agrees for even spr values and is far off (beyond the error bar) for odd ones; from the inputs alone.
    let solve = |i: &Inputs, made_on: &str| -> Result<Solved, String> {
        assert_eq!(made_on, "cpu");
        let s = spr_centi(i);
        Ok(if s.is_multiple_of(2) { fake_solved(i, s as f64 / 1e4, true) } else { fake_solved(i, 0.3 * i.pot_bb, true) })
    };
    let co = CheckOptions { per_10000: 10_000, max_shards: 4, tolerance: 0.02, git: "abc".into() };
    let first = check::run(&store, mixes(), blocks(), None, &co, &solve, &scratch.path().join("s")).unwrap();
    assert_eq!(first["new_shards"], 4);
    let all = check::run(&store, mixes(), blocks(), Some(&first), &co, &solve, &scratch.path().join("s")).unwrap();
    assert_eq!(all["new_shards"], 3);
    assert_eq!(all["checked"].as_array().unwrap().len(), 7);
    let m = &all["mixes"]["1"];
    assert_eq!(m["validated"], 6);
    assert_eq!(m["refused"]["redraw_mismatch"], 1);
    assert_eq!(m["resolved"], 6);
    let odd = (0..6).filter(|i| draw(1, 16_777_216 + i).spr_centi % 2 == 1).count();
    assert_eq!(m["disagreements"].as_u64().unwrap() as usize, odd);
    assert!(m["worst"].as_array().unwrap().len() <= 5);
    let again = check::run(&store, mixes(), blocks(), Some(&all), &co, &solve, &scratch.path().join("s")).unwrap();
    assert_eq!((again["new_shards"].as_u64(), &again["mixes"]), (Some(0), &all["mixes"]));
    let k = (0..100_000u64).filter(|&n| check::chosen(1, n, 100)).count();
    assert!((800..1200).contains(&k), "{k}");
}

#[test]
fn a_resolve_agrees_within_the_error_bar_and_the_bar_depends_on_the_device() {
    use theta_api::datagen::check::{compare, tolerance_for};
    let r = good_record(1, 3);
    let i = &r.inputs;
    let a = fake_outputs(i, 0.0, true);
    let pot = i.pot_bb;
    // 0.05 % of the pot apart: disagrees with no slack, agrees with 0.1 % slack.
    let b = fake_outputs(i, 0.0005 * pot, true);
    let c = compare(i, &a, &b, 0.0).unwrap();
    assert!(!c.agree && (c.diff_pct - 0.05).abs() < 1e-3, "{c:?}");
    assert!(compare(i, &a, &b, 0.1).unwrap().agree);
    // The solves' own error bars (br - ev) widen it.
    let mut wide = b.clone();
    for p in &mut wide.players {
        p.br = Some(arrays::f32s_of(&vec![pot / 2.0 + 0.002 * pot; a.n]));
    }
    assert!(compare(i, &a, &wide, 0.0).unwrap().agree);
    let mut g = r.clone();
    assert_eq!(tolerance_for(0.1, &g, "cpu"), 0.1);
    g.device = "gpu".into();
    assert_eq!(tolerance_for(0.1, &g, "cpu"), 0.2);
    g.gpu_sums = Some("split".into());
    assert!((tolerance_for(0.1, &g, "cpu") - 0.15).abs() < 1e-12);
}

// ---------------------------------------------------------------------------------------------------------------
// What kind of data: tags, folders, headers, and the net being trained

#[test]
fn every_mix_says_what_kind_of_data_it_is() {
    let t1 = &mix(1).tags;
    assert_eq!((t1.net.as_str(), t1.pot_players, t1.payoff.as_str(), t1.table_size.as_str()), ("flop-leaf", 2, "chip", "any"));
    assert_eq!(t1.path(), "flop-leaf/2p/chip");
    assert!(t1.blinds.contains("not modelled"));
    assert!(t1.device_policy.starts_with("cpu"));
    let t2 = &mix(2).tags;
    assert_eq!((t2.payoff.as_str(), t2.game.as_str(), t2.players_left), ("icm", "mtt", Some([3, 9])));
    assert!(t2.others_stacks.is_some() && t2.payoff_detail.is_some());
    assert_eq!(t2.label(), "flop-leaf · 2 players to the flop · icm · mtt");
    let bad = |edit: &dyn Fn(&mut Value)| -> String {
        let mut v: Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
        edit(&mut v);
        for m in v["mixes"].as_array_mut().unwrap() {
            m["sha256"] = json!(mixes::recipe_sha(&m["recipe"]));
        }
        mixes::parse(&v.to_string()).unwrap_err()
    };
    assert!(bad(&|v| v["mixes"][1]["recipe"]["tags"]["pot_players"] = json!(3)).contains("want 2p chip"));
    assert!(bad(&|v| v["mixes"][2]["recipe"]["tags"]["payoff"] = json!("chip")).starts_with("mix 2:"));
    assert!(bad(&|v| v["mixes"][1]["recipe"]["tags"]["game"] = json!("hu")).contains("heads-up matches"));
    assert!(bad(&|v| v["mixes"][2]["recipe"]["tags"]["players_left"] = Value::Null).contains("players_left"));
    assert!(bad(&|v| v["mixes"][2]["recipe"]["tags"]["players_left"] = json!([3, 8])).contains("the draw has"));
    assert!(bad(&|v| v["mixes"][1]["recipe"]["tags"]["spr"] = json!([1.0, 15.0])).contains("tags.spr"));
    assert!(bad(&|v| v["mixes"][1]["recipe"]["tags"]["table_size"] = json!("1")).contains("table_size"));
    assert!(bad(&|v| { v["mixes"][1]["recipe"]["tags"].as_object_mut().unwrap().remove("ante"); }).contains("tags"));
    assert!(bad(&|v| { v["mixes"][1]["recipe"]["tags"].as_object_mut().unwrap().remove("blinds"); }).contains("tags"));
}

#[test]
fn refuses_records_whose_tags_are_not_their_mix() {
    let mut r = good_record(1, 3);
    r.tags.payoff = "icm".into();
    assert_eq!(refusal(&r, &Expect::default()), "wrong_tags");
    let mut r = good_record(2, 3);
    r.tags.pot_players = 3;
    assert_eq!(refusal(&r, &Expect::default()), "wrong_tags");
}

#[test]
fn refuses_data_of_another_net() {
    use theta_api::datagen::mixes::NetSpec;
    let net = |s: &str| Expect { net: Some(NetSpec::parse(s).unwrap()), ..Default::default() };
    assert!(check(&good_record(1, 3), &net("flop-leaf/2p/chip")).is_ok());
    assert!(check(&good_record(2, 3), &net("flop-leaf/2p/icm")).is_ok());
    assert_eq!(refusal(&good_record(2, 3), &net("flop-leaf/2p/chip")), "wrong_net");
    assert_eq!(refusal(&good_record(1, 3), &net("flop-leaf/2p/icm")), "wrong_net");
    assert_eq!(refusal(&good_record(1, 3), &net("flop-leaf/3p/chip")), "wrong_net");
    assert_eq!(refusal(&good_record(1, 3), &net("turn-leaf/2p/chip")), "wrong_net");
    let icm_line = {
        let mut v: Value = serde_json::from_str(&legacy_line(12, json!(0.02))).unwrap();
        v["icm"] = json!({"features": [], "payouts": [0.5, 0.3, 0.2]});
        v.to_string()
    };
    assert_eq!(validate_line(&icm_line, mixes(), blocks(), &net("flop-leaf/2p/chip")).unwrap_err().code(), "wrong_net");
    assert!(validate_line(&icm_line, mixes(), blocks(), &net("flop-leaf/2p/icm")).is_ok());
    assert!(validate_line(&legacy_line(12, json!(0.02)), mixes(), blocks(), &net("flop-leaf/2p/chip")).is_ok());
    assert!(NetSpec::parse("flop-leaf/two/chip").is_err());
    let name = ShardName { kind: mix(2).tags.path(), mix: 2, block: 0, slot: 0, of: 1, first: 3, last: 3, count: 1 };
    let h = record::shard_header(mix(2), &name);
    assert_eq!(record::check_shard(Some(&h), Some(&name), mixes(), &net("flop-leaf/2p/chip")).unwrap_err().code(), "wrong_net");
    assert!(record::check_shard(Some(&h), Some(&name), mixes(), &net("flop-leaf/2p/icm")).is_ok());
    let misfiled = ShardName { kind: "flop-leaf/2p/chip".into(), ..name.clone() };
    assert_eq!(record::check_shard(Some(&h), Some(&misfiled), mixes(), &Expect::default()).unwrap_err().code(), "wrong_tags");
    let mut other = name.clone();
    other.count = 2;
    assert_eq!(record::check_shard(Some(&h), Some(&other), mixes(), &Expect::default()).unwrap_err().code(), "wrong_block");
    assert_eq!(record::check_shard(None, Some(&name), mixes(), &Expect::default()).unwrap_err().code(), "schema");
}

#[test]
fn shards_are_filed_by_kind_with_a_header_and_statuses_carry_the_tags() {
    let (work, hub) = (TempDir::new("datagen-kw"), TempDir::new("datagen-kh"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    for m in [1, 2] {
        let mut o = opts(work.path(), m, 1, 0, 1);
        o.max_spots = Some(2);
        worker::run(&o, mixes(), blocks(), &store, &fake_solve, "cpu").unwrap();
    }
    let files = store.list("data").unwrap();
    assert!(files.iter().any(|f| f.path.starts_with("data/flop-leaf/2p/chip/mix-1/block-1/slot-0/")), "{files:?}");
    assert!(files.iter().any(|f| f.path.starts_with("data/flop-leaf/2p/icm/mix-2/block-1/slot-0/")), "{files:?}");
    for f in &files {
        let name = ShardName::parse(&f.path).unwrap();
        let h = shard::read_header(&hub.path().join(&f.path)).unwrap().unwrap();
        assert_eq!(h["kind"], json!(name.kind));
        record::check_shard(Some(&h), Some(&name), mixes(), &Expect::default()).unwrap();
        for l in shard::read_lines(&hub.path().join(&f.path)).unwrap() {
            let v: Value = serde_json::from_str(&l).unwrap();
            assert_eq!(v["tags"], serde_json::to_value(&mix(name.mix).tags).unwrap());
        }
    }
    let st: worker::Status = serde_json::from_slice(&std::fs::read(hub.path().join("status/2-1-0.json")).unwrap()).unwrap();
    assert_eq!(st.tags, mix(2).tags);
}

// ---------------------------------------------------------------------------------------------------------------
// The complete spot: a record is solved again from its own fields alone

#[test]
fn records_carry_their_complete_spot() {
    for m in [1, 2, 3, 4] {
        let mx = mix(m);
        let spot = draw(m, 16_777_216 + 7);
        let i = Inputs::new(mx, &spot).unwrap();
        // Ranges lossless as u16, per player in action order; the solver's floored weights beside them.
        assert_eq!(i.order, ["oop", "ip"]);
        for p in 0..2 {
            assert_eq!(arrays::to_u16s(&i.ranges[p]).unwrap(), spot.ranges[p]);
        }
        let w = i.solver_weights().unwrap();
        let floor = mx.solve.as_ref().unwrap().floor as f32;
        assert!(w.iter().flatten().all(|&x| (floor..=1.0).contains(&x)));
        assert_eq!((i.board.as_str(), i.canonical_board.as_str(), i.suit_perm.as_str()), (spot.board.as_str(), spot.canonical.as_str(), spot.suit_perm.as_str()));
        assert_eq!(i.pot_bb, spot.pot_bb as f64);
        assert_eq!(i.tree.flop, mx.solve.as_ref().unwrap().bets.flop);
        assert_eq!(i.floor, mx.solve.as_ref().unwrap().floor);
        assert_eq!(i.draw.as_ref().unwrap().provenance, spot.provenance);
        assert!(i.blinds.is_none(), "these mixes draw the flop pot directly");
        if mx.kind == mixes::Kind::HuIcm {
            let t = spot.tour.as_ref().unwrap();
            let p = &i.payoff;
            assert_eq!(p.kind, "icm");
            assert_eq!(p.stacks_bb.as_ref().unwrap().len(), 2 + t.others_centi.len());
            assert_eq!(p.players_left, Some(2 + t.others_centi.len() as u32));
            assert_eq!(i.flop_icm().unwrap().unwrap(), spot.flop_icm().unwrap());
            assert!(p.lose.iter().zip(&p.swing).all(|(l, s)| *l >= 0.0 && *s > 0.0 && l + s <= 1.0 + 1e-9));
        } else {
            assert!(i.payoff.kind == "chip" && i.payoff.ladder.is_none() && i.rake.is_none());
            assert_eq!(i.payoff.swing, vec![i.pot_bb; 2]);
        }
    }
}

/// Each player's own chips behind: under ICM the tournament's two stacks (one covers the other), the same numbers
/// as payoff.stacks_bb and the solver's ICM; the effective stack is the drawn SPR x pot to the bit.
#[test]
fn records_carry_each_players_own_stack() {
    let mut covered = 0;
    for m in [1, 2, 3, 4] {
        for n in 16_777_216..16_777_216 + 40 {
            let spot = draw(m, n);
            let i = Inputs::new(mix(m), &spot).unwrap();
            assert!(i.solvable().is_ok());
            assert_eq!(i.behind_bb.iter().cloned().fold(f64::INFINITY, f64::min), (spot.spr_centi * spot.pot_bb) as f64 / 100.0, "mix {m} spot {n}");
            if let Some(t) = &spot.tour {
                let own: Vec<f64> = t.behind_centi.iter().map(|&c| c as f64 / 100.0).collect();
                assert_eq!(i.behind_bb, own, "mix {m} spot {n}");
                assert_eq!(i.payoff.stacks_bb.as_ref().unwrap()[..2], own[..]);
                covered += usize::from(own[0] != own[1]);
            } else {
                assert_eq!(i.behind_bb[0], i.behind_bb[1]);
            }
        }
    }
    assert!(covered > 20, "{covered} ICM spots where one stack covers the other");
}

/// The hard rule: a record made by the real solver, read back as JSON, solved again from its `inputs` alone (no
/// mix, no draw, no seed) gives the same outputs.
#[test]
fn a_record_is_solved_again_from_its_own_fields_and_matches() {
    use theta_postflop::realize::FlopDevice;
    let (work, hub) = (TempDir::new("datagen-sa"), TempDir::new("datagen-sb"));
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let real = |i: &Inputs| theta_api::datagen::solve::solve_inputs(i, FlopDevice::Cpu);
    for m in [1, 2] {
        let mut o = opts(work.path(), m, 1, 0, 1);
        o.max_spots = Some(1);
        worker::run(&o, mixes(), blocks(), &store, &real, "cpu").unwrap();
    }
    let recs = stored(hub.path());
    assert_eq!(recs.len(), 2);
    for (_, v) in recs {
        let r: Record = serde_json::from_value(v.clone()).unwrap();
        let old = r.outputs.as_ref().unwrap_or_else(|| panic!("mix {}: {:?}", r.mix, r.error));
        assert_eq!(old.n, 1176);
        assert!(old.root.as_ref().is_some_and(|x| !x.actions.is_empty() && !x.replies.is_empty()));
        assert_eq!(old.players.iter().all(|p| p.chip_ev.is_some()), r.inputs.payoff.kind == "icm");
        let again = theta_api::datagen::solve::solve_inputs(&r.inputs, FlopDevice::Cpu).unwrap().outputs;
        for p in 0..2 {
            assert_eq!(again.players[p].ev, old.players[p].ev, "mix {}", r.mix);
            assert_eq!(again.players[p].br, old.players[p].br);
            assert_eq!(again.players[p].checkdown, old.players[p].checkdown);
        }
        assert_eq!((again.iterations, again.converged), (old.iterations, old.converged));
        assert_eq!(again.root, old.root);
    }
}

/// The same rule for the per-combo draws: an ICM spot of mix 4 with the suit-dependent combo noise, read back from
/// JSON, solves again from its inputs alone to every output (all but time and memory). The iteration cap is cut so
/// the test stays short; it is part of the inputs, so the rule still holds.
#[test]
fn a_noisy_icm_record_is_solved_again_from_its_own_fields_and_matches() {
    use theta_postflop::realize::FlopDevice;
    let n = (16_777_216..16_777_216 + 200).find(|&n| draw(4, n).provenance.combo_noise).expect("a noisy spot");
    let mut i = Inputs::new(mix(4), &draw(4, n)).unwrap();
    assert_eq!((i.payoff.kind.as_str(), i.range_format.as_str()), ("icm", COMBO1326));
    (i.solver.max_iterations, i.solver.retry_max_iterations) = (40, 0);
    let first = theta_api::datagen::solve::solve_inputs(&i, FlopDevice::Cpu).unwrap().outputs;
    let back: Inputs = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
    assert_eq!(back, i);
    let mut again = theta_api::datagen::solve::solve_inputs(&back, FlopDevice::Cpu).unwrap().outputs;
    (again.seconds, again.peak_rss_bytes) = (first.seconds, first.peak_rss_bytes);
    assert!(first.players.iter().all(|p| p.chip_ev.is_some() && p.snap.is_some()));
    assert_eq!(again, first);
}

#[test]
fn range_formats_class169_for_class_draws_combo1326_otherwise() {
    let i = Inputs::new(mix(1), &draw(1, 16_777_216 + 11)).unwrap();
    assert_eq!(i.range_format, CLASS169);
    let j = Inputs::new(mix(3), &draw(3, 16_777_216 + 11)).unwrap();
    assert_eq!(j.range_format, COMBO1326);
    assert!(record::check_range_format(&i, true).is_ok());
    assert_eq!(record::check_range_format(&i, false).unwrap_err().code(), "range_format");
    assert!(record::check_range_format(&j, false).is_ok() && record::check_range_format(&j, true).is_ok());
    // class169 expands to every combo of its class at its weight.
    let w = arrays::to_u16s(&i.ranges[0]).unwrap();
    let f = theta_api::datagen::inputs::floored(CLASS169, &w, 0.0).unwrap();
    let combos = theta_preflop::hands::combos();
    for k in 0..1326 {
        assert_eq!(f[k], w[combos.class[k] as usize] as f32 / 10_000.0);
    }
    let mut r = good_record(1, 16_777_216 + 11);
    r.inputs.range_format = "per-class".into();
    assert_eq!(refusal(&r, &Expect::default()), "schema");
}

#[test]
fn the_published_combo_order_is_the_codes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../datagen/combo_order.txt");
    let got = arrays::combo_order_text();
    if std::env::var("DATAGEN_WRITE_FIXTURE").as_deref() == Ok("1") {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).expect("datagen/combo_order.txt"), got);
}

// ---------------------------------------------------------------------------------------------------------------
// The pre-flight gate and datagen-ci

#[test]
fn the_preflight_gate_needs_every_item() {
    use theta_api::datagen::preflight::{check, PREFLIGHT_JSON};
    let all = |_: &str| Some(true);
    let lines = check(PREFLIGHT_JSON, &all).unwrap();
    assert!(lines.iter().any(|l| l.0 == "gpu-df-split-sums" && !l.1), "open items fail");
    assert!(lines.iter().any(|l| l.0 == "leafnet-audit-fixes" && l.1), "auto items pass when merged");
    let none = |_: &str| Some(false);
    assert!(check(PREFLIGHT_JSON, &none).unwrap().iter().any(|l| l.0 == "metal-index-wrap" && !l.1));
    let mut v: Value = serde_json::from_str(PREFLIGHT_JSON).unwrap();
    for it in v["items"].as_array_mut().unwrap() {
        if it["status"] != "auto" {
            it["status"] = json!("passed");
            it["evidence"] = json!("test");
        }
    }
    assert!(check(&v.to_string(), &all).unwrap().iter().all(|l| l.1));
    v["items"][0]["evidence"] = json!("");
    assert!(!check(&v.to_string(), &all).unwrap()[0].1, "passed without evidence");
    for id in ["device-refusals-solved-on-cpu", "device-counts-per-region", "mixed-device-agreement-per-region", "pod-gpu-health", "resolve-tolerance-by-device", "pilot", "cross-chip-draw"] {
        assert!(lines.iter().any(|l| l.0 == id), "{id}");
    }
}

#[test]
fn datagen_ci_solves_one_spot_in_its_block_and_resolves_another_blocks_record() {
    use theta_api::datagen::cli::{ci_cmd, Target};
    let (work, hub) = (TempDir::new("datagen-ciw"), TempDir::new("datagen-cih"));
    // Nothing open: nothing solved, nothing to re-solve, no failure.
    if theta_api::datagen::cli::ci_mix(None).is_none() {
        let out = ci_cmd(7, None, Target::DryRun(hub.path().to_path_buf()), work.path().join("a"), "abc1234".into(), 0.1).unwrap();
        assert!(out.text.contains("no open mix"), "{}", out.text);
    }
    // A record of block 1 to re-solve, made by the real solver.
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let real = |i: &Inputs| theta_api::datagen::solve::solve_inputs(i, theta_postflop::realize::FlopDevice::Cpu);
    let mut o = opts(&work.path().join("w"), 1, 1, 0, 1);
    o.max_spots = Some(1);
    worker::run(&o, mixes(), blocks(), &store, &real, "cpu").unwrap();
    let out = ci_cmd(42, Some(1), Target::DryRun(hub.path().to_path_buf()), work.path().join("b"), "abc1234".into(), 0.1).unwrap();
    assert!(out.text.contains("agrees"), "{}", out.text);
    assert_eq!(out.json["resolve"]["agree"], true);
    let ci_block = blocks().blocks.iter().find(|b| b.kind == "ci").unwrap().block;
    let ns: Vec<u64> = stored(hub.path()).iter().map(|x| x.0).collect();
    assert!(ns.contains(&(ci_block * 16_777_216 + 42)), "{ns:?}");
    assert!(hub.path().join(format!("status/1-{ci_block}-42.json")).exists());
}

#[test]
fn a_flat_last_quarter_is_a_stall() {
    use theta_api::datagen::solve::stalled;
    assert!(stalled(&[(20, 5.0), (40, 2.0), (60, 1.02), (80, 1.0)], 80));
    assert!(!stalled(&[(20, 5.0), (40, 2.0), (60, 1.5), (80, 1.0)], 80));
    assert!(!stalled(&[], 0));
}

/// Record size, per field (`cargo test ... record_size_breakdown -- --ignored --nocapture`): real solves of the
/// per-combo mixes, zstd 9 over a shard of them, each field's share measured by blanking it.
#[test]
#[ignore = "a measurement, not a check"]
fn record_size_breakdown() {
    use theta_postflop::realize::FlopDevice;
    let z = |b: &[u8]| zstd::encode_all(b, 9).unwrap().len() as f64;
    for m in [3u32, 4] {
        let mut lines = Vec::new();
        let mut raw_arrays: Vec<Vec<u8>> = Vec::new();
        for n in 16_777_216..16_777_216 + 3 {
            let mut r = good_record(m, n);
            r.inputs.solver.max_iterations = 60;
            r.inputs.solver.retry_max_iterations = 0;
            let s = theta_api::datagen::solve::solve_inputs(&r.inputs, FlopDevice::Cpu).unwrap();
            r.outputs = Some(s.outputs);
            r.inputs.solver.max_iterations = mix(m).solve.as_ref().unwrap().max_iterations;
            r.inputs.solver.retry_max_iterations = mix(m).retry_max_iterations;
            lines.push(serde_json::to_value(&r).unwrap());
        }
        let shard = |ls: &[Value]| ls.iter().map(|v| v.to_string() + "\n").collect::<String>().into_bytes();
        let all = shard(&lines);
        let k = lines.len() as f64;
        let base = z(&all) / k;
        println!("mix {m}: {:.1} KB JSON, {:.1} KB zstd per record", all.len() as f64 / k / 1e3, base / 1e3);
        // Every string field holding an array, by path.
        #[allow(clippy::items_after_statements)]
        fn paths(v: &Value, at: String, out: &mut Vec<String>) {
            match v {
                Value::Object(o) => o.iter().for_each(|(k, x)| paths(x, format!("{at}/{k}"), out)),
                Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| paths(x, format!("{at}/{i}"), out)),
                Value::String(s) if s.len() > 200 => out.push(at),
                _ => {}
            }
        }
        let mut ps = Vec::new();
        paths(&lines[0], String::new(), &mut ps);
        // Group by field name (players / replies merged).
        let group = |p: &str| p.split('/').filter(|s| s.parse::<usize>().is_err()).collect::<Vec<_>>().join("/");
        let mut groups: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for p in &ps {
            groups.entry(group(p)).or_default().push(p.clone());
        }
        let mut accounted = 0.0;
        for (g, members) in &groups {
            let blank: Vec<Value> = lines
                .iter()
                .map(|l| {
                    let mut l = l.clone();
                    for p in members {
                        if let Some(x) = l.pointer_mut(p) {
                            *x = Value::String(String::new());
                        }
                    }
                    l
                })
                .collect();
            let raw: usize = lines.iter().map(|l| members.iter().filter_map(|p| l.pointer(p)).map(|x| x.as_str().unwrap().len()).sum::<usize>()).sum();
            let bytes: Vec<u8> = lines.iter().flat_map(|l| members.iter().filter_map(|p| l.pointer(p)).flat_map(|x| arrays::b64_decode(x.as_str().unwrap()).unwrap()).collect::<Vec<u8>>()).collect();
            raw_arrays.push(bytes.clone());
            let cost = base - z(&shard(&blank)) / k;
            accounted += cost;
            println!("  {g:40} x{:<2} b64 {:7.1} KB  zstd(b64) {:6.1} KB  zstd(binary) {:6.1} KB", members.len(), raw as f64 / k / 1e3, cost / 1e3, z(&bytes) / k / 1e3);
        }
        println!("  {:40}     zstd {:6.1} KB", "everything else", (base - accounted) / 1e3);
        // Lossless re-encodings of the f32 arrays (what a Parquet column could do): byte planes (BYTE_STREAM_SPLIT),
        // and snap / br as XOR with ev.
        let f32_arrays = |l: &Value| -> Vec<Vec<u8>> {
            let mut out = Vec::new();
            let mut ps = Vec::new();
            paths(l, String::new(), &mut ps);
            for p in ps.iter().filter(|p| !p.contains("strategy") && !p.contains("ranges")) {
                out.push(arrays::b64_decode(l.pointer(p).unwrap().as_str().unwrap()).unwrap());
            }
            out
        };
        let split = |b: &[u8]| (0..4).flat_map(|j| b.iter().skip(j).step_by(4).copied().collect::<Vec<u8>>()).collect::<Vec<u8>>();
        let plain: Vec<u8> = lines.iter().flat_map(|l| f32_arrays(l).concat()).collect();
        let planes: Vec<u8> = lines.iter().flat_map(|l| f32_arrays(l).iter().flat_map(|a| split(a)).collect::<Vec<u8>>()).collect();
        println!("  all f32 arrays: zstd(binary) {:.1} KB, zstd(byte planes) {:.1} KB per record", z(&plain) / k / 1e3, z(&planes) / k / 1e3);
        let xor = |a: &str, b: &str| -> Vec<u8> { arrays::b64_decode(a).unwrap().iter().zip(arrays::b64_decode(b).unwrap()).map(|(x, y)| x ^ y).collect() };
        let (mut as_is, mut xored) = (Vec::new(), Vec::new());
        for l in &lines {
            for p in 0..2 {
                let pl = &l["outputs"]["players"][p];
                for f in ["snap", "br"] {
                    as_is.extend(split(&arrays::b64_decode(pl[f].as_str().unwrap()).unwrap()));
                    xored.extend(split(&xor(pl[f].as_str().unwrap(), pl["ev"].as_str().unwrap())));
                }
            }
        }
        println!("  snap + br, byte planes: as is {:.1} KB, XOR ev {:.1} KB per record", z(&as_is) / k / 1e3, z(&xored) / k / 1e3);
        let solver_derived = lines.iter().all(|l| {
            let i: Inputs = serde_json::from_value(l["inputs"].clone()).unwrap();
            (0..2).all(|p| arrays::f32s(&theta_api::datagen::inputs::floored(&i.range_format, &arrays::to_u16s(&i.ranges[p]).unwrap(), i.floor).unwrap()) == i.solver_ranges[p])
        });
        println!("  solver_ranges == floored(ranges, floor) in every record: {solver_derived}");
    }
}
