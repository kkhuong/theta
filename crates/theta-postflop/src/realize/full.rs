//! The solve of a leaf-net record (`theta datagen`): the label solve's loop (`solve_built`, one copy) with everything kept that a
//! reader could ask for later without solving again: each hand's EV, check-down, best response and EV halfway, every decision
//! before the next card, and what the solver really ran with. The game comes built: nothing of a spot is set up here.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::{solve_built, Clock, FlopDevice, FlopTrace, Kept, PotWorth, CHECK_EVERY, SMALL};
use crate::kernel::CfrVariant;
use crate::solver::{BuildOptions, Game, Target};
use serde::{Deserialize, Serialize};

/// A way to build a game in the storage a device needs.
pub type Build<'a> = &'a dyn Fn(BuildOptions) -> Result<Game, Error>;

/// What [`solve_full`] solves: a flop, turn or river of two players, out of position first, paid and without the folded
/// players' cards as the builder made it.
#[derive(Clone)]
pub struct FullAsk<'a> {
    pub device: FlopDevice,
    pub build: Build<'a>,
    /// The same spot with nobody able to bet.
    pub checkdown: Build<'a>,
    /// The fingerprint of the built game with its list (`save::fingerprint_of`).
    pub fingerprint: &'a dyn Fn(&Game) -> String,
    pub pot: f64,
    /// By player: what the player has with the pot lost and with it won, no more chips put in, in what the ends pay. None: chips.
    pub worth: Option<[[f64; 2]; 2]>,
    /// "none", or how the folded players' cards are counted (the game does not say).
    pub bunching: String,
    pub target: Target,
    pub max_iterations: u32,
    /// Iterations between exploitability checks.
    pub check_every: u32,
    pub variant: CfrVariant,
}

/// What the solve ran with, read from the solved game and never from what was asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SolvedWith {
    /// The CFR variant's name ("dcfr") and the exponent its averages are weighted by (`t^averaging`).
    pub algorithm: String,
    pub averaging: u32,
    /// "16-bit" or "f32", and how 16-bit rows round ("none" for f32).
    pub storage: String,
    pub rounding: String,
    /// Whether the tree leaves suits out as twins of others, and river cards as twins of others (dead-card rivers).
    pub suits_reduced: bool,
    pub rivers_merged: bool,
    /// The folded players' cards: "none", or the method their weights were made with.
    pub bunching: String,
}

impl SolvedWith {
    pub(crate) fn of(g: &Game) -> SolvedWith {
        let packed = g.is_compressed();
        SolvedWith {
            algorithm: g.kernel_options().variant.name().into(),
            // (DCFR+ has its own weight, `CfrVariant::step`; `averaging` speaks of plain DCFR's.)
            averaging: if g.kernel_options().variant == CfrVariant::DcfrPlus { 4 } else { g.averaging() as u32 },
            storage: if packed { "16-bit" } else { "f32" }.into(),
            rounding: if packed { crate::tree::rounding_name() } else { "none" }.into(),
            suits_reduced: g.is_isomorphic(),
            rivers_merged: g.has_dead_rivers(),
            bunching: "none".into(),
        }
    }
}

/// One decision before the next card. Strategies and EVs are action-major (actions x the player's hands, in the order of
/// `FlopFull::combos`); action EVs are in the units of `FlopFull::ev`, NaN for a hand that no opponent hand meets there.
#[derive(Clone, Debug)]
pub struct StreetNode {
    /// The actions that lead here, joined by ':' (theta-postflop's tokens; "" at the start of the spot).
    pub line: String,
    pub player: usize,
    pub actions: Vec<String>,
    pub strategy: Vec<f32>,
    pub action_ev: Vec<f64>,
}

