//! The CPU+GPU worker queue every batch path shares (GPU everywhere, phase 1, 2026-12-22; taken out of
//! postflop_report): independent jobs (a report's flops, leaf-net label spots, a realization round's flops) taken
//! from one queue, the CPU workers from the front, a GPU worker from the back.
//!
//! - The GPU worker takes a job when it finishes one no later than a CPU worker would (its pace at most the CPU's;
//!   before any CPU job has finished, at most the time the batch has run, a lower bound of the CPU's pace), or while
//!   the CPU workers would not finish the rest before it (postflop_report's rule): the last jobs never wait on the
//!   slower device, and a faster GPU takes them (measured 2026-12-22: results/gpu_everywhere_1_2026-12-22).
//! - A job the GPU refuses ([`Job::Refused`]) goes back to the CPU workers and the GPU worker stops.
//! - The first failure (or a job's [`Job::Stop`], or `cancel`) stops every worker after its current job.
//! - Results come back in job order, each with the worker that did it.
//! - [`split_budget`]: the thread budget split between the workers and each worker's own memory limit.
//!
//! The job runs with [`current`] set to its worker, so a callee that cannot be handed the device (theta-preflop's
//! `FlopSolver`) can read it. One queue lock per job: no cost next to a solve.

use crate::error::Error;
use crate::err;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Which worker runs a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worker {
    Cpu,
    Gpu,
}

impl Worker {
    pub fn name(self) -> &'static str {
        match self {
            Worker::Cpu => "cpu",
            Worker::Gpu => "gpu",
        }
    }
}

thread_local! {
    static CURRENT: std::cell::Cell<Option<Worker>> = const { std::cell::Cell::new(None) };
}

/// The worker whose job runs on this thread (None outside [`run`]).
pub fn current() -> Option<Worker> {
    CURRENT.with(|c| c.get())
}

/// Runs `f` as `w`'s job ([`current`]); the previous value is put back after.
pub fn as_worker<R>(w: Worker, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Worker>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(self.0));
        }
    }
    let _r = Restore(CURRENT.with(|c| c.replace(Some(w))));
    f()
}

/// What a job gives.
#[derive(Debug)]
pub enum Job<R> {
    Done(R),
    /// The GPU cannot take this job (only from the GPU worker; from a CPU worker it is a failure): back to the CPU.
    Refused(Error),
    /// Stop the batch, keep what is done (a cancelled solve).
    Stop,
    Failed(Error),
}

/// The workers of a batch.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    /// CPU workers (at least one), each taking jobs from the front.
    pub cpu_workers: usize,
    /// A GPU worker taking jobs from the back.
    pub gpu_worker: bool,
}

/// What a batch did.
#[derive(Debug)]
pub struct Outcome<R> {
    /// (job, worker, result) in job order.
    pub results: Vec<(usize, Worker, R)>,
    pub failure: Option<Error>,
    /// A job stopped the batch, or it was cancelled: `results` may miss jobs.
    pub stopped: bool,
    /// Why the GPU worker stopped (its refused job went to the CPU).
    pub gpu_refused: Option<String>,
}

impl<R> Outcome<R> {
    /// Jobs each worker did.
    pub fn count(&self, w: Worker) -> usize {
        self.results.iter().filter(|r| r.1 == w).count()
    }

    /// The results alone, in job order; the first failure as the error.
    pub fn into_results(self) -> Result<Vec<R>, Error> {
        match self.failure {
            Some(e) => Err(e),
            None => Ok(self.results.into_iter().map(|r| r.2).collect()),
        }
    }
}

