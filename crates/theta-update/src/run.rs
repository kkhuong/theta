//! Running git, cargo and curl: with a time limit, without a terminal to ask questions on.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) struct Run<'a> {
    pub program: &'a str,
    pub args: &'a [&'a str],
    pub cwd: Option<&'a Path>,
    pub timeout: Duration,
    /// How many of the last lines of what the program wrote make the error message.
    pub error_lines: usize,
}

impl<'a> Run<'a> {
    pub fn new(program: &'a str, args: &'a [&'a str]) -> Run<'a> {
        Run {
            program,
            args,
            cwd: None,
            timeout: Duration::from_secs(120),
            error_lines: 3,
        }
    }

    pub fn in_dir(mut self, dir: &'a Path) -> Run<'a> {
        self.cwd = Some(dir);
        self
    }

    pub fn timeout(mut self, seconds: u64) -> Run<'a> {
        self.timeout = Duration::from_secs(seconds);
        self
    }

    pub fn error_lines(mut self, lines: usize) -> Run<'a> {
        self.error_lines = lines;
        self
    }

    /// What the program wrote to standard output, trimmed; or why it failed.
    pub fn output(self) -> Result<String, Error> {
        self.watched(&mut |_| {})
    }

    /// The same; `line` is given every line the program writes to standard error as it comes.
    pub fn watched(self, line: &mut dyn FnMut(&str)) -> Result<String, Error> {
        let mut command = Command::new(self.program);
        command
            .args(self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // git must fail rather than wait for a name or a password nobody will type.
        command.env("GIT_TERMINAL_PROMPT", "0");
        if let Some(dir) = self.cwd {
            command.current_dir(dir);
        }
        let mut child = command
            .spawn()
            .context(format_args!("{} could not be started", self.program))?;
        let mut stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let out = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stdout.read_to_end(&mut text);
            text
        });
        let (sender, receiver) = std::sync::mpsc::channel::<String>();
        let err = std::thread::spawn(move || {
            for text in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                if sender
                    .send(String::from_utf8_lossy(&text).trim_end().to_string())
                    .is_err()
                {
                    break;
                }
            }
        });

        let deadline = Instant::now() + self.timeout;
        let mut written: Vec<String> = Vec::new();
        let mut take = |written: &mut Vec<String>, wait: Duration| {
            let mut next = receiver.recv_timeout(wait).ok();
            while let Some(text) = next {
                line(&text);
                written.push(text);
                next = receiver.try_recv().ok();
            }
        };
        let status = loop {
            take(&mut written, Duration::from_millis(40));
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {}
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err!(
                        "{} did not finish within {} seconds",
                        self.program,
                        self.timeout.as_secs()
                    ));
                }
                Err(e) => return Err(e).context(&self.program),
            }
        };
        let _ = err.join();
        take(&mut written, Duration::ZERO);
        let stdout = String::from_utf8_lossy(&out.join().unwrap_or_default())
            .trim()
            .to_string();
        if status.success() {
            return Ok(stdout);
        }
        let mut lines: Vec<&str> = written
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            lines = stdout
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
        }
        let tail = lines[lines.len().saturating_sub(self.error_lines)..].join(" ");
        Err(if tail.is_empty() {
            err!("{} failed ({status})", self.program)
        } else {
            Error::new(tail)
        })
    }
}

/// `git ARGS` in `dir`.
pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String, Error> {
    Run::new("git", args).in_dir(dir).output()
}
