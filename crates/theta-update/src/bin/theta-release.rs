//! `theta-release`: the releasing side of the updates (README.md, "Updates").

use theta_update::code::{new_key, now_iso};
use theta_update::{fetch_url, local_version, open, release, seal, Config, Release};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const USAGE: &str = "\
Releases of pie-rs. Run inside the copy to release from (a clone on main).

Usage:
  theta-release ship [--no-checks] < message.txt
        Checks (cargo build --release, cargo test --release), commits everything with the
        message on standard input, pushes to main, then publishes the version, sealed, to
        the public version file. --no-checks skips the build and the tests.
  theta-release publish
        Publishes the version of the last commit again (it must be pushed): after a ship
        whose last step failed.
  theta-release status
        This copy's version and the one that is published.
  theta-release seal VERSION [TITLE] [--key HEX] [--at TIME]
        Prints a sealed line for the public file.
  theta-release open [--key HEX] < line
        Opens a sealed line: {\"version\", \"at\", \"title\"}.
  theta-release key
        Prints a new random key for release.json.

release.json of the copy names the public file (versionUrl), the repository it lies in
(versionRepo) and holds the key (versionKey). The clone of the public repository is kept in
~/.theta-release/software-version (THETA_RELEASE_DIR names another directory than ~/.theta-release).
";

fn root() -> Result<PathBuf, String> {
    let output = Command::new("git").args(["rev-parse", "--show-toplevel"]).output().map_err(|e| format!("git could not be started: {e}"))?;
    if !output.status.success() {
        return Err("Run this inside the program's repository.".to_string());
    }
    let top = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    // In the ~/Code monorepo the git top level holds several projects: the program is the
    // folder with release.json at or above the current one (scripts/ship.sh starts in it).
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    loop {
        if dir.join("release.json").is_file() {
            return Ok(dir);
        }
        if dir == top || !dir.pop() {
            return Ok(top);
        }
    }
}

fn stdin_text() -> Result<String, String> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

/// Takes `--name VALUE` out of the arguments.
fn option(args: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    match args.iter().position(|a| a == name) {
        None => Ok(None),
        Some(at) if at + 1 < args.len() => {
            args.remove(at);
            Ok(Some(args.remove(at)))
        }
        Some(_) => Err(format!("{name} needs a value")),
    }
}

fn key(args: &mut Vec<String>) -> Result<String, String> {
    match option(args, "--key")? {
        Some(key) => Ok(key),
        None => Ok(Config::load(Some(&root()?))?.version_key),
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let command = if args.is_empty() { String::new() } else { args.remove(0) };
    match command.as_str() {
        "ship" => {
            let checks = match args.as_slice() {
                [] => true,
                [flag] if flag == "--no-checks" => false,
                _ => return Err(USAGE.to_string()),
            };
            let root = root()?;
            let message = stdin_text()?;
            let released = release::ship(release::Ship {
                root: &root,
                message: &message,
                checks,
                release_dir: &release::release_dir(),
                fetch: &fetch_url,
                step: &mut |text| println!("\n▸ {text}"),
            })?;
            println!("\nShipped pie-rs {}. Every copy offers it within about ten minutes.", released.version);
            Ok(())
        }
        "publish" if args.is_empty() => {
            let root = root()?;
            let config = Config::load(Some(&root))?;
            let version = local_version(&root).ok_or("version.txt has no version")?;
            let output = Command::new("git").args(["log", "-1", "--format=%s"]).current_dir(&root).output().map_err(|e| e.to_string())?;
            let title = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let released = release::publish(&root, &config, &release::release_dir(), version, &title)?;
            println!("Published version {}: {}", released.version, released.title);
            Ok(())
        }
        "status" if args.is_empty() => {
            let root = root()?;
            let config = Config::load(Some(&root))?;
            println!("this copy: version {}", local_version(&root).map_or("?".to_string(), |v| v.to_string()));
            match fetch_url(&config.version_url)? {
                theta_update::Fetched::Missing => println!("published: nothing yet ({})", config.version_url),
                theta_update::Fetched::Text(text) => match open(&text, &config.version_key) {
                    Some(release) => println!("published: version {} at {}: {}", release.version, release.at, release.title),
                    None => println!("published: a file that this copy's key does not open ({})", config.version_url),
                },
            }
            Ok(())
        }
        "seal" => {
            let key = key(&mut args)?;
            let at = option(&mut args, "--at")?.unwrap_or_else(now_iso);
            let (version, title) = match args.as_slice() {
                [version] => (version, ""),
                [version, title] => (version, title.as_str()),
                _ => return Err(USAGE.to_string()),
            };
            let version = version.parse::<u64>().ok().filter(|v| *v >= 1).ok_or("VERSION must be a whole number, at least 1")?;
            println!("{}", seal(&Release { version, at, title: title.to_string() }, &key)?);
            Ok(())
        }
        "open" => {
            let key = key(&mut args)?;
            if !args.is_empty() {
                return Err(USAGE.to_string());
            }
            let release = open(&stdin_text()?, &key).ok_or("not readable: not made with this key, or damaged")?;
            println!("{}", serde_json::json!({"version": release.version, "at": release.at, "title": release.title}));
            Ok(())
        }
        "key" if args.is_empty() => {
            println!("{}", new_key()?);
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{}", message.trim_end());
            ExitCode::FAILURE
        }
    }
}
