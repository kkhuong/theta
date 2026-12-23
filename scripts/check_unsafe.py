"""The unsafe gate (docs/ROADMAP.md, "Order after the refactor", item 1; docs/agents.md section 9): every `unsafe`
site of theta is listed in safety/unsafe_sites.toml with its proof. Run with snake.

    snake scripts/check_unsafe.py check [--base REF]   the static check: exit 1 on any finding
    snake scripts/check_unsafe.py list                 every site found: file, item, line, kind
    snake scripts/check_unsafe.py modules [--base REF] the files with unsafe sites that changed since REF
                                                       (merge base with REF; scripts/integrate.sh's heavy checks)
    snake scripts/check_unsafe.py files                every file with unsafe sites (integrate.sh's cache hash)

A site is an `unsafe` block, `unsafe fn`, `unsafe impl`, `unsafe trait`, `#[unsafe(...)]` attribute or an FFI
declaration block (`extern "C" { ... }`, `unsafe extern`) in any .rs file under crates/ (src, tests, examples,
benches). Function-pointer types (`unsafe extern "C" fn(...)`) are types, not sites: calling one needs a block.
Sites are grouped by item: the path of the enclosing modules, impls and functions in the file, e.g.
`<Row as Deref>::deref`, `neon::regret_match`, `platform::sysctl_u64`.

The check fails when:
  - a site has no `// SAFETY:` comment right above its statement (an `unsafe fn` may instead have a `# Safety`
    doc section), unless its item is still on the burn-down list;
  - an item with sites is neither in safety/unsafe_sites.toml nor in safety/burndown.txt, or its site count
    differs from the entry's `sites`;
  - an entry lacks a field or a field is empty (`safety`, `safe_variant`, `diff_test`, `miri`, `kani`, `asan`,
    and `validation` for a file that maps files), a field that is a list names a test that does not exist
    (`fn NAME` in the crate), or a written reason ("none: ...") is shorter than four words;
  - an entry or a burn-down line names an item that has no sites any more (stale: remove it);
  - the burn-down list holds more sites than BASE's (`--base`, default main) list: it may only shrink.
"""
import os
import re
import subprocess
import sys
import tomllib

THETA = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SITES_TOML = "safety/unsafe_sites.toml"
BURNDOWN = "safety/burndown.txt"
FIELDS = ["safety", "safe_variant", "diff_test", "miri", "kani", "asan"]


