//! Random hands: a seed fixes everything. `smaller` lists simpler variants, for shrinking a failure.

use theta_preflop::betting::{AnteType, HandSetup, Rake, RakeType, Straddle};
use theta_preflop::mtt_de::MttMethod;
use theta_preflop::nash::{AlgorithmKind, Bounty, EquityModel};
use theta_preflop::tree::{CheckNode, CheckRules, GeneralRules, SimpleRules, Sizings, TreeRules};

/// SplitMix64.
pub struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    pub fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }
}

#[derive(Clone, Debug)]
pub struct Spec {
    pub setup: HandSetup,
    pub model: EquityModel,
    pub rules: TreeRules,
    pub check: CheckRules,
    pub max_active: usize,
    pub algorithm: AlgorithmKind,
    pub iterations: usize,
}

pub const BB: i64 = 10_000;

/// A stack in big blinds: the awkward ones as often as the ordinary ones.
fn stack(d: &mut Dice, ante: i64) -> i64 {
    match d.below(12) {
        0 => 1 + d.below(BB as usize / 10) as i64,
        1 => (ante - 1 - d.below(300) as i64).max(1),
        2 => ante.max(1),
        3 => d.pick(&[BB / 10, BB / 2 - 1, BB / 2, BB / 2 + 1, BB - 1, BB, BB + 1, 2 * BB, 2 * BB + 1]),
        4 => ante + d.pick(&[1, BB / 2, BB, BB - 1, BB + 1]),
        5 | 6 => 1 + d.below(5 * BB as usize) as i64,
        7 => 100 * BB + d.below(200 * BB as usize) as i64,
        _ => 5 * BB + d.below(45 * BB as usize) as i64,
    }
}

fn prizes(d: &mut Dice, n: usize) -> Vec<f64> {
    match d.below(8) {
        0 => vec![100.0],
        1 => vec![25.0; 1 + d.below(n + 2)],
        2 => vec![0.0; 1 + d.below(3)],
        3 => {
            let mut p = vec![50.0; 1 + d.below(n)];
            p.extend(vec![0.0; d.below(4)]);
            p
        }
        // A bubble: one place short of the table.
        4 => vec![40.0; (n - 1).max(1)],
        _ => {
            let mut p: Vec<f64> = (0..1 + d.below(n + 3)).map(|_| (d.unit() * 100.0).round()).collect();
            p.sort_by(|a, b| b.total_cmp(a));
            p
        }
    }
}

fn bounty(d: &mut Dice, n: usize) -> Option<Bounty> {
    match d.below(4) {
        0 => Some(Bounty::Knockout(d.pick(&[0.0, 5.0, 60.0]))),
        1 => Some(Bounty::Progressive {
            bounties: (0..n).map(|_| d.pick(&[0.0, 2.5, 10.0, 80.0])).collect(),
            factor: d.pick(&[0.0, 0.25, 0.5, 1.0]),
        }),
        _ => None,
    }
}

