//! The one solve-and-stop loop (`run`) on made-up solves that play a written history: it iterates, checks and stops where the
//! loops it was made from do, and holds its rules. `app`, `many` and `play` below are those loops as they stood on 2026-12-28
//! (theta-study's `run_solver_loop`, `multiway::run::run`, theta-play's `solve_settled`), without what is around them.

use theta_runtime::error::Error;
use std::time::{Duration, Instant};

use theta_postflop::check_timing::{CheckPlan, CheckTiming};
use theta_postflop::convergence::{Ending, Guard, GuardConfig, GuardReport, Limit, State};
use theta_postflop::run::{solve, Grid, Limits, Now, Solve, Why};
use theta_postflop::settle::{spacing, Settle, SettleConfig};

/// A solve whose numbers are written down before.
#[derive(Clone, Default)]
struct Tape {
    done: u64,
    /// How exact it is after i iterations (the last one from then on), and the same once a lock is lifted.
    pct: Vec<f64>,
    lifted: Vec<f64>,
    freq: Vec<f64>,
    unlocks: Vec<u64>,
    lifts: usize,
    /// (iteration, seconds): the stretch that reaches it takes this long.
    slow: Vec<(u64, f64)>,
    /// Cancelled from this iteration on.
    cancel: Option<u64>,
    /// Cancelled by who hears that this iteration is done.
    cancel_when_told: Option<u64>,
    told: bool,
    /// As Play records the root: only at (multiples of this, this) and when due.
    sparse: Option<(u64, u64)>,
    fails_at: Option<u64>,
    short: bool,
    /// Every stretch (iterations after it, whether a check was planned), and every measurement.
    stretches: Vec<(u64, bool)>,
    measured: Vec<u64>,
    progress: Vec<(u64, Option<u64>)>,
}

impl Tape {
    fn step(&mut self, n: u64, planned: bool) {
        let from = self.done;
        self.done += n;
        self.stretches.push((self.done, planned));
        for &(at, s) in &self.slow {
            if from < at && at <= self.done {
                std::thread::sleep(Duration::from_secs_f64(s));
            }
        }
    }
    fn now(&mut self) -> f64 {
        self.measured.push(self.done);
        let tape = if self.lifts > 0 { &self.lifted } else { &self.pct };
        tape[(self.done as usize).min(tape.len() - 1)]
    }
    fn root(&self) -> Vec<Vec<f64>> {
        let f = self.freq[(self.done as usize).min(self.freq.len() - 1)];
        vec![vec![f, 1.0 - f]]
    }
    fn cancel_now(&self) -> bool {
        self.told || self.cancel.is_some_and(|c| self.done >= c)
    }
}

impl Solve for Tape {
    type Fault = Error;
    fn iterations(&self) -> u64 {
        self.done
    }
    fn iterate(&mut self, n: u64, then_check: bool) -> Result<(), Error> {
        assert!(n > 0);
        self.step(n - self.short as u64, then_check);
        if self.fails_at.is_some_and(|f| self.done >= f) { Err("the device is gone".into()) } else { Ok(()) }
    }
    fn measure(&mut self) -> Result<f64, Error> {
        Ok(self.now())
    }
    fn frequencies(&mut self, settle: &Settle) -> Option<Vec<Vec<f64>>> {
        self.sparse.is_none_or(|(n, cap)| (self.done.is_multiple_of(n) || self.done == cap) && settle.due(self.done)).then(|| self.root())
    }
    fn next_change(&self, from: u64) -> Option<u64> {
        self.unlocks.iter().copied().filter(|&u| u >= from).min()
    }
    fn change(&mut self) -> Result<(), Error> {
        self.lifts += 1;
        Ok(())
    }
    fn cancelled(&self) -> bool {
        self.cancel_now()
    }
    fn progress(&mut self, now: &Now) {
        self.progress.push((now.iterations, now.checked.map(f64::to_bits)));
        self.told |= self.cancel_when_told.is_some_and(|c| now.iterations >= c);
    }
}

