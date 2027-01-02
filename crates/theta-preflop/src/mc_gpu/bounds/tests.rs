//! The proof against broken plans, one per kind of index, and against the kernel itself: `mc.metal` compiled as C++ with the address
//! sanitizer, every buffer exactly as long as [`Proven::admit`] asks for.

use super::super::accuracy;
use super::super::reference::run;
use super::super::tests::{CppShim, plan_of, sanitizer};
use super::*;

const LAUNCH: Launch = Launch {
    key: [3, 5],
    deals: 200,
    capacity: 20_000,
};

fn snapshot(plan: &Plan) -> Snapshot {
    Snapshot {
        regrets: vec![0.0; plan.reg_len],
        pexp: vec![0.0; plan.node_count()],
    }
}

fn refusal(plan: &Plan, snap: &Snapshot, launch: &Launch) -> Option<String> {
    Proven::of(plan)
        .and_then(|p| p.admit(plan, snap, launch))
        .err()
        .map(|why| why.to_string())
}

/// Changes a word of the first end with a showdown.
fn in_an_end(plan: &mut Plan, word: usize, value: u32) {
    let at = (0..plan.node_count())
        .map(|i| i * NODE_STRIDE)
        .find(|&at| plan.nodes[at] & 0xFF == END && plan.nodes[at + 1] >= 2)
        .unwrap();
    plan.nodes[at + word] = value;
}

/// One broken plan per kind of index the kernel forms from the plan, each refused with its reason. `leaves`: the kernel, run on it
/// all the same, goes outside a buffer (the sanitizer ends it), so the refusal is no formality.
#[test]
fn broken_plans_are_refused() {
    let (_, plan) = plan_of(&accuracy::spots(true)[0], 16);
    let snap = snapshot(&plan);
    assert_eq!(refusal(&plan, &snap, &LAUNCH), None);
    type Edit = fn(&mut Plan);
    let cases: [(&str, bool, Edit); 27] = [
        ("child", true, |p| p.kids[0] = 1 << 27),
        ("child", false, |p| p.kids[0] = 0),
        ("children", true, |p| p.nodes[2] = 1 << 28),
        ("children", false, |p| p.nodes[2] = u32::MAX),
        ("actions", true, |p| p.nodes[1] |= 200),
        ("actions", false, |p| p.nodes[1] &= !0xFF),
        ("actor", true, |p| p.nodes[1] |= 200 << 8),
        ("flags", false, |p| p.nodes[0] |= 1 << 11),
        // A nodelock's longer rows that nobody counted, and its flag beside the rule for regrets.
        ("regrets", false, |p| p.nodes[0] |= FLAG_GIVEN),
        ("flags", false, |p| {
            p.nodes[0] |= FLAG_GIVEN | FLAG_FOLD_DESPITE_CHECK
        }),
        ("regrets at", true, |p| p.nodes[3] = 1 << 28),
        ("regrets", false, |p| p.reg_len -= 1),
        ("kind 2", false, |p| in_an_end(p, 0, 2)),
        ("players", true, |p| in_an_end(p, 1, 2000)),
        ("players at", true, |p| in_an_end(p, 2, 1 << 28)),
        ("equities", true, |p| in_an_end(p, 3, 1 << 28)),
        ("players or order", true, |p| {
            p.ends.iter_mut().for_each(|w| *w = 1 << 20)
        }),
        ("combo 7", true, |p| {
            // Just past the scratch, where the sanitizer looks: word 48 of a set.
            (0..COMBOS).for_each(|c| p.combos[3 * c] = 48 * 32);
            p.combos[..21].copy_from_slice(&[0, 1, 0].repeat(7));
        }),
        ("combo 0", true, |p| {
            (0..COMBOS).for_each(|c| p.combos[3 * c + 2] = 1 << 28)
        }),
        ("tables have the wrong size", false, |p| {
            p.combos.truncate(3 * COMBOS - 3)
        }),
        ("tables have the wrong size", false, |p| {
            p.evtab.truncate(EVTAB - 1)
        }),
        ("hash offset 0", true, |p| {
            // Just past the table (17 bits of index): 4 GB away, macOS's sanitizer finds other mapped memory and says nothing.
            p.hashoff.iter_mut().for_each(|w| *w |= 1 << 18)
        }),
        ("seats", true, |p| p.seats = 40),
        ("runouts", true, |p| p.runouts = 200),
        ("stack holds", false, |p| p.dmax -= 1),
        ("stack depth", false, |p| p.dmax = MAX_DEPTH + 1),
        ("actions at most", false, |p| p.amax = MAX_ACTIONS + 1),
    ];
    let mut shim = sanitizer().and_then(CppShim::with);
    if let Some(s) = shim.as_mut() {
        s.unproven = true;
        s.run(&plan, &snap, &LAUNCH).unwrap();
    }
    for (what, leaves, edit) in cases {
        let mut p = plan.clone();
        edit(&mut p);
        let why = refusal(&p, &snap, &LAUNCH).unwrap_or_else(|| panic!("{what}: not refused"));
        assert!(why.contains(what), "{what}: {why}");
        if let Some(s) = shim.as_mut().filter(|_| leaves) {
            assert!(s.run(&p, &snap, &LAUNCH).is_err(), "{what}: stays inside");
        }
    }
}

