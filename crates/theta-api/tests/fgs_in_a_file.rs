//! A `.theta` file of a hand valued by FGS holds the values of the next hands (`next_hands`, theta-save): opening it simulates none and gives the same bits;
//! a file without them, with another setup's or with damaged ones works them out and, but for the first, says so.

use serde_json::{json, Value};
use theta_hrc::HrcSave;
use theta_preflop::betting::{Compat, HandSetup};
use theta_preflop::nash::{EquityModel, Valuation};
use theta_preflop::mc::{live::read_back, ClassBuckets, McSolver, NodeKind, Rng, Sampling};
use theta_runtime::stored::mangled;
use theta_runtime::tempdir::TempDir;
use theta_save::Save;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// Hands by name: what the values of the next hands depend on.
fn hands() -> Vec<(&'static str, Value)> {
    let hand = |stacks: Value, equity: Value| json!({"stacks": stacks, "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular", "engine": "monte_carlo", "iterations": 3000, "seed": 3, "threads": 1, "device": "cpu", "equity": equity});
    vec![
        ("three players", hand(json!([1500, 900, 2100]), json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}))),
        ("four, a bounty each", hand(json!([700, 900, 400, 1000]), json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "bounty": {"type": "progressive", "bounties": [1.1, 2, 3, 4]}}))),
        ("two hands on, the blinds go up", hand(json!([1500, 900]), json!({"model": "fgs", "payouts": [65.3, 34.7], "depth": 2, "next_level": {"at_depth": 1, "big_blind": 200, "small_blind": 100, "ante": 25}}))),
    ]
}

fn solved(d: &TempDir, name: &str, hand: &Value) -> String {
    let file = d.join(name).to_string_lossy().into_owned();
    let mut a = hand.clone();
    a["save"] = json!(file);
    call("nash", &a);
    file
}

fn open(bytes: &[u8]) -> (McSolver, Vec<String>) {
    let save = Save::read(std::io::Cursor::new(bytes)).unwrap();
    save.solver_told(Box::new(ClassBuckets), Sampling::default(), Rng::new([1, 2, 3, 4])).unwrap()
}

/// Every number of the hand, by its bits: strategies, regrets, the values where it ends, the starting values, and those of the ends as FGS gives them now.
fn bits(s: &McSolver) -> Vec<u64> {
    let mut out: Vec<f64> = s.start_equity().unwrap();
    for node in &s.nodes {
        match &node.kind {
            NodeKind::Decision(d) => out.extend(d.values()),
            NodeKind::End(e) => out.extend((0..e.outcome_count()).flat_map(|o| e.equity(o).to_vec())),
        }
    }
    out.extend(s.valuation.next_hands().unwrap().hands.iter().flat_map(|h| h.values.clone()));
    out.into_iter().map(f64::to_bits).collect()
}

fn without(bytes: &[u8]) -> Vec<u8> {
    mangled::meta(bytes, |m| assert!(m.as_object_mut().unwrap().remove("next_hands").is_some()))
}

fn meta(bytes: &[u8]) -> Value {
    let mut out = Value::Null;
    mangled::meta(bytes, |m| out = m["next_hands"].clone());
    out
}