/// Everything a leaf-net record keeps of one solve: per hand, not aggregated. Per player (0 out of position), the hands are
/// the solver's in `combos` (theta-cards combo indexes). EVs, check-down EVs, best-response values and the EVs halfway are in
/// chips; under a tournament payoff in chips of a pot-sized swing (`(x - lose[p]) * pot / swing[p]` of the prize value `x`), so
/// `prize = v * swing / pot + lose`.
#[derive(Clone, Debug)]
pub struct FlopFull {
    pub device: FlopDevice,
    pub gpu_refused: Option<String>,
    /// GPU solves: the terminal sums the kernel used, "split" (double-float) or "f32". None on the CPU.
    pub gpu_sums: Option<&'static str>,
    pub with: SolvedWith,
    /// The game as it was built (`save::fingerprint_of`).
    pub fingerprint: String,
    pub combos: Vec<Vec<usize>>,
    pub ev: Vec<Vec<f64>>,
    pub checkdown: Vec<Vec<f64>>,
    /// Best response against the others' average strategies, per hand: at least `ev`.
    pub br: Vec<Vec<f64>>,
    /// The EVs at the check nearest half the iterations (`snap_iteration`): a noise estimate.
    pub snap: Vec<Vec<f64>>,
    pub snap_iteration: u32,
    /// Under a tournament payoff: the chip EV of the solved strategies per hand (None for chips).
    pub chip_ev: Option<Vec<Vec<f64>>>,
    /// Range totals per deal of the solved and the check-down game, mapped as the EVs.
    pub ev_total: Vec<f64>,
    pub checkdown_total: Vec<f64>,
    /// What the solve stops on, in the units of the EVs: 2-way chips the mean of the two best-response gains or the larger, by
    /// [`FullAsk::target`]; under a tournament payoff, or with three or more players, the largest gain. Each player's own gain, and every check's
    /// (iteration, exploitability).
    pub exploitability: f64,
    pub gains: Vec<f64>,
    pub curve: Vec<(u32, f64)>,
    pub iterations: u32,
    pub converged: bool,
    /// Prize value when losing the pot and what winning it adds, per player (chips: 0 and the pot).
    pub lose: Vec<f64>,
    pub swing: Vec<f64>,
    /// Every decision before the next card, parents first.
    pub nodes: Vec<StreetNode>,
    pub tree_bytes: usize,
}

/// Solves a record's spot; a spot the GPU refuses is solved on the CPU and says so.
pub fn solve_full(ask: &FullAsk) -> Result<FlopFull, Error> {
    match solve(ask) {
        Err(why) if ask.device == FlopDevice::Gpu => {
            let mut out = solve(&FullAsk { device: FlopDevice::Cpu, ..ask.clone() })?;
            out.gpu_refused = Some(why.to_string());
            Ok(out)
        }
        done => done,
    }
}

