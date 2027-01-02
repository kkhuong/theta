//! The proof against broken batches, one per kind of index, against a count of every index the searches form, and against the kernel itself:
//! `fgs.metal` compiled as C++ with the address sanitizer, every buffer exactly as long as [`admit`] asks for.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::super::tests::CppShim;
use super::*;

/// The Metal source as C++, where an index outside a buffer ends the program.
fn sanitized(edit: impl Fn(&str) -> String) -> Option<CppShim> {
    let mut flags = vec!["-O1", "-ffp-contract=off"];
    flags.extend(crate::mc_gpu::tests::sanitizer()?);
    CppShim::edited(&flags, edit)
}

fn table() -> &'static Tables {
    tables().unwrap()
}

/// `hands` hands of `n` players: made-up equities, and thresholds at both ends of their range, forced or free.
fn groups(shape: &Shape, hands: usize) -> Vec<Group> {
    let lanes = LANES as usize;
    (0..hands.div_ceil(lanes))
        .map(|k| {
            let mut g = Group::new(shape);
            g.lanes = (hands - k * lanes).min(lanes);
            let mut x = 0x2545_F491_4F6C_DD1Du64 ^ (k as u64) << 7 ^ shape.n as u64;
            let mut next = || {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x
            };
            g.eq.iter_mut().for_each(|e| *e = (next() % 1000) as f64);
            for (at, t) in g.thr.iter_mut().enumerate() {
                let push_of_the_last_seat = at / lanes == shape.n - 1;
                *t = [0, TOP, TOP, (next() % 169) as u32][(next() % 4) as usize]
                    | if next() % 4 == 0 || push_of_the_last_seat {
                        FIXED
                    } else {
                        0
                    };
            }
            g
        })
        .collect()
}

fn refusal(t: &Tables, shape: &Shape, groups: &[Group], rounds: &[Round]) -> Option<String> {
    admit(t, &Batch { shape, groups }, rounds).err().map(|why| why.to_string())
}

/// Every number of players and every number of rounds FGS uses passes.
#[test]
fn what_theta_makes_is_admitted() {
    for n in 2..=15 {
        let shape = Shape::new(n);
        let some = rounds(50);
        assert_eq!(refusal(table(), &shape, &groups(&shape, 33), &some), None);
    }
    // To the longest run a depth asks for and far past it: the clamp never touches an average.
    for depth in 0..10 {
        rounds_settle(&rounds(Calculator::iterations(depth))).unwrap();
    }
    rounds_settle(&rounds(5000)).unwrap();
    rounds_settle(&[HALF]).unwrap();
}

/// Walks every index the kernels form from the index table, for every search of `shape`, with checked arithmetic: an index outside, or a
/// difference below 0, is an error. Written from the kernels' loops, not from [`shape`](super::shape).
fn walk(s: &Shape) -> Result<(), Error> {
    let (n, ix) = (s.n, &s.ix);
    let read = |at: usize| ix.get(at).map(|&w| w as usize).ok_or_else(|| err!("ix[{at}]"));
    let less = |a: usize, b: usize| a.checked_sub(b).ok_or_else(|| err!("{a} - {b}"));
    let search = |x: usize| (x < s.searches).then_some(x).ok_or_else(|| err!("search {x}"));
    let end = |e: usize| (e < s.size).then_some(()).ok_or_else(|| err!("equity {e}"));
    let three_way = |player: usize, slot: usize| -> Result<(), Error> {
        let e = (n + 3 * s.pairs + 13 * less(less(slot, n)?, s.pairs)?) * n + player * 13;
        for perm in 0..6 {
            for m in 0..13 {
                if read(2 * n * n + perm * 13 + m)? > 13 {
                    return Err(err!("a triple's row"));
                }
                end(e + m)?;
            }
        }
        Ok(())
    };
    let after_call = |player: usize, i: usize, jj: usize, skip: usize| -> Result<(), Error> {
        let pair = less(read(i * n + jj)?, n)?;
        end((n + 3 * pair) * n + player * 3 + 2)?;
        let j = i + jj + 1;
        for k in j + skip + 1..n {
            let over = search(read(n * n + i * n + jj)? + (k - j - 1))?;
            three_way(player, over)?;
        }
        Ok(())
    };
    let after_push = |player: usize, i: usize, skip: usize| -> Result<(), Error> {
        end(i * n + player)?;
        for jj in skip..less(n, i + 1)?.max(skip) {
            search(read(i * n + jj)?)?;
            after_call(player, i, jj, 0)?;
        }
        Ok(())
    };
    let value = |player: usize, seat: usize| -> Result<(), Error> {
        end((n - 1) * n + player)?;
        (seat..n - 1).try_for_each(|x| after_push(player, x, 0))
    };
    for p in 0..n {
        value(p, 0)?;
    }
    for x in 0..s.searches {
        let def = read(2 * n * n + 78 + x)?;
        let (kind, i, jj, kk) = (def & 3, def >> 2 & 15, def >> 6 & 15, def >> 10 & 15);
        search(i)?;
        // `moved`.
        let overs = |r: usize, c: usize, from: usize| -> Result<(), Error> {
            search(read(r * n + c)?)?;
            let first = read(n * n + r * n + c)?;
            (from..less(n, r + c + 2)?).try_for_each(|k| search(first + k).map(|_| ()))
        };
        match kind {
            0 => {
                for r in i..n - 1 {
                    (0..n - r - 1).try_for_each(|c| overs(r, c, 0))?;
                }
                value(i, i + 1)?;
                after_push(i, i, 0)?;
            }
            1 => {
                (jj..less(n, i + 1)?).try_for_each(|c| overs(i, c, 0))?;
                after_push(i + jj + 1, i, jj + 1)?;
                after_call(i + jj + 1, i, jj, 0)?;
            }
            _ => {
                overs(i, jj, kk)?;
                after_call(i + jj + kk + 2, i, jj, kk + 1)?;
                three_way(i + jj + kk + 2, search(read(n * n + i * n + jj)? + kk)?)?;
            }
        }
    }
    Ok(())
}

