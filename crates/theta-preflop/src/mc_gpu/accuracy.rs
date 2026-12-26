//! The spots and the measures of the GPU-vs-CPU accuracy tests and `examples/mc_gpu_bench.rs`: 3-, 6- and 9-handed
//! hands, chip EV and ICM, antes of 1 bb (BB ante, posted first) and 0.125 bb (every seat), taken from the stack and
//! added on top of it. [`gap`] is the distance of two solved hands; a GPU run is held to the CPU's own run-to-run spread
//! of it (the README).

use crate::betting::{AnteType, HandSetup};
use crate::mc::{McSolver, NodeKind, Rng, Sampling};
use crate::nash::EquityModel;
use crate::tree::TreeRules;

/// A hand to solve.
#[derive(Clone)]
pub struct Spot {
    pub name: String,
    pub setup: HandSetup,
    pub model: EquityModel,
    pub max_active: usize,
    pub rules: TreeRules,
    /// Deals of the accuracy runs.
    pub deals: u64,
    /// Puts the spot's nodelocks on its solver.
    pub locks: Option<fn(&mut McSolver)>,
}

/// What the spot's ante is and how it was posted, for the report.
pub fn ante_text(setup: &HandSetup, on_top: bool) -> String {
    let bb = setup.big_blind as f64;
    let kind = match setup.ante_type {
        AnteType::Regular => "from every seat",
        AnteType::BigBlindAnteFirst => "BB ante posted first",
        AnteType::BigBlindBlindFirst => "BB ante after the blind",
    };
    if setup.ante == 0 {
        return "no ante".into();
    }
    format!(
        "ante {} bb {kind}, {}",
        setup.ante as f64 / bb,
        if on_top {
            "on top of the stacks"
        } else {
            "from the stacks"
        }
    )
}

fn chip() -> EquityModel {
    EquityModel::ChipEv { rake: None }
}

fn icm_model(n: usize) -> EquityModel {
    EquityModel::Icm {
        payouts: [50.0, 30.0, 20.0, 10.0, 5.0][..n.min(5)].to_vec(),
        bounty: None,
    }
}

/// A setup of `stacks` (in big blinds) with blinds 0.5 / 1 bb (1 bb = 10,000 chips) and the ante; `on_top` adds the ante
/// to every stack.
fn setup(stacks: &[f64], ante_bb: f64, kind: AnteType, on_top: bool) -> HandSetup {
    let ante = (ante_bb * 10_000.0) as i64;
    let stacks = stacks
        .iter()
        .map(|&s| (s * 10_000.0) as i64 + if on_top { ante } else { 0 })
        .collect();
    let mut s = HandSetup::new(stacks, 10_000, 5_000, ante);
    s.ante_type = kind;
    s
}

/// The spot of the tests of the kernels' branches (not one of [`spots`]): 3-handed at 8 bb, ICM 50 / 30 / 20 with a
/// bounty of 20 on every player, a small blind as big as the big blind, BB ante 1 bb posted first, from the stacks, raise
/// tree with a flat call of the blind. The small blind can check with the big blind still to act: the only preflop check
/// that does not end the betting (`FLAG_CHECK_CONTINUES`), with a fold offered beside it. Play goes on after that fold
/// only in a bounty game (`CheckRules::app`), so only there the one walk in a hundred after it is seen in the log. Those
/// decisions have three actions (the tie of the two that are not the fold).
#[cfg(test)]
pub(crate) fn even_blinds_spot() -> Spot {
    let mut even = setup(&[8.0; 3], 1.0, AnteType::BigBlindAnteFirst, false);
    even.small_blind = even.big_blind;
    let mut limp = crate::tree::GeneralRules::default();
    limp.flats[0] = 1;
    Spot {
        name: "bounty3_raise_even_blinds_bba1".into(),
        setup: even,
        model: EquityModel::Icm {
            payouts: vec![50.0, 30.0, 20.0],
            bounty: Some(crate::nash::Bounty::Knockout(20.0)),
        },
        max_active: 3,
        rules: TreeRules::General(limp),
        deals: 400_000,
        locks: None,
    }
}