def strip(src):
    """`src` with comments and string / char literals blanked (newlines kept), and each line's comment text."""
    out = []
    comments = {}
    i, n, line = 0, len(src), 1

    def note(text):
        comments[line] = comments.get(line, "") + " " + text

    while i < n:
        c = src[i]
        if c == "\n":
            out.append(c)
            line += 1
            i += 1
        elif src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            note(src[i:j])
            out.append(" " * (j - i))
            i = j
        elif src.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif src.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            for k, part in enumerate(src[i:j].split("\n")):
                if k:
                    out.append("\n")
                    line += 1
                note(part)
                out.append(" " * len(part))
            i = j
        else:
            m = re.match(r'b?r(#*)"', src[i:i + 70]) if c in "br" and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")) else None
            if m:
                end = '"' + m.group(1)
                j = src.find(end, i + m.end())
                j = n if j < 0 else j + len(end)
            elif c == '"' or (c == "b" and src.startswith('b"', i) and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_"))):
                j = i + (2 if c == "b" else 1)
                while j < n and src[j] != '"':
                    j += 2 if src[j] == "\\" else 1
                j += 1
            elif c == "'":
                # A char literal ('x', '\n', '\u{..}') or a lifetime ('a): a lifetime has no closing quote.
                if i + 1 < n and src[i + 1] == "\\":
                    j = src.find("'", i + 2) + 1
                elif i + 2 < n and src[i + 2] == "'":
                    j = i + 3
                else:
                    out.append(c)
                    i += 1
                    continue
            else:
                out.append(c)
                i += 1
                continue
            text = src[i:j]
            for k, part in enumerate(text.split("\n")):
                if k:
                    out.append("\n")
                    line += 1
                out.append(" " * len(part))
            i = j
    return "".join(out), comments


def strip_generics(s):
    out, depth = [], 0
    for ch in s:
        if ch == "<":
            depth += 1
        elif ch == ">" and depth:
            depth -= 1
        elif depth == 0:
            out.append(ch)
    return "".join(out)


def last_segment(path):
    path = strip_generics(path).strip().lstrip("&").replace("mut ", "").replace("dyn ", "").strip()
    return path.split("::")[-1].strip() or path


def impl_name(header):
    """`impl<T: Send> std::ops::Deref for Row<T> where ...` -> `<Row as Deref>`; `impl<T> Row<T>` -> `Row`."""
    h = re.sub(r"\bwhere\b.*", "", header, flags=re.S)
    h = re.sub(r"^\s*(unsafe\s+)?impl\s*", "", h)
    if h.startswith("<"):
        depth = 0
        for k, ch in enumerate(h):
            depth += ch == "<"
            depth -= ch == ">"
            if depth == 0:
                h = h[k + 1:]
                break
    h = " ".join(h.split())
    m = re.match(r"(.+?)\s+for\s+(.+)$", strip_generics(h))
    if m:
        return f"<{last_segment(m.group(2))} as {last_segment(m.group(1).lstrip('!'))}>"
    return last_segment(h)


TOKEN = re.compile(r"\b(unsafe|fn|impl|mod|trait|extern)\b|[{};()\[\]]")


def scan(path, src):
    """The sites of one file: (line, kind, item)."""
    code, comments = strip(src)
    lines_code = code.split("\n")
    sites = []
    stack = []  # (name or None)
    pending = None  # name of the next `{`'s scope
    pending_kind = None
    line_starts = [0]
    for m in re.finditer("\n", code):
        line_starts.append(m.end())

    def line_of(pos):
        lo, hi = 0, len(line_starts) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if line_starts[mid] <= pos:
                lo = mid
            else:
                hi = mid - 1
        return lo + 1

    def item(extra=None):
        parts = [p for p in stack if p] + ([extra] if extra else [])
        return "::".join(parts) or "(file)"

    skip_unsafe = set()
    paren = 0  # ( and [ depth: a `;` inside them (`[u32; 3]`) ends no item
    for m in TOKEN.finditer(code):
        tok, pos = m.group(0), m.start()
        if tok in "([":
            paren += 1
        elif tok in ")]":
            paren = max(0, paren - 1)
        elif tok == ";" and paren:
            pass
        elif tok == "{":
            stack.append(pending if pending_kind else None)
            pending = pending_kind = None
        elif tok == "}":
            if stack:
                stack.pop()
        elif tok == ";":
            pending = pending_kind = None
        elif tok == "fn":
            nm = re.match(r"fn\s+([A-Za-z_][A-Za-z0-9_]*)", code[pos:pos + 120])
            if nm:
                pending, pending_kind = nm.group(1), "fn"
        elif tok == "mod":
            nm = re.match(r"mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{", code[pos:pos + 120])
            if nm:
                pending, pending_kind = nm.group(1), "mod"
        elif tok == "trait":
            nm = re.match(r"trait\s+([A-Za-z_][A-Za-z0-9_]*)", code[pos:pos + 120])
            if nm:
                pending, pending_kind = nm.group(1), "trait"
        elif tok == "impl":
            # `impl Trait` in argument / return position is not an item: an item `impl` starts a statement.
            before = code[:pos].rstrip()
            prev = re.search(r"(unsafe\s*)?$", before)
            head_end = before[: prev.start()].rstrip() if prev and prev.group(1) else before
            if head_end == "" or head_end[-1] in "{};]" or head_end.endswith(")") and re.search(r"#\[[^\]]*\)$", head_end):
                brace = code.find("{", pos)
                pending, pending_kind = impl_name(code[pos:brace]), "impl"
        elif tok == "extern":
            rest = code[pos:pos + 200]
            if pos in skip_unsafe:
                continue
            if re.match(r'extern\s+crate\b', rest):
                continue
            mb = re.match(r'extern\s*(?:"[^"]*"|\s+)?\s*\{', rest)
            # Literals are blanked in `code`: read the ABI string from the source.
            mb = mb or re.match(r'extern\s*"[^"]*"\s*\{', src[pos:pos + 200])
            if mb:
                sites.append((line_of(pos), "extern", item("extern")))
        if tok == "unsafe":
            rest = code[pos + 6:pos + 200]
            src_rest = src[pos + 6:pos + 200]
            if re.match(r"\s*\{", rest):
                sites.append((line_of(pos), "block", item()))
            elif re.match(r"\s*\(", rest) and code[:pos].rstrip().endswith("#["):
                sites.append((line_of(pos), "attr", item()))
            elif re.match(r"\s*impl\b", rest):
                brace = code.find("{", pos)
                sites.append((line_of(pos), "impl", item(impl_name(code[pos:brace]))))
            elif re.match(r"\s*trait\b", rest):
                nm = re.match(r"\s*trait\s+([A-Za-z_][A-Za-z0-9_]*)", rest)
                sites.append((line_of(pos), "trait", item(nm.group(1) if nm else "trait")))
            else:
                fm = re.match(r'\s*(?:extern\s*"[^"]*"\s*)?fn\s+([A-Za-z_][A-Za-z0-9_]*)', src_rest)
                if fm:
                    sites.append((line_of(pos), "fn", item(fm.group(1))))
                elif re.match(r'\s*extern\s*"[^"]*"\s*\{', src_rest) or re.match(r"\s*extern\s*\{", rest):
                    sites.append((line_of(pos), "extern", item("extern")))
                    skip_unsafe.add(pos + 6 + len(rest) - len(rest.lstrip()))
                # else: a function-pointer type (`unsafe fn(..)`, `unsafe extern "C" fn(..)`): not a site.
    return sites, comments, lines_code


def documented(kind, line, comments, lines_code):
    """A `SAFETY:` comment on the site's line or right above its statement (attributes and the statement's earlier
    lines in between), or for an `unsafe fn` a `# Safety` doc section."""
    def has(text):
        return "SAFETY:" in text or (kind == "fn" and "# Safety" in text)

    if has(comments.get(line, "")):
        return True
    i = line - 1
    hops = 0
    while i >= 1:
        code = lines_code[i - 1].strip()
        com = comments.get(i, "")
        if code == "" and com:
            if has(com):
                return True
            i -= 1
            continue
        if code.startswith("#[") or code.startswith("#!["):
            if has(com):
                return True
            i -= 1
            continue
        if code == "":
            return False
        # Code: the statement may have started on an earlier line (a continuation), up to 6 lines up.
        if hops < 6 and not code.endswith((";", "{", "}")) or (hops < 6 and code.endswith("{") and re.search(r"(=|\(|,|=>|\bmatch\b.*|\|)\s*\{$", code) and not re.match(r"^(pub\s+)?(unsafe\s+)?(fn|impl|mod|trait|struct|enum)\b", code)):
            if has(com):
                return True
            hops += 1
            i -= 1
            continue
        return False
    return False


def rust_files():
    root = os.path.join(THETA, "crates")
    for d, dirs, files in os.walk(root):
        dirs[:] = [x for x in dirs if x not in ("target", "node_modules", "gen", "dist")]
        for f in files:
            if f.endswith(".rs"):
                p = os.path.join(d, f)
                yield os.path.relpath(p, THETA)


def all_sites():
    found = {}
    undocumented = []
    for rel in sorted(rust_files()):
        with open(os.path.join(THETA, rel), encoding="utf-8", errors="replace") as fh:
            src = fh.read()
        if "unsafe" not in src and "extern" not in src:
            continue
        sites, comments, lines_code = scan(rel, src)
        for line, kind, it in sites:
            found.setdefault((rel, it), []).append((line, kind))
            if not documented(kind, line, comments, lines_code):
                undocumented.append((rel, it, line, kind))
    return found, undocumented


def read_burndown(text):
    out = {}
    for raw in text.splitlines():
        s = raw.split("#", 1)[0].strip() if not raw.lstrip().startswith("#") else ""
        if not s:
            continue
        parts = [p.strip() for p in s.split("|")]
        if len(parts) != 3 or not parts[2].isdigit():
            raise ValueError(f"burndown line not 'file | item | sites': {raw}")
        out[(parts[0], parts[1])] = int(parts[2])
    return out


def test_names():
    names = {}
    pat = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")
    for rel in rust_files():
        crate = rel.split("/")[1]
        with open(os.path.join(THETA, rel), encoding="utf-8", errors="replace") as fh:
            for m in pat.finditer(fh.read()):
                names.setdefault(m.group(1), set()).add(crate)
    return names


def reason_ok(v):
    return isinstance(v, str) and v.startswith("none:") and len(v[5:].split()) >= 4


def git(*args):
    return subprocess.run(["git", *args], cwd=THETA, capture_output=True, text=True)


def check(base):
    problems = []
    found, undocumented = all_sites()
    try:
        with open(os.path.join(THETA, SITES_TOML), "rb") as fh:
            entries = tomllib.load(fh).get("site", [])
    except FileNotFoundError:
        entries = []
    burn = {}
    if os.path.exists(os.path.join(THETA, BURNDOWN)):
        with open(os.path.join(THETA, BURNDOWN), encoding="utf-8") as fh:
            burn = read_burndown(fh.read())
    listed = {}
    for e in entries:
        items = e.get("item", "")
        items = items if isinstance(items, list) else [items]
        for it in items:
            key = (e.get("file", ""), it)
            if key in listed:
                problems.append(f"{SITES_TOML}: {key[0]} `{key[1]}` listed twice")
            listed[key] = e
    names = test_names()
    for e in entries:
        f = e.get("file", "")
        items = e.get("item", "")
        items = items if isinstance(items, list) else [items]
        where = f"{SITES_TOML}: {f} `{', '.join(items)}`"
        for it in items:
            if (f, it) not in found:
                problems.append(f"{SITES_TOML}: {f} `{it}`: no unsafe site there any more (stale entry: remove it)")
            if (f, it) in burn:
                problems.append(f"{SITES_TOML}: {f} `{it}`: also on the burn-down list (take it off {BURNDOWN})")
        n = sum(len(found.get((f, it), [])) for it in items)
        if not os.path.exists(os.path.join(THETA, f)):
            continue
        if e.get("sites") != n:
            lines = ", ".join(str(l) for it in items for l, _ in found.get((f, it), []))
            problems.append(f"{where}: sites = {e.get('sites')} but the code has {n} (lines {lines})")
        need = FIELDS + (["validation"] if "Mmap" in open(os.path.join(THETA, f), encoding="utf-8").read() else [])
        crate = f.split("/")[1]
        for fld in need:
            v = e.get(fld)
            if v is None or v == "" or v == []:
                problems.append(f"{where}: field `{fld}` missing or empty")
            elif isinstance(v, list):
                for t in v:
                    leaf = str(t).split("::")[-1].strip()
                    if leaf not in names or not (names[leaf] & {crate} or "/" in str(t)):
                        problems.append(f"{where}: `{fld}` names `{t}`, no `fn {leaf}` in crates/{crate}")
            elif isinstance(v, str) and fld not in ("safety", "safe_variant", "validation") and not reason_ok(v):
                problems.append(f"{where}: `{fld}` is neither a list of tests nor a reason ('none: ...', four words or more)")
    for key, n in burn.items():
        if key not in found:
            problems.append(f"{BURNDOWN}: {key[0]} `{key[1]}`: no unsafe site there any more (remove the line)")
        elif len(found[key]) != n:
            problems.append(f"{BURNDOWN}: {key[0]} `{key[1]}`: {n} listed but the code has {len(found[key])} (lines {', '.join(str(l) for l, _ in found[key])}); the list may only shrink, and a changed item leaves it with a full entry")
    for key, sites in found.items():
        if key not in listed and key not in burn:
            problems.append(f"{key[0]} `{key[1]}`: {len(sites)} unsafe site(s) (lines {', '.join(str(l) for l, _ in sites)}) not in {SITES_TOML}")
    for f, it, line, kind in undocumented:
        if (f, it) in burn:
            continue
        problems.append(f"{f}:{line}: unsafe {kind} in `{it}` without a `// SAFETY:` comment right above it")
    # The burn-down list may only shrink.
    total = sum(burn.values())
    if base:
        old = git("show", f"{base}:theta/{BURNDOWN}")
        if old.returncode == 0:
            was = sum(read_burndown(old.stdout).values())
            if total > was:
                problems.append(f"{BURNDOWN}: {total} sites, {base} has {was}: the list may only shrink")
            new_keys = set(burn) - set(read_burndown(old.stdout))
            for k in sorted(new_keys):
                problems.append(f"{BURNDOWN}: {k[0]} `{k[1]}` is new on the list (only {base}'s items may stay on it)")
        elif burn and git("cat-file", "-e", f"{base}:theta/{SITES_TOML}").returncode == 0:
            # The gate exists on BASE and its list is gone (it reached 0): it may not come back. (Before the gate
            # existed on BASE, the merge that introduces it brings the first list.)
            problems.append(f"{BURNDOWN}: {base} has the gate but no burn-down list, so this one may not add any")
    n_sites = sum(len(v) for v in found.values())
    print(f"unsafe gate: {n_sites} sites in {len(found)} items; listed {sum(len(found[k]) for k in listed if k in found)}, burn-down {total}; problems {len(problems)}")
    for p in problems:
        print(f"  [ ] {p}")
    return 1 if problems else 0


def modules(base):
    found, _ = all_sites()
    files = {f for f, _ in found}
    mb = git("merge-base", base, "HEAD").stdout.strip() or base
    changed = git("diff", "--name-only", mb, "--", ".").stdout.split()
    changed += git("diff", "--name-only", "HEAD", "--", ".").stdout.split()
    changed = {c[len("theta/"):] if c.startswith("theta/") else c for c in changed}
    for f in sorted(files & changed):
        print(f)
    return 0


def main(argv):
    cmd = argv[1] if len(argv) > 1 else "check"
    base = "main"
    if "--base" in argv:
        base = argv[argv.index("--base") + 1]
    if cmd == "check":
        return check(base)
    if cmd == "list":
        found, undocumented = all_sites()
        und = {(f, l) for f, _, l, _ in undocumented}
        for (f, it), sites in sorted(found.items()):
            for line, kind in sites:
                print(f"{f}:{line}\t{kind}\t{it}\t{'undocumented' if (f, line) in und else 'SAFETY'}")
        return 0
    if cmd == "modules":
        return modules(base)
    if cmd == "files":
        found, _ = all_sites()
        for f in sorted({f for f, _ in found}):
            print(f)
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
