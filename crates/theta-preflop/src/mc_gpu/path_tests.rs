//! The path around the kernel, on any machine: the device decision, the recheck before every sampling, the check of what
//! a launch returned and the way back to the CPU. The safe twin stands in for the device ([`inject_backend`]), wrapped in
//! [`Faulty`] where a launch must fail. Antes: each spot's own (`accuracy::spots`: a BB ante of 1 bb posted first, from the
//! stacks, unless the test says otherwise).

use super::accuracy;
use super::reference::Reference;
use super::*;
use crate::mc::{McSolver, NodeKind};
use std::cell::RefCell;
use std::rc::Rc;
use theta_runtime::device::DEVICE_REFUSED;
use theta_runtime::gpu_fault::UNWRITTEN;

/// How a launch goes wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Break {
    /// The device reports an error.
    Error,
    /// The plan was changed after the check of the hand: refused by the launch's own proof (`bounds`).
    Plan,
    /// Nothing ran and the device reports nothing: the EVs keep the mark, the log is empty.
    Silent,
    /// As `Silent` on a device whose buffers start as zeros.
    Zeros,
    /// The last deal did not run.
    LastDeal,
    /// The last deal wrote its log and not its EVs.
    LastEvs,
    /// One EV is not a number.
    NanEv,
    /// The log lost its last entry, whose slot holds an earlier one.
    Stale,
    /// An entry of a node that is no decision, a deal or a hand class that does not exist.
    Node,
    Deal,
    Class,
    /// An entry whose weights are all zero, or whose value is not a number.
    Weights,
    Value,
    /// The log is shorter than its count says.
    Short,
    /// The device did not hold a nodelock on the first decision: in no deal, or not in the last one.
    Unlocked,
    LastUnlocked,
}

const BREAKS: [Break; 14] = [
    Break::Error,
    Break::Plan,
    Break::Silent,
    Break::Zeros,
    Break::LastDeal,
    Break::LastEvs,
    Break::NanEv,
    Break::Stale,
    Break::Node,
    Break::Deal,
    Break::Class,
    Break::Weights,
    Break::Value,
    Break::Short,
];

/// The deals of every launch so far, and how the launch after `good` ones breaks.
#[derive(Default)]
struct Script {
    launches: Vec<u32>,
    keys: Vec<[u32; 2]>,
    /// The weights of the first decision's first action and the second's in the last launch, when all its entries agree.
    locked: [f32; 2],
    broken: Option<(usize, Break)>,
}

/// The twin, counted, with one broken launch.
struct Faulty(Rc<RefCell<Script>>);

impl Backend for Faulty {
    fn name(&self) -> String {
        "the twin in a test".into()
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), String> {
        plan.check()
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String> {
        let mut out = Reference.run(plan, snap, launch)?;
        let mut script = self.0.borrow_mut();
        script.launches.push(launch.deals);
        script.keys.push(launch.key);
        let mut roots = out
            .entries
            .chunks(plan.stride())
            .filter(|e| e[0] == 0)
            .map(|e| [f32::from_bits(e[3]), f32::from_bits(e[4])]);
        let one = roots.next().unwrap();
        script.locked = if roots.all(|r| r == one) {
            one
        } else {
            [0.0; 2]
        };
        let at = script.launches.len() - 1;
        let Some((_, how)) = script.broken.filter(|&(good, _)| good == at) else {
            return Ok(out);
        };
        let stride = plan.stride();
        let last = out.entries.len() - stride;
        let end = (0..plan.node_count())
            .find(|&i| plan.nodes[i * NODE_STRIDE] & 0xFF == END)
            .unwrap() as u32;
        match how {
            Break::Error => return Err("the device was lost (a test)".into()),
            Break::Plan => {
                let mut other = plan.clone();
                other.kids[0] = plan.node_count() as u32;
                return Reference.run(&other, snap, launch);
            }
            Break::Silent => {
                out.ev.fill(UNWRITTEN);
                (out.count, out.entries) = (0, Vec::new());
            }
            Break::Zeros => {
                out.ev.fill(0.0);
                (out.count, out.entries) = (0, Vec::new());
            }
            Break::LastDeal => {
                let kept: Vec<u32> = out
                    .entries
                    .chunks(stride)
                    .filter(|e| e[1] + 1 != launch.deals)
                    .flatten()
                    .copied()
                    .collect();
                out.count = (kept.len() / stride) as u32;
                out.entries = kept;
                let from = out.ev.len() - plan.seats;
                out.ev[from..].fill(0.0);
            }
            Break::LastEvs => {
                let from = out.ev.len() - plan.seats;
                out.ev[from..].fill(UNWRITTEN);
            }
            Break::NanEv => out.ev[3] = f32::NAN,
            Break::Stale => out.entries.copy_within(..stride, last),
            Break::Node => out.entries[last] = end,
            Break::Deal => out.entries[last + 1] = launch.deals,
            Break::Class => out.entries[last + 2] = CLASSES as u32,
            Break::Weights => out.entries[last + 3..last + 3 + plan.amax].fill(0),
            Break::Value => out.entries[last + 3 + plan.amax] = f32::NAN.to_bits(),
            Break::Short => out.entries.truncate(last),
            Break::Unlocked | Break::LastUnlocked => {
                let from = if how == Break::Unlocked {
                    0
                } else {
                    launch.deals - 1
                };
                let of = |e: &&mut [u32]| e[0] == 0 && e[1] >= from;
                for e in out.entries.chunks_mut(stride).filter(of) {
                    e[3..5].fill(1f32.to_bits());
                }
            }
        }
        Ok(out)
    }
}

/// The twin as this thread's device while the guard lives.
struct Device(Rc<RefCell<Script>>);

impl Device {
    fn new(broken: Option<(usize, Break)>) -> Device {
        let script = Rc::new(RefCell::new(Script {
            broken,
            ..Script::default()
        }));
        let own = script.clone();
        inject_backend(Some(Rc::new(
            move || Ok(Box::new(Faulty(own.clone())) as _),
        )));
        Device(script)
    }