/// What changes per launch: the snapshot, the 32-bit products, the grid, the log's counter, and the plan after its upload.
#[test]
fn broken_launches_are_refused() {
    let (_, plan) = plan_of(&accuracy::spots(true)[0], 8);
    let (snap, proven) = (snapshot(&plan), Proven::of(&plan).unwrap());
    let refused = |plan: &Plan, snap: &Snapshot, launch: Launch, what: &str| {
        let why = proven.admit(plan, snap, &launch).unwrap_err();
        assert!(why.to_string().contains(what), "{what}: {why}");
    };
    let with = |deals: u32, capacity: u32| Launch {
        deals,
        capacity,
        ..LAUNCH
    };
    refused(&plan, &snap, with(0, 64), "a launch of 0 deals");
    refused(&plan, &snap, with(65_535 * 64 + 1, 64), "a launch of");
    let most = u32::MAX / plan.stride() as u32;
    proven.admit(&plan, &snap, &with(64, most)).unwrap();
    refused(&plan, &snap, with(64, most + 1), "past 32 bits");
    let heavy = Proven {
        updates: u32::MAX / 64 + 1,
        ..proven.clone()
    };
    let why = heavy.admit(&plan, &snap, &with(64, 64)).unwrap_err();
    assert!(why.to_string().contains("could wrap"), "{why}");
    let mut short = snap.clone();
    short.regrets.pop();
    refused(&plan, &short, LAUNCH, "snapshot");
    let mut short = snap.clone();
    short.pexp.pop();
    refused(&plan, &short, LAUNCH, "snapshot");
    // A nodelock's row that is no strategy: nothing to play, a share over 1, a negative zero, an exploration past 1.
    let (s, locked) = plan_of(&accuracy::locked_spots()[0], 8);
    let rows = s.gpu_snapshot_for_tests(&locked);
    let proof = Proven::of(&locked).unwrap();
    proof.admit(&locked, &rows, &LAUNCH).unwrap();
    let n = (locked.nodes[1] & 0xFF) as usize;
    for (at, value) in [(0, f32::NAN), (1, 1.5), (0, -0.0), (n, 1.5)] {
        let mut wrong = rows.clone();
        wrong.regrets[at] = value;
        assert!(
            proof.admit(&locked, &wrong, &LAUNCH).is_err(),
            "{value} at {at}"
        );
    }
    let mut wrong = rows.clone();
    wrong.regrets[..n].fill(0.0);
    let why = proof.admit(&locked, &wrong, &LAUNCH).unwrap_err();
    assert!(why.to_string().contains("no strategy"), "{why}");
    // The tables on the device are the old plan's: a plan changed since is refused whether or not it would pass by itself.
    let edits: [fn(&mut Plan); 9] = [
        |p| p.serial += 1,
        |p| p.seats -= 1,
        |p| p.amax += 1,
        |p| p.dmax += 1,
        |p| p.runouts += 1,
        |p| p.inv_runouts = 2.0,
        |p| p.sampling = PRUNED - p.sampling,
        |p| p.kids.push(0),
        |p| p.eq.push(0.0),
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        let mut p = plan.clone();
        edit(&mut p);
        let why = proven.admit(&p, &snap, &LAUNCH).unwrap_err();
        assert!(why.to_string().contains("not the one"), "edit {i}: {why}");
    }
}

