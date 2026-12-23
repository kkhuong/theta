"""Which Kani harnesses to run, and how to split them over CI jobs (results/kani_speed_2026-12-22). Run with snake
(CI: python3). The harnesses, the code each one covers and its measured time are in safety/kani_harnesses.toml.

    snake scripts/kani_plan.py list [--all | --base REF | --files F...] [--light] [--match REGEX]
        the harnesses to run, one per line: name, crate, exact path, seconds (tab-separated). --all (the default):
        every harness. --base REF: those whose covered code changed since the merge base with REF (the working tree
        included). --files F...: those covering any of these files (each taken as changed throughout). --light:
        leave out the heavy ones (over HEAVY_SECONDS on CI). --match: only the names matching REGEX.
        --passed FILE (also for plan): leave out the harnesses whose `NAME FINGERPRINT` line is in FILE (proved
        before on this exact code: CI keeps the passes in its cache).
    snake scripts/kani_plan.py plan [--all | --base REF] [--match REGEX] [--passed FILE] [--max-jobs N] [--lanes L]
        a GitHub Actions matrix (JSON, one line) that spreads the selected harnesses over at most N jobs (default 6)
        of L parallel provers each (default 4; `cargo kani -j L`) by measured time, longest first onto the least
        loaded lane: {"include": [{"job": "1", "harnesses": "a b", "seconds": 120}, ...]}; `{"include": []}` when
        nothing is to run. Also prints the expected wall time to stderr.
    snake scripts/kani_plan.py report LOG [NAME...]
        PASS / FAIL lines, with seconds, from the output of `cargo kani --output-format terse -j N` (unsafe-checks.sh
        runs it); exit 1 if a harness failed, or if one of the NAMEs expected did not report.
    snake scripts/kani_plan.py fingerprint [NAME...]
        `NAME FINGERPRINT` per harness (all, or the NAMEs): a hash of the global files, the files it covers whole,
        and every line of its covered items that `--base` would count as a change to it (`fingerprint` below).
    snake scripts/kani_plan.py check
        the manifest against the code: every `#[kani::proof]` / `#[kani::proof_for_contract]` function listed once,
        every listed harness present, every covered item present in its file.
    snake scripts/kani_plan.py reach TARGET_DIR [NAME...]
        after a Kani run (of the harnesses NAME, or all): every line of theta's code in each harness's GOTO program (goto-instrument
        --show-goto-functions, the code CBMC actually runs) lies in an item the harness covers; exit 1 otherwise.
        So a helper newly called by a proof cannot be missed by `--base` without failing here.

Changed code: `git diff -U0` from the merge base, each changed line (old and new side) mapped to the innermost item
around it (fn, impl, struct, enum, trait, mod, const, static, type, macro_rules; attributes included; doc comments,
comments and blank lines ignored), named by its path in the file (`Arena::row`, `proofs::scans`; a trait impl
`<Row as Deref>` counts as `Row`). A line outside every item stands for the whole file. A cover `FILE::PATH` is hit
by a change to that item, to anything inside it, or to anything around it (an enclosing impl or module, the file's
top level); `FILE::PATH#contract` only by its attributes and signature (the `stub_verified` harnesses use the proved
contract, not the body); `FILE` alone by any change to the file. A change to a file in GLOBAL runs every harness.
"""
import hashlib
import json
import os
import re
import subprocess
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from check_unsafe import impl_name, strip  # noqa: E402

THETA = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MANIFEST = "safety/kani_harnesses.toml"
HEAVY_SECONDS = 60


def git(*args, check=False):
    r = subprocess.run(["git", *args], cwd=THETA, capture_output=True, text=True)
    if check and r.returncode:
        sys.exit(f"kani_plan: git {' '.join(args)}: {r.stderr.strip()}")
    return r


def load():
    with open(os.path.join(THETA, MANIFEST), "rb") as fh:
        m = tomllib.load(fh)
    sets = m.get("sets", {})
    harnesses = []
    for fam in m.get("family", []):
        covers = []
        for c in fam.get("covers", []):
            covers += sets[c[1:]] if c.startswith("@") else [c]
        for name, secs in fam["harnesses"].items():
            own = f"{fam['file']}::{fam['module_in_file']}::{name}"
            harnesses.append({
                "name": name, "crate": fam["crate"], "file": fam["file"], "path": f"{fam['module']}::{name}",
                "seconds": secs, "covers": covers + [own], "solver": fam.get("solver", {}).get(name),
            })
    return m, harnesses


