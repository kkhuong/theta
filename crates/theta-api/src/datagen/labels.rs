//! Label versions (`theta/datagen/label_versions.json`): which solver made the labels of a mix. A mix's recipe names one
//! version; a version lists the solvers whose labels are the same labels. A change that moves answers beyond the solves' own
//! error starts a new version, so one mix never holds answers from before and after a fix unmarked.
//!
//! A solver is named by its **id**: a hash of everything in this repository that can change a label ([`super::source_id`]),
//! which `build.rs` works out of the files it compiles and writes into the program. The same code has the same id on every
//! machine and in every repository that holds it (the release mirror a pod fetches has other commits). A change of a comment
//! changes the id too: a version lists several ids, each added only after a check that its labels are the same, which is named.

use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use serde::{Deserialize, Serialize};

pub const LABELS_JSON: &str = include_str!("../../../../datagen/label_versions.json");

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub version: u32,
    /// Why this version began.
    pub why: String,
    pub solvers: Vec<Listed>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    /// The solver id, a commit that has it, and the build it is of (its cargo features go into the id).
    pub solver: String,
    pub commit: String,
    pub build: String,
    /// The check that found its labels the same as the ones listed before it (the first of a version: "first").
    pub check: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Labels {
    #[serde(default)]
    pub about: String,
    pub versions: Vec<Version>,
}

/// A whole commit (or solver id): 40 lower-case hex digits, nothing after them (no "-dirty").
pub fn whole_commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Labels {
    pub fn parse(text: &str) -> Result<Labels, Error> {
        let l: Labels = serde_json::from_str(text).context("label_versions.json")?;
        let mut seen: Vec<&str> = Vec::new();
        for (i, v) in l.versions.iter().enumerate() {
            if v.version != i as u32 + 1 || v.why.trim().is_empty() {
                return Err(err!("label_versions.json: version {} (they count from 1, each with its reason)", v.version));
            }
            for c in &v.solvers {
                if !whole_commit(&c.commit) || !whole_commit(&c.solver) || c.check.trim().is_empty() || seen.contains(&c.solver.as_str()) {
                    return Err(err!("label_versions.json: solver {:?} of commit {:?} (40 hex digits each, a solver listed once, with the check it passed)", c.solver, c.commit));
                }
                seen.push(&c.solver);
            }
        }
        Ok(l)
    }

    pub fn builtin() -> &'static Labels {
        static L: std::sync::OnceLock<Labels> = std::sync::OnceLock::new();
        L.get_or_init(|| Labels::parse(LABELS_JSON).unwrap_or_else(|e| panic!("built-in {e}")))
    }

    pub fn has(&self, version: u32) -> bool {
        self.versions.iter().any(|v| v.version == version)
    }

    /// Whether `solver`'s labels are version `version`'s; else why not.
    /// Whether a program makes labels of `version`; else what it makes are trials, and why.
    pub fn made_by(&self, version: u32, b: &Built) -> Result<(), Error> {
        if b.clean { self.allows(version, &b.solver) } else { Err(err!("the program is not its checkout's commit (uncommitted changes, or built before the last one)")) }
    }

    pub fn allows(&self, version: u32, solver: &str) -> Result<(), Error> {
        if !whole_commit(solver) {
            return Err(err!("solver {solver:?}: the id of a clean checkout's solver (40 hex digits; -dirty is refused)"));
        }
        let v = self.versions.iter().find(|v| v.version == version).ok_or_else(|| err!("label version {version} is not in label_versions.json"))?;
        if v.solvers.iter().any(|c| c.solver == solver) {
            return Ok(());
        }
        Err(match self.versions.iter().find(|o| o.solvers.iter().any(|c| c.solver == solver)) {
            Some(o) => err!("solver {solver} makes labels of version {}, not {version}", o.version),
            None => err!("solver {solver} is not listed under label version {version} (datagen/label_versions.json)"),
        })
    }
}

