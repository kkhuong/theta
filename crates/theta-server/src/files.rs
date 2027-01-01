//! Files for the GUI: the server runs on the machine that holds the hands, so
//! the GUI's file dialogs browse this machine's disk through it.
//!
//! * `GET /api/fs/info`: `{"workspace", "home", "work", "open", "separator"}`. The file dialogs start in
//!   `workspace` (`theta-website http --workspace DIR`, default the home directory); `work` is a
//!   directory of the server's own for hands that have not been saved anywhere yet and for uploads,
//!   `open` the one in it for the 3-way solves a page shows (cleared: `clear_old_work`).
//! * `GET /api/fs/list?path=DIR[&hidden=1]`: `{"path", "parent", "entries": [{"name", "path",
//!   "dir", "size", "modified", "kind"}]}`, directories first, names in order. `kind`: what a `.theta` file holds ("preflop",
//!   "postflop", "multiway"), else null.
//! * `GET /api/fs/stat?path=P`: `{"path", "exists", "dir", "size", "modified"}`.
//! * `GET /api/fs/download?path=FILE`: the file, as an attachment (for a browser on another machine).
//! * `POST /api/fs/upload?name=NAME` with the file as the body puts it into `work`/uploads;
//!   `?path=FILE[&overwrite=1]` writes that file. Answers `{"path", "size"}`.
//! * `POST /api/fs/mkdir` `{"path"}` creates a directory.
//! * `POST /api/fs/remove` `{"path"}` deletes a file, inside `work` only: what the pages clear by themselves.
//! * `POST /api/fs/delete` `{"path"}` deletes a file, or an empty folder, that a person chose, anywhere in the root.
//! * `POST /api/fs/move` `{"path", "to"}` moves or renames a file or folder in the root; 409 where `to` exists. Answers `{"path"}`, the new one.
//!
//! **The root.** `theta-website` keeps every file it reads or writes in one directory, the root:
//! `~/theta` unless `--root DIR` names another (`--workspace` is the old name of the option). The
//! file dialogs start there and cannot leave it, the operations (`/api/<operation>`, jobs, MCP)
//! and the live sessions refuse a file outside it, the server's own files go to `work` inside it
//! and its temporary files to `tmp` inside it (`TMPDIR`). [`confine_to`] sets it up; without it
//! (the library used on its own, as the tests do) nothing is confined.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

/// Largest file accepted by `upload`. It is held in memory while it arrives.
pub const MAX_UPLOAD_BYTES: usize = 512 << 20;

fn workspace_cell() -> &'static Mutex<Option<PathBuf>> {
    static WORKSPACE: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    WORKSPACE.get_or_init(Default::default)
}

fn root_cell() -> &'static Mutex<Option<PathBuf>> {
    static ROOT: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    ROOT.get_or_init(Default::default)
}

/// Where the GUI's file dialogs start when nothing is confined. Without it: the home directory,
/// else the current one.
pub fn set_workspace(dir: impl Into<PathBuf>) {
    *workspace_cell().lock().unwrap() = Some(dir.into());
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).filter(|p| p.is_dir())
}

/// `~/theta`: the root when `--root` names none.
pub fn default_root() -> PathBuf {
    home().unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))).join("theta")
}

/// Confines the server to `dir`: creates it with `work` and `tmp` in it, points the temporary
/// directory of the process (and of the programs it starts) at `tmp`, and from then on refuses
/// files outside it. Call it before any thread starts. Returns the root as it is on disk.
pub fn confine_to(dir: impl Into<PathBuf>) -> Result<PathBuf, Error> {
    let dir = dir.into();
    let dir = if dir.is_absolute() { dir } else { std::env::current_dir()?.join(dir) };
    for sub in ["", "work", "tmp"] {
        let at = dir.join(sub);
        std::fs::create_dir_all(&at).context(format_args!("cannot create {}", at.display()))?;
    }
    let root = theta_runtime::tempdir::canonical(&dir).context(format_args!("cannot open {}", dir.display()))?;
    // SAFETY of set_var: called from main before the server starts its threads.
    std::env::set_var("TMPDIR", root.join("tmp"));
    std::env::set_var("TMP", root.join("tmp"));
    std::env::set_var("TEMP", root.join("tmp"));
    *root_cell().lock().unwrap() = Some(root.clone());
    *workspace_cell().lock().unwrap() = Some(root.clone());
    clear_old_work(&root.join("work"), LEFT_FOR);
    // The files UPI commands name (`upi`: dump_tree, load_tree, ...) are confined too.
    theta_api::postflop::set_path_guard(|path: &str| {
        let at = allowed(path)?;
        not_among_pages_files(&at)?;
        Ok(at)
    });
    Ok(root)
}