impl Spec {
    /// `players`: at most this many.
    pub fn random(seed: u64, players: usize) -> Spec {
        let mut dice = Dice(seed.wrapping_mul(0xa0761d6478bd642f) ^ 0x7e57);
        let d = &mut dice;
        let n = 2 + d.below(players - 1);
        let ante = d.pick(&[0, 0, BB / 10, BB / 8, BB / 4, BB, 2 * BB]);
        let mut setup = HandSetup::new(vec![BB; n], BB, BB / 2, ante);
        setup.stacks = match d.below(6) {
            0 => vec![d.pick(&[BB, 5 * BB, 20 * BB, 100 * BB]); n],
            _ => (0..n).map(|_| stack(d, ante)).collect(),
        };
        setup.small_blind = d.pick(&[BB / 2, BB / 2, BB / 2, BB * 2 / 5, BB, 0]);
        setup.ante_type = d.pick(&[AnteType::Regular, AnteType::BigBlindBlindFirst, AnteType::BigBlindAnteFirst]);
        setup.skip_sb = d.chance(0.15);
        setup.moving_button = d.chance(0.2);
        if d.chance(0.1) {
            setup.splash = d.pick(&[1, BB, 7 * BB + 3]);
        }
        let seats = n - if setup.skip_sb { 1 } else { 2 };
        if seats >= 1 && d.chance(0.15) {
            setup.straddle = d.pick(&[Straddle::Single, Straddle::Button, Straddle::Double]);
            if setup.straddle == Straddle::Double && seats < 2 {
                setup.straddle = Straddle::Single;
            }
        }
        let chips = setup.stacks.iter().sum::<i64>() as f64 / 100.0;
        let model = match d.below(12) {
            0..=2 => EquityModel::ChipEv { rake: None },
            3 => EquityModel::ChipEv {
                rake: Some(Rake {
                    fraction: d.pick(&[0.0, 0.05, 0.1]),
                    cap: d.pick(&[0, BB, 1_000 * BB]),
                    kind: d.pick(&[RakeType::NoFlopNoDrop, RakeType::GgNetwork, RakeType::Full]),
                }),
            },
            4..=7 => EquityModel::Icm { payouts: prizes(d, n), bounty: bounty(d, n) },
            8 | 9 => EquityModel::MttIcm {
                payouts: prizes(d, n + 2),
                other_stacks: (0..d.below(4)).map(|_| d.pick(&[1.0, 50.0, 1_000.0, 20_000.0])).collect(),
                bounty: bounty(d, n),
                other_bounty: d.pick(&[0.0, 7.5]),
                method: d.pick(&[MttMethod::De, MttMethod::Auto]),
            },
            10 => EquityModel::Milestone {
                seats: 1 + d.below(n + 1),
                seat_value: 100.0,
                extra: d.pick(&[vec![], vec![40.0], vec![40.0, 10.0]]),
                target: d.pick(&[0.2, 0.4, 0.75, 2.0]) * chips,
            },
            _ => EquityModel::Fgs {
                payouts: prizes(d, n),
                bounty: bounty(d, n),
                depth: if n <= 4 { d.below(3) } else { 1 },
                depth_3way: d.below(3),
                next_level: None,
            },
        };
        let size = |d: &mut Dice| Sizings::parse(d.pick(&["2bb", "2.2bb", "2.5bb + 1bb", "3x", "2x", "50%", "100%", "all-in", "2bb, 3bb", "2.2x, all-in"])).unwrap();
        let rules = if n > 5 || d.chance(0.5) {
            TreeRules::PushFold
        } else if d.chance(0.5) {
            TreeRules::Simple(SimpleRules {
                sizes: (0..1 + d.below(3)).map(|_| d.chance(0.6).then(|| size(d))).collect(),
                allin_threshold: d.pick(&[20.0, 40.0, 100.0]),
                flats: (0..d.below(4)).map(|_| d.below(3) as u32).collect(),
                sb_complete: d.chance(0.5),
            })
        } else {
            let open = size(d);
            TreeRules::General(GeneralRules {
                open_others: open.clone(),
                open_bu: open.clone(),
                open_sb: size(d),
                open_bb: open.clone(),
                open_bb_vs_sb: open,
                add_allin_spr: d.pick(&[0.0, 7.0, -1.0]),
                flats: vec![d.below(2) as u32, d.below(3) as u32, 1, 0],
                cold_calls: d.chance(0.3),
                ..GeneralRules::default()
            })
        };
        Spec {
            setup,
            check: match d.below(6) {
                0 => CheckRules::preflop(CheckNode::Plain),
                1 => CheckRules::preflop(CheckNode::Fold),
                _ => CheckRules::app(model.has_bounty()),
            },
            model,
            rules,
            max_active: if d.chance(0.3) { 2 } else { 3 },
            algorithm: if d.chance(0.7) { AlgorithmKind::FictitiousPlay } else { AlgorithmKind::CfrPlus { seed: 1 } },
            iterations: d.pick(&[0, 1, 2, 10, 40]),
        }
    }