/// The proof accepts no index table that a full walk of the loops would leave: each word of it changed, 2 to 7 players; and every
/// table [`Shape::new`] makes passes both.
#[test]
fn the_index_table_is_judged_as_the_loops_read_it() {
    for n in 2..=15 {
        let s = Shape::new(n);
        shape(&s).unwrap();
        walk(&s).unwrap();
    }
    let (mut refused, mut left) = (0, 0);
    for n in 2..=7 {
        let good = Shape::new(n);
        for at in 0..good.ix.len() {
            for new in [
                0,
                1,
                good.ix[at] + 1,
                good.searches as u32,
                1 << 14,
                u32::MAX,
            ] {
                let mut s = good.clone();
                s.ix[at] = new;
                let (proof, loops) = (shape(&s), walk(&s));
                assert!(
                    proof.is_err() || loops.is_ok(),
                    "{n} players, word {at} = {new}: {loops:?}"
                );
                refused += usize::from(proof.is_err());
                left += usize::from(loops.is_err());
            }
        }
    }
    eprintln!("{refused} tables refused, {left} of them leave a buffer");
    assert!(left > 1000);
}

/// One broken batch per kind of index, each refused with its reason. `leaves`: the kernel, run on it all the same, goes outside a
/// buffer (the sanitizer ends it).
#[test]
fn broken_batches_are_refused() {
    type Edit = fn(&mut Shape, &mut Vec<Group>);
    let cases: [(&str, bool, Edit); 21] = [
        ("players", false, |s, _| s.n = 16),
        ("calls", false, |s, _| s.pairs += 1),
        ("searches", false, |s, _| s.searches += 1),
        ("end equities", false, |s, _| s.size -= 1),
        ("index table", false, |s, _| s.ix.truncate(1)),
        ("outcome order", true, |s, _| s.ix[32..110].fill(1 << 20)),
        ("the call (0, 0)", true, |s, _| s.ix[0] = 1 << 20),
        // One below the calls: `ix[..] - n` wraps (and here back inside, to a wrong number).
        ("the call (0, 0)", false, |s, _| s.ix[0] = 3),
        // The place read lies far away (megabytes, or gigabytes where it wraps): whether that is memory of somebody else is luck, so
        // the sanitizer is not asked.
        ("the overcalls", false, |s, _| s.ix[16] = 1 << 20),
        // `slot - n - pairs` would wrap.
        ("the overcalls", false, |s, _| s.ix[16] = 0),
        ("search 0 is", true, |s, _| s.ix[110] = 15 << 2),
        // Seats that do not exist, but numbers of another hand's: inside by luck.
        ("search 4 is", false, |s, _| s.ix[114] = 1 | 2 << 2 | 9 << 6),
        // Outside the equities, but in another allocation: the sanitizer cannot tell (`walk` does).
        ("search 10 is", false, |s, _| {
            s.ix[120] = 2 | 1 << 2 | 1 << 6 | 7 << 10
        }),
        ("search 4 is of kind 3", false, |s, _| s.ix[114] = 3),
        ("threshold word 0xa9", false, |_, g| g[0].thr[0] = 169),
        ("threshold word 0x1ff", true, |_, g| {
            // The overcalls (searches 10 and on) of the last hand, read by its pushes in the first round (then they are clamped).
            g[1].thr.fill(TOP);
            g[1].thr[10 * LANES as usize..].fill(FIXED | 255);
        }),
        ("threshold word 0x200", false, |_, g| g[0].thr[0] = 512),
        ("group 1 of 2: 0 hands", false, |_, g| g[1].lanes = 0),
        ("group 0 of 2: 31 hands", false, |_, g| g[0].lanes = 31),
        ("group 1 of 2: 1 hands", true, |_, g| {
            g[1].eq.truncate(100);
        }),
        ("no hands", false, |_, g| g.clear()),
    ];
    let mut shim = sanitized(str::to_string);
    let few = rounds(3);
    let make = || {
        let shape = Shape::new(4);
        let groups = groups(&shape, 33);
        (shape, groups)
    };
    if let Some(s) = shim.as_mut() {
        s.unproven = true;
        let (shape, groups) = make();
        let batch = Batch {
            shape: &shape,
            groups: &groups,
        };
        s.run(table(), &batch, &few).unwrap();
    }
    for (what, leaves, edit) in cases {
        let (mut shape, mut groups) = make();
        edit(&mut shape, &mut groups);
        let why = refusal(table(), &shape, &groups, &few)
            .unwrap_or_else(|| panic!("{what}: not refused"));
        assert!(why.contains(what), "{what}: {why}");
        if let Some(s) = shim.as_mut().filter(|_| leaves) {
            let batch = Batch {
                shape: &shape,
                groups: &groups,
            };
            assert!(
                s.run(table(), &batch, &few).is_err(),
                "{what}: stays inside"
            );
        }
    }
    // The rounds' weights: averages that could leave the table, or no numbers.
    let (shape, groups) = make();
    for (step, keep) in [
        (0.5, 0.6),
        (1.0, 1.0),
        (-0.1, 1.0),
        (f32::NAN, 0.5),
        (0.5, f32::INFINITY),
    ] {
        let r = [Round {
            windows: 0,
            step,
            keep,
        }];
        let why = refusal(table(), &shape, &groups, &r).unwrap();
        assert!(why.contains("weights"), "{why}");
    }
}