/// How long the 3-way pages' own files stay in `work` when nobody removed them: a page takes its own away (`js/holders.js`), but not one whose
/// browser never came back.
const LEFT_FOR: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

/// The folder in `work` for the solves a page shows and nobody saved: only files the page names itself go here, so only these are cleared.
fn open_dir(work: &Path) -> PathBuf {
    work.join("open")
}

/// Whether `name` is one the 3-way page gives (`3way-MILLISECONDS-XXXXXX.theta`; `js/api.js` newWorkFile, ownWorkFile), not one a person did:
/// Save… proposes `3way-BOARD.theta`, and any folder can be chosen.
fn own_work_file(name: &str) -> bool {
    let rest = name.strip_prefix("3way-").and_then(|n| n.strip_suffix(".theta"));
    rest.and_then(|r| r.split_once('-')).is_some_and(|(time, tail)| {
        time.len() >= 13
            && time.bytes().all(|b| b.is_ascii_digit())
            && tail.len() == 6
            && tail.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    })
}

/// Refuses to write a person's file into [`open_dir`], where it would be cleared away: only a new file with a page's own name goes there.
/// (Replacing one of them would give a person's save a page's name.)
fn for_pages_only(path: &Path) -> Result<(), Error> {
    let own = path.file_name().is_some_and(|n| own_work_file(&n.to_string_lossy()));
    let new = std::fs::symlink_metadata(path).is_err();
    if own && new { Ok(()) } else { not_among_pages_files(path) }
}

/// Refuses any file in [`open_dir`]. Both are compared as they really are: the folder may be a link, or be written `Work/Open` on a disk that
/// takes that for the same.
fn not_among_pages_files(path: &Path) -> Result<(), Error> {
    let Some(root) = root() else { return Ok(()) };
    let open = open_dir(&root.join("work"));
    if !resolve(path, &root).starts_with(resolve(&open, &root)) {
        return Ok(());
    }
    Err(err!("{} is Theta's own folder for solves nobody saved, and it is cleared. Save in another folder.", open.display()))
}

/// Removes the 3-way page's own files ([`open_dir`], [`own_work_file`]: both) not written for `age`.
fn clear_old_work(work: &Path, age: std::time::Duration) {
    for file in std::fs::read_dir(open_dir(work)).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let old = || file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t > age);
        if own_work_file(&name) && old() {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// The directory the server is confined to, if it is.
pub fn root() -> Option<PathBuf> {
    root_cell().lock().unwrap().clone()
}

pub fn workspace() -> PathBuf {
    workspace_cell()
        .lock()
        .unwrap()
        .clone()
        .or_else(home)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The server's own directory for unsaved hands and uploads. It outlives the server, so that a
/// page reloaded after a restart finds its hands again. `work` in the root; unconfined,
/// `THETA_WORK_DIR` or `theta-work` in the temporary directory.
pub fn work_dir() -> PathBuf {
    if let Some(root) = root() {
        return root.join("work");
    }
    theta_runtime::environment::WORK_DIR.get().unwrap_or_else(|| std::env::temp_dir().join("theta-work"))
}

/// `path` with `..` and `.` undone and links resolved on the part that exists (the file need not
/// exist yet), so that a link cannot lead out of where it is checked. Relative paths are taken from `base`.
fn resolve(path: &Path, base: &Path) -> PathBuf {
    let joined = if path.is_absolute() { path.to_path_buf() } else { base.join(path) };
    let mut plain = PathBuf::new();
    for part in joined.components() {
        match part {
            std::path::Component::ParentDir => {
                plain.pop();
            }
            std::path::Component::CurDir => {}
            other => plain.push(other),
        }
    }
    let mut existing = plain.clone();
    let mut rest = Vec::new();
    let mut links = 0;
    while !existing.exists() {
        // A link to a file that is not there: what is written to it goes where it points. (A ring of links has no end: 40, as Linux.)
        if let (Ok(to), true) = (std::fs::read_link(&existing), links < 40) {
            links += 1;
            let real = |p: PathBuf| theta_runtime::tempdir::canonical(&p).unwrap_or(p);
            let mut at = real(existing.parent().unwrap_or(base).to_path_buf());
            for part in to.components() {
                match part {
                    std::path::Component::ParentDir => {
                        at = real(at); // of a link in the way, the folder it leads to
                        at.pop();
                    }
                    std::path::Component::CurDir => {}
                    other => at.push(other),
                }
            }
            existing = at;
            continue;
        }
        match (existing.file_name().map(|n| n.to_os_string()), existing.parent().map(Path::to_path_buf)) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                existing = parent;
            }
            _ => break,
        }
    }
    let mut resolved = theta_runtime::tempdir::canonical(&existing).unwrap_or(existing);
    for name in rest.into_iter().rev() {
        resolved.push(name);
    }
    resolved
}

