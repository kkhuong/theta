"""What works on macOS and Linux and fails on Windows, found in the source: scripts/check-windows.sh runs this (check-arch group
10, so pre-ci, test-affected, integrate and CI's lint too). Every rule stands for failures that cost a CI round each
(results/windows_kinds_2026-12-24: the 69 of 2026-12-19 to 24, and what the sweep of that day found).

    check_windows.py [--root THETA] [--rules] [--allowed] [--self-test]

A line that is right as it is says why, on itself or in the comment lines just above it:

    // windows: only compared with another canonical path          (Rust; `#` in scripts and workflows)

The reason is required: at least three words. --allowed lists every such line, --rules the rules. Standard library
only; about two seconds. Text rules with a little context, not a parser: they know comments, strings, test code and the
end of a statement, so new rules should stay that simple. Exit 1 with one line per finding, 0 without.
"""
import os
import re
import subprocess
import sys

REASON = re.compile(r"(?://|#)[/!]?\s*(?:.*\s)?windows:\s*(\S+\s+\S+\s+\S+.*)")
FOUND, ALLOWED = [], []

RULES = {
    "canonicalize": "canonicalize() gives `\\\\?\\C:\\...` on Windows: git refuses it and `/name` cannot be joined to it. Use theta_runtime::tempdir::canonical",
    "rename": "fs::rename fails on Windows while another program holds a file. Use theta_runtime::files::{replace, write_whole, write_whole_with}",
    "read-handle": "Windows refuses to flush a file opened for reading only (error 5). Open it for writing before sync_all",
    "append-truncate": "Windows refuses set_len on a handle opened with append(true) (error 5). Open it with write(true) and seek",
    "mapped-write": "Windows refuses to write a file that is still mapped (error 1224). Drop the mapping first (end its scope)",
    "zip-system": "the zip crate writes `made by DOS` on Windows: other bytes. Add .system(zip::System::Unix)",
    "relative-path-text": "a path below a folder has `\\` on Windows. Add .replace('\\\\', \"/\") where it is compared or served",
    "clap-name": "clap prints `theta.exe` in help and errors on Windows. Give the command a bin_name",
    "clock-bar": "a test that fails when the machine is slow (Windows sleeps in 16 ms steps, CI starts threads late). Check order or counts",
    "fixed-sleep": "a test that sleeps and then expects something to have happened. Wait for the event itself (a loop with a deadline)",
    "file-time": "two writes within one step of the clock have equal file times. Compare the contents, or set the times by hand",
    "system-text": "the system's own error text differs on Windows. Check the kind or that there is a text",
    "unix-path": "a Unix path: `/tmp` and `/dev` are not on Windows. Use theta_runtime::tempdir::TempDir",
    "unix-program": "this program is not on Windows. Say what happens there",
    "hand-made-temp": "a test's folder under temp_dir() stays behind when it fails. Use theta_runtime::tempdir::TempDir",
    "python-encoding": "Python reads and writes cp1252 on Windows. Add encoding=\"utf-8\"",
    "python-name": "Windows has `python`; its `python3` opens the Store. Choose the one that runs (scripts/bench.sh, PY)",
    "git-line-ends": "Git for Windows checks files out with `\\r\\n` unless told otherwise. Clone with -c core.autocrlf=false",
    "bash-time": "Git Bash's `time` can write 3.000 s as `2.:00`. Read it as scripts/bench.sh's stats does",
    "mac-bash": "(macOS, not Windows) its bash is 3.2: no loop or `case` in `${x:-$(..)}`, no mapfile, `${x,,}`, declare -A, `&>>`. Write plain lines",
    "stale-reason": "this `windows:` reason allows nothing any more. Remove it",
    "file-name": "Windows cannot check this file out (`< > : \" | ? *`, a device's name, a dot or space at the end, over 180 characters, or two names that differ in case)",
}