/// A deep tree for the kernels' tests: 3-handed at 100 bb, chip EV, BB ante 1 bb posted first, from the stacks, the default
/// raise tree. A player can decide four times on a line, so the pruned walk's count of own decisions matters, and the
/// stack of the walk is the deepest of the spots.
#[cfg(test)]
pub(crate) fn deep_spot() -> Spot {
    Spot {
        name: "chip3_raise_100bb_bba1".into(),
        setup: setup(&[100.0; 3], 1.0, AnteType::BigBlindAnteFirst, false),
        model: chip(),
        max_active: 3,
        rules: TreeRules::General(Default::default()),
        deals: 200_000,
        locks: None,
    }
}

/// The decision at `node`, for a lock.
#[cfg(test)]
pub(crate) fn decision(s: &mut McSolver, node: usize) -> &mut crate::mc::Decision {
    match &mut s.nodes[node].kind {
        NodeKind::Decision(d) => d,
        NodeKind::End(_) => panic!("node {node} is an end"),
    }
}

/// The decisions of `s` for which `pick` holds.
#[cfg(test)]
pub(crate) fn decisions(s: &McSolver, pick: impl Fn(&crate::mc::Decision) -> bool) -> Vec<usize> {
    (0..s.nodes.len())
        .filter(|&i| s.nodes[i].decision().is_some_and(&pick))
        .collect()
}

/// Every form of a nodelock, on the spots of the kernels' tests: the first decision with one action locked per hand (always, 40 %
/// and never: a hand locked at 100 % beside hands that go on learning) and a second one with one action left free; a decision
/// that is rarely reached, whole, at 0 % and 100 %; a fold locked beside a free check; one frequency over the whole range; and
/// one seat everywhere, beside another seat's frequency.
#[cfg(test)]
pub(crate) fn locked_spots() -> Vec<Spot> {
    fn first(s: &mut McSolver) {
        let of = |c: usize| [1.0, 0.4, 0.0][c % 3];
        let d = decision(s, 0);
        assert!(d.children.len() > 2);
        d.lock(
            1,
            &std::array::from_fn::<f64, { crate::hands::NUM_CLASSES }, _>(of),
        )
        .unwrap();
        let second = decisions(s, |d| d.children.len() > 2)[1];
        let d = decision(s, second);
        for a in 1..d.children.len() {
            d.lock(a, &[0.8 / a as f64 / 2.0; crate::hands::NUM_CLASSES])
                .unwrap();
        }
    }
    fn rare(s: &mut McSolver) {
        let deepest = decisions(s, |d| d.children.len() > 1)
            .into_iter()
            .max_by_key(|&i| s.nodes[i].path.len())
            .unwrap();
        let d = decision(s, deepest);
        for a in 0..d.children.len() {
            d.lock(a, &[f64::from(u8::from(a == 1)); crate::hands::NUM_CLASSES])
                .unwrap();
        }
    }
    fn fold(s: &mut McSolver) {
        for node in decisions(s, |d| d.folds_beside_a_check()) {
            decision(s, node)
                .lock(0, &[0.3; crate::hands::NUM_CLASSES])
                .unwrap();
        }
    }
    fn target(s: &mut McSolver) {
        let compat = s.setup.compat;
        decision(s, 0)
            .set_targets(&[None, Some(0.3)], &[0.0; 2], compat)
            .unwrap();
    }
    fn seat(s: &mut McSolver) {
        target(s);
        for node in decisions(s, |d| d.actor == 5) {
            let d = decision(s, node);
            let of = |c: usize| f64::from(u8::from(c.is_multiple_of(4)));
            for a in 0..2 {
                let f: Vec<f64> = (0..crate::hands::NUM_CLASSES)
                    .map(|c| if a == 1 { of(c) } else { 1.0 - of(c) })
                    .collect();
                d.lock(a, &f).unwrap();
            }
        }
    }
    let small = spots(true);
    let with = |spot: &Spot, name: &str, locks: fn(&mut McSolver)| Spot {
        name: format!("{} {name}", spot.name),
        locks: Some(locks),
        ..spot.clone()
    };
    vec![
        with(&small[2], "locked per hand", first),
        with(&deep_spot(), "a rare decision locked", rare),
        with(&even_blinds_spot(), "a fold locked beside a check", fold),
        with(&small[1], "a frequency", target),
        with(&small[3], "one seat locked, another's frequency", seat),
    ]
}

