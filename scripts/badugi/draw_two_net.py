"""Trains a net that says what a badugi spot after draw 2 is worth to every hand bucket, from solved ones.

    python3 scripts/badugi/draw_two_net.py train NET LESSONS... [--count N] [--minutes M]
    python3 scripts/badugi/draw_two_net.py curve LESSONS... --counts 12000 25000 50000 [--minutes M]

LESSONS are files of the example `draw_two_lessons`, each with its .json and .tables. One spot in ten is kept apart by what
it is, never by where it stands, and all numbers printed are of those. `curve` says what more lessons would bring.

The net is told the pot, both ranges, and four plain numbers of every bucket: what share of the other's range it beats now;
what it wins if everyone with a badugi stands pat, the others draw and nobody bets, standing pat and drawing; and how much of
the other's range it can meet. It answers with a part of its own for every bucket and with how much each plain number counts.
The two players' values are then moved by the same amount so that together they win exactly the pot.

NET is read by `crates/theta-draw/src/solve/net.rs`, all little-endian: the word BADUGIN1, then as u64 the print of the hand
buckets, their number, the width and the number of steps; as f32 the weights in the order of `weights`, each matrix output by
output; and last a spot and the net's answer to it, which the reader must find again.
"""
import argparse
import json
import time

import numpy as np
import torch
from torch import nn

from draw_two_gpu import BadugiHandBuckets

PLAIN = 4


class Lessons:
    def __init__(self, paths, device):
        self.buckets = BadugiHandBuckets(paths[0], device)
        prints = {json.load(open(p + ".json"))["buckets_print"] for p in paths}
        if len(prints) > 1:
            raise SystemExit("lessons of different hand buckets")
        n = self.buckets.n
        rows = np.concatenate([np.fromfile(p, "<f4").reshape(-1, 2 + 4 * n) for p in paths])
        # The same spot has the same ranges: one of each, and the spot itself says on which side it is.
        mark = (rows[:, 0:2 * n + 2:7].astype(np.float64) * np.arange(1, len(range(0, 2 * n + 2, 7)) + 1)).sum(1)
        _, first = np.unique(mark, return_index=True)
        rows, mark = rows[np.sort(first)], mark[np.sort(first)]
        apart = (mark.view(np.uint64) * np.uint64(0x9E3779B97F4A7C15) >> np.uint64(32)) % np.uint64(10) == 0
        if not np.isfinite(rows).all():
            raise SystemExit("a lesson nobody solved, or a broken one")
        self.learn, self.apart = (torch.from_numpy(rows[x]) for x in (~apart, apart))
        self.device = device

    def batch(self, rows):
        rows, n = rows.to(self.device), self.buckets.n
        return rows[:, 0], rows[:, 2:2 + 2 * n].view(-1, 2, n), rows[:, 2 + 2 * n:].view(-1, 2, n)


class Net(nn.Module):
    def __init__(self, buckets, width=1024, depth=4):
        super().__init__()
        self.tables, n = [buckets], buckets.n  # in a list: tables are not weights
        self.first = nn.Linear(2 * n + 2, width)
        self.middle = nn.ModuleList([nn.Sequential(nn.LayerNorm(width), nn.Linear(width, width), nn.ReLU(), nn.Linear(width, width))
                                     for _ in range(depth)])
        self.last = nn.LayerNorm(width)
        self.own, self.counts = nn.Linear(width, 2 * n), nn.Linear(width, 2 * (PLAIN + 1))
        for x in (self.own, self.counts):
            nn.init.zeros_(x.weight)
            nn.init.zeros_(x.bias)

    def plain(self, ranges):
        """Of every bucket of both players, the plain numbers [spots, 2, PLAIN, n], and the part of the other it meets."""
        b, other = self.tables[0], ranges.flip(1)
        met = b.clear(other).clamp(min=1e-3)

        def wins(held):
            return (1 + (held @ b.better) / met) / 2
        pat = b.throws[0]
        ends = other * pat + (other * (1 - pat)) @ b.draw
        stand = wins(ends)
        draw = torch.where(pat > 0, stand, stand @ b.draw.T)
        return torch.stack([wins(other), stand, draw, met], 2), met

    def forward(self, pots, ranges):
        n = ranges.shape[-1]
        plain, met = self.plain(ranges)
        seen = torch.cat([(ranges * n).clamp(max=50).sqrt().flatten(1), torch.stack([pots.log(), 1 / pots], 1)], 1)
        x = self.first(seen)
        for step in self.middle:
            x = x + step(x)
        x = self.last(x)
        counts = self.counts(x).view(-1, 2, PLAIN + 1, 1)
        out = self.own(x).view(-1, 2, n) + counts[:, :, 0] + (counts[:, :, 1:] * plain).sum(2) + (plain[:, :, 1] + plain[:, :, 2]) / 2
        often = ranges * met
        both = often.sum((1, 2)) / 2
        return out + ((1 - (often * out).sum((1, 2)) / both) / 2)[:, None, None]


