//! Audit 2026-12-22 (area pio): UPI behaviours checked against a hand-solved reference or a round trip.

use theta_pio::{Outcome, Session};

fn run(s: &mut Session, line: &str) -> String {
    match s.execute(line) {
        Outcome::Reply(t) => t,
        _ => String::new(),
    }
}

fn nums(t: &str) -> Vec<Vec<f64>> {
    t.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split_whitespace().map(|x| x.parse::<f64>().unwrap_or(f64::NAN)).collect())
        .collect()
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("theta_audit_pio_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn river(s: &mut Session) {
    for l in [
        "set_threads 2",
        "set_range OOP KK,QQ,AK,AQ,65s,76s,T9s",
        "set_range IP QQ,JJ,AQ,KQ,KJ,98s",
        "set_board KcQd7h4s2c",
        "set_pot 0 0 100",
        "set_eff_stack 200",
        "set_bet_sizes oop,river,bet,50",
        "set_bet_sizes ip,river,bet,50",
        "set_bet_sizes oop,river,raise,100",
        "set_bet_sizes ip,river,raise,100",
    ] {
        let r = run(s, l);
        assert!(r.contains("ok"), "{l}: {r}");
    }
    let r = run(s, "build_tree");
    assert!(r.starts_with("build_tree ok"), "{r}");
}

/// The root record's two range planes (OOP, IP): 1326 floats each, right after the 0x40-byte root record.
fn file_planes(bytes: &[u8]) -> [Vec<f32>; 2] {
    let at = 0x1000 + 0x40;
    let plane = |k: usize| {
        (0..1326)
            .map(|c| {
                let o = at + (k * 1326 + c) * 4;
                f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap())
            })
            .collect::<Vec<f32>>()
    };
    [plane(0), plane(1)]
}

fn solved_river() -> Session {
    let mut s = Session::new();
    river(&mut s);
    run(&mut s, "go 30 steps");
    run(&mut s, "wait_for_solver");
    s
}

/// The tree's ranges are the ones `build_tree` copied; a later `set_range` (for the next spot) must not
/// change what `dump_tree` writes. Pio's save writes the planes its root copied at build time.
#[test]
fn dump_tree_writes_the_ranges_the_tree_was_built_with() {
    let d = tmp("dump_ranges");
    let f = d.join("a.cfr");
    let mut s = solved_river();
    let built = [nums(&run(&mut s, "show_range OOP"))[0].clone(), nums(&run(&mut s, "show_range IP"))[0].clone()];
    assert_eq!(run(&mut s, "set_range OOP KK"), "set_range ok!\n");
    assert!(run(&mut s, &format!("dump_tree {}", f.display())).starts_with("dump_tree ok!"));
    let planes = file_planes(&std::fs::read(&f).unwrap());
    for p in 0..2 {
        let got: Vec<f64> = planes[p].iter().map(|&x| f64::from(x)).collect();
        let differ = got.iter().zip(&built[p]).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "player {p}: {differ} combos of the file's range are not the tree's");
    }
}

/// A `.cfr` carries its ranges: loading it where other ranges are set reads the file's spot, not a mix of the
/// file's strategies with the session's ranges.
#[test]
fn load_tree_uses_the_files_ranges() {
    let d = tmp("load_ranges");
    let f = d.join("a.cfr");
    let mut s = solved_river();
    assert!(run(&mut s, &format!("dump_tree {}", f.display())).starts_with("dump_tree ok!"));
    let mut same = solved_river();
    assert!(run(&mut same, &format!("load_tree {}", f.display())).starts_with("load_tree ok!"));
    let want = run(&mut same, "calc_results");
    let want_ev = run(&mut same, "calc_ev OOP r:0");
    let mut other = solved_river();
    run(&mut other, "set_range OOP KK");
    run(&mut other, "set_range IP JJ");
    assert!(run(&mut other, &format!("load_tree {}", f.display())).starts_with("load_tree ok!"));
    assert_eq!(run(&mut other, "calc_results"), want);
    assert_eq!(run(&mut other, "calc_ev OOP r:0"), want_ev);
    assert_eq!(run(&mut other, "show_range OOP r:0"), run(&mut same, "show_range OOP r:0"));
}