#[test]
fn opening_simulates_no_hand_and_gives_the_same_bits() {
    let d = TempDir::new("fgs-in-a-file");
    for (what, hand) in hands() {
        let file = solved(&d, "x.theta", &hand);
        let bytes = std::fs::read(&file).unwrap();
        let (here, told) = open(&bytes);
        assert_eq!((here.valuation.simulated(), &told[..]), (0, &[][..]), "{what}");
        // As a file of before: worked out, without a word.
        let old = without(&bytes);
        let (again, told) = open(&old);
        assert!(again.valuation.simulated() > 0 && told.is_empty(), "{what}: {told:?}");
        assert!(bits(&here) == bits(&again), "{what}");
        // Every end of the tree asked anew: nothing is missing, and it is what the solve had (the file's ends are its single precision).
        let fresh = McSolver::from_tree(here.setup.clone(), here.valuation.model.clone(), &Save::read(&mut std::io::Cursor::new(&old)).unwrap().tree().unwrap(), None, Box::new(ClassBuckets), Sampling::default(), Rng::new([1, 2, 3, 4])).unwrap().0;
        fresh.start_equity().unwrap();
        assert!(fresh.valuation.next_hands() == here.valuation.next_hands(), "{what}");
        // By the operation, with what it says of every hand, and saved again.
        let old_file = d.join("old.theta").to_string_lossy().into_owned();
        std::fs::write(&old_file, &old).unwrap();
        let load = |f: &str| call("load", &json!({"path": f, "full": true, "detail": ["evs", "reach"]}));
        let (a, b) = (load(&file), load(&old_file));
        for k in ["start_equity", "ev", "nodes", "file_info"] {
            assert_eq!(a[k], b[k], "{what}: {k}");
        }
        let resaved = d.join("resaved.theta").to_string_lossy().into_owned();
        call("load", &json!({"path": old_file, "save": resaved}));
        let resaved = std::fs::read(&resaved).unwrap();
        assert_eq!(meta(&resaved)["sha256"], meta(&bytes)["sha256"], "{what}");
        assert_eq!(open(&resaved).0.valuation.simulated(), 0, "{what}");
        // The strategies alone, too.
        let small = d.join("small.theta").to_string_lossy().into_owned();
        call("convert", &json!({"input": file, "output": small, "precision": "strategy16"}));
        assert_eq!(meta(&std::fs::read(&small).unwrap())["sha256"], meta(&bytes)["sha256"], "{what}");
    }
}

#[test]
fn solving_on_from_the_file_is_solving_on_without_closing() {
    let d = TempDir::new("fgs-solving-on");
    for (what, hand) in hands() {
        let bytes = std::fs::read(solved(&d, "x.theta", &hand)).unwrap();
        let save = Save::read(std::io::Cursor::new(&bytes)).unwrap();
        let list = theta_save::inputs::Inputs::among(&save.settings).unwrap().unwrap();
        let new = || theta_save::setup::monte_carlo(&list, None, None, Sampling::default(), 1, Rng::new([5, 6, 7, 8])).unwrap();
        // Open all the time, against saved and opened in between.
        let mut kept = new();
        kept.run(2000);
        let mut out = std::io::Cursor::new(vec![]);
        Save::of_solver(&kept, save.settings.clone()).unwrap().write_theta(&mut out, Default::default()).unwrap();
        let mut opened = open(out.get_ref()).0;
        read_back(&mut kept).unwrap();
        for s in [&mut kept, &mut opened] {
            s.set_rng(Rng::new([9, 10, 11, 12]));
            s.run(2000);
        }
        assert!(bits(&kept) == bits(&opened), "{what}");
        assert_eq!(opened.valuation.simulated(), 0, "{what}");
    }
}

