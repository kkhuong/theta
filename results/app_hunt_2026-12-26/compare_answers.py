#!/usr/bin/env python3
"""What two theta programs answer to the same questions about a saved file, compared field by field.

For recorded answers that are checksums (theta-api/tests/golden/formats.json, cfr.read.*): build the program from before a
change, then

    python3 compare_answers.py OLD_THETA NEW_THETA FILE.cfr [LINE ...]

Prints per kind of field how many values differ, with one example; "(new)" and "(gone)" are fields only one of them has.
The environment is the one of `cargo test` (.cargo/config.toml)."""
import collections, json, os, re, subprocess, sys

ENV = dict(os.environ, THETA_CACHE="off", THETA_TUNE="off", THETA_COMPAT="hrc", THETA_THREADS="4", THETA_DEVICE_WARNINGS="off", THETA_MEMORY_OVERHEAD="none")
LINES = ["", "check", "bet 50", "check, bet 100"]  # nodes_of in theta-api/tests/golden_formats.rs


def ask(program, op, args):
    r = subprocess.run([program, "--json", "call", op, json.dumps(args)], capture_output=True, text=True, env=ENV)
    if r.returncode:
        sys.exit(f"{program} {op}: {(r.stderr or r.stdout)[:400]}")
    return json.loads(r.stdout)


def walk(a, b, path, count, example):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            at = f"{path}.{'*' if re.fullmatch('[2-9TJQKA]{2}[so]?', k) else k}"
            if k not in a or k not in b:
                count[f"{at} ({'new' if k not in a else 'gone'})"] += 1
            else:
                walk(a[k], b[k], at, count, example)
    elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for x, y in zip(a, b):
            walk(x, y, path + "[]", count, example)
    elif a != b:
        count[path] += 1
        example.setdefault(path, f"{str(a)[:40]} -> {str(b)[:40]}")


def main():
    old, new, file, *lines = sys.argv[1:]
    questions = [("load", "postflop_load", {"file": file})]
    questions += [("node", "postflop_node", {"file": file, "line": l, "hands": True}) for l in lines or LINES]
    count, example = collections.Counter(), {}
    for name, op, args in questions:
        walk(ask(old, op, args), ask(new, op, args), name, count, example)
    for path, n in sorted(count.items()):
        print(n, path, example.get(path, ""))


if __name__ == "__main__":
    main()