def weights(net):
    yield from (net.first.weight, net.first.bias)
    for norm, up, _, down in net.middle:
        yield from (norm.weight, norm.bias, up.weight, up.bias, down.weight, down.bias)
    for x in (net.last, net.own, net.counts):
        yield from (x.weight, x.bias)


def write(net, lessons, path):
    pot, ranges, _ = lessons.batch(lessons.apart[:1])
    with torch.no_grad():
        example = [pot, ranges, net(pot, ranges)]
    about = [int(lessons.buckets.about["buckets_print"], 16), lessons.buckets.n, net.first.out_features, len(net.middle)]
    with open(path, "wb") as f:
        f.write(b"BADUGIN1" + np.array(about, "<u8").tobytes())
        for x in [*weights(net), *example]:
            f.write(x.detach().cpu().numpy().astype("<f4").tobytes())


def gaps(net, lessons, rows):
    """Mean gap in pots of every spot: of the hands held, and of all buckets; and how much of the other is pat."""
    held, every, pat, pots = [], [], [], []
    with torch.no_grad():
        for some in rows.split(512):
            pot, ranges, values = lessons.batch(some)
            gap = (net(pot, ranges) - values).abs()
            held.append((gap * ranges).sum(2))
            every.append(gap.mean(2))
            pat.append((ranges * lessons.buckets.throws[0]).sum(2).flip(1))
            pots.append(pot[:, None].expand(-1, 2))
    return [torch.cat(x).cpu() for x in (held, every, pat, pots)]


def train(lessons, rows, minutes, seed=1, batch=256, rate=1e-3):
    """Ends after `minutes`, the rate falling to nothing on the way."""
    torch.manual_seed(seed)
    net = Net(lessons.buckets).to(lessons.device)
    rule = torch.optim.AdamW(net.parameters(), lr=rate, weight_decay=0.01)
    begun, said, step, seen = time.time(), time.time(), 0, 0.0
    while (at := (time.time() - begun) / 60 / minutes) < 1:
        for group in rule.param_groups:
            group["lr"] = rate * min(1, (step + 1) / 200) * (1 + np.cos(np.pi * at)) / 2
        pot, ranges, values = lessons.batch(rows[torch.randint(len(rows), (batch,))])
        gap = nn.functional.huber_loss(net(pot, ranges), values, reduction="none", delta=0.02)
        # What is held counts as much as what is not: a bucket unheld here is held in the next spot.
        loss = gap.mean() + (gap * ranges).sum(2).mean()
        rule.zero_grad()
        loss.backward()
        nn.utils.clip_grad_norm_(net.parameters(), 1.0)
        rule.step()
        step, seen = step + 1, seen + batch
        if time.time() - said > 60:
            said = time.time()
            held, every, *_ = gaps(net, lessons, lessons.apart[:1024])
            print(f"{100 * at:.0f}%, each lesson {seen / len(rows):.0f} times: {100 * held.mean():.2f}% of the pot, all buckets {100 * every.mean():.2f}%",
                  flush=True)
    return net


def report(net, lessons, learned):
    print(f"{learned} lessons learned, {len(lessons.apart)} apart")
    rough = Net(lessons.buckets).to(lessons.device)
    for name, x in (("plain numbers alone", rough), ("the net", net)):
        held, every, pat, pots = gaps(x, lessons, lessons.apart)
        worst = held.flatten().quantile(0.99)
        print(f"  {name}: off by {100 * held.mean():.2f}% of the pot for hands held, {100 * every.mean():.2f}% for all buckets, one in a hundred "
              f"ranges by more than {100 * worst:.1f}%")
    for what, some in (("pots up to 4 big bets", pots <= 4), ("pots from 10 big bets", pots >= 10), ("the other mostly pat", pat > 0.7)):
        if some.any():
            print(f"    {what}: {100 * held[some].mean():.2f}%, {int(some.sum())} ranges")
    _, learn_every, *_ = gaps(net, lessons, lessons.learn[:len(lessons.apart)])
    print(f"    of lessons it learned from: {100 * learn_every.mean():.2f}% for all buckets", flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="what", required=True)
    a = sub.add_parser("train")
    a.add_argument("net")
    b = sub.add_parser("curve")
    b.add_argument("--counts", type=int, nargs="+", required=True)
    for x in (a, b):
        x.add_argument("lessons", nargs="+")
        x.add_argument("--minutes", type=float, default=20)
    a.add_argument("--count", type=int)
    a = p.parse_args()
    device = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    lessons = Lessons(a.lessons, device)
    for count in a.counts if a.what == "curve" else [a.count or len(lessons.learn)]:
        rows = lessons.learn[:count]
        net = train(lessons, rows, a.minutes)
        report(net, lessons, len(rows))
    if a.what == "train":
        write(net, lessons, a.net)


if __name__ == "__main__":
    main()
