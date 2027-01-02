//! One sampling of a hand in as many parts as its caller likes: what is dealt and how it is added up is the same in one part and in a
//! hundred. So a run that is watched, or can be stopped between two parts, gives the answer of one nobody looks at (on one thread bit for
//! bit; several threads share the regrets, and no two of their runs are alike).

use super::*;

/// A sampling of `total` deals over the whole tree that is under way.
pub struct Stretch {
    total: u64,
    dealt: u64,
    /// None: the hand's own generator, on the calling thread.
    threads: Option<usize>,
    seed: u64,
    /// Where the GPU's random numbers are; None before its first batch.
    pub(super) gpu: Option<gpu::Keys>,
    cpu: Option<OnCpu>,
}

/// The CPU's side of a stretch: its threads, and the EVs the hand had before them.
struct OnCpu {
    workers: Vec<Option<Dealing>>,
    /// The seed of the threads' generators ([`McSolver::run_seed`]).
    seed: u64,
    ev_before: Vec<f64>,
}

/// One thread's generators and scratch space, and the EVs of its deals.
struct Dealing {
    worker: Worker,
    sums: Vec<f64>,
}

impl Stretch {
    /// `total` deals on `threads` threads from `seed`, or (`threads` None) on one from the hand's own generator.
    pub fn new(total: u64, threads: Option<usize>, seed: u64) -> Stretch {
        Stretch {
            total,
            dealt: 0,
            threads,
            seed,
            gpu: None,
            cpu: None,
        }
    }

    /// The deals still to come.
    pub fn left(&self) -> u64 {
        self.total - self.dealt
    }

    pub(super) fn seed(&self) -> u64 {
        self.seed
    }

    pub(super) fn count(&mut self, deals: u64) {
        self.dealt += deals;
    }
}

impl McSolver {
    /// Runs `iterations` sampled deals on the calling thread. With the same
    /// generator state this reproduces HRC's sampling loop exactly.
    pub fn run(&mut self, iterations: u64) {
        self.deal_on_cpu(&mut Stretch::new(iterations, None, 0), iterations);
    }

    /// Runs `iterations` deals spread over `threads` threads that update the
    /// same regrets, as HRC does. Fast, but the result depends on how the
    /// threads interleave.
    ///
    /// The deals are handed out in batches of [`deal_batch`] from a shared
    /// counter, so fast cores (Apple silicon's performance cores) take more
    /// of them than slow ones instead of waiting for them. Each thread keeps
    /// its own generator (`Rng::for_worker(seed, t)`, `seed` from [`Self::run_seed`]: a later
    /// run on the same hand draws new numbers, a first one keeps its seed).
    pub fn run_parallel(&mut self, iterations: u64, threads: usize, seed: u64) {
        self.deal_on_cpu(
            &mut Stretch::new(iterations, Some(threads), seed),
            iterations,
        );
    }

    /// The next `deals` deals of `stretch` (no more than are left of it) on the CPU.
    pub(super) fn deal_on_cpu(&mut self, stretch: &mut Stretch, deals: u64) {
        let deals = deals.min(stretch.left());
        let (hands_own_generator, batch) = (stretch.threads.is_none(), deal_batch());
        self.prepare_runouts();
        self.remember_the_start();
        if stretch.cpu.is_none() {
            let threads = (stretch.threads.unwrap_or(1).max(1) as u64)
                .min(stretch.left().div_ceil(batch).max(1));
            stretch.cpu = Some(OnCpu {
                workers: (0..threads).map(|_| None).collect(),
                seed: self.run_seed(stretch.seed),
                ev_before: self.ev_sum.clone(),
            });
        }
        let cpu = stretch.cpu.as_mut().expect("set above");
        let (this, seed, shared) = (&*self, cpu.seed, cpu.workers.len() > 1);
        let index = WalkIndex::new(&this.nodes);
        let index = index.as_ref();
        let (next, before) = (AtomicU64::new(0), this.learnt_from());
        let times = this.times_to_remember(before, before + deals);
        // (A thread makes its own scratch space, so that no two write side by side in memory.)
        let work = |thread: usize, begun: Option<Dealing>| {
            let mut dealing = begun.unwrap_or_else(|| {
                let generator = if hands_own_generator {
                    this.rng.clone()
                } else {
                    Rng::for_worker(seed, thread as u64)
                };
                this.dealing(generator, shared)
            });
            loop {
                let start = next.fetch_add(batch, Ordering::Relaxed);
                if start >= deals {
                    return dealing;
                }
                // (After the very deal: so parts and batches change nothing.)
                let mut dealt = before + start;
                let end = before + (start + batch).min(deals);
                while dealt < end {
                    let time = times.iter().copied().find(|&at| at > dealt && at <= end);
                    for _ in dealt..time.unwrap_or(end) {
                        this.iterate(index, &mut dealing.worker, &mut dealing.sums);
                    }
                    dealt = time.unwrap_or(end);
                    if time.is_some() {
                        this.remember(dealt);
                    }
                }
            }
        };
        let workers = std::mem::take(&mut cpu.workers);
        let done: Vec<Dealing> = if shared {
            std::thread::scope(|scope| {
                let work = &work;
                let handles: Vec<_> = workers
                    .into_iter()
                    .enumerate()
                    .map(|(thread, begun)| scope.spawn(move || work(thread, begun)))
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| handle.join().expect("worker panicked"))
                    .collect()
            })
        } else {
            workers
                .into_iter()
                .enumerate()
                .map(|(thread, begun)| work(thread, begun))
                .collect()
        };
        // From the sums since the stretch began: part by part they would be rounded at other places.
        for (player, total) in self.ev_sum.iter_mut().enumerate() {
            *total = done.iter().fold(cpu.ev_before[player], |sum, dealing| {
                sum + dealing.sums[player]
            });
        }
        if hands_own_generator {
            self.rng = done[0].worker.rng.clone();
        }
        cpu.workers = done.into_iter().map(Some).collect();
        stretch.count(deals);
        self.iterations += deals;
        self.now_dealt(deals);
    }

    fn dealing(&self, rng: Rng, shared: bool) -> Dealing {
        let n = self.setup.players();
        let runouts = self.runouts_for(&rng);
        Dealing {
            worker: Worker {
                runouts,
                ..Worker::new(rng, shared, n)
            },
            sums: vec![0.0; n],
        }
    }
}