/// Sizes past 32 bits, without the memory: the largest batch FGS makes is far inside.
#[test]
fn every_buffer_and_product_is_compared() {
    let shape = Shape::new(9);
    let groups = groups(&shape, 40);
    let batch = Batch {
        shape: &shape,
        groups: &groups,
    };
    let few = rounds(2);
    let make = || admit(table(), &batch, &few).unwrap();
    let need = make().need;
    // What passes launches with the batch's numbers.
    let go = make().fits(&need).unwrap();
    assert_eq!(
        (go.n, go.pairs, go.size, go.searches, go.hands),
        (9, 36, shape.size as u32, 129, 40)
    );
    type Edit = fn(&mut Buffers);
    let short: [(&str, Edit); 9] = [
        ("ix", |b| b.ix -= 1),
        ("tab", |b| b.tab -= 1),
        ("eq", |b| b.eq -= 1),
        ("thr", |b| b.thr -= 1),
        ("avg", |b| b.avg -= 1),
        ("answer", |b| b.answer -= 1),
        ("list", |b| b.list -= 1),
        ("count", |b| b.count -= 1),
        ("out", |b| b.out -= 1),
    ];
    for (what, edit) in short {
        let mut b = need;
        edit(&mut b);
        let why = make().fits(&b).unwrap_err();
        assert!(why.to_string().contains(&format!("`{what}`")), "{why}");
    }
    // 2^32 counters: 100 million rounds of 2 players would be 1.2 GB of rounds, so the counters of 9 players' 129 searches are named here only.
    assert!((need.eq as u64) < 1 << 32 && BATCH_BYTES as u64 / 4 < 1 << 32);
}

/// The kernel under the sanitizer: 2 to 15 players, thresholds at 0 and 168, forced and free, 1 to 33 hands, and the threads past the last
/// element. No index leaves a buffer of the proven length.
#[test]
fn the_kernel_stays_inside_what_is_proven() {
    let Some(mut shim) = sanitized(str::to_string) else {
        return;
    };
    for n in 2..=15 {
        let shape = Shape::new(n);
        let (hands, count) = match n {
            2..=6 => (33, 12),
            7..=9 => (5, 4),
            _ => (1, 2),
        };
        let groups = groups(&shape, hands);
        let batch = Batch {
            shape: &shape,
            groups: &groups,
        };
        let out = shim.run(table(), &batch, &rounds(count)).unwrap();
        assert_eq!(out.len(), hands * n);
        assert!(out.iter().all(|x| x.is_finite()), "{n} players");
    }
}

