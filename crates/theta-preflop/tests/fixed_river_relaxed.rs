//! HRC bug fixed: the "relaxed" river abstraction of a postflop calculation
//! that starts before the river names the river card's suit as dealt, while
//! the rest of its key is in canonical suits, so runouts that are the same
//! up to suits (flop AhAd7c: turn 2h river 9h, turn 2d river 9d) get
//! different buckets. [`Rule::RiverRelaxedCanonical`] names it in canonical
//! suits; [`RiverSuits::Fewer`] takes it where it saves buckets.

use theta_preflop::abstraction::iso::{permute, permute_combo};
use theta_preflop::abstraction::{build_subtree, Registry, RiverSuits, Rule, RuleAbstraction, StreetAbstraction, StreetConfig, SubtreeSpec};
use theta_preflop::cards::{parse_cards, CardSet};
use theta_preflop::hands::NUM_COMBOS;

fn fixed() {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
}

fn full() -> Vec<Option<Vec<f64>>> {
    vec![Some(vec![1.0; NUM_COMBOS]), Some(vec![1.0; NUM_COMBOS])]
}

/// A range that is not suit-symmetric: about a third of the hands, by a
/// fixed pseudo-random choice.
fn patchy(seed: u64) -> Vec<f64> {
    let mut x = seed;
    (0..NUM_COMBOS)
        .map(|_| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            if (x >> 33) % 3 == 0 {
                1.0
            } else {
                0.0
            }
        })
        .collect()
}

/// Suit `perm[s]` for suit `s`, as a card set permutation.
fn swap(a: usize, b: usize) -> [usize; 4] {
    let mut perm = [0, 1, 2, 3];
    perm.swap(a, b);
    perm
}

fn suit(c: char) -> usize {
    "cdhs".find(c).unwrap()
}

/// Every turn and river after `flop`, as cumulative boards.
fn runouts(flop: CardSet) -> Vec<[CardSet; 4]> {
    let mut out = Vec::new();
    for t in 0..52 {
        if flop >> t & 1 == 1 {
            continue;
        }
        let turn = flop | 1u64 << t;
        for r in 0..52 {
            if turn >> r & 1 == 0 {
                out.push([0, flop, turn, turn | 1u64 << r]);
            }
        }
    }
    out
}

/// With the canonical rule, a runout and its image under a suit swap that
/// leaves the flop alone put every hand and its image in the same bucket;
/// HRC's rule does not.
#[test]
fn isomorphic_runouts_share_buckets() {
    fixed();
    let flop = parse_cards("AhAd7c").unwrap();
    assert_eq!(parse_cards("AhAd7c").unwrap(), permute(flop, &swap(suit('h'), suit('d'))));
    let perm = swap(suit('h'), suit('d'));
    let ranges = full();
    let canonical = RuleAbstraction::new(&[0, flop], 3, Rule::RiverRelaxedCanonical, &ranges).unwrap();
    let hrc = RuleAbstraction::new(&[0, flop], 3, Rule::RiverRelaxed, &ranges).unwrap();
    let mut hrc_split = 0;
    for boards in runouts(flop) {
        let image: Vec<CardSet> = boards.iter().map(|&b| permute(b, &perm)).collect();
        let (a, b) = (canonical.combo_buckets(&boards, 0).unwrap().unwrap(), canonical.combo_buckets(&image, 0).unwrap().unwrap());
        let (c, d) = (hrc.combo_buckets(&boards, 0).unwrap().unwrap(), hrc.combo_buckets(&image, 0).unwrap().unwrap());
        for combo in 0..NUM_COMBOS {
            let other = permute_combo(combo, &perm);
            assert_eq!(a[combo], b[other], "{boards:?} combo {combo}");
            if c[combo] != d[other] {
                hrc_split += 1;
            }
        }
    }
    assert!(hrc_split > 0, "HRC's rule splits isomorphic runouts");

    // The example: KhQh after 2h 9h, KdQd after 2d 9d.
    let boards = |t: &str, r: &str| {
        let turn = flop | parse_cards(t).unwrap();
        [0, flop, turn, turn | parse_cards(r).unwrap()]
    };
    let hand = |s: &str| {
        let set = parse_cards(s).unwrap();
        theta_preflop::hands::combo_index(63 - set.leading_zeros() as u8, set.trailing_zeros() as u8) as i32
    };
    let bucket = |a: &RuleAbstraction, b: [CardSet; 4], h: &str| a.hand_buckets(&[hand(h)], &b).unwrap().unwrap()[0];
    assert_eq!(bucket(&canonical, boards("2h", "9h"), "KhQh"), bucket(&canonical, boards("2d", "9d"), "KdQd"));
    assert_ne!(bucket(&hrc, boards("2h", "9h"), "KhQh"), bucket(&hrc, boards("2d", "9d"), "KdQd"));
    // Hands that differ in more than suits still differ.
    assert_ne!(bucket(&canonical, boards("2h", "9h"), "KhQh"), bucket(&canonical, boards("2h", "9d"), "KhQh"));
}