/// What two loops are compared by: iterations, the number returned, the stretches, the measurements, the guard, the root.
#[derive(Debug, PartialEq)]
struct Seen(u64, u64, Vec<(u64, bool)>, Vec<u64>, String, String);

fn seen(t: &Tape, reached: f64, g: &GuardReport, s: &Settle) -> Seen {
    let e = g.extension.map(|e| (e.limit, e.at_iteration, e.max_iterations, e.spike, e.best));
    let w = g.warning.map(|w| (w.final_pct, w.best_pct, w.best_iteration, w.limit, w.grace_iterations));
    let guard = format!("{:?} {:?} {e:?} {:?} {} {w:?}", g.checks, g.last_state, g.ending, g.grace_iterations);
    Seen(t.done, reached.to_bits(), t.stretches.clone(), t.measured.clone(), guard, format!("{:?} {:?}", s.snapshots(), s.last()))
}

/// The app's loop. `every`: a call's own spacing.
fn app(t: &mut Tape, l: &Limits, every: Option<u64>, settle: &mut Settle) -> Seen {
    let target = l.target.unwrap();
    let (started, start) = (Instant::now(), t.done);
    let secs = || started.elapsed().as_secs_f64();
    let grid = |d: u64| every.unwrap_or_else(|| spacing(d));
    let (mut guard, mut plan) = (Guard::new(l.guard, target), CheckPlan::new(l.timing, target));
    let (mut done, mut cap, mut clock) = (start, l.cap, l.clock);
    let (mut held, mut stale, mut cancelled) = (f64::INFINITY, true, false);
    while done < cap && !(done > start && held <= target && settle.may_stop_at_target()) {
        if t.cancel_now() {
            cancelled = true;
            break;
        }
        if done > start && clock.is_some_and(|c| secs() >= c) {
            if guard.extend(Limit::Time, done, secs(), l.cap, l.clock) {
                cap = guard.iteration_cap(cap);
                clock = guard.time_cap(l.clock);
            } else {
                break;
            }
        }
        let after = done + guard.spacing(grid(done)).min(cap - done);
        if guard.config.on && (after * 4 >= cap * 3 || clock.is_some_and(|c| secs() >= 0.75 * c)) {
            plan.dense();
        }
        let planned = after >= cap || guard.extending() || plan.due(after, after + guard.spacing(grid(after)));
        t.step(after - done, planned);
        done = after;
        stale = !(planned || t.cancel_now() || clock.is_some_and(|c| secs() >= c));
        if stale {
            continue;
        }
        held = t.now();
        let state = guard.record(done, held);
        plan.measured(guard.checks(), guard.spacing(grid(done)));
        if settle.on() {
            settle.record(done, t.root(), state == State::Spike);
        }
        if guard.settled() || (held > target && settle.stop_early(held)) {
            break;
        }
        if done >= cap && held > target && guard.extend(Limit::Iterations, done, secs(), l.cap, l.clock) {
            cap = guard.iteration_cap(cap);
            clock = guard.time_cap(l.clock);
        }
    }
    if stale {
        held = t.now();
    }
    seen(t, held, &guard.finish(done, secs(), cancelled), settle)
}

/// The loop of 3 and more players. `most`: iterations a call takes (a GPU's; the CPU's took one).
fn many(t: &mut Tape, l: &Limits, every: u64, most: u64) -> Seen {
    let new = || Guard::new(l.guard, l.target.unwrap_or(0.0));
    let (mut guard, mut cap, mut next_check, mut last) = (new(), l.cap, None, None);
    let pending = |t: &Tape, from: u64| t.unlocks.iter().copied().filter(|&u| u >= from).min();
    while t.done < cap {
        let now = t.done;
        if pending(t, now) == Some(now) {
            t.lifts += 1;
            guard = new();
        }
        let stop = next_check.unwrap_or((now / every + 1) * every).max(now + 1).min(cap);
        let stop = pending(t, now + 1).map_or(stop, |u| stop.min(u));
        t.step((stop - now).min(most), false);
        let it = t.done;
        let check = match next_check {
            Some(n) => it >= n || it == cap,
            None => it.is_multiple_of(every) || it == l.cap,
        };
        if check {
            let pct = t.now();
            last = Some((it, pct));
            guard.record(it, pct);
            if pending(t, it).is_none() && (l.target.is_some_and(|x| pct <= x) || guard.settled()) {
                break;
            }
            if it >= cap && guard.extend(Limit::Iterations, it, 0.0, l.cap, None) {
                cap = guard.iteration_cap(cap);
            }
            if guard.extending() {
                next_check = Some(it + guard.spacing(every));
            }
        }
    }
    let reached = match last {
        Some((at, x)) if at == t.done => x,
        _ => t.now(),
    };
    seen(t, reached, &guard.finish(t.done, 0.0, false), &Settle::new(SettleConfig::OFF))
}