/// What the desktop shell let the server use besides the root: a directory and everything in
/// it, or one file (and the files written beside it, `FILE.*`, such as a Pio export's
/// `FILE.theta.json`).
#[derive(Clone, Debug, PartialEq)]
enum Grant {
    Dir(PathBuf),
    File(PathBuf),
}

fn granted_cell() -> &'static Mutex<Vec<Grant>> {
    static GRANTED: OnceLock<Mutex<Vec<Grant>>> = OnceLock::new();
    GRANTED.get_or_init(Default::default)
}

/// Most grants kept; the oldest file grants go first (a long session opens many files).
const MAX_GRANTS: usize = 4096;

/// Lets a confined server use a directory outside its root (with everything in it), as the
/// desktop app does for its Sims folder. `path` must be absolute; returns it as resolved.
pub fn grant_dir(path: impl AsRef<Path>) -> Result<PathBuf, Error> {
    grant(path.as_ref(), true)
}

/// Lets a confined server use one file outside its root (and the files it writes beside it,
/// `FILE.*`): the desktop app grants each file the user picked in the system's Open or Save
/// panel, dropped on the window or opened from Finder / Explorer. `path` must be absolute; the
/// file need not exist yet. Returns it as resolved.
pub fn grant_file(path: impl AsRef<Path>) -> Result<PathBuf, Error> {
    grant(path.as_ref(), false)
}

fn grant(path: &Path, dir: bool) -> Result<PathBuf, Error> {
    if !path.is_absolute() {
        return Err(err!("{} is not an absolute path", path.display()));
    }
    let resolved = resolve(path, Path::new("/"));
    if resolved.parent().is_none() {
        return Err(err!("{} is a whole disk", path.display()));
    }
    let grant = if dir { Grant::Dir(resolved.clone()) } else { Grant::File(resolved.clone()) };
    let mut list = granted_cell().lock().unwrap();
    if !list.contains(&grant) {
        if list.len() >= MAX_GRANTS {
            if let Some(oldest) = list.iter().position(|g| matches!(g, Grant::File(_))) {
                list.remove(oldest);
            }
        }
        list.push(grant);
    }
    Ok(resolved)
}

/// Whether a grant covers `resolved` (a resolved path).
fn is_granted(resolved: &Path) -> bool {
    granted_cell().lock().unwrap().iter().any(|g| match g {
        Grant::Dir(dir) => resolved.starts_with(dir),
        Grant::File(file) => {
            resolved == file
                || (resolved.parent() == file.parent()
                    && match (resolved.file_name(), file.file_name()) {
                        (Some(name), Some(base)) => {
                            let (name, base) = (name.to_string_lossy(), base.to_string_lossy());
                            name.len() > base.len() + 1 && name.starts_with(&*base) && name[base.len()..].starts_with('.')
                        }
                        _ => false,
                    })
        }
    })
}

/// `path` if the server may use it: inside the root (relative paths are taken from the root),
/// or covered by a grant of the desktop app ([`grant_dir`], [`grant_file`]), links followed.
/// Unconfined, any path.
pub fn allowed(path: impl AsRef<Path>) -> Result<PathBuf, Error> {
    let path = path.as_ref();
    let Some(root) = root() else { return Ok(path.to_path_buf()) };
    let resolved = resolve(path, &root);
    if resolved.starts_with(&root) || is_granted(&resolved) {
        Ok(resolved)
    } else {
        Err(theta_runtime::fault::said::file_outside(&root.display().to_string()).error(format!("{} is outside {}, the only directory this server uses", path.display(), root.display())))
    }
}