/// The spots on which every form of the kernel must be the twin: the small [`spots`], [`deep_spot`],
/// [`even_blinds_spot`] and the [`locked_spots`].
#[cfg(test)]
pub(crate) fn kernel_spots() -> Vec<Spot> {
    let mut v = spots(true);
    v.push(deep_spot());
    v.push(even_blinds_spot());
    v.extend(locked_spots());
    v
}

/// The spots: `small` for the unit tests (a few seconds each on the safe twin), else all.
pub fn spots(small: bool) -> Vec<Spot> {
    let push = TreeRules::PushFold;
    let raise = TreeRules::General(Default::default());
    let mut v = Vec::new();
    let mut add = |name: &str,
                   setup: HandSetup,
                   model: EquityModel,
                   max_active: usize,
                   rules: &TreeRules,
                   deals: u64| {
        v.push(Spot {
            name: name.into(),
            setup,
            model,
            max_active,
            rules: rules.clone(),
            deals,
            locks: None,
        });
    };
    let reg = AnteType::Regular;
    let bba = AnteType::BigBlindAnteFirst;
    // 3-handed.
    add(
        "chip3_push_bba1",
        setup(&[10.0; 3], 1.0, bba, false),
        chip(),
        3,
        &push,
        200_000,
    );
    add(
        "icm3_push_reg0125",
        setup(&[15.0, 9.0, 6.0], 0.125, reg, false),
        icm_model(3),
        3,
        &push,
        200_000,
    );
    add(
        "chip3_raise_bba1_top",
        setup(&[12.0; 3], 1.0, bba, true),
        chip(),
        3,
        &raise,
        400_000,
    );
    if !small {
        add(
            "chip3_push_reg0125_top",
            setup(&[10.0; 3], 0.125, reg, true),
            chip(),
            3,
            &push,
            200_000,
        );
        add(
            "icm3_raise_bba1",
            setup(&[15.0, 9.0, 6.0], 1.0, bba, false),
            icm_model(3),
            3,
            &raise,
            400_000,
        );
    }
    // 6-handed.
    add(
        "chip6_push_bba1",
        setup(&[10.0; 6], 1.0, bba, false),
        chip(),
        6,
        &push,
        300_000,
    );
    add(
        "icm6_push_reg0125",
        setup(&[15.0, 9.0, 6.0, 12.0, 8.0, 10.0], 0.125, reg, false),
        icm_model(3),
        6,
        &push,
        300_000,
    );
    if !small {
        add(
            "chip6_push_reg0125_top",
            setup(&[10.0; 6], 0.125, reg, true),
            chip(),
            6,
            &push,
            300_000,
        );
        add(
            "chip6_raise_bba1",
            setup(&[12.0; 6], 1.0, bba, false),
            chip(),
            3,
            &raise,
            600_000,
        );
        add(
            "icm6_raise_reg0125",
            setup(&[15.0, 9.0, 6.0, 12.0, 8.0, 10.0], 0.125, reg, false),
            icm_model(3),
            3,
            &raise,
            600_000,
        );
    }
    // 9-handed.
    add(
        "chip9_push_reg0125",
        setup(&[10.0; 9], 0.125, reg, false),
        chip(),
        9,
        &push,
        400_000,
    );
    add(
        "icm9_push_bba1",
        setup(
            &[15.0, 9.0, 6.0, 12.0, 8.0, 10.0, 13.0, 7.0, 11.0],
            1.0,
            bba,
            false,
        ),
        icm_model(5),
        9,
        &push,
        400_000,
    );
    if !small {
        add(
            "chip9_push_bba1_top",
            setup(&[10.0; 9], 1.0, bba, true),
            chip(),
            9,
            &push,
            400_000,
        );
        add(
            "icm9_push_reg0125_top",
            setup(
                &[15.0, 9.0, 6.0, 12.0, 8.0, 10.0, 13.0, 7.0, 11.0],
                0.125,
                reg,
                true,
            ),
            icm_model(5),
            9,
            &push,
            400_000,
        );
    }
    v
}

