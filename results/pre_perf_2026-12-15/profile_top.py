"""Self time per function from an `xctrace export` of a Time Profiler run.

usage: xctrace export --input X.trace --xpath '/trace-toc/run[@number="1"]/data/table[@schema="time-profile"]' > X.xml
       snake profile_top.py X.xml [N]
Prints the N (default 30) functions with the most samples at the top of the stack (self time) and
with the most samples anywhere on the stack (total time).
"""
import sys
import xml.etree.ElementTree as ET
from collections import Counter

root = ET.parse(sys.argv[1]).getroot()
top = int(sys.argv[2]) if len(sys.argv) > 2 else 30
frames = {}  # id -> name
backtraces = {}  # id -> list of names (leaf first)
self_count, total_count = Counter(), Counter()
samples = 0


def frame_name(f):
    if f.get("ref"):
        return frames[f.get("ref")]
    name = f.get("name", "?")
    frames[f.get("id")] = name
    return name


tagged = {}  # tagged-backtrace id -> names
for row in root.iter("row"):
    tb = row.find("tagged-backtrace")
    if tb is not None and tb.get("ref"):
        names = tagged[tb.get("ref")]
    else:
        bt = row.find(".//backtrace")
        if bt is None:
            continue
        if bt.get("ref"):
            names = backtraces[bt.get("ref")]
        else:
            names = [frame_name(f) for f in bt.findall("frame")]
            backtraces[bt.get("id")] = names
        if tb is not None:
            tagged[tb.get("id")] = names
    if not names:
        continue
    samples += 1
    self_count[names[0]] += 1
    for n in set(names):
        total_count[n] += 1
print(f"{samples} samples")
print("self:")
for n, c in self_count.most_common(top):
    print(f"  {100 * c / samples:5.1f}%  {n[:150]}")
print("total:")
for n, c in total_count.most_common(top):
    print(f"  {100 * c / samples:5.1f}%  {n[:150]}")