    /// A machine without a device.
    fn missing() -> Device {
        inject_backend(Some(Rc::new(|| {
            Err("no device on this machine (a test)".into())
        })));
        Device(Rc::default())
    }

    fn deals(&self) -> u64 {
        self.0.borrow().launches.iter().map(|&d| d as u64).sum()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        inject_backend(None);
    }
}

/// theta's own mode (`cargo test` sets HRC's).
fn hand(spot: usize) -> McSolver {
    let mut s = accuracy::spots(true)[spot].solver(1, 8);
    s.setup.compat = theta_runtime::compat::Compat::Fixed;
    s
}

/// One thread's sampling.
fn sample(s: &mut McSolver, deals: u64) -> Result<(), String> {
    s.sample_deals(deals, None, 7)
}

fn lock(s: &mut McSolver, node: usize, lock: bool) {
    let NodeKind::Decision(d) = &mut s.nodes[node].kind else {
        panic!("a decision")
    };
    if lock {
        d.lock(0, &[0.25; CLASSES]).unwrap();
    } else {
        d.unlock(0);
    }
}

/// A nodelock put on, lifted and put on again between two samplings: the device goes on with each game's own rows, and every
/// strategy it logs for the locked decision is the lock. (Until 2026-12-25 the CPU dealt a locked hand.)
#[test]
fn a_lock_made_mid_run_is_held_on_the_device() {
    for asked in [theta_runtime::device::Wanted::Gpu, theta_runtime::device::Wanted::GpuOnly] {
        let device = Device::new(None);
        let mut s = hand(0);
        s.choose_device(asked, None).unwrap();
        sample(&mut s, 2000).unwrap();
        let root = |s: &McSolver, c: usize| s.nodes[0].decision().unwrap().average(c);
        for round in 0..2 {
            lock(&mut s, 0, true);
            let visits = s.nodes[0].decision().unwrap().visits();
            sample(&mut s, 3000).unwrap();
            assert!((0..CLASSES).all(|c| root(&s, c) == [0.25, 0.75]));
            let now = s.nodes[0].decision().unwrap().visits();
            assert_eq!(now - visits, 3000, "a locked decision counts its updates");
            assert_eq!(device.0.borrow().locked, [0.25, 0.75], "what was played");
            lock(&mut s, 0, false);
            sample(&mut s, 1000).unwrap();
            assert_eq!(device.deals(), 2000 + 4000 * (round + 1));
            assert_ne!(device.0.borrow().locked, [0.25, 0.75], "the lock is off");
        }
        assert_eq!(s.iterations, 10_000);
        assert_eq!(
            s.run_block().unwrap().device,
            "gpu",
            "{:?}",
            s.run_block()
        );
    }
}

/// A launch whose updates do not carry the locked strategy (a device that ignored the lock, or held half of it) is no
/// result: nothing of it is applied.
#[test]
fn a_lock_the_device_ignored_is_never_a_result() {
    for how in [Break::Unlocked, Break::LastUnlocked] {
        let _device = Device::new(Some((1, how)));
        let mut s = hand(0);
        lock(&mut s, 0, true);
        s.choose_device(theta_runtime::device::Wanted::GpuOnly, None).unwrap();
        let e = sample(&mut s, 5000).unwrap_err();
        assert!(e.contains("nodelock"), "{how:?}: {e}");
        assert_eq!(s.iterations, 1024, "{how:?}: only the good launch counts");
    }
}

/// A nodelocked hand is a class of its own for `auto`, decided before the first deal and again when a lock comes in between; without a race
/// of its own it goes by the hand without nodelocks.
#[test]
fn auto_goes_by_the_race_of_locked_hands() {
    let _serial = theta_runtime::tuning::device_test_guard();
    let device = Device::new(None);
    let mut s = hand(0);
    let free = s.gpu_class().key();
    lock(&mut s, 0, true);
    let locked = s.gpu_class().key();
    assert_eq!(
        locked,
        format!(
            "{}+locked{}",
            free.split('+').next().unwrap(),
            &free[free.find('+').unwrap()..]
        )
    );
    let table = serde_json::json!({ free.clone(): "gpu", locked.clone(): "cpu" });
    theta_runtime::tuning::with_override("device", table, || {
        s.choose_device(theta_runtime::device::Wanted::Auto, None).unwrap();
        sample(&mut s, 1000).unwrap();
        assert_eq!(device.deals(), 0, "locked from the start");
        lock(&mut s, 0, false);
        s.choose_device(theta_runtime::device::Wanted::Auto, None).unwrap();
        sample(&mut s, 1000).unwrap();
        assert_eq!(device.deals(), 1000);
        lock(&mut s, 0, true);
        sample(&mut s, 1000).unwrap();
        assert_eq!(device.deals(), 1000, "locked in between");
        let run = s.run_block().unwrap();
        let note = run.device_note.as_deref().unwrap();
        assert!(run.device == "cpu" && note.contains("nodelock"), "{run:?}");
        // The caller knows of locks to come.
        lock(&mut s, 0, false);
        s.choose_device_with_locks(theta_runtime::device::Wanted::Auto, None, true).unwrap();
        sample(&mut s, 1000).unwrap();
        assert_eq!(device.deals(), 1000);
    });
    let table = serde_json::json!({ locked: "gpu" });
    theta_runtime::tuning::with_override("device", table, || {
        lock(&mut s, 0, true);
        s.choose_device(theta_runtime::device::Wanted::Auto, None).unwrap();
        sample(&mut s, 1000).unwrap();
        assert_eq!(device.deals(), 2000, "measured with nodelocks");
    });
    let table = serde_json::json!({ free: "gpu" });
    theta_runtime::tuning::with_override("device", table, || {
        s.choose_device(theta_runtime::device::Wanted::Auto, None).unwrap();
        sample(&mut s, 1000).unwrap();
        assert_eq!(device.deals(), 3000, "by the hand without nodelocks");
    });
}

/// Finding 2: the tree changes between two samplings (an added branch, a pruned action): the next deals walk the new tree.
#[test]
fn a_changed_tree_gets_a_new_plan() {
    use crate::betting::ActionKind;
    use crate::tree::{CheckRules, PostflopRules, TreeRules};
    let device = Device::new(None);
    let mut s = hand(2);
    s.choose_device(theta_runtime::device::Wanted::GpuOnly, None).unwrap();
    sample(&mut s, 2000).unwrap();
    let before = s.nodes.len();
    let rules = TreeRules::General(Default::default());
    let added = s
        .replace_branch(
            0,
            ActionKind::Raise,
            45_000,
            3,
            &rules,
            &PostflopRules::Off,
            CheckRules::app(false),
        )
        .unwrap();
    assert!(s.nodes.len() > before);
    sample(&mut s, 4000).unwrap();
    assert_eq!(device.deals(), 6000);
    assert!(
        s.nodes[added].decision().unwrap().visits() > 0,
        "the new branch was sampled"
    );

    let actions = s.nodes[0].decision().unwrap().children.len();
    s.prune_action(0, actions - 1, true).unwrap();
    assert!(s.nodes.len() < before + 200);
    let visits = |s: &McSolver| s.nodes[0].decision().unwrap().visits();
    let was = visits(&s);
    sample(&mut s, 2000).unwrap();
    assert_eq!((device.deals(), visits(&s) - was), (8000, 2000));
    // The run after the change is the run of a plan made for the changed tree.
    assert_eq!(
        s.gpu_plan().unwrap().nodes.len(),
        s.nodes.len() * NODE_STRIDE
    );
}

/// The plan is kept (and its upload with it) while the tree is the same.
#[test]
fn an_unchanged_tree_keeps_its_plan() {
    let _device = Device::new(None);
    let mut s = hand(0);
    s.choose_device(theta_runtime::device::Wanted::Gpu, None).unwrap();
    let serial = |s: &McSolver| s.gpu().unwrap().plan_serial();
    sample(&mut s, 500).unwrap();
    let first = serial(&s);
    sample(&mut s, 500).unwrap();
    assert_eq!(serial(&s), first);
    s.set_runouts(1);
    sample(&mut s, 500).unwrap();
    assert_ne!(serial(&s), first, "other runouts are another plan");
}

/// Finding 3: a build with a kernel on a machine without a device: `gpu`, `both` and a tuned `auto` run on the CPU and say
/// why; only gpu_only is an error.
#[test]
fn a_missing_device_is_a_refusal_not_a_failure() {
    let _serial = theta_runtime::tuning::device_test_guard();
    let _device = Device::missing();
    // `both` has no split form here: refused with that reason, then as auto.
    for (asked, why) in [
        (theta_runtime::device::Wanted::Gpu, "no device on this machine"),
        (theta_runtime::device::Wanted::Both, "both refused"),
    ] {
        let mut s = hand(0);
        s.choose_device(asked, None).unwrap();
        sample(&mut s, 500).unwrap();
        let run = s.run_block().unwrap();
        assert_eq!(
            (run.device.as_str(), s.iterations),
            ("cpu", 500),
            "{run:?}"
        );
        assert!(run.device_note.as_deref().unwrap().contains(why), "{run:?}");
        assert!(run.gpu_kernel.is_none(), "{run:?}");
    }
    let e = hand(0).choose_device(theta_runtime::device::Wanted::GpuOnly, None).unwrap_err();
    assert!(
        e.starts_with(DEVICE_REFUSED) && e.contains("no device on this machine"),
        "{e}"
    );
    let mut s = hand(0);
    let table = serde_json::json!({ s.gpu_class().key(): "gpu" });
    theta_runtime::tuning::with_override("device", table, || {
        s.choose_device(theta_runtime::device::Wanted::Auto, None).unwrap();
    });
    let run = s.run_block().unwrap();
    assert_eq!(run.device, "cpu", "{run:?}");
    assert!(
        run.device_note
            .as_deref()
            .unwrap()
            .contains("no device on this machine"),
        "{run:?}"
    );
}

/// Finding 5: a launch that failed, did nothing or returned a damaged result is never applied: under `gpu` the CPU deals
/// the rest from the batches that were good, under gpu_only it is an error.
#[test]
fn a_broken_launch_is_never_a_result() {
    for how in BREAKS {
        for good in [0usize, 2] {
            let device = Device::new(Some((good, how)));
            let mut s = hand(0);
            s.choose_device(theta_runtime::device::Wanted::Gpu, None).unwrap();
            sample(&mut s, 5000).unwrap();
            let run = s.run_block().unwrap();
            let gpu = s.gpu().unwrap();
            assert!(
                gpu.failure().is_some(),
                "{how:?} after {good}: taken as a result"
            );
            assert_eq!(gpu.deals(), good as u64 * 1024, "{how:?} after {good}");
            assert_eq!(s.iterations, 5000, "{how:?}: the CPU dealt the rest");
            assert_eq!(run.device, "cpu", "{run:?}");
            assert!(run.gpu_failure.is_some(), "{run:?}");
            assert!(s.ev().iter().all(|v| v.is_finite()), "{how:?}");
            let launches = device.0.borrow().launches.len();
            sample(&mut s, 1000).unwrap();
            assert_eq!(
                device.0.borrow().launches.len(),
                launches,
                "a failed GPU is not tried again"
            );
            drop(device);

            let _device = Device::new(Some((good, how)));
            let mut s = hand(0);
            s.choose_device(theta_runtime::device::Wanted::GpuOnly, None).unwrap();
            let e = sample(&mut s, 5000).unwrap_err();
            assert!(!e.is_empty());
            assert_eq!(
                s.iterations,
                good as u64 * 1024,
                "{how:?}: no CPU deal under gpu_only"
            );
        }
    }
}

/// Finding 11: the batches grow with the hand's deals, counted once (a 32nd of them), in one call or several.
#[test]
fn batches_grow_with_the_deals_counted_once() {
    let device = Device::new(None);
    let mut s = hand(0);
    s.choose_device(theta_runtime::device::Wanted::Gpu, None).unwrap();
    sample(&mut s, 64_000).unwrap();
    let before = device.0.borrow().launches.len();
    sample(&mut s, 10_000).unwrap();
    assert_eq!(device.0.borrow().launches[before], 2000);
}

/// A hand that goes on deals new hands with the same seed: in the next sampling, and after its file was written and read
/// back, however many samplings there were before. No two launches have one key.
#[test]
fn a_hand_that_goes_on_deals_new_hands() {
    let device = Device::new(None);
    let mut s = hand(0);
    for step in 0..5 {
        s.choose_device(theta_runtime::device::Wanted::GpuOnly, None).unwrap();
        sample(&mut s, 3000).unwrap();
        if step == 1 || step == 3 {
            crate::mc::live::read_back(&mut s).unwrap();
        }
    }
    let keys = device.0.borrow().keys.clone();
    let distinct: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!((keys.len(), distinct.len()), (15, 15));
}

/// A reset within a call clears the decisions' counts, not the solver's; a file has the former only. The launches after the
/// reset and those after reading the file back have keys of their own.
#[test]
fn a_reset_and_a_file_do_not_bring_a_launchs_key_back() {
    let device = Device::new(None);
    let mut s = hand(0);
    let compat = s.setup.compat;
    for step in 0..3 {
        s.choose_device(theta_runtime::device::Wanted::GpuOnly, None).unwrap();
        sample(&mut s, 3000).unwrap();
        if step == 0 {
            for node in &mut s.nodes {
                if let crate::mc::NodeKind::Decision(d) = &mut node.kind {
                    d.reset(true, compat);
                }
            }
        } else {
            crate::mc::live::read_back(&mut s).unwrap();
        }
    }
    let keys = device.0.borrow().keys.clone();
    let distinct: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), keys.len());
}

