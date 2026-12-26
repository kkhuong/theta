//! What the desktop app keeps between runs, and the checks on every path the page names: the
//! Sims folder (where every finished solve is saved on its own), the recent files, and the
//! names and formats of files. Plain functions without a window, so that they are tested
//! (`cargo test --release` in crates/theta-desktop).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Formats the app opens (Open panel, Finder, Explorer, a drop on the window).
pub const OPEN_EXTS: [&str; 4] = ["theta", "hrcz", "hrcv", "json"];
/// Most recent files kept.
pub const MAX_RECENT: usize = 12;
/// Longest file name (without the extension) the app makes.
const MAX_NAME: usize = 120;

/// The extension of `path`, lower case.
pub fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// A file the app may open: an absolute path to an existing file of a format it reads.
pub fn openable(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("{}: not an absolute path", path.display()));
    }
    if ext_of(path) == "cfr" {
        // (Parked: docs/reference/cfr-parked.md.)
        let said = theta_runtime::fault::said::cfr_parked();
        return Err(format!("{} {}", said.plain, said.fix.unwrap_or_default()));
    }
    if !OPEN_EXTS.contains(&ext_of(path).as_str()) {
        return Err(format!(
            "{}: theta opens .theta, .hrcz, .hrcv and .json files",
            path.display()
        ));
    }
    if !path.is_file() {
        return Err(format!("{}: no such file", path.display()));
    }
    Ok(path.to_path_buf())
}

/// What the page saves (`kind`) and the formats each takes; the first is the default.
pub fn formats_of(kind: &str) -> Result<&'static [&'static str], String> {
    Ok(match kind {
        "preflop" => &["theta", "hrcz"],
        "postflop" | "multiway" => &["theta"],
        "setup" => &["json"],
        other => {
            return Err(format!(
                "kind {other:?}: preflop, postflop, multiway or setup"
            ))
        }
    })
}

/// The format's name in the Save panel's list.
pub fn format_label(format: &str) -> &'static str {
    match format {
        "theta" => "theta",
        "hrcz" => "HRC",
        "json" => "Setup",
        _ => "File",
    }
}

/// `format` if `kind` saves in it.
pub fn check_format(kind: &str, format: &str) -> Result<&'static str, String> {
    formats_of(kind)?
        .iter()
        .copied()
        .find(|f| *f == format)
        .ok_or_else(|| format!("{kind} is not saved as .{format}"))
}

/// A file name the page proposed, made safe: no folders, no characters the file systems refuse,
/// no leading dots, not too long; "Sim" when nothing is left. Without its extension.
pub fn clean_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if OPEN_EXTS.contains(&ext.to_ascii_lowercase().as_str()) => stem,
        _ => name,
    };
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    cleaned = cleaned
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' '])
        .to_string();
    if cleaned.chars().count() > MAX_NAME {
        cleaned = cleaned
            .chars()
            .take(MAX_NAME)
            .collect::<String>()
            .trim_end()
            .to_string();
    }
    // Names Windows keeps for devices.
    let upper = cleaned.to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if cleaned.is_empty() || device {
        "Sim".to_string()
    } else {
        cleaned
    }
}

/// `path` with the extension of `format` (added, or put in place of another format's).
pub fn with_format(path: &Path, format: &str) -> PathBuf {
    if ext_of(path) == format {
        return path.to_path_buf();
    }
    let known = OPEN_EXTS.contains(&ext_of(path).as_str());
    let mut name = if known {
        path.file_stem()
    } else {
        path.file_name()
    }
    .map(|n| n.to_os_string())
    .unwrap_or_default();
    name.push(".");
    name.push(format);
    path.with_file_name(name)
}

