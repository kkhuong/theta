//! The enumerated engine's three-way updates on the GPU (class `preflop.nash`, [`crate::nash_gpu`]): the solver's
//! device state, the bunching check, the class of a solve, the density threshold and the flush itself.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::{EndKind, EquityModel, GpuFlush, NodeKind, Solver, Task, N};

impl Solver {
    /// The three-way updates of this solve from now on on the GPU (`nash_gpu`; the decision is the caller's:
    /// `nash_gpu::decide`). `strict` (`gpu_only`): a GPU failure is then an error; otherwise the solve goes on on the
    /// CPU from that flush (nothing was applied from the failed batch) and [`Solver::gpu`] says why. Errors: the GPU
    /// refuses this solve (no device, no kernel in this build).
    pub fn use_gpu(&mut self, strict: bool) -> Result<(), Error> {
        if let Some(why) =
            crate::nash_gpu::refusal().or_else(|| self.gpu_refusal())
        {
            return Err(theta_runtime::fault::said::gpu().error(format!(
                "{}gpu: {why}",
                theta_runtime::device::DEVICE_REFUSED
            )));
        }
        self.gpu = Some(GpuFlush {
            strict,
            on: true,
            min_work: crate::nash_gpu::GPU_MIN_WORK,
            work_per_task: crate::nash_gpu::GPU_WORK_PER_TASK,
            ..GpuFlush::default()
        });
        Ok(())
    }

    /// The density threshold of this solve: flushes with less work ([`crate::nash_gpu::flush_ops`]) than `min_work` +
    /// [`crate::nash_gpu::GPU_WORK_PER_TASK`] per task run on the CPU ([`crate::nash_gpu::GPU_MIN_WORK`] by default;
    /// 0: every flush on the GPU; `u64::MAX`: none). No effect without [`Solver::use_gpu`].
    pub fn set_gpu_min_work(&mut self, min_work: u64) {
        if let Some(flush) = &mut self.gpu {
            flush.min_work = min_work;
            flush.work_per_task = if min_work == 0 {
                0
            } else {
                crate::nash_gpu::GPU_WORK_PER_TASK
            };
        }
    }

    /// Why this solve cannot take the GPU, whatever the build and the machine (`None`: it can); for
    /// [`crate::nash_gpu::decide`].
    pub fn gpu_refusal(&self) -> Option<String> {
        self.has_bunched_flush()
            .then(|| crate::nash_gpu::BUNCHED_FLUSH_REFUSAL.to_string())
    }

    /// Whether an end with flushed updates (a three-way showdown, or a two-way end with a triple) is bunched: two-way
    /// showdowns after a third player put chips in and folded are ([`Solver::folders_of`]).
    pub(crate) fn has_bunched_flush(&self) -> bool {
        self.nodes.iter().any(|node| {
            matches!(&node.kind, NodeKind::End(e) if e.own.bunch.is_some() && (e.own.kind == EndKind::Showdown3 || e.own.triple.is_some()))
        })
    }