/// What this program is built from.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Built {
    /// theta's version, and the whole commit of its checkout.
    pub version: String,
    pub git: String,
    /// The program is that commit's: no tracked file differs, and the checkout's solver id is the program's. Records of
    /// anything else are trials: they are never uploaded nor trained on.
    pub clean: bool,
    /// The solver id.
    pub solver: String,
    /// The target ("x86_64-unknown-linux-gnu"), the processor features and the cargo features it was compiled for, and the
    /// compiler.
    pub target: String,
    pub cpu: String,
    pub features: String,
    pub compiler: String,
}

/// This program, its commit read from the checkout it was built in.
pub fn built() -> Result<Built, Error> {
    let theta = super::source_id::theta_folder(env!("CARGO_MANIFEST_DIR"));
    let (git, unchanged) = commit_of(&theta)?;
    let solver = env!("THETA_SOLVER_ID").to_string();
    let features: Vec<String> = env!("THETA_BUILD_FEATURES").split_whitespace().map(String::from).collect();
    let same = super::source_id::solver_id(&theta, &features).is_ok_and(|now| now.0 == solver);
    Ok(Built {
        version: env!("CARGO_PKG_VERSION").into(),
        git,
        clean: unchanged && same,
        solver,
        target: env!("THETA_BUILD_TARGET").into(),
        cpu: env!("THETA_BUILD_CPU").into(),
        features: env!("THETA_BUILD_FEATURES").into(),
        compiler: env!("THETA_BUILD_COMPILER").into(),
    })
}

/// (the commit of the checkout `dir`, whether no tracked file differs from it).
pub fn commit_of(dir: &std::path::Path) -> Result<(String, bool), Error> {
    let git = |args: &[&str]| -> Result<String, Error> {
        let o = std::process::Command::new("git").arg("-C").arg(dir).args(args).output().context("git")?;
        if !o.status.success() {
            return Err(err!("git {}: {} (records name the commit of the checkout their program was built in: run it where that is)", args[0], String::from_utf8_lossy(&o.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let head = git(&["rev-parse", "HEAD"])?;
    let changed = git(&["status", "--porcelain", "--untracked-files=no", "--", "."])?;
    Ok((head, changed.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_takes_its_own_commits_only() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let at = "0".repeat(40);
        let l = Labels::parse(&format!(r#"{{"versions":[{{"version":1,"why":"first","solvers":[{{"solver":"{a}","commit":"{at}","build":"","check":"first"}}]}},{{"version":2,"why":"a fix","solvers":[{{"solver":"{b}","commit":"{at}","build":"","check":"first"}}]}}]}}"#)).unwrap();
        assert!(l.allows(1, &a).is_ok() && l.allows(2, &b).is_ok());
        assert!(l.allows(1, &b).unwrap_err().to_string().contains("version 2"));
        assert!(l.allows(1, &"c".repeat(40)).unwrap_err().to_string().contains("not listed"));
        for bad in [format!("{a}-dirty"), a[..12].to_string(), a.to_uppercase()] {
            assert!(l.allows(1, &bad).unwrap_err().to_string().contains("40 hex"), "{bad}");
        }
        assert!(l.allows(3, &a).is_err());
        assert!(Labels::parse(r#"{"versions":[{"version":2,"why":"x","solvers":[]}]}"#).is_err());
        assert!(Labels::builtin().has(1));
    }

    /// The commit of a checkout, and whether a tracked file was changed since.
    #[test]
    fn a_checkout_says_when_it_was_changed() {
        let td = theta_runtime::tempdir::TempDir::new("labels");
        let dir = td.path().to_path_buf();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&dir).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap().status.success(), "{args:?}");
        std::fs::write(dir.join("a"), "1").unwrap();
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "one"]);
        let (head, same) = commit_of(&dir).unwrap();
        assert!(whole_commit(&head) && same);
        std::fs::write(dir.join("new"), "1").unwrap();
        assert!(commit_of(&dir).unwrap().1, "a file git does not know is no change");
        std::fs::write(dir.join("a"), "2").unwrap();
        assert_eq!(commit_of(&dir).unwrap(), (head, false));
    }
}