/// Every buffer a word too short is refused, by name.
#[test]
fn a_short_buffer_is_refused() {
    let (_, plan) = plan_of(&accuracy::spots(true)[0], 8);
    let snap = snapshot(&plan);
    let proven = Proven::of(&plan).unwrap();
    let admit = || proven.admit(&plan, &snap, &LAUNCH).unwrap();
    let need = admit().need;
    // What passes launches with the plan's numbers.
    let go = admit().fits(&need).unwrap();
    assert_eq!(go.sizes, Sizes::of(&plan));
    assert_eq!(
        (go.key, go.deals, go.capacity, go.stride as usize),
        (LAUNCH.key, LAUNCH.deals, LAUNCH.capacity, plan.stride())
    );
    type Edit = fn(&mut Buffers);
    let short: [(&str, Edit); 12] = [
        ("nodes", |b| b.nodes -= 1),
        ("kids", |b| b.kids -= 1),
        ("ends", |b| b.ends -= 1),
        ("eq", |b| b.eq -= 1),
        ("combos", |b| b.combos -= 1),
        ("evtab", |b| b.evtab -= 1),
        ("hashoff", |b| b.hashoff -= 1),
        ("regrets", |b| b.regrets -= 1),
        ("pexp", |b| b.pexp -= 1),
        ("ev", |b| b.ev -= 1),
        ("log", |b| b.log -= 1),
        ("ctl", |b| b.ctl -= 1),
    ];
    for (what, edit) in short {
        let mut b = need;
        edit(&mut b);
        let why = admit().fits(&b).unwrap_err();
        assert!(why.to_string().contains(&format!("`{what}`")), "{why}");
    }
}

/// A plan changed after `prepare` with its serial kept is not launched on a device (it was, until 2026-12-24).
#[cfg(feature = "gpu-cubecl")]
#[test]
fn a_plan_changed_after_its_upload_is_not_launched() {
    let Ok(mut b) = cubecl_backend::CubeclBackend::new() else {
        return;
    };
    let (_, mut plan) = plan_of(&accuracy::spots(true)[0], 8);
    let snap = snapshot(&plan);
    b.prepare(&plan).unwrap();
    b.run(&plan, &snap, &LAUNCH).unwrap();
    plan.seats = 10;
    let why = b.run(&plan, &snap, &LAUNCH).unwrap_err();
    assert!(why.to_string().contains("not the one"), "{why}");
}

/// The kernel under the sanitizer on whole plans, with the regrets of a run: 3 players to a full table of [`MAX_SEATS`], 1 and
/// [`MAX_RUNOUTS`] runouts, every sampling mode. No index leaves a buffer of the proven length or an array of the thread.
#[test]
fn the_kernel_stays_inside_what_is_proven() {
    let Some(mut shim) = sanitizer().and_then(CppShim::with) else {
        return;
    };
    let mut spots = accuracy::kernel_spots();
    let mut full = accuracy::spots(true).remove(0);
    let bb = full.setup.big_blind;
    let ante = full.setup.ante_type;
    full.setup = crate::betting::HandSetup::new(vec![10 * bb; MAX_SEATS], bb, bb / 2, bb);
    full.setup.ante_type = ante;
    full.name = "a full table".into();
    spots.push(full);
    for spot in spots {
        for runouts in [1, MAX_RUNOUTS] {
            let (mut s, plan) = plan_of(&spot, runouts);
            s.run_gpu(&mut reference::Reference, &plan, 2000, 5)
                .unwrap();
            let mut snap = s.gpu_snapshot_for_tests(&plan);
            for sampling in [PLAIN, EXPLORE, PRUNED] {
                let plan = Plan {
                    sampling,
                    ..plan.clone()
                };
                // Explored often: every action of every decision is reached.
                snap.pexp.iter_mut().for_each(|p| *p = 0.5);
                let launch = Launch {
                    deals: 300,
                    ..LAUNCH
                };
                let out = shim.run(&plan, &snap, &launch).unwrap();
                assert_eq!(out.fault & !FAULT_LOG, 0, "{}", spot.name);
            }
        }
    }
}