/// However many parts a sampling is done in, it deals the same hands and adds them up the same: on the CPU and on the device, and where the
/// device fails on the way. (Each part started the extra boards of a showdown from new random numbers, and cut the device's batches.)
#[test]
fn a_run_in_parts_is_the_run_in_one() {
    use theta_runtime::device::Wanted;
    let answer = |wanted: Wanted, fails: bool, threads: Option<usize>, part: u64| {
        let _device = Device::new(fails.then_some((3, Break::Error)));
        let mut s = hand(0);
        s.choose_device(wanted, None).unwrap();
        // (A hand that has dealt before: its EVs go on from there.)
        s.sample_deals(1500, threads, 3).unwrap();
        let (mut run, mut parts) = (crate::mc::Stretch::new(20_000, threads, 7), 0);
        while run.left() > 0 {
            s.deal_part(&mut run, part).unwrap();
            parts += 1;
        }
        assert!(part == 20_000 || parts > 3);
        let strategies: Vec<Vec<f64>> = s.nodes.iter().filter_map(|n| n.decision()).flat_map(|d| (0..CLASSES).map(|c| d.average(c))).collect();
        (s.iterations, s.ev(), strategies)
    };
    for (wanted, fails) in [(Wanted::Cpu, false), (Wanted::Gpu, false), (Wanted::Gpu, true)] {
        for threads in [None, Some(1)] {
            let whole = answer(wanted, fails, threads, 20_000);
            assert_eq!(whole.0, 21_500);
            for part in [700, 5000] {
                assert!(answer(wanted, fails, threads, part) == whole, "{wanted:?}, fails {fails}, {threads:?} threads, parts of {part}");
            }
        }
    }
}