    pub fn n(&self) -> usize {
        self.setup.stacks.len()
    }

    /// The hand without `seat` (not a blind).
    fn without(&self, seat: usize) -> Spec {
        let mut s = self.clone();
        s.setup.stacks.remove(seat);
        s.setup.straddle = Straddle::Off;
        if let EquityModel::Icm { bounty: Some(Bounty::Progressive { bounties, .. }), .. }
        | EquityModel::MttIcm { bounty: Some(Bounty::Progressive { bounties, .. }), .. }
        | EquityModel::Fgs { bounty: Some(Bounty::Progressive { bounties, .. }), .. } = &mut s.model
        {
            bounties.remove(seat);
        }
        s
    }

    pub fn smaller(&self) -> Vec<Spec> {
        let mut out = Vec::new();
        let n = self.n();
        for seat in 0..n.saturating_sub(2) {
            out.push(self.without(seat));
        }
        let mut with = |f: &dyn Fn(&mut Spec)| {
            let mut s = self.clone();
            f(&mut s);
            if format!("{s:?}") != format!("{self:?}") {
                out.push(s);
            }
        };
        with(&|s| s.model = EquityModel::ChipEv { rake: None });
        with(&|s| {
            if !matches!(s.model, EquityModel::ChipEv { .. }) {
                s.model = EquityModel::Icm { payouts: vec![100.0], bounty: None }
            }
        });
        with(&|s| {
            if let EquityModel::Icm { bounty, .. } | EquityModel::MttIcm { bounty, .. } | EquityModel::Fgs { bounty, .. } = &mut s.model {
                *bounty = None
            }
        });
        with(&|s| {
            if let EquityModel::Icm { payouts, .. } | EquityModel::MttIcm { payouts, .. } | EquityModel::Fgs { payouts, .. } = &mut s.model {
                payouts.truncate((payouts.len() - 1).max(1))
            }
        });
        with(&|s| {
            if let EquityModel::MttIcm { other_stacks, .. } = &mut s.model {
                other_stacks.pop();
            }
        });
        with(&|s| s.rules = TreeRules::PushFold);
        with(&|s| {
            if let TreeRules::General(_) = s.rules {
                s.rules = TreeRules::Simple(SimpleRules { flats: vec![2, 2, 1], sizes: vec![Some(Sizings::parse("2bb").unwrap())], ..Default::default() })
            }
        });
        with(&|s| {
            if let TreeRules::Simple(r) = &mut s.rules {
                r.flats.pop();
            }
        });
        with(&|s| {
            if let TreeRules::Simple(r) = &mut s.rules {
                r.sizes.pop();
            }
        });
        with(&|s| s.setup.splash = 0);
        with(&|s| s.setup.straddle = Straddle::Off);
        with(&|s| s.setup.skip_sb = false);
        with(&|s| s.setup.moving_button = false);
        with(&|s| s.setup.ante = 0);
        with(&|s| s.setup.ante_type = AnteType::Regular);
        with(&|s| s.setup.small_blind = BB / 2);
        with(&|s| s.check = CheckRules::preflop(CheckNode::Plain));
        with(&|s| s.algorithm = AlgorithmKind::FictitiousPlay);
        with(&|s| s.max_active = 3);
        with(&|s| s.iterations /= 2);
        for p in 0..n {
            for to in [10 * BB, BB, BB / 2] {
                with(&|s| {
                    if (s.setup.stacks[p] - to).abs() > 0 && s.setup.stacks[p] % to != 0 {
                        s.setup.stacks[p] = to
                    }
                });
            }
            with(&|s| {
                if s.setup.stacks[p] > 10 * BB {
                    s.setup.stacks[p] = 10 * BB
                }
            });
        }
        out
    }
}