    /// Whether some end models the bunching effect (the tests).
    #[cfg(test)]
    pub(crate) fn has_bunched_ends(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| matches!(&n.kind, NodeKind::End(e) if e.own.bunch.is_some()))
    }

    /// The device class of this solve ([`crate::nash_gpu::class`]): players, tree bytes, payoff, bunching, algorithm
    /// and tree.
    pub fn gpu_class(&self) -> theta_runtime::device::Class {
        let tournament = !matches!(self.valuation.model, EquityModel::ChipEv { .. });
        crate::nash_gpu::class(
            self.setup.players(),
            self.memory_bytes(),
            tournament,
            self.tree_kind,
            self.algorithm_kind,
            self.bunching,
        )
    }

    /// Whether the GPU gives this solve the CPU's answer ([`crate::nash_gpu::exact`]).
    pub fn gpu_exact(&self) -> bool {
        crate::nash_gpu::exact(self.tree_kind, self.algorithm_kind)
    }

    /// The GPU state of the solve (None: the CPU only).
    pub fn gpu(&self) -> Option<&GpuFlush> {
        self.gpu.as_ref()
    }

    /// The tasks of one flush on the GPU: Ok(true) when their results are in, Ok(false) when the CPU is to compute them
    /// (no GPU, or it failed under auto / gpu: recorded, the CPU from then on). A failure under `gpu_only` is an error.
    pub(super) fn flush_on_gpu(&mut self, tasks: &mut [Task]) -> Result<bool, Error> {
        use crate::nash_gpu::{Batch, Job, JobOut};
        let Some(flush) = self.gpu.as_mut().filter(|flush| flush.on) else {
            return Ok(false);
        };
        // The density threshold (`nash_gpu::GPU_MIN_WORK`), counted from the tasks before anything is packed.
        if flush.min_work > 0 {
            let nonzero = |values: &[f64]| values.iter().filter(|&&value| value != 0.0).count() as u64;
            let (mut table, mut triple) = (0u64, 0u64);
            for task in tasks.iter() {
                match task {
                    Task::Table(lookup) => table += nonzero(&lookup.delta) * nonzero(&lookup.other),
                    Task::Triple(task) => triple += nonzero(&task.delta) * N as u64,
                }
            }
            let ops = crate::nash_gpu::flush_ops(table, triple);
            if !crate::nash_gpu::dense_enough(ops, tasks.len() as u64, flush.min_work, flush.work_per_task)
            {
                flush.cpu_flushes += 1;
                return Ok(false);
            }
        }
        let batch = Batch::pack(
            &tasks
                .iter()
                .map(|t| match t {
                    Task::Table(table) => Job::Table {
                        delta: &table.delta,
                        other: &table.other,
                    },
                    Task::Triple(triple) => Job::Triple {
                        delta: &triple.delta,
                        reach_c: &triple.reach_c,
                        reach_d: &triple.reach_d,
                    },
                })
                .collect::<Vec<_>>(),
        );
        let raw = crate::nash_gpu::backend().and_then(|mut kernel| kernel.run(&batch));
        #[cfg(all(test, feature = "gpu", target_os = "macos"))]
        if let Ok(raw) = &raw {
            capture::record(&batch, raw, tasks);
        }
        let outs = raw.and_then(|raw| batch.unpack(&raw));
        match outs {
            Ok(outs) => {
                for (task, out) in tasks.iter_mut().zip(outs) {
                    match (task, out) {
                        (Task::Table(table), JobOut::Table(rows)) => table.out = rows,
                        (
                            Task::Triple(t),
                            JobOut::Triple {
                                weight_c,
                                weight_d,
                                total,
                            },
                        ) => {
                            t.weight_c = weight_c;
                            t.weight_d = weight_d;
                            t.total = total;
                        }
                        _ => {
                            return Err(err!("preflop GPU batch: results in another order than the tasks"))
                        }
                    }
                }
                flush.batches += 1;
                flush.tasks += batch.heads.len() as u64;
                flush.pairs += crate::nash_gpu::work(&batch);
                Ok(true)
            }
            Err(why) if flush.strict => Err(theta_runtime::fault::said::gpu().error(format!(
                "{}gpu: the GPU failed at iteration {}: {why}",
                theta_runtime::device::DEVICE_REFUSED,
                self.iterations + 1
            ))),
            Err(why) => {
                flush.on = false;
                flush.failure = Some(format!(
                    "at iteration {} (after {} batches on the GPU): {why}",
                    self.iterations + 1,
                    flush.batches
                ));
                Ok(false)
            }
        }
    }
}

/// The GPU flushes of a solve, kept for the tests (this thread only, while capturing): each batch, the kernel's raw
/// results and the tasks' f64 inputs, so a test can hold real solves' batches to the twin bit for bit and to the
/// engine's f64 tasks. Only in builds with the kernel (nothing to capture without it).
#[cfg(all(test, feature = "gpu", target_os = "macos"))]
pub(crate) mod capture {
    use super::super::Task;
    use crate::nash_gpu::{Batch, Df, TABLE, TRIPLE};
    use std::cell::RefCell;

    /// One flush: the batch, its raw results, the tasks' hands lists and (kind, indices of the lists) per task.
    pub(crate) struct Flush {
        pub batch: Batch,
        pub raw: Vec<Df>,
        pub lists: Vec<Vec<f64>>,
        pub jobs: Vec<(u32, [usize; 3])>,
    }

    type Capture = Option<(usize, Vec<Flush>)>;

    thread_local! {
        static CAPTURE: RefCell<Capture> = const { RefCell::new(None) };
    }

    /// Captures the next `keep` GPU flushes of this thread.
    pub(crate) fn start(keep: usize) {
        CAPTURE.with(|c| *c.borrow_mut() = Some((keep, Vec::new())));
    }

    /// The flushes captured since [`start`]; capturing stops.
    pub(crate) fn take() -> Vec<Flush> {
        CAPTURE.with(|c| c.borrow_mut().take().map(|(_, v)| v).unwrap_or_default())
    }

    pub(super) fn record(batch: &Batch, raw: &[Df], tasks: &[Task]) {
        CAPTURE.with(|c| {
            let mut c = c.borrow_mut();
            let Some((keep, v)) = c.as_mut() else { return };
            if v.len() >= *keep {
                return;
            }
            let (mut lists, mut jobs) = (Vec::new(), Vec::new());
            for t in tasks {
                let at = lists.len();
                match t {
                    Task::Table(t) => {
                        lists.push(t.delta.to_vec());
                        lists.push(t.other.clone());
                        jobs.push((TABLE, [at, at + 1, 0]));
                    }
                    Task::Triple(t) => {
                        lists.push(t.delta.clone());
                        lists.push(t.reach_c.clone());
                        lists.push(t.reach_d.clone());
                        jobs.push((TRIPLE, [at, at + 1, at + 2]));
                    }
                }
            }
            v.push(Flush {
                batch: batch.clone(),
                raw: raw.to_vec(),
                lists,
                jobs,
            });
        });
    }
}