/// Argument names that hold a file, wherever they are in a request.
const PATH_KEYS: [&str; 13] =
    ["path", "save", "save_viewer", "output", "file", "to", "save_to", "library", "work", "input", "dir", "db", "cache_dir"];

/// How a request's value under `key` is confined, for operation `op`.
enum Kind {
    /// A file or folder: must be [`allowed`].
    Path,
    /// A file or folder that is written: [`allowed`], and not in the pages' own folder ([`for_pages_only`]).
    Save,
    /// A list of files (`library_edit`'s `from`).
    Paths,
    /// Not a file (a model's name under a key that is a file elsewhere): left as it is.
    Name,
    /// Anything else: its contents are looked at.
    Other,
}

fn kind(op: &str, key: &str, value: &Value) -> Kind {
    match (op, key, value) {
        // Model names, not files (model_copy's `to`, model_from_vault's `save`).
        ("model_copy", "to", _) | ("model_from_vault", "save", _) => Kind::Name,
        (_, "from", Value::Array(_)) => Kind::Paths,
        // A fast pack is a built-in pack's name or a .json file.
        (_, "pack", Value::String(text)) if text.to_ascii_lowercase().ends_with(".json") => Kind::Path,
        (_, "save" | "save_viewer" | "save_to" | "output" | "to", Value::String(_)) => Kind::Save,
        (op, "path", Value::String(_)) if op.ends_with("_save") => Kind::Save,
        (_, key, Value::String(_)) if PATH_KEYS.contains(&key) => Kind::Path,
        _ => Kind::Other,
    }
}

/// Confines the files a request names (see [`PATH_KEYS`] and [`kind`]): each must be [`allowed`]. A relative
/// path, or one with `..` in it, is replaced by the path [`allowed`] resolved it to, so that it is
/// taken from the root and not from the process's current directory, and the operation opens the
/// file that was checked; an absolute path without `..` is left as given, so that the paths a
/// client sees in answers are the ones it sent. Values that are not files (`"builtin"`, a live
/// session `"live:<id>"`) pass unchanged.
pub fn confine_request(value: Value) -> Result<Value, Error> {
    confine_operation("", value)
}

/// [`confine_request`] for the arguments of operation `op` (some keys hold a name for one operation and a file
/// for the others).
pub fn confine_operation(op: &str, mut value: Value) -> Result<Value, Error> {
    if root().is_none() {
        return Ok(value);
    }
    fn confine(inner: &mut Value) -> Result<(), Error> {
        let Value::String(text) = &*inner else { return Ok(()) };
        if text.is_empty() || text == "builtin" || text.starts_with("live:") {
            return Ok(());
        }
        let text = &theta_runtime::files::in_home(text).unwrap_or_else(|| text.clone());
        let resolved = allowed(text)?;
        let given = Path::new(text);
        let plain = given.is_absolute() && !given.components().any(|c| matches!(c, std::path::Component::ParentDir));
        if !plain || given.as_os_str() != inner.as_str().unwrap_or_default() {
            *inner = Value::String(resolved.to_string_lossy().into_owned());
        }
        Ok(())
    }
    fn walk(op: &str, value: &mut Value) -> Result<(), Error> {
        match value {
            Value::Object(map) => {
                for (key, inner) in map.iter_mut() {
                    match kind(op, key, inner) {
                        Kind::Path => confine(inner)?,
                        Kind::Save => {
                            confine(inner)?;
                            for_pages_only(Path::new(inner.as_str().unwrap_or_default()))?;
                        }
                        Kind::Paths => {
                            if let Value::Array(items) = inner {
                                items.iter_mut().try_for_each(confine)?;
                            }
                        }
                        Kind::Name => {}
                        Kind::Other => walk(op, inner)?,
                    }
                }
                Ok(())
            }
            Value::Array(items) => items.iter_mut().try_for_each(|item| walk(op, item)),
            _ => Ok(()),
        }
    }
    walk(op, &mut value)?;
    Ok(value)
}

