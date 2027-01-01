"""Solves badugi spots from draw 2 on by the hundred on a graphics card: PyTorch on CUDA or on Metal (or a processor).

    python3 scripts/badugi/draw_two_gpu.py check LESSONS [--count N]       the program's own answers, again
    python3 scripts/badugi/draw_two_gpu.py solve SPOTS OUT [--hours H]     answers for spots that have none; goes on
                                                                           where OUT ends

It is `solve/table/duel.rs` with every line of a round and every spot side by side: discounted CFR (1.5, 0.5, 2), two
deep players in turn, one strategy for each line. Nearly all of it is products with four tables of kinds by kinds.
Chips are in big bets here. LESSONS is a file of the example `draw_two_lessons`, with its .json and .tables.
"""
import argparse
import json
import os
import shutil
import time

import numpy as np
import torch

DRAWS = 4  # none to three cards


class Kinds:
    """What hands of each kind meet, beat and draw to (`lessons::Tables`)."""

    def __init__(self, path, device):
        about = json.load(open(path + ".json"))
        k, f = about["kinds"], about["factors"]
        flat = torch.from_numpy(np.fromfile(path + ".tables", "<f4"))
        left, right, strength, one, _two, draw, _ = flat.split([k * f, k * f, k, k, k, k * k, k * k])
        self.n, self.about = k, about
        self.left, self.right = left.view(k, f).to(device), right.view(k, f).to(device)
        beats = torch.sign(strength[:, None] - strength[None, :]).to(device)
        # Row times table: what a range holds, seen from every kind.
        self.better = ((self.left @ self.right.T) * beats).T.contiguous()
        self.draw = draw.view(k, k).to(device)
        # throws[c]: the kinds whose draw throws c cards.
        self.throws = torch.stack([one == c for c in range(DRAWS)]).float().to(device)

    def clear(self, ranges):
        """The part of a range each kind shares no card with."""
        return (ranges @ self.right) @ self.left.T


class Betting:
    """One round of limit betting between two players: 10 decisions, 9 ways on."""

    def __init__(self, most):
        self.most, self.nodes, self.ends = most, [], []
        self.add(0, (0, 0), 0, False)
        self.most_actions = max(len(n["ways"]) for n in self.nodes)

    def add(self, actor, put, bets, checked):
        at = len(self.nodes)
        self.nodes.append({"actor": actor, "put": put, "ways": []})
        other, ways = 1 - actor, []

        def after(chips):
            return tuple(chips if p == actor else put[p] for p in (0, 1))
        if bets == 0:
            ways.append(self.end(put) if checked else ("on", self.add(other, put, 0, True)))
            ways.append(("on", self.add(other, after(1), 1, False)))
        else:
            ways.append(("fold", None))
            ways.append(self.end(after(put[other])))
            if bets < self.most:
                ways.append(("on", self.add(other, after(put[other] + 1), bets + 1, False)))
        self.nodes[at]["ways"] = ways
        return at

    def end(self, put):
        self.ends.append(put[0])
        return ("end", len(self.ends) - 1)


class Learned:
    """Regrets and sums of decisions of one shape: [..., choices, kinds]."""

    def __init__(self, shape, legal, device):
        self.regrets, self.sums = torch.zeros(shape, device=device), torch.zeros(shape, device=device)
        self.legal = legal
        self.even = legal / legal.sum(-2, keepdim=True)

    def policy(self, learning):
        x = self.regrets.clamp(min=0) if learning else self.sums
        total = x.sum(-2, keepdim=True)
        return torch.where(total > 0, x / total.clamp(min=1e-30), self.even)