/// Runs jobs `0..n` on `plan`'s workers (see the module documentation). `on_done` sees every result so far (in the
/// order they finished) after each job, under the results' lock: progress.
pub fn run<R: Send>(
    n: usize,
    plan: Plan,
    cancel: &AtomicBool,
    job: impl Fn(usize, Worker) -> Job<R> + Sync,
    on_done: impl Fn(&[(usize, Worker, R)]) + Sync,
) -> Outcome<R> {
    let cpu_workers = plan.cpu_workers.max(1);
    let queue = Mutex::new((0..n).collect::<std::collections::VecDeque<usize>>());
    let results: Mutex<Vec<(usize, Worker, R)>> = Mutex::new(Vec::with_capacity(n));
    let failure: Mutex<Option<Error>> = Mutex::new(None);
    let stopped = AtomicBool::new(false);
    let gpu_refused: Mutex<Option<String>> = Mutex::new(None);
    // Seconds per job so far: (sum, count) per worker kind (0 CPU, 1 GPU).
    let paces = Mutex::new([(0.0f64, 0usize); 2]);
    let started = std::time::Instant::now();
    let worker = |w: Worker| loop {
        if stopped.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
            return;
        }
        let k = {
            let mut q = queue.lock().unwrap();
            match w {
                Worker::Gpu => {
                    let [c, g] = *paces.lock().unwrap();
                    let keep = !q.is_empty() && gpu_takes(q.len(), cpu_workers, (c.1 > 0).then(|| c.0 / c.1 as f64), (g.1 > 0).then(|| g.0 / g.1 as f64), started.elapsed().as_secs_f64());
                    if keep { q.pop_back() } else { None }
                }
                Worker::Cpu => q.pop_front(),
            }
        };
        let Some(k) = k else { return };
        let t0 = std::time::Instant::now();
        match as_worker(w, || job(k, w)) {
            Job::Done(r) => {
                let mut p = paces.lock().unwrap();
                p[(w == Worker::Gpu) as usize].0 += t0.elapsed().as_secs_f64();
                p[(w == Worker::Gpu) as usize].1 += 1;
                drop(p);
                let mut rs = results.lock().unwrap();
                rs.push((k, w, r));
                on_done(&rs);
            }
            Job::Stop => {
                stopped.store(true, Ordering::Relaxed);
                return;
            }
            Job::Refused(why) if w == Worker::Gpu => {
                queue.lock().unwrap().push_back(k);
                *gpu_refused.lock().unwrap() = Some(why.to_string());
                return;
            }
            Job::Refused(e) | Job::Failed(e) => {
                failure.lock().unwrap().get_or_insert(e);
                stopped.store(true, Ordering::Relaxed);
                return;
            }
        }
    };
    let cpu_round = || {
        std::thread::scope(|sc| {
            for _ in 1..cpu_workers {
                sc.spawn(|| worker(Worker::Cpu));
            }
            worker(Worker::Cpu);
        })
    };
    // A failure the caller's thread injected (tests, `crate::gpu_fault`) is the GPU worker's; what it did not reach
    // goes back, so the test sees it.
    let fault = plan.gpu_worker.then(|| crate::gpu_fault::inject(None)).flatten();
    std::thread::scope(|sc| {
        let gpu = plan.gpu_worker.then(|| {
            sc.spawn(|| {
                crate::gpu_fault::inject_when(fault);
                worker(Worker::Gpu);
                crate::gpu_fault::inject(None)
            })
        });
        cpu_round();
        if let Some(left) = gpu.and_then(|g| g.join().unwrap_or_else(|e| std::panic::resume_unwind(e))) {
            crate::gpu_fault::inject_when(Some(left));
        }
    });
    // A job the GPU handed back after the CPU workers had finished.
    if !stopped.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) && !queue.lock().unwrap().is_empty() {
        cpu_round();
    }
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    Outcome {
        results,
        failure: failure.into_inner().unwrap(),
        stopped: stopped.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed),
        gpu_refused: gpu_refused.into_inner().unwrap(),
    }
}

/// Whether the GPU worker takes the next job (`left` jobs in the queue, this one included): paces are seconds per job so
/// far (None: none finished yet), `elapsed` the batch's time so far.
/// - It finishes the job no later than a CPU worker would: a CPU worker needs at least its pace (it may first have to
///   finish its current job), and before any CPU job has finished, the CPU's pace is more than `elapsed` (every CPU
///   worker started at the batch's start).
/// - Or the CPU workers alone would take longer on the rest than the GPU on this one (postflop_report's rule).
/// - With no GPU pace yet (its first job): only while at least two jobs are left, so a slow GPU never holds the last one.
fn gpu_takes(left: usize, cpu_workers: usize, cpu_pace: Option<f64>, gpu_pace: Option<f64>, elapsed: f64) -> bool {
    let Some(g) = gpu_pace else { return left >= 2 };
    let faster = match cpu_pace {
        Some(c) => g <= c,
        None => g <= elapsed,
    };
    let rest = cpu_pace.is_some_and(|c| (left as f64 - 1.0) * c / cpu_workers as f64 >= g);
    faster || rest || (cpu_pace.is_none() && left >= 2)
}

/// Each worker's share of a batch's threads and memory ([`split_budget`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budgets {
    pub cpu_threads: usize,
    pub gpu_threads: usize,
    /// Each worker's memory limit (MB): the batch's limit less the other worker's tree.
    pub cpu_mb: f64,
    pub gpu_mb: f64,
}