fn solve(a: &FullAsk) -> Result<FlopFull, Error> {
    let worth = a.worth.map(|w| w.map(|[lose, win]| PotWorth { base: 0.0, lose, swing: win - lose }));
    worth_something(a.worth.iter().flatten())?;
    let mut trace = FlopTrace { snapshots: true, ..Default::default() };
    let mut kept = Kept { check_every: if a.check_every == 0 { CHECK_EVERY } else { a.check_every }, games: None, gpu_sums: None };
    let clock = Clock(Some(theta_runtime::os::process_cpu_seconds()));
    // The GPU keeps f32 rows.
    let mut game = (a.build)(BuildOptions { compressed: a.device == FlopDevice::Cpu, ..SMALL })?;
    let fingerprint = (a.fingerprint)(&game);
    game.set_fast_isomorphism(true);
    game.set_cfr_variant(a.variant);
    let evs = solve_built(game, &|| (a.checkdown)(SMALL), worth, a.pot, a.target, a.max_iterations, Some(&mut trace), clock, a.device, Some(&mut kept))?;
    let Some((mut game, check)) = kept.games else { return Err("the solve kept no game".into()) };
    let (lose, swing) = worth.map_or(([0.0; 2], [a.pot; 2]), |w| (w.map(|x| x.base + x.lose), w.map(|x| x.swing)));
    // A value of `g` less its payoff table's zero, in chips of a pot-sized swing (as the label solve gives them).
    let in_chips = |g: &Game, p: usize, x: f64| match worth {
        Some(w) => (x - (w[p].lose - (g.payoff_zero(p) - w[p].base))) * (a.pot / w[p].swing),
        None => x,
    };
    let half = trace.at.iter().min_by_key(|(it, ..)| (2 * *it as i64 - evs.iterations as i64).abs()).ok_or("no iterations (max_iterations 0)")?;
    let col = |h: &[Vec<(usize, f64, f64)>; 2], f: fn(&(usize, f64, f64)) -> f64| h.iter().map(|v| v.iter().map(f).collect()).collect::<Vec<Vec<f64>>>();
    let br = (0..2).map(|p| game.hand_br_values_from_zero(p).into_iter().map(|x| in_chips(&game, p, x)).collect()).collect();
    let gains = match worth {
        Some(_) => trace.gaps.to_vec(),
        None => game.exploitability_per_player().to_vec(),
    };
    let mut nodes = Vec::new();
    street_nodes(&game, "r:0", &|p, x| in_chips(&game, p, x), &mut nodes)?;
    let with = SolvedWith { bunching: a.bunching.clone(), ..SolvedWith::of(&game) };
    Ok(FlopFull {
        device: a.device,
        gpu_refused: None,
        gpu_sums: kept.gpu_sums,
        with,
        fingerprint,
        combos: evs.hands.iter().map(|v| v.iter().map(|h| h.0).collect()).collect(),
        ev: col(&evs.hands, |h| h.1),
        checkdown: col(&evs.hands, |h| h.2),
        br,
        snap: col(&half.2.hands, |h| h.1),
        snap_iteration: half.0,
        ev_total: (0..2).map(|p| in_chips(&game, p, game.ev_from_zero(p))).collect(),
        checkdown_total: (0..2).map(|p| in_chips(&check, p, check.ev_from_zero(p))).collect(),
        exploitability: evs.held,
        gains,
        curve: trace.at.iter().map(|x| (x.0, x.1)).collect(),
        iterations: evs.iterations,
        // The loop compares in other units: the last bit is not a miss.
        converged: evs.held <= a.target.pct / 100.0 * a.pot * (1.0 + 1e-12),
        lose: lose.to_vec(),
        swing: swing.to_vec(),
        nodes,
        tree_bytes: trace.memory,
        // Last: it takes the payoffs off the game.
        chip_ev: worth.map(|_| (0..2).map(|p| game.hand_chip_evs_fast(p)).collect()),
    })
}

/// Winning the pot against losing it, both whole ([losing, winning]): the least share of what the player has that the difference
/// must be. Under it the difference of two doubles has too few digits for labels in its units.
pub const MIN_WORTH_OF_WHOLE: f64 = 1e-9;

/// An error, for a poker player, where the pot adds less than [`MIN_WORTH_OF_WHOLE`] to what a player has.
pub(crate) fn worth_something<'a>(worth: impl Iterator<Item = &'a [f64; 2]>) -> Result<(), Error> {
    for (p, [lose, win]) in worth.enumerate() {
        let swing = win - lose;
        if !(swing > MIN_WORTH_OF_WHOLE * lose.abs().max(win.abs()) && swing.is_finite()) {
            return Err(err!("winning this pot is worth practically nothing in prize money to player {p} ({lose} with it lost, {win} with it won): there is no strategy to solve"));
        }
    }
    Ok(())
}

/// Every decision from `path` on down to the next card.
fn street_nodes(game: &Game, path: &str, units: &dyn Fn(usize, f64) -> f64, out: &mut Vec<StreetNode>) -> Result<(), Error> {
    if !matches!(game.walk_path(path)?.node, crate::Node::Action(_)) {
        return Ok(());
    }
    let (player, strategy) = game.strategy_at(path)?;
    let actions = game.children_at(path)?;
    let children: Vec<String> = actions.iter().map(|a| format!("{path}:{a}")).collect();
    let mut action_ev = Vec::with_capacity(strategy.len());
    for c in &children {
        action_ev.extend(game.node_hand_evs_from_zero(c, player)?.into_iter().map(|x| units(player, x)));
    }
    let line = path.strip_prefix("r:0").unwrap_or(path).trim_start_matches(':').to_string();
    out.push(StreetNode { line, player, actions, strategy, action_ev });
    children.iter().try_for_each(|c| street_nodes(game, c, units, out))
}