class Duels:
    """A batch of spots: pots [spots], ranges [spots, kinds] of the first to act and of the other."""

    def __init__(self, kinds, pots, ranges):
        self.k, self.ranges = kinds, ranges
        device, spots, n = pots.device, pots.shape[0], kinds.n
        self.pots = pots
        self.round = Betting(kinds.about["description"]["bets_a_round"])
        b = self.round
        self.paid = torch.tensor(b.ends, dtype=torch.float32, device=device)
        legal = torch.zeros(len(b.nodes), b.most_actions, 1, device=device)
        for i, node in enumerate(b.nodes):
            legal[i, :len(node["ways"])] = 1
        ends = len(b.ends)
        draws = torch.stack([torch.ones(n, device=device), 1 - kinds.throws[0]])
        self.bets = [Learned((spots, *more, *legal.shape[:2], n), legal, device) for more in ((), (ends, DRAWS, DRAWS))]
        self.drawn = [Learned((spots, ends, *more, 2, n), draws, device) for more in ((), (DRAWS,))]
        self.passes = 0

    def settle(self, sure, even):
        """Chips won from `sure` whatever is held, and from `even` by the better hand."""
        return self.k.clear(sure) + even @ self.k.better

    def betting(self, last, p, reach, paid, worth, mode):
        """Values of player `p` at the start of a round. `reach`: the other's range. `paid`: chips each has put in since
        draw 2 before the round. `worth`: after draw 2 alone, from the ranges at every end to their values."""
        b, pots = self.round, self.pots.view(-1, *[1] * (reach.dim() - 1))
        learned = self.bets[last]
        policy = learned.policy(mode == "learn")
        held, arrive = {0: reach}, [None] * len(b.ends)
        for i, node in enumerate(b.nodes):
            for a, (what, to) in enumerate(node["ways"]):
                part = held[i] if node["actor"] == p else held[i] * policy[..., i, a, :]
                if what == "on":
                    held[to] = part
                elif what == "end":
                    arrive[to] = part
        after = None if last else worth(torch.stack(arrive, 1))
        values = {}
        for i in reversed(range(len(b.nodes))):
            node = b.nodes[i]
            own, put = node["actor"] == p, node["put"]
            # A fold wins the pot and what the other put in; a showdown half the pot, and the other half and a bet more or less.
            fold = -(paid + put[p]) if own else pots + paid + put[1 - p]
            if own:
                clear = self.k.clear(held[i])
                each = []
                for what, to in node["ways"]:
                    if what == "on":
                        each.append(values[to])
                    elif what == "fold":
                        each.append(fold * clear)
                    elif last:
                        each.append(pots / 2 * clear + (pots / 2 + paid + b.ends[to]) * (held[i] @ self.k.better))
                    else:
                        each.append(after[:, to])
                each = torch.stack(each, -2)
                values[i] = self.choose(each, policy[..., i, :len(node["ways"]), :], mode)
                if mode == "learn":
                    self.learn(learned.regrets[..., i, :len(node["ways"]), :], each - values[i].unsqueeze(-2))
                continue
            value, sure, even = 0, 0, 0
            for a, (what, to) in enumerate(node["ways"]):
                part = held[i] * policy[..., i, a, :]
                if what == "on":
                    value = value + values[to]
                elif what == "fold":
                    sure = sure + fold * part
                elif last:
                    sure, even = sure + pots / 2 * part, even + (pots / 2 + paid + b.ends[to]) * part
                else:
                    value = value + after[:, to]
                if mode == "learn":
                    learned.sums[..., i, a, :].mul_(self.fade[2]).add_(part)
            if torch.is_tensor(even):
                value = value + self.settle(sure, even)
            elif torch.is_tensor(sure):
                value = value + self.k.clear(sure)
            values[i] = value
        return values[0]

    def choose(self, each, policy, mode):
        return each.amax(-2) if mode == "best" else (each * policy).sum(-2)

    def learn(self, regrets, gain):
        regrets.mul_(torch.where(regrets > 0, self.fade[0], self.fade[1])).add_(gain)

    def other_draws(self, learned, reach, mode):
        """The other's range after each number of cards, and what its drawing does to the chance to meet it."""
        k = self.k
        policy = learned.policy(mode == "learn")
        took = reach.unsqueeze(-2) * policy
        if mode == "learn":
            learned.sums.mul_(self.fade[2]).add_(took)
        held = took[..., 1:, :] * k.throws[1:]
        now = held @ k.draw
        met = k.clear(now)
        kept = torch.where(met > 0, k.clear(held) / met.clamp(min=1e-30), 0.0)
        pat = took[..., :1, :]
        return torch.cat([pat, now], -2), torch.cat([torch.ones_like(pat), kept], -2)

    def own_draw(self, learned, reach, values, mode):
        """The player's own draw. `values`: [..., cards, kinds] after it."""
        k = self.k
        clear = k.clear(reach)
        met = clear @ k.draw.T
        drawn = ((values[..., 1:, :] @ k.draw.T) * k.throws[1:]).sum(-2)
        drawn = torch.where(met > 0, drawn * clear / met.clamp(min=1e-30), 0.0)
        each = torch.stack([values[..., 0, :], drawn], -2)
        can = learned.legal
        policy = learned.policy(mode == "learn")
        if mode == "best":
            value = torch.where(can > 0, each, -torch.inf).amax(-2)
        else:
            value = (each * policy).sum(-2)
        if mode == "learn":
            self.learn(learned.regrets, (each - value.unsqueeze(-2)) * can)
        return value

    def walk(self, p, mode):
        """Value to every kind of player `p` of the whole rest, times the chance to meet the other's range."""
        ends, n = len(self.round.ends), self.k.n
        paid = self.paid.view(1, ends, 1, 1, 1)

        def worth(reach):  # [spots, ends, kinds]
            first, second = self.drawn
            if p == 1:
                now, kept = self.other_draws(first, reach, mode)
                last = self.betting(1, p, now.unsqueeze(3).expand(-1, -1, -1, DRAWS, -1), paid, None, mode)
                return (self.own_draw(second, now, last, mode) * kept).sum(2)
            now, kept = self.other_draws(second, reach.unsqueeze(2).expand(-1, -1, DRAWS, -1), mode)
            last = self.betting(1, p, now, paid, None, mode)
            return self.own_draw(first, reach, (last * kept).sum(3), mode)
        return self.betting(0, p, self.ranges[1 - p], 0.0, worth, mode)

    def solve(self, passes):
        for _ in range(passes):
            self.passes += 1
            t = float(self.passes)
            self.fade = [torch.tensor(x, device=self.pots.device) for x in (t**1.5 / (t**1.5 + 1), 0.5, (t / (t + 1)) ** 2)]
            for p in (0, 1):
                self.walk(p, "learn")

    def worth(self):
        """Values in pots against the part of the other's range each kind can meet, and the share of the pot that a
        perfect opponent still wins on average."""
        off, out = 0, []
        for p in (0, 1):
            met = self.k.clear(self.ranges[1 - p])
            value, best = self.walk(p, "average"), self.walk(p, "best")
            mine = self.ranges[p]
            off = off + ((best - value) * mine).sum(-1) / (met * mine).sum(-1) / self.pots / 2
            out.append(torch.where(met > 0, value / met.clamp(min=1e-30), 0.0) / self.pots.unsqueeze(-1))
        return torch.stack(out, 1), off


