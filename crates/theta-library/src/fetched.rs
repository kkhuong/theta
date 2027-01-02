//! Large files that come from the web when somebody asks for them: a list of them (`tables.json` of the badugi dataset), and
//! one of them at a time, packed with zstd.
//!
//! A file is fetched beside its place, goes on where it was broken off, and takes its place only when it is whole and its
//! sha256 is the one the list names. `curl` does the talking, as for the update check: every system has it.

use serde::Deserialize;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use theta_runtime::sha256::{hex_of_file, Sha256};

/// Where the badugi tables are published.
pub const BADUGI: &str =
    "https://huggingface.co/datasets/kkhuong/theta-badugi/resolve/main/published";

/// One file of the list.
#[derive(Clone, Debug, Deserialize)]
pub struct Published {
    /// Its name on this computer.
    pub file: String,
    pub players: Option<usize>,
    /// Big blinds each; None: deep.
    pub stack_bb: Option<u32>,
    pub passes: Option<u64>,
    pub bytes: u64,
    pub sha256: String,
    /// Its name on the web, and what is sent.
    pub download: String,
    pub download_bytes: u64,
    pub download_sha256: String,
}

#[derive(Deserialize)]
struct List {
    version: u32,
    files: Vec<Published>,
}

/// Between two looks at how far a download is.
const LOOK: Duration = Duration::from_millis(200);

fn curl(args: &[&str]) -> Command {
    let mut c = Command::new("curl");
    c.args([
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-redirs",
        "5",
    ]);
    c.args(["--connect-timeout", "20", "--user-agent", "theta"])
        .args(args);
    c.stdin(Stdio::null()).stderr(Stdio::piped());
    c
}

/// What curl says went wrong, in a sentence.
fn reason(stderr: &[u8]) -> String {
    let said = String::from_utf8_lossy(stderr);
    let last = said.lines().last().unwrap_or("no answer");
    let said = last.trim_start_matches("curl: ").trim_end_matches('.');
    format!("the files could not be reached ({said}); try again once you are online")
}

/// A name without a way out of its folder.
fn plain(name: &str) -> bool {
    !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._".contains(c))
}

/// The files published at `from`.
pub fn list(from: &str) -> Result<Vec<Published>, Error> {
    let url = format!("{from}/tables.json");
    let out = curl(&["--max-time", "30", "--max-filesize", "1000000", &url])
        .stdout(Stdio::piped())
        .output()
        .context("curl could not be started")?;
    if !out.status.success() {
        return Err(err!("{}", reason(&out.stderr)));
    }
    let list: List = serde_json::from_slice(&out.stdout).context("the list of files")?;
    if list.version != 1 {
        return Err(err!(
            "the list of files is made for a newer version of this program"
        ));
    }
    let names = |f: &Published| plain(&f.file) && plain(&f.download);
    Ok(list.files.into_iter().filter(names).collect())
}

/// Fetches `file` from `from` into `folder`. `say` hears how many of its `download_bytes` are there; `stop` is asked
/// whether nobody waits any more, and then what is there stays for the next time and None is the answer.
pub fn fetch(
    from: &str,
    file: &Published,
    folder: &Path,
    say: &dyn Fn(u64),
    stop: &dyn Fn() -> bool,
) -> Result<Option<PathBuf>, Error> {
    std::fs::create_dir_all(folder).context(folder.display())?;
    // Named by its content: a part of an older one is never gone on with.
    let part = folder.join(format!("{}.part", file.download));
    let there = || std::fs::metadata(&part).map_or(0, |m| m.len());
    if there() > file.download_bytes {
        std::fs::remove_file(&part).context(part.display())?;
    }
    if there() < file.download_bytes {
        let url = format!("{from}/{}", file.download);
        let to = part.to_string_lossy();
        let mut child = curl(&[
            "--continue-at",
            "-",
            "--retry",
            "3",
            "--speed-time",
            "60",
            "--speed-limit",
            "1",
            "--output",
            &to,
            &url,
        ])
        .stdout(Stdio::null())
        .spawn()
        .context("curl could not be started")?;
        let status = loop {
            if let Some(status) = child.try_wait().context("curl")? {
                break status;
            }
            if stop() {
                child.kill().ok();
                child.wait().ok();
                return Ok(None);
            }
            say(there());
            std::thread::sleep(LOOK);
        };
        if !status.success() {
            let mut said = Vec::new();
            child.stderr.take().map(|mut e| e.read_to_end(&mut said));
            return Err(err!("{}", reason(&said)));
        }
    }
    say(there());
    let (sum, size) = hex_of_file(&part).context(part.display())?;
    if size != file.download_bytes || sum != file.download_sha256 {
        std::fs::remove_file(&part).ok();
        return Err(err!(
            "{}: what came is not what was published; try again",
            file.file
        ));
    }
    let whole = folder.join(format!("{}.unpacked", file.download));
    let unpacked = unpack(&part, &whole, file, stop);
    if !matches!(unpacked, Ok(true)) {
        std::fs::remove_file(&whole).ok();
    }
    if !unpacked? {
        return Ok(None);
    }
    let place = folder.join(&file.file);
    theta_runtime::files::replace(&whole, &place).context(place.display())?;
    std::fs::remove_file(&part).ok();
    Ok(Some(place))
}