/// Play's loop.
fn play(t: &mut Tape, l: &Limits, every: u64, settle: &mut Settle) -> Seen {
    let started = Instant::now();
    let (mut now, mut checked) = (f64::NAN, None);
    while t.done < l.cap {
        t.step(1, false);
        if t.done.is_multiple_of(every) || t.done == l.cap {
            now = t.now();
            checked = Some(t.done);
            if settle.on() && settle.due(t.done) {
                settle.record(t.done, t.root(), false);
            }
            if now <= l.target.unwrap() && settle.settled() {
                break;
            }
        }
        if l.clock.is_some_and(|c| started.elapsed().as_secs_f64() >= c) {
            break;
        }
    }
    if checked != Some(t.done) {
        now = t.now();
    }
    // (It kept no list of checks: the measurements say when they were.)
    seen(t, now, &Guard::new(l.guard, 0.0).finish(t.done, 0.0, false), settle)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
    fn unit(&mut self) -> f64 {
        self.next(1 << 40) as f64 / (1u64 << 40) as f64
    }
    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.next(of.len() as u64) as usize]
    }
}

/// Falls as a solve does, with noise, and now and then a spike of some iterations.
fn falling(r: &mut Rng, n: usize) -> Vec<f64> {
    let (from, slope, noise) = (5.0 + 60.0 * r.unit(), 0.6 + r.unit(), 0.3 * r.unit());
    let mut spike = (0usize, 1.0);
    (0..=n)
        .map(|i| {
            if spike.0 == 0 && r.next(60) == 0 {
                spike = (5 + r.next(60) as usize, 3.0 + 30.0 * r.unit());
            }
            spike.0 = spike.0.saturating_sub(1);
            let up = if spike.0 > 0 { spike.1 } else { 1.0 };
            from * ((i + 1) as f64).powf(-slope) * (1.0 + noise * (r.unit() - 0.5)) * up
        })
        .collect()
}

/// A tape and limits, with the edges often: a limit of 0, at or before where it starts, a target exactly on a number.
fn case(r: &mut Rng) -> (Tape, Limits<'static>) {
    let n = 400;
    let pct = falling(r, n);
    let wander = r.unit() * 0.3;
    let t = Tape { done: r.one(&[0, 0, 0, 7, 30, 60]), lifted: falling(r, n), freq: (0..=n).map(|i| 0.4 + wander * r.unit() / (1.0 + i as f64 / 40.0)).collect(), pct, ..Tape::default() };
    let cap = r.one(&[0, 1, 7, 30, 45, 100, 100, 133, 200, 300]);
    let target = r.one(&[Some(0.0), Some(1.0), Some(0.3), Some(0.1), Some(t.pct[60]), Some(t.pct[100])]);
    let mut guard = GuardConfig::for_last_iterate(r.next(3) > 0);
    guard.grace = r.one(&[0.0, 0.25, 0.25, 1.0]);
    (t, Limits { guard, ..Limits::new(cap, target, Grid::Multiples(10)) })
}