/// A device whose averages are nonsense (far past the table, or no numbers) still indexes inside it: the clamp in `settle`. Without the
/// clamp the same device leaves the table, so this test can fail.
#[test]
fn broken_averages_cannot_leave_the_tables() {
    let shape = Shape::new(4);
    let groups = groups(&shape, 33);
    let batch = Batch {
        shape: &shape,
        groups: &groups,
    };
    let (sum, clamp) = ("float a = fresh + old;", ", 168u);");
    for (value, leaves) in [
        ("fresh + old + 100.0f", true),
        ("NAN", false),
        ("1e30f", false),
    ] {
        for clamped in [true, false] {
            let edit = |source: &str| {
                assert!(source.contains(sum) && source.matches(clamp).count() == 1);
                let s = source.replace(sum, &format!("float a = {value};"));
                s.replace(clamp, if clamped { clamp } else { ", 255u);" })
            };
            let Some(mut shim) = sanitized(edit) else {
                return;
            };
            let ran = shim.run(table(), &batch, &rounds(4));
            if clamped {
                ran.unwrap();
            } else if leaves {
                assert!(ran.is_err(), "{value}: stays inside without the clamp");
            }
        }
    }
}

/// The numbers the proof reasons about are the kernels' own, in both sources.
#[test]
fn the_kernels_have_the_proofs_constants() {
    let (cube, metal) = (
        include_str!("../cubecl_backend.rs"),
        include_str!("../fgs.metal"),
    );
    for line in [
        format!("#define TAB_CUM {TAB_CUM}u\n"),
        format!("#define TAB_TRIPLE {TAB_TRIPLE}u\n"),
        format!("#define LANES {LANES}u\n"),
        format!("#define FIXED {FIXED}u\n"),
    ] {
        assert!(metal.contains(&line), "{line}");
    }
    assert!(cube.contains(&format!("next = min(next, {TOP}u32);")));
    assert!(cube.contains(&format!("t >= {}u32", TOP + 1)));
    assert!(metal.contains(&format!("at >= {}u", TOP + 1)));
}

/// What the proof costs: `cargo test --profile fast-test -p theta-preflop --lib the_proof_costs -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn the_proof_costs() {
    for (n, hands) in [(3, 64), (6, 512), (9, 512), (9, 3072)] {
        let shape = Shape::new(n);
        let groups = groups(&shape, hands);
        let batch = Batch {
            shape: &shape,
            groups: &groups,
        };
        let rounds = rounds(200);
        let mut t: Vec<f64> = (0..101)
            .map(|_| {
                let t = std::time::Instant::now();
                admit(table(), &batch, &rounds).unwrap();
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        t.sort_by(f64::total_cmp);
        eprintln!(
            "{n} players, {hands} hands, 200 rounds: {:.0} us per batch",
            t[50]
        );
    }
}

/// The words asked for, against numbers written out here: some buffers are made from them and compared with them, so a wrong one
/// would certify itself. 4 players: 6 calls, 4 overcalls, 14 searches, 4 (4 + 3 x 6 + 13 x 4) = 296 end equities; 33 hands in 2 groups of 32.
#[test]
fn the_words_asked_for_are_the_kernels() {
    let shape = Shape::new(4);
    let groups = groups(&shape, 33);
    let batch = Batch {
        shape: &shape,
        groups: &groups,
    };
    let need = admit(table(), &batch, &rounds(5)).unwrap().need;
    let elements = 14 * 33;
    let want = Buffers {
        ix: 2 * 16 + 78 + 14,
        tab: 2 * (57_629 + 14 * 818_805),
        eq: 2 * 296 * 64,
        thr: elements,
        avg: elements,
        answer: elements,
        list: elements,
        count: 14 * 5,
        out: 2 * 4 * 33,
    };
    assert_eq!(need, want);
}

/// A row of several overcalls has to fit as a whole, not its first one alone.
#[test]
fn a_row_of_overcalls_fits_to_its_end() {
    let mut s = Shape::new(5);
    // The overcalls after (0, 0): three of them, moved so that only the first is a search.
    s.ix[25] = s.searches as u32 - 1;
    assert!(walk(&s).is_err());
    assert!(shape(&s)
        .unwrap_err()
        .to_string().contains("the overcalls after (0, 0)"));
}
