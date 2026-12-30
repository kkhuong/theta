//! `theta-release`: the releasing side of the updates (README.md, "Updates").

use theta_update::code::{new_key_pair, now_iso, signing_key_from_env, PUBLIC_KEY, SIGNING_KEY_ENV};
use theta_update::{fetch_url, local_version, open, release, seal, Config, Release};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const USAGE: &str = "\
Releases of pie-rs. Run inside the copy to release from (a clone on main).

Usage:
  theta-release ship [--no-checks] < message.txt
        Checks (cargo build --release, cargo test --release), commits everything with the
        message on standard input, pushes to main, then publishes the version, signed, to
        the public version file. --no-checks skips the build and the tests.
  theta-release publish
        Publishes the version of the last commit again (it must be pushed): after a ship
        whose last step failed.
  theta-release status
        This copy's version and the one that is published.
  theta-release seal VERSION [TITLE] [--at TIME]
        Prints a signed line for the public file.
  theta-release open [--public-key HEX] < line
        Checks a signed line and prints it: {\"version\", \"at\", \"title\"}.
  theta-release key FILE
        Writes a new private signing key to FILE (mode 600; never an existing file) and
        prints its public key, for PUBLIC_KEY in crates/theta-update/src/code.rs.

ship, publish and seal sign with the private key in UPDATE_SIGNING_KEY (64 hex digits); it
must belong to the public key built into the program. release.json of the copy names the
public file (versionUrl) and the repository it lies in (versionRepo). The clone of the public repository is kept in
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

fn signing_key() -> Result<String, String> {
    signing_key_from_env(PUBLIC_KEY)
}

/// Writes a new private key to `path` (created, never replaced; mode 600 on Unix) and returns the public key.
fn write_new_key(path: &str) -> Result<String, String> {
    use std::io::Write;
    let (private, public) = new_key_pair()?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| format!("{path}: {e}"))?;
    file.write_all(format!("{private}\n").as_bytes()).map_err(|e| format!("{path}: {e}"))?;
    Ok(public)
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
            let signing_key = signing_key()?;
            let message = stdin_text()?;
            let released = release::ship(release::Ship {
                root: &root,
                message: &message,
                checks,
                release_dir: &release::release_dir(),
                fetch: &fetch_url,
                step: &mut |text| println!("\n▸ {text}"),
                signing_key: &signing_key,
                public_key: PUBLIC_KEY,
            })?;
            println!("\nShipped theta {}. Every copy offers it within about ten minutes.", released.version);
            Ok(())
        }
        "publish" if args.is_empty() => {
            let root = root()?;
            let signing_key = signing_key()?;
            let config = Config::load(Some(&root))?;
            let version = local_version(&root).ok_or("version.txt has no version")?;
            let output = Command::new("git").args(["log", "-1", "--format=%s"]).current_dir(&root).output().map_err(|e| e.to_string())?;
            let title = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let released = release::publish(&root, &config, &release::release_dir(), version, &title, &signing_key)?;
            println!("Published version {}: {}", released.version, released.title);
            Ok(())
        }
        "status" if args.is_empty() => {
            let root = root()?;
            let config = Config::load(Some(&root))?;
            println!("this copy: version {}", local_version(&root).map_or("?".to_string(), |v| v.to_string()));
            match fetch_url(&config.version_url)? {
                theta_update::Fetched::Missing => println!("published: nothing yet ({})", config.version_url),
                theta_update::Fetched::Text(text) => match open(&text, PUBLIC_KEY) {
                    Some(release) => println!("published: version {} at {}: {}", release.version, release.at, release.title),
                    None => println!("published: a file not signed with this program's release key ({})", config.version_url),
                },
            }
            Ok(())
        }
        "seal" => {
            let key = signing_key()?;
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
            let key = option(&mut args, "--public-key")?.unwrap_or_else(|| PUBLIC_KEY.to_string());
            if !args.is_empty() {
                return Err(USAGE.to_string());
            }
            let release = open(&stdin_text()?, &key).ok_or("refused: not signed with this key, or damaged")?;
            println!("{}", serde_json::json!({"version": release.version, "at": release.at, "title": release.title}));
            Ok(())
        }
        "key" if args.len() == 1 => {
            let public = write_new_key(&args[0])?;
            eprintln!("Wrote the private key to {}. Keep it out of the repository; releases read it from {SIGNING_KEY_ENV}.", args[0]);
            println!("{public}");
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
    theta_runtime::environment::start();
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{}", message.trim_end());
            ExitCode::FAILURE
        }
    }
}