#[test]
fn it_stops_where_the_app_s_loop_does() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut why = std::collections::BTreeMap::new();
    for i in 0..20_000 {
        let (mut t, l) = case(&mut r);
        let every = r.one(&[None, None, Some(1), Some(7), Some(25)]);
        let config = match r.next(4) {
            0 => SettleConfig::default_for(l.guard.on),
            1 => SettleConfig::early_for(l.guard.on),
            _ => SettleConfig::OFF,
        };
        let timing = if every.is_some() || config.on { CheckTiming::Fixed } else { r.one(&[CheckTiming::Fixed, CheckTiming::Predict]) };
        t.cancel = (r.next(8) == 0).then(|| r.next(200));
        let steps = |d: u64| every.unwrap_or_else(|| spacing(d));
        let l = Limits { timing, grid: Grid::Steps(&steps), clock: r.one(&[None, None, None, Some(0.0), Some(1e6)]), ..l };
        let (mut a, mut b) = (t.clone(), t);
        let (mut sa, mut sb) = (Settle::new(config), Settle::new(config));
        let e = solve(&mut b, &l, &mut sb).unwrap();
        assert_eq!(seen(&b, e.reached, &e.guard, &sb), app(&mut a, &l, every, &mut sa), "case {i}");
        assert_eq!(b.progress.len(), b.stretches.len(), "case {i}: a word after every stretch");
        *why.entry(format!("{:?}", e.why)).or_insert(0) += 1;
        *why.entry(format!("extended: {}", e.guard.extension.is_some())).or_insert(0) += 1;
    }
    assert!(why.len() == 8 && why.values().all(|&n| n > 50), "every ending is met: {why:?}");
}

#[test]
fn it_stops_where_the_loop_of_3_and_more_players_does() {
    let mut r = Rng(0xD1B5_4A32_D192_ED03);
    let (mut extended, mut lifted) = (0, 0);
    for i in 0..20_000 {
        let (mut t, mut l) = case(&mut r);
        let every = r.one(&[1, 5, 10, 25]);
        l.grid = Grid::Multiples(every);
        l.target = l.target.filter(|_| r.next(4) > 0);
        // An unlock at or past the limit never comes: the solve leaves it out.
        t.unlocks = (0..r.next(3)).map(|_| r.one(&[0, 10, 33, 50, 99, 100, 250])).filter(|&u| u < l.cap).collect();
        let (mut a, mut b) = (t.clone(), t);
        let mut off = Settle::new(SettleConfig::OFF);
        let e = solve(&mut b, &l, &mut off).unwrap();
        b.stretches.iter_mut().for_each(|s| s.1 = false);
        assert_eq!(seen(&b, e.reached, &e.guard, &off), many(&mut a, &l, every, u64::MAX), "case {i}");
        extended += e.guard.extension.is_some() as u32;
        lifted += b.lifts as u32;
    }
    assert!(extended > 500 && lifted > 500, "{extended} extended, {lifted} lifted");
}

#[test]
fn it_stops_where_play_s_loop_does() {
    let mut r = Rng(0xA076_1D64_78BD_642F);
    for i in 0..5_000 {
        let (mut t, mut l) = case(&mut r);
        let every = r.one(&[4, 10]);
        (l.grid, l.stretch, l.guard.on) = (Grid::Multiples(every), 1, false);
        l.clock = r.one(&[None, None, None, Some(0.0)]);
        t.sparse = Some((every, l.cap));
        let config = if r.next(2) == 0 { SettleConfig::default_for(false) } else { SettleConfig::OFF };
        let (mut a, mut b) = (t.clone(), t);
        let (mut sa, mut sb) = (Settle::new(config), Settle::new(config));
        let e = solve(&mut b, &l, &mut sb).unwrap();
        b.stretches.iter_mut().for_each(|s| s.1 = false);
        let none = GuardReport { checks: vec![], ..e.guard };
        assert_eq!(seen(&b, e.reached, &none, &sb), play(&mut a, &l, every, &mut sa), "case {i}");
    }
}

fn flat(pct: f64) -> Tape {
    Tape { pct: vec![pct], lifted: vec![pct], freq: vec![0.5], ..Tape::default() }
}

fn run(t: &mut Tape, l: &Limits) -> Result<(u64, Why, f64), Error> {
    solve(t, l, &mut Settle::new(SettleConfig::OFF)).map(|e| (e.iterations, e.why, e.reached))
}

