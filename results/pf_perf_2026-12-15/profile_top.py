"""Self and inclusive sample counts per function from an Instruments Time Profiler trace.

    xctrace record --template 'Time Profiler' --output x.trace --launch -- BIN ARGS
    xctrace export --input x.trace --xpath '/trace-toc/run[@number="1"]/data/table[@schema="time-profile"]' > x.xml
    snake profile_top.py x.xml BIN [N]

Elements repeated in the export are written once with an `id` and later as `ref`; both are
resolved here. Frames of BIN come unsymbolicated (the trace has no binary for them): the ASLR
slide is found from the main thread's outermost BIN frame (`main`) and the addresses are
symbolized with `atos`, then demangled with `rustfilt` if present (else names stay mangled).
"""
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter

path, binary = sys.argv[1], sys.argv[2]
top = int(sys.argv[3]) if len(sys.argv) > 3 else 30
frames = {}  # id -> (name, addr, has_binary)
backtraces = {}  # id -> [frame ids]
samples = []  # (thread name, [frame ids])
threads = {}


def frame(el):
    if el.get("ref"):
        return el.get("ref")
    frames[el.get("id")] = (el.get("name"), int(el.get("addr"), 16), el.find("binary") is not None)
    return el.get("id")


for ev, el in ET.iterparse(path, events=("end",)):
    if el.tag != "row":
        continue
    th = el.find("thread")
    if th is not None:
        if th.get("ref"):
            tname = threads.get(th.get("ref"), "?")
        else:
            tname = th.get("fmt", "?")
            threads[th.get("id")] = tname
    tb = el.find("tagged-backtrace")
    bt = tb.find("backtrace") if tb is not None else None
    if bt is None:
        el.clear()
        continue
    if bt.get("ref"):
        ids = backtraces.get(bt.get("ref"), [])
    else:
        ids = [frame(f) for f in bt.findall("frame")]
        backtraces[bt.get("id")] = ids
    samples.append((tname, ids))
    el.clear()

# Slide: the outermost unsymbolized frame of the main thread is in `main`.
nm = subprocess.run(["nm", "-n", binary], capture_output=True, text=True).stdout.split("\n")
syms = [(int(l.split()[0], 16), l.split()[2]) for l in nm if len(l.split()) == 3 and l.split()[1].lower() == "t"]
main_addr = next(a for a, n in syms if n == "_main")
outer = None
for tname, ids in samples:
    if tname.startswith("Main Thread"):
        unsym = [frames[i][1] for i in ids if not frames[i][2]]
        if unsym:
            outer = unsym[-1]
            break
addrs = sorted({f[1] for f in frames.values() if not f[2]})
# Instruments sometimes symbolizes BIN itself; then there is nothing to do here.
slide = (outer - main_addr) & ~0x3FFF if outer is not None else 0
out = subprocess.run(["atos", "-o", binary, "-l", hex(0x100000000 + slide)] + [hex(a) for a in addrs], capture_output=True, text=True).stdout.split("\n") if addrs else []
names = {}
for a, line in zip(addrs, out):
    names[a] = re.sub(r" \(in .*?\)", "", line).split(" + ")[0]
try:
    dem = subprocess.run(["rustfilt"], input="\n".join(names.values()), capture_output=True, text=True).stdout.split("\n")
    names = dict(zip(names.keys(), dem))
except FileNotFoundError:
    pass


def name(i):
    n, a, has = frames[i]
    return n if has else names.get(a, hex(a))


self_c, incl_c = Counter(), Counter()
for tname, ids in samples:
    if not ids:
        continue
    ns = [name(i) for i in ids]
    self_c[ns[0]] += 1
    for n in set(ns):
        incl_c[n] += 1
total = len(samples)
print(f"{total} samples, slide {hex(slide)}")
print("-- self --")
for n, c in self_c.most_common(top):
    print(f"{100 * c / total:6.2f}%  {n[:160]}")
print("-- inclusive --")
for n, c in incl_c.most_common(top):
    print(f"{100 * c / total:6.2f}%  {n[:160]}")