#[test]
fn values_that_are_not_the_hands_are_worked_out_again_and_said() {
    let d = TempDir::new("fgs-of-others");
    let (_, hand) = hands().remove(0);
    let bytes = std::fs::read(solved(&d, "x.theta", &hand)).unwrap();
    let want = bits(&open(&bytes).0);
    let refused = |bytes: &[u8], why: &str| {
        let (s, told) = open(bytes);
        assert!(told.len() == 1 && told[0].contains("worked out again") && told[0].contains(why), "{why}: {told:?}");
        assert!(s.valuation.simulated() > 0 && bits(&s) == want, "{why}");
    };
    // Another hand's, whole: every setting that is not the hand's is named.
    for (key, value) in [("payouts", json!([50, 30, 19])), ("depth", json!(2)), ("next_level", json!({"at_depth": 1, "big_blind": 200, "small_blind": 100, "ante": 25}))] {
        let mut other = hand.clone();
        other["equity"][key] = value;
        let mut planted = Save::read(std::io::Cursor::new(&bytes)).unwrap();
        planted.next_hands = Save::read_file(solved(&d, "other.theta", &other)).unwrap().next_hands;
        let mut out = std::io::Cursor::new(vec![]);
        planted.write_theta(&mut out, Default::default()).unwrap();
        refused(out.get_ref(), &format!("(another {key})"));
    }
    let mut other = hand.clone();
    (other["stacks"], other["ante"]) = (json!([1500, 1000, 2000]), json!(10));
    let mut planted = Save::read(std::io::Cursor::new(&bytes)).unwrap();
    planted.next_hands = Save::read_file(solved(&d, "other.theta", &other)).unwrap().next_hands;
    let mut out = std::io::Cursor::new(vec![]);
    planted.write_theta(&mut out, Default::default()).unwrap();
    refused(out.get_ref(), "(another stacks, ante)");
    // The other's values under this hand's name: the checksum is of both.
    let theirs = meta(out.get_ref());
    refused(&mangled::meta(out.get_ref(), |m| m["next_hands"]["worked_out_from"] = meta(&bytes)["worked_out_from"].clone()), "checksum");
    assert_ne!(theirs["sha256"], meta(&bytes)["sha256"]);
    // Damaged on the disk, cut off, and words that say something else.
    let at = theirs_at(&bytes);
    for i in [at.0, at.0 + at.1 / 2, at.0 + at.1 - 1] {
        let mut b = bytes.clone();
        b[i] ^= 0x10;
        refused(&b, "cannot be read");
    }
    for (k, v) in [("length", json!(at.1 - 5)), ("at", json!(1u64 << 60)), ("hands", json!(1)), ("hands", json!(1u64 << 60)), ("unpacked", json!(8)), ("unpacked", json!(u64::MAX)), ("sha256", json!("x")), ("at", Value::Null)] {
        refused(&mangled::meta(&bytes, |m| m["next_hands"][k] = v.clone()), "cannot be read");
    }
    refused(&mangled::meta(&bytes, |m| m["next_hands"] = json!("?")), "cannot be read");
    // One of them missing: said, and worked out.
    let mut fewer = Save::read(std::io::Cursor::new(&bytes)).unwrap();
    let mut known = (**fewer.next_hands.as_ref().unwrap().as_ref().unwrap()).clone();
    known.hands.remove(0);
    fewer.next_hands = Some(Ok(known.into()));
    let mut out = std::io::Cursor::new(vec![]);
    fewer.write_theta(&mut out, Default::default()).unwrap();
    refused(out.get_ref(), "does not have all");
}

/// Where the frame lies: its place and length.
fn theirs_at(bytes: &[u8]) -> (usize, usize) {
    let m = meta(bytes);
    (m["at"].as_u64().unwrap() as usize, m["length"].as_u64().unwrap() as usize)
}

/// Values worked out otherwise from now on would be mixed with those in older files: a change that moves these numbers raises
/// `theta_preflop::fgs::known::METHOD`, by which older values are worked out again and that is said, and then puts the new ones here.
#[test]
fn the_way_fgs_values_are_worked_out_has_a_number() {
    let d = TempDir::new("fgs-method");
    let mut found = vec![];
    for (_, hand) in hands() {
        let s = open(&std::fs::read(solved(&d, "x.theta", &hand)).unwrap()).0;
        found.push(s.start_equity().unwrap());
    }
    // By the fixed rules, with a player all-in from the ante or from the small blind: HRC's have no rule of their own for them.
    for stacks in [vec![90_000, 1_000, 70_000, 80_000], vec![90_000, 70_000, 4_000, 80_000]] {
        let setup = HandSetup::new(stacks, 10_000, 5_000, 1_250).with_compat(Compat::Fixed);
        let model = EquityModel::Fgs { payouts: vec![50.0, 30.0, 20.0], bounty: None, depth: 1, depth_3way: 1, next_level: None };
        found.push(Valuation::new(model, &setup).unwrap().start(&setup).unwrap());
    }
    let want: (u32, [&[f64]; 5]) = WANT;
    assert_eq!(theta_preflop::fgs::known::METHOD, want.0, "{found:?}");
    let same = found.iter().flatten().zip(want.1.iter().copied().flatten()).all(|(a, b)| (a - b).abs() < 1e-9);
    assert!(same, "FGS's values have moved: {found:?}");
}

const WANT: (u32, [&[f64]; 5]) = (1, [&[34.00812582467153, 28.6007760368607, 37.391098138467775], &[28.217015498153017, 32.440409129035636, 16.753993521058025, 32.68858185175333], &[53.90307252258196, 46.096927477418035], &[34.933799133080704, 1.51936996782794, 31.312524409529786, 32.23430648956159], &[34.08823788084281, 31.08136808315169, 3.228327825399109, 31.602066210606388]]);