def read_lessons(path, n, count=-1, first=0):
    """Pots, what was still off, ranges and values. The same for a file of spots nobody solved yet."""
    size = 2 + 4 * n
    rows = np.fromfile(path, "<f4", count=count * size if count > 0 else -1, offset=4 * size * first)
    rows = torch.from_numpy(rows[:len(rows) // size * size]).view(-1, size)
    return rows[:, 0], rows[:, 1], rows[:, 2:2 + 2 * n].view(-1, 2, n), rows[:, 2 + 2 * n:].view(-1, 2, n)


def write_lessons(to, pots, off, ranges, values):
    rows = torch.cat([pots[:, None], off[:, None], ranges.flatten(1), values.flatten(1)], 1)
    to.write(rows.numpy().astype("<f4").tobytes())
    to.flush()


def best_device():
    return "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"


def wait(device):
    if device == "cuda":
        torch.cuda.synchronize()
    elif device == "mps":
        torch.mps.synchronize()


@torch.no_grad()
def check(a):
    kinds = Kinds(a.lessons, a.device)
    pots, off, ranges, values = read_lessons(a.lessons, kinds.n, a.count)
    duels = Duels(kinds, pots.to(a.device), [ranges[:, p].to(a.device) for p in (0, 1)])
    meet = torch.stack([kinds.clear(ranges[:, 1 - p].to(a.device)) * ranges[:, p].to(a.device) for p in (0, 1)], 1).cpu()
    for passes in a.passes:
        at = time.time()
        duels.solve(passes - duels.passes)
        wait(a.device)
        took = time.time() - at
        got, lost = duels.worth()
        gap = ((got.cpu() - values).abs() * meet).sum(-1) / meet.sum(-1)
        print(f"{passes} passes of {len(pots)} spots in {took:.1f} s more: off by {100 * lost.mean():.3f}% of the pot, the worst {100 * lost.max():.3f}%; "
              f"values {100 * gap.mean():.2f}% of the pot from the program's, which are off by {100 * off.mean():.2f}%", flush=True)


@torch.no_grad()
def solve(a):
    kinds = Kinds(a.spots, a.device)
    size = 4 * (2 + 4 * kinds.n)
    done = os.path.getsize(a.out) // size if os.path.exists(a.out) else 0
    with open(a.out, "ab") as to:
        to.truncate(done * size)  # a lesson is whole or not there
        shutil.copy(a.spots + ".json", a.out + ".json")
        begun, made = time.time(), 0
        while time.time() - begun < a.hours * 3600:
            pots, _, ranges, _ = read_lessons(a.spots, kinds.n, a.batch, done + made)
            if not len(pots):
                break
            duels = Duels(kinds, pots.to(a.device), [ranges[:, p].to(a.device) for p in (0, 1)])
            duels.solve(a.passes)
            values, off = duels.worth()
            write_lessons(to, pots, off.cpu(), ranges, values.cpu())
            made += len(pots)
            print(f"{done + made} lessons, {made / (time.time() - begun) * 3600:.0f} an hour, the last off by "
                  f"{100 * off.mean():.3f}% of the pot, the worst {100 * off.max():.3f}%", flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(required=True)
    c = sub.add_parser("check")
    c.add_argument("lessons")
    c.add_argument("--count", type=int, default=-1)
    c.add_argument("--passes", type=int, nargs="+", default=[10, 50, 100])
    c.set_defaults(run=check)
    s = sub.add_parser("solve")
    s.add_argument("spots")
    s.add_argument("out")
    s.add_argument("--hours", type=float, default=1e9)
    s.add_argument("--batch", type=int, default=64, help="spots side by side")
    s.add_argument("--passes", type=int, default=60)
    s.set_defaults(run=solve)
    for x in (c, s):
        x.add_argument("--device", default=best_device())
    a = p.parse_args()
    a.run(a)


if __name__ == "__main__":
    main()