# Where a rule does not apply: the helper itself, or crates that may use no other theta crate.
HOME = {
    "canonicalize": ("crates/theta-runtime/src/tempdir.rs", "crates/theta-update/src/lib.rs"),
    "rename": ("crates/theta-runtime/src/files.rs", "crates/theta-update/", "crates/theta-ledger/"),
    "hand-made-temp": ("crates/theta-runtime/src/tempdir.rs", "crates/theta-update/", "crates/theta-ledger/"),
}
# Programs every Windows that runs the code has (Windows' own, Rust's, or installed by CI for the test).
PROGRAMS = {"git", "node", "cargo", "rustc", "curl", "sqlite3", "hostname", "powershell", "wmic", "explorer", "rundll32", "nvidia-smi"}


class Source:
    """A file's lines, with comments and strings blanked out where a rule must not look into them."""

    def __init__(self, root, name):
        self.name = name
        with open(os.path.join(root, name), encoding="utf-8", errors="replace") as f:
            self.text = f.read()
        self.lines = self.text.split("\n")
        self.used = set()

    def report(self, rule, line, note=""):
        if self.name.startswith(HOME.get(rule, ())) and HOME.get(rule):
            return
        for i in [line] + list(self.above(line)):
            m = REASON.search(self.lines[i])
            if m:
                self.used.add(i)
                ALLOWED.append((self.name, line + 1, rule, m.group(1).strip()))
                return
        FOUND.append((self.name, line + 1, rule, note))

    def stale(self):
        for i, line in enumerate(self.lines):
            if i not in self.used and REASON.match(line.strip()):
                FOUND.append((self.name, i + 1, "stale-reason", ""))

    def above(self, line):
        """The comment and attribute lines directly over a line's statement."""
        i = line - 1
        while i >= 0 and re.match(r"\s*(//|#)", self.lines[i]):
            yield i
            i -= 1

    def line_of(self, at):
        return self.text.count("\n", 0, at)