/// Per player the canonical rule never has more buckets than HRC's: fewer
/// on flops with interchangeable suits, as many where no two suits are
/// interchangeable once they matter for a flush.
#[test]
fn bucket_counts_shrink_never_grow() {
    fixed();
    let cases = [("AhAd7c", true), ("QhQdQc", true), ("8h8c4d", true), ("7h6h2c", false), ("Ks8d3c", false), ("9s8s7s", false), ("KcQc2h", false), ("AsKd5c", false)];
    for (flop, shrinks) in cases {
        let flop = parse_cards(flop).unwrap();
        for ranges in [full(), vec![Some(patchy(1)), Some(patchy(2))], vec![None, Some(patchy(3))]] {
            let canonical = RuleAbstraction::new(&[0, flop], 3, Rule::RiverRelaxedCanonical, &ranges).unwrap();
            let hrc = RuleAbstraction::new(&[0, flop], 3, Rule::RiverRelaxed, &ranges).unwrap();
            for p in 0..2 {
                let (c, h) = (canonical.player_buckets(p), hrc.player_buckets(p));
                assert!(c <= h, "flop {flop:x} player {p}: {c} > {h}");
                if ranges[p].is_some() && ranges == full() {
                    assert_eq!(c < h, shrinks, "flop {flop:x} player {p}: {c} vs {h}");
                }
            }
        }
    }
    // A fixed turn: the river suit is only renamed, nothing is merged.
    let turn = parse_cards("AhAd7c2h").unwrap();
    let flop = parse_cards("AhAd7c").unwrap();
    let canonical = RuleAbstraction::new(&[0, flop, turn], 3, Rule::RiverRelaxedCanonical, &full()).unwrap();
    let hrc = RuleAbstraction::new(&[0, flop, turn], 3, Rule::RiverRelaxed, &full()).unwrap();
    assert_eq!(canonical.player_buckets(0), hrc.player_buckets(0));
}

fn spec(flop: &str, suits: RiverSuits) -> SubtreeSpec {
    SubtreeSpec { street: 1, boards: vec![0, parse_cards(flop).unwrap()], ranges: full(), river_suits: suits }
}

fn streets() -> Vec<StreetConfig> {
    vec![StreetConfig::new(169, "preflop"), StreetConfig::new(-1, "strict"), StreetConfig::new(-1, "relaxed"), StreetConfig::new(-1, "relaxed")]
}

/// `Fewer` takes the canonical rule only where it saves buckets; settings
/// that carry HRC's bucket counts only build with HRC's rule.
#[test]
fn choice_of_rule_in_a_calculation() {
    fixed();
    let registry = Registry::global();
    let river = |flop: &str, suits| build_subtree(&streets(), &spec(flop, suits), registry).unwrap();
    let set = river("AhAd7c", RiverSuits::Fewer);
    assert!(set.street(3).unwrap().canonical_river());
    let hrc = river("AhAd7c", RiverSuits::AsDealt);
    assert!(!hrc.street(3).unwrap().canonical_river());
    assert!(set.player_buckets(3, 0) < hrc.player_buckets(3, 0));
    assert!(river("AhAd7c", RiverSuits::Canonical).street(3).unwrap().canonical_river());
    assert!(!river("KcQc2h", RiverSuits::Fewer).street(3).unwrap().canonical_river());

    // HRC's counts recorded in the settings: the canonical rule does not fit them.
    let mut recorded = streets();
    recorded[3].effective = Some(vec![hrc.player_buckets(3, 0) as i32, hrc.player_buckets(3, 1) as i32]);
    assert!(build_subtree(&recorded, &spec("AhAd7c", RiverSuits::AsDealt), registry).is_ok());
    let error = build_subtree(&recorded, &spec("AhAd7c", RiverSuits::Canonical), registry).err().unwrap();
    assert!(error.contains("Unexpected number of buckets"), "{error}");
}
