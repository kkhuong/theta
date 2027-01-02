//! `.cfr` files are parked (owner, 2026-12-26; docs/reference/cfr-parked.md): no operation opens or saves one, and the words are `said::cfr_parked`'s.
//! The code behind stays, and its tests call it by [`load`] and [`save`] here, which no operation does. To open the files again: let [`opens`] and
//! [`saves`] pass, and `Session::execute` (theta-pio) with them.

use super::*;
use theta_runtime::err;
use theta_runtime::error::Error;

/// Whether an operation may open `path`.
pub(super) fn opens(path: &str) -> Result<(), Error> {
    let mut head = [0u8; 4];
    let pios = std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && head == [0xde, 0x4a, 0x13, 0x48];
    if named(path) || pios {
        return Err(said::cfr_refused(path).into());
    }
    // (What is neither would go to the reader of .cfr files.)
    if std::path::Path::new(path).is_file() && !theta_save::native::is_theta_file(path) {
        return Err(said::file_unreadable(path).error(format!("{path}: not a .theta file, or its first bytes are damaged")));
    }
    Ok(())
}

/// Whether an operation may save a solved spot to `path`.
pub(super) fn saves(path: &str) -> Result<(), Error> {
    match native_path(path) {
        true => Ok(()),
        false if named(path) => Err(said::cfr_refused(path).into()),
        false => Err(err!("{path}: a solved spot is saved as .theta")),
    }
}

fn named(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("cfr"))
}

/// `postflop_load` with `.cfr` files, from inside.
#[doc(hidden)]
pub fn load(args: &Value) -> Result<Output, String> {
    opening::load_any(crate::parse(args)?)
}

/// `postflop_save` with `.cfr` files, from inside.
#[doc(hidden)]
pub fn save(args: &Value) -> Result<Output, String> {
    save_any(crate::parse(args)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree without the bunching weights does not take the place of a solve with them: `load_tree` too, were it open.
    #[test]
    fn load_tree_does_not_swap_a_tree_with_bunching() {
        let d = theta_runtime::tempdir::TempDir::new("cfr-swap");
        let file = d.join("copy.cfr").to_string_lossy().into_owned();
        let a = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc", "ip_range": "AhKs,QsQd", "bets": {"river": {"bet": "100", "raise": []}},
            "bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+"}], "method": "marginal"}, "device": "cpu", "threads": 1, "max_iterations": 50});
        let mut spot = build_and_solve(&crate::parse(&a).unwrap(), None).unwrap().0;
        spot.engine.cfr(&format!("dump_tree {file}")).unwrap();
        let before = spot_results(&mut spot).unwrap().ev;
        let e = spot.engine.cfr(&format!("load_tree {file}")).unwrap_err();
        assert!(e.contains("without the bunching weights"), "{e}");
        assert_eq!(spot_results(&mut spot).unwrap().ev, before);
    }

    /// Every way in, with the same words; nothing is solved, written or read before.
    #[test]
    fn no_operation_opens_or_saves_a_cfr() {
        let d = theta_runtime::tempdir::TempDir::new("cfr-parked");
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        let args = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc", "ip_range": "AhKs,QsQd", "bets": {"river": {"bet": "100", "raise": []}},
            "bunching": "none", "device": "cpu", "threads": 1, "max_iterations": 20});
        let h = solve(&args).unwrap().json["handle"].as_str().unwrap().to_string();
        super::save(&json!({"handle": h, "save": at("in.cfr")})).unwrap();
        // (Pio's file by another name, and an extension in capitals.)
        std::fs::copy(at("in.cfr"), at("in.tree")).unwrap();
        std::fs::copy(at("in.cfr"), at("capitals.CFR")).unwrap();
        let mut wrong = vec![];
        let mut refused = |what: &str, r: Result<Output, String>| match r {
            Err(e) if theta_runtime::fault::of(&e) == Some(said::cfr_parked()) && e.contains("does not open or save .cfr files for now") => (),
            Err(e) => wrong.push(format!("{what}: {e}")),
            Ok(o) => wrong.push(format!("{what}: {}", o.text)),
        };
        for name in ["in.cfr", "in.tree", "capitals.CFR", "none.cfr"] {
            refused(name, super::super::load(&json!({"file": at(name)})));
            refused(name, super::super::load(&json!({"file": at(name), "resolve": true})));
            refused(name, super::super::load(&json!({"file": at(name), "contents": "strategy"})));
            refused(name, load_cached(&json!({"file": at(name)})));
            refused(name, node(&json!({"file": at(name), "line": ""})));
        }
        refused("save", super::super::save(&json!({"handle": h, "save": at("out.cfr")})));
        let mut more = args.clone();
        more["save"] = json!(at("out.cfr"));
        more["max_iterations"] = json!(1_000_000_000u64);
        refused("solve", solve(&more));
        assert!(wrong.is_empty() && !d.join("out.cfr").exists(), "{}", wrong.join("\n"));
        // Pio's commands, typed and in a script.
        std::fs::write(at("script.txt"), format!("dump_tree {}\n", at("out.cfr"))).unwrap();
        for lines in [json!([format!("dump_tree {}", at("out.cfr"))]), json!([format!("load_tree {}", at("in.cfr"))]), json!([format!("load_script {}", at("script.txt"))])] {
            for more in [json!({}), json!({"handle": h})] {
                let mut a = json!({"commands": lines});
                a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                let r = upi(&a).unwrap();
                assert!(r.text.contains("ERROR") && r.text.contains("does not open or save .cfr files for now"), "{lines}: {}", r.text);
            }
        }
        assert!(!d.join("out.cfr").exists());
        // The other names a spot is not saved by, and a file that is no .theta.
        assert!(super::super::save(&json!({"handle": h, "save": at("out.tree")})).err().unwrap().contains("saved as .theta"));
        std::fs::write(at("odd.theta"), "nothing").unwrap();
        let e = super::super::load(&json!({"file": at("odd.theta")})).err().unwrap();
        assert_eq!(theta_runtime::fault::of(&e).unwrap().code, theta_runtime::fault::Code::FileUnreadable, "{e}");
        // The spot is as it was.
        super::super::save(&json!({"handle": h, "save": at("out.theta")})).unwrap();
        super::super::load(&json!({"file": at("out.theta")})).unwrap();
    }
}