#[cfg(all(test, feature = "gpu", target_os = "macos"))]
mod density_tests {
    use super::super::{run_tasks, TableTask, Task, TripleTask, N};
    use crate::nash_gpu::{Batch, Job};
    use std::sync::Arc;
    use std::time::Instant;

    /// `tasks` table tasks (or triple tasks), each with `changed` changed classes against `present` present ones.
    fn flush(tasks: usize, changed: usize, present: usize, triple: bool) -> Vec<Task> {
        let hands = |n: usize, signed: bool| -> Vec<f64> {
            (0..N)
                .map(|h| {
                    if h * n / N != (h + 1) * n / N {
                        if signed {
                            1e-3 * ((h % 7) as f64 - 3.1)
                        } else {
                            0.1 + 1e-3 * (h % 11) as f64
                        }
                    } else {
                        0.0
                    }
                })
                .collect()
        };
        (0..tasks)
            .map(|i| {
                if triple {
                    Task::Triple(TripleTask {
                        node: i,
                        local: 0,
                        delta: hands(changed, true),
                        reach_c: hands(present, false),
                        reach_d: hands(present, false),
                        weight_c: Vec::new(),
                        weight_d: Vec::new(),
                        total: 0.0,
                    })
                } else {
                    Task::Table(TableTask {
                        node: i,
                        local: 0,
                        first: false,
                        delta: Arc::new(hands(changed, true)),
                        other: hands(present, false),
                        target_reach: None,
                        out: Vec::new(),
                    })
                }
            })
            .collect()
    }

    /// The fastest of `reps` runs of `f`, in microseconds.
    fn best(reps: usize, mut f: impl FnMut()) -> f64 {
        (0..reps)
            .map(|_| {
                let t = Instant::now();
                f();
                t.elapsed().as_secs_f64() * 1e6
            })
            .fold(f64::INFINITY, f64::min)
    }

    /// The cost of one flush on the CPU (`run_tasks`, the Nash workload's threads) and on the GPU (pack, launch, wait,
    /// unpack) by its shape: the measurement behind `nash_gpu::GPU_MIN_WORK` and `GPU_WORK_PER_TASK` (results/preflop_gpu_2026-12-23). The
    /// fastest of 15 runs each (the machine is shared). Ignored: a measurement, prints a TSV.
    #[test]
    #[ignore]
    fn flush_cost_by_work() {
        if crate::nash_gpu::ready().is_err() {
            return;
        }
        let table = crate::preflop3::table().unwrap();
        let mut backend = crate::nash_gpu::backend().unwrap();
        println!("kind\ttasks\tchanged\tpresent\twork\tops\tcpu_us\tgpu_us\tgpu_over_cpu");
        for triple in [false, true] {
            for tasks in [1usize, 8, 32, 96, 320] {
                for (changed, present) in [
                    (1usize, 20usize),
                    (1, 80),
                    (2, 169),
                    (8, 169),
                    (32, 169),
                    (169, 169),
                ] {
                    let base = flush(tasks, changed, present, triple);
                    let batch = || {
                        Batch::pack(
                            &base
                                .iter()
                                .map(|t| match t {
                                    Task::Table(t) => Job::Table {
                                        delta: &t.delta,
                                        other: &t.other,
                                    },
                                    Task::Triple(t) => Job::Triple {
                                        delta: &t.delta,
                                        reach_c: &t.reach_c,
                                        reach_d: &t.reach_d,
                                    },
                                })
                                .collect::<Vec<_>>(),
                        )
                    };
                    let work = crate::nash_gpu::work(&batch());
                    let ops = if triple {
                        crate::nash_gpu::flush_ops(0, work)
                    } else {
                        crate::nash_gpu::flush_ops(work, 0)
                    };
                    let cpu = best(15, || {
                        let mut t = base.clone();
                        run_tasks(&mut t, table).unwrap();
                    });
                    let gpu = best(15, || {
                        let b = batch();
                        let raw = backend.run(&b).unwrap();
                        b.unpack(&raw).unwrap();
                    });
                    let kind = if triple { "triple" } else { "table" };
                    println!(
                        "{kind}\t{tasks}\t{changed}\t{present}\t{work}\t{ops}\t{cpu:.0}\t{gpu:.0}\t{:.2}",
                        gpu / cpu
                    );
                }
            }
        }
    }
}