#[test]
fn the_edges() {
    let l = |cap, target| Limits::new(cap, target, Grid::Multiples(10));
    assert_eq!(run(&mut flat(0.5), &l(100, Some(1.0))), Ok((10, Why::Target, 0.5)), "at the first check");
    assert_eq!(run(&mut flat(0.5), &l(100, Some(0.5))), Ok((10, Why::Target, 0.5)), "exactly on the bound");
    assert_eq!(run(&mut flat(0.5), &l(25, None)), Ok((25, Why::Iterations, 0.5)), "no target");
    assert_eq!(run(&mut Tape { pct: (0..=25).map(|i| 25.0 - i as f64).collect(), ..flat(0.0) }, &l(25, Some(0.0))), Ok((25, Why::Target, 0.0)), "at the limit");
    let mut none = flat(0.5);
    assert_eq!(run(&mut none, &l(0, Some(1.0))), Ok((0, Why::Iterations, 0.5)), "a limit of 0");
    assert_eq!((none.stretches.len(), none.measured), (0, vec![0]), "and its number is measured");
    // One that is good enough already goes on to its first check, as before (the app looks before it calls).
    assert_eq!(run(&mut Tape { done: 33, ..flat(0.5) }, &l(100, Some(1.0))), Ok((40, Why::Target, 0.5)));
    // A target does not count before an unlock, nor an unlock at a check for the check before it.
    let mut u = Tape { unlocks: vec![20], lifted: vec![0.7], ..flat(0.5) };
    assert_eq!((run(&mut u, &l(100, Some(1.0))), u.lifts), (Ok((30, Why::Target, 0.7)), 1));
    let mut u = Tape { cancel: Some(17), ..flat(0.5) };
    assert_eq!((run(&mut u, &l(100, None)), u.measured), (Ok((20, Why::Cancelled, 0.5)), vec![10, 20]));
}

#[test]
fn a_clock_stops_inside_a_stretch_of_checks_and_measures_what_it_returns() {
    let l = Limits { clock: Some(0.4), stretch: 1, ..Limits::new(1000, Some(0.0), Grid::Multiples(10)) };
    let mut t = Tape { pct: (0..=1000).map(|i| 1000.0 - i as f64).collect(), slow: vec![(37, 0.5)], ..flat(0.0) };
    let e = solve(&mut t, &l, &mut Settle::new(SettleConfig::OFF)).unwrap();
    assert_eq!((e.iterations, e.why, e.reached), (37, Why::Time, 963.0));
    assert_eq!(t.measured, [10, 20, 30, 37]);
    // The clock alone makes it a check: told and listed as one, not a number taken at the end.
    assert_eq!(e.guard.checks.last().map(|c| (c.iteration, c.pct)), Some((37, 963.0)));
    assert_eq!(t.progress.last(), Some(&(37, Some(963f64.to_bits()))));
}

/// A steady fall: with predicted checks the loop leaves most of them out.
fn steady() -> Tape {
    Tape { pct: (0..=2000).map(|i| 100.0 / (i as f64 + 1.0)).collect(), lifted: vec![0.5], ..flat(0.0) }
}

/// A cancel that comes after a stretch without a check, from who was just told of it: nothing is checked any more, and the number is that of the
/// strategy returned all the same.
#[test]
fn a_cancel_between_two_checks_measures_what_it_returns() {
    let grid = |d: u64| spacing(d);
    let l = Limits { timing: CheckTiming::Predict, ..Limits::new(1000, Some(0.12), Grid::Steps(&grid)) };
    let mut whole = steady();
    run(&mut whole, &l).unwrap();
    let between: Vec<u64> = whole.progress.iter().filter(|p| p.1.is_none()).map(|p| p.0).collect();
    assert!(between.len() > 3, "{:?}", whole.progress);
    for at in between {
        let mut t = Tape { cancel_when_told: Some(at), ..steady() };
        assert_eq!(run(&mut t, &l), Ok((at, Why::Cancelled, 100.0 / (at as f64 + 1.0))));
        assert_eq!((t.measured.last(), t.progress.last()), (Some(&at), Some(&(at, None))));
    }
}