/// A new file in `dir` named `name.format`, or `name 2.format`, `name 3.format`, ... when taken.
pub fn unique_in(dir: &Path, name: &str, format: &str) -> PathBuf {
    let name = clean_name(name);
    let first = dir.join(format!("{name}.{format}"));
    if !first.exists() {
        return first;
    }
    (2..10_000)
        .map(|n| dir.join(format!("{name} {n}.{format}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// The Sims folder when none is set: "Theta Poker/Sims" in the user's documents folder.
pub fn default_sims_dir(documents: &Path) -> PathBuf {
    documents.join("Theta Poker").join("Sims")
}

/// One recent file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentFile {
    pub path: String,
    /// preflop, postflop, multiway or setup.
    #[serde(default)]
    pub kind: String,
    /// A line under the name: "ICM · 8 left · Exact".
    #[serde(default)]
    pub detail: String,
    /// When it was saved or opened, seconds since 1970.
    #[serde(default)]
    pub at: u64,
}

/// What the app keeps in `desktop.json` in its configuration folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// The Sims folder the user chose (none: the default in the documents folder).
    #[serde(default)]
    pub sims_dir: Option<String>,
    #[serde(default)]
    pub recent: Vec<RecentFile>,
    /// The Sims Library's reference folders the user chose in a folder panel (read-only packs).
    #[serde(default)]
    pub reference_dirs: Vec<String>,
    /// Fields this version does not know (a newer version wrote them): kept and written back, not dropped.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl Kept {
    /// Read from `file`; nothing kept when it is missing or damaged. A damaged file is moved aside to
    /// `desktop.json.damaged` first: the next save used to replace it, and the Sims folder and recent files in it
    /// were gone for good.
    pub fn load(file: &Path) -> Kept {
        let Ok(bytes) = std::fs::read(file) else {
            return Kept::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let _ = theta_runtime::files::replace(file, &file.with_extension("json.damaged"));
            Kept::default()
        })
    }

    /// Written to `file` (whole, then renamed, so a crash never leaves half of it).
    pub fn save(&self, file: &Path) -> Result<(), String> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        theta_runtime::files::write_whole(file, text)
            .map_err(|e| format!("{}: {e}", file.display()))
    }

    /// `entry` first in the recent files (once), at most [`MAX_RECENT`].
    pub fn add_recent(&mut self, entry: RecentFile) {
        self.recent.retain(|e| e.path != entry.path);
        self.recent.insert(0, entry);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn forget_recent(&mut self, path: &str) {
        self.recent.retain(|e| e.path != path);
    }

    /// The recent files that still exist.
    pub fn existing_recent(&self) -> Vec<RecentFile> {
        self.recent
            .iter()
            // (Reports are not opened from files for now: docs/reference/reports-parked.md.)
            .filter(|e| e.kind != "report" && Path::new(&e.path).is_file())
            .cloned()
            .collect()
    }
}

/// Answers for the Open and Save panels in automated checks (`THETA_DESKTOP_PANEL_ANSWERS`):
/// a JSON list read in order, each a path (the panel's answer) or null (the user cancelled).
#[derive(Debug, Default)]
pub struct PanelAnswers(Option<std::collections::VecDeque<Option<String>>>);

impl PanelAnswers {
    pub fn from_file(file: Option<&Path>) -> Result<PanelAnswers, String> {
        let Some(file) = file else {
            return Ok(PanelAnswers(None));
        };
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let list: Vec<Option<String>> =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(PanelAnswers(Some(list.into())))
    }

    /// The next answer when answers were given (None: show the real panel). Once the list is
    /// used up, every panel is cancelled.
    pub fn next(&mut self) -> Option<Option<PathBuf>> {
        let list = self.0.as_mut()?;
        Some(list.pop_front().flatten().map(PathBuf::from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use theta_runtime::tempdir::TempDir;

    fn scratch(tag: &str) -> TempDir {
        TempDir::new(&format!("desktop-{tag}"))
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(
            clean_name("BTN vs BB 40bb · K♠7♦2♣"),
            "BTN vs BB 40bb · K♠7♦2♣"
        );
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("C:\\Users\\x\\hand.theta"), "hand");
        assert_eq!(clean_name("a:b*c?d\"e<f>g|h"), "a b c d e f g h");
        assert_eq!(clean_name("...hidden"), "hidden");
        assert_eq!(clean_name("  \n\t "), "Sim");
        assert_eq!(clean_name("CON"), "Sim");
        assert_eq!(clean_name("lpt1"), "Sim");
        assert_eq!(clean_name("COMMON"), "COMMON");
        assert_eq!(
            clean_name("report.v2"),
            "report.v2",
            "an unknown extension is part of the name"
        );
        assert_eq!(clean_name(&"x".repeat(500)).len(), MAX_NAME);
    }

    #[test]
    fn formats_by_kind() {
        assert_eq!(formats_of("preflop").unwrap(), &["theta", "hrcz"]);
        assert_eq!(check_format("postflop", "theta").unwrap(), "theta");
        assert!(check_format("postflop", "cfr").is_err());
        assert!(check_format("postflop", "hrcz").is_err());
        assert!(check_format("report", "theta").is_err());
        assert!(check_format("setup", "json").is_ok());
        assert!(formats_of("anything").is_err());
        assert_eq!(
            with_format(Path::new("/a/b.theta"), "theta"),
            Path::new("/a/b.theta")
        );
        assert_eq!(
            with_format(Path::new("/a/b.theta"), "hrcz"),
            Path::new("/a/b.hrcz")
        );
        assert_eq!(
            with_format(Path::new("/a/b"), "hrcz"),
            Path::new("/a/b.hrcz")
        );
        let refused = openable(&std::env::current_dir().unwrap().join("b.cfr")).unwrap_err();
        assert!(refused.starts_with("Theta does not open or save .cfr files for now."));
        assert_eq!(
            with_format(Path::new("/a/b.v2"), "theta"),
            Path::new("/a/b.v2.theta")
        );
    }

    #[test]
    fn opens_only_files_of_its_formats() {
        let dir = scratch("open");
        let sim = dir.join("x.theta");
        std::fs::write(&sim, b"THETASAV").unwrap();
        std::fs::write(dir.join("x.txt"), b"text").unwrap();
        assert_eq!(openable(&sim).unwrap(), sim);
        assert!(openable(&dir.join("x.txt")).unwrap_err().contains("opens"));
        assert!(openable(&dir.join("missing.theta"))
            .unwrap_err()
            .contains("no such file"));
        assert!(openable(Path::new("relative.theta"))
            .unwrap_err()
            .contains("absolute"));
        std::fs::create_dir_all(dir.join("folder.theta")).unwrap();
        assert!(
            openable(&dir.join("folder.theta")).is_err(),
            "a folder is not a file"
        );
    }

    #[test]
    fn autosave_names_never_replace_a_file() {
        let dir = scratch("unique");
        let first = unique_in(&dir, "BTN vs BB", "theta");
        assert_eq!(first, dir.join("BTN vs BB.theta"));
        std::fs::write(&first, b"").unwrap();
        let second = unique_in(&dir, "BTN vs BB", "theta");
        assert_eq!(second, dir.join("BTN vs BB 2.theta"));
        assert_eq!(
            unique_in(&dir, "../x", "theta"),
            dir.join("x.theta"),
            "always inside the folder"
        );
        assert_eq!(
            default_sims_dir(Path::new("/Users/k/Documents")),
            Path::new("/Users/k/Documents/Theta Poker/Sims")
        );
    }

    #[test]
    fn recent_files_are_kept() {
        let dir = scratch("kept");
        let file = dir.join("config/desktop.json");
        assert_eq!(Kept::load(&file), Kept::default());
        let mut kept = Kept::default();
        for n in 0..15 {
            let path = dir.join(format!("{n}.theta"));
            std::fs::write(&path, b"").unwrap();
            kept.add_recent(RecentFile {
                path: path.to_string_lossy().into(),
                kind: "preflop".into(),
                detail: String::new(),
                at: n,
            });
        }
        assert_eq!(kept.recent.len(), MAX_RECENT);
        assert_eq!(kept.recent[0].at, 14, "newest first");
        let again = kept.recent[3].clone();
        kept.add_recent(again.clone());
        assert_eq!(kept.recent[0], again);
        assert_eq!(kept.recent.len(), MAX_RECENT, "no duplicates");
        kept.sims_dir = Some("/somewhere".into());
        kept.save(&file).unwrap();
        assert_eq!(Kept::load(&file), kept);
        std::fs::remove_file(&kept.recent[1].path).unwrap();
        assert_eq!(
            kept.existing_recent().len(),
            MAX_RECENT - 1,
            "files gone are not listed"
        );
        kept.forget_recent(&again.path);
        assert!(kept.recent.iter().all(|e| e.path != again.path));
        std::fs::write(&file, b"{ damaged").unwrap();
        assert_eq!(Kept::load(&file), Kept::default());
    }

    /// A damaged desktop.json was read as nothing kept and then replaced by the next save; fields of a newer version
    /// were dropped by the next save of an older one.
    #[test]
    fn what_was_kept_is_not_lost() {
        let dir = scratch("kept-safe");
        let file = dir.join("desktop.json");
        std::fs::write(&file, b"{\"sims_dir\": \"/a\", \"recent\": [").unwrap();
        assert_eq!(Kept::load(&file), Kept::default());
        assert_eq!(
            std::fs::read(dir.join("desktop.json.damaged")).unwrap(),
            b"{\"sims_dir\": \"/a\", \"recent\": ["
        );
        std::fs::write(
            &file,
            br#"{"sims_dir": "/a", "theme_of_a_newer_version": {"x": 1}}"#,
        )
        .unwrap();
        let kept = Kept::load(&file);
        assert_eq!(kept.sims_dir.as_deref(), Some("/a"));
        kept.save(&file).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["theme_of_a_newer_version"]["x"], 1);
        assert_eq!(
            std::fs::read_dir(&*dir).unwrap().count(),
            2,
            "only desktop.json and the damaged copy"
        );
    }

    #[test]
    fn panel_answers_in_order() {
        let dir = scratch("answers");
        let file = dir.join("answers.json");
        std::fs::write(&file, r#"["/tmp/a.theta", null]"#).unwrap();
        let mut answers = PanelAnswers::from_file(Some(&file)).unwrap();
        // windows: text from the file above, not a file that is opened
        assert_eq!(answers.next(), Some(Some(PathBuf::from("/tmp/a.theta"))));
        assert_eq!(answers.next(), Some(None));
        assert_eq!(answers.next(), Some(None), "used up: cancelled");
        assert_eq!(
            PanelAnswers::from_file(None).unwrap().next(),
            None,
            "no answers: the real panel"
        );
    }
}