/// False when it was stopped.
fn unpack(
    part: &Path,
    to: &Path,
    file: &Published,
    stop: &dyn Fn() -> bool,
) -> Result<bool, Error> {
    let packed = File::open(part).context(part.display())?;
    let mut packed = zstd::Decoder::new(packed).context(part.display())?;
    let mut out = File::create(to).context(to.display())?;
    let (mut sum, mut size, mut block) = (Sha256::new(), 0u64, vec![0u8; 1 << 20]);
    loop {
        if stop() {
            return Ok(false);
        }
        let n = packed.read(&mut block).context(part.display())?;
        if n == 0 {
            break;
        }
        size += n as u64;
        // No more is written than was announced.
        if size > file.bytes {
            break;
        }
        sum.update(&block[..n]);
        out.write_all(&block[..n]).context(to.display())?;
    }
    if size != file.bytes || sum.finish_hex() != file.sha256 {
        return Err(err!("{}: unpacked it is not what was published", file.file));
    }
    out.sync_all().context(to.display())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use theta_runtime::sha256::hex;
    use theta_runtime::tempdir::TempDir;

    /// A published file of some bytes in a folder that plays the web, and its list.
    fn published(web: &Path, text: &[u8]) -> (String, Published) {
        let packed = zstd::encode_all(text, 3).unwrap();
        let name = "3max-10bb.bin.abc.zst";
        std::fs::write(web.join(name), &packed).unwrap();
        let list = serde_json::json!({"version": 1, "files": [
            {"file": "3max-10bb.bin", "players": 3, "stack_bb": 10, "passes": 5, "from": "x", "bytes": text.len(), "sha256": hex(text),
             "download": name, "download_bytes": packed.len(), "download_sha256": hex(&packed)},
            {"file": "../evil.bin", "bytes": 1, "sha256": "", "download": name, "download_bytes": 1, "download_sha256": ""}]});
        std::fs::write(web.join("tables.json"), list.to_string()).unwrap();
        let from = format!("file://{}", web.display());
        let all = self::list(&from).unwrap();
        // A name that leads out of the folder is not offered.
        assert_eq!(all.len(), 1);
        (from, all[0].clone())
    }

    #[test]
    fn a_file_comes_whole_or_not_at_all() {
        let (web, here) = (TempDir::new("fetched-web"), TempDir::new("fetched-here"));
        let text: Vec<u8> = (0..300_000u32)
            .flat_map(|x| (x * x).to_le_bytes())
            .collect();
        let (from, file) = published(web.path(), &text);
        let place = here.path().join("3max-10bb.bin");
        // Stopped at once: nothing is in its place.
        assert!(matches!(
            fetch(&from, &file, here.path(), &|_| {}, &|| true),
            Ok(None)
        ));
        assert!(!place.exists());
        let said = RefCell::new(Vec::new());
        let say = |n| said.borrow_mut().push(n);
        let got = fetch(&from, &file, here.path(), &say, &|| false).unwrap();
        assert_eq!(got.as_deref(), Some(&*place));
        assert!(std::fs::read(&place).unwrap() == text);
        assert_eq!(said.borrow().last(), Some(&file.download_bytes));
        // Nothing else is left behind.
        assert_eq!(std::fs::read_dir(here.path()).unwrap().count(), 1);
    }

    #[test]
    fn it_goes_on_where_it_was_broken_off() {
        let (web, here) = (TempDir::new("fetched-web"), TempDir::new("fetched-here"));
        let (from, file) = published(web.path(), &[7; 5_000]);
        let packed = std::fs::read(web.path().join(&file.download)).unwrap();
        let part = here.path().join(format!("{}.part", file.download));
        std::fs::write(&part, &packed[..packed.len() / 2]).unwrap();
        let first = Cell::new(None);
        let say = |n| first.set(first.get().or(Some(n)));
        fetch(&from, &file, here.path(), &say, &|| false)
            .unwrap()
            .unwrap();
        assert!(first.get().unwrap() >= packed.len() as u64 / 2);
        assert_eq!(
            std::fs::read(here.path().join(&file.file)).unwrap(),
            [7; 5_000]
        );
    }

    #[test]
    fn what_is_not_what_was_published_is_refused() {
        let (web, here) = (TempDir::new("fetched-web"), TempDir::new("fetched-here"));
        let (from, file) = published(web.path(), &[7; 5_000]);
        let place = here.path().join(&file.file);
        std::fs::write(&place, "the old one").unwrap();
        let refused =
            |file: &Published| fetch(&from, file, here.path(), &|_| {}, &|| false).is_err();
        assert!(refused(&Published {
            sha256: hex("other"),
            ..file.clone()
        }));
        assert!(refused(&Published {
            bytes: 100,
            ..file.clone()
        }));
        assert!(refused(&Published {
            download_sha256: hex("other"),
            ..file.clone()
        }));
        assert!(refused(&Published {
            download: "none.zst".into(),
            ..file.clone()
        }));
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "the old one");
        assert!(list("file:///nowhere").is_err());
    }
}
