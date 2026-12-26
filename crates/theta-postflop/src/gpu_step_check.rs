//! Tests: one iteration of a GPU kernel against the CPU's from the same state, regrets row by row (every kernel; taken from
//! `gpu_cubecl::tests::solves::steps_agree` of theta-cuda-bunching-low-memory, 2026-12-24). It shows what a whole trajectory cannot. Where
//! two actions are worth exactly the same, the last bit decides whether a hand mixes them or plays one, and the trajectories part for
//! good: on CUDA, whose multiply-adds are fused (results/cuda_bunching_2026-12-24), and on native Metal, where 144 of 77,600 rows keep about
//! 8e-6 (pot 100) on one of two tied actions (results/mac_no_wgsl_2026-12-24). From one state such a tie moves the regrets by a rounding step only.

use crate::solver::Game;
use crate::tree::Node;

/// Both take one iteration from the CPU's own state after each of `at` (ascending) iterations: every regret within `bar` of the
/// largest. `step` runs one iteration of the kernel under test on a game and writes it back. The second traverser of an iteration
/// already answers the first one's new strategy, so a tie of the first may move it: its rows are held to the bar only where the
/// first's strategies agree. Returns how many states had both traversers compared.
pub(crate) fn steps_agree(
    name: &str,
    game: impl Fn() -> Game,
    step: impl Fn(&mut Game),
    at: &[u32],
    bar: f32,
) -> usize {
    fn rows<'a>(n: &'a Node, p: usize, out: &mut Vec<(&'a [f32], usize)>) {
        match n {
            Node::Action(a) => {
                if a.player == p {
                    out.push((&a.regrets, a.actions.len()));
                }
                a.children.iter().for_each(|c| rows(c, p, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| rows(c, p, out)),
            _ => {}
        }
    }
    let mut both = 0;
    let mut cpu = game();
    let mut t = 0;
    for &n in at {
        while t < n {
            cpu.iterate();
            t += 1;
        }
        let mut g = game();
        (0..n).for_each(|_| g.iterate());
        step(&mut g);
        cpu.iterate();
        t += 1;
        let mut same_play = true;
        for p in 0..2 {
            let (mut a, mut b) = (vec![], vec![]);
            rows(&cpu.root, p, &mut a);
            rows(&g.root, p, &mut b);
            let scale = a
                .iter()
                .flat_map(|r| r.0)
                .fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(scale > 0.0 && a.len() == b.len(), "{name}: nothing to compare");
            let mut worst = 0.0f32;
            let mut flips = 0;
            for (x, y) in a.iter().zip(&b) {
                assert_eq!(x.0.len(), y.0.len(), "{name}: a row of another length");
                for (u, v) in x.0.iter().zip(y.0) {
                    // Not `max`: it would drop a NaN.
                    let d = (u - v).abs() / scale;
                    assert!(d.is_finite(), "{name}: iteration {} player {p}: regrets {u} and {v}", n + 1);
                    worst = worst.max(d);
                }
                let hands = x.0.len() / x.1;
                for h in 0..hands {
                    let sum = |r: &[f32]| (0..x.1).map(|k| r[k * hands + h].max(0.0)).sum::<f32>();
                    let (u, v) = (sum(x.0), sum(y.0));
                    let play = |r: &[f32], s: f32, k: usize| {
                        if s > 0.0 {
                            r[k * hands + h].max(0.0) / s
                        } else {
                            1.0 / x.1 as f32
                        }
                    };
                    flips += usize::from(
                        (0..x.1).any(|k| (play(x.0, u, k) - play(y.0, v, k)).abs() > 0.01),
                    );
                }
            }
            eprintln!(
                "step {name} it {n} player {p}: largest regret gap {worst:.1e} of the largest regret {scale:.0}, {flips} hands play otherwise"
            );
            if p == 0 || same_play {
                assert!(
                    worst < bar,
                    "{name}: iteration {} player {p}: regrets {worst} of the largest apart",
                    n + 1
                );
                both += p;
            }
            same_play &= flips == 0;
        }
    }
    both
}

/// What a solver carries from one iteration to the next (the count, the discounts, its rows): five iterations of one solver are five
/// solvers of one iteration each, bit for bit, so agreement step by step is agreement of the path (the review of
/// theta-cuda-bunching-low-memory, 45dd4f7b). `run` takes a game through a new solver of that many iterations and writes it back.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn one_solver_is_single_steps(
    name: &str,
    game: impl Fn() -> Game,
    run: impl Fn(&mut Game, u32),
) {
    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
            _ => {}
        }
    }
    let path = |steps: &[u32]| {
        let mut g = game();
        steps.iter().for_each(|&n| run(&mut g, n));
        let mut b = vec![];
        bits(&g.root, &mut b);
        b
    };
    let (whole, steps) = (path(&[5]), path(&[1; 5]));
    let other = whole.iter().zip(&steps).filter(|(a, b)| a != b).count();
    assert!(
        !whole.is_empty() && whole.len() == steps.len() && other == 0,
        "{name}: five iterations at once are not five of one: {other} of {} words differ",
        whole.len()
    );
}

/// The check itself, on any machine: the CPU against itself passes in every state, and a step whose regrets are 0.01 % off fails.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn game() -> Game {
        let mut cfg = TreeConfig {
            board: parse_board("Ks 7d 2c 5h 9s").unwrap(),
            pot: 100.0,
            eff_stack: 150.0,
            cap: 2,
            ..Default::default()
        };
        for p in 0..2 {
            cfg.sizes[p][2].bet = vec![50.0];
            cfg.sizes[p][2].allin = true;
        }
        let r = Range::parse("AA,KK,77,AK,KQ,QJ,T9s,A5s").unwrap();
        Game::new(cfg, [&r, &r]).unwrap()
    }

    #[test]
    fn the_cpu_agrees_with_itself() {
        let at = [0, 1, 4];
        assert_eq!(steps_agree("cpu", game, Game::iterate, &at, 1e-5), at.len());
        one_solver_is_single_steps("cpu", game, |g, n| (0..n).for_each(|_| g.iterate()));
    }

    #[test]
    #[should_panic(expected = "of the largest apart")]
    fn a_step_a_little_off_fails() {
        fn scale(n: &mut Node) {
            match n {
                Node::Action(a) => {
                    a.regrets.iter_mut().for_each(|x| *x *= 1.0001);
                    a.children.iter_mut().for_each(scale);
                }
                Node::Chance(c) => c.children_mut().iter_mut().for_each(scale),
                _ => {}
            }
        }
        let off = |g: &mut Game| {
            g.iterate();
            scale(&mut g.root);
        };
        steps_agree("off", game, off, &[0, 4], 1e-5);
    }
}