impl Spot {
    /// The spot's solver with showdowns over `runouts` boards, the CPU engine's generator `Rng::for_worker(seed, 0)`.
    pub fn solver(&self, seed: u64, runouts: u32) -> McSolver {
        let mut s = McSolver::new(
            self.setup.clone(),
            self.model.clone(),
            self.max_active,
            &self.rules,
            Sampling::Pruned,
            Rng::for_worker(seed, 0),
        )
        .unwrap_or_else(|e| panic!("{}: {e}", self.name));
        s.set_runouts(runouts);
        if let Some(lock) = self.locks {
            lock(&mut s);
        }
        s
    }
}

/// The distance of two solved hands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gap {
    /// The largest difference of a seat's EV, relative to the largest EV of the hand.
    pub ev: f64,
    /// Over the busiest decisions (updated at least `1/20` as often as the root): the largest, over decisions, of the
    /// class-weighted total variation distance of the average strategies.
    pub strategy: f64,
    /// The same, averaged over those decisions.
    pub strategy_mean: f64,
}

pub fn gap(a: &McSolver, b: &McSolver) -> Gap {
    let (ea, eb) = (a.ev(), b.ev());
    let scale = ea
        .iter()
        .chain(&eb)
        .fold(f64::MIN_POSITIVE, |m, v| m.max(v.abs()));
    let ev = ea
        .iter()
        .zip(&eb)
        .fold(0.0f64, |m, (x, y)| m.max((x - y).abs() / scale));
    let table = crate::hands::combos();
    let weight: Vec<f64> = (0..crate::hands::NUM_CLASSES)
        .map(|c| table.class_combos[c].len() as f64 / crate::hands::NUM_COMBOS as f64)
        .collect();
    let busiest = a
        .nodes
        .iter()
        .find_map(|n| n.decision())
        .map_or(0, |d| d.visits());
    let (mut worst, mut sum, mut count) = (0.0f64, 0.0f64, 0usize);
    for (x, y) in a.nodes.iter().zip(&b.nodes) {
        if let (NodeKind::Decision(dx), NodeKind::Decision(dy)) = (&x.kind, &y.kind) {
            if dx.visits() * 20 < busiest || dy.visits() * 20 < busiest {
                continue;
            }
            let mut tv = 0.0;
            for (class, w) in weight.iter().enumerate() {
                let (sx, sy) = (dx.average(class), dy.average(class));
                tv += w * sx.iter().zip(&sy).map(|(p, q)| (p - q).abs()).sum::<f64>() / 2.0;
            }
            worst = worst.max(tv);
            sum += tv;
            count += 1;
        }
    }
    Gap {
        ev,
        strategy: worst,
        strategy_mean: sum / count.max(1) as f64,
    }
}

/// The CPU's run-to-run spread of `solvers` (the largest [`gap`] of any pair) and the mean of those gaps.
pub fn spread(solvers: &[McSolver]) -> (Gap, Gap) {
    let (mut worst, mut mean, mut n) = (Gap::default(), Gap::default(), 0.0);
    for i in 0..solvers.len() {
        for j in i + 1..solvers.len() {
            let g = gap(&solvers[i], &solvers[j]);
            worst = Gap {
                ev: worst.ev.max(g.ev),
                strategy: worst.strategy.max(g.strategy),
                strategy_mean: worst.strategy_mean.max(g.strategy_mean),
            };
            mean = Gap {
                ev: mean.ev + g.ev,
                strategy: mean.strategy + g.strategy,
                strategy_mean: mean.strategy_mean + g.strategy_mean,
            };
            n += 1.0;
        }
    }
    let n = f64::max(n, 1.0);
    (
        worst,
        Gap {
            ev: mean.ev / n,
            strategy: mean.strategy / n,
            strategy_mean: mean.strategy_mean / n,
        },
    )
}
