//! Dead-card rivers (`theta_postflop::tree::Builder::dead_rivers`, 2026-12-23) and Pio's `.cfr`: a session that built
//! the merged isomorphic tree and solved it with theta's kernel (as theta-study does) writes the same file as the
//! unmerged isomorphic build solved the same way (`dump_tree` expands either to the full tree first), and the file
//! loads back with the same results.

use theta_pio::{Outcome, Session};

fn run(s: &mut Session, line: &str) -> String {
    match s.execute(line) {
        Outcome::Reply(t) => t,
        _ => String::new(),
    }
}

/// A narrow 4-bet pot on a turn (QQ+, AK, A5s vs QQ+, AK: no hand holds a 3, 6, 8, 9, T or J).
fn spot(s: &mut Session) {
    for l in [
        "set_threads 2",
        "set_range OOP QQ+,AKs,AKo,A5s",
        "set_range IP QQ+,AKs,AKo",
        "set_board Ks7d2c4h",
        "set_pot 0 0 4400",
        "set_eff_stack 3000",
        "set_bet_sizes oop,turn,bet,66",
        "set_bet_sizes ip,turn,bet,66",
        "set_bet_sizes oop,river,bet,66",
        "set_bet_sizes ip,river,bet,66",
    ] {
        let r = run(s, l);
        assert!(r.contains("ok"), "{l}: {r}");
    }
}

/// Builds the isomorphic tree with the merge on or off, solves it with theta's kernel and writes `file`.
fn solve_and_dump(dead: bool, file: &std::path::Path) -> String {
    let mut s = Session::new();
    s.set_isomorphic_build(true);
    s.set_dead_rivers(Some(dead));
    spot(&mut s);
    let r = run(&mut s, "build_tree");
    assert!(r.starts_with("build_tree ok"), "{r}");
    let merged = s.with_game(|g| {
        for _ in 0..60 {
            g.iterate();
        }
        g.has_dead_rivers()
    });
    assert_eq!(merged, Some(dead), "dead {dead}: the built tree");
    let r = run(&mut s, &format!("dump_tree {}", file.display()));
    assert!(r.starts_with("dump_tree ok"), "{r}");
    run(&mut s, "calc_results")
}

#[test]
fn a_merged_tree_writes_and_reads_the_same_cfr() {
    let d = std::env::temp_dir().join(format!("theta_dead_rivers_cfr_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let (fa, fb) = (d.join("merged.cfr"), d.join("unmerged.cfr"));
    let ra = solve_and_dump(true, &fa);
    let rb = solve_and_dump(false, &fb);
    assert_eq!(ra, rb, "calc_results after the solve");
    let (a, b) = (std::fs::read(&fa).unwrap(), std::fs::read(&fb).unwrap());
    assert_eq!(a.len(), b.len(), "file sizes");
    // The 16-bit strategies of the two solves: the same (the merge is exact; f64 sums in another order may move a
    // last bit, which 16 bits hide).
    let differ = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    assert_eq!(
        differ, 0,
        "{differ} bytes differ between the merged and unmerged solve's files"
    );
    // Loaded back into a full-tree session: the merged solve's file reads as the unmerged one's.
    let load = |f: &std::path::Path| {
        let mut s = Session::new();
        spot(&mut s);
        assert!(run(&mut s, "build_tree").starts_with("build_tree ok"));
        let r = run(&mut s, &format!("load_tree {}", f.display()));
        assert!(r.starts_with("load_tree ok"), "{r}");
        (
            run(&mut s, "calc_results"),
            run(&mut s, "show_strategy r:0:c:c:8d"),
        )
    };
    assert_eq!(load(&fa), load(&fb));
    let _ = std::fs::remove_dir_all(&d);
}