# ---------------------------------------------------------------------------------------------------- Rust items

KW = re.compile(r"\b(fn|impl|mod|trait|struct|enum|union|const|static|type|macro_rules)\b|[{};()\[\]]")
QUAL = re.compile(r"(?:\bpub\s*(?:\([^()]*\))?|\bunsafe|\basync|\bextern|\bdefault|\bsafe|\bconst)\s*$")


def normalize(path):
    """`<Row as Deref>::deref` -> `Row::deref` (a trait impl belongs to its type)."""
    return re.sub(r"<([^<>]+?) as [^<>]+>", r"\1", path)


def items(src):
    """Every item of a Rust file: dicts with path, start (first attribute line), sig_end (the line of the body's `{`
    or the item's end), end. Lines count from 1."""
    code, _ = strip(src)
    starts = [0] + [m.end() for m in re.finditer("\n", code)]

    def line_of(pos):
        lo, hi = 0, len(starts) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if starts[mid] <= pos:
                lo = mid
            else:
                hi = mid - 1
        return lo + 1

    def attr_start(pos):
        """The position of the item's first attribute (or its qualifiers), searching back from the keyword."""
        j = pos
        while True:
            before = code[:j]
            q = QUAL.search(before)
            if q and q.start() < j and q.group(0).strip():
                j = q.start()
                continue
            k = len(before.rstrip())
            if k and code[k - 1] == "]":
                depth, i = 0, k - 1
                while i >= 0:
                    depth += code[i] == "]"
                    depth -= code[i] == "["
                    if depth == 0:
                        break
                    i -= 1
                h = code[:i].rstrip()
                if h.endswith("#"):
                    j = len(h) - 1
                    continue
            return j

    out = []
    stack = []  # open braces: the item dict or None
    pending = None
    paren = 0
    for m in KW.finditer(code):
        tok, pos = m.group(0), m.start()
        if tok in "([":
            paren += 1
            continue
        if tok in ")]":
            paren = max(0, paren - 1)
            continue
        if tok == "{":
            if pending and paren == 0 and pending["depth"] == len(stack) and pending["kind"] not in ("const", "static", "type"):
                pending["sig_end"] = line_of(pos)
                stack.append(pending)
                pending = None
            else:
                stack.append(None)
            continue
        if tok == "}":
            if stack:
                it = stack.pop()
                if it is not None:
                    it["end"] = line_of(pos)
                    out.append(it)
            continue
        if tok == ";":
            if paren == 0 and pending and pending["depth"] == len(stack):
                pending["sig_end"] = pending["end"] = line_of(pos)
                out.append(pending)
                pending = None
            continue
        # An item keyword: only at the start of a statement (after `{`, `}`, `;`, an attribute, or the file's start).
        if pending and pending["depth"] == len(stack) and pending["kind"] in ("const", "static", "type"):
            continue  # inside a const's initialiser
        a = attr_start(pos)
        prev = code[:pos]
        q = QUAL.search(prev)
        while q and q.group(0).strip():
            prev = prev[: q.start()]
            q = QUAL.search(prev)
        prev = prev.rstrip()
        if prev and prev[-1] not in "{};]":
            continue
        rest = code[pos:pos + 300]
        if tok == "const" and re.match(r"const\s*(\{|fn\b|unsafe\b|async\b|extern\b)", rest):
            continue  # an inline const block, or `const fn` (the `fn` names it)
        if tok in ("unsafe",):
            continue
        name = None
        if tok == "impl":
            brace = code.find("{", pos)
            name = impl_name(code[pos:brace if brace > 0 else pos + 200])
        elif tok == "macro_rules":
            nm = re.match(r"macro_rules\s*!\s*([A-Za-z_][A-Za-z0-9_]*)", rest)
            name = nm.group(1) if nm else None
        else:
            nm = re.match(r"[a-z_]+\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)", rest)
            name = nm.group(1) if nm else None
        if not name or name == "_":
            if tok == "const":  # `const _: () = ...;`
                name = "_"
            else:
                continue
        parents = [s["name"] for s in stack if s is not None]
        pending = {"kind": tok, "name": name, "path": normalize("::".join(parents + [name])),
                   "start": line_of(a), "depth": len(stack)}
    return out