RUST_TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|r(#*)".*?"\1|"(?:\\.|[^"\\])*"|\'(?:\\.[^\']*|[^\'\\])\'', re.S)


def blank(text, strings):
    """Rust source with comments (and the insides of strings) as spaces: the same offsets and lines."""
    def cut(m):
        t = m.group(0)
        if not t.startswith("/") and not strings:
            return t
        keep = "" if t.startswith("/") else t[0]
        return keep + re.sub(r"[^\n]", " ", t[len(keep):len(t) - len(keep)]) + keep
    return RUST_TOKEN.sub(cut, text)


def not_windows(condition):
    """Whether a cfg is never true on Windows (as far as a text can tell: `not(...)` around windows, or another system)."""
    outside = re.sub(r"not\((?:any\([^()]*(?:\([^()]*\))*[^()]*\)|[^()]*)\)", "", condition)
    if "windows" in condition and "windows" not in outside:
        return True
    return "windows" not in outside and re.search(r"\bunix\b|target_os = \"(?:macos|linux|freebsd)\"", outside) is not None


def block_end(code, at):
    """The offset after the `}` that closes the first `{` from `at` (the text's end when there is none)."""
    depth = 0
    for m in re.compile(r"[{};]").finditer(code, at):
        c = m.group(0)
        if c == ";" and depth == 0:
            return m.end()
        depth += (c == "{") - (c == "}")
        if c == "}" and depth <= 0:
            return m.end()
    return len(code)


def statement(code, at):
    """The statement around an offset: from the last `;`, `{` or `}` to the next `;` outside brackets."""
    start = max(code.rfind(c, 0, at) for c in ";{}") + 1
    depth = 0
    for i in range(start, len(code)):
        c = code[i]
        depth += (c in "([{") - (c in ")]}")
        if depth < 0 or (c == ";" and depth == 0):
            return start, i
    return start, len(code)


class Rust(Source):
    def __init__(self, root, name):
        super().__init__(root, name)
        self.code = blank(self.text, strings=True)      # neither comments nor strings
        self.said = blank(self.text, strings=False)     # comments gone, strings kept
        whole = "/tests/" in name or re.search(r"(^|_|/)tests?\.rs$", name) is not None
        self.example = "/examples/" in name or "/benches/" in name or name.endswith("build.rs")
        self.tests = [(0, len(self.code))] if whole and not self.example else [
            (m.start(), block_end(self.code, m.end())) for m in re.finditer(r"#\[cfg\((?:all\()?test\b[^\n]*\]", self.code)]
        # code that only another system compiles or runs (the conditions are read with their strings)
        self.unix = [(0, len(self.code)) if m.group(0).startswith("#![") else (m.start(), block_end(self.code, m.end()))
                     for m in re.finditer(r"#!?\[cfg\([^\n]*\]|\bif cfg!\([^{\n]*", self.said) if not_windows(m.group(0))]

    def in_test(self, at):
        return any(a <= at < b for a, b in self.tests)

    def on_unix(self, at):
        return any(a <= at < b for a, b in self.unix)

    def find(self, rule, pattern, where=None, tests=None, note=lambda m: ""):
        for m in re.finditer(pattern, self.code if where is None else where, re.S):
            if self.on_unix(m.start()) or (tests is not None and self.in_test(m.start()) != tests):
                continue
            self.report(rule, self.line_of(m.start()), note(m))


def rust(s):
    if s.example:
        return
    s.find("canonicalize", r"(?:\.|fs::)canonicalize\(")
    s.find("rename", r"\bfs::rename\b")
    s.find("read-handle", r"\bFile::open\([^;]*?\.sync_(?:all|data)\(")
    # set_len on a handle that some append(true) in the same file opened: a File's set_len has an `as u64`, a `0` or an offset.
    if re.search(r"\.set_len\((?!len\))", s.code):
        s.find("append-truncate", r"\.append\(true\)")
    s.find("zip-system", r"SimpleFileOptions::default\(\)(?:(?!\.system\()[^;])*;", tests=False)
    for m in re.finditer(r"\.strip_prefix\(", s.code):
        a, b = statement(s.code, m.start())
        if re.search(r"\.(?:to_str|to_string_lossy|display)\(\)", s.code[m.start():b]) and not re.search(r"replace\(|\.components\(\)", s.code[m.start():b]):
            s.report("relative-path-text", s.line_of(m.start()))
    # an id or key made of a path; a path looked for by a text with folders in it, in a function that never turns `\` to `/`
    s.find("relative-path-text", r'\b(?:id|key)\s*[:=]\s*format!\("[^"]*"[^;)]*\.display\(\)')
    for m in re.finditer(r"""\.(?:find|contains|starts_with|ends_with|split_once)\("(?!/?(?:api|app)/|https?:)[^"\s<>{}]*[\w.-]+/[\w.-]+/[^"\s<>{}]*"\)""", s.said):
        fn = s.code.rfind("fn ", 0, m.start())
        if not re.search(r"""replace\((?:'\\\\'|"\\\\)""", s.said[fn:block_end(s.code, m.start())]):
            s.report("relative-path-text", s.line_of(m.start()))
    if re.search(r"derive\([^)]*\bParser\b", s.code):
        for m in re.finditer(r"#\[(?:command|clap)\(", s.code):
            if re.match(r"[^\]]*\bname\s*=", s.code[m.end():]) and not re.match(r"[^\]]*\bbin_name\s*=", s.code[m.end():]):
                s.report("clap-name", s.line_of(m.start()))
    s.find("system-text", r'"[^"\n]*(?:No such file or directory|os error|Permission denied|No such process|Is a directory|Connection refused|Broken pipe)[^"\n]*"', where=s.said)
    # given to a file call; `/no/such` anywhere (its error differs too: no such folder)
    s.find("unix-path", r'(?:\b(?:Path::new|PathBuf::from|File::\w+|fs::\w+)\(\s*"/(?:tmp|dev|var|etc|home|usr|bin|proc|sys)/|"(?:[^"\n]*\\")?/(?:no|nonexistent)/)[^"\n]*', where=s.said, note=lambda m: m.group(0)[:50])
    for m in re.finditer(r'Command::new\("([^"\n]*)"\)', s.said):
        if m.group(1) not in PROGRAMS and not m.group(1).startswith("/") and not s.on_unix(m.start()):
            s.report("unix-program", s.line_of(m.start()), m.group(1))
    if "core.autocrlf" not in s.said:
        s.find("git-line-ends", r'"clone"', where=s.said, tests=True)
    s.find("hand-made-temp", r"\btemp_dir\(\)(?!\.join\(\w+\))", tests=True)
    mapped(s)
    clocks(s)


def mapped(s):
    """In one test function: `let x = open(...)` of a mapping module, then a write of the same path while x lives."""
    if "Mmap" not in s.code:
        return
    for a, b in s.tests:
        for f in re.finditer(r"\bfn \w+\(", s.code[a:b]):
            start = a + f.end()
            body = s.code[start:block_end(s.code, start)]
            for o in re.finditer(r"\blet (\w+) = open\(&?(\w+)", body):
                # the binding's scope: up to the `}` that closes the block it is in
                depth, end = 0, len(body)
                for i in range(o.end(), len(body)):
                    depth += (body[i] == "{") - (body[i] == "}")
                    if depth < 0:
                        end = i
                        break
                scope = body[o.end():end]
                dropped = re.search(r"\bdrop\(%s\)" % o.group(1), scope)
                w = re.search(r"\bfs::write\(&?%s\b" % o.group(2), scope[:dropped.start()] if dropped else scope)
                if w:
                    s.report("mapped-write", s.line_of(start + o.end() + w.start()))


NUMBER = r"(?:Duration::from_(secs|millis)\()?\s*([\d_]+(?:\.\d+)?)"


def clocks(s):
    for m in re.finditer(r"\bassert\w*!\s*\(", s.code):
        if not s.in_test(m.start()) or s.on_unix(m.start()):
            continue
        a, b = m.start(), statement(s.code, m.start())[1]
        said = s.code[a:b]
        # time < bar: a bar of 10 s or more only ends a test that hangs
        for t in re.finditer(r"(\belapsed\(\)[\w.()]*|\b(?:elapsed|took|ms|secs|millis)\b(?:\.\w+\(\))?)\s*<=?\s*" + NUMBER, said):
            bar = float(t.group(3).replace("_", ""))
            milli = t.group(2) == "millis" or "millis" in t.group(1) or re.match(r"(?:ms|millis)\b", t.group(1))
            if bar < (10_000 if milli else 10):
                s.report("clock-bar", s.line_of(a), t.group(0).strip())
                break
        if "modified()" in said and re.search(r"[^-=]>[^>]|[^<]<[^<]", said.split("modified()", 1)[1]):
            s.report("file-time", s.line_of(a))
    for m in re.finditer(r"\bsleep\(", s.code):
        if not s.in_test(m.start()) or s.on_unix(m.start()):
            continue
        if not in_loop(s.code, m.start()):
            s.report("fixed-sleep", s.line_of(m.start()))


def in_loop(code, at):
    """Whether an offset is in the body of a while / loop / for or a closure of any() of its function (a poll)."""
    depth = 0
    for i in range(at, -1, -1):
        c = code[i]
        if c == "}":
            depth += 1
        elif c == "{":
            if depth == 0:
                head = code[max(code.rfind(x, 0, i) for x in ";{}") + 1:i]
                if re.search(r"\b(?:while|loop|for)\b", head) or ".any(" in head:
                    return True
                if re.search(r"\bfn\b", head):
                    return False
            else:
                depth -= 1
    return False


# Scripts that Windows runs: those named in a workflow, and the ones they call (Git Bash, Python, PowerShell).
WINDOWS_SCRIPTS = ("scripts/bench.sh", "scripts/bench_util.py", "scripts/perf-ci.sh", "scripts/perf_ci.py", "scripts/ci-x86-nightly.sh",
                   "scripts/x86-ab.sh", "scripts/build-x86-v3.sh", "scripts/same-bits.sh",
                   "scripts/check-arch.sh", "scripts/unsafe-checks.sh", ".githooks/pre-commit")


def python(s, text=None, base=0):
    for m in re.finditer(r"(?<![\w.])open\(", text if text is not None else s.text):
        t = text if text is not None else s.text
        depth, i = 1, m.end()
        while i < len(t) and depth:
            depth += (t[i] in "([") - (t[i] in ")]")
            i += 1
        call = t[m.end():i]
        if "encoding" not in call and not re.search(r"""["'][rwax]?\+?b\+?[rwax]?["']""", call):
            s.report("python-encoding", s.line_of(base + m.start()))


# What macOS's bash 3.2 cannot read, or has not (a file that does not parse fails before its first line: scripts/bench.sh, 2026-12-24).
OLD_BASH = re.compile(r"\$\{\w+:?[-+=]\"?\$\(\s*(?:for|while|until|if|case|\{)\b|\b(?:mapfile|readarray)\s|\$\{\w+(?:\[[^]]*\])?(?:,,?|\^\^?)\}"
                      r"|\b(?:declare|local|typeset)\s+-[a-zA-Z]*[An]|&>>")


def mac_bash(s):
    for i, line in enumerate(s.lines):
        if OLD_BASH.search(re.sub(r"(^|\s)#.*", "", line)):
            s.report("mac-bash", i)


def shell(s):
    mac_bash(s)
    for i, line in enumerate(s.lines):
        code = re.sub(r"(^|\s)#.*", "", line)
        if re.search(r"(?:^|[;&|(])\s*python3\s|command -v (?:snake \|\| command -v )?python3", code):
            s.report("python-name", i)
        if "TIMEFORMAT=" in code:
            s.report("bash-time", i)
    for m in re.finditer(r"<<'?(\w+)'?\n(.*?)\n\1\n", s.text, re.S):
        if re.search(r"^import ", m.group(2), re.M):
            python(s, m.group(2), m.start(2))


def workflow(s):
    """The jobs that run on Windows: from a job's name to the next, when a windows-20xx runner is in it."""
    starts = [i for i, l in enumerate(s.lines) if re.match(r"  [\w-]+:\s*$", l)] + [len(s.lines)]
    for a, b in zip(starts, starts[1:]):
        if not re.search(r"windows-20\d\d", "\n".join(s.lines[a:b])):
            continue
        # a step for another system says so in its `if:`
        steps = [i for i in range(a, b) if re.match(r"      - ", s.lines[i])] + [b]
        for x, y in zip(steps, steps[1:]):
            cond = re.search(r"^\s+(?:- )?if:(.*)$", "\n".join(s.lines[x:y]), re.M)
            if cond and re.search(r"runner\.os == '(?:Linux|macOS)'|runner\.os != 'Windows'|platform\.name == '(?:linux|macos)", cond.group(1)):
                continue
            for i in range(x, y):
                if re.search(r"\bpython3\b", re.sub(r"#.*", "", s.lines[i])) and "PY=" not in s.lines[i]:
                    s.report("python-name", i)


DEVICE = re.compile(r"(?:con|prn|aux|nul|com\d|lpt\d)(?:\..*)?$", re.I)


def names(files):
    seen = {}
    for f in files:
        bad = re.search(r'[<>:"|?*\\\x00-\x1f]', f) or any(DEVICE.match(p) or p.endswith((".", " ")) for p in f.split("/")) or len(f) > 180
        twin = seen.setdefault(f.lower(), f)
        if bad or twin != f:
            FOUND.append((f, 1, "file-name", "" if bad else f"like {twin}"))


# rule: (file, text it must find, the same thing done right)
T = "#[test]\nfn t() {\n%s\n}\n"
EXAMPLES = {
    "canonicalize": ("crates/a/src/x.rs", "fn f(p: &Path) { p.canonicalize(); }", "fn f(p: &Path) { tempdir::canonical(p); /* .canonicalize() */ }"),
    "rename": ("crates/a/src/x.rs", "fn f() { std::fs::rename(a, b); }", "fn f() { theta_runtime::files::replace(a, b); }"),
    "read-handle": ("crates/a/src/x.rs", "fn f() { std::fs::File::open(&p)?.sync_all()?; }", "fn f() { OpenOptions::new().write(true).open(&p)?.sync_all()?; }"),
    "append-truncate": ("crates/a/src/x.rs", "fn f() { let f = O::new().append(true).open(p)?; f.set_len(0)?; }", "fn f() { let f = O::new().write(true).open(p)?; f.set_len(0)?; }"),
    "mapped-write": ("crates/a/tests/x.rs", "use memmap2::Mmap;" + T % "let m = open(&path); std::fs::write(&path, b);", "use memmap2::Mmap;" + T % "{ let m = open(&path); } std::fs::write(&path, b);"),
    "zip-system": ("crates/a/src/x.rs", "fn f() { let o = SimpleFileOptions::default().large_file(true); }", "fn f() { let o = SimpleFileOptions::default().system(Unix); }"),
    "relative-path-text": ("crates/a/src/x.rs", 'fn f() { v.push(p.strip_prefix(root).unwrap().to_str()); }', "fn f() { v.push(p.strip_prefix(root).unwrap().to_str().replace('\\\\', \"/\")); }"),
    "clap-name": ("crates/a/src/x.rs", '#[derive(Parser)]\n#[command(name = "a")]\nstruct A;', '#[derive(Parser)]\n#[command(bin_name = "a", name = "a")]\nstruct A;'),
    "clock-bar": ("crates/a/tests/x.rs", T % 'assert!(ms < 550, "{ms}");', T % "assert!(t.elapsed() < Duration::from_secs(60)); assert!(n < 5);"),
    "fixed-sleep": ("crates/a/tests/x.rs", T % "thread::sleep(d); assert!(done());", T % "while !done() { thread::sleep(d); }"),
    "file-time": ("crates/a/tests/x.rs", T % "assert!(meta.modified().unwrap() > before);", T % "assert_eq!(meta.modified().unwrap(), before);"),
    "system-text": ("crates/a/tests/x.rs", T % 'assert!(e.contains("No such file or directory"));', "#[cfg(unix)]\n" + T % 'assert!(e.contains("No such file or directory"));'),
    "unix-path": ("crates/a/tests/x.rs", T % 'std::fs::write("/tmp/a", b);', T % 'assert_eq!(url("/tmp/a"), 200);'),
    "unix-program": ("crates/a/src/x.rs", 'fn f() { Command::new("ps").output(); }', '#[cfg(not(windows))]\nfn f() { Command::new("ps").output(); }'),
    "hand-made-temp": ("crates/a/tests/x.rs", T % 'let d = std::env::temp_dir().join(format!("a-{}", pid));', T % 'let d = TempDir::new("a");'),
    "python-encoding": ("scripts/perf_ci.py", 'open(p, "w").write(t)\n', 'open(p, "w", encoding="utf-8").write(t)\nopen(p, "rb")\n'),
    "python-name": ("scripts/bench.sh", "python3 a.py\n", "$PY a.py # python3 a.py\n"),
    "git-line-ends": ("crates/a/tests/x.rs", T % 'sh(&["clone", a, b]);', T % 'sh(&["clone", "-c", "core.autocrlf=false", a, b]);'),
    "bash-time": ("scripts/bench.sh", "TIMEFORMAT=%R\n", "# TIMEFORMAT=%R\n"),
    "mac-bash": ("scripts/slot.sh", "P=${Q:-$(for p in a b; do echo $p; done)}\n", "P=${Q:-$(date)}\n# mapfile -t x\n"),
    "stale-reason": ("crates/a/src/x.rs", "// windows: nothing here needs it\nfn f() {}", "// Windows needs nothing here\nfn f() {}"),
    "file-name": ("docs/r:0", "x", None),
}


def self_test():
    import tempfile
    assert set(EXAMPLES) == set(RULES), set(EXAMPLES) ^ set(RULES)
    wrong = []
    for rule, (name, bad, good) in EXAMPLES.items():
        mark = "#" if name.startswith("scripts/") else "//"
        for text, want in ((bad, True), (good, False)):
            if text is None:
                continue
            FOUND.clear(), ALLOWED.clear()
            names([name])
            if rule != "file-name":
                with tempfile.TemporaryDirectory() as d:
                    os.makedirs(os.path.join(d, os.path.dirname(name)))
                    with open(os.path.join(d, name), "w", encoding="utf-8") as f:
                        f.write(text)
                    look(d, name)
                    if want and rule != "stale-reason":
                        # a reason allows it, one that says nothing does not
                        n = len(FOUND)
                        for reason, left in (("windows: only read by people", 0), ("windows: ok", n)):
                            lines, at = text.split("\n"), {x[1] - 1 for x in FOUND[:n] if x[2] == rule}
                            marked = "\n".join((f"{mark} {reason}\n" if i in at else "") + l for i, l in enumerate(lines))
                            with open(os.path.join(d, name), "w", encoding="utf-8") as f:
                                f.write(marked)
                            keep = FOUND[:]
                            FOUND.clear()
                            look(d, name)
                            if any(x[2] == rule for x in FOUND) != bool(left):
                                wrong.append(f"{rule}: `{reason}`")
                            FOUND[:] = keep
            if any(x[2] == rule for x in FOUND) != want:
                wrong.append(f"{rule}: {'not found' if want else 'found'} in {text!r}")
    print("check-windows self-test: " + ("ok" if not wrong else "; ".join(wrong)))
    return 1 if wrong else 0


def look(root, f):
    if f.endswith(".rs") and f.startswith("crates/"):
        s = Rust(root, f)
        rust(s)
    elif f in WINDOWS_SCRIPTS:
        s = Source(root, f)
        (python if f.endswith(".py") else shell)(s)
    elif re.match(r"scripts/[^/]+\.sh$", f):
        s = Source(root, f)
        mac_bash(s)
    elif f.startswith(".github/workflows/") and f.endswith(".yml"):
        s = Source(root, f)
        workflow(s)
    else:
        return
    s.stale()


def main():
    args = sys.argv[1:]
    if "--self-test" in args:
        return self_test()
    if "--rules" in args:
        for k, v in RULES.items():
            print(f"{k:20} {v}")
        return 0
    root = args[args.index("--root") + 1] if "--root" in args else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
    r = subprocess.run(["git", "-c", "core.quotepath=off", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=root, capture_output=True)
    files = [f for f in r.stdout.decode("utf-8", "replace").split("\0") if f] if r.returncode == 0 else []
    if "--files-below" in args or not files:  # a folder that is not a checkout (the proof on old trees)
        files = [os.path.relpath(os.path.join(d, f), root).replace("\\", "/") for d, _, fs in os.walk(root) for f in fs]
    names(files)
    for f in sorted(set(files)):
        if os.path.isfile(os.path.join(root, f)):
            look(root, f)
    if "--allowed" in args:
        for f, n, rule, why in ALLOWED:
            print(f"{f}:{n}: {rule}: {why}")
        return 0
    for f, n, rule, note in FOUND:
        print(f"{f}:{n}: {rule}: {RULES[rule]}{f' [{note}]' if note else ''}")
    print(f"check-windows: {len(FOUND)} finding(s), {len(ALLOWED)} line(s) allowed with a reason", file=sys.stderr)
    return 1 if FOUND else 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