/// What was seen before a change of the game says nothing of the game after it.
#[test]
fn a_change_of_the_game_starts_the_looking_anew() {
    // Predicted checks: the next grid point after it is looked at, however far off the next look was.
    let grid = |d: u64| spacing(d);
    let l = Limits { timing: CheckTiming::Predict, ..Limits::new(1000, None, Grid::Steps(&grid)) };
    let l = Limits { target: Some(0.12), ..l };
    let mut whole = steady();
    run(&mut whole, &l).unwrap();
    let (skipped, after) = whole.progress.windows(2).find(|w| w[0].1.is_none() && w[1].1.is_none()).map(|w| (w[0].0, w[1].0)).unwrap();
    let mut t = Tape { unlocks: vec![skipped + 1], ..steady() };
    run(&mut t, &l).unwrap();
    let next = t.progress.iter().find(|p| p.0 > skipped + 1).unwrap();
    assert_eq!(*next, (after, Some(0.5f64.to_bits())), "{:?}", t.progress);
    // The settled root: three checks of the new game, not two of the old one and one of the new.
    let config = SettleConfig { window: 3, span: 0.0, min_iterations: 0, ..SettleConfig::default_for(false) };
    let mut settle = Settle::new(config);
    let mut t = Tape { unlocks: vec![100], ..flat(0.5) };
    let e = solve(&mut t, &Limits::new(1000, Some(1.0), Grid::Multiples(10)), &mut settle).unwrap();
    assert_eq!((e.iterations, e.why, settle.snapshots()[0].iteration), (130, Why::Target, 110));
}

/// The clock runs out in a spike: the guard goes on, and says how that ended.
#[test]
fn a_clock_in_a_spike_is_extended_once() {
    let steps = |_: u64| 10;
    for (back, grace, ending) in [(80, 10.0, Ending::Recovered), (900, 1.0, Ending::GraceExhausted)] {
        let pct = (0..=1000).map(|i| if (45..back).contains(&i) { 9.0 } else { 0.5 }).collect();
        let t = Tape { pct, slow: vec![(50, 0.4), (70, 0.4)], ..flat(0.0) };
        let guard = GuardConfig { grace, ..GuardConfig::for_last_iterate(true) };
        let l = Limits { clock: Some(0.3), guard, ..Limits::new(1000, Some(0.1), Grid::Steps(&steps)) };
        let (mut a, mut b) = (t.clone(), t);
        let mut off = Settle::new(SettleConfig::OFF);
        let e = solve(&mut b, &l, &mut off).unwrap();
        assert_eq!((e.guard.ending, e.guard.extension.map(|x| (x.limit, x.at_iteration))), (Some(ending), Some((Limit::Time, 50))));
        assert_eq!(seen(&b, e.reached, &e.guard, &off), app(&mut a, &l, Some(10), &mut Settle::new(SettleConfig::OFF)));
    }
}

#[test]
fn a_number_that_is_none_is_an_error() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for (cap, target) in [(100, Some(1.0)), (100, None), (0, Some(1.0))] {
            let mut t = flat(bad);
            assert!(run(&mut t, &Limits::new(cap, target, Grid::Multiples(10))).unwrap_err().to_string().contains("not a finite number"));
            assert_eq!(t.measured.len(), 1, "at the first check");
        }
    }
}

/// After a fault the loop asks nothing more: no iteration, no number of rows a device left half written.
#[test]
fn a_fault_ends_the_run_at_once() {
    let l = Limits::new(100, Some(0.1), Grid::Multiples(10));
    let mut t = Tape { fails_at: Some(30), ..flat(0.5) };
    assert_eq!(run(&mut t, &l), Err("the device is gone".into()));
    assert_eq!((t.done, t.measured), (30, vec![10, 20]));
    let mut t = Tape { short: true, ..flat(0.5) };
    assert!(run(&mut t, &l).unwrap_err().to_string().contains("at iteration 9 where 10 was asked for"));
    assert!(t.measured.is_empty());
}