def blank_lines(src):
    """Lines with no code (blank, or only comments): a change there changes nothing Kani sees."""
    code, _ = strip(src)
    return {i + 1 for i, ln in enumerate(code.split("\n")) if not ln.strip()}


def innermost(its, line):
    best = None
    for it in its:
        if it["start"] <= line <= it["end"] and (best is None or it["start"] >= best["start"] and it["end"] <= best["end"]):
            best = it
    return best


# ---------------------------------------------------------------------------------------------------- changes

def changes(base):
    """{file: [(path or "", line, item or None)]} of the changed code since the merge base with `base`, the working
    tree included."""
    mb = git("merge-base", base, "HEAD").stdout.strip() or base
    git("rev-parse", "--verify", "-q", mb + "^{commit}", check=True)
    diff = git("diff", "-U0", "--no-color", "--relative", "-M", mb, check=True).stdout
    out = {}
    old_file = new_file = None
    for ln in diff.split("\n"):
        if ln.startswith("diff --git"):
            old_file = new_file = None
        elif ln.startswith("--- "):
            old_file = None if ln[4:] == "/dev/null" else ln[6:]
        elif ln.startswith("+++ "):
            new_file = None if ln[4:] == "/dev/null" else ln[6:]
            for f in {old_file, new_file} - {None}:
                out.setdefault(f, {"old": [], "new": [], "base": mb, "old_name": old_file, "new_name": new_file})
        elif ln.startswith("@@"):
            m = re.match(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", ln)
            a, b, c, d = int(m.group(1)), int(m.group(2) or 1), int(m.group(3)), int(m.group(4) or 1)
            if old_file:
                out[old_file]["old"] += range(a, a + b)
            if new_file:
                out[new_file]["new"] += range(c, c + d)
        elif ln.startswith("Binary files") and (old_file or new_file):
            pass
    # Renames and mode-only changes show no hunks: the whole file counts.
    for line in git("diff", "--name-status", "--relative", "-M", mb).stdout.split("\n"):
        parts = line.split("\t")
        if len(parts) >= 2:
            for f in parts[1:]:
                if f not in out or (parts[0].startswith("R") and not out[f]["old"] and not out[f]["new"]):
                    out[f] = {"whole": True}
    result = {}
    for f, ch in out.items():
        if ch.get("whole") or not f.endswith(".rs"):
            result[f] = [("", 0, None)]
            continue
        hits = []
        for side, lines in (("old", ch["old"]), ("new", ch["new"])):
            if not lines:
                continue
            name = ch["old_name"] if side == "old" else ch["new_name"]
            if name is None:
                hits.append(("", 0, None))
                continue
            if side == "old":
                r = git("show", f"{ch['base']}:./{name}")
                src = r.stdout if r.returncode == 0 else ""
            else:
                try:
                    with open(os.path.join(THETA, name), encoding="utf-8", errors="replace") as fh:
                        src = fh.read()
                except FileNotFoundError:
                    src = ""
            its, blank = items(src), blank_lines(src)
            for line in lines:
                if line in blank:
                    continue
                it = innermost(its, line)
                hits.append((it["path"] if it else "", line, it))
        if hits:
            result[f] = hits
    return result


def hit(cover, f, path, line, it):
    """Whether a change (file `f`, item `path`, at `line` of item `it`) touches `cover`."""
    cfile, _, cpath = cover.partition("::")
    if cfile != f:
        return False
    if not cpath or not path:
        return True
    contract = cpath.endswith("#contract")
    cpath = normalize(cpath.removesuffix("#contract"))
    if path == cpath:
        return not contract or it is None or line <= it["sig_end"]
    if path.startswith(cpath + "::"):
        return not contract
    return cpath.startswith(path + "::")


# ---------------------------------------------------------------------------------------------------- fingerprints

_lines_cache = {}


def file_lines(f, src):
    """[(line number, text, item path, item)] of the lines with code in a Rust file (comment-only and blank lines
    left out), each with the innermost item around it."""
    if f not in _lines_cache:
        its, blank = items(src), blank_lines(src)
        out = []
        for i, ln in enumerate(src.split("\n"), 1):
            if i in blank:
                continue
            it = innermost(its, i)
            out.append((i, ln, it["path"] if it else "", it))
        _lines_cache[f] = out
    return _lines_cache[f]


def global_files(m):
    out = []
    for g in m.get("global", []):
        full = os.path.join(THETA, g.rstrip("/"))
        if os.path.isdir(full):
            out += sorted(os.path.relpath(os.path.join(d, x), THETA) for d, _, xs in os.walk(full) for x in xs)
        else:
            out.append(g.rstrip("/"))
    return out


def fingerprint(m, h):
    """A hash of everything a harness proves over: the GLOBAL files whole, each `FILE` cover whole, and of the other
    covered files every code line a change to which would select the harness (`hit`, as `list --base` decides: the
    covered items, their enclosing items' own lines, the file's top level; for `#contract` covers the attributes and
    signature only). Equal fingerprints: the code it proved is unchanged, so its proof stands (CI's cache of passes,
    `--passed`)."""
    d = hashlib.sha256()
    d.update(f"harness {h['crate']} {h['path']}\n".encode())
    glob = global_files(m)
    files = sorted({c.partition("::")[0] for c in h["covers"]})
    for f in glob + [f for f in files if f not in glob]:
        d.update(f"== {f}\n".encode())
        try:
            with open(os.path.join(THETA, f), encoding="utf-8", errors="replace") as fh:
                src = fh.read()
        except FileNotFoundError:
            d.update(b"(missing)\n")
            continue
        if f in glob or not f.endswith(".rs") or f in h["covers"]:
            d.update(src.encode())
            continue
        covers = [c for c in h["covers"] if c.partition("::")[0] == f]
        for i, ln, path, it in file_lines(f, src):
            if any(hit(c, f, path, i, it) for c in covers):
                d.update(ln.encode() + b"\n")
    return d.hexdigest()[:20]


def passed_set(path):
    try:
        with open(path, encoding="utf-8") as fh:
            return {tuple(ln.split()[:2]) for ln in fh if len(ln.split()) >= 2}
    except FileNotFoundError:
        return set()


def select(m, harnesses, base=None, files=None):
    if base is None and files is None:
        return harnesses
    if files is not None:
        ch = {f.removeprefix("theta/"): [("", 0, None)] for f in files}
    else:
        ch = changes(base)
    glob = [g.rstrip("/") for g in m.get("global", [])]
    for f in ch:
        if any(f == g or f.startswith(g + "/") for g in glob):
            return harnesses
    return [h for h in harnesses if any(hit(c, f, p, ln, it) for c in h["covers"] for f, hs in ch.items() for p, ln, it in hs)]


# ---------------------------------------------------------------------------------------------------- commands

def args_of(argv):
    base = files = None
    if "--base" in argv:
        base = argv[argv.index("--base") + 1]
    if "--files" in argv:
        files = [a for a in argv[argv.index("--files") + 1:] if not a.startswith("--")]
    return base, files


def plan(sel, max_jobs, lanes):
    if not sel:
        return [], 0
    sel = sorted(sel, key=lambda h: -h["seconds"])
    total = sum(h["seconds"] for h in sel)
    longest = sel[0]["seconds"]
    # Fewest jobs whose lanes can each finish in about the longest harness's time (at least 2 minutes of proving
    # per job: a job's own start-up, checkout, Kani's cache and the build, costs about that).
    target = max(longest, 120)
    jobs = max(1, min(max_jobs, -(-total // (target * lanes))))
    load = [[0, []] for _ in range(jobs * lanes)]
    for h in sel:
        lane = min(load, key=lambda x: x[0])
        lane[0] += h["seconds"]
        lane[1].append(h["name"])
    out = []
    for j in range(jobs):
        ls = load[j * lanes:(j + 1) * lanes]
        names = [n for lane in ls for n in lane[1]]
        if names:
            out.append({"job": str(j + 1), "harnesses": " ".join(names), "seconds": max(lane[0] for lane in ls)})
    return out, max(x["seconds"] for x in out)


def report(log):
    """PASS / FAIL per harness from Kani's terse output (`-j N`: each result block starts `Thread K:`)."""
    text = open(log, encoding="utf-8", errors="replace").read()
    thread_of = {}  # thread -> harness checked last on it
    results = {}
    cur = None
    for ln in text.split("\n"):
        m = re.match(r"(?:Thread (\d+): )?Checking harness (\S+?)\.\.\.", ln)
        if m:
            thread_of[m.group(1) or "0"] = cur = m.group(2)
            results.setdefault(cur, {})
            continue
        m = re.match(r"Thread (\d+):", ln)
        if m:
            cur = thread_of.get(m.group(1), cur)
            continue
        m = re.match(r"VERIFICATION:- (\S+)", ln)
        if m and cur:
            results[cur]["status"] = m.group(1)
            continue
        m = re.match(r"Verification Time: ([\d.]+)s", ln)
        if m and cur:
            results[cur]["seconds"] = float(m.group(1))
    rc = 0
    for h in sorted(results):
        r = results[h]
        ok = r.get("status") == "SUCCESSFUL"
        rc |= not ok
        secs = f" ({r['seconds']:.0f} s)" if "seconds" in r else ""
        print(f"{'PASS' if ok else 'FAIL'}  kani {h.split('::')[-1]}{secs}{'' if ok else ' [' + r.get('status', 'no result') + ']'}")
    return rc, set(results)


def proof_fns():
    """{(file, name)} of every Kani harness in the crates."""
    out = set()
    pat = re.compile(r"#\[kani::(?:proof|proof_for_contract\([^)]*\))\]\s*(?:(?:#\[[^\]]*\]|//[^\n]*)\s*)*fn\s+([A-Za-z_][A-Za-z0-9_]*)")
    for root, _, fs in os.walk(os.path.join(THETA, "crates")):
        for fn in fs:
            if fn.endswith(".rs"):
                p = os.path.join(root, fn)
                src = open(p, encoding="utf-8", errors="replace").read()
                if "kani::proof" in src:
                    for mm in pat.finditer(src):
                        out.add((os.path.relpath(p, THETA), mm.group(1)))
    return out


def check(m, harnesses):
    problems = []
    listed = {}
    for h in harnesses:
        if h["name"] in listed:
            problems.append(f"{MANIFEST}: harness {h['name']} listed twice")
        listed[h["name"]] = h
    found = proof_fns()
    for f, n in sorted(found):
        if n not in listed:
            problems.append(f"{f}: Kani harness {n} is not in {MANIFEST}")
        elif listed[n]["file"] != f:
            problems.append(f"{MANIFEST}: {n} is in {f}, not {listed[n]['file']}")
    for n, h in listed.items():
        if (h["file"], n) not in found:
            problems.append(f"{MANIFEST}: harness {n}: no `#[kani::proof]` fn {n} in {h['file']}")
    cache = {}
    for h in harnesses:
        for c in h["covers"]:
            cfile, _, cpath = c.partition("::")
            if not os.path.exists(os.path.join(THETA, cfile)):
                problems.append(f"{MANIFEST}: {h['name']} covers {c}: no file {cfile}")
                continue
            if not cpath:
                continue
            if cfile not in cache:
                cache[cfile] = {it["path"] for it in items(open(os.path.join(THETA, cfile), encoding="utf-8").read())}
            if normalize(cpath.removesuffix("#contract")) not in cache[cfile]:
                problems.append(f"{MANIFEST}: {h['name']} covers {c}: no such item in {cfile}")
    for g in m.get("global", []):
        if not os.path.exists(os.path.join(THETA, g)):
            problems.append(f"{MANIFEST}: global {g}: no such file")
    print(f"kani plan: {len(harnesses)} harnesses; problems {len(problems)}")
    for p in sorted(set(problems)):
        print(f"  [ ] {p}")
    return 1 if problems else 0


def reach(m, harnesses, target, only=None):
    """Check every harness GOTO program under `target` (the newest one of each harness; only those named in `only`
    when given) against its covers (see the module doc)."""
    gi = None
    kani_home = os.path.expanduser("~/.kani")
    for d in sorted(os.listdir(kani_home)) if os.path.isdir(kani_home) else []:
        p = os.path.join(kani_home, d, "bin", "goto-instrument")
        if os.path.exists(p):
            gi = p
    if not gi:
        print("kani reach: no goto-instrument under ~/.kani")
        return 1
    gotos = []
    for root, _, fs in os.walk(target):
        gotos += [os.path.join(root, f) for f in fs if f.endswith(".out") and not f.endswith(".symtab.out")]
    problems, checked = [], 0
    item_cache = {}
    by_name = {h["name"]: h for h in harnesses if not only or h["name"] in only}
    newest = {}
    for g in gotos:
        base = os.path.basename(g)
        for name in by_name:
            # The file ends with the harness's mangled path: its last segment is `<length><name>`.
            if base.endswith(f"{len(name)}{name}.out"):
                if name not in newest or os.path.getmtime(g) > os.path.getmtime(newest[name]):
                    newest[name] = g
    # goto-instrument on every program at once (each is single-threaded; the runner has 4 CPUs).
    from concurrent.futures import ThreadPoolExecutor
    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        dumps = dict(zip(sorted(newest), pool.map(
            lambda g: subprocess.run([gi, "--show-goto-functions", "--json-ui", g], capture_output=True, text=True),
            [newest[n] for n in sorted(newest)])))
    for name in sorted(newest):
        h = by_name[name]
        r = dumps[name]
        try:
            data = json.loads(r.stdout)
        except json.JSONDecodeError:
            problems.append(f"{name}: goto-instrument output unreadable")
            continue
        lines = set()
        for part in data:
            for fn in part.get("functions", []) if isinstance(part, dict) else []:
                for ins in fn.get("instructions", []):
                    sl = ins.get("sourceLocation", {})
                    f, ln = sl.get("file", ""), int(sl.get("line", 0) or 0)
                    if f.startswith("crates/") and ln > 0:
                        lines.add((f, ln))
        checked += 1
        missing = set()
        for f, ln in lines:
            if f not in item_cache:
                try:
                    src = open(os.path.join(THETA, f), encoding="utf-8").read()
                except FileNotFoundError:
                    src = ""
                item_cache[f] = items(src)
            it = innermost(item_cache[f], ln)
            path = it["path"] if it else ""
            # A `#contract` cover's body is in the program too (Kani keeps the original function beside the
            # contract's replacement, which is what `stub_verified` calls): it counts as covered here.
            if not any(hit(c.removesuffix("#contract"), f, path, ln, it) for c in h["covers"]):
                missing.add(f"{f}::{path or '(top level)'}")
        for x in sorted(missing):
            problems.append(f"{name} runs {x}, which it does not cover ({MANIFEST})")
    print(f"kani reach: {checked} harness programs checked; problems {len(problems)}")
    for p in problems:
        print(f"  [ ] {p}")
    return 1 if problems or not checked else 0


def main(argv):
    cmd = argv[1] if len(argv) > 1 else ""
    m, harnesses = load()
    if cmd in ("list", "plan"):
        base, files = args_of(argv)
        sel = select(m, harnesses, base, files)
        if "--light" in argv:
            sel = [h for h in sel if h["seconds"] <= HEAVY_SECONDS]
        if "--match" in argv:
            pat = re.compile(argv[argv.index("--match") + 1])
            sel = [h for h in sel if pat.search(h["name"])]
        if "--passed" in argv:
            done = passed_set(argv[argv.index("--passed") + 1])
            keep = [h for h in sel if (h["name"], fingerprint(m, h)) not in done]
            if len(keep) < len(sel):
                print(f"kani plan: {len(sel) - len(keep)} harnesses proved before on this exact code (--passed): "
                      + " ".join(h["name"] for h in sel if h not in keep), file=sys.stderr)
            sel = keep
        if cmd == "list":
            for h in sel:
                print(f"{h['name']}\t{h['crate']}\t{h['path']}\t{h['seconds']}")
            return 0
        max_jobs = int(argv[argv.index("--max-jobs") + 1]) if "--max-jobs" in argv else 6
        lanes = int(argv[argv.index("--lanes") + 1]) if "--lanes" in argv else 4
        jobs, wall = plan(sel, max_jobs, lanes)
        print(f"kani plan: {len(sel)} of {len(harnesses)} harnesses, {len(jobs)} jobs of {lanes} lanes, "
              f"longest lane {wall} s of proving", file=sys.stderr)
        print(json.dumps({"include": jobs}, separators=(",", ":")))
        return 0
    if cmd == "report":
        rc, seen = report(argv[2])
        want = [a for a in argv[3:]]
        for name in want:
            if not any(x.split("::")[-1] == name for x in seen):
                print(f"FAIL  kani {name} [not run: see the log]")
                rc = 1
        return rc
    if cmd == "check":
        return check(m, harnesses)
    if cmd == "fingerprint":
        want = set(argv[2:])
        unknown = want - {h["name"] for h in harnesses}
        if unknown:
            sys.exit(f"kani_plan: no harness {' '.join(sorted(unknown))} in {MANIFEST}")
        for h in harnesses:
            if not want or h["name"] in want:
                print(f"{h['name']} {fingerprint(m, h)}")
        return 0
    if cmd == "reach":
        return reach(m, harnesses, argv[2], set(argv[3:]))
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