/// The threads and memory of a CPU worker beside a GPU worker: the GPU worker's job gets `gpu_threads` (its host
/// thread and the CPU's checks; at most all - 2), the CPU workers the rest; each worker's memory limit is `limit`
/// less the other's need (bytes). Err: under 4 threads, or both needs over 90 % of the limit.
pub fn split_budget(all_threads: usize, gpu_threads: usize, limit: f64, cpu_need: f64, gpu_need: f64) -> Result<Budgets, Error> {
    if all_threads < 4 {
        return Err(err!("{all_threads} threads: too few to give the GPU worker its own"));
    }
    if cpu_need + gpu_need > 0.9 * limit {
        return Err(err!(
            "both trees at once need about {:.0} MB (CPU {:.0} + GPU {:.0}), over 90 % of the memory limit {:.0} MB",
            (cpu_need + gpu_need) / 1e6,
            cpu_need / 1e6,
            gpu_need / 1e6,
            limit / 1e6
        ));
    }
    let gpu_threads = gpu_threads.max(1).min(all_threads - 2);
    let mb = |x: f64| (x / 1e6).floor();
    Ok(Budgets { cpu_threads: all_threads - gpu_threads, gpu_threads, cpu_mb: mb(limit - gpu_need), gpu_mb: mb(limit - cpu_need) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Counts events; a job waits until enough have happened. The order of the jobs is then the test's, whatever the
    /// machine's speed (sleeps left it to the scheduler: Windows CI, 2026-12-22).
    #[derive(Default)]
    struct Count(Mutex<usize>, std::sync::Condvar);

    impl Count {
        fn add(&self) {
            *self.0.lock().unwrap() += 1;
            self.1.notify_all();
        }

        /// Waits for `n` events; an order that never comes fails the test after a minute.
        fn reach(&self, n: usize) {
            let (seen, late) = self.1.wait_timeout_while(self.0.lock().unwrap(), std::time::Duration::from_secs(60), |c| *c < n).unwrap();
            assert!(!late.timed_out(), "{} of {n} events", *seen);
        }
    }

    fn plan(cpu: usize, gpu: bool) -> Plan {
        Plan { cpu_workers: cpu, gpu_worker: gpu }
    }

    #[test]
    fn results_come_back_in_job_order_from_every_worker() {
        let never = AtomicBool::new(false);
        let gpu_done = Count::default();
        let out = run(40, plan(3, true), &never, |k, w| {
            assert_eq!(current(), Some(w));
            match w {
                Worker::Gpu => gpu_done.add(),
                Worker::Cpu => gpu_done.reach(1),
            }
            Job::Done(k * 10)
        }, |_| {});
        assert!(out.failure.is_none() && !out.stopped);
        assert_eq!(out.results.iter().map(|r| r.0).collect::<Vec<_>>(), (0..40).collect::<Vec<_>>());
        assert!(out.results.iter().all(|r| r.2 == r.0 * 10));
        assert_eq!(out.count(Worker::Cpu) + out.count(Worker::Gpu), 40);
        assert!(out.count(Worker::Gpu) > 0, "the GPU worker took jobs");
        assert_eq!(current(), None);
    }

    /// The rule (2026-12-22): a GPU at least as fast as a CPU worker takes the last jobs too; a slower one leaves them.
    #[test]
    fn the_gpu_takes_a_job_when_it_finishes_it_first() {
        // Its first job: only with another left.
        assert!(gpu_takes(2, 2, None, None, 0.0));
        assert!(!gpu_takes(1, 2, None, None, 0.0));
        // The last job, the GPU faster than a CPU worker: taken (the old rule left it to the CPU).
        assert!(gpu_takes(1, 2, Some(8.0), Some(3.0), 3.0));
        // No CPU job done yet after 3.1 s, the GPU's pace 3: the CPU's is more than 3.1, so the GPU is faster.
        assert!(gpu_takes(1, 2, None, Some(3.0), 3.1));
        // The GPU slower than a CPU worker, the CPU workers free soon: left to the CPU.
        assert!(!gpu_takes(1, 2, Some(3.0), Some(8.0), 9.0));
        assert!(!gpu_takes(1, 2, None, Some(8.0), 4.0));
        // Slower, but the CPU workers have plenty left: taken (postflop_report's rule).
        assert!(gpu_takes(10, 2, Some(3.0), Some(8.0), 9.0));
    }

    /// Four jobs, two CPU workers whose first jobs end only after the GPU's second: the GPU takes the last job of the
    /// queue too, so no CPU worker needs a second round. Before the rule it left that job to them.
    #[test]
    fn a_fast_gpu_takes_the_tail() {
        let never = AtomicBool::new(false);
        let gpu_done = Count::default();
        let out = run(4, plan(2, true), &never, |k, w| {
            match w {
                Worker::Gpu => gpu_done.add(),
                Worker::Cpu => gpu_done.reach(2),
            }
            Job::Done(k)
        }, |_| {});
        assert!(out.count(Worker::Gpu) >= 2, "{} jobs on the GPU", out.count(Worker::Gpu));
        assert_eq!(out.into_results().unwrap(), vec![0, 1, 2, 3]);
    }

    #[test]
    fn a_refused_job_goes_back_to_the_cpu_and_the_gpu_worker_stops() {
        let never = AtomicBool::new(false);
        let gpu_jobs = AtomicUsize::new(0);
        let asked = Count::default();
        let out = run(10, plan(1, true), &never, |k, w| match w {
            Worker::Gpu => {
                gpu_jobs.fetch_add(1, Ordering::SeqCst);
                asked.add();
                Job::Refused(err!("job {k}: tiny ranges"))
            }
            Worker::Cpu => {
                asked.reach(1);
                Job::Done(k)
            }
        }, |_| {});
        assert_eq!(gpu_jobs.load(Ordering::SeqCst), 1, "the GPU worker stops after its refusal");
        assert!(out.gpu_refused.as_deref().unwrap().contains("tiny ranges"));
        assert_eq!(out.into_results().unwrap(), (0..10).collect::<Vec<_>>(), "every job done, the refused one on the CPU");
    }

    /// The GPU worker refuses the last job after the CPU worker has finished the rest: a CPU worker runs again.
    #[test]
    fn a_job_handed_back_after_the_cpu_finished_is_still_done() {
        let never = AtomicBool::new(false);
        let (taken, cpu_done) = (Count::default(), Count::default());
        let out = run(3, plan(1, true), &never, |k, w| match w {
            Worker::Gpu => {
                taken.add();
                cpu_done.reach(2);
                Job::Refused("late".into())
            }
            Worker::Cpu => {
                taken.reach(1);
                cpu_done.add();
                Job::Done(k)
            }
        }, |_| {});
        assert_eq!(out.gpu_refused.as_deref(), Some("late"));
        assert_eq!(out.into_results().unwrap(), vec![0, 1, 2]);
    }

    #[test]
    fn a_failure_or_a_cancel_stops_the_batch() {
        let never = AtomicBool::new(false);
        let out = run(100, plan(2, false), &never, |k, _| if k == 5 { Job::Failed("bad flop".into()) } else { Job::Done(k) }, |_| {});
        assert_eq!(out.failure.unwrap().to_string(), "bad flop");
        assert!(out.stopped && out.results.len() < 100);
        // Cancelled mid-batch: the jobs done are kept, the rest never start.
        let cancel = AtomicBool::new(false);
        let started = AtomicUsize::new(0);
        let out = run(100, plan(1, true), &cancel, |k, _| {
            if started.fetch_add(1, Ordering::SeqCst) == 9 {
                cancel.store(true, Ordering::SeqCst);
            }
            Job::Done(k)
        }, |_| {});
        assert!(out.stopped && out.failure.is_none());
        assert!(out.results.len() <= 11, "{} jobs after a cancel at the 10th", out.results.len());
        // A refusal from a CPU worker is a failure.
        let out = run(3, plan(1, false), &never, |_, _| Job::<()>::Refused("no".into()), |_| {});
        assert_eq!(out.failure.unwrap().to_string(), "no");
        // A stop keeps what is done.
        let out = run(10, plan(1, false), &never, |k, _| if k == 3 { Job::Stop } else { Job::Done(k) }, |_| {});
        assert!(out.stopped && out.failure.is_none());
        assert_eq!(out.into_results().unwrap(), vec![0, 1, 2]);
    }

    #[test]
    fn progress_sees_every_result() {
        let never = AtomicBool::new(false);
        let seen = AtomicUsize::new(0);
        let out = run(7, plan(2, true), &never, |k, _| Job::Done(k), |rs| {
            seen.fetch_max(rs.len(), Ordering::SeqCst);
        });
        assert_eq!(seen.load(Ordering::SeqCst), 7);
        assert_eq!(out.results.len(), 7);
        let out = run(0, plan(1, true), &never, |k, _| Job::Done(k), |_| {});
        assert!(out.results.is_empty() && !out.stopped);
    }

    #[test]
    fn budgets_split_threads_and_memory() {
        let b = split_budget(11, 2, 10e9, 2e9, 3e9).unwrap();
        assert_eq!((b.cpu_threads, b.gpu_threads, b.cpu_mb, b.gpu_mb), (9, 2, 7000.0, 8000.0));
        assert_eq!(split_budget(4, 9, 10e9, 1e9, 1e9).unwrap().gpu_threads, 2);
        assert!(split_budget(3, 2, 10e9, 1e9, 1e9).unwrap_err().to_string().contains("3 threads"));
        assert!(split_budget(11, 2, 10e9, 5e9, 4.5e9).unwrap_err().to_string().contains("over 90 %"));
    }
}
