"""Trains a net that says what a badugi spot after draw 2 is worth to every hand bucket, from solved ones.

    python3 scripts/badugi/draw_two_net.py train NET LESSONS... [--count N] [--minutes M] [--begin NET]
    python3 scripts/badugi/draw_two_net.py curve LESSONS... --counts 12000 25000 50000 [--minutes M]

LESSONS are files of the example `draw_two_lessons`, each with its .json and .tables. One spot in ten is kept apart by what
it is, never by where it stands, and all numbers printed are of those. `curve` says what more lessons would bring.

One small net answers for every hand bucket, so what one bucket teaches helps all. It is told how the bucket stands (`Net.look`):
what share of the other's range it beats now; what it wins if everyone with a badugi stands pat, the others draw and nobody
bets, standing pat and drawing; how much of the other's range it can meet; how much of each range is that bucket, and how
much is weaker; and what it is, by a list of numbers of its own that it learns. A second net sums up the spot and turns the
knobs of the first at every step, and at every step a player's buckets hear what all of them, as often as they are held, say
together. The two players' values are then moved by the same amount so that together they win exactly the pot.

NET is read by `crates/theta-draw/src/solve/net.rs`, all little-endian: the word BADUGIN2, then as u64 the print of the hand
buckets, their number and `SHAPE`; as f32 the weights in the order of `weights`, each matrix output by output; and last a spot
and the net's answer to it, which the reader must find again.
"""
import argparse
import json
import time

import numpy as np
import torch
from torch import nn

from draw_two_gpu import DRAWS, BadugiHandBuckets

# Of the net of the spot: its width and steps, in how many parts of equal size the buckets are counted, and numbers taken
# from each range. Of the net of a bucket: its width, steps, and the numbers that say what the bucket is.
SHAPE = {"wide": 512, "steps": 3, "parts": 64, "digest": 128, "bucket": 64, "layers": 3, "mark": 32}


class Lessons:
    def __init__(self, paths, device):
        self.buckets = BadugiHandBuckets(paths[0], device)
        about = [json.load(open(p + ".json")) for p in paths]
        if len({x["buckets_print"] for x in about}) > 1:
            raise SystemExit("lessons of different hand buckets")
        n = self.buckets.n
        files = [np.fromfile(p, "<f4").reshape(-1, 2 + 4 * n) for p in paths]
        rows = np.concatenate(files)
        # Whether a net asked for the spot while draw 1 was solved with it, or the spot was made up.
        asked = np.concatenate([np.full(len(x), a.get("asked_by_a_net", False)) for x, a in zip(files, about)])
        # The same spot has the same ranges: one of each, and the spot itself says on which side it is.
        mark = (rows[:, 0:2 * n + 2:7].astype(np.float64) * np.arange(1, len(range(0, 2 * n + 2, 7)) + 1)).sum(1)
        _, first = np.unique(mark, return_index=True)
        rows, mark, asked = (x[np.sort(first)] for x in (rows, mark, asked))
        apart = (mark.view(np.uint64) * np.uint64(0x9E3779B97F4A7C15) >> np.uint64(32)) % np.uint64(10) == 0
        if not np.isfinite(rows).all():
            raise SystemExit("a lesson nobody solved, or a broken one")
        mixed = np.random.default_rng(0).permutation(np.flatnonzero(~apart))
        self.learn, self.apart = (torch.from_numpy(rows[x]) for x in (mixed, apart))
        self.learn_asked, self.apart_asked = (torch.from_numpy(asked[x]) for x in (mixed, apart))
        self.device = device

    def batch(self, rows):
        rows, n = rows.to(self.device), self.buckets.n
        return rows[:, 0], rows[:, 2:2 + 2 * n].view(-1, 2, n), rows[:, 2 + 2 * n:].view(-1, 2, n)