/// [`updates`] is an upper bound of what deals really write, and not a loose one on small trees.
#[test]
fn a_deal_writes_at_most_what_the_bound_says() {
    for spot in accuracy::kernel_spots() {
        let (_, plan) = plan_of(&spot, 1);
        let mut snap = snapshot(&plan);
        snap.pexp.iter_mut().for_each(|p| *p = 0.5);
        let plan = Plan {
            sampling: EXPLORE,
            ..plan
        };
        let bound = updates(&plan);
        assert!(bound <= plan.decisions() as u32, "{}", spot.name);
        let launch = Launch {
            deals: 3000,
            capacity: 3000 * bound,
            ..LAUNCH
        };
        let out = run(&plan, &snap, &launch);
        let mut per_deal = vec![0u32; 3000];
        for e in out.entries.chunks(plan.stride()) {
            per_deal[e[1] as usize] += 1;
        }
        let most = *per_deal.iter().max().unwrap();
        eprintln!(
            "{}: at most {most} updates, bound {bound}, {} decisions",
            spot.name,
            plan.decisions()
        );
        assert!(most <= bound && out.fault == 0, "{}", spot.name);
    }
}

/// The layout the proof reasons about is the kernels' own, in both sources.
#[test]
fn the_kernels_have_the_proofs_constants() {
    let (cube, metal) = (
        include_str!("../cubecl_backend.rs"),
        include_str!("../mc.metal"),
    );
    for (name, at, _) in SCRATCH {
        assert!(
            cube.contains(&format!("\nconst {name}: usize = {at};")),
            "{name}"
        );
        assert!(
            metal.contains(&format!("\n#define {name} {at}\n")),
            "{name}"
        );
    }
    assert!(cube.contains("const FIELDS: usize = 10;") && metal.contains("#define FIELDS 10\n"));
    for source in [cube, metal] {
        assert!(source.contains("111_541u32 ^ r") || source.contains("111541u ^ r"));
    }
    // The table of today, as the plan carries it.
    let (_, plan) = plan_of(&accuracy::spots(true)[0], 1);
    let largest = (0..1u32 << 24)
        .step_by(4097)
        .chain((0..64).map(|k| k << 18 | 0x3FFFF))
        .map(|sig| (sig ^ plan.hashoff[(sig >> 18) as usize]) >> 1)
        .max();
    assert!((largest.unwrap() as usize) < EVTAB);
}

