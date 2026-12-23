//! The enumerated engine's three-way updates on the GPU (class `preflop.nash`, [`crate::nash_gpu`]): the solver's
//! device state, the bunching check, the class of a solve, the density threshold and the flush itself.

use super::{EndKind, EquityModel, GpuFlush, NodeKind, Solver, Task, N};

impl Solver {
    /// The three-way updates of this solve from now on on the GPU (`nash_gpu`; the decision is the caller's:
    /// `nash_gpu::decide`). `strict` (`gpu_only`): a GPU failure is then an error; otherwise the solve goes on on the
    /// CPU from that flush (nothing was applied from the failed batch) and [`Solver::gpu`] says why. Errors: the GPU
    /// refuses this solve (HRC's mode, no device, no kernel in this build).
    pub fn use_gpu(&mut self, strict: bool) -> Result<(), String> {
        if let Some(why) = crate::nash_gpu::refusal(self.setup.compat) {
            return Err(format!(
                "{}gpu: {why}",
                theta_runtime::device::DEVICE_REFUSED
            ));
        }
        if self.flush_reads_bunched() {
            return Err(format!(
                "{}gpu: {}",
                theta_runtime::device::DEVICE_REFUSED,
                crate::nash_gpu::BUNCHED_FLUSH_REFUSAL
            ));
        }
        self.gpu = Some(GpuFlush {
            strict,
            on: true,
            min_work: crate::nash_gpu::GPU_MIN_WORK,
            ..GpuFlush::default()
        });
        Ok(())
    }

    /// Flushes with less work than `min_work` class pairs run on the CPU ([`crate::nash_gpu::GPU_MIN_WORK`] by
    /// default; 0: every flush on the GPU). No effect without [`Solver::use_gpu`].
    pub fn set_gpu_min_work(&mut self, min_work: u64) {
        if let Some(g) = &mut self.gpu {
            g.min_work = min_work;
        }
    }

    /// Whether an end whose updates go through a flush (a three-way showdown, or a two-way end with a triple) reads a
    /// bunched table: the GPU kernel reads only the plain three-way table, so such a solve stays on the CPU. False
    /// today: the bunching effect covers two-way showdowns only ([`Solver::folders_of`]), whose updates the CPU makes
    /// during the walk.
    pub(crate) fn flush_reads_bunched(&self) -> bool {
        self.nodes.iter().any(|n| {
            matches!(&n.kind, NodeKind::End(e) if e.bunch.is_some() && (e.kind == EndKind::Showdown3 || e.triple.is_some()))
        })
    }

    /// Whether some end models the bunching effect (the tests).
    #[cfg(test)]
    pub(crate) fn has_bunched_ends(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| matches!(&n.kind, NodeKind::End(e) if e.bunch.is_some()))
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
    pub(super) fn flush_on_gpu(&mut self, tasks: &mut [Task]) -> Result<bool, String> {
        use crate::nash_gpu::{Batch, Job, JobOut};
        let Some(g) = self.gpu.as_mut().filter(|g| g.on) else {
            return Ok(false);
        };
        // The density threshold, counted as `nash_gpu::work` counts a packed batch, before anything is packed.
        if g.min_work > 0 {
            let nonzero = |v: &[f64]| v.iter().filter(|&&x| x != 0.0).count() as u64;
            let work: u64 = tasks
                .iter()
                .map(|t| match t {
                    Task::Table(t) => nonzero(&t.delta) * nonzero(&t.other),
                    Task::Triple(t) => nonzero(&t.delta) * N as u64,
                })
                .sum();
            if work < g.min_work {
                g.cpu_flushes += 1;
                return Ok(false);
            }
        }
        let batch = Batch::pack(
            &tasks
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
        );
        let raw = crate::nash_gpu::backend().and_then(|mut b| b.run(&batch));
        #[cfg(test)]
        if let Ok(raw) = &raw {
            capture::record(&batch, raw, tasks);
        }
        let outs = raw.and_then(|raw| batch.unpack(&raw));
        match outs {
            Ok(outs) => {
                for (task, out) in tasks.iter_mut().zip(outs) {
                    match (task, out) {
                        (Task::Table(t), JobOut::Table(rows)) => t.out = rows,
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
                            return Err(
                                "preflop GPU batch: results in another order than the tasks".into(),
                            )
                        }
                    }
                }
                g.batches += 1;
                g.tasks += batch.heads.len() as u64;
                g.pairs += crate::nash_gpu::work(&batch);
                Ok(true)
            }
            Err(e) if g.strict => Err(format!(
                "{}gpu: the GPU failed at iteration {}: {e}",
                theta_runtime::device::DEVICE_REFUSED,
                self.iterations + 1
            )),
            Err(e) => {
                g.on = false;
                g.failure = Some(format!(
                    "at iteration {} (after {} batches on the GPU): {e}",
                    self.iterations + 1,
                    g.batches
                ));
                Ok(false)
            }
        }
    }
}

/// The GPU flushes of a solve, kept for the tests (this thread only, while capturing): each batch, the kernel's raw
/// results and the tasks' f64 inputs, so a test can hold real solves' batches to the twin bit for bit and to the
/// engine's f64 tasks.
#[cfg(test)]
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
