"""Leaf-net labels, GPU vs CPU on the same spots: per spot the range-level label (weight-averaged delta, % pot) of each
player and the weighted mean |class delta difference|; the bar is the solve's own accuracy, 2 % of the pot (the
stopping target). Usage: snake compare.py CPU.jsonl GPU.jsonl [CPU2.jsonl GPU2.jsonl ...]"""
import json
import sys


def load(path):
    return {d["n"]: d for d in (json.loads(l) for l in open(path) if l.strip())}


def main(args):
    worst_range = worst_class = 0.0
    rows = 0
    for cpu_path, gpu_path in zip(args[::2], args[1::2]):
        cpu, gpu = load(cpu_path), load(gpu_path)
        print(f"== {cpu_path} vs {gpu_path}")
        print("n      flop    spr    expl% cpu/gpu   sec cpu/gpu   range label diff (oop, ip) % pot   class |diff| (w-mean, max w>=0.1) % pot")
        for n in sorted(set(cpu) & set(gpu)):
            a, b = cpu[n], gpu[n]
            rng = []
            cls = []
            mx = 0.0
            for p in range(2):
                w = a["weight"][p]
                tw = sum(w) or 1.0
                da = sum(x * y for x, y in zip(a["delta"][p], w)) / tw
                db = sum(x * y for x, y in zip(b["delta"][p], w)) / tw
                rng.append(100 * (db - da))
                cls.append(100 * sum(abs(x - y) * ww for x, y, ww in zip(a["delta"][p], b["delta"][p], w)) / tw)
                mx = max([mx] + [100 * abs(x - y) for x, y, ww in zip(a["delta"][p], b["delta"][p], w) if ww >= 0.1])
            worst_range = max(worst_range, *map(abs, rng))
            worst_class = max(worst_class, *cls)
            rows += 1
            print(f"{n} {a['flop']:7s} {a['spr']:5.2f}  {a['exploitability_pct']:5.2f}/{b['exploitability_pct']:5.2f}  "
                  f"{a['seconds']:6.1f}/{b['seconds']:6.1f}   {rng[0]:+6.3f} {rng[1]:+6.3f}   {cls[0]:6.3f} {cls[1]:6.3f}  max {mx:6.3f}")
    print(f"{rows} spots: worst range-level label difference {worst_range:.3f} % pot, worst weighted mean class difference "
          f"{worst_class:.3f} % pot (bar: 2 % pot) -> {'PASS' if worst_range <= 2 and worst_class <= 2 else 'FAIL'}")


if __name__ == "__main__":
    main(sys.argv[1:])