#[cfg(test)]
mod tests {
    use super::super::{flop_spot, solve_flop_evs_on, FlopBets, FlopIcm, FlopPayoff, FlopRake};
    use super::*;
    use crate::range::Range;

    fn bets() -> FlopBets {
        FlopBets { flop: vec![50.0], turn: vec![66.0], river: vec![75.0], raise: vec![60.0], donk: vec![], allin: true, cap: 2, min_bet: None }
    }

    /// A small spot of these tests, built as the label solves build theirs.
    #[derive(Clone, Copy)]
    struct Spot<'a> {
        board: &'a str,
        pot: f64,
        eff: f64,
        bets: &'a FlopBets,
        ranges: [&'a [f32]; 2],
        icm: Option<&'a FlopIcm>,
        rake: Option<FlopRake>,
        bunching: Option<&'a crate::bunching::Bunching>,
        variant: CfrVariant,
    }

    impl Default for Spot<'_> {
        fn default() -> Self {
            static NONE: std::sync::OnceLock<FlopBets> = std::sync::OnceLock::new();
            Spot { board: "", pot: 0.0, eff: 0.0, bets: NONE.get_or_init(bets), ranges: [&[]; 2], icm: None, rake: None, bunching: None, variant: CfrVariant::Dcfr }
        }
    }

    impl Spot<'_> {
        fn solve(&self, target: impl Into<Target>, max_iterations: u32) -> Result<FlopFull, Error> {
            let game = |bets: Option<&FlopBets>, o: BuildOptions| {
                let ranges = self.ranges.map(|r| Range(r.to_vec()));
                let mut g = flop_spot(self.board, self.pot, self.eff, bets, ranges, self.rake)?.game(o, None)?;
                if let Some(i) = self.icm {
                    g.set_icm(i.behind, &i.others, &i.payouts)?;
                }
                if let Some(b) = self.bunching {
                    g.set_bunching(b)?;
                }
                Ok(g)
            };
            let worth = self.icm.map(|i| i.worth(self.pot)).transpose()?.map(|w| w.map(|w| [w.base + w.lose, w.base + w.lose + w.swing]));
            solve_full(&FullAsk {
                device: FlopDevice::Cpu,
                build: &|o| game(Some(self.bets), o),
                checkdown: &|o| game(None, o),
                fingerprint: &|_| String::new(),
                pot: self.pot,
                worth,
                bunching: self.bunching.map_or("none".into(), |b| format!("{:?}", b.method()).to_lowercase()),
                target: target.into(),
                max_iterations,
                check_every: super::super::CHECK_EVERY,
                variant: self.variant,
            })
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "solves")]
    fn a_record_solve_takes_any_street_payoff_rake_and_folded_players() {
        let r = |s: &str| Range::parse(s).unwrap().0;
        let (a, b) = (r("AA,KK,QQ,AK,KQ,87s"), r("JJ,TT,99,AQ,KJs,65s"));
        let (pot, eff) = (10.0, 20.0);
        let bets = bets();
        let spot = |board| Spot { board, pot, eff, bets: &bets, ranges: [&a, &b], ..Spot::default() };
        let run = |s: Spot| s.solve(0.5, 200).unwrap();
        for board in ["Ks7d2c", "Ks7d2c9h", "Ks7d2c9h4s"] {
            let f = run(spot(board));
            let lines: Vec<&str> = f.nodes.iter().map(|n| n.line.as_str()).collect();
            assert_eq!(lines[0], "", "{board}");
            for n in &f.nodes {
                let hands = f.combos[n.player].len();
                assert_eq!((n.strategy.len(), n.action_ev.len()), (n.actions.len() * hands, n.actions.len() * hands), "{board} {}", n.line);
                // The parent is there, and every bet or check of the other player that leaves a decision has one.
                assert!(n.line.is_empty() || lines.contains(&n.line.rsplit_once(':').map_or("", |x| x.0)), "{board} {}", n.line);
            }
            for x in f.nodes[0].actions.iter().filter(|x| *x != "f") {
                assert!(lines.contains(&x.as_str()), "{board}: no reply to {x} in {lines:?}");
            }
            assert!(lines.iter().any(|l| l.starts_with("c:b")), "{board}: {lines:?}");
            assert!((f.ev_total[0] + f.ev_total[1] - pot).abs() < 1e-3 * pot, "{board}: {:?}", f.ev_total);
            assert_eq!((f.with.algorithm.as_str(), f.with.averaging, f.with.storage.as_str(), f.with.bunching.as_str()), ("dcfr", 2, "16-bit", "none"));
        }
        // Rake: out of every pot, so the values add up to less.
        let raked = run(Spot { rake: Some(FlopRake { fraction: 0.05, cap: 0.3 }), ..spot("Ks7d2c9h4s") });
        assert!((raked.ev_total[0] + raked.ev_total[1] - (pot - 0.3)).abs() < 1e-3 * pot, "{:?}", raked.ev_total);
        // Folded players, another averaging weight, DCFR+: named by the game.
        let folded = vec![Range::parse("22+,A2+").unwrap(); 2];
        let cards = crate::cards::parse_board("Ks7d2c9h").unwrap();
        let bunching = crate::bunching::Bunching::new(&folded, &cards, crate::bunching::BunchingMethod::Marginal).unwrap();
        let plain = run(spot("Ks7d2c9h"));
        assert!(plain.with.rivers_merged, "a turn with cards nobody holds");
        let z = run(Spot { bunching: Some(&bunching), variant: crate::kernel::CfrVariant::DcfrG4, ..spot("Ks7d2c9h") });
        assert_eq!((z.with.averaging, z.with.bunching.as_str()), (4, "marginal"));
        let plus = run(Spot { variant: crate::kernel::CfrVariant::DcfrPlus, ..spot("Ks7d2c9h") });
        assert_eq!((plus.with.algorithm.as_str(), plus.with.averaging), ("dcfr+", 4));
        assert!((plus.ev_total[0] - plain.ev_total[0]).abs() < 0.01 * pot, "{:?} {:?}", plus.ev_total, plain.ev_total);
        assert!((z.checkdown_total[0] - plain.checkdown_total[0]).abs() > 1e-4 * pot, "the folded aces change nothing: {:?} {:?}", z.checkdown_total, plain.checkdown_total);
    }

    /// A leaf-net record's solve (`solve_full`) is the label solve (`solve_flop_evs_on`) with more kept: the same EVs,
    /// check-downs, iterations and exploitability, to the bit for chips, and within the rounding of the pot's worth for tournaments with either player covering, a
    /// field of 180, and a big stack almost sure of a satellite seat (the pot worth under a millionth of what it holds). The
    /// rest is in the units of `ev`: best responses not below it, their weighted gain the player's exploitability, the root's
    /// action EVs averaging to it.
    #[test]
    #[cfg_attr(miri, ignore = "flop solves")]
    fn a_record_solve_is_the_label_solve() {
        let ranges = Range::parse("AA,JJ,88,AK,KQ,JT,87s").unwrap().0;
        let (pot, eff) = (6.0, 20.0);
        let field = |n: usize| -> Vec<f64> { (0..n - 2).map(|k| 10.0 + (k * 53 % 60) as f64).collect() };
        let ladder: Vec<f64> = (0..27).map(|k| 1.0 / (k + 3) as f64).collect();
        let t = |behind: [f64; 2], n: usize, payouts: &[f64]| Some(FlopIcm { behind, others: field(n), payouts: payouts.to_vec() });
        let cases = [
            ("chips", None),
            ("4 left, in position covers", t([20.0, 45.0], 4, &[0.5, 0.3, 0.2])),
            ("4 left, out of position covers", t([45.0, 20.0], 4, &[0.5, 0.3, 0.2])),
            ("180 left, 27 paid", t([20.0, 32.0], 180, &ladder)),
            ("satellite, out of position safe", t([400.0, 20.0], 150, &[1.0; 100])),
            ("satellite, in position safe", t([20.0, 400.0], 150, &[1.0; 100])),
        ];
        for (what, icm) in &cases {
            let payoff = icm.as_ref().map_or(FlopPayoff::Chips, FlopPayoff::Icm);
            let a = solve_flop_evs_on(FlopDevice::Cpu, "9c9d9h", pot, eff, &bets(), [&ranges, &ranges], 1.0, 20, payoff).unwrap().evs;
            let f = Spot { board: "9c9d9h", pot, eff, bets: &bets(), ranges: [&ranges, &ranges], icm: icm.as_ref(), ..Spot::default() }.solve(1.0, 20).unwrap();
            let same = |x: f64, y: f64| if icm.is_none() { x.to_bits() == y.to_bits() } else { (x - y).abs() < 1e-6 * pot };
            assert!(a.iterations == f.iterations && same(a.held, f.exploitability), "{what}: {} vs {}", a.held, f.exploitability);
            assert!(f.tree_bytes > 0, "{what}");
            for p in 0..2 {
                assert_eq!(a.hands[p].len(), f.combos[p].len());
                for (k, h) in a.hands[p].iter().enumerate() {
                    assert!(h.0 == f.combos[p][k] && same(h.1, f.ev[p][k]) && same(h.2, f.checkdown[p][k]), "{what}: player {p}: {h:?} vs {} {}", f.ev[p][k], f.checkdown[p][k]);
                    assert!(f.br[p][k] > f.ev[p][k] - 1e-3 * pot, "{what}: player {p}: best response {} below {}", f.br[p][k], f.ev[p][k]);
                }
                assert!((f.ev_total[p] - f.checkdown_total[p]).abs() < pot + eff, "{what}: totals {:?} {:?}", f.ev_total, f.checkdown_total);
            }
            let worst = f.gains[0].max(f.gains[1]);
            if icm.is_some() {
                assert!((worst - f.exploitability).abs() < 1e-6 * pot, "{what}: {worst} vs {}", f.exploitability);
            }
            let n = f.combos[0].len();
            for h in 0..n {
                let sum: f64 = (0..f.nodes[0].actions.len()).map(|k| f.nodes[0].strategy[k * n + h] as f64 * f.nodes[0].action_ev[k * n + h]).sum();
                assert!((sum - f.ev[0][h]).abs() < 1e-3 * pot, "{what}: the root's action EVs give {sum}, the EV is {}", f.ev[0][h]);
            }
        }
        // A pot worth nothing makes no record either.
        let flat = FlopIcm { behind: [20.0, 30.0], others: vec![9.0; 40], payouts: vec![1.0; 42] };
        let e = Spot { board: "9c9d9h", pot, eff, bets: &bets(), ranges: [&ranges, &ranges], icm: Some(&flat), ..Spot::default() }.solve(1.0, 20).unwrap_err();
        assert!(e.to_string().contains("practically nothing"), "{e}");
    }

    /// Leaf-net records (`solve_full`): the root action EVs are in the units of `ev`, so for every out of
    /// position hand the strategy-weighted action EVs give its EV, under chips and under ICM (they were chip EVs:
    /// under ICM the sum missed `ev` by the ICM tax).
    #[test]
    #[cfg_attr(miri, ignore = "a flop solve")]
    fn root_action_evs_are_in_the_units_of_ev() {
        let ranges: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else if i % 7 == 1 { 0.5 } else { 0.0 }).collect();
        let icm = FlopIcm { behind: [20.0, 30.0], others: vec![25.0, 12.0], payouts: vec![0.5, 0.3, 0.2] };
        let (pot, eff) = (6.0, 20.0);
        for icm in [None, Some(&icm)] {
            let f = Spot { board: "Kh7d2c", pot, eff, bets: &bets(), ranges: [&ranges, &ranges], icm, ..Spot::default() }.solve(0.0, 8).unwrap();
            let n = f.combos[0].len();
            let a = f.nodes[0].actions.len();
            assert!(a >= 2 && f.nodes[0].strategy.len() == a * n && f.nodes[0].action_ev.len() == a * n);
            let mut worst = 0.0f64;
            for h in 0..n {
                let sum: f64 = (0..a).map(|k| f.nodes[0].strategy[k * n + h] as f64 * f.nodes[0].action_ev[k * n + h]).sum();
                worst = worst.max((sum - f.ev[0][h]).abs());
            }
            assert!(worst < 1e-3 * pot, "{icm:?}: strategy x action EVs miss ev by {worst}");
        }
    }
}
