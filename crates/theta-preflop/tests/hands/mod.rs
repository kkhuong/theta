//! Hands that between them have every rule of the betting before the flop, for tests that hold two things on the same hands: two solvers' trees
//! (`one_tree.rs`), two ways to say who may do what. A rule nobody has here is a rule nobody compares: add a hand.
#![allow(dead_code)]

use theta_preflop::betting::{AnteType, HandSetup, Straddle};
use theta_preflop::mc::{ClassBuckets, McSolver, Rng, Sampling};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::{
    BasicPostflop, CheckNode, CheckRules, GeneralRules, PostflopRules, SimpleRules, Sizings,
    TreeRules,
};

pub const BIG_BLIND: i64 = 200;

/// A hand and the rules its tree grows by.
pub struct Hand {
    pub name: &'static str,
    pub setup: HandSetup,
    pub rules: TreeRules,
    pub postflop: PostflopRules,
    pub check: CheckRules,
    /// Players in a pot at most.
    pub most_in_a_pot: usize,
}

/// Chips are what they count.
fn model() -> EquityModel {
    EquityModel::ChipEv { rake: None }
}

impl Hand {
    /// In the Monte Carlo solver, nothing dealt yet.
    pub fn sampled(&self) -> McSolver {
        let (abstraction, generator) = (Box::new(ClassBuckets), Rng::for_worker(1, 0));
        McSolver::with_postflop(
            self.setup.clone(),
            model(),
            self.most_in_a_pot,
            &self.rules,
            &self.postflop,
            self.check,
            abstraction,
            Sampling::Pruned,
            generator,
        )
        .unwrap_or_else(|why| panic!("{}: {why}", self.name))
    }

    /// In the exact solver, before its first iteration. (Hands without play after the flop.)
    pub fn exact(&self) -> Solver {
        Solver::with_rules(
            self.setup.clone(),
            model(),
            self.most_in_a_pot,
            AlgorithmKind::FictitiousPlay,
            &self.rules,
            self.check,
        )
        .unwrap_or_else(|why| panic!("{}: {why}", self.name))
    }
}

/// Everybody has the big blind as the ante, and plays raises or folds as the app asks for them.
fn hand(name: &'static str, big_blinds: &[f64]) -> Hand {
    let stacks = big_blinds
        .iter()
        .map(|&stack| (stack * BIG_BLIND as f64) as i64)
        .collect();
    let mut setup = HandSetup::new(stacks, BIG_BLIND, BIG_BLIND / 2, BIG_BLIND);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    Hand {
        name,
        setup,
        rules: TreeRules::General(GeneralRules::default()),
        postflop: PostflopRules::Off,
        check: CheckRules::app(false),
        most_in_a_pot: big_blinds.len().min(3),
    }
}

/// Changes what makes the hand worth having.
fn with(mut hand: Hand, change: impl FnOnce(&mut Hand)) -> Hand {
    change(&mut hand);
    hand
}

fn sizes(text: &str) -> Option<Sizings> {
    Some(Sizings::parse(text).expect("a size of this list"))
}

/// Without play after the flop: both solvers take them.
pub fn checked_down() -> Vec<Hand> {
    let push_or_fold = |hand: &mut Hand| hand.rules = TreeRules::PushFold;
    vec![
        with(
            hand("two players, all-in or fold", &[10.0; 2]),
            push_or_fold,
        ),
        hand("two players, raises", &[25.0; 2]),
        with(
            hand("three players, all-in or fold, two in a pot", &[20.0; 3]),
            |hand| {
                push_or_fold(hand);
                hand.most_in_a_pot = 2;
            },
        ),
        hand("three players, raises", &[20.0; 3]),
        with(
            hand("six players, all-in or fold", &[12.0; 6]),
            push_or_fold,
        ),
        hand("six players, raises", &[30.0; 6]),
        with(
            hand("six players, raises, two in a pot", &[30.0; 6]),
            |hand| hand.most_in_a_pot = 2,
        ),
        with(
            hand("nine players, raises, two in a pot", &[15.0; 9]),
            |hand| hand.most_in_a_pot = 2,
        ),
        hand(
            "six different stacks",
            &[18.0, 12.5, 25.0, 14.0, 21.0, 16.5],
        ),
        hand("blinds that are all-in, or nearly", &[20.0, 15.0, 0.4, 0.9]),
        hand("a stack that the big blind's ante takes", &[12.0, 9.0, 1.0]),
        with(hand("everybody antes", &[20.0; 4]), |hand| {
            hand.setup.ante_type = AnteType::Regular;
            hand.setup.ante = BIG_BLIND / 8;
        }),
        with(
            hand("the blind before the ante", &[6.0, 4.0, 1.5]),
            |hand| hand.setup.ante_type = AnteType::BigBlindBlindFirst,
        ),
        with(hand("one straddle", &[40.0; 4]), |hand| {
            hand.setup.straddle = Straddle::Single
        }),
        with(hand("two straddles", &[40.0; 5]), |hand| {
            hand.setup.straddle = Straddle::Double
        }),
        with(hand("the button straddles", &[40.0; 4]), |hand| {
            hand.setup.straddle = Straddle::Button
        }),
        with(
            hand("a straddle that is all-in", &[1.5, 40.0, 40.0, 40.0]),
            |hand| hand.setup.straddle = Straddle::Single,
        ),
        with(hand("nobody in the small blind", &[20.0; 4]), |hand| {
            hand.setup.skip_sb = true
        }),
        with(
            hand("money of the card room in the pot", &[20.0; 3]),
            |hand| hand.setup.splash = 3 * BIG_BLIND,
        ),
        with(
            hand("flats and sizes of a simple tree", &[30.0; 4]),
            |hand| {
                hand.rules = TreeRules::Simple(SimpleRules {
                    sizes: vec![sizes("2.5bb"), sizes("3x"), sizes("2.5x"), None],
                    flats: vec![1, 2, 1, 0, 0],
                    sb_complete: true,
                    ..SimpleRules::default()
                })
            },
        ),
        with(hand("two raises a street at most", &[60.0; 3]), |hand| {
            hand.setup.caps.preflop.max_raises = Some(2);
        }),
        with(hand("no fold where checking is free", &[20.0; 3]), |hand| {
            hand.check = CheckRules::preflop(CheckNode::Plain)
        }),
        with(
            hand(
                "a fold where checking is free, and play goes on",
                &[20.0; 3],
            ),
            |hand| hand.check = CheckRules::preflop(CheckNode::FoldTree),
        ),
        with(
            hand(
                "a fold where checking is free, and play goes on unchanged",
                &[20.0; 3],
            ),
            |hand| hand.check = CheckRules::preflop(CheckNode::Fold),
        ),
    ]
}

/// With play after the flop: Monte Carlo takes them.
pub fn played_on() -> Vec<Hand> {
    let one_size = |hand: &mut Hand| hand.postflop = PostflopRules::Basic(BasicPostflop::default());
    vec![
        with(hand("two players, played on", &[25.0; 2]), one_size),
        with(hand("three players, played on", &[20.0; 3]), one_size),
        with(
            hand("six players, played on, two in a pot", &[20.0; 6]),
            |hand| {
                one_size(hand);
                hand.most_in_a_pot = 2;
            },
        ),
        with(hand("eight players, played on", &[20.0; 8]), one_size),
        with(hand("a free check on every street", &[20.0; 2]), |hand| {
            one_size(hand);
            hand.check = CheckRules([CheckNode::FoldTree; 4]);
        }),
    ]
}
