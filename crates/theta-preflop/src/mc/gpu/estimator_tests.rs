//! The kernel's sampling against the CPU engine's own walk, on frozen regrets: both are samples of the same estimator, so
//! every mean of what a deal teaches must agree. The strategies do not move, so there is no batch staleness and no
//! run-to-run spread of whole solves in the way, and the test says how small a bias it sees.

use super::*;
use crate::mc_gpu::{accuracy, reference::Reference};

/// Mean and variance of many quantities, each summed over deals.
#[derive(Clone)]
struct Moments {
    deals: f64,
    sum: Vec<f64>,
    square: Vec<f64>,
}

impl Moments {
    fn new(len: usize) -> Moments {
        Moments {
            deals: 0.0,
            sum: vec![0.0; len],
            square: vec![0.0; len],
        }
    }

    fn add(&mut self, at: usize, x: f64) {
        self.sum[at] += x;
        self.square[at] += x * x;
    }

    fn mean_and_error(&self, at: usize) -> (f64, f64) {
        let mean = self.sum[at] / self.deals;
        (
            mean,
            (self.square[at] / self.deals - mean * mean).max(0.0) / self.deals,
        )
    }
}

/// Groups of hand classes (by class number), and one more of all of them: rare decisions show an error there first.
const GROUPS: usize = 7;

/// The quantities of one deal: per seat its EV; per decision, group of hand classes and action, what the update adds to
/// the regret (`ev_a - ev`), the strategy's weight, and that there was an update.
struct Layout {
    seats: usize,
    amax: usize,
}

impl Layout {
    fn len(&self, nodes: usize) -> usize {
        self.seats + nodes * GROUPS * (2 * self.amax + 1)
    }

    fn at(&self, node: usize, group: usize) -> usize {
        self.seats + (node * GROUPS + group) * (2 * self.amax + 1)
    }

    fn update(&self, m: &mut Moments, node: usize, class: usize, strategy: &[f64], gains: &[f64]) {
        for group in [class * (GROUPS - 1) / g::CLASSES, GROUPS - 1] {
            let at = self.at(node, group);
            m.add(at, 1.0);
            for (a, (p, gain)) in strategy.iter().zip(gains).enumerate() {
                m.add(at + 1 + a, *p);
                m.add(at + 1 + self.amax + a, *gain);
            }
        }
    }
}

/// What an update of a decision with a frequency target changes beside its rows.
fn target_cells(t: &Target) -> impl Iterator<Item = &Cell> {
    [&t.low, &t.high]
        .into_iter()
        .chain(&t.edge)
        .chain(&t.edge_played)
}

/// `deals` of the CPU engine's walk, each on the same regrets: what a deal changed is read off its row and put back.
fn cpu_moments(s: &McSolver, layout: &Layout, deals: u64, seed: u64) -> Moments {
    let players = s.setup.players();
    let rng = Rng::for_worker(seed, 0);
    let runouts = s.runouts_for(&rng);
    let mut worker = Worker {
        rng,
        shared: false,
        buffer: vec![0.0; 1024],
        hands: vec![0; players],
        runouts,
        spare: None,
    };
    let mut m = Moments::new(layout.len(s.nodes.len()));
    type Frozen<'a> = (usize, &'a Decision, u64, f64, Vec<f64>, Vec<f64>);
    // The edges of a frequency target (and the spread of values that moves them) change with an update too.
    let decisions: Vec<Frozen> = s
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.decision().map(|d| (i, d)))
        .map(|(i, d)| {
            let kept = d.store.data.iter().map(Cell::get).collect();
            let edges = d
                .store
                .target
                .iter()
                .flat_map(target_cells)
                .map(Cell::get)
                .collect();
            (i, d, d.visits(), d.store.data[0].get(), kept, edges)
        })
        .collect();
    let index = WalkIndex::new(&s.nodes);
    for _ in 0..deals {
        let mut sums = vec![0.0; players];
        s.iterate(index.as_ref(), &mut worker, &mut sums);
        for (seat, ev) in sums.iter().enumerate() {
            m.add(seat, *ev);
        }
        for (node, d, visits, count, kept, edges) in &decisions {
            if d.visits() == *visits {
                continue;
            }
            assert_eq!(
                d.visits(),
                visits + 1,
                "a decision updated twice by one deal"
            );
            let class = combos().class[worker.hands[d.actor]] as usize;
            let n = d.store.actions;
            let row = d.store.regrets(class);
            let change = |at: usize| d.store.data[at].get() - kept[at];
            // The weight beside the regrets grows by the update's time (with a frequency target by one: only the sums know the time).
            let weight = change(row + n);
            let gains: Vec<f64> = (0..n).map(|a| change(row + a) / weight).collect();
            let time: f64 = (0..n).map(|a| change(row + n + 1 + a)).sum();
            let strategy: Vec<f64> = (0..n).map(|a| change(row + n + 1 + a) / time).collect();
            layout.update(&mut m, *node, class, &strategy, &gains);
            let cells = row..row + 2 * n + 1;
            for (cell, value) in d.store.data[cells.clone()].iter().zip(&kept[cells]) {
                cell.set(*value);
            }
            if let Some(t) = &d.store.target {
                target_cells(t).zip(edges).for_each(|(c, v)| c.set(*v));
                for a in 0..n {
                    d.store.data[1 + a].set(kept[1 + a]);
                }
            }
            d.store.data[0].set(*count);
            d.store.visits.store(*visits, Ordering::Relaxed);
        }
    }
    m.deals = deals as f64;
    m
}