/// What the proof costs: `cargo test --profile fast-test -p theta-preflop --lib the_proof_costs -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn the_proof_costs() {
    let mut spots = accuracy::spots(false);
    spots.retain(|s| !s.name.contains("reg0125"));
    for spot in spots {
        let (s, plan) = plan_of(&spot, 8);
        let snap = s.gpu_snapshot_for_tests(&plan);
        let launch = Launch {
            deals: 16_384,
            capacity: 16_384 * 16,
            ..LAUNCH
        };
        let us = |f: &dyn Fn()| {
            let mut t: Vec<f64> = (0..101)
                .map(|_| {
                    let t = std::time::Instant::now();
                    f();
                    t.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            t.sort_by(f64::total_cmp);
            t[50]
        };
        let proven = Proven::of(&plan).unwrap();
        let of = us(&|| assert!(Proven::of(&plan).is_ok()));
        let old_plan = us(&|| plan.check().unwrap());
        let admit = us(&|| assert!(proven.admit(&plan, &snap, &launch).is_ok()));
        let old_snap = us(&|| snap.check(&plan).unwrap());
        eprintln!(
            "{}: {} nodes; per upload {of:.0} us (Plan::check alone {old_plan:.0}); per launch {admit:.1} us (Snapshot::check alone {old_snap:.1})",
            spot.name,
            plan.node_count()
        );
    }
}

/// The words asked for, against numbers written out here: buffers are made from them and compared with them, so a wrong one would
/// certify itself.
#[test]
fn the_words_asked_for_are_the_kernels() {
    let (_, plan) = plan_of(&accuracy::spots(true)[0], 8);
    let (seats, nodes) = (3, plan.nodes.len() / 4);
    let last = |f: &dyn Fn(&[u32]) -> usize| plan.nodes.chunks(4).map(f).max().unwrap();
    let need = Proven::of(&plan)
        .and_then(|p| p.admit(&plan, &snapshot(&plan), &LAUNCH))
        .unwrap()
        .need;
    assert_eq!(
        (plan.seats, need.nodes, need.pexp),
        (seats, 4 * nodes, nodes)
    );
    assert_eq!((need.combos, need.evtab, need.hashoff), (3978, 131_072, 64));
    // One past the last word the last deal and the last entry write: 200 deals, 20,000 entries of 3 words and two rows.
    assert_eq!((need.ev, need.ctl), (199 * seats + 2 + 1, 2));
    assert_eq!(need.log, 19_999 * plan.stride() + 3 + 2 * plan.amax);
    // One past the furthest word a node points at.
    let decision = |w: &[u32]| w[0] & 0xFF == DECISION;
    let n = |w: &[u32]| (w[1] & 0xFF) as usize;
    assert!(need.kids >= last(&|w| if decision(w) { w[2] as usize + n(w) } else { 0 }));
    assert!(
        need.ends
            >= last(&|w| if decision(w) {
                0
            } else {
                w[2] as usize + 2 * n(w)
            })
    );
    assert!(
        need.regrets
            >= last(&|w| if decision(w) {
                w[3] as usize + 168 * n(w) + n(w)
            } else {
                0
            })
    );
    assert!(
        need.eq
            >= last(&|w| if decision(w) {
                0
            } else {
                w[3] as usize + 3usize.pow(n(w) as u32 - 1) * seats
            })
    );
}

/// [`updates`] against the most entries any choice of the walk's draws can write, counted from the walk itself, on trees where every
/// decision may value its first action as a first walk too.
#[test]
fn the_update_bound_covers_every_draw() {
    fn most(p: &Plan, node: u32, of: Option<u32>) -> u32 {
        let w = &p.nodes[node as usize * NODE_STRIDE..][..NODE_STRIDE];
        if w[0] & 0xFF != DECISION {
            return 0;
        }
        let (n, actor) = ((w[1] & 0xFF) as usize, w[1] >> 8);
        let kids = &p.kids[w[2] as usize..][..n];
        let max = |who| kids.iter().map(|&k| most(p, k, who)).max().unwrap();
        match of {
            // The first walk: the sampled action as itself, and the first one when the draw says so.
            None => (0..n)
                .flat_map(|sampled| {
                    [
                        (sampled, false),
                        (sampled, w[0] & FLAG_CHECK_CONTINUES != 0),
                    ]
                })
                .map(|(sampled, first)| {
                    let one = |(a, &k): (usize, &u32)| {
                        most(p, k, (a != sampled && !(first && a == 0)).then_some(actor))
                    };
                    1 + kids.iter().enumerate().map(one).sum::<u32>()
                })
                .max()
                .unwrap(),
            Some(player) if player == actor => {
                let own: u32 = kids.iter().map(|&k| most(p, k, of)).sum();
                (1 + own).max(max(of))
            }
            Some(_) => max(of),
        }
    }
    for spot in accuracy::kernel_spots() {
        let (_, mut plan) = plan_of(&spot, 1);
        for flagged in [false, true] {
            if flagged {
                let words = plan.nodes.chunks_mut(NODE_STRIDE);
                words
                    .filter(|w| w[0] & 0xFF == DECISION)
                    .for_each(|w| w[0] |= FLAG_CHECK_CONTINUES);
            }
            plan.check().unwrap();
            let (real, bound) = (most(&plan, 0, None), updates(&plan));
            assert!(
                real <= bound,
                "{}: {real} updates, bound {bound}",
                spot.name
            );
        }
    }
}
