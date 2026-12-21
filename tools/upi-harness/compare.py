#!/usr/bin/env snake
"""Side-by-side: run one UPI script through hiros and PioSOLVER, compare every reply.

    snake re/harness/compare.py re/harness/scripts/river_polar.upi [--record] [--tol 0.002]

Pio's replies come from, in order:
  1. THETA_PIO_CMD (a shell command that runs Pio's console and reads UPI on stdin, e.g.
     `ssh winbox "C:\\PioSOLVER\\PioSOLVER3-edge.exe"`); with --record they are saved as the
     fixture;
  2. the fixture re/harness/fixtures/<script>.pio.txt (recorded earlier where Pio runs).

Each script must start with `set_end_string END`, so replies can be split per command.
Numbers are compared with an absolute tolerance (--tol, default 0.002) and a relative one of
0.1%; everything else must match exactly. Lines tagged `#nocompare` in the script are run but not
compared (for commands whose replies differ by design, e.g. timings). Exit status 1 on any
difference.
"""
import argparse
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
HIROS = os.path.join(ROOT, "target", "release", "hiros")
NUM = re.compile(r"[-+]?(?:\d+\.\d*|\.\d+|\d+)(?:[eE][-+]?\d+)?")


def commands(script):
    out = []
    for line in open(script):
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        skip = s.endswith("#nocompare")
        out.append((s.replace("#nocompare", "").strip(), skip))
    return out


def run(cmd, text):
    p = subprocess.run(cmd, input=text, capture_output=True, text=True, shell=isinstance(cmd, str), timeout=3600)
    if p.returncode not in (0, None) and not p.stdout:
        sys.exit("command failed: %s\n%s" % (cmd, p.stderr))
    return p.stdout


def split(out, n):
    parts = out.replace("\r\n", "\n").split("\nEND\n")
    parts = [p.strip("\n") for p in parts]
    if parts and parts[-1].strip() in ("", "END"):
        parts.pop()
    if parts and parts[0].startswith("END"):
        parts[0] = parts[0][3:].lstrip("\n")
    return parts[:n]


def same(a, b, tol):
    if NUM.sub("#", a) != NUM.sub("#", b):
        return False
    for x, y in zip(NUM.findall(a), NUM.findall(b)):
        x, y = float(x), float(y)
        if abs(x - y) > max(tol, 1e-3 * max(abs(x), abs(y))):
            return False
    return True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("script")
    ap.add_argument("--record", action="store_true")
    ap.add_argument("--tol", type=float, default=0.002)
    a = ap.parse_args()
    cmds = commands(a.script)
    if not cmds or cmds[0][0] != "set_end_string END":
        sys.exit("the script must start with: set_end_string END")
    text = "\n".join(c for c, _ in cmds) + "\nexit\n"
    name = os.path.splitext(os.path.basename(a.script))[0]
    fixture = os.path.join(HERE, "fixtures", name + ".pio.txt")

    pio_cmd = os.environ.get("THETA_PIO_CMD")
    if pio_cmd:
        pio = run(pio_cmd, text)
        if a.record:
            os.makedirs(os.path.dirname(fixture), exist_ok=True)
            open(fixture, "w").write(pio)
            print("recorded", fixture)
    elif os.path.exists(fixture):
        pio = open(fixture).read()
    else:
        sys.exit("no Pio: set THETA_PIO_CMD or record %s where Pio runs" % fixture)

    ours = run([HIROS], text)
    P, H = split(pio, len(cmds)), split(ours, len(cmds))
    bad = 0
    for i, (c, skip) in enumerate(cmds):
        p = P[i] if i < len(P) else "<missing>"
        h = H[i] if i < len(H) else "<missing>"
        if skip or same(p, h, a.tol):
            continue
        bad += 1
        print("DIFF #%d %s\n  pio:   %s\n  hiros: %s" % (i, c, p[:400].replace("\n", "\n         "), h[:400].replace("\n", "\n         ")))
    print("%s: %d commands, %d differ" % (name, len(cmds), bad))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