/// The same of the kernel's twin (every device's log is the twin's to the bit).
fn twin_moments(plan: &Plan, snap: &Snapshot, layout: &Layout, deals: u64, seed: u64) -> Moments {
    let mut m = Moments::new(layout.len(plan.node_count()));
    let mut keys = Rng::for_worker(seed, 1);
    let batch = 16_384u32;
    for _ in 0..deals.div_ceil(u64::from(batch)) {
        let key = keys.next_long();
        let launch = Launch {
            key: [key as u32, (key >> 32) as u32],
            deals: batch,
            capacity: batch * plan.decisions() as u32,
        };
        let out = Reference.run(plan, snap, &launch).unwrap();
        g::check_out(plan, snap, batch, &out).unwrap();
        for evs in out.ev.chunks(plan.seats) {
            for (seat, ev) in evs.iter().enumerate() {
                m.add(seat, f64::from(*ev));
            }
        }
        for e in out.entries.chunks(plan.stride()) {
            let node = e[0] as usize;
            let n = (plan.nodes[node * g::NODE_STRIDE + 1] & 0xFF) as usize;
            let word = |at: usize| f64::from(f32::from_bits(e[at]));
            let total: f64 = (0..n).map(|a| word(3 + a)).sum();
            let strategy: Vec<f64> = (0..n).map(|a| word(3 + a) / total).collect();
            let values: Vec<f64> = (0..n).map(|a| word(3 + plan.amax + a)).collect();
            let ev: f64 = strategy.iter().zip(&values).map(|(p, v)| p * v).sum();
            let gains: Vec<f64> = values.iter().map(|v| v - ev).collect();
            layout.update(&mut m, node, (e[2] & 0xFFFF) as usize, &strategy, &gains);
        }
        m.deals += f64::from(batch);
    }
    m
}

/// What [`compare`] found.
#[derive(Debug)]
struct Distance {
    /// The largest difference of two means, in standard errors of the difference.
    worst: f64,
    /// Quantities compared.
    count: usize,
    /// The bias of a seat's EV that this many deals show with 90 % power at [`BAR`], relative to the largest EV.
    seen: f64,
}

fn compare(a: &Moments, b: &Moments, layout: &Layout) -> Distance {
    let (mut worst, mut count, mut seen, mut scale) = (0.0f64, 0, 0.0f64, 0.0f64);
    let width = 2 * layout.amax + 1;
    for at in 0..a.sum.len() {
        // Updates of a rare group are too few to be normal.
        let row = at
            .checked_sub(layout.seats)
            .map(|i| layout.seats + i / width * width);
        if row.is_some_and(|r| a.sum[r].min(b.sum[r]) < 200.0) {
            continue;
        }
        let ((x, vx), (y, vy)) = (a.mean_and_error(at), b.mean_and_error(at));
        let error = (vx + vy).sqrt();
        // The same in every deal, up to the f32 the kernel works in.
        if error <= 1e-6 * x.abs().max(y.abs()) {
            continue;
        }
        if at < layout.seats {
            seen = seen.max((BAR + 1.28) * error);
            scale = scale.max(x.abs());
        }
        count += 1;
        worst = worst.max((x - y).abs() / error);
    }
    Distance {
        worst,
        count,
        seen: seen / scale,
    }
}