class Net(nn.Module):
    def __init__(self, buckets, **shape):
        super().__init__()
        self.tables, self.shape, n = [buckets], {**SHAPE, **shape}, buckets.n  # in a list: tables are not weights
        wide, steps, parts, digest, d, layers, own = self.shape.values()
        place = torch.arange(n, device=buckets.better.device)
        self.part = [nn.functional.one_hot(place * parts // n, parts).float()]
        self.kind = [torch.cat([buckets.throws.T, (place / n)[:, None]], 1)]
        self.own = nn.Parameter(torch.randn(n, own) * 0.1)
        self.digest = nn.Linear(n, digest)
        self.first = nn.Linear(4 * parts + 6 + 2 * digest, wide)
        self.middle = nn.ModuleList([nn.Sequential(nn.LayerNorm(wide), nn.Linear(wide, wide), nn.ReLU(), nn.Linear(wide, wide)) for _ in range(steps)])
        self.start = nn.Linear(8 + DRAWS + 1 + own + 1, d)
        self.knobs = nn.ModuleList([nn.Linear(wide, 4 * d) for _ in range(layers)])
        self.layers = nn.ModuleList([nn.Sequential(nn.LayerNorm(d), nn.Linear(d, d), nn.ReLU()) for _ in range(layers)])
        self.together = nn.ModuleList([nn.Linear(d, d) for _ in range(layers)])
        self.last = nn.Linear(d, 1)
        self.rough = False  # with 16-bit numbers: faster, and wrong by what a good net is wrong by
        nn.init.zeros_(self.last.weight)
        nn.init.zeros_(self.last.bias)

    def look(self, ranges):
        """Of every bucket of both players how it stands [spots, 2, 4, n], the last the part of the other's range it meets; and
        the ranges after such a last draw."""
        b, other, pat = self.tables[0], ranges.flip(1), self.tables[0].throws[0]
        met = b.clear(other).clamp(min=1e-3)
        ends = ranges * pat + (ranges * (1 - pat)) @ b.draw

        def wins(held):
            return (1 + (held @ b.better) / met) / 2
        stand = wins(ends.flip(1))
        draw = torch.where(pat > 0, stand, stand @ b.draw.T)
        return torch.stack([wins(other), stand, draw, met], 2), ends

    def forward(self, pots, ranges, seen=None):
        plain, ends = self.look(ranges) if seen is None else seen
        met = plain[:, :, 3]
        with torch.autocast(ranges.device.type, dtype=torch.bfloat16, enabled=self.rough):
            y = self.each(pots, ranges, plain, ends)
        out = self.last(y.float()).squeeze(3) + (plain[:, :, 1] + plain[:, :, 2]) / 2
        often = ranges * met
        both = often.sum((1, 2)) / 2
        return out + ((1 - (often * out).sum((1, 2)) / both) / 2)[:, None, None]

    def each(self, pots, ranges, plain, ends):
        spots, _, n = ranges.shape
        held, pat = (ranges * n).clamp(max=50).sqrt(), self.tables[0].throws[0]
        counted = torch.cat([ranges @ self.part[0], ends @ self.part[0]], 1).flatten(1) * 8
        x = self.first(torch.cat([counted, (ranges * pat).sum(2), (ranges * plain[:, :, 3]).sum(2), pots.log()[:, None], 1 / pots[:, None],
                                  self.digest(held).flatten(1) / 8], 1))
        for step in self.middle:
            x = x + step(x)
        weaker = ranges.cumsum(2)
        second = torch.tensor([0.0, 1.0], device=ranges.device)[None, :, None, None].expand(spots, 2, n, 1)
        y = self.start(torch.cat([plain.transpose(2, 3), torch.stack([held / 3, held.flip(1) / 3, weaker, weaker.flip(1)], 3),
                                  self.kind[0].expand(spots, 2, n, -1), self.own.expand(spots, 2, n, -1), second], 3))
        for knobs, layer, together in zip(self.knobs, self.layers, self.together):
            by, to = knobs(x).view(spots, 2, 1, -1).chunk(2, 3)
            y = y + layer(y * (1 + by) + to)
            y = y + together((y * ranges[..., None].to(y.dtype)).sum(2, keepdim=True))
        return y


def weights(net):
    yield net.own
    yield from (net.digest.weight, net.digest.bias, net.first.weight, net.first.bias)
    for norm, up, _, down in net.middle:
        yield from (norm.weight, norm.bias, up.weight, up.bias, down.weight, down.bias)
    yield from (net.start.weight, net.start.bias)
    for knobs, (norm, layer, _), together in zip(net.knobs, net.layers, net.together):
        for x in (knobs, norm, layer, together):
            yield from (x.weight, x.bias)
    yield from (net.last.weight, net.last.bias)


def write(net, lessons, path):
    net = net.cpu().float()
    lessons.buckets.to("cpu")
    net.part, net.kind = [net.part[0].cpu()], [net.kind[0].cpu()]
    row = lessons.apart[:1].cpu()
    n = lessons.buckets.n
    pot, ranges = row[:, 0], row[:, 2:2 + 2 * n].view(1, 2, n)
    with torch.no_grad():
        example = [pot, ranges, net(pot, ranges)]
    about = [int(lessons.buckets.about["buckets_print"], 16), n, *net.shape.values()]
    with open(path, "wb") as f:
        f.write(b"BADUGIN2" + np.array(about, "<u8").tobytes())
        for x in [*weights(net), *example]:
            f.write(x.detach().numpy().astype("<f4").tobytes())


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


def begin_with(net, path):
    """The weights of a net file (`write`) of the same shape."""
    data = open(path, "rb").read()
    head = np.frombuffer(data[8:80], "<u8")
    if data[:8] != b"BADUGIN2" or list(head[1:]) != [net.tables[0].n, *net.shape.values()]:
        raise SystemExit(f"{path} is no net of this shape")
    at = 80
    with torch.no_grad():
        for x in weights(net):
            x.copy_(torch.from_numpy(np.frombuffer(data, "<f4", x.numel(), at).copy()).view_as(x))
            at += 4 * x.numel()


def train(lessons, count, minutes, shape, begin=None, seed=1, batch=256, rate=1e-3):
    """Learns from the first `count` lessons. Ends after `minutes`, the rate falling to nothing on the way. Half of each batch
    are spots a net asked for, where there are any: those are what it is for."""
    torch.manual_seed(seed)
    net = Net(lessons.buckets, **shape).to(lessons.device)
    if begin:
        begin_with(net, begin)
        rate /= 3
    rule = torch.optim.AdamW(net.parameters(), lr=rate, weight_decay=0.01)
    rows = lessons.learn[:count].to(lessons.device)
    asked = lessons.learn_asked[:count].nonzero()[:, 0].to(lessons.device)
    # How every bucket stands is the same each time a lesson comes up.
    seen = [torch.cat(x) for x in zip(*[net.look(lessons.batch(some)[1]) for some in rows.split(512)])]
    begun, said, step = time.time(), time.time(), 0
    while (at := (time.time() - begun) / 60 / minutes) < 1:
        net.rough = at < 0.5
        for group in rule.param_groups:
            group["lr"] = rate * min(1, (step + 1) / 300) * (1 + np.cos(np.pi * at)) / 2
        pick = torch.randint(len(rows), (batch,), device=lessons.device)
        if len(asked):
            pick[:batch // 2] = asked[pick[:batch // 2] % len(asked)]
        pot, ranges, values = lessons.batch(rows[pick])
        gap = nn.functional.huber_loss(net(pot, ranges, [x[pick] for x in seen]), values, reduction="none", delta=0.02)
        # What is held counts as much as what is not: a bucket unheld here is held in the next spot.
        loss = gap.mean() + (gap * ranges).sum(2).mean()
        rule.zero_grad()
        loss.backward()
        nn.utils.clip_grad_norm_(net.parameters(), 1.0)
        rule.step()
        step += 1
        if time.time() - said > 120:
            said = time.time()
            held, every, *_ = gaps(net, lessons, lessons.apart[:1024])
            print(f"{100 * at:.0f}%, each lesson {step * batch / len(rows):.0f} times: {100 * held.mean():.3f}% of the pot, "
                  f"all buckets {100 * every.mean():.3f}%", flush=True)
    net.rough = False
    return net


def report(net, lessons, learned):
    print(f"{learned} lessons learned, {len(lessons.apart)} apart")
    rough = Net(lessons.buckets).to(lessons.device)  # untrained it adds nothing to the plain numbers
    for name, x in (("plain numbers alone", rough), ("the net", net)):
        held, every, pat, pots = gaps(x, lessons, lessons.apart)
        worst = held.flatten().quantile(0.99)
        print(f"  {name}: off by {100 * held.mean():.3f}% of the pot for hands held, {100 * every.mean():.3f}% for all buckets, one in a hundred "
              f"ranges by more than {100 * worst:.1f}%")
    asked = lessons.apart_asked[:, None].expand(-1, 2)
    for what, some in (("made up", ~asked), ("asked by a net", asked), ("pots up to 4 big bets", pots <= 4), ("pots from 10 big bets", pots >= 10), ("the other mostly pat", pat > 0.7)):
        if some.any():
            print(f"    {what}: {100 * held[some].mean():.3f}%, {int(some.sum())} ranges")
    _, learn_every, *_ = gaps(net, lessons, lessons.learn[:len(lessons.apart)])
    print(f"    of lessons it learned from: {100 * learn_every.mean():.3f}% for all buckets", flush=True)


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
        x.add_argument("--shape", type=json.loads, default={}, help="as SHAPE, such as '{\"bucket\": 64}'")
        x.add_argument("--begin", help="a net of the same shape to go on from")
    a.add_argument("--count", type=int)
    a = p.parse_args()
    device = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    lessons = Lessons(a.lessons, device)
    for count in a.counts if a.what == "curve" else [a.count or len(lessons.learn)]:
        net = train(lessons, count, a.minutes, a.shape, a.begin)
        report(net, lessons, min(count, len(lessons.learn)))
    if a.what == "train":
        write(net, lessons, a.net)


if __name__ == "__main__":
    main()