/// What a file request produced.
pub enum Answer {
    Json(u16, Value),
    /// A file to hand out: name for the browser, content.
    File(String, Vec<u8>),
    MethodNotAllowed(&'static str),
}

fn error(status: u16, error: impl Into<Error>) -> Answer {
    Answer::Json(status, error.into().json())
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `%41` and `+` of a query string undone.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').filter_map(|pair| pair.split_once('=').or(Some((pair, "")))).find(|(k, _)| *k == name).map(|(_, v)| percent_decode(v))
}

fn modified(meta: &std::fs::Metadata) -> Option<u64> {
    meta.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

fn body_path(body: &[u8]) -> Result<PathBuf, Answer> {
    #[derive(serde::Deserialize)]
    struct Named {
        path: Option<String>,
    }
    let Named { path } = theta_runtime::words::body(body).map_err(|e| error(400, e.context("the request body is not {\"path\": \"...\"}")))?;
    match path {
        Some(path) if !path.is_empty() => allowed(&path).map_err(|m| error(403, m)),
        _ => Err(error(400, "\"path\" is missing")),
    }
}

/// Where a move goes: `"to"` of its body.
fn body_to(body: &[u8]) -> Result<PathBuf, Answer> {
    #[derive(serde::Deserialize)]
    struct To {
        to: String,
    }
    let To { to } = theta_runtime::words::body(body).map_err(|e| error(400, format!("the request body is not {{\"path\": \"...\", \"to\": \"...\"}}: {e}")))?;
    let to = allowed(&to).map_err(|m| error(403, m))?;
    not_among_pages_files(&to).map_err(|m| error(400, m))?;
    Ok(to)
}

/// Whether the server itself needs this folder: the root, or one it is in (the work folder).
fn needed(path: &Path) -> bool {
    [root(), Some(work_dir()), Some(open_dir(&work_dir()))].into_iter().flatten().any(|own| own.starts_with(path))
}

/// Deletes what a person chose. A folder goes only when nothing is in it: one click never takes files that were not named.
fn delete(path: &Path) -> Answer {
    if needed(path) {
        return error(400, format!("{} is a folder Theta needs", path.display()));
    }
    let gone = if path.is_dir() { std::fs::remove_dir(path) } else { std::fs::remove_file(path) };
    match gone {
        Ok(()) => Answer::Json(200, json!({"path": text(path), "removed": true})),
        Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => error(400, format!("{} is not empty: delete or move its files first", path.display())),
        Err(e) => error(if e.kind() == std::io::ErrorKind::NotFound { 404 } else { 400 }, format!("cannot delete {}: {e}", path.display())),
    }
}

fn move_to(from: &Path, to: &Path) -> Answer {
    if needed(from) {
        return error(400, format!("{} is a folder Theta needs", from.display()));
    }
    // (A name that only changes its capitals is the same file where the disk does not tell them apart.)
    let same = theta_runtime::tempdir::canonical(from).ok().is_some_and(|a| theta_runtime::tempdir::canonical(to).is_ok_and(|b| a == b));
    if to.exists() && !same {
        return error(409, format!("{} exists already", to.display()));
    }
    match theta_runtime::files::replace(from, to) {
        Ok(()) => Answer::Json(200, json!({"path": text(to)})),
        Err(e) => error(if e.kind() == std::io::ErrorKind::NotFound { 404 } else { 400 }, format!("cannot move {} to {}: {e}", from.display(), to.display())),
    }
}

/// A file name without anything that would leave the directory it is put in.
fn plain_name(name: &str) -> Option<String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    // A file of another system may have a name Windows cannot hold (`10:30.hrcz` would become a hidden stream of `10`).
    Some(if cfg!(windows) { theta_runtime::files::portable_name(name) } else { name.to_string() })
}

/// Serves `/api/fs/<what>`. `query` is the part after `?`.
pub fn handle(method: &str, what: &str, query: &str, body: &[u8]) -> Answer {
    let reading = method == "GET" || method == "HEAD";
    let path = match query_value(query, "path").filter(|p| !p.is_empty()).map(allowed).transpose() {
        Ok(path) => path,
        Err(message) => return error(403, message),
    };
    match what {
        "info" if reading => {
            let work = work_dir();
            let _ = std::fs::create_dir_all(open_dir(&work)); // and work with it: an operation makes no folder for its save
            Answer::Json(
                200,
                json!({
                    "workspace": text(&workspace()),
                    "home": root().or_else(home).map(|h| text(&h)),
                    "root": root().map(|r| text(&r)),
                    "work": text(&work),
                    "open": text(&open_dir(&work)),
                    "separator": std::path::MAIN_SEPARATOR.to_string(),
                }),
            )
        }
        "list" if reading => {
            let dir = path.unwrap_or_else(workspace);
            let hidden = query_value(query, "hidden").is_some_and(|v| v == "1" || v == "true");
            let read = match std::fs::read_dir(&dir) {
                Ok(read) => read,
                Err(e) => return error(if e.kind() == std::io::ErrorKind::NotFound { 404 } else { 400 }, format!("cannot list {}: {e}", dir.display())),
            };
            let mut entries: Vec<(bool, String, Value)> = Vec::new();
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !hidden && name.starts_with('.') {
                    continue;
                }
                // Follows links, so that a linked directory can be entered.
                let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
                let is_dir = meta.is_dir();
                // (Reports are not opened from files for now: no list offers one. Only a .theta file is looked into: a pipe would wait for ever.)
                let theta = meta.is_file() && entry.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("theta"));
                let kind = if theta { theta_api::file_kind(&entry.path()) } else { None };
                if kind == Some("report") {
                    continue;
                }
                entries.push((
                    !is_dir,
                    name.to_lowercase(),
                    json!({
                        "name": name, "path": text(&entry.path()), "dir": is_dir,
                        "size": if is_dir { Value::Null } else { json!(meta.len()) },
                        "modified": modified(&meta), "kind": kind,
                    }),
                ));
            }
            entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
            let dir = theta_runtime::tempdir::canonical(&dir).unwrap_or(dir);
            Answer::Json(
                200,
                json!({
                    "path": text(&dir),
                    "parent": if root().is_some_and(|r| r == dir) { None } else { dir.parent().map(text) },
                    "entries": entries.into_iter().map(|e| e.2).collect::<Vec<_>>(),
                }),
            )
        }
        "stat" if reading => {
            let Some(path) = path else { return error(400, "\"path\" is missing") };
            match std::fs::metadata(&path) {
                Ok(meta) => Answer::Json(
                    200,
                    json!({"path": text(&path), "exists": true, "dir": meta.is_dir(), "size": meta.len(), "modified": modified(&meta)}),
                ),
                Err(_) => Answer::Json(200, json!({"path": text(&path), "exists": false})),
            }
        }
        "download" if reading => {
            let Some(path) = path else { return error(400, "\"path\" is missing") };
            match std::fs::read(&path) {
                Ok(content) => {
                    let name = path.file_name().map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
                    Answer::File(name, content)
                }
                Err(e) => error(if e.kind() == std::io::ErrorKind::NotFound { 404 } else { 400 }, format!("cannot read {}: {e}", path.display())),
            }
        }
        "info" | "list" | "stat" | "download" => Answer::MethodNotAllowed("GET, HEAD"),
        "upload" if method == "POST" => {
            let overwrite = query_value(query, "overwrite").is_some_and(|v| v == "1" || v == "true");
            // Only a "name" upload picks a free name itself; a "path" is written where it says, "name" or not.
            let given_path = path.is_some();
            let target = match (path, query_value(query, "name")) {
                (Some(path), _) => path,
                (None, Some(name)) => {
                    let Some(name) = plain_name(&name) else { return error(400, "\"name\" is not a file name") };
                    let dir = work_dir().join("uploads");
                    if let Err(e) = std::fs::create_dir_all(&dir) {
                        return error(500, format!("cannot create {}: {e}", dir.display()));
                    }
                    // An upload never replaces an earlier one of the same name.
                    let mut target = dir.join(&name);
                    let mut n = 1;
                    while target.exists() {
                        n += 1;
                        let (stem, ext) = name.rsplit_once('.').map_or((name.as_str(), String::new()), |(s, e)| (s, format!(".{e}")));
                        target = dir.join(format!("{stem} ({n}){ext}"));
                    }
                    target
                }
                (None, None) => return error(400, "give \"name\" (into the work directory) or \"path\""),
            };
            if target.is_dir() {
                return error(400, format!("{} is a directory", target.display()));
            }
            if given_path {
                if let Err(e) = not_among_pages_files(&target) {
                    return error(400, e);
                }
            }
            if let Err(e) = theta_runtime::files::ask_before(&target, overwrite || !given_path, "path") {
                return error(409, e);
            }
            match std::fs::write(&target, body) {
                Ok(()) => Answer::Json(200, json!({"path": text(&target), "size": body.len()})),
                Err(e) => error(400, format!("cannot write {}: {e}", target.display())),
            }
        }
        "mkdir" if method == "POST" => {
            let path = match body_path(body) {
                Ok(path) => path,
                Err(answer) => return answer,
            };
            match std::fs::create_dir_all(&path) {
                Ok(()) => Answer::Json(200, json!({"path": text(&path)})),
                Err(e) => error(400, format!("cannot create {}: {e}", path.display())),
            }
        }
        "remove" if method == "POST" => {
            let path = match body_path(body) {
                Ok(path) => path,
                Err(answer) => return answer,
            };
            let inside = match (theta_runtime::tempdir::canonical(&path), theta_runtime::tempdir::canonical(&work_dir())) {
                (Ok(path), Ok(work)) => path.starts_with(&work) && path != work,
                (Err(_), _) => return Answer::Json(200, json!({"path": text(&path), "removed": false})),
                _ => false,
            };
            if !inside {
                return error(403, "only files in the server's work directory are removed");
            }
            match std::fs::remove_file(&path) {
                Ok(()) => Answer::Json(200, json!({"path": text(&path), "removed": true})),
                Err(e) => error(400, format!("cannot remove {}: {e}", path.display())),
            }
        }
        "delete" if method == "POST" => body_path(body).map_or_else(|answer| answer, |path| delete(&path)),
        "move" if method == "POST" => body_path(body).and_then(|from| Ok((from, body_to(body)?))).map_or_else(|answer| answer, |(from, to)| move_to(&from, &to)),
        "upload" | "mkdir" | "remove" | "delete" | "move" => Answer::MethodNotAllowed("POST"),
        other => error(404, format!("nothing at /api/fs/{other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_query_strings() {
        assert_eq!(percent_decode("a%20b+c%2Fd"), "a b c/d");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%41"), "%zzA");
        assert_eq!(percent_decode("%C3%A9"), "é");
        assert_eq!(query_value("path=%2Ftmp%2Fx&hidden=1", "path").as_deref(), Some("/tmp/x"));
        assert_eq!(query_value("path=%2Ftmp%2Fx&hidden=1", "hidden").as_deref(), Some("1"));
        assert_eq!(query_value("flag", "flag").as_deref(), Some(""));
        assert_eq!(query_value("a=1", "b"), None);
    }

    #[test]
    fn upload_names_stay_in_their_directory() {
        assert_eq!(plain_name("../../etc/passwd").as_deref(), Some("passwd"));
        assert_eq!(plain_name("C:\\x\\hand.hrcz").as_deref(), Some("hand.hrcz"));
        assert_eq!(plain_name(".."), None);
        let colon = if cfg!(windows) { "10_30.hrcz" } else { "10:30.hrcz" };
        assert_eq!(plain_name("10:30.hrcz").as_deref(), Some(colon));
        assert_eq!(plain_name("dir/"), None);
    }

    #[test]
    fn old_work_files_of_the_3_way_page_go() {
        use std::time::Duration;
        let td = theta_runtime::tempdir::TempDir::new("old-work");
        std::fs::create_dir(td.join("open")).unwrap();
        let own = ["open/3way-1798272000000-ab12cd.theta"];
        // The page's kind of name outside its folder, and other names in it.
        let kept = [
            "3way-1798272000000-ab12cd.theta",
            "3way-Kh7d2c5s9h.theta",
            "open/3way-Kh7d2c5s9h.theta",
            "open/3way-1798272000000-final2.theta.bak",
            "open/3way-2-ab12cd.theta",
            "open/preflop-1.hrcz",
        ];
        for name in own.iter().chain(&kept) {
            std::fs::write(td.join(name), "x").unwrap();
        }
        super::clear_old_work(&td, Duration::from_secs(60));
        assert!(own.iter().all(|n| td.join(n).exists()), "a new one stays");
        for name in own.iter().chain(&kept) {
            let file = std::fs::File::options().write(true).open(td.join(name)).unwrap();
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(61)).unwrap();
        }
        super::clear_old_work(&td, Duration::from_secs(60));
        assert!(!own.iter().any(|n| td.join(n).exists()));
        assert!(kept.iter().all(|n| td.join(n).exists()), "only its own files, none a person named");
    }
}