/// Standard errors allowed: with the 24,000 quantities of all spots, chance alone passes it in at most about one run
/// of the test in seventy (the seeds are fixed, so it either always passes or never does).
const BAR: f64 = 5.0;

/// On every spot of the kernels' tests, after enough deals to make the strategies real, and on the raise
/// trees also before any deal: without regrets every line is played, so the deep decisions are reached often and a fold
/// beside a free check, which must never be played, would show.
/// `THETA_MC_GPU_DEALS`: deals per side (default 393,216).
#[test]
fn the_kernel_samples_what_the_cpu_samples() {
    use rayon::prelude::*;
    let deals = std::env::var("THETA_MC_GPU_DEALS").map_or(393_216, |v| v.parse().unwrap());
    let mut cases: Vec<(usize, bool)> = (0..accuracy::kernel_spots().len())
        .map(|i| (i, false))
        .collect();
    let raise = |i: &usize| accuracy::kernel_spots()[*i].name.contains("raise");
    cases.extend((0..cases.len()).filter(raise).map(|i| (i, true)));
    let all: Vec<(String, Distance)> = cases
        .into_par_iter()
        .map(|(i, fresh)| {
            let spot = &accuracy::kernel_spots()[i];
            let mut s = spot.solver(1, 8);
            if !fresh {
                s.run_parallel(100_000, 1, 3);
            }
            for d in s.nodes.iter().filter_map(Node::decision) {
                d.store.data[0].set(d.visits() as f64);
            }
            let plan = s.gpu_plan().unwrap();
            let snap = s.gpu_snapshot(&plan);
            let layout = Layout {
                seats: plan.seats,
                amax: plan.amax,
            };
            let cpu = cpu_moments(&s, &layout, deals, 21);
            let twin = twin_moments(&plan, &snap, &layout, deals, 22);
            let name = format!("{}{}", spot.name, if fresh { ", no deals yet" } else { "" });
            (name, compare(&cpu, &twin, &layout))
        })
        .collect();
    for (name, d) in &all {
        eprintln!(
            "{name}: {} quantities, worst {:.2} standard errors; an EV bias of {:.1e} would show",
            d.count, d.worst, d.seen
        );
    }
    for (name, d) in &all {
        assert!(d.count > 50, "{name}: {d:?}");
        assert!(d.worst <= BAR, "{name}: {d:?}");
    }
}

/// The comparison sees a wrong walk: other sampling modes, whose updates come from other parts of the tree, and a
/// showdown that swaps two seats.
#[test]
fn the_comparison_sees_a_wrong_kernel() {
    let mut s = accuracy::spots(true)[2].solver(1, 8);
    s.run_parallel(100_000, 1, 3);
    let plan = s.gpu_plan().unwrap();
    let snap = s.gpu_snapshot(&plan);
    let layout = Layout {
        seats: plan.seats,
        amax: plan.amax,
    };
    let right = twin_moments(&plan, &snap, &layout, 131_072, 5);
    let far = |plan: &Plan| {
        compare(
            &right,
            &twin_moments(plan, &snap, &layout, 131_072, 6),
            &layout,
        )
        .worst
    };
    assert!(far(&plan) <= BAR);
    let mut explore = plan.clone();
    explore.sampling = g::EXPLORE;
    assert!(far(&explore) > 2.0 * BAR, "no pruning");
    let mut swapped = plan.clone();
    let end = (0..plan.node_count())
        .find(|&i| {
            plan.nodes[i * g::NODE_STRIDE] & 0xFF == g::END
                && plan.nodes[i * g::NODE_STRIDE + 1] == 2
        })
        .unwrap();
    let at = plan.nodes[end * g::NODE_STRIDE + 2] as usize;
    swapped.ends.swap(at + 2, at + 3);
    assert!(far(&swapped) > BAR, "two seats swapped at one showdown");
}
